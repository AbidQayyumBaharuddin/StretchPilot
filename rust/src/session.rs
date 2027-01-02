// Shared verbatim by the Windows app and the in-memory simulation tests.
struct Display {path:win::Path,id:String,brightness:Option<u8>,saved:Mode,stretch:Option<Mode>}
// Unknown means that Windows gave no answer. That is neither a match nor a change.
#[derive(Clone,Copy,Debug,PartialEq)]
enum Panel{Disabled,Changed,Blocked,Unknown}
// The refresh rate may differ. Tools such as G-Helper lower it on battery, and the
// picture is still stretched. Applying and restoring check the exact mode.
fn showing_target(mode:Mode)->bool{mode[..2]==target()[..2] && mode[3]==target()[3]}
fn leftover(mode:Mode)->bool{showing_target(mode) && mode[..2]!=desktop()[..2]}
fn normal(mode:Mode)->bool{mode[..2]==desktop()[..2] && mode[3]==desktop()[3]}
impl Display {
    fn verify(&self)->Result<()>{
        let now=win::route()?;
        guard(now.same(&self.path) && now.panel()?==self.id && win::problem(&self.id)?==0,"Original panel is unavailable")
    }
    // The normal desktop, verified. Changes nothing.
    fn healthy()->Result<Self>{
        let path=win::route()?;
        let id=path.panel()?;
        let display=Self{path,id,brightness:None,saved:win::saved()?,stretch:Some(target())};
        display.verify()?;
        let (now,usual)=(win::current()?,desktop());
        guard(now==usual,&format!("Set Windows to {} x {} at {} Hz first. It is now {} x {} at {} Hz",
            usual[0],usual[1],usual[2],now[0],now[1],now[2]))?;
        Ok(display)
    }
    fn preflight()->Result<Self>{
        let start=Instant::now();
        let display=Self::healthy()?;
        let panel=start.elapsed();
        guard(crate::modes::game(target(),desktop()),"Choose a mode supported by this laptop")?;
        guard(crate::modes::desktop(display.saved) && !leftover(display.saved),
            "Windows saved the game resolution as your desktop. Choose yours again in display settings")?;
        win::change(desktop(),true)?;
        win::change(target(),true)?;
        log(format!("Panel check {panel:?} | mode checks {:?} | preflight total {:?}",start.elapsed()-panel,start.elapsed()));
        Ok(display)
    }
    fn panel(&self)->Panel{
        match win::query_route(){
            Err(win::RouteError::Blocked)=>Panel::Blocked,
            Err(win::RouteError::Query(_))=>Panel::Unknown,
            Ok(route) if route.same(&self.path)=>match win::problem(&self.id){
                Ok(22)=>Panel::Disabled,
                Ok(_)=>Panel::Changed,
                Err(_)=>Panel::Unknown,
            },
            _=>Panel::Changed,
        }
    }
    fn disabled(&self)->bool{self.panel()==Panel::Disabled}
    fn apply(&self,watch:bool)->Result<()>{
        check_stop()?;
        self.verify()?;
        guard(win::current()?==desktop() && win::game()?.0==watch,"Desktop or game changed")?;
        let t=Instant::now();
        if self.brightness.is_some(){
            service::set(&self.id,level())?;
            log(format!("Brightness verified {}% in {:?}",level(),t.elapsed()));
        }
        check_stop()?;
        self.verify()?;
        guard(win::current()?==desktop() && win::game()?.0==watch,"Game or display changed during brightness adjustment")?;
        let t=Instant::now();
        win::toggle(&self.id,false)?;
        wait_for(||self.disabled(),2200,true)?;
        log(format!("Panel transition {:?}",t.elapsed()));
        guard(win::game()?.0==watch && self.disabled(),"Route or game changed")?;
        check_stop()?;
        guard(win::saved()?==self.saved,"Saved desktop changed during preparation")?;
        let t=Instant::now();
        win::change(target(),false)?;
        wait_for(||self.disabled() && win::current()==Ok(target()),2000,true)?;
        log(format!("Target verified {}x{} @ {} Hz in {:?}",target()[0],target()[1],target()[2],t.elapsed()));
        Ok(())
    }
    // The stretch of this session, at any refresh rate. Another mode is not ours to correct.
    fn ours(&self,mode:Mode)->bool{
        self.stretch.is_some_and(|stretch|mode[..2]==stretch[..2] && mode[3]==stretch[3] && mode[..2]!=desktop()[..2])
    }
    // Windows returns to its saved mode whenever a full-screen game lets go of the
    // screen. A tool that changes the refresh rate during a game also saves the
    // stretched resolution there, and the desktop would stay stretched afterwards.
    // This also applies the desktop mode, so never call it while the stretch is in use.
    fn keep_desktop(&self)->Result<()>{
        let now=win::saved()?;
        if !self.ours(now) || now==self.saved{return Ok(())}
        self.verify()?;
        win::keep(self.saved,&self.path,&self.id,now)?;
        self.verify()?;
        guard(win::saved()?==self.saved,"Windows did not save the desktop mode")
    }
    // After the game has closed. The refresh rate may have changed since the desktop was
    // restored, for example on battery. That is for the next launch to judge.
    fn settle(&self)->Result<()>{
        retry(||{
            self.verify()?;
            let kept=self.keep_desktop();
            self.verify()?;
            if self.ours(win::current()?){win::change(desktop(),false)?}
            wait_for(||self.verify().is_ok() && win::current().is_ok_and(|m|!self.ours(m)),2000,false)?;
            kept?;
            guard(normal(win::current()?),"Desktop mode changed after restoration. Check display settings before restarting")
        })
    }
    fn restore(&self)->Result<()>{
        if win::problem(&self.id)?==22 {win::toggle(&self.id,true)?}
        wait_for(||self.verify().is_ok(),4000,false)?;
        // Reported at the end, so a failure does not hold back the rest.
        let kept=self.keep_desktop();
        wait_for(||self.verify().is_ok(),4000,false)?;
        if win::current()?!=desktop() {win::change(desktop(),false)?}
        wait_for(||self.verify().is_ok() && win::current()==Ok(desktop()),2000,false)?;
        if let Some(level)=self.brightness{
            let t=Instant::now();
            service::set(&self.id,level)?;
            log(format!("Brightness restored and verified {level}% in {:?}",t.elapsed()));
        }
        self.verify()?;
        guard(win::current()?==desktop(),"Desktop changed during recovery")?;
        kept?;
        Ok(())
    }
    // A game that is still open may use a mode of its own. Windows leaves that for the
    // saved one when it closes, so the saved one has to be right in every case.
    fn clear(&self,playing:bool)->Result<()>{
        self.verify()?;
        guard((playing || normal(win::current()?)) && !self.ours(win::saved()?),"Desktop changed before recovery completed")?;
        fs::remove_file(journal()).map_err(|e|format!("Desktop restored but journal retained: {e}"))?;
        Ok(())
    }
}
// Three attempts. Nothing can be verified on a locked PC or beside another screen.
// Giving up would leave the display changed, so only count attempts that could work.
fn retry(mut attempt:impl FnMut()->Result<()>)->Result<()>{
    let (mut tries,mut waiting)=(0,None);
    loop{
        let Err(e)=attempt() else{return Ok(())};
        let obstacle=if win::blocked(){"Windows is not allowing display queries. Restoration continues after you unlock."}
            else if win::other_screen(){OTHER_SCREEN}
            else{""};
        if obstacle.is_empty(){
            tries+=1;
            if tries==3{return Err(e)}
        }else if waiting!=Some(obstacle){
            waiting=Some(obstacle);
            log(obstacle);
        }
        pause(300);
    }
}
struct Recovery<'a>(&'a Display,bool);
impl Recovery<'_>{
    fn finish(&mut self)->Result<()>{
        self.restore(false)
    }
    fn restore(&mut self,defer:bool)->Result<()>{
        let t=Instant::now();
        let result=retry(||{
            self.0.restore()?;
            if defer{Ok(())}else{self.0.clear(false)}
        });
        self.1=false;
        result.map_err(|last|format!("RECOVERY PENDING: {last}. Restart Windows, then open Recovery."))?;
        win::ACTIVE.store(false,Ordering::SeqCst);
        log(format!("Restored {}x{} @ {} Hz, panel healthy in {:?}",desktop()[0],desktop()[1],desktop()[2],t.elapsed()));
        Ok(())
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
    let (mut lost,mut failed)=(0u32,0);
    loop{
        check_stop()?;
        // A subscription can fail during monitoring, outside Listener::wait, and the first
        // one can come too early at sign-in. Discarding stale events is safe, because
        // wait() checks running games first.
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
// Checks the display, records how to restore it and arms the guard. Changes nothing yet.
fn prepare()->Result<(Display,recovery::Watchdog)>{
    let mut display=Display::preflight()?;
    if level()!=0{
        let t=Instant::now();
        let original=service::brightness(&display.id)?;
        display.brightness=Some(original);
        log(format!("Original brightness {original}% captured in {:?}",t.elapsed()));
    }
    check_stop()?;
    let t=Instant::now();
    recovery::Snapshot::capture(display.id.clone(),display.brightness,display.saved).save()?;
    win::ACTIVE.store(true,Ordering::SeqCst);
    log(format!("Recovery journal {:?}",t.elapsed()));
    let t=Instant::now();
    match recovery::Watchdog::start(){
        Ok(watchdog)=>{
            log(format!("Recovery guard armed in {:?}",t.elapsed()));
            Ok((display,watchdog))
        }
        // Drop is a last resort and cannot report a retained journal.
        Err(error)=>Recovery(&display,true).finish().and(Err(error)),
    }
}
// This launch cannot be served and the display is untouched, for example on battery with
// another refresh rate. Leave the game alone and be ready again after it has closed.
fn skip(reason:&str,listener:&service::Listener)->Result<()>{
    // Detection keeps the desktop it was started with, and either one can be the usual one.
    let rate=win::current().is_ok_and(|now|normal(now) && now!=desktop());
    log(format!("{SKIPPED}{}.{}",reason.trim_end_matches('.'),
        if rate{" To play at this refresh rate, stop and start detection."}else{""}));
    monitor::wait_for_exit(Some(listener),check_stop)
}
fn session(listener:Option<&service::Listener>)->Result<Option<String>>{
    let watch=listener.is_some();
    let start=Instant::now();
    let (display,watchdog)=match (prepare(),listener){
        (Ok(ready),_)=>ready,
        // A record that is there by now belongs to a recovery, and that comes first.
        (Err(e),Some(events)) if e!="Stop requested" && !journal().exists()=>return skip(&e,events).map(|_|None),
        (Err(e),_)=>return Err(e),
    };
    let mut recovery=Recovery(&display,true);
    let result=display.apply(watch).and_then(|_|{
        log(format!("Preparation total {:?}",start.elapsed()));
        monitor::run(&display,listener)
    });
    log("Restoring original display...");
    // Keep both the journal and the helper until the game has released its mode.
    let defer=matches!(result,Ok(monitor::End::Mismatch)) ||
        (watch && result.as_ref().is_err_and(|e|e!="Stop requested"));
    let restored=recovery.restore(defer);
    let outcome=after_restore(watch,restored,result,||{
        log("Desktop restored. Waiting for VALORANT to exit.");
        let waited=monitor::wait_for_exit(Some(listener.ok_or("Unexpected preview mismatch")?),check_stop);
        // Stopped, or the processes cannot be listed. Never write while the game may be open.
        let playing=if waited.is_ok(){Ok(false)}else{win::game().map(|g|g.0)};
        if playing==Ok(false){display.settle()}else{display.verify()}
            .and_then(|_|retry(||display.clear(playing==Ok(true))))
            .map_err(|e|format!("RECOVERY PENDING: {e}"))?;
        waited?;
        check_stop()
    });
    watchdog.done();
    outcome
}
