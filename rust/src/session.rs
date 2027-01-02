// Shared verbatim by the Windows app and the in-memory simulation tests.
// The record is the one that this session wrote, or the one that recovery works from.
// Replaced: the saved mode was put back, which also applied it, and the desktop has not been verified since.
struct Display {path:win::Path,id:String,brightness:Option<u8>,saved:Mode,stretch:Option<Mode>,record:Option<recovery::Snapshot>,replaced:std::cell::Cell<bool>}
// Names the refresh rate that a session returned to although another program had changed it.
const BACK:&str="The desktop is back at ";
// Ends a session whose helper takes over. The dashboard may close although a record is pending.
const HANDED:&str="VALORANT is still open. The recovery helper finishes after it closes.";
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
        let display=Self{path,id,brightness:None,saved:win::saved()?,stretch:Some(target()),record:None,replaced:Default::default()};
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
        win::change(desktop(),None)?;
        win::change(target(),None)?;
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
        win::change(target(),Some(&self.path))?;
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
    // True means that the saved mode was replaced, and with it the current one.
    fn keep_desktop(&self)->Result<bool>{
        let now=win::saved()?;
        if !self.ours(now) || now==self.saved{return Ok(false)}
        self.verify()?;
        self.replaced.set(true);
        win::keep(self.saved,&self.path,&self.id,now)?;
        self.verify()?;
        guard(win::saved()?==self.saved,"Windows did not save the desktop mode")?;
        Ok(true)
    }
    // After the game has closed. The refresh rate may have changed since the desktop was
    // restored, for example on battery. That is for the next launch to judge.
    fn settle(&self)->Result<()>{
        // The panel can be missing for a moment while the game lets go of the screen.
        wait_for(||self.verify().is_ok(),4000,false)?;
        let kept=self.keep_desktop();
        self.verify()?;
        let now=win::current()?;
        // The saved mode can differ from the desktop of this session. It is in use after it was put
        // back, also in an attempt before this one, and after a game lets go of the screen.
        if self.ours(now) || now!=desktop() && (self.replaced.get() || now==self.saved && !normal(now)){win::change(desktop(),Some(&self.path))?}
        wait_for(||self.verify().is_ok() && win::current().is_ok_and(|m|!self.ours(m)),2000,false)?;
        self.replaced.set(false);
        kept?;
        guard(normal(win::current()?),"Desktop mode changed after restoration. Check display settings before restarting")
    }
    // The last step once the game has closed. Checked and cleared in one attempt, so that a
    // mode saved in between is corrected by the next one.
    fn finish(&self)->Result<()>{
        retry(||{self.settle()?;self.clear(false)}).map_err(|e|format!("RECOVERY PENDING: {e}"))
    }
    fn restore(&self)->Result<()>{
        if win::problem(&self.id)?==22 {win::toggle(&self.id,true)?}
        wait_for(||self.verify().is_ok(),4000,false)?;
        // Reported at the end, so a failure does not hold back the rest.
        let kept=self.keep_desktop();
        wait_for(||self.verify().is_ok(),4000,false)?;
        if win::current()?!=desktop() {win::change(desktop(),Some(&self.path))?}
        wait_for(||self.verify().is_ok() && win::current()==Ok(desktop()),2000,false)?;
        self.replaced.set(false);
        if let Some(level)=self.brightness{
            let t=Instant::now();
            // The interface can need a few seconds after the monitor entry is enabled again.
            // If it does not come back in time, the next line says what is wrong.
            let _=wait_for(||service::ready(&self.id),4000,false);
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
        let saved=win::saved()?;
        guard((playing || normal(win::current()?)) && !self.ours(saved),"Desktop changed before recovery completed")?;
        // An old record does not name the stretch, so nothing else would notice that it was saved.
        guard(self.stretch.is_some() || normal(saved),OTHER_DESKTOP)?;
        // Another session may have written its own by now.
        guard(self.record.is_some() && recovery::load().ok()==self.record,"Recovery record changed")?;
        fs::remove_file(journal()).map_err(|e|format!("Desktop restored but journal retained: {e}"))?;
        Ok(())
    }
}
const OTHER_DESKTOP:&str="Windows has another desktop resolution saved. Choose yours again in display settings";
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
    // True means that the record is gone as well. It may only go once the game has certainly
    // closed. Until then the game can return to the stretch, and another tool can save it.
    fn restore(&mut self,closed:impl Fn()->bool)->Result<bool>{
        let t=Instant::now();
        let mut cleared=false;
        let result=retry(||{
            self.0.restore()?;
            cleared=closed();
            if cleared{self.0.clear(false)}else{Ok(())}
        });
        self.1=false;
        result.map_err(|last|format!("RECOVERY PENDING: {last}. Restart Windows, then open Recovery."))?;
        win::ACTIVE.store(false,Ordering::SeqCst);
        log(format!("Restored {}x{} @ {} Hz, panel healthy in {:?}",desktop()[0],desktop()[1],desktop()[2],t.elapsed()));
        Ok(cleared)
    }
}
impl Drop for Recovery<'_>{
    // The record stays. The helper waits for the game and clears it.
    fn drop(&mut self){if self.1 {let _=self.restore(||false);}}
}
// Detection serves the desktop it was started with. On battery a tool may have lowered the refresh
// rate and saved it. Then that is the desktop, and the one to return to. A rate that is not saved
// belongs to a program, unless the last session left it: it returns to its own rate without saving it.
// Anything else stays with the first desktop, and the checks that follow say what is wrong.
fn take_desktop(base:Mode,last:Mode)->Result<()>{
    crate::select_desktop(base)?;
    let Ok(now)=win::current() else{return Ok(())};
    if now==base || !normal(now){return Ok(())}
    let saved=win::saved()?;
    guard(saved==now || now==last,&format!("The desktop is at {} Hz, but Windows has {} x {} at {} Hz saved. Choose the desktop mode again in display settings",
        now[2],saved[0],saved[1],saved[2]))?;
    crate::select_desktop(now)?;
    log(format!("This session uses {} Hz, like the desktop.",now[2]));
    Ok(())
}
fn execute(watch:bool)->Result<()>{
    let _lock=win::arm()?;
    guard(matches!(journal().try_exists(),Ok(false)),"Recovery pending. Open Recovery first.")?;
    guard(!win::game()?.0,"Close VALORANT before starting")?;
    Display::preflight()?;
    check_stop()?;
    guard(!win::game()?.0,"Close VALORANT and try again")?;
    if !watch {
        log("Starting 10-second preview. Do not launch VALORANT.");
        return session(None,desktop(),&mut desktop())?.map_or(Ok(()),Err)
    }
    // A session can change desktop(), so the first one is kept here.
    let base=desktop();
    let mut last=base;
    static LISTENER:std::sync::Mutex<Option<service::Listener>>=std::sync::Mutex::new(None);
    // After a panic in a session the subscription is in an unknown state, so begin a new one.
    let mut slot=LISTENER.lock().unwrap_or_else(|broken|{
        LISTENER.clear_poison();
        let mut slot=broken.into_inner();
        *slot=None;
        slot
    });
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
        match session(slot.as_ref(),base,&mut last)?{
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
        // Without an original there is nothing to return to, so the session then leaves it alone.
        match service::brightness(&display.id){
            Ok(original)=>{
                display.brightness=Some(original);
                log(format!("Original brightness {original}% captured in {:?}",t.elapsed()));
            }
            Err(e)=>log(format!("Brightness is unavailable and stays unchanged in this session. {e}")),
        }
    }
    check_stop()?;
    let t=Instant::now();
    let record=recovery::Snapshot::capture(display.id.clone(),display.brightness,display.saved);
    recovery::save(&record)?;
    display.record=Some(record);
    win::ACTIVE.store(true,Ordering::SeqCst);
    log(format!("Recovery journal {:?}",t.elapsed()));
    let t=Instant::now();
    match recovery::Watchdog::start(){
        Ok(watchdog)=>{
            log(format!("Recovery guard armed in {:?}",t.elapsed()));
            Ok((display,watchdog))
        }
        // Nothing has been changed yet, so there is nothing to put back. A mode that somebody
        // else has chosen in the meantime stays.
        Err(error)=>{
            retry(||display.clear(true)).map_err(|e|format!("RECOVERY PENDING: {e}"))?;
            win::ACTIVE.store(false,Ordering::SeqCst);
            Err(error)
        }
    }
}
// This launch cannot be served and the display is untouched, for example with another
// resolution. Leave the game alone and be ready again after it has closed.
fn skip(reason:&str,listener:&service::Listener)->Result<()>{
    log(format!("{SKIPPED}{}.",reason.trim_end_matches('.')));
    monitor::wait_for_exit(Some(listener),check_stop)
}
// Base is the desktop that detection was started with, last the one that the previous session left.
fn session(listener:Option<&service::Listener>,base:Mode,last:&mut Mode)->Result<Option<String>>{
    let watch=listener.is_some();
    let start=Instant::now();
    let chosen=if watch{take_desktop(base,*last)}else{Ok(())};
    let (display,watchdog)=match (chosen.and_then(|_|prepare()),listener){
        (Ok(ready),_)=>ready,
        // A record that is there by now belongs to a recovery, and that comes first.
        (Err(e),Some(events)) if e!="Stop requested" && matches!(journal().try_exists(),Ok(false))=>return skip(&e,events).map(|_|None),
        (Err(e),_)=>return Err(e),
    };
    let mut recovery=Recovery(&display,true);
    let result=display.apply(watch).and_then(|_|{
        log(format!("Preparation total {:?}",start.elapsed()));
        monitor::run(&display,listener)
    });
    if let Err(e)=&result{if watch && e!="Stop requested"{log(format!("Interrupted: {e}"))}}
    let moved=watch && win::current().is_ok_and(|now|now[2]!=desktop()[2]);
    log("Restoring original display...");
    let over=recovery.restore(||match result{
        // Here monitoring itself saw the game close.
        Ok(monitor::End::Complete) if watch=>true,
        // A preview normally has no game at all. A failed process list proves nothing.
        _=>!watch && win::game().is_ok_and(|g|!g.0),
    }).and_then(|cleared|{
        if cleared{return Ok(())}
        log("Desktop restored. Waiting for VALORANT to exit.");
        // A stop has done its work by now, so only leaving the app or Windows ends this.
        match monitor::wait_for_exit(listener,||guard(win::leaving()==0,"Leaving")){
            Ok(())=>display.finish(),
            // Nothing can change the desktop after Windows has ended the session.
            Err(_) if win::leaving()==win::SIGN_OUT=>retry(||display.clear(true)).map_err(|e|format!("RECOVERY PENDING: {e}")),
            Err(_)=>Err(HANDED.into()),
        }
    });
    if over.as_ref().is_err_and(|e|e==HANDED){watchdog.hand_over()}else{watchdog.done()}
    if over.is_ok(){
        *last=desktop();
        // Exact, but visible if the charger was plugged in or out meanwhile.
        if moved && win::current()==Ok(desktop()){log(format!("{BACK}{} Hz, as before the game.",desktop()[2]))}
    }
    // A stop during the wait ends detection now.
    after_restore(watch,over,result,check_stop)
}
