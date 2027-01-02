use super::*;
use serde::Deserialize;
use std::sync::mpsc::{self,Receiver,RecvTimeoutError,SyncSender};
use wmi::WMIConnection;

#[derive(Deserialize)]
#[serde(rename_all="PascalCase")]
struct Panel {
    active:bool,
    instance_name:String,
    current_brightness:u8,
}
#[derive(Deserialize)]
#[serde(rename_all="PascalCase")]
struct Method {
    active:bool,
    instance_name:String,
    #[serde(rename="__Path")]
    path:String,
}
fn one<T>(mut rows:impl Iterator<Item=T>)->Result<T>{
    let row=rows.next().ok_or("No active brightness interface for this panel")?;
    guard(rows.next().is_none(),"Multiple matching brightness interfaces")?;
    Ok(row)
}
fn error(e:impl std::fmt::Display)->String{format!("Windows WMI: {e}")}
fn connection()->Result<WMIConnection>{
    WMIConnection::with_namespace_path(r"ROOT\WMI").map_err(error)
}
fn read(db:&WMIConnection,name:&str)->Result<u8>{
    let rows:Vec<Panel>=db.raw_query("SELECT * FROM WmiMonitorBrightness").map_err(error)?;
    let value=one(rows.into_iter().filter(|x|x.active && x.instance_name.eq_ignore_ascii_case(name)))?.current_brightness;
    guard(value<=100,"Invalid brightness")?;
    Ok(value)
}
pub fn brightness(id:&str)->Result<u8>{
    read(&connection()?,&format!("{id}_0"))
}
// Whether brightness can be read, and so written, at this moment.
pub fn ready(id:&str)->bool{brightness(id).is_ok()}
pub fn set(id:&str,value:u8)->Result<()>{
    guard(value<=100,"Invalid brightness target")?;
    let name=format!("{id}_0");
    let db=connection()?;
    if read(&db,&name)?==value{return Ok(())}
    let methods:Vec<Method>=db.raw_query("SELECT * FROM WmiMonitorBrightnessMethods").map_err(error)?;
    let method=one(methods.into_iter().filter(|x|x.active && x.instance_name.eq_ignore_ascii_case(&name)))?;
    let input=db.get_object("WmiMonitorBrightnessMethods").map_err(error)?
        .get_method("WmiSetBrightness").map_err(error)?.ok_or("Brightness method unavailable")?
        .spawn_instance().map_err(error)?;
    input.put_property("Timeout",1i32).map_err(error)?;
    input.put_property("Brightness",value).map_err(error)?;
    db.exec_method(method.path,"WmiSetBrightness",Some(&input)).map_err(error)?;
    wait_for(||read(&db,&name)==Ok(value),3000,false)
        .map_err(|_|format!("Brightness did not verify at {value}%"))
}

