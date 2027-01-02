//! Experimental AMD scaled modes. Only an existing binary table on the active
//! adapter may change. No driver restart, timing calculation or GPU switching.
use crate::{guard, journal, modes, root, win, Mode, Result};
use serde::{Deserialize, Serialize};
use std::{fs, io::{Read, Write}, path::Path, ptr::null, sync::mpsc, time::{Duration, SystemTime, UNIX_EPOCH}};
use windows_sys::Win32::{Devices::Display::*, Foundation::LUID, System::Registry::*};

const VALUE:&str="DALNonStandardModesBCD1";
const CLASS:&str=r"{4d36e968-e325-11ce-bfc1-08002be10318}\";
const NO_LIST:&str="This AMD driver has no list of extra resolutions, so nothing can be added or undone here";
const BAD_LIST:&str="The resolution list of this AMD driver has an unknown format. Nothing was changed";
const FULL:&str="The resolution list of this AMD driver is full. Nothing was changed";
const UNKNOWN:&str="Windows did not identify the graphics adapter of the laptop screen. Nothing was changed";
const NOT_AMD:&str="The laptop screen does not run on AMD graphics. This feature changes only the list of an AMD driver";
const SEVERAL:&str="Windows reports more than one active graphics adapter. This feature needs the AMD one alone";
const SECOND:&str="Disconnect the other screen first";
const SLOW:&str="Windows took too long to describe the display. Nothing was changed. Try again";
const CHANGED:&str="Display or driver list changed. Try again";
const NO_BACKUP:&str="Undo requires a matching backup, the same driver and an unchanged list";
const NEW_DRIVER:&str="The AMD driver changed after this addition, so it cannot be undone here";
// What is known about the list after a write that did not go as planned.
const UNCHANGED:&str="Windows did not accept the change. The AMD list is as it was before";
const UNCONFIRMED:&str="The AMD list was changed, but Windows did not confirm that it is stored. Restart Windows, then use Check Hz to see the result";
const VERIFY:&str="The AMD list could not be verified after the change. Restart Windows and use Check Hz before trying again";
type Row=[u8;8];

fn decimal(n:u32)->[u8;2]{
    let pair=|v:u32| ((v/10)<<4 | v%10) as u8;
    [pair(n/100),pair(n%100)]
}
fn number(a:u8,b:u8)->u32{
    let pair=|v:u8| (v>>4) as u32*10+(v&15) as u32;
    pair(a)*100+pair(b)
}
fn dimensions(row:&[u8])->[u32;2]{[number(row[0],row[1]),number(row[2],row[3])]}
fn valid(data:&[u8])->bool{
    (8..=2048).contains(&data.len()) && data.len()%8==0 &&
        data.iter().all(|b|b>>4<=9 && b&15<=9)
}
fn candidate(data:&[u8],desktop:Mode,requested:[u32;2],offered:&[Mode],test:impl Fn(Mode)->bool)->Result<Row>{
    guard(valid(data),BAD_LIST)?;
    guard(data.len()<2048,FULL)?;
    let [_,_,hz,depth]=desktop;
    let [w,h]=requested;
    guard(modes::desktop(desktop),"Unsupported desktop format")?;
    guard(modes::amd(requested,desktop),"Use even dimensions from 640 × 480 up to your desktop size, at least as wide as high")?;
    let proposed=[w,h,hz,depth];
    guard(!offered.contains(&proposed) && !test(proposed),"Already available. Select this mode on Display")?;
    let mut rows:Vec<_>=data.chunks_exact(8).collect();
    guard(!rows.iter().any(|row|dimensions(row)==requested),"Already in the AMD list. Restart Windows, then use Check Hz")?;
    // Only unambiguous default-depth rows with automatic or matching refresh.
    // Copy the entire suffix from a known working mode just as 1.3.0 did.
    rows.retain(|row|row[4..6]==[0;2] && (row[6..]==[0;2] || row[6..]==decimal(hz)));
    rows.sort_unstable();
    for row in rows.iter().rev(){
        let [x,y]=dimensions(row);
        let reference=[x,y,hz,depth];
        if !modes::game(reference,desktop) || reference==desktop ||
            rows.iter().filter(|other|other[..4]==row[..4]).count()!=1 ||
            !offered.contains(&reference) || !test(reference){continue}
        let mut entry=Row::default();
        entry[..2].copy_from_slice(&decimal(w));
        entry[2..4].copy_from_slice(&decimal(h));
        entry[4..].copy_from_slice(&row[4..]);
        return Ok(entry)
    }
    Err(format!("The AMD list has no entry that works at {hz} Hz and could be copied. Choose an existing resolution"))
}

