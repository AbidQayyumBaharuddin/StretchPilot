// Active sessions only. Windows callbacks set flags, never call the display
// driver. Coalescing the flags keeps duplicate notifications from shortening
// the foreground mismatch window.
use super::*;
use std::sync::atomic::AtomicBool;
use std::ptr::null;

const DISPLAY_CHANGE:u32=0x7e;
const DEVICE_CHANGE:u32=0x219;
const FOREGROUND:u32=3;
static DIRTY:AtomicBool=AtomicBool::new(false);
static FOCUS:AtomicBool=AtomicBool::new(false);
type Proc=unsafe extern "system" fn(isize,u32,usize,isize)->isize;
type Event=extern "system" fn(isize,u32,isize,i32,i32,u32,u32);
#[repr(C)]
struct Class{
    style:u32, callback:Proc, class_extra:i32, window_extra:i32,
    instance:isize, icon:isize, cursor:isize, brush:isize, menu:*const u16, name:*const u16,
}
#[link(name="kernel32")]
extern "system" {
    fn GetModuleHandleW(name:*const u16)->isize;
    fn OpenProcess(access:u32,inherit:i32,pid:u32)->isize;
    fn WaitForSingleObject(handle:isize,ms:u32)->u32;
    fn CloseHandle(handle:isize)->i32;
}
#[link(name="user32")]
extern "system" {
    fn RegisterClassW(class:*const Class)->u16;
    fn UnregisterClassW(name:*const u16,instance:isize)->i32;
    fn CreateWindowExW(ex:u32,class:*const u16,title:*const u16,style:u32,x:i32,y:i32,w:i32,h:i32,parent:isize,menu:isize,instance:isize,param:isize)->isize;
    fn DefWindowProcW(hwnd:isize,msg:u32,w:usize,l:isize)->isize;
    fn DestroyWindow(hwnd:isize)->i32;
    fn SetWinEventHook(min:u32,max:u32,module:isize,callback:Event,pid:u32,tid:u32,flags:u32)->isize;
    fn UnhookWinEvent(hook:isize)->i32;
    fn PeekMessageW(msg:*mut [u64;6],hwnd:isize,min:u32,max:u32,remove:u32)->i32;
    fn DispatchMessageW(msg:*const [u64;6])->isize;
}

unsafe extern "system" fn window_proc(hwnd:isize,msg:u32,w:usize,l:isize)->isize{
    if matches!(msg,DISPLAY_CHANGE|DEVICE_CHANGE){DIRTY.store(true,Ordering::Relaxed);}
    DefWindowProcW(hwnd,msg,w,l)
}
extern "system" fn focus_event(_:isize,_:u32,_:isize,_:i32,_:i32,_:u32,_:u32){
    FOCUS.store(true,Ordering::Relaxed);
}
struct Notifications{hwnd:isize,hook:isize,instance:isize,name:Vec<u16>,registered:bool}
impl Notifications{
    fn new()->Self{
        let name:Vec<u16>="StretchPilotMonitor21".encode_utf16().chain(Some(0)).collect();
        unsafe{
            let instance=GetModuleHandleW(null());
            let class=Class{style:0,callback:window_proc,class_extra:0,window_extra:0,instance,
                icon:0,cursor:0,brush:0,menu:null(),name:name.as_ptr()};
            let registered=RegisterClassW(&class)!=0;
            // A hidden top-level window receives broadcast display changes.
            let hwnd=if registered {CreateWindowExW(0,name.as_ptr(),null(),0,0,0,0,0,0,0,instance,0)}else{0};
            let hook=SetWinEventHook(FOREGROUND,FOREGROUND,0,focus_event,0,0,0);
            Self{hwnd,hook,instance,name,registered}
        }
    }
    fn events(&self)->(bool,bool){
        // Dispatch only messages for our window. The separate stop handler owns
        // thread hotkeys. PeekMessage also delivers out-of-context WinEvents.
        if self.hwnd!=0{
            let mut msg=[0u64;6];
            for _ in 0..32{
                unsafe{
                    if PeekMessageW(&mut msg,self.hwnd,0,0,1)==0{break}
                    DispatchMessageW(&msg);
                }
            }
        }
        (DIRTY.swap(false,Ordering::Relaxed),FOCUS.swap(false,Ordering::Relaxed))
    }
}
impl Drop for Notifications{
    fn drop(&mut self){
        unsafe{
            if self.hook!=0{UnhookWinEvent(self.hook);}
            if self.hwnd!=0{DestroyWindow(self.hwnd);}
            if self.registered{UnregisterClassW(self.name.as_ptr(),self.instance);}
        }
    }
}

// SYNCHRONIZE allows exit signalling only. If Windows refuses a handle,
// process snapshots remain authoritative. No process memory access.
struct ExitSignal(isize);
impl ExitSignal{
    fn open(pid:u32)->Option<Self>{
        let handle=unsafe{OpenProcess(0x100000,0,pid)};
        if handle==0{None}else{Some(Self(handle))}
    }
    fn ended(&self)->bool{unsafe{WaitForSingleObject(self.0,0)!=258}}
}
impl Drop for ExitSignal{fn drop(&mut self){unsafe{CloseHandle(self.0);}}}

