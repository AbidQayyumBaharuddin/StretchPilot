use super::*;
use std::process::{Child,Command,Stdio};
use std::os::windows::process::CommandExt;
use std::io::{BufRead,Read};

const LIMIT:usize=8192;
// Read one byte past the limit. Cutting an oversized file at the limit could
// leave a valid prefix and hide whatever follows it.
fn bounded(input:impl Read)->Result<Vec<u8>>{
    let mut data=Vec::new();
    input.take(LIMIT as u64+1).read_to_end(&mut data).map_err(|e|e.to_string())?;
    Ok(data)
}

#[derive(serde::Serialize,serde::Deserialize,Clone,PartialEq,Debug)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Snapshot {
    monitor_id:String,
    mode:Mode,
    disable_monitor:bool,
    // Version 52 binds cleanup to both the selected stretch and original saved mode.
    #[serde(default,skip_serializing_if="Option::is_none")]
    session:Option<[Mode;2]>,
    #[serde(deserialize_with="always")]
    brightness:Option<u8>,
    version:u32,
    #[serde(rename="alpha2Pid")]
    pid:u32,
}
// Without these serde would also accept a record with no brightness field.
fn always<'a,D:serde::Deserializer<'a>>(from:D)->std::result::Result<Option<u8>,D::Error>{
    serde::Deserialize::deserialize(from)
}
fn nullable<'a,D:serde::Deserializer<'a>>(from:D)->std::result::Result<Option<u8>,D::Error>{
    serde::Deserialize::deserialize(from)
}
// The record 1.3.0 leaves behind. It has a date where this version has a process ID.
#[derive(serde::Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Stable{
    monitor_id:String,
    mode:Mode,
    disable_monitor:bool,
    #[serde(deserialize_with="nullable")]
    brightness:Option<u8>,
    version:u32,
    #[serde(rename="createdUtc")]
    _created:String,
}
impl Snapshot{
    pub fn capture(id:String,brightness:Option<u8>,saved:Mode)->Self{
        Self{monitor_id:id,mode:desktop(),disable_monitor:true,brightness,version:52,
            session:Some([target(),saved]),pid:std::process::id()}
    }
    #[cfg(test)]
    pub fn new(id:String,brightness:u8)->Self{
        Self{monitor_id:id,mode:BASE,session:None,disable_monitor:true,brightness:Some(brightness),version:51,pid:std::process::id()}
    }
    fn validate(&self)->Result<()>{
        self.supported()?;
        guard((self.version==52 || self.brightness.is_some()) && self.pid!=0,"Unsupported recovery record")
    }
    fn supported(&self)->Result<()>{
        let path=format!(r"\\?\{}#{{GUID}}",self.monitor_id.replace('\\',"#"));
        guard(win::panel_id(&path)?==self.monitor_id && match (self.version,self.session){
            // Only a record from 1.3.0 has no process ID. That version ran on every laptop, and
            // the builds of ours that wrote version 51 only on this one.
            (51,None)=>if self.pid==0{crate::modes::desktop(self.mode)}else{self.mode==BASE},
            (52,Some([stretch,saved]))=>crate::modes::record(self.mode,stretch,saved),
            _=>false,
        } && self.brightness.is_none_or(|b|b<=100) &&
            self.disable_monitor,"Unsupported recovery record")
    }
    fn decode(input:impl Read)->Result<Self>{
        let data=bounded(input)?;
        guard(data.len()<=LIMIT,"Recovery record is too large")?;
        // PowerShell, and so 1.3.0, starts a file with a byte order mark.
        let body=data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data);
        // The shared format is an object. serde would also take a positional array.
        guard(body.iter().find(|b|!b" \t\r\n".contains(b))==Some(&b'{'),"Unknown journal")?;
        if let Ok(snapshot)=serde_json::from_slice::<Self>(&data){
            guard(snapshot.version!=51 || snapshot.brightness.is_some(),"Unknown journal")?;
            snapshot.validate()?;
            return Ok(snapshot)
        }
        let old:Stable=serde_json::from_slice(body).map_err(|_|if other_game(body){OTHER_GAME}else{"Unknown journal"})?;
        let snapshot=Self{monitor_id:old.monitor_id.to_ascii_uppercase(),mode:old.mode,session:None,
            disable_monitor:old.disable_monitor,brightness:old.brightness,version:old.version,pid:0};
        snapshot.supported()?;
        Ok(snapshot)
    }
    fn save_to(&self,folder:&std::path::Path,wait:impl FnMut())->Result<()>{
        self.validate()?;
        let (file,tmp)=(folder.join("recovery.json"),folder.join(format!("alpha2-{}.tmp",self.pid)));
        // An existing record holds the only copy of the original brightness.
        // Path::exists also answers no when the check itself fails.
        guard(matches!(file.try_exists(),Ok(false)),"Recovery pending. Open Recovery first.")?;
        // Replace a draft left by a failed attempt. Its process ID is ours.
        let result=crate::preferences::patiently(wait,||{
            let mut draft=fs::File::create(&tmp)?;
            serde_json::to_writer(&mut draft,self)?;
            draft.sync_all()?;
            drop(draft);
            fs::rename(&tmp,&file)
        });
        if result.is_err(){let _=fs::remove_file(&tmp);}
        result.map_err(|e|e.to_string())
    }
}
pub fn save(record:&Snapshot)->Result<()>{record.save_to(&root(),||pause(50))}
// Up to 1.2.0 a session could also be for another game. It changed only the resolution and
// never saved it, so a restart of Windows undoes it. Nothing here can tell that the game is closed.
const OTHER_GAME:&str="This record is from an earlier version and another game. Restart Windows, then open Recovery again";
fn other_game(body:&[u8])->bool{
    serde_json::from_slice::<serde_json::Value>(body).is_ok_and(|v|v["version"]==60 && v["game"].is_string())
}
// A scanner holding the record for a moment must not end recovery after a crash.
fn open_journal()->Result<fs::File>{
    crate::preferences::patiently(||pause(50),||fs::File::open(journal())).map_err(|e|e.to_string())
}

// Kept, not deleted. It may hold the only copy of the original brightness.
fn put_away()->Result<()>{keep(&root(),&service::clock(),||pause(50))}
fn keep(folder:&std::path::Path,clock:&str,wait:impl FnMut())->Result<()>{
    let stamp:String=clock.chars().filter(char::is_ascii_digit).collect();
    let kept=folder.join(format!("recovery-kept-{stamp}.json"));
    // rename would replace an earlier one.
    guard(matches!(kept.try_exists(),Ok(false)),"Cannot keep the saved record. Try again")?;
    crate::preferences::patiently(wait,||fs::rename(folder.join("recovery.json"),&kept)).map_err(|e|e.to_string())
}
// A record that could not be used, on a display that was verified to be normal.
pub struct Leftover{data:Vec<u8>,pub brightness:Option<u8>}

