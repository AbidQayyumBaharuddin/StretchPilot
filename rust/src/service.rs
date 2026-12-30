use super::*;
use serde::Deserialize;
use std::sync::mpsc::{self,Receiver,RecvTimeoutError};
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
impl Listener {
    pub fn start()->Result<Self>{
        Self::subscribe("SELECT * FROM Win32_ProcessStartTrace WHERE ProcessName = 'VALORANT.exe' OR ProcessName = 'VALORANT-Win64-Shipping.exe'")
    }
    fn subscribe(query:&'static str)->Result<Self>{
        let (tx,rx)=mpsc::sync_channel(4);
        std::thread::spawn(move||{
            let listen=||->Result<()>{
                let db=WMIConnection::new().map_err(error)?;
                let events=db.raw_notification::<std::collections::HashMap<String,wmi::Variant>>(query).map_err(error)?;
                tx.send(Ok(())).map_err(error)?;
                for event in events {
                    event.map_err(error)?;
                    let _=tx.try_send(Ok(()));
                }
                Err("Windows launch event stream ended".into())
            };
            if let Err(e)=listen(){let _=tx.send(Err(e));}
        });
        rx.recv_timeout(Duration::from_secs(10)).map_err(error)??;
        Ok(Self(rx))
    }
    pub fn changed(&self)->Result<bool>{
        use mpsc::TryRecvError;
        let mut changed=false;
        loop {
            match self.0.try_recv(){
                Ok(event)=>{event?;changed=true;}
                Err(TryRecvError::Empty)=>return Ok(changed),
                Err(TryRecvError::Disconnected)=>return Err("Launch subscription disconnected".into())
            }
        }
    }
    pub fn wait(&self)->Result<()>{
        log("Ready. Launch VALORANT. No idle process polling. Ctrl+Alt+F10 stops.");
        let mut usage=Usage::start();
        loop{
            if win::game()?.0 {return Ok(())}
            loop{
                check_stop()?;
                usage.report("Idle",false);
                match self.0.recv_timeout(Duration::from_millis(250)){
                    Ok(event)=>{event?;break},
                    Err(RecvTimeoutError::Timeout)=>continue,
                    Err(e)=>return Err(error(e))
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
        if seconds<1.0 || (!force && seconds<30.0){return}
        if let (Some((prev,_)),Some((next,ram)))=(self.1,sample()){
            let cpu=next.saturating_sub(prev) as f64/100000.0/seconds;
            log(format!("{label} | {seconds:.1}s | CPU {cpu:.3}% of one core | working set {:.2} MiB",ram as f64/1048576.0));
        }
        *self=Self::start();
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn rejects_ambiguous(){assert!(one(0..2).is_err());assert!(one(0..0).is_err());assert_eq!(one(3..4),Ok(3));}
    #[test] fn windows_start_event(){
        let listener=Listener::subscribe("SELECT * FROM Win32_ProcessStartTrace WHERE ProcessName = 'hostname.exe'").unwrap();
        let program=PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("hostname.exe");
        assert!(std::process::Command::new(program).output().unwrap().status.success());
        listener.0.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
    }
    #[test] fn counters(){assert!(sample().unwrap().1>0);assert_eq!(clock().len(),23);}
}
