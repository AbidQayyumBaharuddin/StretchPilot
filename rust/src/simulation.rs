// Compile the actual session control flow with a closed set of fake I/O.
// Never import the Windows, file system, service or recovery modules here.
use super::{guard, level, target, Mode, Result, BASE, OTHER_SCREEN};
use std::{cell::RefCell, sync::atomic::Ordering, time::Instant};

include!("session.rs");

struct Machine {
    mode: Mode,
    disabled: bool,
    brightness: u8,
    saved: Option<u8>,
    armed: bool,
    game: bool,
    launches: Vec<u8>,
    fail: Vec<&'static str>,
    stop_after: Option<&'static str>,
    events: Vec<&'static str>,
    mismatch: bool,
    route_changed: bool,
    route_error: Option<&'static str>,
    panel_error: Option<&'static str>,
    // Route queries that fail while Windows re-enumerates after a change.
    settling: u32,
    unready: u32,
    // Route queries refused with access denied, as on a locked PC.
    blocked: u32,
    lock_in_game: u32,
    // The mode Windows returns to when a game closes. Another tool can save the
    // stretched one there, while playing or after the desktop was restored.
    desktop: Mode,
    unplugged: bool,
    unplugged_late: bool,
    refuse_late: bool,
    // Route queries answered while another screen is connected, starting after
    // the named step. Alone means Windows turned the laptop screen off.
    plug_after: Option<(&'static str, u32)>,
    screen: u32,
    alone: bool,
    route_after_screen: bool,
    // Times the user was told to disconnect it.
    asked: u32,
}

impl Machine {
    fn new() -> Self {
        Self {
            mode: BASE, disabled: false, brightness: 60, saved: None,
            armed: false, game: false, launches: vec![], fail: vec![],
            stop_after: None, events: vec![], mismatch: false, route_changed: false,
            route_error: None, panel_error: None, settling: 0, unready: 0, blocked: 0, lock_in_game: 0,
            desktop: BASE, unplugged: false, unplugged_late: false, refuse_late: false, plug_after: None, screen: 0, alone: false, route_after_screen: false, asked: 0,
        }
    }
    fn save_stretch(&mut self) { self.desktop = [target()[0], target()[1], 60, 32]; self.mode = self.desktop; }
    fn step(&mut self, name: &'static str) -> Result<()> {
        self.events.push(name);
        if let Some((_, queries)) = self.plug_after.take_if(|(step, _)| *step == name) { self.screen = queries; }
        if self.fail.first() == Some(&name) {
            self.fail.remove(0);
            return Err(name.into());
        }
        Ok(())
    }
    fn restored(&self, brightness: u8) {
        assert_eq!((self.mode, self.desktop), (BASE, BASE));
        assert_eq!(self.brightness, brightness);
        assert!(!self.disabled && !self.armed && self.saved.is_none());
    }
}

thread_local! { static PC: RefCell<Machine> = RefCell::new(Machine::new()); }
fn pc<T>(f: impl FnOnce(&mut Machine) -> T) -> T {
    PC.with(|state| f(&mut state.borrow_mut()))
}
fn log(message: impl AsRef<str>) {
    if message.as_ref() == OTHER_SCREEN { pc(|m| m.asked += 1); }
}
fn pause(_: u64) {}
fn check_stop() -> Result<()> {
    pc(|m| guard(!m.stop_after.is_some_and(|s| m.events.contains(&s)), "Stop requested"))
}
// One poll for each real 60 ms interval.
fn wait_for(mut test: impl FnMut() -> bool, ms: u64, interruptible: bool) -> Result<()> {
    for _ in 0..=ms / 60 {
        if interruptible { check_stop()?; }
        if test() { return Ok(()); }
    }
    Err("timeout".into())
}

struct Journal;
fn journal() -> Journal { Journal }
impl Journal {
    fn exists(&self) -> bool { pc(|m| m.saved.is_some()) }
}
mod fs {
    use super::*;
    pub fn remove_file(_: Journal) -> Result<()> {
        pc(|m| {
            assert!(!m.disabled && !m.route_changed);
            assert_eq!(m.mode, BASE);
            assert_eq!(m.saved, Some(m.brightness));
            m.step("clear")?;
            m.saved = None;
            Ok(())
        })
    }
}
mod win {
    use super::*;
    use std::sync::atomic::AtomicBool;
    pub static ACTIVE: AtomicBool = AtomicBool::new(false);
    pub struct Lock;
    pub fn arm() -> Result<Lock> { Ok(Lock) }
    pub struct Path(bool);
    impl Path {
        pub fn same(&self, other: &Self) -> bool { self.0 == other.0 }
        pub fn panel(&self) -> Result<String> {
            pc(|m| m.panel_error.map_or(Ok("fake".into()), |e| Err(e.into())))
        }
    }
    pub use crate::win::{RouteError, ONLY_LAPTOP};
    pub fn query_route() -> std::result::Result<Path, RouteError> {
        pc(|m| {
            if m.blocked > 0 { m.blocked -= 1; return Err(RouteError::Blocked); }
            if m.screen > 0 {
                m.screen -= 1;
                m.route_changed |= m.route_after_screen;
                return if m.alone { Ok(Path(true)) } else { Err(RouteError::Topology(ONLY_LAPTOP)) };
            }
            if let Some(e) = m.route_error { return Err(RouteError::Topology(e)); }
            if m.unready > 0 { m.unready -= 1; return Err(RouteError::Query("Display route failed".into())); }
            Ok(Path(m.route_changed))
        })
    }
    pub fn blocked() -> bool { matches!(query_route(), Err(RouteError::Blocked)) }
    pub fn other_screen() -> bool {
        let connected = pc(|m| m.blocked == 0 && m.screen > 0);
        let _ = query_route();
        connected
    }
    pub fn route() -> Result<Path> {
        query_route().map_err(|e| match e {
            RouteError::Blocked => "blocked".into(),
            RouteError::Query(s) => s,
            RouteError::Topology(s) => s.into(),
        })
    }
    pub fn problem(_: &str) -> Result<u32> { pc(|m| Ok(if m.disabled {22} else {0})) }
    pub fn game() -> Result<(bool,bool)> { pc(|m| Ok((m.game,m.game))) }
    pub fn current() -> Result<Mode> {
        pc(|m| {
            if m.mode != BASE && m.fail.first() == Some(&"read mode") {
                m.step("read mode")?;
            }
            Ok(m.mode)
        })
    }
    pub fn toggle(_: &str, enable: bool) -> Result<()> {
        pc(|m| {
            if !enable { assert!(m.armed && m.saved.is_some()); }
            m.step(if enable {"enable"} else {"disable"})?;
            m.disabled = !enable;
            m.unready = m.settling;
            Ok(())
        })
    }
    pub fn saved() -> Result<Mode> { pc(|m| Ok(m.desktop)) }
    pub fn keep(mode: Mode) -> Result<()> {
        pc(|m| { assert_eq!(mode, BASE);
            m.step("keep")?;
            // Windows can report success without keeping the mode.
            if m.fail.first() == Some(&"keep ignored") { m.fail.remove(0); } else { m.desktop = mode; }
            // It is applied at once, which must never happen to a running stretch.
            assert_ne!((m.mode, m.disabled), (target(), true));
            m.mode = mode;
            m.unready = m.settling;
            Ok(())
        })
    }
    pub fn change(mode: Mode, test: bool) -> Result<()> {
        pc(|m| {
            if test { return m.step("validate"); }
            // After the game has closed, a healthy desktop may be put back once more.
            assert!((m.disabled == (mode != BASE) || target() == BASE) && (m.armed && m.saved.is_some() || mode == BASE && !m.game));
            m.step(if mode == BASE {"native"} else {"stretch"})?;
            m.mode = mode;
            m.unready = m.settling;
            Ok(())
        })
    }
}
mod service {
    use super::*;
    pub fn brightness(_: &str) -> Result<u8> {
        pc(|m| { m.step("capture")?; Ok(m.brightness) })
    }
    pub fn set(_: &str, value: u8) -> Result<()> {
        pc(|m| {
            assert!(!m.disabled && !m.route_changed && m.saved.is_some());
            let applying = value != m.saved.unwrap();
            if applying { assert!(m.armed); }
            m.brightness = value; // a write can succeed before verification fails
            if applying && m.fail.first() == Some(&"game exits") {
                m.fail.remove(0);
                m.game = false;
            }
            m.step(if applying {"brighten"} else {"restore"})
        })
    }
    pub struct Listener(pub std::cell::Cell<bool>);
    impl Listener {
        pub fn start() -> Result<Self> {
            pc(|m| if m.fail.first() == Some(&"subscribe") { m.step("subscribe") } else { Ok(()) })?;
            Ok(Self(std::cell::Cell::new(true)))
        }
        pub fn changed(&self) -> Result<bool> {
            guard(self.0.get(), "disconnected")?;
            Ok(false)
        }
        pub fn wait(&self) -> Result<()> {
            self.changed()?;
            pc(|m| {
                assert!(!m.game && !m.armed && m.saved.is_none());
                m.step("ready")?;
                m.brightness = m.launches.pop().ok_or("end of script")?;
                m.game = true;
                Ok(())
            })
        }
    }
}
mod recovery {
    use super::*;
    pub struct Snapshot(u8);
    impl Snapshot {
        pub fn new(_: String, value: u8) -> Self { Self(value) }
        pub fn save(&self) -> Result<()> {
            pc(|m| {
                assert!(m.saved.is_none());
                assert_eq!(self.0, m.brightness);
                m.step("save")?;
                m.saved = Some(self.0);
                Ok(())
            })
        }
    }
    pub struct Watchdog;
    impl Watchdog {
        pub fn start() -> Result<Self> {
            pc(|m| {
                assert!(m.saved.is_some());
                m.step("arm")?;
                m.armed = true;
                Ok(Self)
            })
        }
        pub fn done(self) { pc(|m| { m.events.push("done"); m.armed = false; }); }
    }
}
mod monitor {
    use super::*;
    pub use crate::monitor::End;
    pub fn run(_: &Display, listener: Option<&service::Listener>) -> Result<End> {
        pc(|m| {
            assert!(m.armed && m.disabled && m.mode == target());
            m.blocked = m.lock_in_game;
            m.step("monitor")?;
            guard(m.screen == 0, "Display route or device changed")?;
            if m.unplugged { m.save_stretch(); }
            if m.fail.first() == Some(&"disconnect") {
                listener.unwrap().0.set(false);
                m.step("disconnect")?;
            }
            if m.fail.first() == Some(&"route") {
                m.route_changed = true;
                m.step("route")?;
            }
            if m.fail.first() == Some(&"played") { m.fail.remove(0); }
            if m.mismatch { m.mismatch = false; return Ok(End::Mismatch); }
            m.game = false;
            Ok(End::Complete)
        })
    }
    pub fn wait_for_exit(_: &service::Listener) -> Result<()> {
        pc(|m| {
            assert!(m.mode == BASE && !m.disabled && !m.armed && m.saved.is_none());
            m.step("exit")?;
            m.game = false;
            if m.unplugged_late { m.save_stretch(); }
            if m.refuse_late { m.fail = vec!["keep"; 3]; }
            if m.fail.first() == Some(&"stretch left") { m.fail.remove(0); m.mode = target(); }
            if m.fail.first() == Some(&"mode drift") { (m.mode, m.desktop) = ([1920,1080,165,32], [1920,1080,165,32]); }
            Ok(())
        })
    }
}

#[test]
fn repeated_launches_recapture_after_mismatch() {
    pc(|m| { m.launches = vec![75,40,60]; m.mismatch = true; });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| {
        m.restored(75);
        for event in ["capture","save","arm","stretch","restore","clear","done"] {
            assert_eq!(m.events.iter().filter(|&&e| e == event).count(), 3, "{event}");
        }
        assert!(m.events.windows(3).any(|w| w == ["done","exit","ready"]));
    });
}