// A macro only so that the crash tests below can run this exact code against
// fake I/O, as simulation.rs does with session.rs. Names resolve where it is used.
macro_rules! recovery_flow{()=>{
pub fn load()->Result<Snapshot>{
    Snapshot::decode(open_journal()?)
}
// An old record does not name the stretch. If 1.3.0 was started on a desktop that was still
// stretched, its record holds the stretch. It never saved a mode, so a larger one that Windows
// has saved is the real desktop then.
fn doubtful(record:&Snapshot)->Result<bool>{
    if record.session.is_some(){return Ok(false)}
    let saved=win::saved()?;
    Ok(saved[0]>record.mode[0] || saved[1]>record.mode[1])
}
fn describe(record:&Snapshot,path:win::Path)->Result<Display>{
    crate::select_desktop(record.mode)?;
    Ok(Display{path,id:record.monitor_id.clone(),brightness:record.brightness,record:Some(record.clone()),replaced:Default::default(),
        stretch:record.session.map(|s|s[0]),saved:record.session.map_or(record.mode,|s|s[1])})
}
// The game may still be open after a crash of the app, or after Quit. The record stays until
// it has closed and both modes were checked after that.
fn outlast(display:&Display)->Result<()>{
    log("Desktop restored. Waiting for VALORANT to exit.");
    monitor::wait_for_exit(None,||Ok(()))?;
    display.finish()?;
    log("Recovery guard finished");
    Ok(())
}
fn recover(record:&Snapshot,expected:Option<win::Path>)->Result<()>{
    guard(*record==load()?,"Recovery record changed")?;
    let by_hand=expected.is_none();
    let path=if let Some(original)=expected{
        // Windows gives no route, or none with a screen, while it re-enumerates. Try those
        // again for a moment, never a known mismatch. On a locked PC or beside another
        // screen nothing can be verified, so wait as the app does, however long it takes.
        // Every answer counts, so a refusal is only ever seen by this one query.
        let mut told=false;
        let now=loop{
            let (mut route,mut later,mut beside)=(None,false,false);
            let waited=wait_for(||match win::query_route(){
                Err(win::RouteError::Blocked)=>{later=true;true}
                Err(win::RouteError::Topology(win::ONLY_LAPTOP))=>{(later,beside)=(true,true);true}
                Ok(path) if !path.internal()=>{(later,beside)=(true,true);true}
                Ok(path)=>{route=Some(path);true}
                Err(_)=>false,
            },4000,false);
            if beside && !told{told=true;log(OTHER_SCREEN);}
            if later{pause(500);continue}
            waited.map_err(|_|"Route unavailable. Use manual recovery.")?;
            break route.ok_or("Route unavailable. Use manual recovery.")?
        };
        guard(original.same(&now),"Route changed. Use manual recovery.")?;
        guard(*record==load()?,"Recovery record changed")?;
        now
    }else{
        // Any route here is taken as the original, so it has to be the laptop screen.
        let now=win::route()?;
        guard(now.internal(),win::ONLY_LAPTOP)?;
        now
    };
    // Only the saved monitor devnode can be re-enabled. Verify its active
    // internal route before touching resolution or brightness.
    guard(!doubtful(record)?,"The saved session may hold the game resolution. Restart Windows, choose your resolution in display settings, then open Recovery again")?;
    let display=describe(record,path)?;
    // By hand only once the game is closed. The helper does not ask, it waits below.
    if Recovery(&display,true).restore(||by_hand && win::game().is_ok_and(|g|!g.0))?{return Ok(())}
    guard(!by_hand,CLOSE_FIRST)?;
    outlast(&display)
}
const CLOSE_FIRST:&str="Close VALORANT before manual recovery";
// Only reads. Passes when a session has left nothing changed except brightness.
fn already_normal(record:Option<&Snapshot>)->Result<()>{
    match record{
        Some(r) if !doubtful(r)?=>crate::select_desktop(r.mode)?,
        // Nothing reliable says which desktop is the usual one. The size that the screen itself
        // prefers cannot be a stretch.
        _=>{
            let now=win::current()?;
            guard(win::route()?.native()?==now[..2],"Set Windows to its recommended resolution first")?;
            crate::select_desktop(now)?;
        }
    }
    Display::healthy()?;
    guard(normal(win::saved()?),OTHER_DESKTOP)?;
    guard(record.is_none_or(|r|win::problem(&r.monitor_id)!=Ok(22)),"The saved monitor is still disabled. Restart Windows and try again")
}
// Some means the record is of no use, but the display needs nothing from it.
// Otherwise it would block every later session, as no retry could succeed.
pub fn manual()->Result<Option<Leftover>>{
    // The guard of that session waits for this as well, and holds the lock meanwhile.
    guard(!win::other_screen(),win::ONLY_LAPTOP)?;
    // So does one that restored the display and waits for the game to close.
    guard(!win::game()?.0,CLOSE_FIRST)?;
    let _lock=win::arm()?;
    guard(!win::game()?.0,CLOSE_FIRST)?;
    let data=bounded(open_journal()?)?;
    let (reason,record)=match Snapshot::decode(&data[..]){
        Ok(record)=>match recover(&record,None){
            Ok(())=>return Ok(None),
            Err(e)=>(e,Some(record)),
        }
        Err(e)=>(e,None),
    };
    log(format!("Saved session not restored: {reason}"));
    // It may have been opened meanwhile.
    guard(!win::game()?.0,CLOSE_FIRST)?;
    match already_normal(record.as_ref()){
        Ok(())=>Ok(Some(Leftover{data,brightness:record.and_then(|r|r.brightness)})),
        Err(_) if record.is_some() || reason==OTHER_GAME=>Err(reason),
        Err(why)=>Err(format!("Saved session unreadable. {why}")),
    }
}
// Only after the user agreed. Everything is checked again, as time has passed.
pub fn set_aside(left:&Leftover)->Result<()>{
    let _lock=win::arm()?;
    guard(!win::game()?.0,CLOSE_FIRST)?;
    guard(bounded(open_journal()?)?==left.data,"Recovery record changed")?;
    already_normal(Snapshot::decode(&left.data[..]).ok().as_ref())?;
    put_away()
}
pub fn child()->Result<()>{
    let record=load()?;
    let display=win::route()?;
    guard(display.panel()?==record.monitor_id && win::problem(&record.monitor_id)?==0 &&
          win::current()?==record.mode && record.session.is_none_or(|s|win::saved()==Ok(s[1])),"Panel changed before guard startup")?;
    let order=orders()?;
    if order==Order::Done{return Ok(())}
    // Only a sure no. If the check itself fails, the record is read below and may need this helper.
    if matches!(journal().try_exists(),Ok(false)){return Ok(())}
    // Do not race the parent, a new watcher, or a recovery already in progress.
    win::recovery_lock()?;
    if order==Order::Wait{
        // The app has restored and verified the display and is closing.
        guard(record==load()?,"Recovery record changed")?;
        return outlast(&describe(&record,display)?)
    }
    log("Recovery guard detected unexpected shutdown");
    recover(&record,Some(display))
}
}}
recovery_flow!();