struct Processes<S=ExitSignal>{ids:Vec<u32>,signals:Vec<S>,checked:Option<Instant>}
impl<S> Default for Processes<S>{
    fn default()->Self{Self{ids:vec![],signals:vec![],checked:None}}
}
impl Processes<ExitSignal>{
    fn refresh(&mut self,force:bool)->Result<bool>{
        self.refresh_with(force,Instant::now,win::game_ids,ExitSignal::open,ExitSignal::ended)
    }
}
impl<S> Processes<S>{
    fn refresh_with(&mut self,force:bool,now:impl Fn()->Instant,
        snapshot:impl FnOnce()->Result<Vec<u32>>,open:impl FnMut(u32)->Option<S>,
        ended:impl Fn(&S)->bool)->Result<bool>{
        // A scan takes about 11 ms and is the main cost during a game. With a handle
        // on every process, exits are signalled and launches arrive as events, so
        // the slow scan only covers a lost event.
        let interval=if self.ids.is_empty(){250}else if self.signals.len()!=self.ids.len(){1000}else{30000};
        let stale=self.checked.is_none_or(|t|now().duration_since(t)>=Duration::from_millis(interval));
        if !force && !stale && !self.signals.iter().any(&ended){return Ok(false)}
        let ids=snapshot()?;
        if ids!=self.ids || self.signals.len()!=ids.len() || self.signals.iter().any(ended){
            self.signals=ids.iter().copied().filter_map(open).collect();
            self.ids=ids;
        }
        self.checked=Some(now());
        Ok(true)
    }
}
#[derive(Default)]
struct Cost{calls:u32,elapsed:Duration}
impl Cost{
    fn add(&mut self,start:Instant){self.calls+=1;self.elapsed+=start.elapsed();}
    fn summary(&self)->String{format!("{} calls in {:.2}ms",self.calls,self.elapsed.as_secs_f64()*1000.0)}
}
#[derive(Default)]
struct Profile{scans:Cost,panel:Cost,mode:Cost,focus:Cost}
impl Profile{
    fn report(&mut self){
        log(format!("Monitor wall time | snapshots {} | panel {} | mode {} | focus {}",
            self.scans.summary(),self.panel.summary(),self.mode.summary(),self.focus.summary()));
        *self=Self::default();
    }
}
const STARTING:Duration=Duration::from_secs(30);
// Checks in a row, four a second, before a foreground mismatch ends the stretch. That is about
// four seconds, for a game that takes long to return. Counted, not timed, so that a PC that
// slept or gave no answer in between does not use them up.
const MISMATCHES:u8=17;
fn mismatch_count(previous:u8,focused:bool,elapsed:Duration,mode:Mode)->u8{
    if focused && elapsed>=STARTING && !showing_target(mode) {previous.saturating_add(1)}else{0}
}

#[derive(Debug,PartialEq)]
pub enum End{Complete,Mismatch}

#[derive(Default)]
struct Watch{mismatch:u8,last:Option<(Mode,bool)>,rate:Option<u32>,blocked:bool,unanswered:u8}
// Checks in a row without an answer before the stretch ends. That is about two seconds.
const PATIENCE:u8=8;
impl Watch{
    // A query that fails says nothing about the display, unlike one that shows a change.
    fn no_answer(&mut self,reason:&str)->Result<bool>{
        if self.unanswered==0{log(format!("{reason}. Checking again."));}
        self.unanswered+=1;
        guard(self.unanswered<PATIENCE,reason)?;
        Ok(false)
    }
    // Only while stretched, so a change made on the desktop is noticed on returning.
    fn new_rate(&mut self,mode:Mode)->bool{
        showing_target(mode) && self.rate.replace(mode[2]).unwrap_or(target()[2])!=mode[2]
    }
    // True means a persistent mismatch. A refused query is not evidence of any
    // change, so nothing is decided until Windows answers again.
    fn check(&mut self,panel:Panel,mode:impl FnOnce()->Result<Mode>,focused:bool,elapsed:Duration)->Result<bool>{
        guard(panel!=Panel::Changed,"Display route or device changed")?;
        if panel==Panel::Unknown{return self.no_answer("Display status unavailable")}
        if (panel==Panel::Blocked)!=self.blocked{
            self.blocked = !self.blocked;
            log(if self.blocked{"Windows paused display queries. Monitoring continues."}else{"Display queries available again."});
        }
        if self.blocked{(self.mismatch,self.unanswered)=(0,0);return Ok(false)}
        let current=match mode(){Ok(mode)=>mode,Err(e)=>return self.no_answer(&e)};
        self.unanswered=0;
        if self.last!=Some((current,focused)){
            if self.new_rate(current){log(format!("{RATE}{} Hz. The stretch stays on.",current[2]));}
            log(format!("+{:.1}s mode {current:?} | VALORANT focused: {focused}",elapsed.as_secs_f32()));
            self.last=Some((current,focused));
        }
        self.mismatch=mismatch_count(self.mismatch,focused,elapsed,current);
        Ok(self.mismatch>=MISMATCHES)
    }
}

fn finished(preview:bool,game:bool,elapsed:Duration,missing:&mut Option<Duration>)->bool{
    if preview{return game || elapsed>=Duration::from_secs(10)}
    if game{*missing=None;return false}
    // While starting, the game can hand over from one process to another. Later its
    // absence means it was closed, and a relaunch is served as a new session.
    let since=*missing.get_or_insert(elapsed);
    elapsed-since>=Duration::from_secs(if since<STARTING{4}else{1})
}

// The launch listener would immediately accept the still-running game.
// Observe its exit only. Never force a mode again.
// Ok only when the game has certainly closed. A process list that cannot be read proves
// nothing, so it is asked for again. The only error is the one that stop returns.
pub fn wait_for_exit(listener:Option<&service::Listener>,stop:impl FnMut()->Result<()>)->Result<()>{
    let start=Instant::now();
    let mut processes=Processes::default();
    observe_exit(stop,||{
        // Handles and snapshots still show the exit if the subscription failed.
        processes.refresh(listener.is_some_and(|l|l.changed().unwrap_or(false)))?;
        Ok((!processes.ids.is_empty(),start.elapsed()))
    },pause)
}
fn observe_exit(mut stop:impl FnMut()->Result<()>,
    mut sample:impl FnMut()->Result<(bool,Duration)>,mut sleep:impl FnMut(u64))->Result<()>{
    let (mut missing,mut failures)=(None,0u32);
    loop{
        stop()?;
        match sample(){
            Ok((game,elapsed))=>{
                failures=0;
                if finished(false,game,elapsed,&mut missing){return Ok(())}
            }
            Err(e)=>{
                if failures==0{log(format!("{e}. Checking again until VALORANT has closed."));}
                missing=None;
                // Up to five seconds apart, and a stop is still noticed at once.
                failures=(failures*2).clamp(1,20);
                for _ in 1..failures{sleep(250);stop()?;}
            }
        }
        sleep(250);
    }
}