#[test]
fn cancellation_at_each_mutation_restores() {
    for event in ["capture","arm","brighten","disable","stretch"] {
        pc(|m| { *m = Machine::new(); m.stop_after = Some(event); });
        assert_eq!(execute(false).unwrap_err(), "Stop requested");
        pc(|m| { m.restored(60); assert!(!m.events.contains(&"monitor")); });
    }
}

#[test]
fn apply_failures_restore_without_entering_gameplay() {
    for event in ["validate","capture","save","arm","brighten","disable","stretch","monitor"] {
        pc(|m| { *m = Machine::new(); m.fail = vec![event]; });
        assert_eq!(execute(false).unwrap_err(), event);
        pc(|m| {
            m.restored(60);
            if event != "monitor" { assert!(!m.events.contains(&"monitor")); }
        });
    }
}

#[test]
fn restoration_retries_and_retains_pending_record_on_exhaustion() {
    for event in ["enable","native","restore","clear"] {
        for attempts in 1..=3 {
            pc(|m| { *m = Machine::new(); m.fail = vec![event; attempts]; });
            let outcome = execute(false);
            if attempts == 3 {
                assert!(outcome.unwrap_err().starts_with("RECOVERY PENDING"));
                assert!(journal().exists());
                assert!(execute(false).unwrap_err().starts_with("Recovery pending"));
            } else {
                outcome.unwrap();
                pc(|m| m.restored(60));
            }
        }
    }
}