// A private pipe closes on parent exit. An explicit DONE disarms the
// helper after successful recovery. WAIT means that the display is restored, the
// app is closing and the game is still open. The child has no console of its own.
#[derive(Clone,Copy,Debug,PartialEq)]
enum Order{Done,Wait,Lost}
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
            return Err("Recovery guard failed. No changes made".into())
        }
        Ok(Self(child))
    }
    pub fn done(mut self){
        if let Some(mut pipe)=self.0.stdin.take(){let _=writeln!(pipe,"DONE");}
        let _=self.0.wait();
    }
    // The helper goes on without the app. If it is gone, the record still protects the display.
    pub fn hand_over(mut self){
        if let Some(mut pipe)=self.0.stdin.take(){let _=writeln!(pipe,"WAIT");}
    }
}
fn orders()->Result<Order>{
    println!("ARMED");
    io::stdout().flush().map_err(|e|e.to_string())?;
    let mut line=String::new();
    Ok(match (io::stdin().read_line(&mut line),line.trim()){
        (Ok(_),"DONE")=>Order::Done,
        (Ok(_),"WAIT")=>Order::Wait,
        _=>Order::Lost
    })
}
pub fn probe()->Result<()>{
    // Exercise the real console-less IPC path, with no access to device operations.
    for (word,expected) in [("DONE",0),("WAIT",43),("",42)]{
        let mut helper=Watchdog::spawn("--probe-pipe")?;
        let mut pipe=helper.0.stdin.take().unwrap();
        if !word.is_empty(){writeln!(pipe,"{word}").map_err(|e|e.to_string())?}
        drop(pipe);
        let code=helper.0.wait().map_err(|e|e.to_string())?.code();
        guard(code==Some(expected),"Recovery pipe test failed")?;
    }
    Ok(())
}
pub fn probe_child()->!{
    std::process::exit(match orders(){Ok(Order::Done)=>0,Ok(Order::Wait)=>43,Ok(Order::Lost)=>42,Err(_)=>1})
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
    #[test] fn captured_laptop_session_validates_mode_pair_and_optional_brightness(){
        let mode=[1920,1080,144,32];
        crate::select_desktop(mode).unwrap();
        crate::PROFILE.with(|p|p.set(([1440,1080,165,32],0)));
        let mut record=Snapshot::capture(PANEL.into(),None,[1920,1080,60,32]);
        assert_eq!(record.mode,mode);
        assert_eq!(record.session.unwrap()[0],[1440,1080,144,32]);
        assert_eq!(Snapshot::decode(&serde_json::to_vec(&record).unwrap()[..]).unwrap(),record);
        // No brightness means unknown, so the field itself may not be missing.
        let mut cut=serde_json::to_value(&record).unwrap();
        cut.as_object_mut().unwrap().remove("brightness").unwrap();
        rejected(cut.to_string().as_bytes(),"Unknown");
        for bad in [[1440,1080,60,32],[2048,1080,144,32],[1440,1080,144,16],[0,0,144,32]]{
            record.session=Some([bad,mode]);
            assert!(record.validate().is_err());
        }
        record.session=None;
        assert!(record.validate().is_err());
    }
    #[test] fn decode_checks_every_field(){
        use serde_json::json;
        for level in [0,1,99,100]{
            assert_eq!(Snapshot::decode(&with("brightness",json!(level))[..]).unwrap().brightness,Some(level));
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
        let array=serde_json::to_vec(&serde_json::json!([PANEL,BASE,true,null,80,51,1234])).unwrap();
        assert!(serde_json::from_slice::<Snapshot>(&array).is_ok());
        let good=serde_json::to_vec(&sample()).unwrap();
        for space in [&b""[..],b" \t\r\n"]{
            assert!(Snapshot::decode(&[space,&good[..]].concat()[..]).is_ok());
            rejected(&[space,&array[..]].concat(),"Unknown journal");
        }
        // Not JSON whitespace: byte order mark, form feed, no-break space.
        for prefix in [&b"\xef\xbb\xbf"[..],b"\x0c",b"\xc2\xa0"]{rejected(&[prefix,&good[..]].concat(),"Unknown journal");}
    }
    // As Windows PowerShell 5.1 writes it for 1.3.0, including the byte order mark.
    fn stable()->String{
        "\u{feff}{\r\n    \"version\":  51,\r\n    \"monitorId\":  \"DISPLAY\\\\ABC\\\\123\\u0026UID1\",\r\n    \"brightness\":  60,\r\n    \"createdUtc\":  \"2027-01-01T13:02:20.4896399Z\",\r\n    \"mode\":  [\r\n                 2560,\r\n                 1600,\r\n                 165,\r\n                 32\r\n             ],\r\n    \"disableMonitor\":  true\r\n}\r\n".into()
    }
    fn edited(from:&str,to:&str)->Vec<u8>{
        let text=stable();
        assert_eq!(text.matches(from).count(),1,"{from}");
        text.replace(from,to).into_bytes()
    }
    #[test] fn a_record_from_1_3_0_is_understood(){
        let read=|data:Vec<u8>|Snapshot::decode(&data[..]).unwrap();
        let record=read(stable().into_bytes());
        assert_eq!((record.monitor_id.as_str(),record.mode,record.brightness),(PANEL,BASE,Some(60)));
        assert_eq!(read(edited("\u{feff}","")),record);
        assert_eq!(read(edited("DISPLAY","Display")),record);
        // Brightness was switched off in that session, so there is none to restore.
        assert_eq!(read(edited("  60,","  null,")).brightness,None);
        // It can be recovered from, but never written as if it were ours.
        assert!(record.validate().is_err());
    }
    #[test] fn a_record_from_1_3_0_is_checked_as_strictly(){
        for (from,to) in [("  60,","  101,"),("51","50"),("2560","1500"),("165","22"),("true","false"),("DISPLAY","PCI")]{
            assert!(Snapshot::decode(&edited(from,to)[..]).is_err(),"{to}");
        }
        for (from,to) in [
            ("  60,","  256,"),("  60,","  -1,"),("  60,","  \"60\","),("\"createdUtc\"","\"created\""),("    \"brightness\":  60,\r\n",""),
            ("    \"createdUtc\":  \"2027-01-01T13:02:20.4896399Z\",\r\n",""),("\"version\"","\"alpha2Pid\":1,\"version\""),
            ("\"version\"","\"game\":\"cs2\",\"version\""),("\"version\"","\"version\":51,\"version\""),("\u{feff}","\u{feff}\u{feff}"),
        ]{rejected(&edited(from,to),"Unknown journal");}
        for end in [1,40,200]{rejected(&stable().as_bytes()[..end],"Unknown journal");}
    }
    #[test] fn a_record_from_1_3_0_may_be_for_any_laptop_desktop(){
        let mode=|[w,h,hz,bits]:Mode|{
            let text=stable().replace("2560",&w.to_string()).replace("1600",&h.to_string()).replace("165",&hz.to_string()).replace(" 32"," BITS");
            Snapshot::decode(text.replace("BITS",&bits.to_string()).as_bytes())
        };
        for good in [BASE,[1920,1080,144,32],[1366,768,60,32],[2880,1800,120,32],[3840,2160,360,32],[2256,1504,59,32]]{
            assert_eq!(mode(good).unwrap().mode,good);
        }
        for bad in [[1920,1080,144,24],[1920,1080,144,16],[640,480,60,32],[1080,1920,60,32],[8194,4320,60,32],[1920,1080,22,32]]{
            assert_eq!(mode(bad),Err("Unsupported recovery record".into()),"{bad:?}");
        }
        // Our own version 51 builds only ran on one desktop.
        rejected(&with("mode",serde_json::json!([1920,1080,144,32])),"Unsupported");
    }
    #[test] fn a_record_for_another_game_says_what_helps(){
        let old=|version:u32|format!("\u{feff}{{\"version\":{version},\"monitorId\":\"DISPLAY\\\\ABC\\\\1\",\"game\":\"cs2\",\"brightness\":null,\"mode\":[1920,1080,144,32],\"disableMonitor\":false}}");
        rejected(old(60).as_bytes(),OTHER_GAME);
        rejected(old(61).as_bytes(),"Unknown journal");
    }
    #[test] fn a_record_put_away_is_kept_and_never_replaces_another(){
        let dir=Folder::new("keep");
        let (file,kept)=(dir.0.join("recovery.json"),dir.0.join("recovery-kept-20270101204026201.json"));
        fs::write(&file,"first").unwrap();
        keep(&dir.0,"2027-01-01 20:40:26.201",||panic!()).unwrap();
        assert_eq!(dir.names(),["recovery-kept-20270101204026201.json"]);
        fs::write(&file,"second").unwrap();
        assert!(keep(&dir.0,"2027-01-01 20:40:26.201",||panic!()).is_err());
        assert_eq!((fs::read_to_string(&kept).unwrap().as_str(),fs::read_to_string(&file).unwrap().as_str()),("first","second"));
        keep(&dir.0,"2027-01-01 20:40:26.202",||panic!()).unwrap();
        assert!(!file.exists() && dir.names().len()==2);
        // Nothing to keep is an error, not a success.
        assert!(keep(&dir.0,"2027-01-01 20:40:26.203",||panic!()).is_err());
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
    struct Folder(PathBuf);
    impl Folder{
        fn new(name:&str)->Self{
            let path=std::env::temp_dir().join(format!("stretchpilot-test-{}-{name}",std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn names(&self)->Vec<String>{
            fs::read_dir(&self.0).unwrap().map(|e|e.unwrap().file_name().into_string().unwrap()).collect()
        }
    }
    impl Drop for Folder{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    #[test] fn publication_replaces_an_old_draft_and_leaves_only_the_record(){
        let dir=Folder::new("publish");
        let record=Snapshot::new(PANEL.to_owned(),80);
        fs::write(dir.0.join(format!("alpha2-{}.tmp",record.pid)),"x".repeat(500)).unwrap();
        record.save_to(&dir.0,||panic!()).unwrap();
        assert_eq!(dir.names(),["recovery.json"]);
        assert_eq!(Snapshot::decode(fs::File::open(dir.0.join("recovery.json")).unwrap()).unwrap(),record);
    }
    #[test] fn publication_never_replaces_a_pending_record(){
        let dir=Folder::new("pending");
        let file=dir.0.join("recovery.json");
        // Even one this version cannot read. It may belong to 1.3.0.
        fs::write(&file,"original").unwrap();
        let result=Snapshot::new(PANEL.to_owned(),100).save_to(&dir.0,||panic!());
        assert!(result.unwrap_err().starts_with("Recovery pending"));
        assert_eq!(fs::read_to_string(&file).unwrap(),"original");
        assert_eq!(dir.names(),["recovery.json"]);
    }
    #[test] fn failed_publication_leaves_nothing_and_does_not_block_the_next(){
        use std::os::windows::fs::OpenOptionsExt;
        let dir=Folder::new("refused");
        let record=Snapshot::new(PANEL.to_owned(),80);
        let tmp=dir.0.join(format!("alpha2-{}.tmp",record.pid));
        fs::write(&tmp,"old").unwrap();
        // Another program holds the draft for good, then only for a moment.
        let hold=||std::cell::RefCell::new(Some(OpenOptions::new().read(true).share_mode(1).open(&tmp).unwrap()));
        let held=hold();
        let mut waits=0;
        assert!(record.save_to(&dir.0,||waits+=1).is_err());
        assert_eq!(waits,5);
        assert!(!dir.0.join("recovery.json").exists());
        drop(held);
        let held=hold();
        record.save_to(&dir.0,||{held.take();}).unwrap();
        assert_eq!(dir.names(),["recovery.json"]);
        // A missing folder fails at once and is not created.
        assert!(record.save_to(&dir.0.join("gone"),||panic!()).is_err());
        assert!(!dir.0.join("gone").exists());
    }
    #[test] fn recovery_record(){
        let mut record=Snapshot::new(r"DISPLAY\ABC\123&UID1".to_owned(),80);
        assert!(record.validate().is_ok());
        let data=serde_json::to_string(&record).unwrap();
        assert!(data.contains("\"disableMonitor\":true"));
        assert_eq!(serde_json::from_str::<Snapshot>(&data).unwrap(),record);
        for level in [Some(101),None]{
            record.brightness=level;
            assert!(record.validate().is_err());
        }
        record.brightness=Some(80);
        record.monitor_id=r"PCI\GPU\123".into();
        assert!(record.validate().is_err());
    }
}

// Runs the real session and recovery code against one fake PC and ends a chosen
// process before or after any single operation. A dead process can no longer
// change anything, which also stops its destructors from hiding the crash.
// Explicit imports only, so a missing fake cannot fall back to real Windows I/O.
#[cfg(test)]
mod crash{
    use super::{bounded,Leftover,Order,Snapshot,OTHER_GAME};
    use crate::{desktop,guard,level,target,Mode,Result,BASE,OTHER_SCREEN,SKIPPED};
    use std::{cell::RefCell,sync::{atomic::Ordering,mpsc,Arc,Mutex},thread::JoinHandle,time::Instant};
    include!("session.rs");
    recovery_flow!();

    const PANEL:&str=r"DISPLAY\ABC\123&UID1";
    const DESKTOP:u8=60;
    const APP:usize=0;
    const GUARD:usize=1;
    const RESTARTED:usize=2;
    const RESTORE:[&str;4]=["enable","native","brightness","clear"];
    // The helper also outlasts the game.
    const RESCUE:[&str;5]=["enable","native","brightness","exit","clear"];

    #[derive(Clone,Copy,Debug,PartialEq)]
    enum Play{Preview,Game,Mismatch,Quit,SignOut}
    // Operation number, and whether the operation took effect first.
    type Death=(usize,bool);
    #[derive(Default)]
    struct Process{dead:bool,steps:usize,dies:Option<Death>}
    struct Pc{
        mode:Mode,desktop:Mode,unplugged:bool,disabled:bool,brightness:u8,route:u8,route_errors:u32,blocked:u32,mode_errors:u32,game:bool,play:Play,
        draft:Option<Vec<u8>>,journal:Option<Vec<u8>>,armed:bool,other_route_once:bool,panel:&'static str,dark:bool,stuck:bool,kept:Option<Vec<u8>>,
        process:[Process;3],at_death:Option<fn(&mut Pc)>,
        // Questions answered with another screen, or none, before this happens.
        gone:Option<(u32,fn(&mut Pc))>,locked:bool,
        // The desktop to return to, and the mode that Windows had saved before the session.
        base:Mode,usual:Mode,light:u8,
        // Why the app is ending, and whether the helper has taken over.
        leaving:u8,handed:bool,
        // What happens right after the named step, and when the game closes.
        meanwhile:Option<(&'static str,fn(&mut Pc))>,at_exit:Option<fn(&mut Pc)>,
        native:[u32;2],refused:Option<Mode>,
        writes:Vec<(usize,usize,&'static str)>,guard:Option<JoinHandle<Result<()>>>,
    }
    impl Pc{
        fn new(play:Play)->Self{
            Self{mode:BASE,desktop:BASE,unplugged:false,disabled:false,brightness:DESKTOP,route:1,route_errors:0,blocked:0,mode_errors:0,game:play!=Play::Preview,play,
                draft:None,journal:None,armed:false,other_route_once:false,panel:PANEL,dark:false,stuck:false,kept:None,process:Default::default(),at_death:None,gone:None,locked:false,base:BASE,usual:BASE,light:DESKTOP,leaving:0,handed:false,meanwhile:None,at_exit:None,native:[BASE[0],BASE[1]],refused:None,writes:vec![],guard:None}
        }
        fn restored(&self)->bool{self.mode==self.base && self.desktop==self.usual && !self.disabled && self.brightness==self.light}
        fn written(&self,who:usize)->Vec<&'static str>{
            self.writes.iter().filter(|w|w.0==who).map(|w|w.2).collect()
        }
        fn step_of(&self,who:usize,name:&str)->usize{
            self.writes.iter().find(|w|w.0==who && w.2==name).unwrap().1
        }
        fn end(&mut self,who:usize)->String{
            self.process[who].dead=true;
            if who==APP{if let Some(f)=self.at_death.take(){f(self)}}
            "process gone".into()
        }
    }
    type Shared=Arc<Mutex<Pc>>;
    type Pipe=(mpsc::Sender<()>,mpsc::Receiver<Order>);
    thread_local!{
        static CONTEXT:RefCell<Option<(Shared,usize)>>=const{RefCell::new(None)};
        static PIPE:RefCell<Option<Pipe>>=const{RefCell::new(None)};
    }
    fn enter(pc:&Shared,who:usize){CONTEXT.with(|c|*c.borrow_mut()=Some((pc.clone(),who)))}
    fn context()->(Shared,usize){CONTEXT.with(|c|c.borrow().clone().unwrap())}
    fn op<T>(f:impl FnOnce(&mut Pc,usize)->Result<T>)->Result<T>{
        // Destructors also run after a failed assertion. Report that, not a second panic.
        guard(!std::thread::panicking(),"test failed")?;
        let (pc,who)=context();
        let mut m=pc.lock().unwrap();
        guard(!m.process[who].dead,"process gone")?;
        let step=m.process[who].steps;
        m.process[who].steps+=1;
        let dies=m.process[who].dies;
        if dies==Some((step,false)){return Err(m.end(who))}
        let result=f(&mut m,who);
        if dies==Some((step,true)){return Err(m.end(who))}
        result
    }
    fn write(name:&'static str,f:impl FnOnce(&mut Pc)->Result<()>)->Result<()>{
        op(|m,who|{
            assert!(who==APP || m.process[APP].dead || m.handed,"{name}: raced the running app");
            assert!(who!=APP || !m.handed,"{name}: the app went on after the helper took over");
            assert!(m.route==1 || ["draft","publish","clear","put away"].contains(&name),"{name}: on another route");
            let step=m.process[who].steps-1;
            m.writes.push((who,step,name));
            f(m)?;
            if let Some((_,change))=m.meanwhile.take_if(|(step,_)|*step==name){change(m)}
            Ok(())
        })
    }