// Losing the subscription is no reason to end the stretch during a match. Handles and
// snapshots still show the exit, and the next launch gets a new subscription.
fn launched(news:Result<bool>,lost:&mut bool)->bool{
    news.unwrap_or_else(|e|{
        if !std::mem::replace(lost,true){log(format!("{e}. The stretch stays on."));}
        false
    })
}

// Everything the loop asks Windows, so that the tests can run the same loop on a made-up PC.
trait Pc{
    type Signal;
    fn now(&self)->Instant;
    fn stop(&self)->Result<()>;
    fn events(&self)->(bool,bool);
    // Whether Windows announces display changes, and changes of the foreground window.
    fn announced(&self)->(bool,bool);
    // None in a preview, which has no subscription.
    fn launched(&self)->Option<Result<bool>>;
    fn foreground(&self)->u32;
    fn ids(&self)->Result<Vec<u32>>;
    fn open(&self,pid:u32)->Option<Self::Signal>;
    fn ended(&self,signal:&Self::Signal)->bool;
    fn panel(&self)->Panel;
    fn mode(&self)->Result<Mode>;
    fn sleep(&self,ms:u64);
}
struct Windows<'a>{display:&'a Display,listener:Option<&'a service::Listener>,events:Notifications}
impl Pc for Windows<'_>{
    type Signal=ExitSignal;
    fn now(&self)->Instant{Instant::now()}
    fn stop(&self)->Result<()>{check_stop()}
    fn events(&self)->(bool,bool){self.events.events()}
    fn announced(&self)->(bool,bool){(self.events.hwnd!=0,self.events.hook!=0)}
    fn launched(&self)->Option<Result<bool>>{self.listener.map(|l|l.changed())}
    fn foreground(&self)->u32{win::foreground_pid()}
    fn ids(&self)->Result<Vec<u32>>{win::game_ids()}
    fn open(&self,pid:u32)->Option<ExitSignal>{ExitSignal::open(pid)}
    fn ended(&self,signal:&ExitSignal)->bool{signal.ended()}
    fn panel(&self)->Panel{self.display.panel()}
    fn mode(&self)->Result<Mode>{win::current()}
    fn sleep(&self,ms:u64){pause(ms)}
}
// How long a match goes on without a process list and without proof that the game runs.
const UNLISTED:Duration=Duration::from_secs(10);
pub fn run(display:&Display,listener:Option<&service::Listener>)->Result<End>{
    observe(&Windows{display,listener,events:Notifications::new()})
}
fn observe<P:Pc>(pc:&P)->Result<End>{
    let start=pc.now();
    let elapsed=||pc.now().duration_since(start);
    let mut usage=service::Usage::start();
    let mut profile=Profile::default();
    let mut report=start;
    let mut processes=Processes::default();
    let mut first=true;
    let mut lost=false;
    let mut missing=None;
    let mut watch=Watch::default();
    let mut last_check=None;
    let mut last_fg=0;
    let mut burst_until=start+Duration::from_secs(2);
    // When the game was last known to run, and the last attempt, while the list fails.
    let mut unlisted:Option<(Duration,Duration)>=None;
    let end=loop{
        pc.stop()?;
        let (changed,focus_event)=pc.events();
        let t=Instant::now();
        let fg=pc.foreground();
        profile.focus.add(t);
        let focus_changed=focus_event || last_fg!=fg;
        last_fg=fg;
        let news=pc.launched();
        let preview=news.is_none();
        let new_launch=news.is_none_or(|news|launched(news,&mut lost));
        let t=Instant::now();
        // A failed scan is made up for, as the launch that asked for it is not announced again.
        let wanted=new_launch || unlisted.is_some() || (focus_changed && !processes.ids.contains(&fg));
        let refreshed=if unlisted.is_some_and(|(_,tried)|elapsed()-tried<Duration::from_secs(1)){false}
            else{match processes.refresh_with(wanted,||pc.now(),||pc.ids(),|pid|pc.open(pid),|signal|pc.ended(signal)){
                Ok(refreshed)=>{unlisted=None;refreshed}
                Err(e)=>{
                    if unlisted.is_none(){log(format!("{e}. Checking again."));}
                    // An open handle still proves that the game runs.
                    let running=processes.signals.iter().any(|signal|!pc.ended(signal));
                    let known=if running{elapsed()}else{unlisted.map_or(elapsed(),|(known,_)|known)};
                    unlisted=Some((known,elapsed()));
                    // Absence counts only in one piece.
                    missing=None;
                    guard(elapsed()-known<UNLISTED,&e)?;
                    false
                }
            }};
        if refreshed{profile.scans.add(t);}
        let (shown,focus)=pc.announced();
        if std::mem::take(&mut first){
            log(format!("Monitor | display notifications {shown} | foreground notifications {focus} | exit signals {} of {}",
                processes.signals.len(),processes.ids.len()));
        }
        let game=!processes.ids.is_empty();
        let focused=processes.ids.contains(&fg);
        // A preview always ends on time.
        if (preview || unlisted.is_none()) && finished(preview,game,elapsed(),&mut missing){break End::Complete}

        if changed || focus_changed {burst_until=pc.now()+Duration::from_secs(1);}
        let fast=preview || !shown || watch.mismatch>0 || watch.unanswered>0 || pc.now()<burst_until;
        let due=last_check.is_none_or(|t:Instant|pc.now().duration_since(t)>=Duration::from_secs(2));
        if fast || due || refreshed {
            let t=Instant::now();
            let panel=pc.panel();
            profile.panel.add(t);
            let persistent=watch.check(panel,||{
                let t=Instant::now();
                let mode=pc.mode();
                profile.mode.add(t);
                mode
            },focused,elapsed())?;
            last_check=Some(pc.now());
            if persistent{
                log("Persistent foreground mismatch. Restoring without forcing another mode.");
                break End::Mismatch
            }
        }
        if pc.now().duration_since(report)>=Duration::from_secs(30){
            usage.report("Active",true);
            profile.report();
            report=pc.now();
        }
        pc.sleep(250);
    };
    usage.report("Active",true);
    profile.report();
    Ok(end)
}
#[cfg(test)]
fn log(message:impl AsRef<str>){
    tests::LOG.with(|lines|lines.borrow_mut().push(message.as_ref().into()));
    super::log(message);
}
#[cfg(test)]
mod tests{
    use super::*;
    use std::cell::{Cell,RefCell};
    thread_local!{pub static LOG:RefCell<Vec<String>> =const{RefCell::new(vec![])};}
    fn logged(part:&str)->usize{LOG.with(|lines|lines.borrow().iter().filter(|l|l.contains(part)).count())}
    // A made-up PC with a clock of its own. The script changes it before every pass.
    // A process is a number and a generation, because Windows reuses the numbers.
    #[derive(Clone)]
    struct World{games:Vec<(u32,u32)>,refused:bool,list:bool,fg:u32,panel:Panel,mode:Result<Mode>,
        news:Option<Result<bool>>,events:(bool,bool),announced:(bool,bool),stop:bool}
    impl World{
        fn playing()->Self{Self{games:vec![(1,0)],refused:false,list:true,fg:1,panel:Panel::Disabled,mode:Ok(target()),
            news:Some(Ok(false)),events:(false,false),announced:(true,true),stop:false}}
    }
    #[derive(Clone,Copy,Debug,Default,PartialEq)]
    struct Calls{passes:u32,foreground:u32,ids:u32,ended:u32,panel:u32,mode:u32}
    struct Fake<F>{base:Instant,ms:Cell<u64>,world:RefCell<World>,calls:Cell<Calls>,nap:Cell<Option<(u64,u64)>>,script:RefCell<F>}
    impl<F:FnMut(&mut World,u64)> Fake<F>{
        fn new(world:World,script:F)->Self{
            LOG.with(|lines|lines.borrow_mut().clear());
            let fake=Self{base:Instant::now(),ms:Cell::new(0),world:RefCell::new(world),calls:Cell::default(),nap:Cell::default(),script:RefCell::new(script)};
            fake.sleep(0);
            fake
        }
        fn count(&self,add:impl FnOnce(&mut Calls)){let mut calls=self.calls.get();add(&mut calls);self.calls.set(calls);}
    }
    impl<F:FnMut(&mut World,u64)> Pc for Fake<F>{
        type Signal=(u32,u32);
        fn now(&self)->Instant{self.base+Duration::from_millis(self.ms.get())}
        fn stop(&self)->Result<()>{self.count(|c|c.passes+=1);guard(!self.world.borrow().stop,"Stop requested")}
        fn events(&self)->(bool,bool){std::mem::take(&mut self.world.borrow_mut().events)}
        fn announced(&self)->(bool,bool){self.world.borrow().announced}
        fn launched(&self)->Option<Result<bool>>{
            let mut world=self.world.borrow_mut();
            let news=world.news.clone();
            if news==Some(Ok(true)){world.news=Some(Ok(false));}
            news
        }
        fn foreground(&self)->u32{self.count(|c|c.foreground+=1);self.world.borrow().fg}
        fn ids(&self)->Result<Vec<u32>>{
            self.count(|c|c.ids+=1);
            let world=self.world.borrow();
            guard(world.list,"Cannot list processes")?;
            Ok(world.games.iter().map(|g|g.0).collect())
        }
        fn open(&self,pid:u32)->Option<(u32,u32)>{
            let world=self.world.borrow();
            world.games.iter().copied().find(|g|g.0==pid && !world.refused)
        }
        fn ended(&self,signal:&(u32,u32))->bool{self.count(|c|c.ended+=1);!self.world.borrow().games.contains(signal)}
        fn panel(&self)->Panel{self.count(|c|c.panel+=1);self.world.borrow().panel}
        fn mode(&self)->Result<Mode>{self.count(|c|c.mode+=1);self.world.borrow().mode.clone()}
        fn sleep(&self,ms:u64){
            self.ms.set(self.ms.get()+ms);
            // A PC that sleeps, at this moment and for this long.
            if let Some((at,long))=self.nap.get(){if self.ms.get()==at{self.ms.set(at+long);}}
            (self.script.borrow_mut())(&mut self.world.borrow_mut(),self.ms.get());
        }
    }
    fn minutes(n:u64)->u64{n*60_000}
    fn outcome(world:World,script:impl FnMut(&mut World,u64))->(Result<End>,u64,Calls){
        let fake=Fake::new(world,script);
        let end=observe(&fake);
        (end,fake.ms.get(),fake.calls.get())
    }
    #[test] fn a_steady_match_stays_cheap(){
        // Ten minutes. Scans are by far the most expensive call.
        let (end,_,calls)=outcome(World::playing(),|w,ms|w.stop=ms==minutes(10));
        assert_eq!(end,Err("Stop requested".into()));
        assert_eq!((calls.passes,calls.foreground,calls.ids),(2401,2400,20));
        assert!((300..320).contains(&calls.panel) && calls.mode==calls.panel,"{calls:?}");
        assert!(calls.ended<=2*2400,"{calls:?}");
    }
    #[test] fn a_failing_process_list_does_not_end_a_match(){
        // With a handle on the game it may fail for as long as it likes.
        let (end,_,calls)=outcome(World::playing(),|w,ms|{
            w.list = !(minutes(1)..minutes(9)).contains(&ms);
            if ms==minutes(10){w.games.clear();}
        });
        assert_eq!(end,Ok(End::Complete));
        assert_eq!((logged("Cannot list processes"),logged("Persistent")),(1,0));
        assert!(calls.ids<550,"once a second at most: {calls:?}");
        // Without one a few seconds are bridged, and not more.
        for (gap,survives) in [(1_000,true),(9_000,true),(60_000,false)]{
            let mut world=World::playing();
            world.refused=true;
            let (end,ms,_)=outcome(world,|w,ms|{
                w.list = !(60_000..60_000+gap).contains(&ms);
                if ms==120_000{w.games.clear();}
            });
            assert_eq!(end==Ok(End::Complete),survives,"{gap}");
            assert!(survives || (70_000..72_000).contains(&ms),"{ms}");
        }
    }
    #[test] fn an_ended_handle_is_no_proof_that_the_game_runs(){
        // The game closes and nothing can be listed any more. The desktop must come back.
        let (end,ms,_)=outcome(World::playing(),|w,ms|if ms>=60_000{w.games.clear();w.list=false;w.stop=ms==200_000;});
        assert_eq!(end,Err("Cannot list processes".into()));
        assert!((70_000..72_000).contains(&ms),"{ms}");
    }
    #[test] fn an_unreadable_list_never_counts_as_a_closed_game(){
        // The game ends while nothing can be listed, so its end is only seen afterwards.
        let (end,ms,_)=outcome(World::playing(),|w,ms|{
            if ms==60_000{w.games.clear();}
            w.list = !(60_000..65_000).contains(&ms);
        });
        assert_eq!(end,Ok(End::Complete));
        assert!((66_000..67_500).contains(&ms),"{ms}");
        // Also at the very beginning.
        let (end,ms,_)=outcome(World::playing(),|w,ms|{w.list=ms>=8_000;if ms==60_000{w.games.clear();}});
        assert!(end==Ok(End::Complete) && ms>=61_000,"{ms}");
        // An absence that began before the gap is not continued after it.
        let (end,ms,_)=outcome(World::playing(),|w,ms|{
            if ms==60_000{w.games.clear();}
            w.list = !(60_250..63_000).contains(&ms);
        });
        assert_eq!(end,Ok(End::Complete));
        assert!((64_000..65_500).contains(&ms),"{ms}");
    }
    #[test] fn a_launch_during_a_failed_list_is_still_found(){
        // Its event is used up by the scan that failed, and the first process keeps running.
        let (end,ms,_)=outcome(World::playing(),|w,ms|{
            if ms==50_000{w.games.push((2,0));w.fg=2;w.news=Some(Ok(true));w.mode=Ok(BASE);}
            w.list=ms!=50_000;
        });
        assert_eq!(end,Ok(End::Mismatch));
        assert!(ms<56_000,"{ms}");
    }
    #[test] fn a_slow_return_to_the_game_keeps_the_stretch(){
        // Switched away at 60 s and back at 70 s. The game needs a while to take its mode again.
        for (slow,survives) in [(0,true),(1_000,true),(3_750,true),(4_250,false),(60_000,false)]{
            let (end,ms,_)=outcome(World::playing(),|w,ms|{
                w.fg=if (60_000..70_000).contains(&ms){9}else{1};
                w.mode=Ok(if (60_000..70_000+slow).contains(&ms){BASE}else{target()});
                w.stop=ms==200_000;
            });
            assert_eq!(end,if survives{Err("Stop requested".into())}else{Ok(End::Mismatch)},"{slow}");
            assert!(survives || ms==74_000,"{slow} {ms}");
        }
        // Without the focus the count starts again, and a changed display does not wait.
        let (end,..)=outcome(World::playing(),|w,ms|{
            if ms>=60_000{w.mode=Ok(BASE);w.fg=if ms%4_000==0{9}else{1};}
            w.stop=ms==200_000;
        });
        assert_eq!(end,Err("Stop requested".into()));
        let (end,ms,_)=outcome(World::playing(),|w,ms|{
            if ms>=60_000{w.mode=Ok(BASE);w.fg=1;}
            if ms>=62_000{w.panel=Panel::Changed;}
            w.events.0=ms==60_000;
        });
        assert_eq!((end,ms),(Err("Display route or device changed".into()),62_000));
        // An hour asleep in the middle of it is not an hour of evidence.
        let fake=Fake::new(World::playing(),|w:&mut World,ms|{
            if ms>=60_000{w.mode=Ok(BASE);w.events.0=ms==60_000;}
            if ms>=3_662_000{w.mode=Ok(target());}
            w.stop=ms>=3_700_000;
        });
        fake.nap.set(Some((61_000,3_600_000)));
        assert_eq!(observe(&fake),Err("Stop requested".into()));
    }
    #[test] fn a_second_process_is_found_by_its_event_or_its_focus(){
        // Not only by the slow scan, which would come at 75 or 80 seconds.
        for event in [true,false]{
            let (end,ms,_)=outcome(World::playing(),|w,ms|{
                if event && ms==45_000{w.fg=2;}
                if ms==50_000{w.games.push((2,0));w.mode=Ok(BASE);if event{w.news=Some(Ok(true));}}
                if ms==50_250{w.fg=2;}
            });
            assert_eq!(end,Ok(End::Mismatch),"{event}");
            assert!(ms<56_000,"{event} {ms}");
        }
    }
    #[test] fn without_notifications_every_pass_checks_the_display(){
        for at in (60_000..62_000).step_by(250){
            let mut world=World::playing();
            world.announced=(false,true);
            let (end,ms,_)=outcome(world,|w,ms|if ms>=at{w.panel=Panel::Changed;});
            assert!(end.is_err() && ms==at,"{at} {ms}");
        }
    }
    #[test] fn a_preview_ends_on_time_without_a_process_list(){
        for from in [250,5_000,9_500]{
            let mut world=World::playing();
            (world.games,world.news)=(vec![],None);
            let (end,ms,_)=outcome(world,|w,ms|w.list=ms<from);
            assert_eq!((end,ms),(Ok(End::Complete),10_000),"{from}");
        }
    }
    #[test] fn a_display_query_may_fail_for_a_moment(){
        for (gap,survives) in [(250,true),(1_500,true),(5_000,false)]{
            for panel in [true,false]{
                let (end,ms,_)=outcome(World::playing(),|w,ms|{
                    let failing=(60_000..60_000+gap).contains(&ms);
                    if panel{w.panel=if failing{Panel::Unknown}else{Panel::Disabled};}
                    else{w.mode=if failing{Err("Cannot read desktop".into())}else{Ok(target())};}
                    w.stop=ms==120_000;
                });
                let reason=if panel{"Display status unavailable"}else{"Cannot read desktop"};
                assert_eq!(end,Err(if survives{"Stop requested"}else{reason}.into()),"{gap} {panel}");
                assert!(survives || ms<=64_000,"{ms}");
            }
        }
        // Both queries share the limit. An answer about the panel alone does not start it again.
        let (end,ms,_)=outcome(World::playing(),|w,ms|if ms>=60_000{
            w.panel=if ms%500==0{Panel::Unknown}else{Panel::Disabled};
            w.mode=Err("Cannot read desktop".into());
        });
        assert!(end.is_err() && ms<=64_000,"{ms}");
        // Exactly seven checks are bridged, the eighth ends it.
        for (fails,survives) in [(7,true),(8,false)]{
            let mut w=Watch::default();
            let active=Duration::from_secs(60);
            let last=(0..fails).map(|_|w.check(Panel::Unknown,||panic!(),true,active)).last().unwrap();
            assert_eq!(last.is_ok(),survives);
        }
        // A locked PC is an answer of its own, and the count starts again after it.
        let mut w=Watch::default();
        for panel in [Panel::Unknown,Panel::Blocked,Panel::Unknown]{
            for _ in 0..7{assert_eq!(w.check(panel,||panic!(),true,Duration::from_secs(60)),Ok(false));}
        }
        // Answers in between start the count again.
        let (end,..)=outcome(World::playing(),|w,ms|{
            w.panel=if ms%1_500<1_000{Panel::Unknown}else{Panel::Disabled};
            w.stop=ms==120_000;
        });
        assert_eq!(end,Err("Stop requested".into()));
    }
    #[test] fn a_confirmed_change_ends_the_stretch_at_once(){
        for before in [Panel::Disabled,Panel::Unknown,Panel::Blocked]{
            let (end,ms,_)=outcome(World::playing(),|w,ms|{
                w.events=(ms==60_000,false);
                w.panel=if ms>=60_000{Panel::Changed}else if ms>=59_500{before}else{Panel::Disabled};
            });
            assert_eq!(end,Err("Display route or device changed".into()));
            assert_eq!(ms,60_000,"{before:?}");
        }
    }
    #[test] fn a_handover_or_a_reused_number_keeps_the_match(){
        // The launcher hands over to the game, and later the number is given out again.
        let (end,ms,_)=outcome(World::playing(),|w,ms|match ms{
            5_000=>w.games.clear(),
            8_000=>{w.games=vec![(2,0)];w.fg=2;}
            60_000=>w.games=vec![(2,1)],
            90_000=>w.games=vec![(2,1),(3,0)],
            100_000=>w.games=vec![(3,0)],
            120_000=>w.games.clear(),
            _=>()
        });
        assert_eq!(end,Ok(End::Complete));
        assert!((121_000..122_000).contains(&ms),"{ms}");
    }
    #[test] fn mixed_trouble_never_confuses_the_loop(){
        // A fixed seed, so a failure repeats exactly.
        let mut seed=0x1b87_3593_u32;
        let mut pick=move |n:u32|{seed^=seed<<13;seed^=seed>>17;seed^=seed<<5;seed%n};
        let mut ends=[0;4];
        for round in 0..6000{
            let close=u64::from(40+pick(200))*250;
            let change=(pick(4)==0).then(||u64::from(pick(200))*250);
            let stop=(pick(4)==0).then(||u64::from(pick(200))*250);
            // The game leaves the stretch for good.
            let wrong=(pick(4)==0).then(||u64::from(pick(200))*250);
            // Another process takes over, sometimes with the same number or without an event.
            let swap=(pick(2)==0).then(||u64::from(pick(200))*250);
            let (pid,announced)=(1+pick(2),pick(3)!=0);
            let mut world=World::playing();
            world.refused=pick(3)==0;
            world.announced=(pick(4)!=0,pick(4)!=0);
            if pick(4)==0{world.news=Some(Err("Launch subscription disconnected".into()));}
            let lost=world.news!=Some(Ok(false));
            // Each kind of trouble ends by itself within its limit.
            let gaps:Vec<(u32,u64,u64)>=(0..3).map(|kind|(kind,u64::from(pick(200))*250,[1_250,1_250,7_000][kind as usize])).collect();
            let (end,ms,_)=outcome(world,|w,ms|{
                let failing=|kind:u32|gaps.iter().any(|g|g.0==kind && (g.1..g.1+g.2).contains(&ms));
                w.panel=if failing(0){Panel::Unknown}else{Panel::Disabled};
                w.mode=if failing(1) && !failing(0) && gaps[0].1.abs_diff(gaps[1].1)>4_000{Err("Cannot read desktop".into())}
                    else if wrong.is_some_and(|at|ms>=at){Ok(BASE)}else{Ok(target())};
                w.list = !failing(2);
                if swap==Some(ms){
                    w.games=vec![(pid,1)];w.fg=pid;
                    if announced && !lost{w.news=Some(Ok(true));}
                }
                if ms>=close{w.games.clear();}
                if change.is_some_and(|at|ms>=at){w.panel=Panel::Changed;w.events.0=true;}
                w.stop=stop.is_some_and(|at|ms>=at);
            });
            let due=wrong.map(|at|at.max(30_000));
            match end{
                // Four seconds of absence can be cut short by the gap and begin again after it.
                Ok(End::Complete)=>{ends[0]+=1;assert!(ms>=close+1_000 && ms<=close+16_500,"{round}: {close} {ms}");}
                Ok(End::Mismatch)=>{ends[1]+=1;assert!(due.is_some_and(|at|ms>=at+4_000),"{round}: {wrong:?} {ms}");}
                Err(e) if e=="Stop requested"=>{ends[2]+=1;assert_eq!(Some(ms),stop,"{round}");}
                Err(e) if e.starts_with("Display route")=>{ends[3]+=1;assert!(change.is_some_and(|at|ms==at),"{round}: {change:?} {ms}");}
                Err(e)=>panic!("{round}: {e}"),
            }
            // Two seconds to the next check, four of patience, and the gaps of list and display.
            assert!(due.is_none_or(|at|ms<=at+17_500),"{round}: {wrong:?} {ms}");
        }
        assert!(ends.iter().all(|&n|n>300),"{ends:?}");
    }
    #[test] fn the_exit_wait_outlasts_a_failing_process_list(){
        let at=Cell::new(0u64);
        let mut asked=0;
        // Nothing can be listed for an hour, and the game closes meanwhile.
        observe_exit(||Ok(()),||{
            asked+=1;
            guard(at.get()>=3_600_000,"Cannot list processes")?;
            Ok((false,Duration::from_millis(at.get())))
        },|ms|at.set(at.get()+ms)).unwrap();
        assert!((3_601_000..3_607_000).contains(&at.get()),"{}",at.get());
        assert!(asked<800,"{asked}");
        // Absence counts again from the start after such a gap.
        let mut samples=vec![Ok((true,60_000)),Ok((false,60_250)),Err("x".to_string()),Ok((false,61_500)),Ok((false,62_250)),Ok((false,62_500))].into_iter();
        observe_exit(||Ok(()),||samples.next().unwrap().map(|(game,ms)|(game,Duration::from_millis(ms))),|_|()).unwrap();
        assert!(samples.next().is_none());
        // A stop is noticed within a quarter of a second, however long the pause is.
        let (at,stop)=(Cell::new(0u64),60_100);
        assert_eq!(observe_exit(||guard(at.get()<stop,"Stop requested"),||Err("Cannot list processes".into()),|ms|at.set(at.get()+ms)),Err("Stop requested".into()));
        assert!(at.get()<stop+250);
    }
    #[test] fn refresh_deadlines_follow_handle_coverage(){
        for (ids,deadline) in [(vec![],250),(vec![1,2],1000),(vec![1],30000)]{
            let base=Instant::now();
            let mut p=Processes::<u32>::default();
            for (ms,due) in [(0,true),(deadline-1,false),(deadline,true)]{
                let ran=p.refresh_with(false,||base+Duration::from_millis(ms),
                    ||{assert!(due);Ok(ids.clone())},|id|(id==1).then_some(id),|_|false).unwrap();
                assert_eq!(ran,due);
            }
        }
    }
    #[test] fn duplicate_events_reuse_handles_but_ended_pid_is_reopened(){
        let t=Instant::now();
        let mut p=Processes::<u32>::default();
        let mut opens=0;
        for (force,ended,pid,generation) in [(false,false,1,1),(true,false,1,1),
            (true,false,1,1),(false,true,1,2),(true,false,2,3)]{
            assert!(p.refresh_with(force,||t,||Ok(vec![pid]),
                |_|{opens+=1;Some(opens)},|_|ended).unwrap());
            assert_eq!(p.ids,[pid]);
            assert_eq!(p.signals,[generation]);
        }
    }
    #[test] fn snapshot_error_does_not_claim_exit_or_postpone_retry(){
        let t=Instant::now();
        let mut p=Processes::<u32>{ids:vec![7],signals:vec![],checked:Some(t)};
        let now=||t+Duration::from_secs(1);
        assert_eq!(p.refresh_with(false,now,||Err("snapshot".into()),Some,|_|false),Err("snapshot".into()));
        assert_eq!(p.ids,[7]);
        assert_eq!(p.checked,Some(t));
        assert!(p.refresh_with(false,now,||Ok(vec![7]),Some,|_|false).unwrap());
        assert_eq!(p.signals,[7]);
    }
    #[test] fn exit_wait_restarts_absence_clock_on_relaunch(){
        let mut samples=[(true,0),(false,250),(true,4000),(false,4250),(false,8000),(false,8250)].into_iter();
        observe_exit(||Ok(()),||{
            let (game,ms)=samples.next().unwrap();
            Ok((game,Duration::from_millis(ms)))
        },|ms|assert_eq!(ms,250)).unwrap();
        assert!(samples.next().is_none());
    }
    #[test] fn a_stop_interrupts_the_exit_wait(){
        let mut checks=0;
        let mut samples=0;
        let result=observe_exit(||{checks+=1;guard(checks<3,"Stop requested")},
            ||{samples+=1;Ok((true,Duration::ZERO))},|_|{});
        assert_eq!(result,Err("Stop requested".into()));
        assert_eq!(samples,2);
    }
    #[test] fn preview_timeout_and_unexpected_launch(){
        let mut missing=None;
        assert!(!finished(true,false,Duration::from_millis(9999),&mut missing));
        assert!(finished(true,false,Duration::from_secs(10),&mut missing));
        assert!(finished(true,true,Duration::ZERO,&mut missing));
    }
    #[test] fn exit_requires_continuous_absence(){
        let mut missing=None;
        for (ms,game,done) in [(0,true,false),(250,false,false),(4249,false,false),
            (4250,true,false),(5000,false,false),(8999,false,false),(9000,false,true)]{
            assert_eq!(finished(false,game,Duration::from_millis(ms),&mut missing),done);
        }
    }
    #[test] fn a_lost_subscription_does_not_end_the_stretch(){
        let mut lost=false;
        assert!(launched(Ok(true),&mut lost) && !launched(Ok(false),&mut lost) && !lost);
        for _ in 0..3{assert!(!launched(Err("Launch subscription disconnected".into()),&mut lost) && lost);}
    }
    #[test] fn exit_is_quicker_once_the_game_has_started(){
        for (left,ended) in [(0,4000),(29_999,33_999),(30_000,31_000),(3_600_000,3_601_000)]{
            let mut missing=None;
            for (ms,done) in [(left,false),(ended-1,false),(ended,true)]{
                assert_eq!(finished(false,false,Duration::from_millis(ms),&mut missing),done,"{left} {ms}");
            }
        }
        // A process that returns within the second keeps the session.
        let mut missing=None;
        for (ms,game) in [(60_000,false),(60_750,false),(60_900,true),(61_100,false),(62_000,false)]{
            assert!(!finished(false,game,Duration::from_millis(ms),&mut missing));
        }
        assert!(finished(false,false,Duration::from_millis(62_100),&mut missing));
    }
    #[test] fn an_exit_is_noticed_without_waiting_for_the_slow_scan(){
        let base=Instant::now();
        let mut p=Processes::<u32>::default();
        p.refresh_with(true,||base,||Ok(vec![1,2]),Some,|_|false).unwrap();
        let soon=||base+Duration::from_millis(250);
        assert!(!p.refresh_with(false,soon,||panic!(),Some,|_|false).unwrap());
        assert!(p.refresh_with(false,soon,||Ok(vec![2]),Some,|&id|id==1).unwrap());
        assert_eq!(p.ids,[2]);
        // A new process without a handle is checked every second again.
        p.refresh_with(true,soon,||Ok(vec![2,3]),|id|(id==2).then_some(id),|_|false).unwrap();
        assert!(p.refresh_with(false,||base+Duration::from_millis(1250),||Ok(vec![2,3]),Some,|_|false).unwrap());
    }
    #[test] fn repeated_alt_tab_and_persistent_mismatch(){
        let mut count=0;
        let mut ms=30000;
        for _ in 0..5{
            for (focused,mode,expected) in [(true,BASE,1),(true,BASE,2),(true,BASE,3),
                (false,BASE,0),(true,BASE,1),(true,target(),0)]{
                count=mismatch_count(count,focused,Duration::from_millis(ms),mode);
                assert_eq!(count,expected);
                ms+=if focused{250}else{30000};
            }
        }
        for expected in 1..=4{
            count=mismatch_count(count,true,Duration::from_millis(ms),BASE);
            assert_eq!(count,expected);
            ms+=250;
        }
    }
    #[test] fn refused_queries_pause_checks_without_hiding_a_change(){
        let active=Duration::from_secs(60);
        let mut w=Watch::default();
        for _ in 1..MISMATCHES{assert_eq!(w.check(Panel::Disabled,||Ok(BASE),true,active),Ok(false));}
        assert_eq!(w.mismatch,MISMATCHES-1);
        // Locked for an hour: no reading, no decision, and old evidence expires.
        for _ in 0..14400{assert_eq!(w.check(Panel::Blocked,||panic!(),true,active),Ok(false));}
        for n in 1..=MISMATCHES{
            assert_eq!(w.check(Panel::Disabled,||Ok(BASE),true,active),Ok(n==MISMATCHES));
        }
        // A real change is still fatal, also straight after a refusal.
        for before in [Panel::Blocked,Panel::Disabled]{
            let mut w=Watch::default();
            w.check(before,||Ok(target()),true,active).unwrap();
            assert!(w.check(Panel::Changed,||panic!(),true,active).is_err());
        }
    }
    #[test] fn a_lower_refresh_rate_does_not_end_the_stretch(){
        let active=Duration::from_secs(60);
        let battery=[target()[0],target()[1],60,32];
        let mut w=Watch::default();
        for mode in [target(),battery,battery,target()]{
            for _ in 0..500{assert_eq!(w.check(Panel::Disabled,||Ok(mode),true,active),Ok(false));}
        }
        // Each new rate is reported once, also when it changed on the desktop.
        let mut w=Watch::default();
        let desktop=[2560,1600,60,32];
        assert_eq!([target(),desktop,battery,battery,desktop,target()].map(|m|w.new_rate(m)),[false,false,true,false,false,true]);
        // Any other resolution or colour depth still ends it, at any refresh rate.
        for mode in [[2560,1600,60,32],[1920,1080,165,32],[target()[0],target()[1],165,16]]{
            let mut w=Watch::default();
            for n in 1..=MISMATCHES{
                assert_eq!(w.check(Panel::Disabled,||Ok(mode),true,active),Ok(n==MISMATCHES),"{mode:?}");
            }
        }
    }
    #[test] fn foreground_grace_and_reset(){
        let grace=Duration::from_secs(29);
        let active=Duration::from_secs(31);
        assert_eq!(mismatch_count(2,true,grace,BASE),0);
        assert_eq!(mismatch_count(3,false,active,BASE),0);
        assert_eq!(mismatch_count(3,true,active,target()),0);
        assert_eq!(mismatch_count(3,true,active,BASE),4);
    }
    #[test] fn exit_signal(){
        let mut child=std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--list").stdout(std::process::Stdio::null()).spawn().unwrap();
        let signal=ExitSignal::open(child.id()).unwrap();
        child.wait().unwrap();
        assert!(signal.ended());
    }
    #[test] fn many_sessions_leave_nothing_behind(){
        #[link(name="kernel32")]
        extern "system"{fn GetProcessHandleCount(process:isize,count:*mut u32)->i32;}
        #[link(name="user32")]
        extern "system"{fn GetGuiResources(process:isize,kind:u32)->u32;}
        let count=||unsafe{
            let mut handles=0;
            assert_ne!(GetProcessHandleCount(-1,&mut handles),0);
            (handles,GetGuiResources(-1,1))
        };
        let session=||{
            let events=Notifications::new();
            assert!(events.hwnd!=0 && events.hook!=0);
            let mut p=Processes::default();
            p.refresh_with(true,Instant::now,||Ok(vec![std::process::id()]),ExitSignal::open,ExitSignal::ended).unwrap();
            assert_eq!(p.signals.len(),1);
            (events,p)
        };
        drop(session());
        let before=count();
        for _ in 0..300{drop(session());}
        // Also after a panic in the middle of one.
        for _ in 0..3{assert!(std::panic::catch_unwind(||{let _session=session();std::panic::resume_unwind(Box::new(()))}).is_err());}
        let after=count();
        assert!(after.0<before.0+50 && after.1<before.1+50,"{before:?} {after:?}");
        assert_ne!(Notifications::new().hwnd,0);
    }
    #[test] fn notification_lifecycle(){
        for _ in 0..2{
            let source=Notifications::new();
            assert_ne!(source.hwnd,0);
            unsafe{window_proc(source.hwnd,DISPLAY_CHANGE,0,0);}
            assert!(source.events().0);
        }
    }
}
