// Shared verbatim by the Windows app and the in-memory simulation tests.
struct Display {path:win::Path,id:String,brightness:u8}
#[derive(Clone,Copy,Debug,PartialEq)]
enum Panel{Disabled,Changed,Blocked}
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
        guard(desktop==BASE,&format!("Set Windows to {} x {} at {} Hz first. It is now {} x {} at {} Hz. No changes made",
            BASE[0],BASE[1],BASE[2],desktop[0],desktop[1],desktop[2]))?;
        let panel=start.elapsed();
        win::change(BASE,true)?;
        win::change(target(),true)?;
        log(format!("Panel check {panel:?} | mode checks {:?} | preflight total {:?}",start.elapsed()-panel,start.elapsed()));
        Ok(display)
    }
    fn panel(&self)->Panel{
        match win::query_route(){
            Err(win::RouteError::Blocked)=>Panel::Blocked,
            Ok(route) if route.same(&self.path) && win::problem(&self.id)==Ok(22)=>Panel::Disabled,
            _=>Panel::Changed,
        }
    }
    fn disabled(&self)->bool{self.panel()==Panel::Disabled}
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
        let (mut tries,mut waiting)=(0,false);
        while tries<3{
            match self.0.restore(){
                Ok(())=>{
                    self.1=false;
                    win::ACTIVE.store(false,Ordering::SeqCst);
                    log(format!("Restored 2560x1600 @ 165 Hz, panel healthy in {:?}",t.elapsed()));
                    return Ok(())
                }
                Err(e)=>{
                    last=e;
                    // A locked PC can refuse every query. Giving up would leave
                    // the display changed, so only count attempts that could work.
                    if !win::blocked(){tries+=1;}
                    else if !waiting{
                        waiting=true;
                        log("Windows is not allowing display queries. Restoration continues after you unlock.");
                    }
                    pause(300)
                }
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
        return session(None)?.map_or(Ok(()),Err)
    }
    static LISTENER:std::sync::Mutex<Option<service::Listener>>=std::sync::Mutex::new(None);
    let mut slot=LISTENER.lock().map_err(|_|"Restart StretchPilot")?;
    drop_dead(&mut slot);
    if slot.is_none(){*slot=Some(service::Listener::start()?);}
    let (mut lost,mut failed)=(0u32,0);
    loop{
        check_stop()?;
        // A subscription can fail during monitoring, outside Listener::wait.
        // Discarding stale events is safe. wait() checks running games first.
        drop_dead(&mut slot);
        let since=Instant::now();
        let waited=match slot.as_ref(){
            Some(listener)=>listener.wait(),
            None=>service::Listener::start().and_then(|new|slot.insert(new).wait()),
        };
        if let Err(e)=waited{
            if e=="Stop requested"{return Err(e)}
            // The display is untouched here, so subscribing again is safe.
            *slot=None;
            if since.elapsed()>=std::time::Duration::from_secs(60){lost=0;}
            lost+=1;
            if lost>5{return Err(e)}
            log(format!("Launch detection interrupted: {e}. Trying again in {} seconds.",1<<lost));
            for _ in 0..4<<lost{check_stop()?;pause(250);}
            continue
        }
        lost=0;
        log("VALORANT detected");
        match session(slot.as_ref())?{
            None=>failed=0,
            Some(reason)=>{
                failed+=1;
                guard(failed<3,&format!("{reason}. Detection stopped after three interrupted sessions"))?;
            }
        }
        check_stop()?;
    }
}
fn drop_dead(slot:&mut Option<service::Listener>){
    if slot.as_ref().is_some_and(|listener|listener.changed().is_err()){*slot=None;}
}
// None is a normal end. Some is a failure after which the desktop was verified and
// the game has exited, so the next launch can be served. Err ends detection.
fn after_restore(watch:bool,restored:Result<()>,result:Result<monitor::End>,wait:impl FnOnce()->Result<()>)->Result<Option<String>>{
    restored?;
    match result{
        Ok(monitor::End::Complete)=>Ok(None),
        Ok(monitor::End::Mismatch)=>wait().map(|_|None),
        Err(e) if watch && e!="Stop requested"=>{
            log(format!("Interrupted: {e}"));
            wait()?;
            Ok(Some(e))
        }
        Err(e)=>Err(e),
    }
}
fn session(listener:Option<&service::Listener>)->Result<Option<String>>{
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
    after_restore(watch,restored,result,||{
        monitor::wait_for_exit(listener.ok_or("Unexpected preview mismatch")?)?;
        check_stop()?;
        // The game may have changed mode again after restoration. Only observe.
        display.verify()?;
        guard(win::current()?==BASE,"Desktop mode changed after restoration. Check display settings before restarting.")
    })
}
