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
fn mismatch_count(previous:u8,focused:bool,elapsed:Duration,mode:Mode)->u8{
    if focused && elapsed>=STARTING && !showing_target(mode) {previous.saturating_add(1)}else{0}
}

#[derive(Debug,PartialEq)]
pub enum End{Complete,Mismatch}

#[derive(Default)]
struct Watch{mismatch:u8,last:Option<(Mode,bool)>,rate:Option<u32>,blocked:bool}
impl Watch{
    // Only while stretched, so a change made on the desktop is noticed on returning.
    fn new_rate(&mut self,mode:Mode)->bool{
        showing_target(mode) && self.rate.replace(mode[2]).unwrap_or(target()[2])!=mode[2]
    }
    // True means a persistent mismatch. A refused query is not evidence of any
    // change, so nothing is decided until Windows answers again.
    fn check(&mut self,panel:Panel,mode:impl FnOnce()->Result<Mode>,focused:bool,elapsed:Duration)->Result<bool>{
        guard(!matches!(panel,Panel::Changed|Panel::Unknown),"Display route or device changed")?;
        if (panel==Panel::Blocked)!=self.blocked{
            self.blocked = !self.blocked;
            log(if self.blocked{"Windows paused display queries. Monitoring continues."}else{"Display queries available again."});
        }
        if self.blocked{self.mismatch=0;return Ok(false)}
        let current=mode()?;
        if self.last!=Some((current,focused)){
            if self.new_rate(current){log(format!("{RATE}{} Hz. The stretch stays on.",current[2]));}
            log(format!("+{:.1}s mode {current:?} | VALORANT focused: {focused}",elapsed.as_secs_f32()));
            self.last=Some((current,focused));
        }
        self.mismatch=mismatch_count(self.mismatch,focused,elapsed,current);
        Ok(self.mismatch>=4)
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
    let mut missing=None;
    loop{
        stop()?;
        let (game,elapsed)=sample()?;
        if finished(false,game,elapsed,&mut missing){return Ok(())}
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

pub fn run(display:&Display,listener:Option<&service::Listener>)->Result<End>{
    let start=Instant::now();
    let mut usage=service::Usage::start();
    let mut profile=Profile::default();
    let mut report=start;
    let events=Notifications::new();
    let mut processes=Processes::default();
    let mut first=true;
    let mut lost=false;
    let mut missing=None;
    let mut watch=Watch::default();
    let mut last_check=None;
    let mut last_fg=0;
    let mut burst_until=start+Duration::from_secs(2);
    let end=loop{
        check_stop()?;
        let (changed,focus_event)=events.events();
        let t=Instant::now();
        let fg=win::foreground_pid();
        profile.focus.add(t);
        let focus_changed=focus_event || last_fg!=fg;
        last_fg=fg;
        let new_launch=listener.is_none_or(|l|launched(l.changed(),&mut lost));
        let t=Instant::now();
        let refreshed=processes.refresh(new_launch || (focus_changed && !processes.ids.contains(&fg)))?;
        if refreshed{profile.scans.add(t);}
        if std::mem::take(&mut first){
            log(format!("Monitor | display notifications {} | foreground notifications {} | exit signals {} of {}",
                events.hwnd!=0,events.hook!=0,processes.signals.len(),processes.ids.len()));
        }
        let game=!processes.ids.is_empty();
        let focused=processes.ids.contains(&fg);
        if finished(listener.is_none(),game,start.elapsed(),&mut missing){break End::Complete}

        if changed || focus_changed {burst_until=Instant::now()+Duration::from_secs(1);}
        let fast=listener.is_none() || events.hwnd==0 || watch.mismatch>0 || Instant::now()<burst_until;
        let due=last_check.is_none_or(|t:Instant|t.elapsed()>=Duration::from_secs(2));
        if fast || due || refreshed {
            let t=Instant::now();
            let panel=display.panel();
            profile.panel.add(t);
            let persistent=watch.check(panel,||{
                let t=Instant::now();
                let mode=win::current();
                profile.mode.add(t);
                mode
            },focused,start.elapsed())?;
            last_check=Some(Instant::now());
            if persistent{
                log("Persistent foreground mismatch. Restoring without forcing another mode.");
                break End::Mismatch
            }
        }
        if report.elapsed()>=Duration::from_secs(30){
            usage.report("Active",true);
            profile.report();
            report=Instant::now();
        }
        pause(250);
    };
    usage.report("Active",true);
    profile.report();
    Ok(end)
}
#[cfg(test)]
mod tests{
    use super::*;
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
    #[test] fn stop_and_listener_failure_interrupt_exit_wait(){
        let mut checks=0;
        let mut samples=0;
        let result=observe_exit(||{checks+=1;guard(checks<3,"Stop requested")},
            ||{samples+=1;Ok((true,Duration::ZERO))},|_|{});
        assert_eq!(result,Err("Stop requested".into()));
        assert_eq!(samples,2);
        assert_eq!(observe_exit(||Ok(()),||Err("listener".into()),|_|panic!()),Err("listener".into()));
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
        for _ in 0..3{assert_eq!(w.check(Panel::Disabled,||Ok(BASE),true,active),Ok(false));}
        assert_eq!(w.mismatch,3);
        // Locked for an hour: no reading, no decision, and old evidence expires.
        for _ in 0..14400{assert_eq!(w.check(Panel::Blocked,||panic!(),true,active),Ok(false));}
        for expected in [false,false,false,true]{
            assert_eq!(w.check(Panel::Disabled,||Ok(BASE),true,active),Ok(expected));
        }
        // A real change is still fatal, also straight after a refusal.
        for before in [Panel::Blocked,Panel::Disabled]{
            let mut w=Watch::default();
            w.check(before,||Ok(target()),true,active).unwrap();
            assert!(w.check(Panel::Changed,||panic!(),true,active).is_err());
        }
        assert_eq!(Watch::default().check(Panel::Disabled,||Err("mode".into()),true,active),Err("mode".into()));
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
            for expected in [false,false,false,true]{
                assert_eq!(w.check(Panel::Disabled,||Ok(mode),true,active),Ok(expected),"{mode:?}");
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
    #[test] fn notification_lifecycle(){
        for _ in 0..2{
            let source=Notifications::new();
            assert_ne!(source.hwnd,0);
            unsafe{window_proc(source.hwnd,DISPLAY_CHANGE,0,0);}
            assert!(source.events().0);
        }
    }
}
