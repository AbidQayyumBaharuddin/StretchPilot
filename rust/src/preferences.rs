use super::*;
use windows_sys::Win32::Networking::WinHttp::*;
use std::{os::windows::ffi::OsStrExt,path::Path,ptr::{null,null_mut}};

pub fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
// Saved by position, so only add at the end. The menu sorts them itself.
pub const PRESETS:[(Mode,&str);23]=[
    ([2320,1600,165,32],"1.45 : 1"),([2400,1600,165,32],"3 : 2"),
    ([1740,1200,165,32],"1.45 : 1"),([1920,1440,165,32],"4 : 3"),([1920,1080,165,32],"16 : 9"),
    ([1280,1024,165,32],"5 : 4"),
    ([2048,1536,165,32],"4 : 3"),([1600,1200,165,32],"4 : 3"),([1440,1080,165,32],"4 : 3"),([1280,960,165,32],"4 : 3"),([1024,768,165,32],"4 : 3"),
    ([1568,1080,165,32],"1.45 : 1"),
    ([2160,1440,165,32],"3 : 2"),([1800,1200,165,32],"3 : 2"),
    ([2560,1600,165,32],"16 : 10"),([1920,1200,165,32],"16 : 10"),([1680,1050,165,32],"16 : 10"),([1600,1000,165,32],"16 : 10"),([1440,900,165,32],"16 : 10"),([1280,800,165,32],"16 : 10"),
    ([2560,1440,165,32],"16 : 9"),([1600,900,165,32],"16 : 9"),([1280,720,165,32],"16 : 9"),
];
// Most stretched first.
pub const RATIOS:[&str;6]=["5 : 4","4 : 3","1.45 : 1","3 : 2","16 : 10","16 : 9"];
// VALORANT stretches up to 1.45 : 1. Narrower pictures get black bars.
pub fn too_narrow(mode:Mode)->bool{mode[0]*100<mode[1]*145}
pub const TOO_NARROW:&str="More stretch than VALORANT allows (1.45 : 1). Expect black bars.";
pub fn at_desktop([w,h]:[u32;2])->Mode{[w,h,desktop()[2],desktop()[3]]}
pub fn preset(i:usize)->Mode{
    let [w,h,..]=PRESETS[i].0;
    at_desktop([w,h])
}
pub fn fits([w,h,..]:Mode)->bool{
    let [dw,dh,..]=desktop();
    valid_mode(at_desktop([w,h])) && w<=dw && h<=dh
}
pub fn native(mode:Mode)->bool{mode[..2]==desktop()[..2]}
pub fn dimensions(text:&str)->Option<[u32;2]>{
    let (w,h)=text.trim().split_once(['x','X','×'])?;
    let number=|s:&str,min|{
        let s=s.trim();
        if s.len()>4 || !s.bytes().all(|b|b.is_ascii_digit()) || s.starts_with('0'){return None}
        s.parse::<u32>().ok().filter(|v|(min..=8192).contains(v))
    };
    Some([number(w,640)?,number(h,480)?])
}
// Positions in PRESETS that Windows offers, largest first.
pub fn choices(ratio:&str,offered:&[Mode])->Vec<usize>{
    let mut found:Vec<usize>=(0..PRESETS.len()).filter(|&i|PRESETS[i].1==ratio && offered.contains(&preset(i)) && fits(preset(i))).collect();
    found.sort_by_key(|&i|std::cmp::Reverse(PRESETS[i].0[0]*PRESETS[i].0[1]));
    found
}
// For the ratio buttons. The size of the desktop stretches nothing, so only the list has it.
pub fn best(ratio:&str,offered:&[Mode])->Option<usize>{choices(ratio,offered).into_iter().find(|&i|!native(preset(i)))}
// Far above the size of a real settings file.
const LIMIT:usize=8192;
#[derive(Clone,Copy,Debug,PartialEq,serde::Serialize,serde::Deserialize)]
pub struct Settings{
    pub preset:usize,pub brightness:u8,pub detect:bool,pub hidden:bool,pub login:bool,pub updates:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub custom:Option<[u32;2]>,
    #[serde(default,skip_serializing_if="is_false")]
    pub keep_brightness:bool,
    #[serde(default,skip_serializing_if="is_false")]
    pub disable_stretch:bool,
    #[serde(default,skip_serializing_if="is_false")]
    pub poll:bool,
    #[serde(default,skip_serializing_if="is_false")]
    pub taskbar:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub approval:Option<[u8;32]>,
}
fn is_false(b:&bool)->bool{!*b}
impl Default for Settings{
    fn default()->Self{Self{preset:0,brightness:100,detect:false,hidden:false,login:false,updates:false,
        custom:None,keep_brightness:false,disable_stretch:false,poll:false,taskbar:false,approval:None}}
}
// The file steps behind load and save, so tests can interrupt or refuse them.
trait Disk{
    type File;
    fn read(&self,path:&Path)->io::Result<Vec<u8>>;
    fn write(&self,path:&Path,data:&[u8])->io::Result<Self::File>;
    fn flush(&self,file:Self::File)->io::Result<()>;
    fn replace(&self,from:&Path,to:&Path)->io::Result<()>;
    fn wait(&self);
}
struct Files;
impl Disk for Files{
    type File=fs::File;
    fn read(&self,path:&Path)->io::Result<Vec<u8>>{
        // One byte past the limit, so decode rejects a large file instead of cutting it.
        let mut data=Vec::new();
        io::Read::read_to_end(&mut io::Read::take(fs::File::open(path)?,LIMIT as u64+1),&mut data)?;
        Ok(data)
    }
    fn write(&self,path:&Path,data:&[u8])->io::Result<fs::File>{
        let mut file=fs::File::create(path)?;
        file.write_all(data)?;
        Ok(file)
    }
    fn flush(&self,file:fs::File)->io::Result<()>{file.sync_all()}
    fn replace(&self,from:&Path,to:&Path)->io::Result<()>{fs::rename(from,to)}
    fn wait(&self){pause(50)}
}
// Virus scanners and backup tools can hold a file for a moment. Windows then
// reports access denied (5), a sharing violation (32) or a lock violation (33).
pub(crate) fn patiently<T>(mut wait:impl FnMut(),mut attempt:impl FnMut()->io::Result<T>)->io::Result<T>{
    for _ in 0..5{
        match attempt(){
            Err(e) if matches!(e.raw_os_error(),Some(5|32|33))=>wait(),
            result=>return result,
        }
    }
    attempt()
}
impl Settings{
    pub fn load()->io::Result<Option<Self>>{Self::read_from(&Files,&root())}
    pub fn save(self)->Result<()>{self.save_to(&Files,&root()).map_err(|e|e.to_string())}
    // Keep access errors separate from malformed data. The GUI can use
    // defaults without silently replacing an unreadable file.
    fn read_from(disk:&impl Disk,folder:&Path)->io::Result<Option<Self>>{
        let file=folder.join("alpha3.json");
        patiently(||disk.wait(),||disk.read(&file)).map(|data|Self::decode(&data))
    }
    #[cfg(test)]
    fn load_from(disk:&impl Disk,folder:&Path)->Self{
        Self::read_from(disk,folder).ok().flatten().unwrap_or_default()
    }
    fn save_to(self,disk:&impl Disk,folder:&Path)->io::Result<()>{
        let (file,tmp)=(folder.join("alpha3.json"),folder.join("alpha3.json.tmp"));
        let data=serde_json::to_vec_pretty(&self).unwrap();
        // Flush before replacing. Otherwise a power cut can leave the new name
        // pointing at data that never reached the disk.
        patiently(||disk.wait(),||disk.flush(disk.write(&tmp,&data)?))?;
        patiently(||disk.wait(),||disk.replace(&tmp,&file))
    }
    // All or nothing. These settings can start detection without asking, so a
    // damaged file must fall back to the defaults, never to part of its content.
    fn decode(data:&[u8])->Option<Self>{
        // Settings are an object. serde would also take the values as an array.
        if data.len()>LIMIT || data.iter().find(|b|!b" \t\r\n".contains(b))!=Some(&b'{'){return None}
        serde_json::from_slice::<Self>(data).ok()
            .filter(|s|s.preset<PRESETS.len() && (10..=100).contains(&s.brightness) &&
                s.custom.is_none_or(|[w,h]|(640..=8192).contains(&w) && (480..=8192).contains(&h)))
    }
    pub fn mode(self)->Mode{self.custom.map(at_desktop).unwrap_or_else(||preset(self.preset))}
    pub fn choose(&mut self,size:[u32;2]){
        if let Some(i)=PRESETS.iter().position(|p|p.0[..2]==size){self.custom=None;self.preset=i}
        else{self.custom=Some(size)}
    }
    pub fn apply(self){PROFILE.with(|p|p.set((self.mode(),if self.keep_brightness{0}else{self.brightness})))}
    pub fn summary(self)->String{
        let m=self.mode();
        let ratio=if self.custom.is_some(){"custom"}else{PRESETS[self.preset].1};
        let light=if self.keep_brightness{"without changing brightness".into()}else{format!("with {}% brightness",self.brightness)};
        let warning=if too_narrow(m){format!(" {TOO_NARROW}")}else{String::new()};
        format!("{} × {} ({ratio}) at {} Hz {light}.{warning}",m[0],m[1],m[2])
    }
}
// Read once only when the Rust settings file is absent. Never import
// automatic startup, network or detection consent from another executable.
pub fn legacy()->Option<Settings>{legacy_profile(&Files.read(&root().join("preferences.json")).ok()?)}
fn legacy_profile(data:&[u8])->Option<Settings>{
    if data.len()>LIMIT{return None}
    let json:serde_json::Value=serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data)).ok()?;
    let profiles=match json.get("profiles"){Some(list)=>list.as_array()?.as_slice(),None=>std::slice::from_ref(&json)};
    profiles.iter().find_map(|p|{
        if !p.get("game").map_or(Some("VALORANT"),|g|g.as_str())?.eq_ignore_ascii_case("VALORANT"){return None}
        let brightness=p["level"].as_u64().filter(|b|(1..=100).contains(b))? as u8;
        let mut s=Settings{brightness:brightness.max(10),keep_brightness:!p["brightness"].as_bool()? || brightness<10,
            disable_stretch:p["laptop"]==false,..Settings::default()};
        s.choose(dimensions(p["mode"].as_str()?)?);
        Some(s)
    })
}
// The Run key value, or None to remove it. Removal never depends on the path.
pub(crate) fn startup_entry(enable:bool,exe:impl FnOnce()->io::Result<PathBuf>)->Result<Option<Vec<u16>>>{
    if !enable{return Ok(None)}
    let exe=exe().map_err(|e|e.to_string())?;
    // Copy the path as UTF-16. Path::display would replace unpaired surrogates.
    let mut command=vec![b'"' as u16];
    command.extend(exe.as_os_str().encode_wide());
    command.extend("\" --login".encode_utf16());
    // Windows documents a limit of 260 characters for a Run command.
    guard(command.len()<=260,"The StretchPilot folder path is too long for Windows sign-in. Move it to a shorter path.")?;
    command.push(0);
    Ok(Some(command))
}
// Registry string sizes are in bytes and include the terminator.
pub(crate) fn byte_count(text:&[u16])->u32{std::mem::size_of_val(text) as u32}