    fn log(_:impl AsRef<str>){}
    fn pause(_:u64){}
    fn check_stop()->Result<()>{Ok(())}
    fn wait_for(mut test:impl FnMut()->bool,ms:u64,_:bool)->Result<()>{
        for _ in 0..=ms/60{if test(){return Ok(())}}
        Err("Display verification timed out".into())
    }
    struct Journal;
    fn journal()->Journal{Journal}
    impl Journal{fn try_exists(&self)->Result<bool>{op(|m,_|Ok(m.journal.is_some()))}}
    fn open_journal()->Result<std::io::Cursor<Vec<u8>>>{
        op(|m,_|m.journal.clone().map(std::io::Cursor::new).ok_or("not found".into()))
    }
    fn put_away()->Result<()>{
        write("put away",|m|{
            assert!(m.mode==m.base && !m.disabled && !m.game,"record put away on a changed display");
            m.kept=Some(m.journal.take().ok_or("not found")?);
            Ok(())
        })
    }
    mod fs{
        use super::*;
        pub fn remove_file(_:Journal)->Result<()>{
            write("clear",|m|{
                assert!(m.restored() && m.journal.is_some(),"journal removed too early");
                assert!(!m.game || m.leaving==win::SIGN_OUT || !m.writes.iter().any(|w|w.2=="brightness"),"journal removed beside an open game");
                m.journal=None;
                Ok(())
            })
        }
    }
    mod win{
        use super::*;
        pub static ACTIVE:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
        pub use crate::win::{QUIT,SIGN_OUT};
        pub fn leaving()->u8{op(|m,_|Ok(m.leaving)).unwrap_or(0)}
        pub struct Lock;
        pub fn arm()->Result<Lock>{op(|m,_|{guard(!m.locked,"Another StretchPilot is using the display")?;Ok(Lock)})}
        pub fn recovery_lock()->Result<()>{
            op(|m,_|{assert!(m.process[APP].dead || m.handed,"guard raced the running app");Ok(())})
        }
        pub struct Path(u8);
        impl Path{
            pub fn same(&self,other:&Self)->bool{self.0==other.0}
            pub fn internal(&self)->bool{self.0!=3}
            pub fn native(&self)->Result<[u32;2]>{op(|m,_|Ok(m.native))}
            pub fn panel(&self)->Result<String>{op(|m,_|{
                guard(self.internal(),"No internal panel")?;
                guard(!m.disabled,"Built-in monitor unavailable")?;
                Ok(m.panel.into())
            })}
        }
        pub use crate::win::{RouteError,ONLY_LAPTOP};
        pub fn blocked()->bool{matches!(query_route(),Err(RouteError::Blocked))}
        // Route 0 is two screens, 3 is only another one and 4 is none at all.
        pub fn other_screen()->bool{
            match query_route(){Err(RouteError::Topology(reason))=>reason==ONLY_LAPTOP,Ok(path)=>!path.internal(),_=>false}
        }
        pub fn query_route()->std::result::Result<Path,RouteError>{
            let refused=op(|m,_|{let refused=m.blocked>0;m.blocked=m.blocked.saturating_sub(1);Ok(refused)});
            if refused==Ok(true){return Err(RouteError::Blocked)}
            let path=answer().map_err(RouteError::Query)?;
            match path.0{
                0=>Err(RouteError::Topology(ONLY_LAPTOP)),
                4=>Err(RouteError::Topology("Unexpected topology")),
                _=>Ok(path)
            }
        }
        // Refuses the same things as query_route, like the real one.
        pub fn route()->Result<Path>{
            query_route().map_err(|e|match e{
                RouteError::Blocked=>"blocked".into(),
                RouteError::Query(s)=>s,
                RouteError::Topology(s)=>s.into(),
            })
        }
        fn answer()->Result<Path>{
            op(|m,_|{
                if m.route_errors>0{m.route_errors-=1;return Err("Display route failed".into())}
                if std::mem::take(&mut m.other_route_once){return Ok(Path(2))}
                let now=Path(m.route);
                if matches!(now.0,0|3|4){match m.gone{
                    Some((0,then))=>{m.gone=None;then(m)}
                    Some((left,then))=>m.gone=Some((left-1,then)),
                    None=>()
                }}
                Ok(now)
            })
        }
        pub fn problem(id:&str)->Result<u32>{
            op(|m,_|{
                // A monitor that was replaced, and may have been left disabled.
                if id!=m.panel{return if m.stuck{Ok(22)}else{Err("Locate panel failed (13)".into())}}
                Ok(if m.disabled{22}else{0})
            })
        }
        pub fn game()->Result<(bool,bool)>{op(|m,_|Ok((m.game,m.game)))}
        pub fn current()->Result<Mode>{op(|m,_|Ok(m.mode))}
        pub fn toggle(id:&str,enable:bool)->Result<()>{
            assert_eq!(id,PANEL);
            write(if enable{"enable"}else{"disable"},|m|{
                assert!(m.journal.is_some() && m.armed,"panel changed without protection");
                guard(m.disabled==enable,"Panel state changed")?;
                m.disabled = !enable;
                Ok(())
            })
        }
        pub fn saved()->Result<Mode>{op(|m,_|Ok(m.desktop))}
        pub fn keep(mode:Mode,_:&Path,_:&str,_:Mode)->Result<()>{
            write("keep",|m|{
                assert_eq!(mode,m.usual);
                assert!(m.journal.is_some() && m.armed && !(m.disabled && m.mode==target()),"mode changed without protection");
                m.desktop=mode;m.mode=mode;
                Ok(())
            })
        }
        pub fn change(mode:Mode,on:Option<&Path>)->Result<()>{
            let Some(path)=on else{return op(|_,_|Ok(()))};
            let base=op(|m,_|{assert_eq!(path.0,m.route);Ok(m.base)})?;
            write(if mode==base{"native"}else{"stretch"},|m|{
                assert!(m.journal.is_some() && m.armed,"mode changed without protection");
                guard(m.refused!=Some(mode),"Windows does not offer this mode")?;
                if mode==base && m.mode_errors>0{m.mode_errors-=1;return Err("Change mode failed".into())}
                m.mode=mode;
                Ok(())
            })
        }
    }
    mod service{
        use super::*;
        pub fn brightness(_:&str)->Result<u8>{
            op(|m,_|{guard(!m.disabled && !m.dark,"No active brightness interface for this panel")?;Ok(m.brightness)})
        }
        pub fn ready(id:&str)->bool{brightness(id).is_ok()}
        pub fn set(id:&str,value:u8)->Result<()>{
            if brightness(id)?==value{return Ok(())}
            write("brightness",|m|{
                assert!(m.journal.is_some() && m.armed,"brightness changed without protection");
                m.brightness=value;
                Ok(())
            })
        }
        // Launch detection is covered by simulation.rs.
        pub struct Listener;
        impl Listener{
            pub fn start()->Result<Self>{unreachable!()}
            pub fn changed(&self)->Result<bool>{unreachable!()}
            pub fn wait(&self)->Result<()>{unreachable!()}
        }
    }
    mod monitor{
        use super::*;
        pub use crate::monitor::End;
        pub fn run(_:&Display,_:Option<&service::Listener>)->Result<End>{
            op(|m,_|{
                assert!(m.armed && m.disabled && m.mode==target() && m.brightness==level());
                // Another tool saved the stretched mode, as when the charger is unplugged.
                if m.unplugged{m.desktop=[target()[0],target()[1],if m.base[2]==60{165}else{60},32];m.mode=m.desktop;}
                match m.play{
                    Play::Mismatch=>return Ok(End::Mismatch),
                    Play::Quit=>m.leaving=win::QUIT,
                    Play::SignOut=>m.leaving=win::SIGN_OUT,
                    _=>()
                }
                guard(m.leaving==0,"Stop requested")?;
                m.game=false;
                Ok(End::Complete)
            })
        }
        // Like the real one, an error only ever comes from stop.
        pub fn wait_for_exit(_:Option<&service::Listener>,mut stop:impl FnMut()->Result<()>)->Result<()>{
            stop()?;
            op(|m,who|{
                // Restored and still protected, or left alone because no guard could start.
                let touched=m.written(APP).contains(&"brightness");
                assert!(m.restored() && (m.armed || !touched) && (m.journal.is_some() || !touched));
                m.game=false;
                let step=m.process[who].steps-1;
                m.writes.push((who,step,"exit"));
                if let Some(change)=m.at_exit.take(){change(m)}
                Ok(())
            })
        }
    }
    mod recovery{
        use super::*;
        pub use super::load;
        pub use crate::recovery::Snapshot;
        // Same order as the real save: temporary file, then an atomic rename.
        pub fn save(record:&Snapshot)->Result<()>{
            record.validate()?;
            let data=serde_json::to_vec(record).unwrap();
            write("draft",|m|{m.draft=Some(data[..data.len()/2].to_vec());Ok(())})?;
            write("draft",|m|{m.draft=Some(data);Ok(())})?;
            write("publish",|m|{m.journal=m.draft.take();Ok(())})
        }
        // The guard runs on its own thread. Dropping the sender closes its pipe.
        pub struct Watchdog(mpsc::Sender<Order>);
        impl Watchdog{
            pub fn start()->Result<Self>{
                let mut spawned=false;
                let started=op(|_,_|{spawned=true;Ok(())});
                if !spawned{return Err(started.unwrap_err())}
                let (pc,_)=context();
                let (pipe,input)=mpsc::channel();
                let (ready,armed)=mpsc::channel();
                let shared=pc.clone();
                let thread=std::thread::spawn(move||{
                    enter(&shared,GUARD);
                    PIPE.with(|p|*p.borrow_mut()=Some((ready,input)));
                    child()
                });
                pc.lock().unwrap().guard=Some(thread);
                started?;
                armed.recv().map_err(|_|"Recovery guard failed. No changes made")?;
                op(|_,_|Ok(()))?;
                Ok(Self(pipe))
            }
            pub fn done(self){if op(|_,_|Ok(())).is_ok(){let _=self.0.send(Order::Done);}}
            pub fn hand_over(self){if op(|m,_|{
                m.handed=true;
                if let Some((_,change))=m.meanwhile.take_if(|(step,_)|*step=="hand over"){change(m)}
                Ok(())
            }).is_ok(){let _=self.0.send(Order::Wait);}}
        }
    }
    fn orders()->Result<Order>{
        let (ready,input)=PIPE.with(|p|p.borrow_mut().take()).unwrap();
        op(|m,_|{
            guard(!m.process[APP].dead,"broken pipe")?;
            m.armed=true;
            Ok(())
        })?;
        let _=ready.send(());
        drop(ready);
        Ok(input.recv().unwrap_or(Order::Lost))
    }

