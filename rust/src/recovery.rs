use super::*;
use std::process::{Child,Command,Stdio};
use std::os::windows::process::CommandExt;
use std::io::{BufRead,Read};

const LIMIT:usize=8192;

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
        Self::decode(fs::File::open(journal()).map_err(|e|e.to_string())?)
    }
    fn decode(input:impl Read)->Result<Self>{
        // Read one byte past the limit. Cutting an oversized file at the limit
        // could leave a valid prefix and hide whatever follows it.
        let mut data=Vec::new();
        input.take(LIMIT as u64+1).read_to_end(&mut data).map_err(|e|e.to_string())?;
        guard(data.len()<=LIMIT,"Recovery record is too large. Use stable recovery.")?;
        // The shared format is an object. serde would also take a positional array.
        guard(data.iter().find(|b|!b" \t\r\n".contains(b))==Some(&b'{'),"Unknown journal. Use stable recovery.")?;
        let snapshot:Self=serde_json::from_slice(&data).map_err(|_|"Unknown journal. Use stable recovery.")?;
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
    let _lock=win::arm()?;
    guard(!win::game()?.0,"Close VALORANT before manual recovery")?;
    let record=Snapshot::load()?;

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
    // Synthetic records only. No test here opens the journal or calls recovery.
    const PANEL:&str=r"DISPLAY\ABC\123&UID1";
    fn sample()->serde_json::Value{
        serde_json::json!({"monitorId":PANEL,"mode":BASE,"disableMonitor":true,"brightness":80,"version":51,"alpha2Pid":1234})
    }
    fn with(field:&str,value:serde_json::Value)->Vec<u8>{
        let mut record=sample();
        record[field]=value;
        serde_json::to_vec(&record).unwrap()
    }
    fn rejected(data:&[u8],reason:&str){
        let text=String::from_utf8_lossy(&data[..data.len().min(200)]).into_owned();
        let error=Snapshot::decode(data).expect_err(&text);
        assert!(error.starts_with(reason),"{error}: {text}");
    }
    #[test] fn written_record_keeps_shared_format(){
        // Stable 1.3.0 reads monitorId, mode, disableMonitor and brightness.
        let mut record=Snapshot::new(PANEL.to_owned(),80);
        record.pid=1234;
        assert_eq!(serde_json::to_value(&record).unwrap(),sample());
        assert_eq!(Snapshot::decode(&serde_json::to_vec(&record).unwrap()[..]).unwrap(),record);
    }
    #[test] fn decode_checks_every_field(){
        use serde_json::json;
        for level in [0,1,99,100]{
            assert_eq!(Snapshot::decode(&with("brightness",json!(level))[..]).unwrap().brightness,level);
        }
        for i in 0..4{
            for value in [0,BASE[i]-1,BASE[i]+1]{
                let mut mode=BASE;
                mode[i]=value;
                rejected(&with("mode",json!(mode)),"Unsupported");
            }
        }
        for (field,value) in [
            ("mode",json!(target())),("version",json!(0)),("version",json!(50)),("version",json!(52)),
            ("alpha2Pid",json!(0)),("disableMonitor",json!(false)),("brightness",json!(101)),("brightness",json!(255)),
        ]{
            rejected(&with(field,value),"Unsupported");
        }
        for id in ["",r"DISPLAY\ABC",r"DISPLAY\\123",r"DISPLAY\ABC\1\2",r"PCI\ABC\123",r"display\abc\123",
            r"DISPLAY\ABC\1#2",r"DISPLAY\ABC\1 2","DISPLAY\\ABC\\1\0"]{
            assert!(Snapshot::decode(&with("monitorId",json!(id))[..]).is_err(),"{id:?}");
        }
        for (field,value) in [
            ("brightness",json!(256)),("brightness",json!(-1)),("brightness",json!(80.5)),("brightness",json!(null)),
            ("brightness",json!("80")),("disableMonitor",json!(1)),("alpha2Pid",json!(4294967296u64)),
            ("monitorId",json!(null)),("mode",json!([2560,1600,165])),("mode",json!([2560,1600,165,32,0])),
            ("mode",json!([2560,-1600,165,32])),("mode",json!("2560x1600")),
        ]{
            rejected(&with(field,value),"Unknown journal");
        }
    }
    #[test] fn decode_rejects_malformed_records(){
        let good=serde_json::to_vec(&sample()).unwrap();
        assert!(Snapshot::decode(&good[..]).is_ok());
        // A partial write must fail wherever it was cut.
        for end in 0..good.len(){rejected(&good[..end],"Unknown journal");}
        for field in ["monitorId","mode","disableMonitor","brightness","version","alpha2Pid"]{
            let mut record=sample();
            record.as_object_mut().unwrap().remove(field).unwrap();
            rejected(&serde_json::to_vec(&record).unwrap(),"Unknown journal");
        }
        // Repeated even with the same value, and a stable-only field.
        let body=std::str::from_utf8(&good[1..]).unwrap();
        for extra in ["\"brightness\":80","\"monitorId\":\"DISPLAY\\\\ABC\\\\123&UID1\"","\"createdUtc\":\"2027\"","\"Brightness\":80"]{
            rejected(format!("{{{extra},{body}").as_bytes(),"Unknown journal");
        }
        for data in [&b"null"[..],b"{}",b"[]",b"\xff\xfe{\0}\0",b"\0\0\0\0"]{rejected(data,"Unknown journal");}
        for tail in [&b"x"[..],b"{}",b"\0"]{rejected(&[&good[..],tail].concat(),"Unknown journal");}
    }
    #[test] fn decode_requires_an_object(){
        // serde alone also accepts the field values in order, as an array.
        let array=serde_json::to_vec(&serde_json::json!([PANEL,BASE,true,80,51,1234])).unwrap();
        assert!(serde_json::from_slice::<Snapshot>(&array).is_ok());
        let good=serde_json::to_vec(&sample()).unwrap();
        for space in [&b""[..],b" \t\r\n"]{
            assert!(Snapshot::decode(&[space,&good[..]].concat()[..]).is_ok());
            rejected(&[space,&array[..]].concat(),"Unknown journal");
        }
        // Not JSON whitespace: byte order mark, form feed, no-break space.
        for prefix in [&b"\xef\xbb\xbf"[..],b"\x0c",b"\xc2\xa0"]{rejected(&[prefix,&good[..]].concat(),"Unknown journal");}
    }
    #[test] fn decode_limits_size_without_truncating(){
        let mut data=serde_json::to_vec(&sample()).unwrap();
        data.resize(LIMIT,b' ');
        assert!(Snapshot::decode(&data[..]).is_ok());
        // The old reader stopped at the limit and accepted both of these.
        for tail in [&b" "[..],b"{junk"]{rejected(&[&data[..],tail].concat(),"Recovery record is too large");}
        *data.last_mut().unwrap()=b'x';
        rejected(&data,"Unknown journal");
        // An endless source is read only one byte past the limit.
        struct Endless(usize);
        impl Read for Endless{
            fn read(&mut self,buf:&mut [u8])->io::Result<usize>{buf.fill(b' ');self.0+=buf.len();Ok(buf.len())}
        }
        let mut source=Endless(0);
        assert!(Snapshot::decode(&mut source).is_err());
        assert_eq!(source.0,LIMIT+1);
    }
    #[test] fn decode_reports_read_errors(){
        struct Broken;
        impl Read for Broken{
            fn read(&mut self,_:&mut [u8])->io::Result<usize>{Err(io::Error::other("disk"))}
        }
        assert_eq!(Snapshot::decode(Broken),Err("disk".into()));
    }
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