#[test]
fn changed_route_blocks_mode_and_brightness_restoration() {
    pc(|m| m.fail = vec!["route"]);
    assert!(execute(false).unwrap_err().starts_with("RECOVERY PENDING"));
    pc(|m| {
        assert_eq!(m.saved, Some(60));
        assert!(!m.events.iter().any(|e| matches!(*e,"native"|"restore"|"clear")));
    });
}

#[test]
fn guard_start_failure_reports_pending_cleanup() {
    pc(|m| m.fail = vec!["arm","clear","clear","clear"]);
    assert!(execute(false).unwrap_err().starts_with("RECOVERY PENDING"));
    assert!(journal().exists());
}

#[test]
fn listener_loss_restores_then_serves_the_next_launch() {
    pc(|m| { m.launches = vec![40,60]; m.fail = vec!["disconnect"]; });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| {
        m.restored(40);
        assert_eq!(m.events.iter().filter(|&&e| e == "capture").count(), 2);
        assert!(m.events.windows(4).any(|w| w == ["clear","done","exit","ready"]));
    });
}

#[test]
fn launch_detection_recovers_from_a_lost_subscription() {
    for failures in 1..=7 {
        for name in ["ready","subscribe"] {
            pc(|m| {
                *m = Machine::new();
                m.launches = vec![75];
                // The first subscription works. Later ones are refused.
                m.fail = if name == "ready" { vec!["ready"; failures] }
                    else { [vec!["ready"], vec!["subscribe"; failures - 1]].concat() };
            });
            let error = execute(true).unwrap_err();
            pc(|m| {
                let served = m.launches.is_empty();
                assert_eq!(served, failures <= 5, "{name} {failures}: {error}");
                if served { m.restored(75); } else {
                    assert_eq!(error, name);
                    assert!(!m.events.iter().any(|e| CHANGES.contains(e)));
                }
            });
        }
    }
}

