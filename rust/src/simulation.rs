// Compile the actual session control flow with a closed set of fake I/O.
// Never import the Windows, file system, service or recovery modules here.
use super::{guard, level, target, Mode, Result, BASE};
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
}

impl Machine {
    fn new() -> Self {
        Self {
            mode: BASE, disabled: false, brightness: 60, saved: None,
            armed: false, game: false, launches: vec![], fail: vec![],
            stop_after: None, events: vec![], mismatch: false, route_changed: false,
        }
    }
    fn step(&mut self, name: &'static str) -> Result<()> {
        self.events.push(name);
        if self.fail.first() == Some(&name) {
            self.fail.remove(0);
            return Err(name.into());
        }
        Ok(())
    }
    fn restored(&self, brightness: u8) {
        assert_eq!(self.mode, BASE);
        assert_eq!(self.brightness, brightness);
        assert!(!self.disabled && !self.armed && self.saved.is_none());
    }
}

thread_local! { static PC: RefCell<Machine> = RefCell::new(Machine::new()); }
fn pc<T>(f: impl FnOnce(&mut Machine) -> T) -> T {
    PC.with(|state| f(&mut state.borrow_mut()))
}
fn log(_: impl AsRef<str>) {}
fn pause(_: u64) {}
fn check_stop() -> Result<()> {
    pc(|m| guard(!m.stop_after.is_some_and(|s| m.events.contains(&s)), "Stop requested"))
}
fn wait_for(mut test: impl FnMut() -> bool, _: u64, interruptible: bool) -> Result<()> {
    if interruptible { check_stop()?; }
    guard(test(), "timeout")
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
        pub fn panel(&self) -> Result<String> { Ok("fake".into()) }
    }
    pub fn route() -> Result<Path> { pc(|m| Ok(Path(m.route_changed))) }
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
            Ok(())
        })
    }
    pub fn change(mode: Mode, test: bool) -> Result<()> {
        pc(|m| {
            if test { return m.step("validate"); }
            assert_eq!(m.disabled, mode != BASE);
            assert!(m.armed && m.saved.is_some());
            m.step(if mode == BASE {"native"} else {"stretch"})?;
            m.mode = mode;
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
        pub fn start() -> Result<Self> { Ok(Self(std::cell::Cell::new(true))) }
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
            m.step("monitor")?;
            if m.fail.first() == Some(&"disconnect") {
                listener.unwrap().0.set(false);
                m.step("disconnect")?;
            }
            if m.fail.first() == Some(&"route") {
                m.route_changed = true;
                m.step("route")?;
            }
            if m.mismatch { m.mismatch = false; return Ok(End::Mismatch); }
            m.game = false;
            Ok(End::Complete)
        })
    }
    pub fn wait_for_exit(_: &service::Listener) -> Result<()> {
        pc(|m| {
            assert!(m.game);
            m.restored(60);
            m.step("exit")?;
            m.game = false;
            if m.fail.first() == Some(&"mode drift") { m.mode = target(); }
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
fn listener_loss_restores_and_next_start_resubscribes() {
    pc(|m| { m.launches = vec![40,60]; m.fail = vec!["disconnect"]; });
    assert_eq!(execute(true).unwrap_err(), "disconnect");
    pc(|m| { m.restored(60); m.game = false; });
    assert_eq!(execute(true).unwrap_err(), "end of script");
    pc(|m| m.restored(40));
}

#[test]
fn failed_target_read_prevents_monitoring() {
    pc(|m| m.fail = vec!["read mode"]);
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
    assert_eq!(execute(true).unwrap_err(), "Game or display changed during brightness adjustment");
    pc(|m| {
        m.restored(60);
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
        assert_eq!(m.mode, target());
        assert_eq!(m.events.last(), Some(&"exit"));
        assert!(m.saved.is_none() && !m.armed);
    });
}