    struct Outcome{pc:Shared,app:Result<()>,guard:Option<Result<()>>}
    fn run(play:Play,setup:impl FnOnce(&mut Pc))->Outcome{
        let mut m=Pc::new(play);
        setup(&mut m);
        let pc=Arc::new(Mutex::new(m));
        enter(&pc,APP);
        // Detection was started on the usual desktop, whatever the launch finds.
        crate::select_desktop(BASE).unwrap();
        let app=if play==Play::Preview{execute(false)}else{session(Some(&service::Listener),BASE,&mut {BASE}).and_then(|failed|failed.map_or(Ok(()),Err))};
        let thread=pc.lock().unwrap().guard.take();
        // A failed assertion inside the guard surfaces here.
        let guard=thread.map(|t|t.join().unwrap());
        Outcome{pc,app,guard}
    }
    fn deaths(steps:usize)->impl Iterator<Item=Death>{(0..steps).flat_map(|n|[(n,false),(n,true)])}
    fn recover_after_restart(pc:&Shared)->Result<()>{
        {
            let mut m=pc.lock().unwrap();
            m.game=false;
            m.process[RESTARTED]=Process::default();
        }
        enter(pc,RESTARTED);
        guard(manual()?.is_none(),"record not usable")
    }
    fn assert_clean(pc:&Shared,case:&str){
        let m=pc.lock().unwrap();
        assert!(m.restored(),"{case}: {:?} disabled {} brightness {}",m.mode,m.disabled,m.brightness);
        assert!(m.journal.is_none(),"{case}: journal retained");
    }