#[test]
fn repeated_interruptions_stop_detection_and_a_good_session_resets_the_count() {
    pc(|m| { m.launches = vec![60; 5]; m.fail = vec!["disable"; 5]; });
    assert!(execute(true).unwrap_err().ends_with("after three interrupted sessions"));
    pc(|m| {
        m.restored(60);
        assert_eq!(m.launches.len(), 2);
        *m = Machine::new();
        m.launches = vec![60; 6];
        m.fail = vec!["disable","disable","played","disable","disable","played"];
    });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| { m.restored(60); assert!(m.launches.is_empty() && m.fail.is_empty()); });
}

#[test]
fn panel_state_separates_refused_queries_from_changes() {
    type Case = (Panel, fn(&mut Machine));
    let cases: [Case; 6] = [
        (Panel::Disabled, |_| {}),
        (Panel::Blocked, |m| m.blocked = 1),
        (Panel::Changed, |m| m.disabled = false),
        (Panel::Changed, |m| m.route_changed = true),
        (Panel::Changed, |m| m.route_error = Some("No internal panel")),
        (Panel::Changed, |m| m.unready = 1),
    ];
    for (i, (expected, setup)) in cases.into_iter().enumerate() {
        pc(|m| *m = Machine::new());
        let display = Display::preflight().unwrap();
        pc(|m| { m.disabled = true; setup(m); });
        assert_eq!(display.panel(), expected, "case {i}");
    }
}