// The same format as 1.3.0. Backup files never supply registry paths, values,
// or replacement bytes. Undo only truncates the exact current table by one row.
#[derive(Deserialize,Serialize,PartialEq,Debug)]
#[serde(deny_unknown_fields)]
struct Backup{identity:String,before:String,record:String}
fn hex(bytes:&[u8])->String{
    bytes.iter().map(|b|format!("{b:02X}")).collect()
}
impl Backup{
    fn read(file:&Path)->Option<Self>{
        let mut data=vec![];
        fs::File::open(file).ok()?.take(8193).read_to_end(&mut data).ok()?;
        let body=data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data);
        if body.len()>8192 || body.iter().find(|b|!b.is_ascii_whitespace())!=Some(&b'{'){return None}
        serde_json::from_slice(body).ok()
    }
    fn save(&self,folder:&Path)->Result<()>{
        let error=|_|"Could not save AMD backup. No changes made";
        fs::create_dir_all(folder).map_err(error)?;
        let stamp=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Check the system clock")?.as_nanos();
        let path=folder.join(format!("amd-{stamp}.json"));
        let mut file=fs::File::create_new(&path).map_err(error)?;
        let data=serde_json::to_vec(self).map_err(|_|"Cannot encode backup")?;
        file.write_all(&data).and_then(|_|file.sync_all()).map_err(error)?;
        drop(file);
        guard(Self::read(&path).as_ref()==Some(self),"Backup verification failed")
    }
}
fn undo(folder:&Path,identity:&str,data:&[u8])->Result<Vec<u8>>{
    guard(valid(data) && data.len()>=16,NO_BACKUP)?;
    let (old,row)=data.split_at(data.len()-8);
    guard(modes::amd_entry(dimensions(row)) && row[4..6]==[0;2] &&
        !old.chunks_exact(8).any(|r|r[..4]==row[..4]) &&
        old.chunks_exact(8).any(|r|r[4..]==row[4..]),NO_BACKUP)?;
    let (before,record)=(hex(old),hex(row));
    let mut reason=NO_BACKUP;
    for f in fs::read_dir(folder).map_err(|_|NO_BACKUP)?.flatten(){
        let path=f.path();
        if !f.file_type().is_ok_and(|t|t.is_file()) || !path.extension().is_some_and(|s|s.eq_ignore_ascii_case("json")){continue}
        if Backup::read(&path).is_some_and(|b|{
            let list=b.before==before && b.record==record;
            let driver=b.identity.eq_ignore_ascii_case(identity);
            if list && !driver{reason=NEW_DRIVER;}
            list && driver
        }){return Ok(old.to_vec())}
    }
    Err(reason.into())
}

fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
struct Key(HKEY);
impl Drop for Key{fn drop(&mut self){unsafe{RegCloseKey(self.0);}}}
impl Key{
    fn open(path:&str,access:u32)->Result<Self>{
        let mut h=0;
        guard(unsafe{RegOpenKeyExW(HKEY_LOCAL_MACHINE,wide(path).as_ptr(),0,access|KEY_WOW64_64KEY,&mut h)}==0,
            "Cannot open the driver settings. Nothing was changed")?;
        Ok(Self(h))
    }
    fn value(&self,name:&str,expected:u32)->Result<Option<Vec<u8>>>{
        let mut bytes=vec![0u8;2048];
        let (mut kind,mut n)=(0,bytes.len() as u32);
        let code=unsafe{RegQueryValueExW(self.0,wide(name).as_ptr(),null(),&mut kind,bytes.as_mut_ptr(),&mut n)};
        if code==2{return Ok(None)}
        guard(code==0 && kind==expected,BAD_LIST)?;
        bytes.truncate(n as usize);
        Ok(Some(bytes))
    }
}
// The list in the registry. Tests replace only these three calls.
trait List{
    fn table(&self)->Result<Vec<u8>>;
    fn write(&self,data:&[u8])->bool;
    fn flush(&self)->bool;
}
impl List for Key{
    fn table(&self)->Result<Vec<u8>>{checked(self.value(VALUE,REG_BINARY)?)}
    fn write(&self,data:&[u8])->bool{
        unsafe{RegSetValueExW(self.0,wide(VALUE).as_ptr(),0,REG_BINARY,data.as_ptr(),data.len() as u32)==0}
    }
    fn flush(&self)->bool{unsafe{RegFlushKey(self.0)==0}}
}
fn checked(data:Option<Vec<u8>>)->Result<Vec<u8>>{
    let data=data.ok_or(NO_LIST)?;
    guard(valid(&data),BAD_LIST)?;
    Ok(data)
}
fn replace(list:&impl List,old:&[u8],after:&[u8])->Result<()>{
    guard(list.table()?==old,CHANGED)?;
    let stored=list.write(after) && list.flush();
    // Only the list itself tells what a failed step has left behind.
    match list.table(){
        Ok(now) if now==after=>guard(stored,UNCONFIRMED),
        Ok(now) if now==old=>Err(UNCHANGED.into()),
        _=>Err(VERIFY.into())
    }
}
fn driver_name(bytes:&[u8])->Result<String>{
    let len=CLASS.len()+4;
    guard(bytes.len()==(len+1)*2 && bytes[len*2..]==[0,0] && bytes.chunks_exact(2).all(|b|b[1]==0 && b[0].is_ascii()),UNKNOWN)?;
    let name:String=bytes[..len*2].iter().step_by(2).map(|v|*v as char).collect();
    guard(name[..CLASS.len()].eq_ignore_ascii_case(CLASS) && name[CLASS.len()..].bytes().all(|b|b.is_ascii_digit()),UNKNOWN)?;
    Ok(name)
}

#[derive(Deserialize)]
struct Adapter{
    #[serde(rename="PNPDeviceID")] id:String,
    #[serde(rename="DriverVersion")] version:String,
    #[serde(rename="Name")] name:String,
}
#[derive(Deserialize)]
struct Panel{
    #[serde(rename="DeviceID")] id:String,
    #[serde(rename="Status")] status:String,
}
fn adapter_matches(path:&str,id:&str)->bool{
    let id=id.to_ascii_uppercase();
    let parts:Vec<_>=id.split('\\').collect();
    parts.len()==3 && parts[0]=="PCI" && parts[1].starts_with("VEN_1002&") &&
        parts.iter().all(|s|!s.is_empty() && s.bytes().all(|b|b.is_ascii_alphanumeric() || b"_&-".contains(&b))) &&
        path.to_ascii_uppercase().starts_with(&format!(r"\\?\{}#{{",id.replace('\\',"#")))
}
// The route of the screen decides which adapter counts. Windows lists an idle NVIDIA card of a
// hybrid laptop without a resolution, so it is not among the active ones.
fn choose(path:&str,panel:&str,monitors:&[Panel],mut active:Vec<Adapter>)->Result<Adapter>{
    guard(path.to_ascii_uppercase().starts_with(r"\\?\PCI#VEN_1002&"),NOT_AMD)?;
    guard(monitors.len()<2,SECOND)?;
    guard(monitors.len()==1 && monitors[0].id.eq_ignore_ascii_case(panel) && monitors[0].status=="OK",
        "Windows reports a problem with the laptop screen. Restart Windows and try again")?;
    guard(active.len()<2,SEVERAL)?;
    let gpu=active.pop().ok_or(UNKNOWN)?;
    guard(adapter_matches(path,&gpu.id) && !gpu.version.is_empty() &&
        gpu.version.bytes().all(|b|b.is_ascii_digit() || b==b'.') && !gpu.name.trim().is_empty(),UNKNOWN)?;
    Ok(gpu)
}
// Runs on a thread of its own, because WMI has no time limit and the window waits for the answer.
fn within<T:Send+'static>(limit:Duration,ask:impl FnOnce()->Result<T>+Send+'static)->Result<T>{
    let (tx,rx)=mpsc::channel();
    std::thread::spawn(move||{let _=tx.send(ask());});
    rx.recv_timeout(limit).map_err(|_|SLOW)?
}
fn adapter(route:&win::Path,panel:&str)->Result<Adapter>{
    let [low,high]=route.adapter_luid();
    let mut request=DISPLAYCONFIG_ADAPTER_NAME{
        header:DISPLAYCONFIG_DEVICE_INFO_HEADER{r#type:DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
            size:std::mem::size_of::<DISPLAYCONFIG_ADAPTER_NAME>() as u32,
            adapterId:LUID{LowPart:low,HighPart:high as i32},id:0},
        adapterDevicePath:[0;128],
    };
    guard(unsafe{DisplayConfigGetDeviceInfo(&mut request.header)}==0,UNKNOWN)?;
    let n=request.adapterDevicePath.iter().position(|b|*b==0).ok_or(UNKNOWN)?;
    let path=String::from_utf16(&request.adapterDevicePath[..n]).map_err(|_|UNKNOWN)?;
    let (monitors,active)=within(Duration::from_secs(10),||{
        let connection=wmi::WMIConnection::new().map_err(|_|UNKNOWN)?;
        let monitors:Vec<Panel>=connection.raw_query("SELECT DeviceID, Status FROM Win32_PnPEntity WHERE PNPClass = 'Monitor' AND Present = TRUE").map_err(|_|UNKNOWN)?;
        let active:Vec<Adapter>=connection.raw_query("SELECT PNPDeviceID, DriverVersion, Name FROM Win32_VideoController WHERE CurrentHorizontalResolution > 0").map_err(|_|UNKNOWN)?;
        Ok((monitors,active))
    })?;
    choose(&path,panel,&monitors,active)
}