    #[test] fn normal_sessions_leave_the_guard_idle(){
        for play in [Play::Preview,Play::Game,Play::Mismatch]{
            let end=run(play,|_|());
            assert_eq!((end.app,end.guard),(Ok(()),Some(Ok(()))));
            assert_clean(&end.pc,"normal");
            let m=end.pc.lock().unwrap();
            assert!(m.written(GUARD).is_empty());
            let mut steps=m.written(APP);
            // Only a mismatch leaves the game open. The record then goes last.
            if play==Play::Mismatch{assert_eq!(steps.remove(9),"exit");}
            assert_eq!(steps,["draft","draft","publish","brightness","disable","stretch","enable","native","brightness","clear"]);
        }
    }
    #[test] fn app_death_at_every_step_restores_the_display(){
        for (play,unplugged) in [(Play::Preview,false),(Play::Game,false),(Play::Mismatch,false),(Play::Quit,false),(Play::SignOut,false),
            (Play::Game,true),(Play::Mismatch,true),(Play::Quit,true),(Play::SignOut,true)]{
            let steps=run(play,|m|m.unplugged=unplugged).pc.lock().unwrap().process[APP].steps;
            let (mut full,mut pending)=(0,0);
            for death in deaths(steps){
                let case=format!("{play:?} {unplugged} {death:?}");
                let end=run(play,|m|{m.unplugged=unplugged;m.process[APP].dies=Some(death);});
                let (retained,armed)={
                    let m=end.pc.lock().unwrap();
                    assert!(m.process[APP].dead,"{case}");
                    // No user action is needed for the display itself.
                    assert!(m.restored(),"{case}: display left changed");
                    if m.written(GUARD)==RESCUE{full+=1}
                    (m.journal.is_some(),m.armed)
                };
                if retained{
                    // Only possible before the guard armed, so nothing had changed.
                    assert!(!armed,"{case}: guard left the journal, {:?}",end.guard);
                    pending+=1;
                    recover_after_restart(&end.pc).unwrap();
                }else if armed{
                    assert_eq!(end.guard,Some(Ok(())),"{case}");
                }
                assert_clean(&end.pc,&case);
            }
            assert!(full>=5 && pending>=2,"{play:?}: {full} full restores, {pending} pending");
        }
    }
    const BATTERY:Mode=[2560,1600,60,32];
    fn on_battery(m:&mut Pc){(m.mode,m.desktop,m.base,m.usual)=(BATTERY,BATTERY,BATTERY,BATTERY);}
    #[test] fn the_record_of_a_battery_session_names_the_battery_desktop(){
        for play in [Play::Game,Play::Mismatch]{
            let end=run(play,|m|{on_battery(m);m.meanwhile=Some(("publish",|m|{
                let record=Snapshot::decode(&m.journal.as_ref().unwrap()[..]).unwrap();
                assert_eq!((record.mode,record.session),(BATTERY,Some([[2320,1600,60,32],BATTERY])));
            }));});
            assert_eq!((end.app,end.guard),(Ok(()),Some(Ok(()))));
            assert_clean(&end.pc,"battery");
            assert!(end.pc.lock().unwrap().written(APP).contains(&"stretch"));
        }
    }
    #[test] fn app_death_at_every_step_restores_the_battery_desktop(){
        for play in [Play::Game,Play::Mismatch,Play::Quit,Play::SignOut]{
            for unplugged in [false,true]{
                let setup=|m:&mut Pc|{on_battery(m);m.unplugged=unplugged;};
                let steps=run(play,setup).pc.lock().unwrap().process[APP].steps;
                let mut full=0;
                for death in deaths(steps){
                    let case=format!("{play:?} {unplugged} {death:?}");
                    let end=run(play,|m|{setup(m);m.process[APP].dies=Some(death);});
                    let retained={
                        let m=end.pc.lock().unwrap();
                        assert!(m.restored(),"{case}: display left changed");
                        if m.written(GUARD)==RESCUE{full+=1}
                        assert!(m.journal.is_none() || !m.armed,"{case}: guard left the journal");
                        m.journal.is_some()
                    };
                    if retained{recover_after_restart(&end.pc).unwrap();}
                    assert_clean(&end.pc,&case);
                }
                assert!(full>=5,"{play:?}: {full}");
            }
        }
    }
    #[test] fn recovery_by_hand_returns_to_the_recorded_rate(){
        // App and helper are gone. The PC was restarted or not, and is on the charger by now.
        let app=(run(Play::Game,on_battery).pc.lock().unwrap().step_of(APP,"stretch"),true);
        let guard=(run(Play::Game,|m|{on_battery(m);m.process[APP].dies=Some(app);}).pc.lock().unwrap().step_of(GUARD,"enable"),false);
        for restarted in [false,true]{
            let end=run(Play::Game,|m|{on_battery(m);m.process[APP].dies=Some(app);m.process[GUARD].dies=Some(guard);});
            {
                let mut m=end.pc.lock().unwrap();
                assert!(m.journal.is_some() && m.disabled && m.brightness==level());
                if restarted{(m.mode,m.disabled)=(BASE,false);}
                (m.desktop,m.usual)=(BASE,BASE);
            }
            recover_after_restart(&end.pc).unwrap();
            // The mode that the tool has saved since is not the stretch, so it stays.
            assert_clean(&end.pc,"by hand");
            let m=end.pc.lock().unwrap();
            assert!(m.mode==BATTERY && m.desktop==BASE && !m.written(RESTARTED).contains(&"keep"));
        }
    }
    #[test] fn after_quit_the_helper_outlasts_the_game(){
        let stretch:fn(&mut Pc)=|m|{m.desktop=[target()[0],target()[1],60,32];m.mode=m.desktop;};
        for (late,steps) in [(None,vec!["exit","clear"]),(Some(stretch),vec!["exit","keep","clear"])]{
            let end=run(Play::Quit,|m|m.at_exit=late);
            assert_eq!((end.app,end.guard),(Err(HANDED.into()),Some(Ok(()))));
            assert_clean(&end.pc,"quit");
            // It does not restore again, and it touches nothing before the game has closed.
            assert_eq!(end.pc.lock().unwrap().written(GUARD),steps);
        }
        // What the user sets after quitting stays.
        let end=run(Play::Quit,|m|m.meanwhile=Some(("hand over",|m|(m.brightness,m.light)=(30,30))));
        assert_eq!(end.guard,Some(Ok(())));
        assert_eq!(end.pc.lock().unwrap().written(GUARD),["exit","clear"]);
        // The helper can end as well, and the record is still there or no longer needed.
        let count=run(Play::Quit,|m|m.at_exit=Some(stretch)).pc.lock().unwrap().process[GUARD].steps;
        for death in deaths(count){
            let end=run(Play::Quit,|m|{m.at_exit=Some(stretch);m.process[GUARD].dies=Some(death);});
            // Without a helper the launch is left alone, and the stretch saved later is not ours.
            if !end.pc.lock().unwrap().written(APP).contains(&"disable"){continue}
            if end.pc.lock().unwrap().journal.is_some(){recover_after_restart(&end.pc).unwrap();}
            assert_clean(&end.pc,&format!("{death:?}"));
        }
    }
    #[test] fn after_a_crash_the_helper_outlasts_the_game(){
        let step=death_after("stretch");
        let end=run(Play::Game,|m|{
            m.process[APP].dies=Some(step);
            m.at_exit=Some(|m|{m.desktop=[target()[0],target()[1],60,32];m.mode=m.desktop;});
        });
        assert_eq!(end.guard,Some(Ok(())));
        assert_clean(&end.pc,"crash");
        assert_eq!(end.pc.lock().unwrap().written(GUARD),["enable","native","brightness","exit","keep","clear"]);
    }
    #[test] fn signing_out_disarms_the_helper_beside_the_open_game(){
        let end=run(Play::SignOut,|_|());
        assert_eq!((end.app,end.guard),(Err("Stop requested".into()),Some(Ok(()))));
        assert_clean(&end.pc,"sign out");
        let m=end.pc.lock().unwrap();
        assert!(m.game && m.written(GUARD).is_empty());
    }
    fn of_another_session(m:&mut Pc){m.journal=Some(serde_json::to_vec(&Snapshot::new(PANEL.into(),35)).unwrap());}
    #[test] fn the_record_of_another_session_is_never_removed(){
        // While the helper waits, and while the app waits or has just restored.
        for (play,step) in [(Play::Quit,None),(Play::Mismatch,None),(Play::Game,Some("native"))]{
            let end=run(play,|m|match step{
                None=>m.at_exit=Some(of_another_session),
                Some(step)=>m.meanwhile=Some((step,of_another_session)),
            });
            let result=if play==Play::Quit{end.guard.unwrap()}else{end.app};
            assert!(result.unwrap_err().starts_with("RECOVERY PENDING: Recovery record changed"),"{play:?}");
            let m=end.pc.lock().unwrap();
            assert!(m.restored() && Snapshot::decode(&m.journal.as_ref().unwrap()[..]).unwrap().brightness==Some(35),"{play:?}");
        }
        // Replaced between the restoration by the app and the message to the helper.
        let end=run(Play::Quit,|m|m.meanwhile=Some(("brightness",|m|m.meanwhile=Some(("brightness",of_another_session)))));
        assert_eq!(end.guard,Some(Err("Recovery record changed".into())));
        assert!(end.pc.lock().unwrap().written(GUARD).is_empty());
    }
    #[test] fn guard_death_leaves_a_recoverable_journal(){
        let clean=run(Play::Game,|_|());
        let points:Vec<_>=clean.pc.lock().unwrap().writes.iter().map(|w|w.1).collect();
        let mut recovered=0;
        for app in points.into_iter().flat_map(|n|[(n,false),(n,true)]){
            let steps=run(Play::Game,|m|m.process[APP].dies=Some(app)).pc.lock().unwrap().process[GUARD].steps;
            for death in deaths(steps){
                for reboot in [false,true]{
                    let case=format!("app {app:?}, guard {death:?}, reboot {reboot}");
                    let end=run(Play::Game,|m|{
                        m.process[APP].dies=Some(app);
                        m.process[GUARD].dies=Some(death);
                    });
                    let retained={
                        let mut m=end.pc.lock().unwrap();
                        // Neither the panel disable nor the mode survives a restart.
                        if reboot{m.disabled=false;m.mode=BASE;}
                        m.journal.is_some()
                    };
                    if retained{
                        recover_after_restart(&end.pc).unwrap_or_else(|e|panic!("{case}: {e}"));
                        recovered+=1;
                    }
                    assert_clean(&end.pc,&case);
                }
            }
        }
        assert!(recovered>100,"{recovered}");
    }
    #[test] fn guard_death_before_or_during_play_does_not_stop_the_app_restoring(){
        for play in [Play::Preview,Play::Game,Play::Mismatch]{
            let steps=run(play,|_|()).pc.lock().unwrap().process[GUARD].steps;
            for death in deaths(steps){
                let end=run(play,|m|m.process[GUARD].dies=Some(death));
                assert_clean(&end.pc,&format!("{play:?} {death:?}"));
                let m=end.pc.lock().unwrap();
                if m.written(APP).contains(&"disable"){assert!(m.armed && end.app.is_ok());continue}
                // Without an armed guard the display must not be touched at all.
                assert_eq!(m.written(APP)[..4],["draft","draft","publish","clear"]);
                assert!(m.written(APP)[4..].iter().all(|step|*step=="exit"));
                assert_eq!(end.app.is_err(),play==Play::Preview);
            }
        }
    }
    #[test] fn guard_stands_down_when_a_live_app_cannot_restore(){
        // The app reports the pending journal. The guard must not race it.
        let end=run(Play::Game,|m|m.mode_errors=3);
        assert!(end.app.unwrap_err().starts_with("RECOVERY PENDING"));
        assert_eq!(end.guard,Some(Ok(())));
        {
            let mut m=end.pc.lock().unwrap();
            assert!(m.written(GUARD).is_empty() && m.journal.is_some() && m.mode==target());
            m.process[APP].dead=true;
        }
        recover_after_restart(&end.pc).unwrap();
        assert_clean(&end.pc,"retry after failure");
    }
    // The app and the guard both die while the picture is stretched.
    fn stranded()->Shared{
        let clean=run(Play::Game,|_|()).pc;
        let app=(clean.lock().unwrap().step_of(APP,"stretch"),true);
        let end=run(Play::Game,|m|m.process[APP].dies=Some(app)).pc;
        let guard=(end.lock().unwrap().step_of(GUARD,"enable"),false);
        let end=run(Play::Game,|m|{m.process[APP].dies=Some(app);m.process[GUARD].dies=Some(guard);}).pc;
        {
            let m=end.lock().unwrap();
            assert!(m.disabled && m.mode==target() && m.brightness==level() && m.journal.is_some());
        }
        end
    }
    #[test] fn manual_recovery_can_be_interrupted_and_repeated(){
        let pc=stranded();
        recover_after_restart(&pc).unwrap();
        let steps=pc.lock().unwrap().process[RESTARTED].steps;
        for death in deaths(steps){
            let pc=stranded();
            {
                let mut m=pc.lock().unwrap();
                m.game=false;
                m.process[RESTARTED].dies=Some(death);
            }
            enter(&pc,RESTARTED);
            let _=manual();
            if pc.lock().unwrap().journal.is_some(){recover_after_restart(&pc).unwrap();}
            assert_clean(&pc,&format!("{death:?}"));
        }
    }
    #[test] fn manual_recovery_waits_for_the_game_to_close(){
        let pc=stranded();
        enter(&pc,RESTARTED);
        assert!(manual().err().unwrap().starts_with("Close VALORANT"));
        // Also while the helper that waits for the same thing holds the lock.
        pc.lock().unwrap().locked=true;
        assert!(manual().err().unwrap().starts_with("Close VALORANT"));
        let m=pc.lock().unwrap();
        assert!(m.journal.is_some() && m.written(RESTARTED).is_empty());
    }
    #[test] fn manual_recovery_keeps_the_record_if_the_game_opens_meanwhile(){
        let pc=stranded();
        {let mut m=pc.lock().unwrap();m.game=false;m.meanwhile=Some(("native",|m|m.game=true));}
        enter(&pc,RESTARTED);
        assert!(manual().err().unwrap().starts_with("Close VALORANT"));
        assert!(pc.lock().unwrap().journal.is_some() && pc.lock().unwrap().restored());
        recover_after_restart(&pc).unwrap();
        assert_clean(&pc,"closed again");
    }
    fn death_after(name:&str)->Death{
        (run(Play::Game,|_|()).pc.lock().unwrap().step_of(APP,name),true)
    }
    #[test] fn guard_puts_back_the_mode_that_was_saved_before(){
        // Windows had another refresh rate saved than the one in use, and then another
        // tool saved the stretch.
        let setup=|m:&mut Pc|{(m.usual,m.desktop,m.unplugged)=([2560,1600,60,32],[2560,1600,60,32],true);};
        let clean=run(Play::Game,setup);
        assert_clean(&clean.pc,"app");
        let step=clean.pc.lock().unwrap().step_of(APP,"enable");
        for before in [false,true]{
            let end=run(Play::Game,|m|{setup(m);m.process[APP].dies=Some((step,before));});
            assert_eq!(end.guard,Some(Ok(())));
            assert_clean(&end.pc,"guard");
            assert!(end.pc.lock().unwrap().written(GUARD).contains(&"keep"));
        }
    }
    #[test] fn the_guard_only_starts_on_the_recorded_display(){
        let changes:[fn(&mut Pc);5]=[|m|m.mode=target(),|m|m.desktop=[1920,1080,165,32],|m|m.panel=OTHER,|m|m.disabled=true,|m|m.route=3];
        for (i,change) in changes.into_iter().enumerate(){
            let mut m=Pc::new(Play::Game);
            m.journal=Some(serde_json::to_vec(&Snapshot::capture(PANEL.into(),Some(DESKTOP),BASE)).unwrap());
            change(&mut m);
            let pc=Arc::new(Mutex::new(m));
            enter(&pc,GUARD);
            // There is no app to report to, so getting that far fails the test.
            assert!(child().is_err(),"{i}");
            let m=pc.lock().unwrap();
            assert!(!m.armed && m.written(GUARD).is_empty() && m.journal.is_some(),"{i}");
        }
    }
    #[test] fn guard_survives_brief_route_errors(){
        // The panel re-enumerates after a disable or enable, as apply() allows for.
        for name in ["disable","stretch","enable"]{
            for errors in [1,2,10]{
                let death=death_after(name);
                let end=run(Play::Game,|m|{
                    m.process[APP].dies=Some(death);
                    m.at_death=Some(match errors{1=>|m|m.route_errors=1,2=>|m|m.route_errors=2,_=>|m|m.route_errors=10});
                });
                assert_eq!(end.guard,Some(Ok(())),"{name}, {errors} errors");
                assert_clean(&end.pc,name);
            }
        }
    }
    #[test] fn guard_waits_while_windows_refuses_queries(){
        // The app dies while the PC is locked. Far longer than every timeout.
        for name in ["disable","stretch","enable"]{
            let end=run(Play::Game,|m|{
                m.process[APP].dies=Some(death_after(name));
                m.at_death=Some(|m|m.blocked=5000);
            });
            assert_eq!(end.guard,Some(Ok(())),"{name}");
            assert_clean(&end.pc,name);
        }
        // A changed route is still refused once Windows answers.
        let end=run(Play::Game,|m|{
            m.process[APP].dies=Some(death_after("stretch"));
            m.at_death=Some(|m|{m.blocked=50;m.route=2;});
        });
        assert!(end.guard.unwrap().unwrap_err().starts_with("Route changed"));
        assert!(end.pc.lock().unwrap().journal.is_some());
    }
    const SCREENS:[fn(&mut Pc);2]=[|m|m.route=0,|m|m.route=3];
    #[test] fn guard_waits_until_another_screen_is_gone(){
        // A minute is 120 questions. The app waits without a limit, so the guard has to.
        for name in ["brightness","disable","stretch","enable"]{
            for plug in SCREENS{
                for left in [0,50,119,120,5000]{
                    let end=run(Play::Game,|m|{
                        m.process[APP].dies=Some(death_after(name));
                        m.at_death=Some(plug);
                        m.gone=Some((left,|m|m.route=1));
                    });
                    assert_eq!(end.guard,Some(Ok(())),"{name} {left}");
                    assert_clean(&end.pc,name);
                }
            }
        }
    }
    #[test] fn waiting_for_another_screen_accepts_nothing_new(){
        type Case=(&'static str,fn(&mut Pc));
        let cases:[Case;4]=[
            ("Route changed",|m|m.route=2),
            ("Route unavailable",|m|m.route=4),
            ("Route unavailable",|m|m.route_errors=1000),
            ("Recovery record changed",|m|{m.route=1;m.journal=Some(serde_json::to_vec(&Snapshot::new(PANEL.into(),35)).unwrap());}),
        ];
        for (reason,then) in cases{
            for plug in SCREENS{
                let end=run(Play::Game,|m|{
                    m.process[APP].dies=Some(death_after("stretch"));
                    m.at_death=Some(plug);
                    m.gone=Some((500,then));
                });
                let error=end.guard.unwrap().unwrap_err();
                assert!(error.starts_with(reason),"{reason}: {error}");
                let m=end.pc.lock().unwrap();
                assert!(m.written(GUARD).is_empty() && m.journal.is_some(),"{reason}");
            }
        }
    }
    #[test] fn guard_allows_a_moment_without_any_screen(){
        for name in ["disable","stretch","enable"]{
            for left in [0,1,30]{
                let end=run(Play::Game,|m|{
                    m.process[APP].dies=Some(death_after(name));
                    m.at_death=Some(|m|m.route=4);
                    m.gone=Some((left,|m|m.route=1));
                });
                assert_eq!(end.guard,Some(Ok(())),"{name} {left}");
                assert_clean(&end.pc,name);
            }
        }
    }
    #[test] fn guard_times_out_without_a_route(){
        let gone:[fn(&mut Pc);2]=[|m|m.route_errors=1000,|m|m.route=4];
        for gone in gone{
            let death=death_after("stretch");
            let end=run(Play::Game,|m|{
                m.process[APP].dies=Some(death);
                m.at_death=Some(gone);
            });
            assert!(end.guard.unwrap().unwrap_err().starts_with("Route unavailable"));
            let m=end.pc.lock().unwrap();
            assert!(m.written(GUARD).is_empty() && m.journal.is_some());
        }
    }
    #[test] fn guard_stops_on_first_confirmed_route_change(){
        let death=death_after("stretch");
        let end=run(Play::Game,|m|{
            m.process[APP].dies=Some(death);
            m.at_death=Some(|m|m.other_route_once=true);
        });
        assert!(end.guard.unwrap().unwrap_err().starts_with("Route changed"));
        let m=end.pc.lock().unwrap();
        assert!(m.written(GUARD).is_empty() && m.journal.is_some());
    }
    #[test] fn guard_refuses_a_changed_route(){
        let death=death_after("stretch");
        let end=run(Play::Game,|m|{m.process[APP].dies=Some(death);m.at_death=Some(|m|m.route=2);});
        assert!(end.guard.unwrap().unwrap_err().starts_with("Route changed"));
        {
            let mut m=end.pc.lock().unwrap();
            assert!(m.written(GUARD).is_empty() && m.journal.is_some());
            m.route=1;
        }
        recover_after_restart(&end.pc).unwrap();
        assert_clean(&end.pc,"route returned");
    }
    #[test] fn guard_leaves_another_sessions_record_alone(){
        let death=death_after("stretch");
        let end=run(Play::Game,|m|{
            m.process[APP].dies=Some(death);
            m.at_death=Some(|m|{
                let mut other=Snapshot::new(PANEL.into(),DESKTOP);
                other.pid=other.pid.wrapping_add(1).max(1);
                m.journal=Some(serde_json::to_vec(&other).unwrap());
            });
        });
        assert_eq!(end.guard,Some(Err("Recovery record changed".into())));
        let m=end.pc.lock().unwrap();
        assert!(m.written(GUARD).is_empty() && m.journal.is_some());
    }
    // A record is left, Windows was restarted, and something else may be wrong.
    fn restarted(change:impl FnOnce(&mut Pc))->Shared{
        let pc=stranded();
        {
            let mut m=pc.lock().unwrap();
            (m.disabled,m.mode,m.game)=(false,BASE,false);
            change(&mut m);
        }
        enter(&pc,RESTARTED);
        pc
    }
    const OTHER:&str=r"DISPLAY\ABC\999&UID2";
    fn damage(m:&mut Pc){m.journal.as_mut().unwrap().truncate(40);}
    fn from_stable(m:&mut Pc,brightness:&str){
        m.journal=Some(format!("\u{feff}{{\"version\":51,\"monitorId\":\"DISPLAY\\\\ABC\\\\123&UID1\",\"brightness\":{brightness},\"createdUtc\":\"2027\",\"mode\":[2560,1600,165,32],\"disableMonitor\":true}}").into_bytes());
    }
    #[test] fn a_session_left_by_1_3_0_is_restored(){
        let pc=restarted(|m|from_stable(m,"60"));
        assert!(manual().unwrap().is_none());
        assert_clean(&pc,"after a restart");
        let pc=stranded();
        from_stable(&mut pc.lock().unwrap(),"60");
        recover_after_restart(&pc).unwrap();
        assert_clean(&pc,"still stretched");
        assert_eq!(pc.lock().unwrap().written(RESTARTED),RESTORE);
        // With brightness off in 1.3.0 it never changed, and is not needed now.
        let pc=stranded();
        {let mut m=pc.lock().unwrap();from_stable(&mut m,"null");m.brightness=DESKTOP;m.dark=true;}
        recover_after_restart(&pc).unwrap();
        assert_clean(&pc,"brightness off");
    }
    // Another laptop with a record of 1.3.0. The size that its screen prefers is that of the saved mode.
    fn other_laptop(mode:Mode,brightness:&str,saved:Mode,change:fn(&mut Pc))->Shared{
        crate::select_desktop(BASE).unwrap();
        let pc=restarted(|m|{
            from_stable(m,brightness);
            let text=String::from_utf8(m.journal.take().unwrap()).unwrap();
            m.journal=Some(text.replace("[2560,1600,165,32]",&format!("{mode:?}")).into_bytes());
            (m.base,m.usual,m.desktop,m.light)=(mode,saved,saved,brightness.parse().unwrap());
            m.native=[saved[0],saved[1]];
            // As 1.3.0 left it: stretched, with the monitor entry disabled and another brightness.
            (m.mode,m.disabled,m.brightness)=([1280,960,mode[2],32],true,90);
            change(m);
        });
        // The dashboard does not read the desktop while a record is pending.
        crate::select_desktop(BASE).unwrap();
        pc
    }
    const FULL_HD:Mode=[1920,1080,144,32];
    #[test] fn a_record_of_1_3_0_is_recovered_on_any_laptop(){
        for (mode,brightness,saved) in [
            (FULL_HD,45,FULL_HD),([1920,1080,60,32],45,FULL_HD),([1366,768,60,32],0,[1366,768,60,32]),
            ([2880,1800,120,32],100,[2880,1800,120,32]),([2256,1504,59,32],30,[2256,1504,59,32]),
        ]{
            let pc=other_laptop(mode,&brightness.to_string(),saved,|_|());
            assert!(manual().unwrap().is_none(),"{mode:?}");
            let m=pc.lock().unwrap();
            assert_eq!((m.mode,m.desktop,m.disabled,m.brightness),(mode,saved,false,brightness));
            assert!(m.journal.is_none() && !m.written(RESTARTED).contains(&"keep"));
        }
    }
    #[test] fn a_record_that_may_hold_a_stretch_changes_nothing(){
        let small=[1440,1080,144,32];
        // Only the width, only the height.
        for (mode,saved) in [(small,FULL_HD),([1920,1080,144,32],[1920,1200,144,32])]{
            let pc=other_laptop(mode,"45",saved,|_|());
            assert!(manual().err().unwrap().starts_with("The saved session may hold the game resolution"));
            let m=pc.lock().unwrap();
            assert!(m.journal.is_some() && m.written(RESTARTED).is_empty());
        }
        // Back at the real desktop it does not block the app for good.
        let pc=other_laptop(small,"45",FULL_HD,|m|(m.mode,m.base,m.disabled)=(FULL_HD,FULL_HD,false));
        set_aside(&manual().unwrap().unwrap()).unwrap();
        assert!(pc.lock().unwrap().kept.is_some());
    }
    #[test] fn a_record_of_1_3_0_stays_while_windows_has_another_size_saved(){
        // Another tool saved the stretch during that game.
        for (mode,saved) in [(BASE,[2320,1600,60,32]),(FULL_HD,[1440,1080,60,32])]{
            let pc=other_laptop(mode,"60",saved,|_|());
            assert!(manual().err().unwrap().contains("another desktop resolution saved"),"{mode:?}");
            {
                let mut m=pc.lock().unwrap();
                assert!(m.mode==mode && !m.disabled && m.journal.is_some() && m.kept.is_none());
                // The user does what the message says.
                (m.desktop,m.usual)=(mode,mode);
            }
            recover_after_restart(&pc).unwrap();
            assert!(pc.lock().unwrap().journal.is_none());
        }
    }
    #[test] fn a_record_of_1_3_0_for_another_panel_or_mode_is_kept(){
        let pc=other_laptop(FULL_HD,"45",FULL_HD,|m|(m.panel,m.disabled)=(OTHER,false));
        assert!(manual().is_err());
        {let m=pc.lock().unwrap();assert!(m.journal.is_some() && m.written(RESTARTED).is_empty());}
        // Windows lists its modes only once the monitor entry is enabled.
        let pc=other_laptop(FULL_HD,"45",FULL_HD,|m|m.refused=Some(FULL_HD));
        assert!(manual().err().unwrap().contains("does not offer"));
        let m=pc.lock().unwrap();
        assert!(!m.disabled && m.journal.is_some() && m.brightness==90);
    }
    fn for_another_game(m:&mut Pc){
        m.journal=Some(br#"{"version":60,"monitorId":"DISPLAY\\ABC\\123&UID1","game":"cs2","brightness":null,"mode":[1920,1080,144,32],"disableMonitor":false}"#.to_vec());
    }
    #[test] fn an_unreadable_record_does_not_block_another_laptop_for_good(){
        for (record,reason) in [(damage as fn(&mut Pc),"Saved session unreadable. Set Windows to its recommended resolution first"),(for_another_game,OTHER_GAME)]{
            let low=[1920,1080,60,32];
            // On battery the rate may differ from the one that the screen prefers.
            for mode in [FULL_HD,low]{
                let pc=other_laptop(FULL_HD,"45",FULL_HD,|m|m.disabled=false);
                {let mut m=pc.lock().unwrap();record(&mut m);(m.mode,m.base)=(mode,mode);}
                set_aside(&manual().unwrap().expect("normal display")).unwrap();
                let m=pc.lock().unwrap();
                assert!(m.kept.is_some() && m.written(RESTARTED)==["put away"]);
            }
            // Still stretched, or stretched and saved, where only the screen itself tells.
            for saved in [FULL_HD,[1440,1080,144,32]]{
                let pc=other_laptop(FULL_HD,"45",saved,|m|m.disabled=false);
                {let mut m=pc.lock().unwrap();record(&mut m);(m.mode,m.native)=([1440,1080,144,32],[1920,1080]);}
                assert_eq!(manual().err().unwrap(),reason);
                let m=pc.lock().unwrap();
                assert!(m.journal.is_some() && m.kept.is_none() && m.written(RESTARTED).is_empty());
            }
        }
    }
    #[test] fn an_unusable_record_does_not_block_a_normal_display_for_good(){
        for (name,change,brightness) in [
            ("damaged",damage as fn(&mut Pc),None),
            ("monitor replaced",|m:&mut Pc|m.panel=OTHER,Some(DESKTOP)),
            ("brightness silent",|m:&mut Pc|m.dark=true,Some(DESKTOP)),
        ]{
            let pc=restarted(change);
            let before=pc.lock().unwrap().journal.clone();
            let left=manual().unwrap().expect(name);
            assert_eq!(left.brightness,brightness,"{name}");
            {
                // Nothing happens to the record until the user has agreed.
                let m=pc.lock().unwrap();
                assert!(m.journal==before && m.kept.is_none() && m.written(RESTARTED).is_empty(),"{name}");
            }
            set_aside(&left).unwrap();
            let m=pc.lock().unwrap();
            assert!(m.journal.is_none() && m.kept==before,"{name}");
            assert_eq!(m.written(RESTARTED),["put away"],"{name}");
        }
    }
    #[test] fn another_screen_is_refused_at_once_and_then_recovered(){
        for route in [0,3]{
            // The guard of that session may still be waiting for the same thing.
            let pc=restarted(|m|{m.mode=target();m.disabled=true;m.route=route;m.locked=true;});
            let before=pc.lock().unwrap().journal.clone();
            assert_eq!(manual().err(),Some(win::ONLY_LAPTOP.into()),"{route}");
            {
                let mut m=pc.lock().unwrap();
                assert!(m.journal==before && m.written(RESTARTED).is_empty(),"{route}");
                (m.route,m.locked)=(1,false);
            }
            assert!(manual().unwrap().is_none(),"{route}");
            assert!(pc.lock().unwrap().restored(),"{route}");
        }
    }
    #[test] fn recovery_never_takes_another_screen_as_the_original(){
        // Connected right after manual() looked for one.
        let pc=restarted(|m|(m.mode,m.disabled,m.route)=(target(),true,3));
        assert_eq!(recover(&load().unwrap(),None),Err(win::ONLY_LAPTOP.into()));
        assert!(pc.lock().unwrap().written(RESTARTED).is_empty());
    }
    // Everything that means the display may still need the record, or cannot be judged.
    const UNSURE:[(&str,fn(&mut Pc));9]=[
        ("monitor disabled",|m|m.disabled=true),
        ("stretched",|m|m.mode=target()),
        ("stretch saved",|m|m.desktop=[target()[0],target()[1],60,32]),
        ("game running",|m|m.game=true),
        ("second screen",|m|m.route=0),
        ("only another screen",|m|m.route=3),
        ("no route",|m|m.route_errors=1000),
        ("locked",|m|m.blocked=1000),
        ("saved monitor disabled",|m|{m.panel=OTHER;m.stuck=true;}),
    ];
    #[test] fn a_record_is_only_given_up_on_a_verified_display(){
        for (name,unsure) in UNSURE{
            // An unreadable record cannot name the monitor it disabled.
            if name=="saved monitor disabled"{continue}
            let pc=restarted(|m|{damage(m);unsure(m);});
            let reason=manual().err().expect(name);
            let expected=match name{"game running"=>"Close VALORANT","second screen"|"only another screen"=>win::ONLY_LAPTOP,_=>"Saved session unreadable. "};
            assert!(reason.starts_with(expected),"{name}: {reason}");
            let m=pc.lock().unwrap();
            assert!(m.journal.is_some() && m.kept.is_none() && m.written(RESTARTED).is_empty(),"{name}");
        }
        for stretched in [false,true]{
            let pc=restarted(|m|{m.panel=OTHER;if stretched{m.mode=target()}else{m.stuck=true}});
            assert!(manual().err().unwrap().starts_with("RECOVERY PENDING"));
            let m=pc.lock().unwrap();
            assert!(m.journal.is_some() && m.kept.is_none(),"stretched {stretched}");
        }
    }
    #[test] fn agreeing_late_checks_everything_again(){
        for (name,unsure) in UNSURE.into_iter().chain([
            ("another session",(|m|m.journal=Some(serde_json::to_vec(&Snapshot::new(PANEL.into(),35)).unwrap())) as fn(&mut Pc)),
            ("already recovered",|m|m.journal=None),
        ]){
            let pc=restarted(|m|m.dark=true);
            let left=manual().unwrap().unwrap();
            unsure(&mut pc.lock().unwrap());
            let before=pc.lock().unwrap().journal.clone();
            assert!(set_aside(&left).is_err(),"{name}");
            let m=pc.lock().unwrap();
            assert!(m.journal==before && m.kept.is_none() && m.written(RESTARTED).is_empty(),"{name}");
        }
    }
    #[test] fn giving_up_a_record_can_be_interrupted_without_losing_it(){
        let finish=||manual().and_then(|left|set_aside(&left.ok_or("restored")?));
        let pc=restarted(damage);
        finish().unwrap();
        let (steps,record)={let m=pc.lock().unwrap();(m.process[RESTARTED].steps,m.kept.clone())};
        for death in deaths(steps){
            let pc=restarted(|m|{damage(m);m.process[RESTARTED].dies=Some(death);});
            let _=finish();
            let mut m=pc.lock().unwrap();
            assert!(m.process[RESTARTED].dead,"{death:?}");
            let kept=m.kept.take();
            assert!(m.journal.take().xor(kept)==record,"{death:?}");
        }
    }
}
