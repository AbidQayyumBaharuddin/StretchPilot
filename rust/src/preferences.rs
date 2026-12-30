use super::*;
use windows_sys::Win32::{System::Registry::*,Networking::WinHttp::*};
use std::ptr::{null,null_mut};

pub fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
pub const PRESETS:[(Mode,&str);5]=[
    ([2320,1600,165,32],"1.45 : 1"),([2400,1600,165,32],"3 : 2"),
    ([1740,1200,165,32],"1.45 : 1"),([1920,1440,165,32],"4 : 3"),([1920,1080,165,32],"16 : 9")
];
#[derive(Clone,Copy,Debug,serde::Serialize,serde::Deserialize)]
pub struct Settings{
    pub preset:usize,pub brightness:u8,pub detect:bool,pub hidden:bool,pub login:bool,pub updates:bool,
}
impl Default for Settings{
    fn default()->Self{Self{preset:0,brightness:100,detect:false,hidden:false,login:false,updates:false}}
}
impl Settings{
    pub fn load()->Self{
        fs::read(root().join("alpha3.json")).ok()
            .and_then(|b|serde_json::from_slice::<Self>(&b).ok())
            .filter(|s|s.preset<PRESETS.len() && (10..=100).contains(&s.brightness))
            .unwrap_or_default()
    }
    pub fn save(self)->Result<()>{
        let tmp=root().join("alpha3.json.tmp");
        fs::write(&tmp,serde_json::to_vec_pretty(&self).unwrap()).map_err(|e|e.to_string())?;
        fs::rename(tmp,root().join("alpha3.json")).map_err(|e|e.to_string())
    }
    pub fn apply(self){PROFILE.with(|p|p.set((PRESETS[self.preset].0,self.brightness)))}
    pub fn summary(self)->String{
        let (m,ratio)=PRESETS[self.preset];
        format!("{} × {}    /    {}    /    {} Hz    /    {}% brightness",m[0],m[1],ratio,m[2],self.brightness)
    }
}
// Per-user startup only. Windows still asks for elevation on launch.
pub fn login(enable:bool)->Result<()>{
    let path=std::env::current_exe().map_err(|e|e.to_string())?;
    let command=wide(&format!("\"{}\" --login",path.display()));
    let name=wide("StretchPilotRustAlpha3");
    let mut key=0;
    unsafe{
        let e=RegOpenKeyExW(HKEY_CURRENT_USER,wide(r"Software\Microsoft\Windows\CurrentVersion\Run").as_ptr(),0,KEY_SET_VALUE,&mut key);
        guard(e==0,"Cannot access Windows startup settings")?;
        let result=if enable{RegSetValueExW(key,name.as_ptr(),0,REG_SZ,command.as_ptr().cast(),(command.len()*2) as u32)}
            else{RegDeleteValueW(key,name.as_ptr())};
        RegCloseKey(key);
        guard(result==0 || (!enable && result==2),"Cannot change Windows startup settings")
    }
}

struct Handle(*mut core::ffi::c_void);
impl Drop for Handle{fn drop(&mut self){unsafe{WinHttpCloseHandle(self.0);}}}
impl Handle{
    fn new(p:*mut core::ffi::c_void)->Result<Self>{
        if p.is_null(){Err(io::Error::last_os_error().to_string())}else{Ok(Self(p))}
    }
}
fn version(tag:&str)->Option<(u32,u32,u32,bool,u32,u32)>{
    let (base,pre)=tag.trim_start_matches('v').split_once("-alpha.").map_or((tag.trim_start_matches('v'),None),|(a,b)|(a,Some(b)));
    let mut n=base.split('.');
    let parts=(n.next()?.parse().ok()?,n.next()?.parse().ok()?,n.next()?.parse().ok()?);
    if n.next().is_some(){return None}
    let mut a=pre.unwrap_or("0").split('.');
    let alpha=a.next()?.parse().ok()?;
    let patch=a.next().unwrap_or("0").parse().ok()?;
    if a.next().is_some(){return None}
    Some((parts.0,parts.1,parts.2,pre.is_none(),alpha,patch))
}
pub fn check_release()->Result<String>{
    unsafe{
        let session=Handle::new(WinHttpOpen(wide("StretchPilot/2.0-alpha3").as_ptr(),0,null(),null(),0))?;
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
        let latest=version(tag).ok_or("Unrecognized release version")?;
        let newer=latest>version(env!("CARGO_PKG_VERSION")).unwrap();
        Ok(if newer{format!("New stable release {tag} available")}else{format!("Latest stable release {tag}. No newer stable build.")})
    }
}
#[test]
fn order(){
    assert!(version("v1.3.0")<version("2.0.0-alpha.3"));
    assert!(version("v2.0.0")>version("2.0.0-alpha.3"));
    assert!(version("2.0.0-alpha.2.1")<version("2.0.0-alpha.3"));
}