struct Handle(*mut core::ffi::c_void);
impl Drop for Handle{fn drop(&mut self){unsafe{WinHttpCloseHandle(self.0);}}}
impl Handle{
    fn new(p:*mut core::ffi::c_void)->Result<Self>{
        if p.is_null(){Err(io::Error::last_os_error().to_string())}else{Ok(Self(p))}
    }
}
// Ordered as alpha, beta, then the stable release of the same number.
fn version(tag:&str)->Option<([u32;3],u8,[u32;2])>{
    fn numbers<const N:usize>(text:&str,least:usize)->Option<[u32;N]>{
        let mut out=[0;N];
        let mut count=0;
        for part in text.split('.'){
            *out.get_mut(count)?=part.parse().ok()?;
            count+=1;
        }
        (count>=least).then_some(out)
    }
    let tag=tag.strip_prefix('v').unwrap_or(tag);
    let (base,stage,pre)=match tag.split_once('-'){
        None=>(tag,2,[0;2]),
        Some((base,pre))=>{
            let (name,number)=pre.split_once('.')?;
            (base,match name{"alpha"=>0,"beta"=>1,_=>return None},numbers(number,1)?)
        }
    };
    Some((numbers(base,3)?,stage,pre))
}
fn release_message(tag:&str,current:&str)->Result<String>{
    let latest=version(tag).ok_or("Unrecognized release version")?;
    let current=version(current).ok_or("Unrecognized app version")?;
    Ok(if latest>current{format!("New stable release {tag} available")}else{format!("Latest stable release {tag}. No newer stable build.")})
}
fn stable(tag:&str,current:&str)->Result<(String,Option<String>)>{
    let (numbers,stage,_)=version(tag).ok_or("Unrecognized release version")?;
    let canonical=format!("v{}.{}.{}",numbers[0],numbers[1],numbers[2]);
    guard(stage==2 && tag==canonical,"Stable release expected")?;
    let message=release_message(tag,current)?;
    Ok((message,(version(tag)>version(current)).then_some(canonical)))
}
pub fn check_release()->Result<(String,Option<String>)>{
    guard(!win::game()?.0,"Close VALORANT before checking for updates")?;
    unsafe{
        let session=Handle::new(WinHttpOpen(wide(&format!("StretchPilot/{VERSION}")).as_ptr(),0,null(),null(),0))?;
        WinHttpSetTimeouts(session.0,5000,5000,5000,7000);
        let server=Handle::new(WinHttpConnect(session.0,wide("api.github.com").as_ptr(),443,0))?;
        let request=Handle::new(WinHttpOpenRequest(server.0,wide("GET").as_ptr(),wide("/repos/AbidQayyumBaharuddin/StretchPilot/releases/latest").as_ptr(),null(),null(),null(),WINHTTP_FLAG_SECURE))?;
        guard(WinHttpSendRequest(request.0,null(),0,null_mut(),0,0,0)!=0 && WinHttpReceiveResponse(request.0,null_mut())!=0,"GitHub request failed")?;
        let mut bytes=Vec::new();
        loop{
            let mut buf=[0u8;8192];
            let mut count=0;
            guard(WinHttpReadData(request.0,buf.as_mut_ptr().cast(),8192,&mut count)!=0,"Download failed")?;
            if count==0{break}
            bytes.extend_from_slice(&buf[..count as usize]);
            guard(bytes.len()<1024*1024,"Unexpected release metadata")?;
        }
        let data:serde_json::Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
        let tag=data["tag_name"].as_str().ok_or("GitHub release unavailable")?;
        guard(data["draft"]==false && data["prerelease"]==false,"Stable release expected")?;
        stable(tag,VERSION)
    }
}
#[test]
fn order(){
    let releases=["v1.3.0","2.0.0-alpha.2.1","2.0.0-alpha.3","2.0.0-alpha.3.1","2.0.0-beta.1","v2.0.0-beta.1.1",
        "2.0.0-beta.2","2.0.0-beta.10","v2.0.0","2.0.1-alpha.1","2.0.1","2.1.0","10.0.0"];
    for pair in releases.windows(2){
        assert!(version(pair[0]).unwrap()<version(pair[1]).unwrap(),"{pair:?}");
    }
    for bad in ["","v","2","2.0","2.0.0.0","2.0.x","2.0.0-","2.0.0-beta","2.0.0-beta.","2.0.0-rc.1","2.0.0-beta.1.2.3","vv2.0.0","2.0.0-beta.-1"]{
        assert_eq!(version(bad),None,"{bad}");
    }
}
#[test]
fn release_messages(){
    assert!(release_message("v1.3.0",VERSION).unwrap().ends_with("No newer stable build."));
    assert_eq!(release_message("v99.0.0",VERSION).unwrap(),"New stable release v99.0.0 available");
    assert!(release_message("v2.0.0","2.0.0-beta.1").unwrap().starts_with("New"));
    assert!(release_message("v2.0.0","2.0.0").unwrap().starts_with("Latest"));
    assert!(release_message("nightly",VERSION).is_err());
}
#[test]
fn only_newer_stable_releases_are_offered(){
    assert_eq!(stable("v2.0.0","2.0.0-beta.5").unwrap(),("New stable release v2.0.0 available".into(),Some("v2.0.0".into())));
    for (tag,current) in [("v1.3.0","2.0.0-beta.5"),("v2.0.0","2.0.0"),("v2.0.0","2.0.1-beta.1")]{
        assert_eq!(stable(tag,current).unwrap().1,None,"{tag} {current}");
    }
    for bad in ["v2.0.0-beta.6","v2.0.0-alpha.9","2.0.0","v2.00.0","v02.0.0","latest",""]{assert!(stable(bad,"2.0.0-beta.5").is_err(),"{bad}");}
}
#[test]
fn entered_sizes_are_exact(){
    for (text,size) in [("1740x1200",[1740,1200]),(" 1740 X 1200 ",[1740,1200]),("1740 × 1200",[1740,1200]),("640x480",[640,480]),("8192x4320",[8192,4320])]{
        assert_eq!(dimensions(text),Some(size),"{text}");
    }
    for bad in ["","x","1740","1740x","x1200","639x480","640x479","8193x480","640x8193","0640x480","1740x0480","+740x1200","-1740x1200",
        "1740.0x1200","1740x1200x60","1740*1200","1e3x1200","１740x1200","99999x1200"]{
        assert_eq!(dimensions(bad),None,"{bad}");
    }
}
// What 1.3.0 and earlier versions wrote.
#[test]
fn an_old_profile_is_read_but_starts_nothing(){
    let read=|text:&str|legacy_profile(text.as_bytes());
    let old=|more:&str|format!("\u{feff}{{\"profiles\":[{{\"mode\":\"1740x1200\",\"brightness\":true,\"level\":70{more}}}]}}\r\n");
    let profile=Settings{preset:2,brightness:70,..Settings::default()};
    for more in ["",",\"laptop\":true",",\"game\":\"VALORANT\"",",\"game\":\"valorant\",\"detect\":true,\"login\":true,\"updates\":true,\"hidden\":true"]{
        assert_eq!(read(&old(more)),Some(profile),"{more}");
    }
    // Only a clear no turns the laptop stretch off.
    assert_eq!(read(&old(",\"laptop\":false")),Some(Settings{disable_stretch:true,..profile}));
    // Before there were several profiles, and a size that is not in the list.
    assert_eq!(read(r#"{"mode":"1500x1000","brightness":false,"level":40}"#),Some(Settings{custom:Some([1500,1000]),brightness:40,keep_brightness:true,..Settings::default()}));
    // The slider starts at 10%. A darker level is left alone instead of raised.
    assert_eq!(read(r#"{"mode":"1740x1200","brightness":true,"level":5}"#),Some(Settings{preset:2,brightness:10,keep_brightness:true,..Settings::default()}));
    // The first profile that is valid and for VALORANT.
    let several=r#"{"profiles":[{"game":"Counter-Strike 2","mode":"1280x960","brightness":true,"level":80},{"mode":"1280","brightness":true,"level":80},
        {"mode":"1280x960","brightness":"yes","level":80},{"mode":"1280x960","brightness":true,"level":0},{"mode":"1740x1200","brightness":true,"level":70}]}"#;
    assert_eq!(read(several),Some(profile));
    for bad in ["","[]","{}","null",r#"{"profiles":[]}"#,r#"{"profiles":{}}"#,r#"{"game":"Counter-Strike 2","mode":"1740x1200","brightness":true,"level":70}"#]{
        assert_eq!(read(bad),None,"{bad}");
    }
    assert_eq!(legacy_profile(&[old("").as_bytes(),&[b' ';LIMIT]].concat()),None);
}
#[test]
fn label_matches_version(){
    let (_,stage,[major,minor])=version(VERSION).unwrap();
    let number=if minor==0{format!("{major}")}else{format!("{major}.{minor}")};
    assert_eq!(LABEL,match stage{0=>format!("Alpha {number}"),1=>format!("Beta {number}"),_=>VERSION.into()});
}
// Synthetic data and a temporary folder only. Nothing here reads the real
// settings file or opens the registry.
#[cfg(test)]
mod tests{
    use super::*;
    use std::{cell::{Cell,RefCell},collections::HashMap,ffi::OsString,os::windows::{ffi::OsStringExt,fs::OpenOptionsExt}};
    // As written by Alpha 3.
    const SAVED:&str="{\n  \"preset\": 1,\n  \"brightness\": 75,\n  \"detect\": false,\n  \"hidden\": true,\n  \"login\": false,\n  \"updates\": true\n}";
    const STORED:Settings=Settings{preset:1,brightness:75,detect:false,hidden:true,login:false,updates:true,
        custom:None,keep_brightness:false,disable_stretch:false,poll:false,taskbar:false,approval:None};
    fn decode(data:impl AsRef<[u8]>)->Option<Settings>{Settings::decode(data.as_ref())}
    fn with(field:&str,value:&str)->String{
        let mut out=String::new();
        for line in SAVED.lines(){
            let name=line.split('"').nth(1).unwrap_or("");
            if name==field{out+=&format!("\"{field}\": {value}{}",if line.ends_with(','){","}else{""});}else{out+=line;}
            out.push('\n');
        }
        assert_ne!(out.trim_end(),SAVED,"{field} unchanged");
        out
    }
    #[test] fn presets_keep_their_saved_index(){
        // The index is stored on disk, so reordering would change a saved resolution.
        for (i,size) in [[2320,1600],[2400,1600],[1740,1200],[1920,1440],[1920,1080],[1280,1024]].into_iter().enumerate(){
            assert_eq!(PRESETS[i].0[..2],size);
        }
        for (i,(mode,label)) in PRESETS.into_iter().enumerate(){
            let parts:Vec<f64>=label.split(" : ").map(|n|n.parse().unwrap()).collect();
            let [w,h,hz,depth]=mode;
            // 1568 x 1080 is the usual rounding of 1.45 : 1.
            assert!((w as f64/h as f64-parts[0]/parts[1]).abs()<0.003 && w<=BASE[0] && h<=BASE[1] && [hz,depth]==BASE[2..],"{mode:?}");
            assert!(RATIOS.contains(&label) && PRESETS.iter().filter(|p|p.0==mode).count()==1,"{mode:?}");
            assert_eq!(too_narrow(mode),["5 : 4","4 : 3"].contains(&label),"{mode:?}");
            let p=Settings{preset:i,brightness:40,..Default::default()};
            let text=format!("{w} × {h} ({label}) at 165 Hz with 40% brightness.");
            assert_eq!(p.summary(),if too_narrow(mode){format!("{text} {TOO_NARROW}")}else{text});
            p.apply();
            assert_eq!((target(),level()),(mode,40));
        }
        Settings::default().apply();
    }
    #[test] fn only_offered_resolutions_are_choices_largest_first(){
        // What the reference laptop offers at 165 Hz.
        let offered=[[1280,1024],[1024,768],[1600,1200],[2048,1536],[1740,1200],[2320,1600],[2560,1600],[1920,1200],[1920,1080]]
            .map(|[w,h]|[w,h,165,32]);
        let sizes=|ratio|choices(ratio,&offered).into_iter().map(|i|PRESETS[i].0[0]).collect::<Vec<_>>();
        assert_eq!(RATIOS.map(sizes),[vec![1280],vec![2048,1600,1024],vec![2320,1740],vec![],vec![2560,1920],vec![1920]]);
        assert_eq!(best("16 : 10",&offered).map(|i|PRESETS[i].0[0]),Some(1920));
        assert_eq!(best("16 : 10",&[BASE]),None);
        // A smaller laptop. Windows can list sizes beyond its desktop as well.
        std::thread::spawn(move||{
            select_desktop([1920,1200,165,32]).unwrap();
            let sizes=|ratio|choices(ratio,&offered).into_iter().map(|i|PRESETS[i].0[0]).collect::<Vec<_>>();
            assert_eq!(RATIOS.map(sizes),[vec![1280],vec![1600,1024],vec![1740],vec![],vec![1920],vec![1920]]);
            assert_eq!((best("16 : 10",&offered),best("16 : 9",&offered)),(None,Some(4)));
        }).join().unwrap();
        // The same size at another refresh rate does not count.
        assert!(choices("16 : 9",&[[1920,1080,60,32]]).is_empty());
        assert_eq!((PRESETS[best("4 : 3",&offered).unwrap()].0[0],best("3 : 2",&offered),best("1.45 : 1",&[])),(2048,None,None));
        // Most stretched first.
        let widths=RATIOS.map(|r|{let m=PRESETS.iter().find(|p|p.1==r).unwrap().0;m[0]*1000/m[1]});
        assert!(widths.is_sorted(),"{widths:?}");
    }
    #[test] fn format_is_unchanged(){
        assert_eq!(String::from_utf8(serde_json::to_vec_pretty(&STORED).unwrap()).unwrap(),SAVED);
        assert_eq!(decode(SAVED),Some(STORED));
        // Order, spacing and fields from a newer version do not matter.
        assert_eq!(decode(" \r\n\t{\"future\":[1],\"updates\":true,\"login\":false,\"hidden\":true,\"detect\":false,\"brightness\":75,\"preset\":1}\n"),Some(STORED));
    }
    #[test] fn every_valid_combination_survives_a_round_trip(){
        for preset in 0..PRESETS.len(){
            for brightness in 10..=100{
                for bits in 0..16{
                    let on=|n:u32|bits>>n&1==1;
                    let p=Settings{preset,brightness,detect:on(0),hidden:on(1),login:on(2),updates:on(3),..Settings::default()};
                    assert_eq!(decode(serde_json::to_vec_pretty(&p).unwrap()),Some(p));
                }
            }
        }
    }
    #[test] fn defaults_start_nothing(){
        let p=Settings::default();
        assert!(!p.detect && !p.hidden && !p.login && !p.updates && !p.poll && p.approval.is_none());
        assert_eq!((p.preset,p.brightness),(0,100));
        assert_eq!(PRESETS[0].0,[2320,1600,165,32]);
    }
    #[test] fn out_of_range_values_are_rejected(){
        for level in 0..=255u8{
            if level!=75{assert_eq!(decode(with("brightness",&level.to_string())).is_some(),(10..=100).contains(&level),"{level}");}
        }
        for preset in [&PRESETS.len().to_string()[..],"255","4294967296","18446744073709551615","18446744073709551616","-1","1.5","\"1\"","null"]{
            assert_eq!(decode(with("preset",preset)),None,"{preset}");
        }
        for level in ["256","-1","75.5","1e2","\"75\"","null","true"]{assert_eq!(decode(with("brightness",level)),None,"{level}");}
        for field in ["detect","hidden","login","updates"]{
            for value in ["0","1","\"true\"","null","[true]","TRUE"]{assert_eq!(decode(with(field,value)),None,"{field} {value}");}
        }
    }
    #[test] fn damaged_files_are_rejected(){
        for end in 0..SAVED.len(){assert_eq!(decode(&SAVED[..end]),None,"{end}");}
        for field in ["preset","brightness","detect","hidden","login","updates"]{
            let mut value:serde_json::Value=serde_json::from_str(SAVED).unwrap();
            value.as_object_mut().unwrap().remove(field).unwrap();
            assert_eq!(decode(value.to_string()),None,"{field} missing");
        }
        for data in [&b""[..],b"null",b"{}",b"[]",b"\0\0\0\0",b"\xff\xfe{\0"]{assert_eq!(decode(data),None);}
        for tail in ["x","{}","\0",SAVED]{assert_eq!(decode(format!("{SAVED}{tail}")),None);}
        assert_eq!(decode(format!("\u{feff}{SAVED}")),None);
        let padded=format!("{SAVED}{}"," ".repeat(LIMIT-SAVED.len()));
        assert_eq!(decode(&padded),Some(STORED));
        for tail in [" ","x"]{assert_eq!(decode(format!("{padded}{tail}")),None);}
    }
    #[test] fn damage_never_enables_detection_or_sign_in(){
        // A bare list of values used to be accepted, with detection on.
        assert_eq!(decode("[0,100,true,true,true,true]"),None);
        for extra in ["\"detect\":true","\"login\":true"]{
            assert_eq!(decode(SAVED.replacen('{',&format!("{{{extra},"),1)),None,"repeated {extra}");
        }
        assert_eq!(decode(SAVED.replacen('{',"{\"Detect\":true,",1)),Some(STORED));
        let mut data=SAVED.as_bytes().to_vec();
        for i in 0..data.len(){
            let original=data[i];
            for byte in 0..=255{
                data[i]=byte;
                if let Some(p)=decode(&data){
                    assert!(!p.detect && !p.login && p.preset<PRESETS.len() && (10..=100).contains(&p.brightness),"{i} {byte}");
                }
            }
            data[i]=original;
        }
    }
    struct Folder(PathBuf);
    impl Folder{
        fn new(name:&str)->Self{
            let path=std::env::temp_dir().join(format!("stretchpilot-test-{}-{name}",std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Folder{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    // Real files. Waiting releases the hold instead of sleeping, so nothing
    // here depends on timing.
    struct Held(RefCell<Option<fs::File>>,bool);
    impl Held{
        fn none()->Self{Self(RefCell::new(None),false)}
        fn new(path:&Path,share:u32,released:bool)->Self{
            Self(RefCell::new(Some(OpenOptions::new().read(true).share_mode(share).open(path).unwrap())),released)
        }
    }
    impl Disk for Held{
        type File=fs::File;
        fn read(&self,path:&Path)->io::Result<Vec<u8>>{Files.read(path)}
        fn write(&self,path:&Path,data:&[u8])->io::Result<fs::File>{Files.write(path,data)}
        fn flush(&self,file:fs::File)->io::Result<()>{Files.flush(file)}
        fn replace(&self,from:&Path,to:&Path)->io::Result<()>{Files.replace(from,to)}
        fn wait(&self){if self.1{self.0.take();}}
    }
    #[test] fn files_are_replaced_whole_or_not_at_all(){
        let folder=Folder::new("settings");
        let (disk,dir)=(Held::none(),&folder.0);
        let (file,tmp)=(dir.join("alpha3.json"),dir.join("alpha3.json.tmp"));
        assert_eq!(Settings::read_from(&disk,dir).unwrap_err().kind(),io::ErrorKind::NotFound);
        assert_eq!(Settings::load_from(&disk,dir),Settings::default());
        // Left by an interrupted save, and longer than the next one.
        fs::write(&tmp,"x".repeat(500)).unwrap();
        fs::write(&file,"{\"detect\":true").unwrap();
        assert_eq!(Settings::read_from(&disk,dir).unwrap(),None);
        assert_eq!(Settings::load_from(&disk,dir),Settings::default());
        STORED.save_to(&disk,dir).unwrap();
        assert!(!tmp.exists());
        assert_eq!(fs::read_to_string(&file).unwrap(),SAVED);
        // A failed save keeps the previous settings.
        fs::create_dir(&tmp).unwrap();
        assert!(Settings::default().save_to(&disk,dir).is_err());
        assert_eq!(Settings::load_from(&disk,dir),STORED);
        // Valid settings followed by junk past the limit are not cut short.
        fs::write(&file,format!("{SAVED}{}x"," ".repeat(LIMIT-SAVED.len()))).unwrap();
        assert_eq!(Settings::load_from(&disk,dir),Settings::default());
        // A folder in place of the file.
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert_eq!(Settings::load_from(&disk,dir),Settings::default());
    }
    #[test] fn a_brief_hold_by_another_program_is_tolerated(){
        let folder=Folder::new("held");
        let (dir,file)=(&folder.0,folder.0.join("alpha3.json"));
        STORED.save_to(&Held::none(),dir).unwrap();
        // No sharing: reading used to return the defaults.
        assert_eq!(Settings::load_from(&Held::new(&file,0,true),dir),STORED);
        // Shared for reading only: saving used to fail.
        let next=Settings{brightness:30,..STORED};
        next.save_to(&Held::new(&file,1,true),dir).unwrap();
        assert_eq!(Settings::load_from(&Held::none(),dir),next);
        // A held leftover temporary file.
        let tmp=dir.join("alpha3.json.tmp");
        fs::write(&tmp,"old").unwrap();
        STORED.save_to(&Held::new(&tmp,1,true),dir).unwrap();
        assert_eq!(Settings::load_from(&Held::none(),dir),STORED);
    }
    #[test] fn a_lasting_hold_is_reported_and_keeps_the_settings(){
        let folder=Folder::new("locked");
        let (dir,file)=(&folder.0,folder.0.join("alpha3.json"));
        STORED.save_to(&Held::none(),dir).unwrap();
        {
            let disk=Held::new(&file,0,false);
            assert!(Settings::read_from(&disk,dir).is_err());
            assert_eq!(Settings::load_from(&disk,dir),Settings::default());
            assert!(Settings::default().save_to(&disk,dir).is_err());
        }
        assert_eq!(Settings::load_from(&Held::none(),dir),STORED);
        let set=|on|{let mut p=fs::metadata(&file).unwrap().permissions();p.set_readonly(on);fs::set_permissions(&file,p).unwrap();};
        set(true);
        let result=Settings::default().save_to(&Held::none(),dir);
        set(false);
        assert!(result.is_err());
        assert_eq!(Settings::load_from(&Held::none(),dir),STORED);
    }

    #[test] fn real_disk_steps_flush_and_wait(){
        let folder=Folder::new("steps");
        let path=folder.0.join("a");
        Files.flush(Files.write(&path,b"x").unwrap()).unwrap();
        // Windows refuses to flush a read-only handle, so this shows it is asked to.
        assert!(Files.flush(fs::File::open(&path).unwrap()).is_err());
        let start=Instant::now();
        Files.wait();
        assert!(start.elapsed()>=Duration::from_millis(40));
    }

    // In-memory disk. Data is volatile until flushed, and a power cut turns
    // unflushed data into zeros while names survive, as NTFS can.
    #[derive(Default)]
    struct Fake{
        files:RefCell<HashMap<PathBuf,(Vec<u8>,bool)>>,
        steps:Cell<usize>,stop:Option<(usize,Moment)>,stopped:Cell<bool>,
        refuse:Cell<(&'static str,i32,u32)>,waits:Cell<u32>,
    }
    #[derive(Clone,Copy,Debug,PartialEq)]
    enum Moment{Before,During,After}
    impl Fake{
        fn step<T>(&self,name:&str,act:impl FnOnce(bool)->io::Result<T>)->io::Result<T>{
            let gone=||io::Error::other("stopped");
            if self.stopped.get(){return Err(gone())}
            let (what,code,left)=self.refuse.get();
            if what==name && left>0{
                self.refuse.set((what,code,left-1));
                return Err(io::Error::from_raw_os_error(code))
            }
            let now=self.steps.replace(self.steps.get()+1);
            let moment=self.stop.filter(|s|s.0==now).map(|s|s.1);
            if moment.is_some(){self.stopped.set(true);}
            if moment==Some(Moment::Before){return Err(gone())}
            let result=act(moment==Some(Moment::During));
            if moment.is_some(){Err(gone())}else{result}
        }
        fn restart(self,power_cut:bool)->Self{
            let mut files=self.files.into_inner();
            if power_cut{for (data,durable) in files.values_mut(){if !*durable{data.fill(0);}}}
            Self{files:RefCell::new(files),..Default::default()}
        }
    }
    impl Disk for Fake{
        type File=PathBuf;
        fn read(&self,path:&Path)->io::Result<Vec<u8>>{
            self.step("read",|_|self.files.borrow().get(path).map(|f|f.0.clone()).ok_or(io::Error::from_raw_os_error(2)))
        }
        fn write(&self,path:&Path,data:&[u8])->io::Result<PathBuf>{
            self.step("write",|half|{
                let end=if half{data.len()/2}else{data.len()};
                self.files.borrow_mut().insert(path.into(),(data[..end].to_vec(),false));
                Ok(path.into())
            })
        }
        fn flush(&self,file:PathBuf)->io::Result<()>{
            self.step("flush",|half|{self.files.borrow_mut().get_mut(&file).unwrap().1 = !half;Ok(())})
        }
        fn replace(&self,from:&Path,to:&Path)->io::Result<()>{
            // The rename is atomic, so stopping during it means it did not happen.
            self.step("replace",|half|{
                let mut files=self.files.borrow_mut();
                if !half{let data=files.remove(from).unwrap();files.insert(to.into(),data);}
                Ok(())
            })
        }
        fn wait(&self){self.waits.set(self.waits.get()+1);}
    }
    fn stored()->Fake{
        let disk=Fake::default();
        STORED.save_to(&disk,Path::new("x")).unwrap();
        disk.restart(false)
    }
    #[test] fn an_interrupted_save_keeps_the_old_or_the_new_settings(){
        let dir=Path::new("x");
        let next=Settings{preset:3,brightness:30,detect:true,hidden:false,login:true,updates:false,..Settings::default()};
        let (mut kept,mut replaced)=(0,0);
        for power_cut in [false,true]{
            for step in 0..3{
                for moment in [Moment::Before,Moment::During,Moment::After]{
                    for first in [false,true]{
                        let case=format!("step {step} {moment:?}, power cut {power_cut}, first save {first}");
                        let old=if first{Settings::default()}else{STORED};
                        let disk=Fake{stop:Some((step,moment)),..if first{Fake::default()}else{stored()}};
                        assert!(next.save_to(&disk,dir).is_err(),"{case}");
                        let disk=disk.restart(power_cut);
                        let found=Settings::load_from(&disk,dir);
                        assert!(found==old || found==next,"{case}: {found:?}");
                        if found==next{replaced+=1}else{kept+=1}
                        // Whatever was left behind, the next save works.
                        next.save_to(&disk,dir).unwrap();
                        assert_eq!(Settings::load_from(&disk.restart(true),dir),next,"{case}");
                    }
                }
            }
        }
        assert_eq!((kept,replaced),(32,4));
    }
    #[test] fn only_temporary_refusals_are_retried(){
        let dir=Path::new("x");
        for code in [5,32,33]{
            for times in 0..=7{
                for name in ["read","write","flush","replace"]{
                    let case=format!("{name} {code} x{times}");
                    let disk=stored();
                    disk.refuse.set((name,code,times));
                    let ok=times<=5;
                    if name=="read"{
                        assert_eq!(Settings::load_from(&disk,dir),if ok{STORED}else{Settings::default()},"{case}");
                    }else{
                        let next=Settings{brightness:30,..STORED};
                        assert_eq!(next.save_to(&disk,dir).is_ok(),ok,"{case}");
                        disk.refuse.set(("",0,0));
                        assert_eq!(Settings::load_from(&disk,dir),if ok{next}else{STORED},"{case}");
                    }
                    assert_eq!(disk.waits.get(),times.min(5),"{case}");
                }
            }
        }
        // Disk full, write-protected, and not found fail at once.
        for code in [112,19,2]{
            for name in ["write","flush","replace"]{
                let disk=stored();
                disk.refuse.set((name,code,1));
                assert_eq!(Settings::default().save_to(&disk,dir).unwrap_err().raw_os_error(),Some(code));
                assert_eq!((Settings::load_from(&disk,dir),disk.waits.get()),(STORED,0),"{name} {code}");
            }
        }
        // A first launch is not delayed.
        let disk=Fake::default();
        assert_eq!((Settings::load_from(&disk,dir),disk.waits.get()),(Settings::default(),0));
    }

    fn entry(path:&[u16])->Result<Vec<u16>>{
        startup_entry(true,||Ok(PathBuf::from(OsString::from_wide(path)))).map(Option::unwrap)
    }
    // How Windows itself splits the command.
    fn arguments(command:&[u16])->Vec<Vec<u16>>{
        unsafe{
            let mut count=0;
            let list=windows_sys::Win32::UI::Shell::CommandLineToArgvW(command.as_ptr(),&mut count);
            assert!(!list.is_null());
            let out=(0..count as usize).map(|i|{
                let text=*list.add(i);
                let len=(0..).take_while(|&n|*text.add(n)!=0).count();
                std::slice::from_raw_parts(text,len).to_vec()
            }).collect();
            windows_sys::Win32::Foundation::LocalFree(list as _);
            out
        }
    }
    #[test] fn startup_command_reaches_windows_intact(){
        let login:Vec<u16>="--login".encode_utf16().collect();
        let mut paths:Vec<Vec<u16>>=[r"C:\StretchPilot\a.exe",r"C:\Program Files\Stretch  Pilot\a b.exe",r"D:\it's 100% & (new)^;,=\a.exe",
            r"C:\Pengguna\Ünïcødé 游戏 игра\a.exe","C:\\\u{1f3ae} games\\a.exe",r"\\server\share name\a.exe",r"C:\folder --login\a.exe"]
            .iter().map(|p|p.encode_utf16().collect()).collect();
        // Legal in an NTFS name, not valid Unicode. It used to become U+FFFD.
        paths.push([67,58,92,0xd800,92,97].to_vec());
        for path in paths{
            let command=entry(&path).unwrap();
            assert_eq!(arguments(&command),[path.clone(),login.clone()]);
            assert_eq!(command.iter().position(|&c|c==0),Some(command.len()-1),"one terminator, at the end");
            assert_eq!(byte_count(&command) as usize,(path.len()+10+1)*2);
        }
    }
    #[test] fn startup_command_respects_the_windows_limit(){
        // Two quotes and " --login" leave 250 characters, counted in UTF-16.
        let path=|len:usize,c:&str|->Vec<u16>{
            let mut p:Vec<u16>=r"C:\".encode_utf16().collect();
            while p.len()<len{p.extend(c.encode_utf16());}
            p
        };
        for c in ["x","é"]{
            assert_eq!(entry(&path(250,c)).unwrap().len(),261);
            assert!(entry(&path(251,c)).unwrap_err().contains("too long"));
        }
        assert_eq!(path(251,"\u{1f3ae}").len(),251);
        assert!(entry(&path(251,"\u{1f3ae}")).is_err());
    }
    #[test] fn turning_sign_in_off_needs_no_path(){
        assert_eq!(startup_entry(false,||panic!()),Ok(None));
        assert_eq!(startup_entry(true,||Err(io::Error::other("no path"))),Err("no path".into()));
    }
}