#[test]
fn a_locked_screen_delays_restoration_but_never_abandons_it() {
    for refused in [1, 50, 400, 100_000] {
        for fail in [vec![], vec!["monitor"]] {
            for stop in [None, Some("monitor")] {
                pc(|m| {
                    *m = Machine::new();
                    m.launches = vec![60];
                    (m.lock_in_game, m.fail, m.stop_after) = (refused, fail.clone(), stop);
                });
                let error = execute(true).unwrap_err();
                assert!(!error.starts_with("RECOVERY"), "{refused} {fail:?} {stop:?}: {error}");
                pc(|m| m.restored(60));
            }
        }
    }
    // Waiting for an unlock must not turn a changed route into an accepted one.
    pc(|m| { *m = Machine::new(); m.launches = vec![60]; m.lock_in_game = 500; m.fail = vec!["route"]; });
    assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING"));
    pc(|m| assert!(m.saved == Some(60) && !m.events.contains(&"native")));
}

#[test]
fn another_screen_delays_restoration_but_never_abandons_it() {
    for step in ["brighten","disable","stretch","monitor","enable","native","restore"] {
        for (queries, alone) in [(1, false), (400, false), (100_000, false), (400, true), (100_000, true)] {
            pc(|m| {
                *m = Machine::new();
                m.launches = vec![75,40];
                (m.plug_after, m.alone) = (Some((step, queries)), alone);
            });
            // Once it is gone, the next launch is served as usual.
            assert_eq!(execute(true).unwrap_err(), "end of script", "{step} {queries} {alone}");
            pc(|m| {
                m.restored(75);
                assert!(m.asked <= 1 && (queries == 1 || m.asked == 1), "{step} {queries} {alone}: {}", m.asked);
            });
        }
    }
    // Waiting must not turn a changed route into an accepted one.
    pc(|m| { *m = Machine::new(); m.launches = vec![60]; m.plug_after = Some(("monitor", 500)); m.route_after_screen = true; });
    assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING"));
    pc(|m| assert!(m.saved == Some(60) && !m.events.contains(&"native")));
}

#[test]
fn failed_target_read_prevents_monitoring() {
    // One failed read is retried. Failing for the whole wait is not.
    pc(|m| m.fail = vec!["read mode"]);
    execute(false).unwrap();
    pc(|m| { m.restored(60); *m = Machine::new(); m.fail = vec!["read mode"; 2000 / 60 + 1]; });
    assert_eq!(execute(false).unwrap_err(), "timeout");
    pc(|m| {
        m.restored(60);
        assert!(!m.events.contains(&"monitor"));
        assert!(m.events.windows(5).any(|w| w == ["enable","native","restore","clear","done"]));
    });
}

#[test]
fn game_exit_during_brightness_prevents_panel_disable() {
    pc(|m| { m.launches = vec![60]; m.fail = vec!["game exits"]; });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| {
        m.restored(60);
        assert!(m.events.windows(4).any(|w| w == ["clear","done","exit","ready"]));
        assert!(!m.events.contains(&"disable"));
    });
}

#[test]
fn failed_exit_observation_never_reapplies() {
    pc(|m| { m.launches = vec![40,60]; m.mismatch = true; m.fail = vec!["exit"]; });
    assert_eq!(execute(true).unwrap_err(), "exit");
    pc(|m| {
        m.restored(60);
        assert!(m.game);
        assert_eq!(m.launches, vec![40]);
        assert_eq!(m.events.last(), Some(&"exit"));
    });
}

#[test]
fn mode_drift_after_restore_blocks_ready_without_forcing_display() {
    pc(|m| { m.launches = vec![60]; m.mismatch = true; m.fail = vec!["mode drift"]; });
    assert!(execute(true).unwrap_err().starts_with("Desktop mode changed"));
    pc(|m| {
        // Neither the current nor the saved mode of the user is touched.
        assert_eq!((m.mode, m.desktop), ([1920,1080,165,32], [1920,1080,165,32]));
        assert_eq!(m.events.last(), Some(&"exit"));
        assert!(m.saved.is_none() && !m.armed);
    });
}

#[test]
fn the_native_resolution_can_be_a_profile() {
    // A thread of its own, because the profile belongs to the thread.
    std::thread::spawn(|| {
        crate::PROFILE.with(|p| p.set((BASE, 80)));
        for (unplugged, mismatch) in [(false,false),(true,false),(true,true)] {
            pc(|m| { *m = Machine::new(); m.launches = vec![75,40]; (m.unplugged, m.mismatch) = (unplugged, mismatch); });
            assert_eq!(execute(true).unwrap_err(), "end of script");
            pc(|m| m.restored(75));
        }
    }).join().unwrap();
}