struct State{
    path:win::Path,panel:String,desktop:Mode,identity:String,label:String,key:String,data:Vec<u8>,
}
impl State{
    fn ready()->Result<()>{
        guard(matches!(journal().try_exists(),Ok(false)),"Open Recovery and restore the desktop before editing resolutions")?;
        guard(!win::game()?.0,"Close VALORANT before editing resolutions")
    }
    fn verify(&self)->Result<()>{
        Self::ready()?;
        let now=win::route()?;
        guard(now.same(&self.path) && now.panel()?==self.panel && win::problem(&self.panel)?==0 &&
            win::current()?==self.desktop,CHANGED)
    }
    fn read()->Result<Self>{
        Self::ready()?;
        let path=win::route()?;
        let panel=path.panel()?;
        guard(win::problem(&panel)?==0,"Laptop screen is unavailable")?;
        let desktop=win::current()?;
        let gpu=adapter(&path,&panel)?;
        let device=Key::open(&format!(r"SYSTEM\CurrentControlSet\Enum\{}",gpu.id),KEY_QUERY_VALUE)?;
        let driver=driver_name(&device.value("Driver",REG_SZ).ok().flatten().ok_or(UNKNOWN)?)?;
        let key=format!(r"SYSTEM\CurrentControlSet\Control\Class\{driver}");
        let data=Key::open(&key,KEY_QUERY_VALUE)?.table()?;
        let identity=format!("{}|{driver}|{}",gpu.id,gpu.version);
        let state=Self{path,panel,desktop,identity,label:gpu.name,key,data};
        state.verify()?;
        Ok(state)
    }
    fn same(&self,next:&Self)->bool{
        self.path.same(&next.path) && self.panel==next.panel && self.desktop==next.desktop &&
        self.identity==next.identity && self.key==next.key && self.data==next.data
    }
}

pub fn edit(request:Option<[u32;2]>,confirm:impl FnOnce(&str)->bool)->Result<bool>{
    guard(!cfg!(test),"Driver editing disabled during tests")?;
    let _lock=win::arm()?;
    transact(&root().join("ModeBackups"),request,confirm,State::read,
        |state,size|candidate(&state.data,state.desktop,size,&win::modes(),|m|win::change(m,None).is_ok()),
        |next,after|{
            let key=Key::open(&next.key,KEY_QUERY_VALUE|KEY_SET_VALUE)?;
            next.verify()?;
            replace(&key,&next.data,after)
        })
}

fn transact(folder:&Path,request:Option<[u32;2]>,confirm:impl FnOnce(&str)->bool,
    mut read:impl FnMut()->Result<State>,propose:impl Fn(&State,[u32;2])->Result<Row>,
    commit:impl FnOnce(&State,&[u8])->Result<()>)->Result<bool>{
    let state=read()?;
    let (after,prompt)=if let Some([w,h])=request{
        let row=propose(&state,[w,h])?;
        let mut next=state.data.clone();
        next.extend(row);
        (next,format!("Add {w} × {h}? A backup will be saved first. Availability at {} Hz depends on the driver.",state.desktop[2]))
    }else{
        let next=undo(folder,&state.identity,&state.data)?;
        let [w,h]=dimensions(&state.data[next.len()..]);
        (next,format!("Undo the addition of {w} × {h}? This restores the previous resolution list."))
    };
    let label=state.label.replace('/'," ");
    if !confirm(&format!("{prompt}\n\nThis experimental change updates {label} driver settings for everyone on this PC. Restart Windows afterward.")){return Ok(false)}
    let next=read()?;
    guard(state.same(&next),CHANGED)?;
    if let Some(size)=request{
        let row=propose(&next,size)?;
        guard(after[next.data.len()..]==row,CHANGED)?;
        Backup{identity:next.identity.clone(),before:hex(&next.data),record:hex(&row)}.save(folder)?;
    }else{
        guard(undo(folder,&next.identity,&next.data)?==after,CHANGED)?;
    }
    commit(&next,&after)?;
    Ok(true)
}

