// Compile the actual session control flow with a closed set of fake I/O.
// Never import the Windows, file system, service or recovery modules here.
use super::{desktop, guard, level, target, Mode, Result, BASE, OTHER_SCREEN, SKIPPED};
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
    // Another monitor on the same route.
    replaced: bool,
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
    // What is wrong when the next game starts, and what is put right when it closes.
    at_launch: Option<fn(&mut Machine)>,
    at_exit: Option<fn(&mut Machine)>,
    // The desktop that the sessions return to, and the mode that Windows had saved before.
    base: Mode,
    usual: Mode,
    // Refresh rates at each launch, the next one last: the current and the saved one.
    rates: Vec<(u32, u32)>,
    // The display as each launch finds it. If asked to, the session returns to that.
    follow: bool,
    before: Vec<(Mode, Mode)>,
    // What a tool does after so many readings of a mode since the last launch.
    on_read: Option<(u32, fn(&mut Machine))>,
    // A mode that cannot be read, so many times.
    unreadable: Option<(&'static str, u32)>,
    told: Vec<String>,
    // The app is closing, or Windows is, from the named step on.
    leave: Option<(&'static str, u8)>,
    // Questions about brightness that fail after the monitor entry was enabled again.
    dark: u32,
    // The process list cannot be read after this step.
    unlisted_after: Option<&'static str>,
    // What another program does after so many readings of the saved mode, once the game closed.
    before_read: Option<(u32, fn(&mut Machine))>,
    // What another program does right after the named step.
    meanwhile: Option<(&'static str, fn(&mut Machine))>,
    // A mode that Windows lists but does not accept.
    refused: Option<Mode>,
    // The display when the game started, and the reasons given for leaving it alone.
    found: (Mode, Mode, u8, bool),
    skipped: Vec<String>,
}

impl Machine {
    fn new() -> Self {
        Self {
            mode: BASE, disabled: false, brightness: 60, saved: None,
            armed: false, game: false, launches: vec![], fail: vec![],
            stop_after: None, events: vec![], mismatch: false, route_changed: false,
            route_error: None, panel_error: None, replaced: false, settling: 0, unready: 0, blocked: 0, lock_in_game: 0,
            desktop: BASE, unplugged: false, unplugged_late: false, refuse_late: false, plug_after: None, screen: 0, alone: false, route_after_screen: false, asked: 0,
            at_launch: None, at_exit: None, meanwhile: None, base: BASE, usual: BASE, rates: vec![], follow: false, before: vec![], on_read: None, unreadable: None, told: vec![], leave: None, dark: 0, before_read: None, unlisted_after: None, refused: None, found: (BASE, BASE, 60, false), skipped: vec![],
        }
    }
    fn save_stretch(&mut self) { self.desktop = [target()[0], target()[1], 60, 32]; self.mode = self.desktop; }
    fn step(&mut self, name: &'static str) -> Result<()> {
        self.events.push(name);
        if let Some((_, queries)) = self.plug_after.take_if(|(step, _)| *step == name) { self.screen = queries; }
        if let Some((_, change)) = self.meanwhile.take_if(|(step, _)| *step == name) { change(self); }
        if self.fail.first() == Some(&name) {
            self.fail.remove(0);
            return Err(name.into());
        }
        Ok(())
    }
    // Before every answer about a mode, so that a change falls between any two of them.
    fn read(&mut self, what: &str) -> Result<()> {
        if self.events.contains(&"ready") {
            if let Some((left, change)) = self.on_read {
                self.on_read = if left == 0 { change(self); None } else { Some((left - 1, change)) };
            }
        }
        if let Some((_, left)) = self.unreadable.as_mut().filter(|(which, left)| *which == what && *left > 0) {
            *left -= 1;
            return Err(format!("Cannot read {what}"));
        }
        Ok(())
    }
    // A power tool changes the refresh rate and saves whatever is on the screen.
    fn charger(&mut self, hz: u32) {
        self.mode[2] = hz;
        self.desktop = self.mode;
        // Until the session has checked its desktop, it can still choose this one.
        if self.follow && !self.latest().contains(&"validate") { (self.base, self.usual) = (self.mode, self.desktop); }
        // A launch that is left alone later keeps this.
        if self.saved.is_none() || !self.armed { self.found = self.display(); }
    }
    fn stopping(&self) -> bool { self.stop_after.is_some_and(|s| self.events.contains(&s)) || self.leaving() != 0 }
    fn leaving(&self) -> u8 { self.leave.map_or(0, |(step, why)| if self.events.contains(&step) { why } else { 0 }) }
    fn latest_or_all(&self) -> &[&'static str] { &self.events[self.events.iter().rposition(|&e| e == "ready").unwrap_or(0)..] }
    fn display(&self) -> (Mode, Mode, u8, bool) { (self.mode, self.desktop, self.brightness, self.disabled) }
    // Everything since the last launch was detected.
    fn latest(&self) -> &[&'static str] {
        &self.events[self.events.iter().rposition(|&e| e == "ready").unwrap()..]
    }
    fn restored(&self, brightness: u8) {
        assert_eq!((self.mode, self.desktop), (self.base, self.usual));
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
    if message.as_ref().starts_with(BACK) { pc(|m| m.told.push(message.as_ref().into())); }
    if let Some(reason) = message.as_ref().strip_prefix(SKIPPED) { pc(|m| m.skipped.push(reason.into())); }
}
fn pause(_: u64) {}
fn check_stop() -> Result<()> {
    pc(|m| guard(!m.stopping(), "Stop requested"))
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
    fn exists(&self) -> bool { self.try_exists().unwrap() }
    fn try_exists(&self) -> Result<bool> { pc(|m| Ok(m.saved.is_some())) }
}
mod fs {
    use super::*;
    pub fn remove_file(_: Journal) -> Result<()> {
        pc(|m| {
            assert!(!m.disabled && !m.route_changed);
            // The refresh rate can change after a restoration, and a game that is still
            // open can use its own mode. What Windows goes back to is never the stretch.
            assert!(m.game || m.mode[..2] == m.base[..2]);
            assert!(m.desktop[..2] != target()[..2] || target()[..2] == m.base[..2]);
            // Beside an open game only if nothing was changed, or if Windows is signing out.
            let untouched = !m.latest_or_all().iter().any(|e| CHANGES[3..].contains(e));
            assert!(!m.game || untouched || m.leaving() == win::SIGN_OUT, "record removed beside an open game");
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
    pub use crate::win::{QUIT, SIGN_OUT};
    pub fn leaving() -> u8 { pc(|m| m.leaving()) }
    pub struct Lock;
    pub fn arm() -> Result<Lock> { Ok(Lock) }
    pub struct Path(bool);
    impl Path {
        pub fn same(&self, other: &Self) -> bool { self.0 == other.0 }
        pub fn panel(&self) -> Result<String> {
            pc(|m| m.panel_error.map_or(Ok(if m.replaced { "other" } else { "fake" }.into()), |e| Err(e.into())))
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
    pub fn game() -> Result<(bool,bool)> {
        pc(|m| { guard(!m.unlisted_after.is_some_and(|s| m.events.contains(&s)), "Cannot list processes")?; Ok((m.game,m.game)) })
    }
    pub fn current() -> Result<Mode> {
        pc(|m| {
            m.read("desktop")?;
            if m.mode != m.base && m.fail.first() == Some(&"read mode") {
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
    pub fn saved() -> Result<Mode> {
        pc(|m| {
            m.read("the saved desktop")?;
            if m.events.contains(&"exit") {
                if let Some((left, change)) = m.before_read {
                    m.before_read = if left == 0 { change(m); None } else { Some((left - 1, change)) };
                }
            }
            Ok(m.desktop)
        })
    }
    pub fn keep(mode: Mode,_:&Path,_:&str,_:Mode) -> Result<()> {
        pc(|m| { assert_eq!(mode, m.usual);
            assert!(m.saved.is_some() && m.armed && m.desktop[..2] == target()[..2], "only the own stretch is replaced");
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
    pub fn change(mode: Mode, on: Option<&Path>) -> Result<()> {
        pc(|m| {
            if on.is_none() { guard(m.refused != Some(mode), "not offered")?; return m.step("validate"); }
            // After the game has closed, a healthy desktop may be put back once more.
            assert!((m.disabled == (mode != m.base) || target() == m.base) && (m.armed && m.saved.is_some() || mode == m.base && !m.game));
            m.step(if mode == m.base {"native"} else {"stretch"})?;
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
    pub fn ready(_: &str) -> bool { pc(|m| { m.dark = m.dark.saturating_sub(1); m.dark == 0 }) }
    pub fn set(_: &str, value: u8) -> Result<()> {
        pc(|m| {
            if m.dark > 0 && m.events.contains(&"enable") { return Err("No active brightness interface for this panel".into()); }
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
                if let Some(change) = m.at_launch.take() { change(m); }
                if let Some((now, saved)) = m.rates.pop() {
                    assert_eq!((&m.mode[..2], &m.desktop[..2]), (&m.base[..2], &m.base[..2]), "left by the session before");
                    (m.mode[2], m.desktop[2]) = (now, saved);
                    (m.base, m.usual) = (m.mode, m.desktop);
                }
                if m.follow { (m.base, m.usual) = (m.mode, m.desktop); }
                m.before.push((m.mode, m.desktop));
                m.game = true;
                m.found = m.display();
                Ok(())
            })
        }
    }
}
mod recovery {
    use super::*;
    #[derive(Clone, PartialEq)]
    pub struct Snapshot(u8);
    pub fn load() -> Result<Snapshot> { pc(|m| m.saved.map(Snapshot).ok_or("not found".into())) }
    pub fn save(record: &Snapshot) -> Result<()> {
        pc(|m| {
            assert!(m.saved.is_none());
            assert_eq!(record.0, m.brightness);
            // The real record takes its desktop from here.
            assert_eq!(desktop(), m.base);
            m.step("save")?;
            m.saved = Some(record.0);
            Ok(())
        })
    }
    impl Snapshot {
        pub fn capture(_: String, value: Option<u8>, _:Mode) -> Self { Self(value.unwrap_or_else(||pc(|m|m.brightness))) }
    }
    pub struct Watchdog;
    impl Watchdog {
        pub fn start() -> Result<Self> {
            pc(|m| {
                assert!(m.saved.is_some());
                m.step("arm")?;
                // The real helper compares both modes with the record before it agrees.
                guard(!m.follow || (m.mode, m.desktop) == (m.base, m.usual), "Panel changed before guard startup")?;
                m.armed = true;
                Ok(Self)
            })
        }
        pub fn done(self) { pc(|m| { m.events.push("done"); m.armed = false; }); }
        pub fn hand_over(self) { pc(|m| { assert!(m.saved.is_some()); m.events.push("handed"); }); }
    }
}
mod monitor {
    use super::*;
    pub use crate::monitor::End;
    pub fn run(_: &Display, listener: Option<&service::Listener>) -> Result<End> {
        if pc(|m| m.fail.first() == Some(&"panic")) {
            pc(|m| m.fail.remove(0));
            std::panic::resume_unwind(Box::new(()));
        }
        pc(|m| {
            assert!(m.armed && m.disabled && m.mode == target());
            m.blocked = m.lock_in_game;
            m.step("monitor")?;
            guard(m.screen == 0, "Display route or device changed")?;
            if m.unplugged { m.save_stretch(); }
            if m.fail.first() == Some(&"disconnect") {
                m.fail.remove(0);
                listener.unwrap().0.set(false);
            }
            if m.fail.first() == Some(&"route") {
                m.route_changed = true;
                m.step("route")?;
            }
            if m.fail.first() == Some(&"played") { m.fail.remove(0); }
            guard(!m.stopping(), "Stop requested")?;
            if m.mismatch { m.mismatch = false; return Ok(End::Mismatch); }
            m.game = false;
            Ok(End::Complete)
        })
    }
    // Ok only when the game has closed, and an error only from stop, like the real one.
    pub fn wait_for_exit(_: Option<&service::Listener>, mut stop: impl FnMut() -> Result<()>) -> Result<()> {
        stop()?;
        if pc(|m| m.armed) {
            pc(|m| {
                assert!(m.mode == m.base && !m.disabled && m.saved.is_some());
                let _ = m.step("wait");
                if m.fail.first() == Some(&"own mode") { m.fail.remove(0); m.mode = [1920,1080,165,32]; }
            });
            stop()?;
        }
        pc(|m| {
            if !m.armed {
                // This launch was left alone, so the display is as the game found it.
                assert!(m.game && m.saved.is_none() && m.display() == m.found);
                assert!(!m.latest().iter().any(|e| matches!(*e, "keep"|"brighten"|"disable"|"stretch"|"enable"|"native")));
                m.step("skip")?;
                m.game = false;
                if let Some(change) = m.at_exit.take() { change(m); }
                return Ok(());
            }
            m.game = false;
            // From a mode of its own, Windows goes back to the one that it has saved.
            if m.mode != m.base { m.mode = m.desktop; }
            let _ = m.step("exit");
            if m.fail.first()==Some(&"lost route"){ m.route_changed=true; m.save_stretch(); }
            if m.unplugged_late { m.save_stretch(); }
            // On battery another tool lowers the refresh rate of the restored desktop.
            if m.fail.first() == Some(&"rate") { m.fail.remove(0); (m.mode[2], m.desktop[2]) = (60, 60); }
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
        assert!(m.events.windows(3).any(|w| w == ["clear","done","ready"]));
    });
}

#[test]
fn cancellation_at_each_mutation_restores() {
    for event in ["capture","arm","brighten","disable","stretch"] {
        for watch in [false, true] {
            pc(|m| { *m = Machine::new(); m.launches = vec![60]; m.stop_after = Some(event); });
            assert_eq!(execute(watch).unwrap_err(), "Stop requested");
            // Nor is a stop mistaken for a launch that cannot be served.
            pc(|m| { m.restored(60); assert!(!m.events.iter().any(|e| matches!(*e, "monitor"|"skip"))); });
        }
    }
}

#[test]
fn apply_failures_restore_without_entering_gameplay() {
    for event in ["validate","save","arm","brighten","disable","stretch","monitor"] {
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
fn the_next_launch_is_served_after_an_interruption_or_a_lost_subscription() {
    // Without a subscription the game goes on. Any other failure waits for it to close.
    for (fault, waited) in [("monitor", true),("disconnect", false)] {
        pc(|m| { *m = Machine::new(); m.launches = vec![40,60]; m.fail = vec![fault]; });
        assert_eq!(execute(true).unwrap_err(), "end of script");
        pc(|m| {
            m.restored(40);
            assert_eq!(m.events.iter().filter(|&&e| e == "capture").count(), 2);
            assert_eq!(m.events.windows(4).any(|w| w == ["exit","clear","done","ready"]), waited, "{fault}");
        });
    }
}

#[test]
fn detection_can_start_again_after_a_panic_in_a_session() {
    pc(|m| { m.launches = vec![60]; m.fail = vec!["panic"]; });
    assert!(std::panic::catch_unwind(|| execute(true)).is_err());
    // The display is back. The record stays for the helper, which clears it after the game.
    assert!(journal().exists());
    pc(|m| {
        assert!(m.mode == BASE && !m.disabled && m.brightness == 60);
        *m = Machine::new();
        m.launches = vec![40];
    });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| { m.restored(40); assert!(m.launches.is_empty()); });
}

#[test]
fn launch_detection_recovers_from_a_lost_subscription() {
    for failures in 1..=7 {
        for (name, first) in [("ready", true),("subscribe", true),("subscribe", false)] {
            pc(|m| {
                *m = Machine::new();
                m.launches = vec![75];
                // The first subscription works and later ones are refused, or none works
                // at first, for example right after sign-in.
                m.fail = if name == "subscribe" && first { [vec!["ready"], vec!["subscribe"; failures - 1]].concat() }
                    else { vec![name; failures] };
            });
            let error = execute(true).unwrap_err();
            pc(|m| {
                let served = m.launches.is_empty();
                assert_eq!(served, failures <= 5, "{name} {first} {failures}: {error}");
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
        (Panel::Unknown, |m| m.unready = 1),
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
        assert!(m.events.windows(4).any(|w| w == ["exit","clear","done","ready"]));
        assert!(!m.events.contains(&"disable"));
    });
}

// How a session can end while the game is still open.
const EARLY: [(&str, fn(&mut Machine)); 4] = [
    ("mismatch", |m| m.mismatch = true),
    ("failure", |m| m.fail = vec!["monitor"]),
    ("stop", |m| m.stop_after = Some("monitor")),
    ("stop while waiting", |m| (m.mismatch, m.stop_after) = (true, Some("wait"))),
];

#[test]
fn the_record_outlives_the_game_however_the_session_ends() {
    // The player goes back to the game, and a tool saves the stretch that it shows.
    for late in [false, true] {
        for (name, end) in EARLY {
            pc(|m| { *m = Machine::new(); m.launches = vec![75,40]; end(m); m.unplugged_late = late; });
            let error = execute(true).unwrap_err();
            let stopped = name.starts_with("stop");
            assert_eq!(error, if stopped { "Stop requested" } else { "end of script" }, "{name}");
            pc(|m| {
                m.restored(if stopped { 40 } else { 75 });
                assert_eq!(m.launches.len(), stopped as usize, "{name}: a stop serves no further launch");
                let at = |step| m.events.iter().position(|&e| e == step).unwrap();
                // Restored at once. Record and helper go last.
                assert!(at("restore") < at("wait") && at("exit") < at("clear") && at("clear") < at("done"), "{name}");
                assert_eq!(m.events.contains(&"keep"), late, "{name}");
            });
        }
    }
}

#[test]
fn a_stop_during_the_wait_comes_before_the_reason_of_the_interruption() {
    // Otherwise a third interruption would be reported instead of the stop.
    pc(|m| { m.game = true; m.fail = vec!["monitor"]; m.stop_after = Some("wait"); });
    assert_eq!(session(Some(&service::Listener(std::cell::Cell::new(true))), BASE, &mut { BASE }), Err("Stop requested".into()));
    pc(|m| m.restored(60));
}

#[test]
fn quitting_beside_an_open_game_leaves_the_rest_to_the_helper() {
    for (name, end) in EARLY {
        for step in ["monitor", "native", "wait"] {
            pc(|m| { *m = Machine::new(); m.launches = vec![75,40]; end(m); m.leave = Some((step, win::QUIT)); });
            assert_eq!(execute(true).unwrap_err(), HANDED, "{name} {step}");
            pc(|m| {
                assert_eq!((m.display(), m.saved, m.armed, m.game), ((BASE, BASE, 40, false), Some(40), true, true), "{name} {step}");
                assert!(m.events.last() == Some(&"handed") && !m.events.contains(&"clear"), "{name} {step}");
            });
        }
    }
    // Nothing is left to do once the game has closed.
    for why in [win::QUIT, win::SIGN_OUT] {
        pc(|m| { *m = Machine::new(); m.launches = vec![75,40]; m.leave = Some(("enable", why)); });
        assert_eq!(execute(true).unwrap_err(), "Stop requested");
        pc(|m| { m.restored(40); assert!(!m.events.contains(&"wait")); });
    }
}

#[test]
fn signing_out_beside_an_open_game_leaves_no_false_record() {
    for (name, end) in EARLY {
        for step in ["monitor", "native", "wait"] {
            pc(|m| { *m = Machine::new(); m.launches = vec![75,40]; end(m); m.leave = Some((step, win::SIGN_OUT)); });
            assert_eq!(execute(true).unwrap_err(), "Stop requested", "{name} {step}");
            pc(|m| { m.restored(40); assert!(m.game && m.events.ends_with(&["clear","done"]), "{name} {step}"); });
        }
    }
    // A stretch that is saved by then would be the desktop after the next sign-in.
    pc(|m| {
        *m = Machine::new();
        (m.launches, m.mismatch, m.leave) = (vec![60], true, Some(("wait", win::SIGN_OUT)));
        m.meanwhile = Some(("wait", |m| m.save_stretch()));
    });
    assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING"));
    pc(|m| assert!(m.saved == Some(60) && !m.events.contains(&"keep")));
}

#[test]
fn a_preview_only_ends_at_once_if_the_game_is_certainly_closed() {
    for unsure in [(|m| m.meanwhile = Some(("enable", |m| m.game = true))) as fn(&mut Machine), |m| m.unlisted_after = Some("monitor")] {
        pc(|m| { *m = Machine::new(); unsure(m); });
        execute(false).unwrap();
        pc(|m| { m.restored(60); assert!(m.events.ends_with(&["restore","wait","exit","clear","done"]), "{:?}", m.events); });
    }
    pc(|m| *m = Machine::new());
    execute(false).unwrap();
    pc(|m| assert!(m.events.ends_with(&["restore","clear","done"])));
}

#[test]
fn a_display_that_is_busy_when_the_game_closes_is_waited_for() {
    // About two seconds without a route, a locked PC and another screen.
    for busy in [(|m| m.unready = 35) as fn(&mut Machine), |m| m.blocked = 5000, |m| m.screen = 5000] {
        for (name, end) in EARLY {
            pc(|m| { *m = Machine::new(); m.launches = vec![75,40]; end(m); m.meanwhile = Some(("exit", busy)); });
            let error = execute(true).unwrap_err();
            assert!(!error.starts_with("RECOVERY"), "{name}: {error}");
            pc(|m| assert!(m.saved.is_none() && !m.armed && m.display().1 == BASE, "{name}"));
        }
    }
}

#[test]
fn a_mode_saved_during_the_last_checks_is_still_corrected() {
    // The last of these comes after the desktop was settled and before the record goes.
    for reads in 0..=2 {
        pc(|m| { *m = Machine::new(); m.launches = vec![75]; m.mismatch = true; m.before_read = Some((reads, |m| m.save_stretch())); });
        assert_eq!(execute(true).unwrap_err(), "end of script", "{reads}");
        pc(|m| m.restored(75));
    }
}

#[test]
fn a_record_written_by_another_session_is_never_removed() {
    for step in ["monitor", "restore", "exit"] {
        for mismatch in [false, true] {
            if step == "exit" && !mismatch { continue; }
            pc(|m| {
                *m = Machine::new();
                (m.launches, m.mismatch) = (vec![60], mismatch);
                m.meanwhile = Some((step, |m| m.saved = Some(99)));
            });
            // The brightness written back is compared with the record by the fake.
            let error = execute(true).unwrap_err();
            assert!(error.starts_with("RECOVERY PENDING: Recovery record changed"), "{step}: {error}");
            pc(|m| assert!(m.saved == Some(99) && m.display() == (BASE, BASE, 60, false), "{step}"));
        }
    }
}

#[test]
fn brightness_may_come_back_late() {
    for dark in [1, 20, 60] {
        pc(|m| { *m = Machine::new(); m.launches = vec![75]; m.dark = dark; });
        assert_eq!(execute(true).unwrap_err(), "end of script", "{dark}");
        pc(|m| m.restored(75));
    }
    // If it never does, everything else is normal and the record keeps the value.
    pc(|m| { *m = Machine::new(); m.launches = vec![75]; m.dark = 100_000; });
    assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING: No active brightness interface"));
    pc(|m| assert_eq!((m.mode, m.desktop, m.disabled, m.saved), (BASE, BASE, false, Some(75))));
}

#[test]
fn a_session_goes_on_without_a_brightness_that_cannot_be_read() {
    for watch in [false, true] {
        pc(|m| { *m = Machine::new(); m.launches = vec![60]; m.fail = vec!["capture"]; });
        assert_eq!(execute(watch), if watch { Err("end of script".into()) } else { Ok(()) });
        pc(|m| {
            m.restored(60);
            assert!(m.skipped.is_empty() && m.events.contains(&"monitor"));
            assert!(!m.events.iter().any(|e| matches!(*e, "brighten"|"restore")), "{:?}", m.events);
        });
    }
    // Only that session. The next one reads it again.
    pc(|m| { *m = Machine::new(); m.launches = vec![75,40]; m.fail = vec!["capture"]; });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| { m.restored(75); assert_eq!(m.events.iter().filter(|e| **e == "brighten").count(), 1); });
    // A stop still stops, and nothing has been written by then.
    pc(|m| { *m = Machine::new(); m.launches = vec![60]; m.fail = vec!["capture"]; m.stop_after = Some("capture"); });
    assert_eq!(execute(true).unwrap_err(), "Stop requested");
    pc(|m| { assert!(m.skipped.is_empty(), "A stop is not a skipped launch"); m.restored(60); assert!(!m.events.iter().any(|e| CHANGES.contains(e))); });
}

#[test]
fn a_helper_that_cannot_start_forces_no_mode() {
    // Nothing was changed, so what somebody else has chosen meanwhile stays.
    let chosen: [fn(&mut Machine); 2] = [
        |m| { (m.mode, m.desktop) = ([2560,1600,60,32], [2560,1600,60,32]); m.found = m.display(); },
        |m| { (m.mode, m.desktop) = ([1920,1080,165,32], [1920,1080,165,32]); m.found = m.display(); },
    ];
    for change in chosen {
        pc(|m| {
            *m = Machine::new();
            (m.launches, m.fail) = (vec![60], vec!["arm"]);
            m.meanwhile = Some(("save", change));
        });
        assert_eq!(execute(true).unwrap_err(), "end of script");
        pc(|m| {
            assert!(m.mode != BASE && m.mode == m.desktop && m.saved.is_none() && !m.armed && m.skipped[0].starts_with("arm."));
            assert!(!m.events.iter().any(|e| matches!(*e, "native"|"keep"|"restore"|"enable")), "{:?}", m.events);
        });
        assert!(!win::ACTIVE.load(Ordering::SeqCst));
    }
}

#[test]
fn sessions_follow_the_desktop_they_were_started_with() {
    std::thread::spawn(|| {
        let base = [1920,1080,60,32];
        crate::select_desktop(base).unwrap();
        crate::PROFILE.with(|p| p.set(([1440,1080,165,32], 80)));
        for (name, end) in EARLY {
            pc(|m| {
                *m = Machine::new();
                (m.base, m.usual, m.mode, m.desktop, m.launches) = (base, base, base, base, vec![75,40]);
                end(m);
                m.unplugged_late = true;
            });
            assert!(!execute(true).unwrap_err().starts_with("RECOVERY"), "{name}");
            pc(|m| m.restored(m.brightness));
        }
    }).join().unwrap();
}

#[test]
fn sizes_that_do_not_fit_are_refused_by_the_session_itself() {
    std::thread::spawn(|| {
        // Windows would offer all of these.
        for wide in [[3000,1600,165,32], [2560,2000,165,32], [320,200,165,32]] {
            crate::PROFILE.with(|p| p.set((wide, 80)));
            pc(|m| *m = Machine::new());
            assert!(execute(false).unwrap_err().starts_with("Choose a mode"), "{wide:?}");
            pc(|m| assert!(!m.events.iter().any(|e| CHANGES.contains(e))));
        }
    }).join().unwrap();
    for saved in [[1600,2560,165,32], [2560,1600,165,16], [640,480,60,32]] {
        pc(|m| { *m = Machine::new(); m.desktop = saved; });
        assert!(execute(false).unwrap_err().starts_with("Windows saved the game resolution"), "{saved:?}");
        pc(|m| assert!(!m.events.iter().any(|e| CHANGES.contains(e)) && m.desktop == saved));
    }
}

#[test]
fn mode_drift_after_restore_blocks_ready_without_forcing_display() {
    pc(|m| { m.launches = vec![60]; m.mismatch = true; m.fail = vec!["mode drift"]; });
    assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING: Desktop mode changed"));
    pc(|m| {
        // Neither the current nor the saved mode of the user is touched.
        assert_eq!((m.mode, m.desktop), ([1920,1080,165,32], [1920,1080,165,32]));
        assert_eq!(m.events.last(), Some(&"done"));
        assert!(m.saved.is_some() && !m.armed);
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
            pc(|m| {
                assert_eq!(m.mode,BASE);
                assert_eq!(m.desktop,if unplugged{[2560,1600,60,32]}else{BASE});
                assert_eq!(m.brightness,75);
                assert!(!m.disabled && !m.armed && m.saved.is_none());
            });
        }
    }).join().unwrap();
}

// Unplugging the charger can make another tool lower the refresh rate. It then also
// saves the stretched mode as the desktop, and Windows returns to that later.
#[test]
fn a_stretch_saved_by_another_tool_never_outlives_the_game() {
    for (during, late, mismatch) in [(true,false,false),(true,false,true),(false,true,true),(true,true,true)] {
        for fail in [vec![], vec!["keep"], vec!["keep","keep"], vec!["native"], vec!["played","keep"], vec!["keep ignored"]] {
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
    assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING"));
    pc(|m| assert!(m.mode == BASE && !m.disabled && m.brightness == 75));
    // A matching mode saved before this session has no proof of ownership.
    pc(|m| { *m = Machine::new(); m.desktop = [target()[0],target()[1],60,32]; });
    assert!(execute(true).unwrap_err().starts_with("Windows saved the game resolution as your desktop"));
    pc(|m|assert!(!m.events.contains(&"keep")));
    // If Windows refuses to save the desktop, the record stays for another attempt.
    pc(|m| { *m = Machine::new(); m.launches = vec![60]; m.unplugged = true; m.fail = vec!["keep";3]; });
    assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING"));
    // The screen and the brightness were still put back.
    pc(|m| assert!(m.mode == BASE && !m.disabled && m.brightness == 60 && m.saved == Some(60)));
    // That is reported at once, also while the game is still open.
    for fail in ["keep", "keep ignored"] {
        pc(|m| { *m = Machine::new(); m.launches = vec![60]; (m.unplugged, m.mismatch) = (true, true); m.fail = vec![fail;3]; });
        assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING"), "{fail}");
        pc(|m| assert!(!m.events.contains(&"exit") && m.saved == Some(60), "{fail}"));
    }
}

#[test]
fn the_record_outlives_a_desktop_that_is_not_normal() {
    type Case = (bool, fn(&mut Machine), bool);
    let cases: [Case; 6] = [
        (false, |_| (), true),
        (false, |m| m.mode = target(), false),
        (false, |m| m.mode = [1920,1080,165,32], false),
        (false, |m| m.desktop = target(), false),
        // A game that is still open may use a mode of its own, but Windows must not save it.
        (true, |m| m.mode = target(), true),
        (true, |m| m.desktop = target(), false),
    ];
    for (i, (playing, change, cleared)) in cases.into_iter().enumerate() {
        pc(|m| { *m = Machine::new(); (m.saved, m.armed, m.game) = (Some(60), true, playing); change(m); });
        let display = Display { path: win::route().unwrap(), id: "fake".into(), brightness: Some(60), saved: BASE, stretch: Some(target()), record: recovery::load().ok(), replaced: Default::default() };
        assert_eq!(display.clear(playing).is_ok(), cleared, "{i}");
        pc(|m| assert_eq!(m.saved.is_none(), cleared, "{i}"));
    }
}

#[test]
fn a_desktop_saved_by_someone_else_during_preparation_is_kept() {
    pc(|m| { m.launches = vec![60]; m.meanwhile = Some(("disable", |m| m.desktop = [1920,1080,60,32])); });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| {
        assert_eq!((m.mode, m.desktop, m.brightness), (BASE, [1920,1080,60,32], 60));
        assert!(!m.disabled && !m.armed && m.saved.is_none());
        assert!(!m.events.contains(&"stretch") && !m.events.contains(&"keep"));
    });
}

#[test]
fn both_modes_are_tested_before_anything_changes() {
    for refused in [BASE, target()] {
        pc(|m| { *m = Machine::new(); m.refused = Some(refused); });
        assert_eq!(execute(false).unwrap_err(), "not offered");
        pc(|m| { m.restored(60); assert!(!m.events.iter().any(|e| CHANGES.contains(e))); });
    }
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
        ("Set Windows to 2560 x 1600 at 165 Hz first. It is now 2320 x 1600 at 165 Hz", |m| m.mode = target()),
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
        "monitor","disconnect","route","game exits","enable","native","restore","clear","ready","keep"];
    let stops = ["ready","capture","arm","brighten","disable","stretch","monitor","native","clear","done"];
    let (mut sessions, mut pending, mut skipped, mut handed) = (0, 0, 0, 0);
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
            if pick(6) == 0 { m.leave = Some((stops[pick(10)], 1 + pick(2) as u8)); }
            (m.launches.clone(), m.fail.clone(), m.stop_after)
        });
        let error = execute(true).unwrap_err();
        pc(|m| {
            sessions += m.events.iter().filter(|&&e| e == "monitor").count();
            skipped += m.events.iter().filter(|&&e| e == "skip").count();
            assert_eq!(m.armed, error == HANDED, "{round} {last:?}: guard left running");
            if m.armed {
                handed += 1;
                assert!(m.saved.is_some() && m.mode == BASE && m.desktop == BASE && !m.disabled, "{round} {last:?}");
            } else if m.saved.is_some() {
                pending += 1;
                assert!(error.starts_with("RECOVERY PENDING"), "{round} {last:?}: {error}");
            } else {
                assert!(m.mode == BASE && m.desktop == BASE && !m.disabled, "{round} {last:?}: {error}");
                assert!(m.brightness == 60 || last.0.contains(&m.brightness), "{round} {last:?}");
            }
        });
    }
    assert!(sessions > 2000 && pending > 50 && skipped > 100 && handed > 20, "{sessions} {pending} {skipped} {handed}");
}

#[test]
fn unrelated_saved_refresh_is_not_overwritten(){
    let saved=[2560,1600,60,32];
    pc(|m| {m.desktop=saved;m.launches=vec![60];});
    assert_eq!(execute(true).unwrap_err(),"end of script");
    pc(|m| {assert_eq!(m.desktop,saved);assert!(!m.events.contains(&"keep"));});
}

#[test]
fn optional_brightness_skips_wmi(){
    crate::PROFILE.with(|p|p.set((target(),0)));
    pc(|m| m.launches=vec![60]);
    assert_eq!(execute(true).unwrap_err(),"end of script");
    pc(|m|assert!(!m.events.contains(&"brighten") && !m.events.contains(&"restore")));
}

// Every reason for which a detected launch cannot be served, before anything changed.
// The fake listener and wait_for_exit check that the display is left as it was.
const UNFIT: [(&str, fn(&mut Machine)); 11] = [
    ("The desktop is at 60 Hz, but Windows has 2560 x 1600 at 165 Hz saved", |m| m.mode[2] = 60),
    ("Set Windows to 2560 x 1600 at 165 Hz first. It is now 1920 x 1080", |m| m.mode = [1920,1080,165,32]),
    ("Windows saved the game resolution", |m| m.desktop = target()),
    ("Use only the laptop screen", |m| m.route_error = Some("Use only the laptop screen")),
    ("Unexpected topology", |m| m.route_error = Some("Unexpected topology")),
    ("No internal panel", |m| m.panel_error = Some("No internal panel")),
    ("Original panel is unavailable", |m| m.disabled = true),
    ("blocked", |m| m.blocked = 5),
    ("validate", |m| m.fail = vec!["validate"]),
    ("save", |m| m.fail = vec!["save"]),
    ("arm", |m| m.fail = vec!["arm"]),
];
fn put_right(m: &mut Machine) {
    (m.mode, m.desktop, m.disabled) = (BASE, BASE, false);
    (m.route_error, m.panel_error, m.blocked) = (None, None, 0);
}

#[test]
fn a_launch_that_cannot_be_served_is_left_alone_and_the_next_one_is_served() {
    for (reason, problem) in UNFIT {
        pc(|m| {
            *m = Machine::new();
            m.launches = vec![75,40];
            m.at_launch = Some(problem);
            m.at_exit = Some(put_right);
        });
        assert_eq!(execute(true).unwrap_err(), "end of script", "{reason}");
        pc(|m| {
            m.restored(75);
            assert!(matches!(&m.skipped[..], [said] if said.starts_with(reason) && said.ends_with('.') && !said.contains("..")), "{reason}: {:?}", m.skipped);
            for event in ["skip","stretch","monitor"] {
                assert_eq!(m.events.iter().filter(|&&e| e == event).count(), 1, "{reason}: {event}");
            }
        });
    }
}

#[test]
fn launches_are_skipped_for_as_long_as_the_display_does_not_fit() {
    // A program holds another refresh rate for a whole evening. Three interruptions end detection, this never does.
    pc(|m| { m.launches = vec![60; 20]; m.at_launch = Some(|m| m.mode[2] = 60); });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| {
        assert_eq!((m.skipped.len(), m.mode), (20, [2560,1600,60,32]));
        assert!(!m.events.iter().any(|e| CHANGES.contains(e)));
    });
}

#[test]
fn a_skipped_launch_still_obeys_the_stop() {
    pc(|m| {
        m.launches = vec![75,60];
        m.at_launch = Some(|m| m.mode[2] = 60);
        m.at_exit = Some(put_right);
        m.stop_after = Some("skip");
    });
    assert_eq!(execute(true).unwrap_err(), "Stop requested");
    pc(|m| assert_eq!((m.latest(), m.launches.len()), (&["ready","skip"][..], 1)));
}

#[test]
fn a_record_left_behind_ends_detection_instead_of_skipping() {
    // The guard cannot start, and the record cannot be removed again either.
    pc(|m| { m.launches = vec![60; 2]; m.fail = vec!["arm","clear","clear","clear"]; });
    assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING"));
    pc(|m| assert!(m.saved.is_some() && m.skipped.is_empty() && m.launches.len() == 1));
}

#[test]
fn a_start_beside_an_open_game_is_refused() {
    // The display may be in a mode of that game, so nothing can be learned from it.
    for watch in [false, true] {
        pc(|m| { *m = Machine::new(); m.game = true; m.launches = vec![60]; });
        assert!(execute(watch).unwrap_err().starts_with("Close VALORANT"));
        pc(|m| assert!(m.events.is_empty()));
    }
}

#[test]
fn a_manual_start_is_as_strict_as_before() {
    for (mut reason, problem) in UNFIT.into_iter().take(9) {
        // Only a launch chooses between refresh rates. Start takes the one that the dashboard has read.
        if reason.starts_with("The desktop is at") { reason = "Set Windows to 2560 x 1600 at 165 Hz first. It is now 2560 x 1600 at 60 Hz"; }
        pc(|m| { *m = Machine::new(); m.launches = vec![60]; problem(m); });
        assert!(execute(true).unwrap_err().starts_with(reason), "{reason}");
        pc(|m| assert!(m.skipped.is_empty() && m.launches.len() == 1 && !m.events.iter().any(|e| CHANGES.contains(e))));
    }
}

#[test]
fn a_game_with_a_mode_of_its_own_does_not_hold_up_the_end() {
    for leave in [None, Some(("wait", win::SIGN_OUT))] {
        pc(|m| { *m = Machine::new(); m.launches = vec![40,60]; (m.mismatch, m.fail) = (true, vec!["own mode"]); m.stop_after = Some("wait"); m.leave = leave; });
        assert_eq!(execute(true).unwrap_err(), "Stop requested");
        // The mode belongs to the game. Windows leaves it for the saved one when it closes.
        let mode = if leave.is_some() { [1920,1080,165,32] } else { BASE };
        pc(|m| assert_eq!((m.mode, m.desktop, m.saved, m.armed), (mode, BASE, None, false)));
    }
}

#[test]
fn a_lower_refresh_rate_after_the_game_is_left_for_the_next_launch() {
    pc(|m| {
        m.launches = vec![75,60,40];
        (m.mismatch, m.fail) = (true, vec!["rate"]);
        m.rates = vec![(165, 165), (60, 60), (165, 165)];
    });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| {
        m.restored(75);
        assert!(m.skipped.is_empty());
        assert_eq!(m.events.iter().filter(|&&e| e == "monitor").count(), 3);
    });
}

#[test]
fn failed_exit_on_changed_route_never_writes_the_new_primary(){
    pc(|m| {m.launches=vec![60];m.mismatch=true;m.fail=vec!["lost route"];});
    assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING"));
    pc(|m|{
        assert!(m.saved.is_some() && !m.armed);
        assert!(!m.events.contains(&"keep"));
    });
}

// Sessions at another refresh rate, as on battery. A thread of its own, because desktop and profile belong to it.
fn on_laptop(base: Mode, stretch: Mode, level: u8, test: impl FnOnce() + Send) {
    std::thread::scope(|s| {
        if let Err(e) = s.spawn(|| {
            crate::select_desktop(base).unwrap();
            crate::PROFILE.with(|p| p.set((stretch, level)));
            test();
        }).join() { std::panic::resume_unwind(e); }
    });
}
// One detection that was started on this desktop. Rates and brightness of the launches in their order.
fn detect_on(base: Mode, rates: &[(u32, u32)], setup: impl FnOnce(&mut Machine)) -> String {
    crate::select_desktop(base).unwrap();
    pc(|m| {
        *m = Machine::new();
        (m.mode, m.desktop, m.base, m.usual) = (base, base, base, base);
        m.launches = vec![75; rates.len()];
        m.rates = rates.iter().rev().copied().collect();
        setup(m);
    });
    execute(true).unwrap_err()
}
fn detect(rates: &[(u32, u32)], setup: impl FnOnce(&mut Machine)) -> String { detect_on(BASE, rates, setup) }
fn count(name: &str) -> usize { pc(|m| m.events.iter().filter(|&&e| e == name).count()) }
const WRITES: [&str; 7] = ["keep","brighten","disable","stretch","enable","native","restore"];
fn unwritten(m: &Machine) -> bool { !m.latest().iter().any(|e| WRITES.contains(e)) }

#[test]
fn a_launch_on_battery_uses_and_restores_the_battery_desktop() {
    on_laptop(BASE, target(), 80, || {
        for (base, hz) in [(BASE, 60), ([2560,1600,60,32], 165)] {
            crate::select_desktop(base).unwrap();
            assert_eq!(detect_on(base, &[(hz, hz)], |m| m.meanwhile = Some(("monitor", |m| assert_eq!(m.mode, [2320,1600,m.base[2],32])))), "end of script");
            pc(|m| {
                m.restored(75);
                assert!(m.mode == [2560,1600,hz,32] && m.skipped.is_empty() && m.told.is_empty());
                for step in ["stretch","monitor","native"] { assert_eq!(m.events.iter().filter(|&&e| e == step).count(), 1); }
                assert!(!m.events.contains(&"keep"));
            });
        }
    });
}

#[test]
fn every_order_of_refresh_rates_is_served_or_left_alone() {
    on_laptop(BASE, target(), 80, || {
        let states = [(165,165),(60,60),(60,165),(165,60),(120,120),(120,60)];
        for a in states { for b in states { for c in states {
            assert_eq!(detect(&[a, b, c], |_| ()), "end of script");
            let (mut last, mut served, mut skipped) = (165, 0, vec![]);
            for (now, saved) in [a, b, c] {
                if now == 165 || now == saved || now == last { served += 1; last = now; } else { skipped.push((now, saved)); }
            }
            assert_eq!((count("monitor"), count("skip"), count("keep")), (served, skipped.len(), 0), "{a:?} {b:?} {c:?}");
            pc(|m| {
                m.restored(75);
                for (said, (now, saved)) in m.skipped.iter().zip(skipped) {
                    assert_eq!(said, &format!("The desktop is at {now} Hz, but Windows has 2560 x 1600 at {saved} Hz saved. Choose the desktop mode again in display settings."));
                }
            });
        }}}
    });
}

#[test]
fn a_stretch_that_is_not_offered_on_battery_is_left_alone() {
    on_laptop(BASE, target(), 80, || {
        // A skipped launch leaves nothing that the next one could rely on.
        detect(&[(60,60),(60,165),(165,165)], |m| m.refused = Some([2320,1600,60,32]));
        pc(|m| {
            m.restored(75);
            assert!(m.skipped.len() == 2 && m.skipped[0] == "not offered." && m.skipped[1].starts_with("The desktop is at 60 Hz"), "{:?}", m.skipped);
        });
        assert_eq!(count("save"), 1);
    });
}

#[test]
fn only_the_refresh_rate_may_differ() {
    on_laptop(BASE, target(), 80, || {
        fn set(m: &mut Machine, mode: Mode) { (m.mode, m.desktop) = (mode, mode); }
        let others: [fn(&mut Machine); 4] = [|m| set(m, [1920,1600,60,32]), |m| set(m, [2560,1440,60,32]), |m| set(m, [2560,1600,60,16]), |m| set(m, [2320,1600,60,32])];
        for other in others {
            detect(&[], |m| { m.launches = vec![40,75]; m.at_launch = Some(other); m.at_exit = Some(put_right); });
            pc(|m| { m.restored(40); assert!(m.skipped.len() == 1 && m.skipped[0].starts_with("Set Windows to 2560 x 1600 at 165 Hz first"), "{:?}", m.skipped); });
            assert_eq!(count("save"), 1);
        }
        // The rate is the same, but what Windows would return to is the stretch.
        detect(&[], |m| { m.launches = vec![75]; m.at_launch = Some(|m| (m.mode[2], m.desktop) = (60, [2320,1600,60,32])); });
        pc(|m| assert!(m.skipped[0].contains("Windows has 2320 x 1600 at 60 Hz saved") && unwritten(m)));
    });
}

#[test]
fn an_unreadable_mode_leaves_the_launch_alone() {
    on_laptop(BASE, target(), 80, || {
        // Once, or for as long as the launch is looked at.
        type Case = (fn(&mut Machine), &'static str);
        let cases: [Case; 4] = [
            (|m| m.unreadable = Some(("desktop", 99)), "Cannot read desktop."),
            (|m| m.unreadable = Some(("the saved desktop", 99)), "Cannot read the saved desktop."),
            (|m| m.unreadable = Some(("desktop", 1)), "Set Windows to 2560 x 1600 at 165 Hz first."),
            (|m| m.unreadable = Some(("the saved desktop", 1)), "Cannot read the saved desktop."),
        ];
        for (cannot, reason) in cases {
            for saved in [60, 165] {
                detect(&[(60,saved)], |m| m.meanwhile = Some(("ready", cannot)));
                pc(|m| assert!(m.skipped.len() == 1 && m.skipped[0].starts_with(reason) && unwritten(m) && m.saved.is_none(), "{:?}", m.skipped));
            }
        }
    });
}

#[test]
fn the_charger_can_change_the_rate_at_any_moment() {
    on_laptop(BASE, target(), 80, || {
        let (mut alone, mut kept, mut back) = (0, 0, 0);
        for (from, tool) in [(60, (|m| m.charger(165)) as fn(&mut Machine)), (165, |m| m.charger(60))] {
            let to = 225 - from;
            // After every reading of a mode, and after every step.
            let steps = ["capture","save","arm","brighten","disable","stretch","monitor","enable","native","restore"];
            for moment in 0..40 + steps.len() as u32 {
                let case = format!("{from} {moment}");
                detect(&[(from, from)], |m| {
                    // The second launch finds what the first one left.
                    (m.launches, m.follow) = (vec![40, 75], true);
                    if moment < 40 { m.on_read = Some((moment, tool)); } else { m.meanwhile = Some((steps[moment as usize - 40], tool)); }
                });
                pc(|m| {
                    // Until the desktop is back nothing that the tool does changes where the session returns to.
                    if (43..48).contains(&moment) { assert_eq!(m.before[1].0, [2560,1600,from,32], "{case}"); }
                    assert!(m.saved.is_none() && !m.armed && !m.disabled && m.launches.is_empty(), "{case}: {:?} {:?} {:?}", m.saved, m.launches, m.events);
                    assert_eq!((&m.mode[..2], &m.desktop[..2]), (&BASE[..2], &BASE[..2]), "{case}");
                    let first = m.events.split(|&e| e == "ready").nth(1).unwrap();
                    let touched = first.iter().any(|e| WRITES.contains(e));
                    if first.contains(&"skip") { assert!(!touched, "{case}: {first:?}"); alone += 1; }
                    if first.contains(&"keep") { kept += 1; }
                    back += m.told.iter().filter(|t| **t == format!("The desktop is back at {from} Hz, as before the game.")).count();
                    assert!(m.skipped.len() <= 1, "{case}: the next launch is served, {:?}", m.skipped);
                    assert!(m.mode[2] == from || m.mode[2] == to);
                });
            }
        }
        assert!(alone >= 8 && kept >= 4 && back >= 8, "{alone} {kept} {back}");
    });
}

#[test]
fn a_stretch_saved_at_another_rate_returns_to_exactly_the_recorded_desktop() {
    on_laptop(BASE, target(), 80, || {
        for (from, tool) in [(60, (|m| m.charger(165)) as fn(&mut Machine)), (165, |m| m.charger(60))] {
            for mismatch in [false, true] {
                detect(&[(from, from)], |m| { m.mismatch = mismatch; m.meanwhile = Some(("monitor", tool)); });
                pc(|m| { m.restored(75); assert_eq!(m.told, [format!("The desktop is back at {from} Hz, as before the game.")]); });
                assert_eq!(count("keep"), 1);
            }
        }
    });
}

// While the desktop is visible the tool saves the native size. That is not ours to replace.
fn switched_away(m: &mut Machine, hz: u32) { m.mode = [2560,1600,hz,32]; m.desktop = m.mode; }

#[test]
fn a_rate_that_the_app_itself_left_is_served_again() {
    on_laptop(BASE, target(), 80, || {
        detect(&[(60,60)], |m| { m.launches = vec![75,75,75]; m.meanwhile = Some(("monitor", |m| switched_away(m, 165))); });
        pc(|m| {
            assert_eq!((m.mode, m.desktop), ([2560,1600,60,32], BASE));
            assert!(m.skipped.is_empty() && !m.events.contains(&"keep"), "{:?}", m.skipped);
            assert_eq!(m.told, ["The desktop is back at 60 Hz, as before the game."]);
        });
        assert_eq!(count("monitor"), 3);
        // Current and saved rate differ, and then the tool saves the stretch beside the open game.
        detect(&[(60,60)], |m| {
            m.launches = vec![75,75];
            m.meanwhile = Some(("monitor", |m| {
                switched_away(m, 165);
                m.meanwhile = Some(("monitor", |m| {
                    (m.usual, m.mismatch) = (m.desktop, true);
                    m.meanwhile = Some(("exit", |m| { m.mode = target(); m.charger(165); }));
                }));
            }));
        });
        pc(|m| assert_eq!((m.mode, m.desktop, m.saved), ([2560,1600,60,32], BASE, None)));
        assert_eq!(count("keep"), 1);
    });
}

#[test]
fn a_change_between_restoration_and_the_exit_follows_the_same_rules() {
    on_laptop(BASE, target(), 80, || {
        // The desktop at another rate stays, and the next launch uses it.
        detect(&[(60,60)], |m| { m.launches = vec![75,75]; m.mismatch = true; m.meanwhile = Some(("exit", |m| { m.charger(165); (m.base, m.usual) = (BASE, BASE); })); });
        pc(|m| { m.restored(75); assert!(m.skipped.is_empty() && m.told.is_empty()); });
        assert_eq!(count("monitor"), 2);
        // The stretch does not.
        detect(&[(60,60)], |m| { m.launches = vec![75,75]; m.mismatch = true; m.meanwhile = Some(("exit", |m| { m.mode = target(); m.charger(165); })); });
        pc(|m| { m.restored(75); assert!(m.skipped.is_empty()); });
        assert_eq!((count("monitor"), count("keep")), (2, 1));
        // Nothing is said about a rate that has changed again since.
        detect(&[(60,60)], |m| {
            m.mismatch = true;
            m.meanwhile = Some(("monitor", |m| { m.charger(165); m.meanwhile = Some(("exit", |m| m.charger(120))); }));
        });
        pc(|m| assert!(m.told.is_empty() && m.mode[2] == 120 && m.desktop[2] == 120 && m.saved.is_none(), "{:?}", m.told));
        // Another size was chosen by somebody. It is reported and never overwritten.
        let error = detect(&[(60,60)], |m| { m.mismatch = true; m.fail = vec!["mode drift"]; });
        assert!(error.starts_with("RECOVERY PENDING: Desktop mode changed"));
        pc(|m| assert_eq!((m.mode, m.desktop), ([1920,1080,165,32], [1920,1080,165,32])));
    });
}

#[test]
fn a_helper_that_cannot_start_leaves_the_rate_of_the_tool() {
    on_laptop(BASE, target(), 80, || {
        detect(&[(60,60)], |m| { m.fail = vec!["arm"]; m.meanwhile = Some(("save", |m| m.charger(165))); });
        pc(|m| assert!(m.mode == BASE && m.desktop == BASE && m.saved.is_none() && unwritten(m) && m.skipped.len() == 1));
        assert!(!win::ACTIVE.load(Ordering::SeqCst));
    });
}

#[test]
fn a_battery_session_is_as_safe_as_any_other() {
    on_laptop(BASE, target(), 80, || {
        let steps = ["capture","save","arm","brighten","disable","stretch","monitor","enable","native","restore","clear","done"];
        for step in steps {
            // The hotkey, which ends detection with the desktop restored.
            assert_eq!(detect(&[(60,60),(60,60)], |m| m.stop_after = Some(step)), "Stop requested", "{step}");
            pc(|m| { m.restored(75); assert!(m.launches.len() == 1 && m.mode[2] == 60, "{step}"); });
            // One failure at each step, and then the next launch.
            detect(&[(60,60),(60,60)], |m| m.fail = vec![step]);
            pc(|m| { m.restored(75); assert!(m.launches.is_empty() && m.mode[2] == 60, "{step}"); });
        }
        for &step in &steps[3..10] {
            for (queries, alone) in [(1, false), (5000, false), (5000, true)] {
                assert_eq!(detect(&[(60,60),(60,60)], |m| (m.plug_after, m.alone) = (Some((step, queries)), alone)), "end of script", "{step}");
                pc(|m| m.restored(75));
            }
        }
        for refused in [1, 5000] {
            assert_eq!(detect(&[(60,60),(60,60)], |m| m.lock_in_game = refused), "end of script");
            pc(|m| m.restored(75));
        }
        for (name, end) in EARLY {
            for (why, error) in [(win::QUIT, HANDED), (win::SIGN_OUT, "Stop requested")] {
                assert_eq!(detect(&[(60,60)], |m| { end(m); m.leave = Some(("wait", why)); }), error, "{name}");
                pc(|m| assert!(m.mode[2] == 60 && m.desktop[2] == 60 && !m.disabled && m.saved.is_some() == (why == win::QUIT), "{name}"));
            }
        }
    });
    on_laptop(BASE, target(), 0, || {
        detect(&[(60,60)], |_| ());
        pc(|m| { m.restored(75); assert!(m.events.contains(&"monitor") && !m.events.iter().any(|e| matches!(*e, "capture"|"brighten"|"restore"))); });
    });
}

#[test]
fn ten_laptop_screens_are_served_at_two_rates() {
    // Sizes and rates are made up from common panels. This shows the logic, not that such a laptop works.
    let screens = [([1366,768],[1114,768],[60,48]),([1600,900],[1306,900],[90,60]),([1920,1080],[1566,1080],[144,60]),([1920,1200],[1740,1200],[165,60]),([2256,1504],[2182,1504],[60,48]),
        ([2560,1440],[2088,1440],[240,60]),([2560,1600],[2320,1600],[180,60]),([2880,1800],[2610,1800],[120,60]),([3200,2000],[2900,2000],[300,60]),([3840,2160],[3132,2160],[360,120])];
    for ([w,h],[sw,sh],[fast,slow]) in screens {
        for (one, two) in [(fast, slow), (slow, fast)] {
            on_laptop([w,h,one,32], [sw,sh,one,32], 80, || {
                let base = [w,h,one,32];
                assert_eq!(detect_on(base, &[(one,one),(two,two),(one,two),(two,two)], |_| ()), "end of script");
                pc(|m| { m.restored(75); assert!(m.skipped.is_empty() && m.mode == [w,h,two,32], "{base:?}"); });
                assert_eq!((count("monitor"), count("stretch"), count("native")), (4, 4, 4));
                // The stretch is saved at the rate that the tool has chosen.
                detect_on(base, &[(two,two)], |m| m.meanwhile = Some(("monitor", |m| { let hz = m.mode[2] + 1; m.charger(hz); })));
                pc(|m| { m.restored(75); assert!(m.mode == [w,h,two,32] && m.told.len() == 1, "{base:?}"); });
                assert_eq!(count("keep"), 1);
            });
        }
    }
}
#[test]
fn combined_battery_launch_and_recovery_sequences() {
    on_laptop(BASE, target(), 80, || {
        let mut seed = 0xb87f12a3u32;
        let mut pick = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as usize % n
        };
        assert_eq!(detect(&[(144,144),(60,60)], |m| {
            m.meanwhile = Some(("monitor", |m| {
                m.meanwhile = Some(("monitor", |m| m.leave = Some(("monitor", win::QUIT))));
            }));
        }), HANDED);
        pc(|m| {
            assert!(m.game && m.armed && m.saved.is_some());
            assert_eq!(m.mode, [2560,1600,60,32]);
        });
        let mut handed = 0;
        for round in 0..1200 {
            let rates = (0..4).map(|_| {
                let hz = [60, 144, 165][pick(3)];
                (hz,hz)
            }).collect::<Vec<_>>();
            let error = detect(&rates, |m| {
                m.unplugged = pick(3) == 0;
                m.unplugged_late = pick(3) == 0;
                m.mismatch = pick(2) == 0;
                m.lock_in_game = pick(75) as u32;
                if pick(3) == 0 {m.plug_after = Some(("monitor", 1 + pick(25) as u32));}
                if pick(4) == 0 {m.fail = vec!["disconnect"];}
                if pick(4) == 0 {m.leave = Some(("monitor",1));}
                if pick(4) == 0 {m.stop_after = Some("monitor");}
            });
            pc(|m| {
                assert_eq!(m.mode,m.base,"round {round}, {error}");
                assert_eq!(m.desktop,m.base,"round {round}, {error}");
                assert_eq!(m.brightness,75);
                assert!(!m.disabled);
                assert_eq!(m.armed,error==HANDED);
                assert_eq!(m.saved.is_some(),m.armed);
                if m.armed {handed+=1;}
            });
        }
        assert!(handed>100);
    });
}
// Windows can have another desktop saved than the one in use, and goes back to it whenever a
// game lets go of the screen.
const OTHERS: [Mode; 2] = [[1920,1080,60,32], [2560,1600,60,32]];
#[test]
fn a_game_that_closes_late_leaves_the_desktop_of_the_session() {
    pc(|m| { *m = Machine::new(); m.launches = vec![75]; (m.desktop, m.usual) = (OTHERS[0], OTHERS[0]); (m.mismatch, m.fail) = (true, vec!["own mode"]); });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| m.restored(75));
    // Only another refresh rate is left to the next launch, which then uses it.
    pc(|m| { *m = Machine::new(); m.launches = vec![75]; (m.desktop, m.usual) = (OTHERS[1], OTHERS[1]); (m.mismatch, m.fail) = (true, vec!["own mode"]); });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| { assert_eq!((m.mode, m.desktop, m.disabled), (OTHERS[1], OTHERS[1], false)); assert!(m.saved.is_none()); });
}
#[test]
fn a_late_correction_that_is_interrupted_still_ends_on_the_desktop_of_the_session() {
    let cases: [fn(&mut Machine); 3] = [|m| m.fail = vec!["native"], |m| m.fail = vec!["native"; 2], |m| m.settling = 1];
    for saved in OTHERS {
        for (i, trouble) in cases.into_iter().enumerate() {
            pc(|m| {
                *m = Machine::new(); m.launches = vec![75]; (m.desktop, m.usual) = (saved, saved);
                (m.mismatch, m.unplugged_late, m.meanwhile) = (true, true, Some(("exit", trouble)));
            });
            assert_eq!(execute(true).unwrap_err(), "end of script", "{saved:?} {i}");
            pc(|m| m.restored(75));
        }
    }
}
// A correction made before the game closed is over. A rate that a tool chose since then stays.
#[test]
fn a_correction_during_restoration_does_not_undo_a_later_rate() {
    pc(|m| { *m = Machine::new(); m.launches = vec![75]; (m.mismatch, m.unplugged) = (true, true); m.meanwhile = Some(("exit", |m| m.charger(60))); });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| { assert!(m.events.contains(&"keep")); assert_eq!((m.mode[2], m.desktop[2]), (60, 60)); assert!(m.saved.is_none()); });
}

#[test]
fn preparation_ends_at_the_first_step_after_a_change() {
    type Change = (&'static str, fn(&mut Machine));
    let other: [Change; 2] = [("panel", |m| m.replaced = true), ("route", |m| m.route_changed = true)];
    for (step, next) in [("arm", "brighten"), ("brighten", "disable")] {
        for (name, change) in other {
            pc(|m| { *m = Machine::new(); m.launches = vec![60]; m.meanwhile = Some((step, change)); });
            // Nothing can be put back on another panel or route, so the record stays.
            assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING"), "{name} after {step}");
            pc(|m| {
                assert!(!m.events.contains(&next), "{name} after {step}: {next}");
                assert!(!m.disabled && m.saved == Some(60), "{name} after {step}");
            });
        }
    }
    // A game that closes now does not get the stretch any more.
    pc(|m| { *m = Machine::new(); m.launches = vec![60]; m.meanwhile = Some(("disable", |m| m.game = false)); });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| { m.restored(60); assert!(!m.events.contains(&"stretch")); });
}

#[test]
fn neither_saved_mode_nor_record_is_touched_on_another_route() {
    // The route changes after the saved mode was read and just before it would be replaced.
    pc(|m| {
        *m = Machine::new();
        (m.launches, m.mismatch, m.unplugged_late) = (vec![60], true, true);
        m.before_read = Some((0, |m| m.route_changed = true));
    });
    assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING"));
    pc(|m| assert!(m.before_read.is_none() && !m.events.contains(&"keep") && m.saved == Some(60)));
    // The helper cannot start, and meanwhile nobody knows which display this is.
    pc(|m| {
        *m = Machine::new();
        (m.launches, m.fail) = (vec![60], vec!["arm"]);
        m.meanwhile = Some(("arm", |m| m.route_changed = true));
    });
    assert!(execute(true).unwrap_err().starts_with("RECOVERY PENDING"));
    pc(|m| assert!(!m.events.contains(&"clear") && m.saved == Some(60)));
}

#[test]
fn a_mode_changed_while_brightness_returns_is_put_right_beside_the_game() {
    pc(|m| {
        (m.launches, m.mismatch) = (vec![60], true);
        m.meanwhile = Some(("restore", |m| m.mode = [1280, 720, 60, 32]));
    });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| {
        m.restored(60);
        // Before the wait for the game, which can take hours.
        let wait = m.events.iter().position(|&e| e == "wait").unwrap();
        assert_eq!(m.events[..wait].iter().filter(|&&e| e == "native").count(), 2);
    });
}

#[test]
fn waiting_uses_up_no_attempts_even_after_a_failed_one() {
    for (name, obstacle) in [("another screen", (|m| m.screen = 100_000) as fn(&mut Machine)), ("locked", |m| m.blocked = 100_000)] {
        pc(|m| {
            *m = Machine::new();
            (m.launches, m.fail, m.meanwhile) = (vec![60], vec!["native"], Some(("restore", obstacle)));
        });
        assert_eq!(execute(true).unwrap_err(), "end of script", "{name}");
        pc(|m| { m.restored(60); assert!(m.fail.is_empty() && m.meanwhile.is_none(), "{name}"); });
    }
}
