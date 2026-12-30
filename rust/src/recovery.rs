use super::*;
use std::process::{Child,Command,Stdio};
use std::os::windows::process::CommandExt;
use std::io::BufRead;

#[derive(serde::Serialize,serde::Deserialize,PartialEq,Debug)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Snapshot {
    monitor_id:String,
    mode:Mode,
    disable_monitor:bool,
    brightness:u8,
    version:u32,
    #[serde(rename="alpha2Pid")]
    pid:u32,
}
impl Snapshot{
    pub fn new(id:String,brightness:u8)->Self{
        Self{monitor_id:id,mode:BASE,disable_monitor:true,brightness,version:51,pid:std::process::id()}
    }
    fn validate(&self)->Result<()>{
        let path=format!(r"\\?\{}#{{GUID}}",self.monitor_id.replace('\\',"#"));
        guard(win::panel_id(&path)?==self.monitor_id && self.mode==BASE && self.brightness<=100 &&
            self.disable_monitor && self.version==51 && self.pid!=0,"Unsupported recovery record")
    }
    fn load()->Result<Self>{
        let file=fs::File::open(journal()).map_err(|e|e.to_string())?;
        let snapshot:Self=serde_json::from_reader(std::io::Read::take(file,8192)).map_err(|_|"Unknown journal. Use stable recovery.")?;
        snapshot.validate()?;
        Ok(snapshot)
    }
    pub fn save(&self)->Result<()>{
        self.validate()?;
        let tmp=root().join(format!("alpha2-{}.tmp",self.pid));
        let mut file=OpenOptions::new().create_new(true).write(true).open(&tmp).map_err(|e|e.to_string())?;
        serde_json::to_writer(&mut file,self).map_err(|e|e.to_string())?;
        file.sync_all().map_err(|e|e.to_string())?;
        drop(file);
        fs::rename(tmp,journal()).map_err(|e|e.to_string())
    }
    fn recover(&self)->Result<()>{
        guard(*self==Self::load()?,"Recovery record changed")?;
        let path=win::route()?;
        // Only the saved monitor devnode can be re-enabled. Verify its active
        // internal route before touching resolution or brightness.
        let display=Display{path,id:self.monitor_id.clone(),brightness:self.brightness};
        let mut recovery=Recovery(&display,true);
        recovery.finish()
    }
}
pub fn manual()->Result<()>{
    win::arm()?;
    guard(!win::game()?.0,"Close VALORANT before manual recovery")?;
    let record=Snapshot::load()?;
    guard(ask("Type RESTORE to recover this Alpha 2 session.")=="RESTORE","Cancelled")?;
    record.recover()
}

// A private pipe closes on parent exit. An explicit DONE disarms the
// helper after successful recovery. The child has no console of its own.
pub struct Watchdog(Child);
impl Watchdog{
    pub fn start()->Result<Self>{Self::spawn("--recovery-guard")}
    fn spawn(arg:&str)->Result<Self>{
        let mut child=Command::new(std::env::current_exe().map_err(|e|e.to_string())?)
            .arg(arg).creation_flags(0x08000000)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
            .spawn().map_err(|e|e.to_string())?;
        let output=child.stdout.take().unwrap();
        let (tx,rx)=std::sync::mpsc::channel();
        std::thread::spawn(move||{
            let mut answer=String::new();
            let _=io::BufReader::new(output).read_line(&mut answer);
            let _=tx.send(answer);
        });
        if !rx.recv_timeout(Duration::from_secs(8)).is_ok_and(|s|s.trim()=="ARMED"){
            let _=child.kill();
            let _=child.wait();
            return Err("Recovery guard failed. No changes made.".into())
        }
        Ok(Self(child))
    }
    pub fn done(mut self){
        if let Some(mut pipe)=self.0.stdin.take(){let _=writeln!(pipe,"DONE");}
        let _=self.0.wait();
    }
}
fn disarmed()->Result<bool>{
    println!("ARMED");
    io::stdout().flush().map_err(|e|e.to_string())?;
    let mut line=String::new();
    Ok(io::stdin().read_line(&mut line).is_ok() && line.trim()=="DONE")
}
pub fn probe()->Result<()>{
    // Exercise the real console-less IPC path, with no access to device operations.
    for clean in [true,false]{
        let mut helper=Watchdog::spawn("--probe-pipe")?;
        let mut pipe=helper.0.stdin.take().unwrap();
        if clean{writeln!(pipe,"DONE").map_err(|e|e.to_string())?}
        drop(pipe);
        let code=helper.0.wait().map_err(|e|e.to_string())?.code();
        guard(code==Some(if clean{0}else{42}),"Recovery pipe test failed")?;
    }
    Ok(())
}
pub fn probe_child()->!{
    std::process::exit(match disarmed(){Ok(true)=>0,Ok(false)=>42,Err(_)=>1})
}
pub fn child()->Result<()>{
    let record=Snapshot::load()?;
    let display=win::route()?;
    guard(display.panel()?==record.monitor_id && win::problem(&record.monitor_id)?==0 &&
          win::current()?==BASE,"Panel changed before guard startup")?;
    if disarmed()? {return Ok(())}
    if !journal().exists(){return Ok(())}
    // Do not race the parent, a new watcher, or a recovery already in progress.
    win::recovery_lock()?;
    guard(display.same(&win::route()?),"Route changed. Use manual recovery.")?;
    log("Recovery guard detected unexpected shutdown");
    record.recover()
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn recovery_record(){
        let mut record=Snapshot::new(r"DISPLAY\ABC\123&UID1".to_owned(),80);
        assert!(record.validate().is_ok());
        let data=serde_json::to_string(&record).unwrap();
        assert!(data.contains("\"disableMonitor\":true"));
        assert_eq!(serde_json::from_str::<Snapshot>(&data).unwrap(),record);
        record.brightness=101;
        assert!(record.validate().is_err());
        record.brightness=80;
        record.monitor_id=r"PCI\GPU\123".into();
        assert!(record.validate().is_err());
    }
}
