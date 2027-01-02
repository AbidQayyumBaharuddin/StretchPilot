#![cfg_attr(not(test), windows_subsystem = "windows")]
mod gui;
mod updater;
mod amd;
mod modes;
mod extras;
mod preferences;
mod win;
mod monitor;
mod service;
mod recovery;
use std::{fs::{self, OpenOptions},io::{self, Write},path::PathBuf,sync::atomic::Ordering,thread::sleep,time::{Duration,Instant}};
type Result<T>=std::result::Result<T,String>;
type Mode=[u32;4];
const BASE:Mode=[2560,1600,165,32];
const VERSION:&str=env!("CARGO_PKG_VERSION");
// Short name for titles. A test keeps it in step with the version.
const LABEL:&str="Beta 5";
// Logged by the session, and recognised by the dashboard to tell the user what to do.
const OTHER_SCREEN:&str="Another screen is connected. Restoration continues after you disconnect it.";
// The start of the line that reports a new refresh rate while stretched.
const RATE:&str="The refresh rate is now ";
// The start of the line that says why a launch was left alone.
const SKIPPED:&str="Launch skipped. ";
thread_local! {static PROFILE:std::cell::Cell<(Mode,u8)>=const{std::cell::Cell::new(([2320,1600,165,32],100))};}
thread_local! {static DESKTOP:std::cell::Cell<Mode>=const{std::cell::Cell::new(BASE)};}
thread_local! {static EVENT_ONLY:std::cell::Cell<bool>=const{std::cell::Cell::new(true)};}
fn set_event_only(value:bool){EVENT_ONLY.with(|v|v.set(value))}
fn desktop()->Mode{DESKTOP.with(|d|d.get())}
fn select_desktop(mode:Mode)->Result<()>{
    guard(modes::desktop(mode),"Unsupported laptop desktop mode")?;
    DESKTOP.with(|d|d.set(mode));
    Ok(())
}
fn target()->Mode{
    let mut mode=PROFILE.with(|p|p.get().0);
    mode[2]=desktop()[2];
    mode
}
fn level()->u8{PROFILE.with(|p|p.get().1)}
fn pause(ms:u64){sleep(Duration::from_millis(ms))}
// Unit tests must never reach the user's settings, log or recovery record. This
// folder is never created, so anything that slips through writes nothing.
#[cfg(test)]
fn root()->PathBuf{std::env::temp_dir().join("stretchpilot-unit-tests-must-not-write")}
#[cfg(not(test))]
fn root()->PathBuf{PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("Windows user profile required")).join("StretchPilot")}
// Installed-only operations never trust an environment variable or a link.
fn installed_dir()->Result<PathBuf>{
    use std::os::windows::{ffi::OsStringExt,fs::MetadataExt};
    use windows_sys::Win32::UI::Shell::{SHGetFolderPathW,CSIDL_PROGRAM_FILES};
    let mut buf=[0u16;260];
    guard(unsafe{SHGetFolderPathW(0,CSIDL_PROGRAM_FILES as i32,0,0,buf.as_mut_ptr())}==0,"Program Files unavailable")?;
    let n=buf.iter().position(|&u|u==0).ok_or("Program Files unavailable")?;
    let base=PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
    let dir=base.join("StretchPilot");
    let exe=dir.join("StretchPilot.exe");
    let current=std::env::current_exe().map_err(|e|e.to_string())?;
    guard(base.is_absolute() && current.as_os_str().eq_ignore_ascii_case(exe.as_os_str()),"Use the installed copy in Program Files")?;
    for path in [&base,&dir,&exe]{
        guard(fs::symlink_metadata(path).is_ok_and(|m|m.file_attributes()&0x400==0),"Installation contains a link or inaccessible file")?;
    }
    Ok(dir)
}
fn journal()->PathBuf{root().join("recovery.json")}
fn log(message:impl AsRef<str>){
    let raw=message.as_ref();
    let message=format!("{}  {}",service::clock(),raw);
    let _=writeln!(io::stdout(),"{message}");
    append(&root(),&message);
    gui::event(raw);
}
// The app can run for months in the tray. Keep this log and one older one.
const LOG_LIMIT:u64=1024*1024;
fn append(folder:&std::path::Path,line:&str){
    let path=folder.join("alpha3.log");
    if fs::metadata(&path).is_ok_and(|m|m.len()>=LOG_LIMIT){
        let _=fs::rename(&path,folder.join("alpha3.old.log"));
    }
    if let Ok(mut file)=OpenOptions::new().create(true).append(true).open(path){
        let _=writeln!(file,"{line}");
    }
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
        pause(20);
    }
}
include!("session.rs");
#[cfg(test)]
mod simulation;
fn benchmark()->Result<()>{
    let display=Display::preflight()?;
    let [w,h,hz,_]=desktop();
    let light=if level()==0{"Brightness unchanged".into()}else{
        service::brightness(&display.id).map_or("Brightness is unavailable and would stay unchanged".into(),|now|format!("Brightness {now}%"))
    };
    log(format!("Check passed. Desktop {w}x{h}, {hz} Hz. {light}."));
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
        for watch in [false,true]{
            for result in [Ok(monitor::End::Mismatch),Ok(monitor::End::Complete),Err("stop".into())]{
                assert_eq!(after_restore(watch,Err("pending".into()),result,||panic!()),Err("pending".into()));
            }
        }
    }
    #[test] fn only_a_verified_desktop_after_exit_allows_the_next_launch(){
        assert_eq!(after_restore(true,Ok(()),Ok(monitor::End::Complete),||panic!()),Ok(None));
        // A stop always ends detection, and a preview reports its error at once.
        assert_eq!(after_restore(true,Ok(()),Err("Stop requested".into()),||panic!()),Err("Stop requested".into()));
        assert_eq!(after_restore(false,Ok(()),Err("route changed".into()),||panic!()),Err("route changed".into()));
        for (result,expected) in [(Ok(monitor::End::Mismatch),None),(Err("route changed".to_string()),Some("route changed".to_string()))]{
            let mut waited=false;
            assert_eq!(after_restore(true,Ok(()),result.as_ref().map(|_|monitor::End::Mismatch).map_err(Clone::clone),||{waited=true;Ok(())}),Ok(expected));
            assert!(waited);
            let failed=after_restore(true,Ok(()),result,||Err("desktop changed".into()));
            assert_eq!(failed,Err("desktop changed".into()));
        }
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
        assert!(win::change([0,0,0,0],None).is_err());
    }
    #[test] fn only_a_desktop_that_can_be_restored_is_selected(){
        select_desktop([1920,1080,60,32]).unwrap();
        for bad in [[640,480,60,32],[1920,1080,60,16],[1080,1920,60,32],[1920,1080,0,32],[0,0,0,0]]{
            assert!(select_desktop(bad).is_err(),"{bad:?}");
            assert_eq!(desktop(),[1920,1080,60,32]);
        }
    }
    #[test] fn cancelled_session_does_not_apply(){
        let mut ran=false;
        let result=guard(false,"stop").map(|_|ran=true);
        assert!(result.is_err() && !ran);
    }
    #[test] fn tests_cannot_reach_user_data(){
        let real=PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("StretchPilot");
        assert!(!root().starts_with(&real) && !journal().starts_with(&real));
        log("isolation check");
        assert!(!root().exists());
    }
    #[test] fn log_size_is_bounded_and_recent_lines_survive(){
        let dir=std::env::temp_dir().join(format!("stretchpilot-test-{}-log",std::process::id()));
        fs::create_dir(&dir).unwrap();
        let (log,old)=(dir.join("alpha3.log"),dir.join("alpha3.old.log"));
        let line="x".repeat(99_999);
        for i in 0..30{append(&dir,&format!("{i:02}{line}"));}
        let sizes=[&log,&old].map(|f|fs::metadata(f).unwrap().len());
        let count=fs::read_dir(&dir).unwrap().count();
        let all=fs::read_to_string(&old).unwrap()+&fs::read_to_string(&log).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(count,2);
        assert!(sizes.iter().all(|&s|s<LOG_LIMIT+200_000),"{sizes:?}");
        let kept:Vec<u32>=all.lines().map(|l|l[..2].parse().unwrap()).collect();
        assert!(kept.len()>=10 && kept.last()==Some(&29) && kept.windows(2).all(|w|w[1]==w[0]+1),"{kept:?}");
    }
    #[test] fn deadline(){assert!(wait_for(||false,0,false).is_err());}
}