// Unplugging the charger can make another tool lower the refresh rate. It then also
// saves the stretched mode as the desktop, and Windows returns to that later.
#[test]
fn a_stretch_saved_by_another_tool_never_outlives_the_game() {
    for (during, late, mismatch) in [(true,false,false),(true,false,true),(false,true,true),(true,true,true)] {
        for fail in [vec![], vec!["keep"], vec!["keep","keep"], vec!["native"], vec!["played","keep"], vec!["keep ignored"]] {
            if late && !during && !fail.is_empty() { continue }
            // A second session would hide what the first one left behind.
            for launches in [vec![75], vec![75,40]] {
                pc(|m| {
                    *m = Machine::new();
                    m.launches = launches.clone();
                    (m.unplugged, m.unplugged_late, m.mismatch, m.fail) = (during, late, mismatch, fail.clone());
                });
                assert_eq!(execute(true).unwrap_err(), "end of script", "{during} {late} {mismatch} {fail:?}");
                pc(|m| m.restored(75));
            }
        }
    }
    // The screen can also stay stretched although the right mode is saved.
    for fail in [vec!["stretch left"], vec!["stretch left","native"], vec!["stretch left","native","native"]] {
        pc(|m| { *m = Machine::new(); m.launches = vec![75]; m.mismatch = true; m.fail = fail.clone(); });
        assert_eq!(execute(true).unwrap_err(), "end of script", "{fail:?}");
        pc(|m| m.restored(75));
    }
    // And the screen is put back even when the saved mode cannot be.
    pc(|m| { *m = Machine::new(); m.launches = vec![75]; m.mismatch = true; m.unplugged_late = true; m.refuse_late = true; });
    assert!(execute(true).unwrap_err().starts_with("Windows still has the stretched mode as your desktop"));
    pc(|m| assert!(m.mode == BASE && !m.disabled && m.brightness == 75));
    // Left behind by an earlier session, it is corrected before the game is stretched.
    for fail in [vec![], vec!["keep"], vec!["keep ignored"]] {
        pc(|m| { *m = Machine::new(); m.launches = vec![75]; m.desktop = [target()[0],target()[1],60,32]; m.fail = fail.clone(); });
        assert_eq!(execute(true).unwrap_err(), "end of script", "{fail:?}");
        pc(|m| {
            m.restored(75);
            let at = |name| m.events.iter().position(|e| *e == name).unwrap();
            assert!(at("disable") < at("keep") && at("keep") < at("stretch"));
        });
    }
    // If Windows refuses to save the desktop, the record stays for another attempt.
    pc(|m| { *m = Machine::new(); m.launches = vec![60]; m.unplugged = true; m.fail = vec!["keep";3]; });
    assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING"));
    // The screen and the brightness were still put back.
    pc(|m| assert!(m.mode == BASE && !m.disabled && m.brightness == 60 && m.saved == Some(60)));
}

const CHANGES: [&str; 9] = ["keep","save","arm","brighten","disable","stretch","enable","native","restore"];

