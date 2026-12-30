mod win;
mod service;
mod recovery;
use std::{fs::{self, OpenOptions},io::{self, Write},path::PathBuf,sync::atomic::Ordering,thread::sleep,time::{Duration,Instant}};
type Result<T>=std::result::Result<T,String>;
type Mode=[u32;4];
const BASE:Mode=[2560,1600,165,32];
const TARGET:Mode=[2320,1600,165,32];
fn pause(ms:u64){sleep(Duration::from_millis(ms))}
fn root()->PathBuf{PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("Windows user profile required")).join("StretchPilot")}
fn journal()->PathBuf{root().join("recovery.json")}
fn log(message:impl AsRef<str>){
    let message=format!("{}  {}",service::clock(),message.as_ref());
    let _=writeln!(io::stdout(),"{message}");
    if let Ok(mut file)=OpenOptions::new().create(true).append(true).open(root().join("alpha2.log")){
        let _=writeln!(file,"{message}");
    }
}
fn ask(label:&str)->String{
    println!("{label}");
    let mut s=String::new();
    let _=io::stdin().read_line(&mut s);
    s.trim().to_owned()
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
struct Display {path:win::Path,id:String,brightness:u8}
impl Display {
    fn verify(&self)->Result<()>{
        let now=win::route()?;
        guard(now.same(&self.path) && now.panel()?==self.id && win::problem(&self.id)?==0,"Original panel is unavailable")
    }
    fn preflight()->Result<Self>{
        let start=Instant::now();
        let path=win::route()?;
        let id=path.panel()?;
        let display=Self{path,id,brightness:0};
        display.verify()?;
        let desktop=win::current()?;
        guard(desktop==BASE,&format!("Expected {BASE:?}, got {desktop:?}. No changes made."))?;
        let panel=start.elapsed();
        win::change(BASE,true)?;
        win::change(TARGET,true)?;
        log(format!("Panel check {panel:?} | mode checks {:?} | preflight total {:?}",start.elapsed()-panel,start.elapsed()));
        Ok(display)
    }
    fn disabled(&self)->bool{
        win::route().is_ok_and(|r|r.same(&self.path)) && win::problem(&self.id)==Ok(22)
    }
    fn apply(&self,watch:bool)->Result<()>{
        check_stop()?;
        self.verify()?;
        guard(win::current()?==BASE && win::game()?.0==watch,"Desktop or game changed")?;
        let t=Instant::now();
        service::set(&self.id,100)?;
        log(format!("Brightness verified 100% in {:?}",t.elapsed()));
        check_stop()?;
        self.verify()?;
        guard(win::current()?==BASE && win::game()?.0==watch,"Game or display changed during brightness adjustment")?;
        let t=Instant::now();
        win::toggle(&self.id,false)?;
        wait_for(||self.disabled(),2200,true)?;
        log(format!("Panel transition {:?}",t.elapsed()));
        guard(win::game()?.0==watch && self.disabled(),"Route or game changed")?;
        check_stop()?;
        let t=Instant::now();
        win::change(TARGET,false)?;
        wait_for(||self.disabled() && win::current()==Ok(TARGET),2000,true)?;
        log(format!("Target verified 2320x1600 @ 165 Hz in {:?}",t.elapsed()));
        Ok(())
    }
    fn restore(&self)->Result<()>{
        if win::problem(&self.id)?==22 {win::toggle(&self.id,true)?}
        wait_for(||self.verify().is_ok(),4000,false)?;
        if win::current()?!=BASE {win::change(BASE,false)?}
        wait_for(||self.verify().is_ok() && win::current()==Ok(BASE),2000,false)?;
        let t=Instant::now();
        service::set(&self.id,self.brightness)?;
        log(format!("Brightness restored and verified {}% in {:?}",self.brightness,t.elapsed()));
        self.verify()?;
        guard(win::current()?==BASE,"Desktop changed during recovery")?;
        fs::remove_file(journal()).map_err(|e|format!("Desktop restored but journal retained: {e}"))?;
        Ok(())
    }
}
struct Recovery<'a>(&'a Display,bool);
impl Recovery<'_>{
    fn finish(&mut self)->Result<()>{
        let t=Instant::now();
        let mut last=String::new();
        for _ in 0..3{
            match self.0.restore(){
                Ok(())=>{
                    self.1=false;
                    win::ACTIVE.store(false,Ordering::SeqCst);
                    log(format!("Restored 2560x1600 @ 165 Hz, panel healthy in {:?}",t.elapsed()));
                    return Ok(())
                }
                Err(e)=>{last=e;pause(300)}
            }
        }
        self.1=false;
        Err(format!("RECOVERY PENDING: {last}. Keep recovery.json. Restart Windows and use 1.3.0 Stop and restore."))
    }
}
impl Drop for Recovery<'_>{
    fn drop(&mut self){if self.1 {let _=self.finish();}}
}
fn monitor(display:&Display,watch:bool)->Result<()>{
    let start=Instant::now();
    let mut usage=service::Usage::start();
    let mut missing=None;
    let mut mismatch=0;
    let mut last=None;
    loop{
        check_stop()?;
        guard(display.disabled(),"Display route or device changed")?;
        let (game,foreground)=win::game()?;
        let current=win::current()?;
        if last!=Some((current,foreground)){
            log(format!("+{:.1}s mode {current:?} | VALORANT focused: {foreground}",start.elapsed().as_secs_f32()));
            last=Some((current,foreground));
        }
        if !watch {
            if game || start.elapsed().as_secs()>=10 {return Ok(())}
        }else{
            if game {missing=None}
            else if missing.get_or_insert_with(Instant::now).elapsed().as_secs()>=4 {return Ok(())}
            if foreground && start.elapsed().as_secs()>=30 && current!=TARGET {mismatch+=1}else{mismatch=0}
            guard(mismatch<4,"Persistent foreground mismatch. Restoring without forcing another mode.")?;
        }
        usage.report("Active",false);
        pause(250);
    }
}
fn execute(watch:bool)->Result<()>{
    win::arm()?;
    guard(!win::game()?.0,"Close VALORANT before starting")?;
    Display::preflight()?;
    let confirm=if watch {"PLAY"}else{"TEST"};
    guard(ask(&format!("This sets brightness to 100%, temporarily disables the monitor entry and changes resolution. Ctrl+Alt+F10 stops. Type {confirm} to proceed."))==confirm,"Cancelled")?;
    check_stop()?;
    guard(!win::game()?.0,"Close VALORANT and try again")?;
    if !watch {
        log("Starting 10-second preview. Do not launch VALORANT.");
        return session(false)
    }
    let listener=service::Listener::start()?;
    loop{
        check_stop()?;
        listener.wait()?;
        log("VALORANT detected");
        session(true)?;
        check_stop()?;
    }
}
fn session(watch:bool)->Result<()>{
    let start=Instant::now();
    let mut display=Display::preflight()?;
    let t=Instant::now();
    display.brightness=service::brightness(&display.id)?;
    log(format!("Original brightness {}% captured in {:?}",display.brightness,t.elapsed()));
    check_stop()?;
    let t=Instant::now();
    recovery::Snapshot::new(display.id.clone(),display.brightness).save()?;
    let mut recovery=Recovery(&display,true);
    win::ACTIVE.store(true,Ordering::SeqCst);
    log(format!("Recovery journal {:?}",t.elapsed()));
    let t=Instant::now();
    let watchdog=recovery::Watchdog::start()?;
    log(format!("Recovery guard armed in {:?}",t.elapsed()));
    let result=display.apply(watch).and_then(|_|{
        log(format!("Preparation total {:?}",start.elapsed()));
        monitor(&display,watch)
    });
    log("Restoring original display...");
    let restored=recovery.finish();
    watchdog.done();
    restored?;
    result
}
fn run()->Result<()>{
    fs::create_dir_all(root()).map_err(|e|e.to_string())?;
    log("StretchPilot Rust 2.0.0-alpha.2");
    if journal().try_exists().map_err(|e|e.to_string())? {return recovery::manual()}
    match ask("1   Benchmark and read brightness (no display changes)\n2   Preview stretch and brightness for 10 seconds\n3   Watch repeated VALORANT launches\nEnter a number or press Enter to exit:").as_str(){
        "1"=>{
            for _ in 0..5{Display::preflight()?;}
            let t=Instant::now();
            let level=service::brightness(&win::route()?.panel()?)?;
            log(format!("Brightness read {level}% in {:?}",t.elapsed()));
            log("Checks passed. No display changes.");
            Ok(())
        },
        "2"=>execute(false),
        "3"=>execute(true),
        _=>Ok(())
    }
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
    if let Err(e)=run(){log(format!("Stopped: {e}"))}
    ask("Log: %LOCALAPPDATA%\\StretchPilot\\alpha2.log | Press Enter to exit.");
}
#[cfg(test)]
mod tests{
    use super::*;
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