#[cfg(test)]
mod tests{
    use super::*;
    const DESKTOP:Mode=[2560,1600,165,32];
    const WORKING:Mode=[1920,1200,165,32];
    const ROW:Row=[0x19,0x20,0x12,0x00,0,0,0x01,0x65];
    const ADD:Row=[0x17,0x40,0x12,0x00,0,0,0x01,0x65];
    const SIZE:[u32;2]=[1740,1200];
    fn current()->Result<State>{
        Ok(State{path:win::Path::default(),desktop:DESKTOP,panel:"panel".into(),identity:"card|driver|1".into(),
            label:"Example".into(),key:"key".into(),data:ROW.to_vec()})
    }
    fn propose(s:&State,size:[u32;2])->Result<Row>{
        candidate(&s.data,s.desktop,size,&[WORKING],|mode|mode==WORKING)
    }
    fn folder()->std::path::PathBuf{
        let stamp=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        std::env::temp_dir().join(format!("stretchpilot-amd-test-{}-{stamp}",std::process::id()))
    }
    #[test]
    fn identity_and_registry_path_are_bounded(){
        let id=r"PCI\VEN_1002&DEV_1234\TEST";
        let path=r"\\?\pci#ven_1002&dev_1234#test#{guid}";
        assert!(adapter_matches(path,id));
        for bad in [r"PCI\VEN_10020&DEV_1234\TEST",r"PCI\VEN_1002&DEV_1234\TES",r"PCI\VEN_1002&DEV_1234\TEST\.."]{
            assert!(!adapter_matches(path,bad));
        }
        // The same graphics card on both sides, but not from AMD.
        assert!(!adapter_matches(&path.replace("1002","10de"),&id.replace("1002","10DE")));
        let encode=|s:&str|wide(s).into_iter().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let good=format!("{CLASS}0010");
        assert_eq!(driver_name(&encode(&good)).unwrap(),good);
        for bad in [format!("{CLASS}999"),format!("{CLASS}012A"),format!("{CLASS}123\0"),format!(r"{CLASS}1234\other"),good.replace("e968","e969")]{
            assert!(driver_name(&encode(&bad)).is_err());
        }
    }
    #[test]
    fn packed_decimal_and_exact_rate_reference(){
        for n in 0..=9999{
            let [a,b]=decimal(n);
            assert_eq!(number(a,b),n);
        }
        assert_eq!(propose(&current().unwrap(),SIZE),Ok(ADD));
        let mut auto=ROW;
        auto[6..].fill(0);
        let mut expected=ADD;
        expected[6..].fill(0);
        assert_eq!(candidate(&auto,DESKTOP,SIZE,&[WORKING],|m|m==WORKING),Ok(expected));
        for bad in [vec![],ROW[..7].to_vec(),[ROW,ROW].concat(),[ROW,auto].concat(),[ROW,ADD].concat(),ROW.repeat(256)]{
            assert!(candidate(&bad,DESKTOP,SIZE,&[WORKING],|m|m==WORKING).is_err());
        }
        for (i,b) in [(0,0x1a),(1,0xf0),(4,1),(5,1),(7,0x64)]{
            let mut invalid=ROW;
            invalid[i]=b;
            assert!(candidate(&invalid,DESKTOP,SIZE,&[WORKING],|m|m==WORKING).is_err());
        }
        for bad in [[639,480],[640,478],[1921,1200],[1740,1199],[2570,1600],[1740,1602],[1920,1200]]{
            assert!(propose(&current().unwrap(),bad).is_err());
        }
        assert!(candidate(&ROW,DESKTOP,SIZE,&[],|m|m==WORKING).is_err());
        assert!(candidate(&ROW,DESKTOP,SIZE,&[WORKING],|_|false).is_err());
        assert!(candidate(&ROW,DESKTOP,SIZE,&[WORKING],|_|true).is_err());
    }
    #[test]
    fn legacy_fixture_skips_larger_reference_at_wrong_rate(){
        // Dashboard.ps1 used these rows for its automatic-selection self-test.
        let rows=[[0x24,0,0x16,0,0,0,0,0x60],[0x23,0x20,0x16,0,0,0,1,0x65]].concat();
        let listed=[[2400,1600,165,32],[2320,1600,165,32]];
        assert_eq!(candidate(&rows,DESKTOP,SIZE,&listed,|m|listed.contains(&m)),Ok(ADD));
        assert!(candidate(&rows,DESKTOP,SIZE,&listed[..1],|m|listed.contains(&m)).is_err());
    }
    #[test]
    fn powershell_backup_requires_same_driver_and_exact_suffix(){
        let dir=folder();
        fs::create_dir(&dir).unwrap();
        let file=dir.join("old.json");
        let data=[ROW,ADD].concat();
        let json="\u{FEFF}{\"record\":\"1740120000000165\",\"identity\":\"card|driver|1\",\"before\":\"1920120000000165\"}\r\n";
        fs::write(&file,json).unwrap();
        assert_eq!(undo(&dir,"CARD|driver|1",&data).unwrap(),ROW);
        assert!(undo(&dir,"card|driver|2",&data).is_err());
        assert!(undo(&dir,"card|driver|1",&[ADD,ROW].concat()).is_err());
        assert_eq!(undo(&dir,"card|driver|2",&data),Err(NEW_DRIVER.into()));
        for malformed in [String::new(),"{".into(),"[]".into(),"[\"card|driver|1\",\"1920120000000165\",\"1740120000000165\"]".into(),
            json.replace("}",",\"path\":\"x\"}"),json.replace("1740","1741"),json.replace("1920","1280"),json.replace("identity","other"),"x".repeat(8193)]{
            fs::write(&file,malformed).unwrap();
            assert!(undo(&dir,"card|driver|1",&data).is_err());
        }
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn cancel_or_drift_never_writes(){
        let dir=folder();
        assert_eq!(transact(&dir,Some(SIZE),|_|false,current,propose,|_,_|panic!()),Ok(false));
        for fault in 0..5{
            let mut again=false;
            let read=||{
                let mut s=current()?;
                if again{match fault{
                    0=>s.panel.push('2'),1=>s.desktop[2]=60,2=>s.identity.push('2'),
                    3=>s.data.extend(ADD),_=>return Err("Game launched".into())
                }}
                again=true;
                Ok(s)
            };
            assert!(transact(&dir,Some(SIZE),|_|true,read,propose,|_,_|panic!()).is_err());
        }
        assert!(!dir.exists());
        fs::write(&dir,[]).unwrap();
        assert!(transact(&dir,Some(SIZE),|_|true,current,propose,|_,_|panic!()).is_err());
        fs::remove_file(dir).unwrap();
    }
    #[test]
    fn verified_backup_precedes_commit_and_survives_failed_verification(){
        let dir=folder();
        let answer=transact(&dir,Some(SIZE),|text|text.contains("1740") && text.contains("Example"),current,propose,
            |state,after|{
                assert_eq!(after,[ROW,ADD].concat());
                assert_eq!(undo(&dir,&state.identity,after).unwrap(),state.data);
                Err(VERIFY.into())
            });
        assert_eq!(answer,Err(VERIFY.into()));
        let added=||{let mut s=current()?;s.data.extend(ADD);Ok(s)};
        assert_eq!(transact(&dir,None,|_|true,added,propose,|_,after|{assert_eq!(after,ROW);Ok(())}),Ok(true));
        assert_eq!(fs::read_dir(&dir).unwrap().count(),1);
        assert!(transact(&dir,None,|_|{fs::remove_dir_all(&dir).unwrap();true},added,propose,|_,_|panic!()).is_err());
    }
    fn card(id:&str)->Adapter{Adapter{id:id.into(),version:"31.0.1.2".into(),name:"Example".into()}}
    fn screen(id:&str,status:&str)->Panel{Panel{id:id.into(),status:status.into()}}
    #[test]
    fn only_the_amd_adapter_of_the_screen_is_chosen(){
        const AMD:&str=r"PCI\VEN_1002&DEV_1234&SUBSYS_0&REV_C1\4&1&0&0041";
        const NVIDIA:&str=r"PCI\VEN_10DE&DEV_1234&SUBSYS_0&REV_A1\4&2&0&0008";
        const OTHER:&str=r"PCI\VEN_1002&DEV_1234&SUBSYS_0&REV_C1\4&1&0&0042";
        let path=|id:&str|format!(r"\\?\{}#{{5b45201d-f2f2-4f3b-85bb-30ff1f953599}}",id.replace('\\',"#"));
        let one=||vec![screen("panel","OK")];
        let ask=|on:&str,screens:Vec<Panel>,cards:Vec<Adapter>|choose(&path(on),"PANEL",&screens,cards).map(|a|a.id);
        assert_eq!(ask(AMD,one(),vec![card(AMD)]),Ok(AMD.into()));
        for (on,screens,cards,reason) in [
            (NVIDIA,one(),vec![card(NVIDIA)],NOT_AMD),
            (r"PCI\VEN_8086&DEV_1\3",one(),vec![card(AMD)],NOT_AMD),
            // The screen runs on NVIDIA although an AMD adapter is active, and the other way round.
            (NVIDIA,one(),vec![card(AMD)],NOT_AMD),
            (AMD,one(),vec![card(NVIDIA)],UNKNOWN),
            (AMD,one(),vec![card(OTHER)],UNKNOWN),
            (AMD,one(),vec![card(AMD),card(NVIDIA)],SEVERAL),
            (AMD,one(),vec![],UNKNOWN),
            (AMD,vec![screen("panel","OK"),screen("second","OK")],vec![card(AMD)],SECOND),
        ]{assert_eq!(ask(on,screens,cards),Err(reason.into()),"{on}");}
        for screens in [vec![],vec![screen("second","OK")],vec![screen("panel","Error")]]{assert!(ask(AMD,screens,vec![card(AMD)]).is_err());}
        for version in ["","31.0|x"]{assert!(ask(AMD,one(),vec![Adapter{version:version.into(),..card(AMD)}]).is_err());}
    }
    #[test]
    fn a_silent_windows_does_not_hold_the_window(){
        let (release,wait)=mpsc::channel::<()>();
        assert_eq!(within(Duration::from_millis(20),move||{let _=wait.recv();Ok(1)}),Err(SLOW.into()));
        drop(release);
        assert_eq!(within(Duration::from_secs(10),||Ok(1)),Ok(1));
        assert_eq!(within(Duration::from_secs(10),||Err::<(),_>(UNKNOWN.into())),Err(UNKNOWN.into()));
    }
    #[test]
    fn table_sizes_and_reasons(){
        for n in 0..=2100{
            assert_eq!(valid(&vec![0x11;n]),n>=8 && n<=2048 && n%8==0,"{n}");
        }
        for b in 0..=255u8{assert_eq!(valid(&[b;8]),b>>4<10 && b&15<10,"{b}");}
        assert_eq!(checked(None),Err(NO_LIST.into()));
        assert_eq!(checked(Some(vec![0xaa;8])),Err(BAD_LIST.into()));
        assert_eq!(checked(Some(ROW.to_vec())),Ok(ROW.to_vec()));
        // 255 entries leave room for exactly one more, as in 1.3.0.
        let mut rows=ROW.to_vec();
        for n in 1..255{rows.extend([0x11,decimal(n)[1],0x10,decimal(n)[0],0,0,0,0]);}
        let ask=|data:&[u8]|candidate(data,DESKTOP,SIZE,&[WORKING],|m|m==WORKING);
        assert_eq!(ask(&rows),Ok(ADD));
        rows.extend([0x12,0,0x10,0,0,0,0,0]);
        assert_eq!(ask(&rows),Err(FULL.into()));
        // A full list can still be undone.
        let dir=folder();
        rows.truncate(2040);
        Backup{identity:"a".into(),before:hex(&rows),record:hex(&ADD)}.save(&dir).unwrap();
        assert_eq!(undo(&dir,"a",&[&rows[..],&ADD].concat()),Ok(rows));
        fs::remove_dir_all(dir).unwrap();
        // The size counts as present whatever its rate or depth, and such rows are never copied.
        for rest in [[0,0,0,0x60],[0,0x32,0x01,0x65]]{
            let mut same=ADD;
            same[4..].copy_from_slice(&rest);
            assert!(ask(&[ROW,same].concat()).unwrap_err().starts_with("Already in"));
            let mut other=ROW;
            other[4..].copy_from_slice(&rest);
            assert!(ask(&other).unwrap_err().contains("165 Hz"));
            assert_eq!(ask(&[ROW,other].concat()),Ok(ADD));
        }
    }
    // What the driver's list does on each step: refuse, or hold something else afterwards.
    struct Fake{now:std::cell::RefCell<Vec<u8>>,accepts:bool,stores:bool,then:Option<Vec<u8>>,writes:std::cell::Cell<u32>}
    impl List for Fake{
        fn table(&self)->Result<Vec<u8>>{checked(Some(self.now.borrow().clone()))}
        fn write(&self,data:&[u8])->bool{
            self.writes.set(self.writes.get()+1);
            if self.accepts{*self.now.borrow_mut()=self.then.clone().unwrap_or(data.to_vec());}
            self.accepts
        }
        fn flush(&self)->bool{self.stores}
    }
    #[test]
    fn a_failed_write_says_what_it_left_behind(){
        let after=[ROW,ADD].concat();
        for (accepts,stores,then,answer) in [
            (true,true,None,Ok(())),
            (true,false,None,Err(UNCONFIRMED.to_string())),
            (false,true,None,Err(UNCHANGED.into())),
            (true,true,Some(ROW.to_vec()),Err(UNCHANGED.into())),
            (true,true,Some(ADD.to_vec()),Err(VERIFY.into())),
            (true,false,Some(vec![]),Err(VERIFY.into())),
        ]{
            let dir=folder();
            let list=Fake{now:ROW.to_vec().into(),accepts,stores,then,writes:0.into()};
            assert_eq!(transact(&dir,Some(SIZE),|_|true,current,propose,|s,after|replace(&list,&s.data,after)).map(|_|()),answer);
            // Undo works exactly when the addition is in the list, whatever was reported.
            let now=list.now.borrow().clone();
            assert_eq!(undo(&dir,"card|driver|1",&now).is_ok(),now==after);
            fs::remove_dir_all(dir).unwrap();
        }
        // Another program was faster. Its list stays.
        let list=Fake{now:ADD.to_vec().into(),accepts:true,stores:true,then:None,writes:0.into()};
        assert_eq!(replace(&list,&ROW,&after),Err(CHANGED.into()));
        assert_eq!((list.writes.get(),list.now.into_inner()),(0,ADD.to_vec()));
    }
    #[test]
    fn additions_are_undone_in_reverse_order_among_other_files(){
        let dir=folder();
        let second:Row=[0x16,0x80,0x10,0x50,0,0,0x01,0x65];
        let (one,two)=([ROW,ADD].concat(),[ROW,ADD,second].concat());
        // As Windows PowerShell 5.1 writes it: byte order mark, aligned lines and escaped characters.
        let id=r"PCI\VEN_1002&DEV_1234\4&1|{4d36e968-e325-11ce-bfc1-08002be10318}\0001|31.0.1.2";
        let text=format!("\u{FEFF}{{\r\n    \"before\":  \"{}\",\r\n    \"identity\":  \"{}\",\r\n    \"record\":  \"{}\"\r\n}}\r\n",
            hex(&ROW),id.replace('\\',r"\\").replace('&',r"\u0026"),hex(&ADD));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("20261231-120000-0000000.JSON"),&text).unwrap();
        assert_eq!(undo(&dir,id,&one),Ok(ROW.to_vec()));
        fs::write(dir.join("copy.json"),&text).unwrap();
        fs::write(dir.join("damaged.json"),[0xff,0xfe,0]).unwrap();
        fs::create_dir(dir.join("folder.json")).unwrap();
        Backup{identity:id.to_ascii_lowercase(),before:hex(&one),record:hex(&second)}.save(&dir).unwrap();
        assert_eq!(undo(&dir,id,&two),Ok(one.clone()));
        assert_eq!(undo(&dir,id,&one),Ok(ROW.to_vec()));
        assert!(undo(&dir,id,&ROW).is_err());
        // Any edit by another program ends it: a new last entry, one in front, or a changed one.
        for edited in [[ROW,ADD,ROW].concat(),[second,ROW,ADD].concat(),[second,ADD].concat()]{
            assert_eq!(undo(&dir,id,&edited),Err(NO_BACKUP.into()));
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
