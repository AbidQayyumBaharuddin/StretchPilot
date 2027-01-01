// Shared verbatim by the Windows app and the in-memory simulation tests.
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
        win::change(target(),true)?;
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
        service::set(&self.id,level())?;
        log(format!("Brightness verified {}% in {:?}",level(),t.elapsed()));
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
        win::change(target(),false)?;
        wait_for(||self.disabled() && win::current()==Ok(target()),2000,true)?;
        log(format!("Target verified {}x{} @ 165 Hz in {:?}",target()[0],target()[1],t.elapsed()));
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
fn execute(watch:bool)->Result<()>{
    let _lock=win::arm()?;
    guard(!journal().exists(),"Recovery pending. Open Recovery first.")?;
    guard(!win::game()?.0,"Close VALORANT before starting")?;
    Display::preflight()?;
    check_stop()?;
    guard(!win::game()?.0,"Close VALORANT and try again")?;
    if !watch {
        log("Starting 10-second preview. Do not launch VALORANT.");
        return session(None)
    }
    static LISTENER:std::sync::Mutex<Option<service::Listener>>=std::sync::Mutex::new(None);
    let mut slot=LISTENER.lock().map_err(|_|"Restart StretchPilot")?;
    // A subscription can fail during monitoring, outside Listener::wait.
    // Discard stale events on manual restart. wait() checks running games first.
    if slot.as_ref().is_some_and(|listener|listener.changed().is_err()){*slot=None;}
    if slot.is_none(){*slot=Some(service::Listener::start()?);}
    let listener=slot.as_ref().unwrap();
    loop{
        check_stop()?;
        if let Err(e)=listener.wait(){if e!="Stop requested"{*slot=None;}return Err(e)}
        log("VALORANT detected");
        session(Some(listener))?;
        check_stop()?;
    }
}
fn after_restore(restored:Result<()>,result:Result<monitor::End>,wait:impl FnOnce()->Result<()>)->Result<()>{
    restored?;
    match result?{
        monitor::End::Complete=>Ok(()),
        monitor::End::Mismatch=>wait(),
    }
}
fn session(listener:Option<&service::Listener>)->Result<()>{
    let watch=listener.is_some();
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
    let watchdog=match recovery::Watchdog::start(){
        Ok(guard)=>guard,
        Err(error)=>{
            // Drop is a last resort and cannot report a retained journal.
            recovery.finish()?;
            return Err(error)
        }
    };
    log(format!("Recovery guard armed in {:?}",t.elapsed()));
    let result=display.apply(watch).and_then(|_|{
        log(format!("Preparation total {:?}",start.elapsed()));
        monitor::run(&display,listener)
    });
    log("Restoring original display...");
    let restored=recovery.finish();
    watchdog.done();
    after_restore(restored,result,||{
        monitor::wait_for_exit(listener.ok_or("Unexpected preview mismatch")?)?;
        check_stop()?;
        // The game may have changed mode again after restoration. Only observe.
        display.verify()?;
        guard(win::current()?==BASE,"Desktop mode changed after restoration. Check display settings before restarting.")
    })
}