pub struct Listener(Receiver<Result<()>>);
const LISTENER_TICK:Duration=Duration::from_millis(250);
const DISCONNECTED:&str="Launch subscription disconnected";
type Received=std::result::Result<Result<()>,RecvTimeoutError>;
// Backup detection, in case Windows loses an event. Looking through the processes takes
// about 11 ms, so do it every two seconds and not on every tick.
fn with_backup(received:Received,quiet:&mut u32)->Received{
    *quiet=if received==Err(RecvTimeoutError::Timeout){*quiet+1}else{0};
    if *quiet<8{return received}
    *quiet=0;
    Ok(Ok(()))
}
// A wait of a quarter of a second that took this long means that the PC slept. Whether Windows
// kept every event is unknown, so look through the processes once.
const SLEPT:Duration=Duration::from_secs(5);
fn after_sleep(received:Received,waited:Duration)->Received{
    if received==Err(RecvTimeoutError::Timeout) && waited>=SLEPT{Ok(Ok(()))}else{received}
}
// One reading after 30 seconds of waiting, then one an hour. At two a minute, 19 hours in the
// tray pushed the last game out of the part of the log that Activity reads.
fn idle_window(reported:bool)->f64{if reported{3600.0}else{30.0}}
impl Listener {
    pub fn start()->Result<Self>{
        Self::subscribe("SELECT * FROM Win32_ProcessStartTrace WHERE ProcessName = 'VALORANT.exe' OR ProcessName = 'VALORANT-Win64-Shipping.exe'")
    }
    fn subscribe(query:&'static str)->Result<Self>{
        Self::connect(move|tx,accepted|{
            // The WMI connection stays on this thread and outlives its events.
            let db=WMIConnection::new().map_err(error)?;
            let events=db.raw_notification::<std::collections::HashMap<String,wmi::Variant>>(query).map_err(error)?;
            Self::relay(tx,accepted,events.map(|event|event.map(drop).map_err(error)))
        },check_stop)
    }
    fn connect(listen:impl FnOnce(&SyncSender<Result<()>>,&Receiver<()>)->Result<()>+Send+'static,
        stop:impl FnMut()->Result<()>)->Result<Self>{
        let (tx,rx)=mpsc::sync_channel(4);
        let (accept,accepted)=mpsc::channel();
        std::thread::spawn(move||if let Err(e)=listen(&tx,&accepted){let _=tx.send(Err(e));});
        let start=Instant::now();
        Self::await_ready(||start.elapsed(),stop,|timeout|rx.recv_timeout(timeout))?;
        accept.send(()).map_err(|_|DISCONNECTED)?;
        Ok(Self(rx))
    }
    // Ok means nobody is listening any more. Err is for the listener to report.
    fn relay(tx:&SyncSender<Result<()>>,accepted:&Receiver<()>,events:impl Iterator<Item=Result<()>>)->Result<()>{
        tx.send(Ok(())).map_err(error)?;
        // A stop can race with readiness. Do not block on the first
        // WMI event unless the caller accepted this subscription.
        if accepted.recv().is_err(){return Ok(())}
        for event in events {
            event?;
            // A full queue already wakes the consumer. A dropped one
            // means this subscription has been replaced.
            if let Err(mpsc::TrySendError::Disconnected(_))=tx.try_send(Ok(())){return Ok(())}
        }
        Err("Windows launch event stream ended".into())
    }
    fn await_ready(elapsed:impl Fn()->Duration,mut stop:impl FnMut()->Result<()>,
        mut receive:impl FnMut(Duration)->Received)->Result<()>{
        loop{
            stop()?;
            let remaining=Duration::from_secs(10).saturating_sub(elapsed());
            guard(!remaining.is_zero(),"Launch subscription timed out")?;
            match receive(remaining.min(LISTENER_TICK)){
                Ok(ready)=>{ready?;return stop()}
                Err(RecvTimeoutError::Timeout)=>continue,
                Err(RecvTimeoutError::Disconnected)=>return Err(DISCONNECTED.into())
            }
        }
    }
    pub fn changed(&self)->Result<bool>{
        use mpsc::TryRecvError;
        let mut changed=false;
        loop {
            match self.0.try_recv(){
                Ok(event)=>{event?;changed=true;}
                Err(TryRecvError::Empty)=>return Ok(changed),
                Err(TryRecvError::Disconnected)=>return Err(DISCONNECTED.into())
            }
        }
    }
    pub fn wait(&self)->Result<()>{
        let events=EVENT_ONLY.with(|v|v.get());
        if events{log("Ready. Launch VALORANT. No idle process polling. Ctrl+Alt+F10 stops.")}
        else{log("Ready. Launch VALORANT. Backup detection enabled. Ctrl+Alt+F10 stops.")}
        let (mut usage,mut quiet,mut reported)=(Usage::start(),0,false);
        self.wait_with(||Ok(win::game()?.0),check_stop,||{
            if usage.0.elapsed().as_secs_f64()>=idle_window(reported){usage.report("Idle",true);reported=true;}
            let asked=Instant::now();
            let received=after_sleep(self.0.recv_timeout(LISTENER_TICK),asked.elapsed());
            if events{received}else{with_backup(received,&mut quiet)}
        })
    }
    fn wait_with(&self,mut game:impl FnMut()->Result<bool>,mut stop:impl FnMut()->Result<()>,
        mut receive:impl FnMut()->Received)->Result<()>{
        loop{
            stop()?;
            // Drain before taking the snapshot so launches during it remain queued.
            self.changed()?;
            if game()? {
                // A terminal error can arrive while enumerating processes.
                self.changed()?;
                return stop()
            }
            loop{
                stop()?;
                match receive(){
                    Ok(event)=>{event?;break},
                    Err(RecvTimeoutError::Timeout)=>continue,
                    Err(RecvTimeoutError::Disconnected)=>return Err(DISCONNECTED.into())
                }
            }
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct Counters{size:u32,faults:u32,peak:usize,working:usize,rest:[usize;6]}
#[link(name="kernel32")]
extern "system"{
    fn GetLocalTime(time:*mut [u16;8]);
    fn GetProcessTimes(handle:isize,created:*mut u64,exit:*mut u64,kernel:*mut u64,user:*mut u64)->i32;
    fn K32GetProcessMemoryInfo(handle:isize,info:*mut Counters,size:u32)->i32;
}
pub fn clock()->String{
    let mut fields=[0;8];
    unsafe{GetLocalTime(&mut fields)}
    let [y,m,_,d,h,min,s,ms]=fields;
    format!("{y:04}-{m:02}-{d:02} {h:02}:{min:02}:{s:02}.{ms:03}")
}
fn sample()->Option<(u64,usize)>{
    let (mut c,mut e,mut k,mut u)=(0,0,0,0);
    let size=std::mem::size_of::<Counters>() as u32;
    let mut mem=Counters{size,..Default::default()};
    unsafe{
        if GetProcessTimes(-1,&mut c,&mut e,&mut k,&mut u)==0 || K32GetProcessMemoryInfo(-1,&mut mem,size)==0{return None}
    }
    Some((k+u,mem.working))
}
pub struct Usage(Instant,Option<(u64,usize)>);
impl Usage {
    pub fn start()->Self{Self(Instant::now(),sample())}
    pub fn report(&mut self,label:&str,force:bool){
        let seconds=self.0.elapsed().as_secs_f64();
        if !window_ended(seconds,force){return}
        if let (Some((prev,_)),Some((next,ram)))=(self.1,sample()){
            log(usage_line(label,seconds,next.saturating_sub(prev),ram));
        }
        *self=Self::start();
    }
}
fn window_ended(seconds:f64,force:bool)->bool{seconds>=if force{1.0}else{30.0}}
// Process time is in units of 100 ns. One fully used core is 100%.
fn usage_line(label:&str,seconds:f64,used:u64,ram:usize)->String{
    format!("{label} | {seconds:.1}s | CPU {:.3}% of one core | working set {:.2} MiB",
        used as f64/100000.0/seconds,ram as f64/1048576.0)
}
#[cfg(test)]
mod tests{
    use super::*;
    fn channel()->(SyncSender<Result<()>>,Listener){
        let (tx,rx)=mpsc::sync_channel(4);
        (tx,Listener(rx))
    }
    #[test] fn listener_coalesces_bursts_and_reports_disconnect(){
        let (tx,l)=channel();
        assert_eq!(l.changed(),Ok(false));
        for _ in 0..4{tx.try_send(Ok(())).unwrap();}
        assert_eq!(l.changed(),Ok(true));
        assert_eq!(l.changed(),Ok(false));
        tx.send(Ok(())).unwrap();
        tx.send(Err("stream failed".into())).unwrap();
        assert_eq!(l.changed(),Err("stream failed".into()));
        drop(tx);
        assert_eq!(l.changed(),Err("Launch subscription disconnected".into()));
    }
    #[test] fn listener_checks_queued_failure_before_accepting_game(){
        let (tx,l)=channel();
        tx.send(Ok(())).unwrap();
        tx.send(Err("stream failed".into())).unwrap();
        assert_eq!(l.wait_with(||Ok(true),||Ok(()),||panic!()),Err("stream failed".into()));
    }
    #[test] fn listener_failure_during_positive_snapshot_blocks_launch(){
        let (tx,l)=channel();
        let result=l.wait_with(||{
            tx.send(Err("stream ended".into())).unwrap();
            Ok(true)
        },||Ok(()),||panic!());
        assert_eq!(result,Err("stream ended".into()));
    }
    #[test] fn listener_duplicate_events_need_one_rescan(){
        let (tx,l)=channel();
        let mut scans=0;
        let mut waits=0;
        let result=l.wait_with(||{scans+=1;Ok(false)},||Ok(()),||{
            waits+=1;
            if waits==1{for _ in 0..4{tx.try_send(Ok(())).unwrap();}}
            if waits==5{return Ok(Err("end".into()))}
            l.0.recv_timeout(Duration::ZERO)
        });
        assert_eq!(result,Err("end".into()));
        assert_eq!(scans,2);
    }
    #[test] fn listener_stop_during_launch_wins(){
        let (_tx,l)=channel();
        let stopped=std::cell::Cell::new(false);
        let result=l.wait_with(||Ok(stopped.get()),||guard(!stopped.get(),"Stop requested"),
            ||{stopped.set(true);Ok(Ok(()))});
        assert_eq!(result,Err("Stop requested".into()));
    }
    #[test] fn listener_idle_timeouts_do_not_rescan(){
        let (_tx,l)=channel();
        let mut scans=0;
        let ticks=std::cell::Cell::new(0);
        let result=l.wait_with(||{scans+=1;Ok(false)},
            ||guard(ticks.get()<120,"Stop requested"),
            ||{ticks.set(ticks.get()+1);Err(RecvTimeoutError::Timeout)});
        assert_eq!(result,Err("Stop requested".into()));
        assert_eq!(scans,1);
    }
    #[test] fn backup_detection_looks_every_two_seconds(){
        let (_tx,l)=channel();
        let (mut scans,mut quiet)=(0,0);
        let ticks=std::cell::Cell::new(0);
        // A minute without any event, then the game is there.
        let result=l.wait_with(||{scans+=1;Ok(ticks.get()==240)},||Ok(()),||{
            ticks.set(ticks.get()+1);
            with_backup(Err(RecvTimeoutError::Timeout),&mut quiet)
        });
        assert_eq!((result,scans,ticks.get()),(Ok(()),31,240));
        // Events and failures pass through, and the count starts again after them.
        let mut quiet=7;
        for received in [Ok(Ok(())),Ok(Err("WMI failed".to_string())),Err(RecvTimeoutError::Disconnected)]{
            assert_eq!(with_backup(received.clone(),&mut quiet),received);
            assert_eq!(std::mem::replace(&mut quiet,7),0);
        }
    }
    #[test] fn one_look_after_the_pc_slept(){
        let (_tx,l)=channel();
        let (mut scans,ticks)=(0,std::cell::Cell::new(0));
        // The launch happened while the PC slept, and its event was lost.
        let result=l.wait_with(||{scans+=1;Ok(ticks.get()>=100)},||Ok(()),||{
            ticks.set(ticks.get()+1);
            after_sleep(Err(RecvTimeoutError::Timeout),if ticks.get()==100{SLEPT}else{SLEPT-Duration::from_millis(1)})
        });
        assert_eq!((result,scans,ticks.get()),(Ok(()),2,100));
        // News and failures pass through, however long they took.
        for received in [Ok(Err("WMI failed".to_string())),Err(RecvTimeoutError::Disconnected)]{
            assert_eq!(after_sleep(received.clone(),SLEPT),received);
        }
    }
    #[test] fn mixed_trouble_never_hides_a_launch(){
        // Event-only detection with a clock of its own, replaced after a failure as execute does.
        use std::cell::{Cell,RefCell};
        let mut seed=0x5bd1_e995_u32;
        let mut pick=move |n:u32|{seed^=seed<<13;seed^=seed>>17;seed^=seed<<5;seed%n};
        let (mut found,mut stopped,mut replaced)=(0,0,0);
        for round in 0..5000{
            // One that closes at once, and then one that stays.
            let first=u64::from(pick(400))*50;
            let short=u64::from(1+pick(40))*50;
            let launch=first+short+u64::from(pick(400))*50;
            let stop=(pick(4)==0).then(||u64::from(pick(900))*50);
            let broken=(pick(2)==0).then(||u64::from(pick(800))*50);
            let unlisted=(pick(2)==0).then(||u64::from(pick(800))*50);
            let (ms,sent)=(Cell::new(0u64),Cell::new(0u64));
            let sender:RefCell<Option<SyncSender<Result<()>>>> =RefCell::new(None);
            let playing=|at:u64|(first..first+short).contains(&at) || at>=launch;
            // Passes time. Events reach only a subscription that exists at that moment.
            let pass=|by:u64|{
                let to=ms.get()+by;
                for at in (sent.get()+50..=to).step_by(50){
                    let mut tx=sender.borrow_mut();
                    if at==first || at==launch{if let Some(tx)=&*tx{for _ in 0..6{let _=tx.try_send(Ok(()));}}}
                    if broken==Some(at){if let Some(tx)=tx.take(){let _=tx.try_send(Err("WMI failed".into()));}}
                }
                sent.set(to);ms.set(to);
            };
            let check=||guard(stop.is_none_or(|at|ms.get()<at),"Stop requested");
            let mut lost=0;
            let result=loop{
                if let Err(e)=check(){break Err(e)}
                let (tx,l)=channel();
                *sender.borrow_mut()=Some(tx);
                let scan=||{
                    let seen=playing(ms.get());
                    // Time goes on during a scan, so a launch can fall into it.
                    pass(50);
                    guard(!unlisted.is_some_and(|at|(at..at+5_000).contains(&ms.get())),"Cannot list processes")?;
                    Ok(seen)
                };
                match l.wait_with(scan,check,||{
                    if let Ok(event)=l.0.try_recv(){return Ok(event)}
                    pass(250);
                    assert!(ms.get()<200_000,"{round}: launch at {launch} never noticed");
                    l.0.try_recv().map_err(|e|if e==mpsc::TryRecvError::Empty{RecvTimeoutError::Timeout}else{RecvTimeoutError::Disconnected})
                }){
                    Err(e) if e!="Stop requested"=>{
                        *sender.borrow_mut()=None;
                        (lost,replaced)=(lost+1,replaced+1);
                        assert!(lost<=5,"{round}: {e}");
                        for _ in 0..4<<lost{if check().is_err(){break}pass(250);}
                    }
                    other=>break other,
                }
            };
            if result.is_ok(){
                found+=1;
                // Either game, and the one that stays after at most the pauses 2, 4 and 8 seconds.
                assert!(ms.get()>=first && ms.get()<=launch+15_000,"{round}: {launch} {}",ms.get());
            }else{
                stopped+=1;
                assert!(stop.is_some_and(|at|(at..at+400).contains(&ms.get())),"{round}: {stop:?} {}",ms.get());
            }
        }
        assert!(found>1000 && stopped>300 && replaced>1000,"{found} {stopped} {replaced}");
    }
    #[test] fn listener_launch_during_snapshot_is_not_lost(){
        let (tx,l)=channel();
        let mut scans=0;
        let result=l.wait_with(||{
            scans+=1;
            if scans==1{tx.send(Ok(())).unwrap();}
            Ok(scans==2)
        },||Ok(()),||Ok(l.0.try_recv().expect("missing launch")));
        assert_eq!(result,Ok(()));
        assert_eq!(scans,2);
    }
    #[test] fn listener_snapshot_and_channel_failures_stop_waiting(){
        let (tx,l)=channel();
        assert_eq!(l.wait_with(||Err("snapshot".into()),||Ok(()),||panic!()),Err("snapshot".into()));
        assert_eq!(l.wait_with(||Ok(false),||Ok(()),||Err(RecvTimeoutError::Disconnected)),Err(DISCONNECTED.into()));
        tx.send(Ok(())).unwrap();
        drop(tx);
        assert_eq!(l.wait_with(||panic!(),||Ok(()),||panic!()),Err(DISCONNECTED.into()));
    }
    #[test] fn listener_startup_bounds_wait_and_honours_stop(){
        let elapsed=std::cell::Cell::new(Duration::ZERO);
        let timeout=|tick:Duration|{
            assert!(tick<=Duration::from_millis(250));
            elapsed.set(elapsed.get()+tick);
            Err(RecvTimeoutError::Timeout)
        };
        let result=Listener::await_ready(||elapsed.get(),||guard(elapsed.get().is_zero(),"Stop requested"),timeout);
        assert_eq!(result,Err("Stop requested".into()));
        assert_eq!(elapsed.get(),Duration::from_millis(250));
        elapsed.set(Duration::from_millis(13));
        assert_eq!(Listener::await_ready(||elapsed.get(),||Ok(()),timeout),Err("Launch subscription timed out".into()));
        assert_eq!(elapsed.get(),Duration::from_secs(10));
    }
    #[test] fn listener_startup_preserves_first_event_and_wmi_error(){
        let (tx,l)=channel();
        tx.send(Ok(())).unwrap();
        tx.send(Ok(())).unwrap();
        let ready=||Listener::await_ready(||Duration::ZERO,||Ok(()),|_|l.0.recv_timeout(Duration::ZERO));
        ready().unwrap();
        assert_eq!(l.changed(),Ok(true));
        tx.send(Err("subscription refused".into())).unwrap();
        assert_eq!(ready(),Err("subscription refused".into()));
        drop(tx);
        assert_eq!(ready(),Err(DISCONNECTED.into()));
    }
    #[test] fn listener_stop_at_startup_acknowledgement(){
        let stopped=std::cell::Cell::new(false);
        let result=Listener::await_ready(||Duration::ZERO,||guard(!stopped.get(),"Stop requested"),
            |_|{stopped.set(true);Ok(Ok(()))});
        assert_eq!(result,Err("Stop requested".into()));
    }
    // Events that must not be waited for. WMI would block here until a launch.
    fn unread()->impl Iterator<Item=Result<()>>{std::iter::from_fn(||panic!("waited for an event"))}
    #[test] fn worker_rejected_at_startup_never_waits_for_an_event(){
        let (tx,l)=channel();
        let (accept,accepted)=mpsc::channel();
        drop(accept);
        assert_eq!(Listener::relay(&tx,&accepted,unread()),Ok(()));
        // Readiness was reported once, and a rejection is not an error.
        assert_eq!(l.0.try_recv(),Ok(Ok(())));
        assert!(l.0.try_recv().is_err());
        // The caller can also be gone before readiness, after a slow setup.
        let (tx,l)=channel();
        let (_accept,accepted)=mpsc::channel();
        drop(l);
        assert!(Listener::relay(&tx,&accepted,unread()).is_err());
    }
    #[test] fn worker_ends_at_the_first_event_after_the_listener_is_dropped(){
        let (tx,l)=channel();
        let (accept,accepted)=mpsc::channel();
        accept.send(()).unwrap();
        let mut listener=Some(l);
        let mut reads=0;
        let events=std::iter::from_fn(||{
            reads+=1;
            match reads{1=>(),2=>listener=None,_=>panic!("read past a dropped listener")}
            Some(Ok(()))
        });
        assert_eq!(Listener::relay(&tx,&accepted,events),Ok(()));
        assert_eq!(reads,2);
    }
    #[test] fn worker_survives_a_full_queue_and_reports_why_it_ended(){
        for (last,reason) in [(None,"Windows launch event stream ended"),(Some(Err("WMI failed".into())),"WMI failed")]{
            let (tx,l)=channel();
            let (accept,accepted)=mpsc::channel();
            accept.send(()).unwrap();
            // Nobody reads meanwhile, so most of these find the queue full.
            let events=std::iter::repeat_with(||Ok(())).take(50).chain(last);
            assert_eq!(Listener::relay(&tx,&accepted,events),Err(reason.into()));
            assert_eq!(l.changed(),Ok(true));
        }
    }
    // Real worker threads with synthetic events. Each reports how it ended, or
    // closes the channel if it panicked.
    type Events=Box<dyn Iterator<Item=Result<()>>>;
    type Listen=Box<dyn FnOnce(&SyncSender<Result<()>>,&Receiver<()>)->Result<()>+Send>;
    fn worker(events:impl FnOnce()->Result<Events>+Send+'static)->(Listen,Receiver<Result<()>>){
        let (done,ended)=mpsc::channel();
        (Box::new(move|tx,accepted|{
            let result=events().and_then(|events|Listener::relay(tx,accepted,events));
            let _=done.send(result.clone());
            result
        }),ended)
    }
    fn end(ended:&Receiver<Result<()>>)->Result<()>{
        ended.recv_timeout(Duration::from_secs(10)).expect("worker panicked or still running")
    }
    #[test] fn stop_at_readiness_releases_the_worker(){
        let (listen,ended)=worker(||Ok(Box::new(unread())));
        // The first check is before the wait, the second is at readiness.
        let mut checks=0;
        let result=Listener::connect(listen,||{checks+=1;guard(checks==1,"Stop requested")});
        assert_eq!(result.err(),Some("Stop requested".into()));
        // A slow worker finds the caller gone instead of being rejected. Either
        // way it must end without waiting for an event.
        let _=end(&ended);
    }
    #[test] fn stop_during_a_slow_setup_returns_and_the_worker_ends_later(){
        let (finish,setup)=mpsc::channel::<()>();
        let (listen,ended)=worker(move||{setup.recv().unwrap();Ok(Box::new(unread()))});
        let mut checks=0;
        let result=Listener::connect(listen,||{checks+=1;guard(checks==1,"Stop requested")});
        assert_eq!(result.err(),Some("Stop requested".into()));
        finish.send(()).unwrap();
        assert!(end(&ended).is_err());
    }
    #[test] fn accepted_worker_delivers_events_then_its_failure(){
        let (send,source)=mpsc::channel();
        let (listen,ended)=worker(move||Ok(Box::new(source.into_iter())));
        let l=Listener::connect(listen,||Ok(())).unwrap();
        assert_eq!(l.changed(),Ok(false));
        send.send(Ok(())).unwrap();
        assert_eq!(l.0.recv_timeout(Duration::from_secs(10)),Ok(Ok(())));
        // The failure waits for room instead of being lost in a full queue.
        for _ in 0..10{send.send(Ok(())).unwrap();}
        send.send(Err("WMI failed".into())).unwrap();
        assert_eq!(end(&ended),Err("WMI failed".into()));
        let mut seen=vec![];
        while let Ok(event)=l.0.recv_timeout(Duration::from_secs(10)){seen.push(event);}
        assert_eq!(seen.pop(),Some(Err("WMI failed".into())));
        assert!((1..=4).contains(&seen.len()) && seen.iter().all(|e|e.is_ok()));
        assert_eq!(l.changed(),Err(DISCONNECTED.into()));
    }
    #[test] fn setup_failures_reach_the_caller(){
        let (listen,ended)=worker(||Err("access denied".into()));
        assert_eq!(Listener::connect(listen,||Ok(())).err(),Some("access denied".into()));
        assert!(end(&ended).is_err());
        let lost=Listener::connect(|_,_|Ok(()),||Ok(()));
        assert_eq!(lost.err(),Some(DISCONNECTED.into()));
    }
    #[test] fn stop_during_a_positive_scan_wins_over_the_launch(){
        let (_tx,l)=channel();
        let stopped=std::cell::Cell::new(false);
        let mut scans=0;
        let result=l.wait_with(||{scans+=1;stopped.set(true);Ok(true)},
            ||guard(!stopped.get(),"Stop requested"),||panic!());
        assert_eq!((result,scans),(Err("Stop requested".into()),1));
        // A failed subscription is still reported, so the listener is replaced.
        let (tx,l)=channel();
        stopped.set(false);
        let result=l.wait_with(||{stopped.set(true);tx.send(Err("WMI failed".into())).unwrap();Ok(true)},
            ||guard(!stopped.get(),"Stop requested"),||panic!());
        assert_eq!(result,Err("WMI failed".into()));
    }
    #[test] fn usage_windows_and_units(){
        for (seconds,force,ended) in [(0.9,true,false),(1.0,true,true),(29.9,false,false),(30.0,false,true)]{
            assert_eq!(window_ended(seconds,force),ended);
        }
        // 30 ms of processor time in 30 s is 0.1% of one core.
        assert_eq!(usage_line("Idle",30.0,300_000,17*1048576),"Idle | 30.0s | CPU 0.100% of one core | working set 17.00 MiB");
        assert_eq!(usage_line("Active",2.0,40_000_000,1048576/2),"Active | 2.0s | CPU 200.000% of one core | working set 0.50 MiB");
    }
    #[test] fn waiting_for_a_week_keeps_the_last_game_in_the_log(){
        let line=usage_line("Idle",3600.0,300_000,22<<20).len()+clock().len()+3;
        let (mut waited,mut size,mut reported)=(0.0,0,false);
        while waited<7.0*86400.0{waited+=idle_window(reported);size+=line;reported=true;}
        // Activity reads the last 200 KB.
        assert!(size<100_000,"{size}");
        // The first reading stays early, so that a short test shows one.
        assert_eq!(idle_window(false),30.0);
    }
    #[test] fn usage_counts_own_work(){
        let before=sample().unwrap();
        let start=Instant::now();
        while start.elapsed()<Duration::from_millis(120){std::hint::spin_loop();}
        let after=sample().unwrap();
        assert!(after.0>before.0 && after.1>0);
    }
    #[test] fn rejects_ambiguous(){assert!(one(0..2).is_err());assert!(one(0..0).is_err());assert_eq!(one(3..4),Ok(3));}
    #[test] fn windows_start_event(){
        let listener=Listener::subscribe("SELECT * FROM Win32_ProcessStartTrace WHERE ProcessName = 'hostname.exe'").unwrap();
        let program=PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("hostname.exe");
        assert!(std::process::Command::new(program).output().unwrap().status.success());
        listener.0.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
    }
    #[test] fn counters(){assert!(sample().unwrap().1>0);assert_eq!(clock().len(),23);}
}