#[test]
fn unsuitable_displays_are_refused_before_any_change() {
    type Case = (&'static str, fn(&mut Machine));
    let cases: [Case; 8] = [
        ("Use only the laptop screen", |m| m.route_error = Some("Use only the laptop screen")),
        ("Unexpected topology", |m| m.route_error = Some("Unexpected topology")),
        ("No internal panel", |m| m.panel_error = Some("No internal panel")),
        ("Original panel is unavailable", |m| m.disabled = true),
        ("Set Windows to 2560 x 1600 at 165 Hz first", |m| m.mode = target()),
        ("Set Windows to 2560 x 1600 at 165 Hz first", |m| m.mode = [2560,1600,60,32]),
        ("validate", |m| m.fail = vec!["validate"]),
        ("blocked", |m| m.blocked = 5),
    ];
    for (reason, prepare) in cases {
        for watch in [false, true] {
            pc(|m| { *m = Machine::new(); m.launches = vec![60]; prepare(m); });
            let before = pc(|m| (m.mode, m.disabled, m.brightness));
            let error = execute(watch).unwrap_err();
            assert!(error.starts_with(reason), "{error}");
            pc(|m| {
                assert!(!m.events.iter().any(|e| CHANGES.contains(e)), "{reason}: {:?}", m.events);
                assert_eq!((m.mode, m.disabled, m.brightness), before);
                assert!(m.saved.is_none() && !m.armed);
            });
        }
    }
}

#[test]
fn slow_display_changes_restore_or_stay_recoverable() {
    let (mut played, mut gave_up, mut pending) = (0, 0, 0);
    for settling in 0..=260 {
        pc(|m| { *m = Machine::new(); m.settling = settling; });
        let outcome = execute(false);
        pc(|m| {
            if m.saved.is_some() {
                // Too slow even for three attempts. The record must survive.
                assert!(outcome.as_ref().unwrap_err().starts_with("RECOVERY PENDING"));
                assert_eq!(m.saved, Some(60));
                pending += 1;
            } else {
                m.restored(60);
                if m.events.contains(&"monitor") { assert!(outcome.is_ok()); played += 1; }
                else { assert_eq!(outcome, Err("timeout".into())); gave_up += 1; }
            }
        });
    }
    // Each stage was reached, and a normal driver response plays.
    assert!(played > 10 && gave_up > 10 && pending > 10, "{played} {gave_up} {pending}");
}

#[test]
fn stop_repeated_during_restoration_never_interrupts_it() {
    for event in ["monitor","enable","native","restore","clear","done"] {
        pc(|m| { *m = Machine::new(); m.launches = vec![75,40]; m.stop_after = Some(event); });
        assert_eq!(execute(true).unwrap_err(), "Stop requested");
        pc(|m| {
            m.restored(40);
            assert_eq!(m.launches, vec![75], "{event}: must not serve another launch");
            for step in ["enable","native","restore","clear","done"] {
                assert_eq!(m.events.iter().filter(|&&e| e == step).count(), 1, "{event} {step}");
            }
        });
    }
}

#[test]
fn long_mixed_sequences_always_end_restored_or_recoverable() {
    // Fixed seed, so a failure repeats exactly.
    let mut seed = 0x2545_f491_u32;
    let mut pick = move |n: u32| {
        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
        (seed % n) as usize
    };
    let faults = ["subscribe","ready","validate","capture","save","arm","brighten","disable","read mode","stretch",
        "monitor","disconnect","route","game exits","enable","native","restore","clear","exit","keep"];
    let stops = ["ready","capture","arm","brighten","disable","stretch","monitor","native","clear","done"];
    let (mut sessions, mut pending, mut told) = (0, 0, 0);
    for round in 0..3000 {
        let last = pc(|m| {
            *m = Machine::new();
            m.launches = (0..=pick(4)).map(|_| [20,40,60,75,100][pick(5)]).collect();
            m.mismatch = pick(4) == 0;
            if pick(4) == 0 { m.lock_in_game = pick(2000) as u32; }
            if pick(4) == 0 { m.plug_after = Some((faults[pick(19)], pick(2000) as u32)); m.alone = pick(2) == 0; }
            m.unplugged = pick(4) == 0;
            m.unplugged_late = pick(4) == 0;
            m.settling = pick(8) as u32;
            if pick(2) == 0 { m.fail = vec![faults[pick(20)]; 1 + pick(6)]; }
            if pick(4) == 0 { m.stop_after = Some(stops[pick(10)]); }
            (m.launches.clone(), m.fail.clone(), m.stop_after)
        });
        let error = execute(true).unwrap_err();
        pc(|m| {
            sessions += m.events.iter().filter(|&&e| e == "monitor").count();
            assert!(!m.armed, "{round} {last:?}: guard left running");
            if m.saved.is_some() {
                pending += 1;
                assert!(error.starts_with("RECOVERY PENDING"), "{round} {last:?}: {error}");
            } else {
                let refused = error.starts_with("Windows still has the stretched mode as your desktop. Set it to");
                if refused { told += 1; assert!(last.1.len() > 3 && !m.disabled, "{round} {last:?}"); }
                else { assert!(m.mode == BASE && m.desktop == BASE && !m.disabled, "{round} {last:?}: {error}"); }
                assert!(m.brightness == 60 || last.0.contains(&m.brightness), "{round} {last:?}");
            }
        });
    }
    assert!(sessions > 2000 && pending > 50 && told < 30, "{sessions} {pending} {told}");
}
