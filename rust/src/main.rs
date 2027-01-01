#![cfg_attr(not(test), windows_subsystem = "windows")]
mod gui;
mod preferences;
mod win;
mod monitor;
mod service;
mod recovery;
use std::{fs::{self, OpenOptions},io::{self, Write},path::PathBuf,sync::atomic::Ordering,thread::sleep,time::{Duration,Instant}};
type Result<T>=std::result::Result<T,String>;
type Mode=[u32;4];
const BASE:Mode=[2560,1600,165,32];
thread_local! {static PROFILE:std::cell::Cell<(Mode,u8)>=const{std::cell::Cell::new(([2320,1600,165,32],100))};}
fn target()->Mode{PROFILE.with(|p|p.get().0)}
fn level()->u8{PROFILE.with(|p|p.get().1)}
fn pause(ms:u64){sleep(Duration::from_millis(ms))}
fn root()->PathBuf{PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("Windows user profile required")).join("StretchPilot")}
fn journal()->PathBuf{root().join("recovery.json")}
fn log(message:impl AsRef<str>){
    let raw=message.as_ref();
    let message=format!("{}  {}",service::clock(),raw);
    let _=writeln!(io::stdout(),"{message}");
    if let Ok(mut file)=OpenOptions::new().create(true).append(true).open(root().join("alpha3.log")){
        let _=writeln!(file,"{message}");
    }
    gui::event(raw);
}
fn guard(condition:bool,message:&str)->Result<()>{
    if condition {Ok(())}else{Err(message.into())}
}
fn check_stop()->Result<()>{guard(!win::stopped(),"Stop requested")}
fn wait_for(mut test:impl FnMut()->bool,ms:u64,interruptible:bool)->Result<()>{
    let t=Instant::now();
    loop{
        if interruptible {check_stop()?}
        if test(){return Ok(())}
        if t.elapsed()>=Duration::from_millis(ms){return Err("Display verification timed out".into())}
        pause(60);
    }
}
include!("session.rs");
#[cfg(test)]
mod simulation;
fn benchmark()->Result<()>{
    let display=Display::preflight()?;
    let brightness=service::brightness(&display.id)?;
    log(format!("Check passed. Desktop 2560x1600, 165 Hz. Brightness {brightness}%."));
    Ok(())
}
fn main(){
    match std::env::args().nth(1).as_deref(){
        Some("--probe-pipe")=>recovery::probe_child(),
        Some("--self-test")=>{
            recovery::probe().expect("Recovery IPC");
            println!("Recovery disarm and parent disconnect passed");
            return
        }
        _=>()
    }
    if std::env::args().nth(1).as_deref()==Some("--recovery-guard"){
        if let Err(e)=recovery::child(){log(format!("Recovery guard stopped: {e}"))}
        return
    }
    let smoke=std::env::args().any(|a|a=="--ui-test");
    if let Err(e)=gui::run(smoke){
        if smoke{eprintln!("{e}");std::process::exit(1)}
        gui::alert(&e);
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn recovery_failure_blocks_rearm(){
        for result in [Ok(monitor::End::Mismatch),Ok(monitor::End::Complete),Err("stop".into())]{
            assert_eq!(after_restore(Err("pending".into()),result,||panic!()),Err("pending".into()));
        }
    }
    #[test] fn only_restored_mismatch_waits_for_exit(){
        assert!(after_restore(Ok(()),Ok(monitor::End::Complete),||panic!()).is_ok());
        for error in ["Stop requested","route changed","listener failed"]{
            assert_eq!(after_restore(Ok(()),Err(error.into()),||panic!()),Err(error.into()));
            assert_eq!(after_restore(Ok(()),Ok(monitor::End::Mismatch),||Err(error.into())),Err(error.into()));
        }
        let mut waited=false;
        after_restore(Ok(()),Ok(monitor::End::Mismatch),||{waited=true;Ok(())}).unwrap();
        assert!(waited);
    }
    #[test] fn identity(){
        assert_eq!(win::panel_id(r"\\?\DISPLAY#ABC123#5&123&0&UID1#{GUID}").unwrap(),r"DISPLAY\ABC123\5&123&0&UID1");
        for bad in [r"\\?\PCI#GPU#1#{GUID}",r"\\?\DISPLAY##1#{GUID}",r"\\?\DISPLAY#ABC#A\B#{GUID}"]{
            assert!(win::panel_id(bad).is_err());
        }
    }
    #[test] fn process_enumeration(){
        // No device edits in any CI test.
        match win::game() {
            Ok(state) => assert_eq!(state, (false,false)),
            Err(e) => assert_eq!(e,"No interactive session"),
        }
    }
    #[test] fn invalid_modes_are_rejected(){
        assert!(win::change([0,0,0,0],true).is_err());
    }
    #[test] fn cancelled_session_does_not_apply(){
        let mut ran=false;
        let result=guard(false,"stop").map(|_|ran=true);
        assert!(result.is_err() && !ran);
    }
    #[test] fn deadline(){assert!(wait_for(||false,0,false).is_err());}
}
