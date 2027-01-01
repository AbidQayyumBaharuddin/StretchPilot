//! Experimental AMD scaled modes. Only an existing binary table on the active
//! adapter may change. No driver restart, timing calculation or GPU switching.
use crate::{guard, journal, root, win, Mode, Result};
use serde::{Deserialize, Serialize};
use std::{fs, io::{Read, Write}, path::Path, ptr::null, time::{SystemTime, UNIX_EPOCH}};
use windows_sys::Win32::{Devices::Display::*, Foundation::LUID, System::Registry::*};

const VALUE:&str="DALNonStandardModesBCD1";
const CLASS:&str=r"{4d36e968-e325-11ce-bfc1-08002be10318}\";
const BAD_LIST:&str="Compatible AMD scaled resolution list not found";
const GPU:&str="Requires one active AMD adapter driving the built-in screen";
const CHANGED:&str="Display or driver list changed. Try again";
const NO_BACKUP:&str="Undo requires a matching backup, the same driver and an unchanged list";
const VERIFY:&str="Could not verify the updated list. Inspect the driver before retrying";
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
fn candidate(data:&[u8],desktop:Mode,requested:[u32;2],modes:&[Mode],test:impl Fn(Mode)->bool)->Result<Row>{
    guard(valid(data) && data.len()<2048,BAD_LIST)?;
    let [max_w,max_h,hz,depth]=desktop;
    let [w,h]=requested;
    guard((1..=9999).contains(&hz) && depth==32,"Unsupported desktop format")?;
    guard((640..=max_w.min(9999)).contains(&w) && (480..=max_h.min(9999)).contains(&h)
        && w%2==0 && h%2==0,"Use even dimensions from 640 × 480 up to your desktop size")?;
    let proposed=[w,h,hz,depth];
    guard(!modes.contains(&proposed) && !test(proposed),"Already available. Select this mode on Display")?;
    let mut rows:Vec<_>=data.chunks_exact(8).collect();
    guard(!rows.iter().any(|row|dimensions(row)==requested),"Already saved. Restart Windows and check available rates")?;
    // Only unambiguous default-depth rows with automatic or matching refresh.
    // Copy the entire suffix from a known working mode just as 1.3.0 did.
    rows.retain(|row|row[4..6]==[0;2] && (row[6..]==[0;2] || row[6..]==decimal(hz)));
    rows.sort_unstable();
    for row in rows.iter().rev(){
        let [x,y]=dimensions(row);
        let reference=[x,y,hz,depth];
        if !(640..=max_w).contains(&x) || !(480..=max_h).contains(&y) || reference==desktop ||
            rows.iter().filter(|other|other[..4]==row[..4]).count()!=1 ||
            !modes.contains(&reference) || !test(reference){continue}
        let mut entry=Row::default();
        entry[..2].copy_from_slice(&decimal(w));
        entry[2..4].copy_from_slice(&decimal(h));
        entry[4..].copy_from_slice(&row[4..]);
        return Ok(entry)
    }
    Err("No compatible AMD reference at this refresh rate. Choose an existing resolution".into())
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
    let [w,h]=dimensions(row);
    guard(w>=640 && h>=480 && w%2==0 && h%2==0 && row[4..6]==[0;2] &&
        !old.chunks_exact(8).any(|r|r[..4]==row[..4]) &&
        old.chunks_exact(8).any(|r|r[4..]==row[4..]),NO_BACKUP)?;
    let (before,record)=(hex(old),hex(row));
    for f in fs::read_dir(folder).map_err(|_|NO_BACKUP)?.flatten(){
        let path=f.path();
        if !f.file_type().is_ok_and(|t|t.is_file()) || !path.extension().is_some_and(|s|s.eq_ignore_ascii_case("json")){continue}
        if Backup::read(&path).is_some_and(|b|b.identity.eq_ignore_ascii_case(identity) && b.before==before && b.record==record){
            return Ok(old.to_vec())
        }
    }
    Err(NO_BACKUP.into())
}

fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
struct Key(HKEY);
impl Drop for Key{fn drop(&mut self){unsafe{RegCloseKey(self.0);}}}
impl Key{
    fn open(path:&str,access:u32)->Result<Self>{
        let mut h=0;
        guard(unsafe{RegOpenKeyExW(HKEY_LOCAL_MACHINE,wide(path).as_ptr(),0,access|KEY_WOW64_64KEY,&mut h)}==0,
            "Cannot open the AMD driver settings")?;
        Ok(Self(h))
    }
    fn value(&self,name:&str,expected:u32)->Result<Vec<u8>>{
        let mut bytes=vec![0u8;2048];
        let (mut kind,mut n)=(0,bytes.len() as u32);
        let code=unsafe{RegQueryValueExW(self.0,wide(name).as_ptr(),null(),&mut kind,bytes.as_mut_ptr(),&mut n)};
        guard(code==0 && kind==expected,BAD_LIST)?;
        bytes.truncate(n as usize);
        Ok(bytes)
    }
    fn table(&self)->Result<Vec<u8>>{
        let data=self.value(VALUE,REG_BINARY)?;
        guard(valid(&data),BAD_LIST)?;
        Ok(data)
    }
    fn replace(&self,old:&[u8],after:&[u8])->Result<()>{
        guard(self.table()?==old,CHANGED)?;
        unsafe{
            guard(RegSetValueExW(self.0,wide(VALUE).as_ptr(),0,REG_BINARY,after.as_ptr(),after.len() as u32)==0,
                "Could not write the AMD resolution list")?;
            guard(RegFlushKey(self.0)==0,VERIFY)?;
        }
        guard(self.table().is_ok_and(|v|v==after),VERIFY)
    }
}
fn driver_name(bytes:&[u8])->Result<String>{
    let len=CLASS.len()+4;
    guard(bytes.len()==(len+1)*2 && bytes[len*2..]==[0,0] && bytes.chunks_exact(2).all(|b|b[1]==0 && b[0].is_ascii()),GPU)?;
    let name:String=bytes[..len*2].iter().step_by(2).map(|v|*v as char).collect();
    guard(name[..CLASS.len()].eq_ignore_ascii_case(CLASS) && name[CLASS.len()..].bytes().all(|b|b.is_ascii_digit()),GPU)?;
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
fn adapter(route:&win::Path,panel:&str)->Result<Adapter>{
    let connection=wmi::WMIConnection::new().map_err(|_|GPU)?;
    let monitors:Vec<Panel>=connection.raw_query("SELECT DeviceID, Status FROM Win32_PnPEntity WHERE PNPClass = 'Monitor' AND Present = TRUE").map_err(|_|GPU)?;
    guard(monitors.len()==1 && monitors[0].id.eq_ignore_ascii_case(panel) && monitors[0].status=="OK","Use one healthy laptop screen")?;
    let mut active:Vec<Adapter>=connection.raw_query("SELECT PNPDeviceID, DriverVersion, Name FROM Win32_VideoController WHERE CurrentHorizontalResolution > 0").map_err(|_|GPU)?;
    guard(active.len()==1,GPU)?;
    let gpu=active.remove(0);
    let [low,high]=route.adapter_luid();
    let mut request=DISPLAYCONFIG_ADAPTER_NAME{
        header:DISPLAYCONFIG_DEVICE_INFO_HEADER{r#type:DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
            size:std::mem::size_of::<DISPLAYCONFIG_ADAPTER_NAME>() as u32,
            adapterId:LUID{LowPart:low,HighPart:high as i32},id:0},
        adapterDevicePath:[0;128],
    };
    guard(unsafe{DisplayConfigGetDeviceInfo(&mut request.header)}==0,GPU)?;
    let n=request.adapterDevicePath.iter().position(|b|*b==0).ok_or(GPU)?;
    let path=String::from_utf16(&request.adapterDevicePath[..n]).map_err(|_|GPU)?;
    guard(adapter_matches(&path,&gpu.id) && !gpu.version.is_empty() &&
        gpu.version.bytes().all(|b|b.is_ascii_digit() || b==b'.') && !gpu.name.trim().is_empty(),GPU)?;
    Ok(gpu)
}

struct State{
    path:win::Path,panel:String,desktop:Mode,identity:String,label:String,key:String,data:Vec<u8>,
}
impl State{
    fn ready()->Result<()>{
        guard(matches!(journal().try_exists(),Ok(false)) && !win::game()?.0,
            "Close VALORANT and finish recovery before editing resolutions")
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
        let driver=driver_name(&device.value("Driver",REG_SZ)?)?;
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
        |state,size|candidate(&state.data,state.desktop,size,&win::modes(),|m|win::change(m,true).is_ok()),
        |next,after|{
            let key=Key::open(&next.key,KEY_QUERY_VALUE|KEY_SET_VALUE)?;
            next.verify()?;
            key.replace(&next.data,after)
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
        for malformed in [json.replace("1740","1741"),json.replace("1920","1280"),json.replace("identity","other"),"x".repeat(8193)]{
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
}
