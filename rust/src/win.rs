// Windows x64 ABI. The only mutable device operations take a verified DISPLAY ID.
use super::{Mode, Result};
use std::{mem::{size_of, zeroed}, ptr::{null, null_mut}, sync::atomic::{AtomicBool, AtomicU8, Ordering}};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Path {
    source: [u32; 5],
    target: [u32; 12],
    flags: u32,
}

#[repr(C)]
struct Name {
    header: [u32; 5],
    details: [u32; 4],
    label: [u16; 64],
    path: [u16; 128],
}

#[repr(C)]
struct DevMode {
    device: [u16; 32],
    spec: u16, driver: u16, size: u16, extra: u16,
    fields: u32,
    settings: [u32; 23],
    depth: u32, width: u32, height: u32, flags: u32, hz: u32,
    tail: [u32; 8],
}

#[repr(C)]
struct Process {
    size: u32, usage: u32, pid: u32, heap: usize,
    rest: [u32; 5], name: [u16; 260],
}

const _: () = {
    assert!(size_of::<DevMode>() == 220);
    assert!(std::mem::offset_of!(DevMode, depth) == 168);
    assert!(std::mem::offset_of!(DevMode, hz) == 184);
    assert!(std::mem::offset_of!(Process, name) == 44);
    assert!(size_of::<Name>() == 420);
    assert!(size_of::<Path>() == 72);
    assert!(size_of::<Process>() == 568);
};

#[link(name="user32")]
extern "system" {
    fn GetDisplayConfigBufferSizes(flags:u32, paths:*mut u32, modes:*mut u32)->i32;
    fn QueryDisplayConfig(flags:u32, n:*mut u32, paths:*mut Path, m:*mut u32, modes:*mut [u64;8], topology:*mut u32)->i32;
    fn DisplayConfigGetDeviceInfo(name:*mut Name)->i32;
    fn EnumDisplaySettingsW(device:*const u16, idx:u32, mode:*mut DevMode)->i32;
    fn ChangeDisplaySettingsExW(device:*const u16, mode:*mut DevMode, hwnd:isize, flags:u32, param:isize)->i32;
    fn RegisterHotKey(hwnd:isize,id:i32,modifiers:u32,vk:u32)->i32;
    fn PeekMessageW(msg:*mut [u64;6],hwnd:isize,min:u32,max:u32,remove:u32)->i32;
    fn GetForegroundWindow()->isize;
    fn GetWindowThreadProcessId(hwnd:isize,pid:*mut u32)->u32;
}
#[link(name="cfgmgr32")]
extern "system" {
    fn CM_Locate_DevNodeW(node:*mut u32,id:*mut u16,flags:u32)->u32;
    fn CM_Get_DevNode_Status(status:*mut u32,problem:*mut u32,node:u32,flags:u32)->u32;
    fn CM_Disable_DevNode(node:u32,flags:u32)->u32;
    fn CM_Enable_DevNode(node:u32,flags:u32)->u32;
}
#[link(name="kernel32")]
extern "system" {
    fn CreateMutexW(attributes:isize,owned:i32,name:*const u16)->isize;
    fn GetLastError()->u32;
    fn CreateToolhelp32Snapshot(flags:u32,id:u32)->isize;
    fn Process32FirstW(snapshot:isize,p:*mut Process)->i32;
    fn Process32NextW(snapshot:isize,p:*mut Process)->i32;
    fn ProcessIdToSessionId(pid:u32,session:*mut u32)->i32;
    fn CloseHandle(handle:isize)->i32;
}
#[link(name="shell32")]
extern "system" { fn IsUserAnAdmin()->i32; }

fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
fn read(s:&[u16])->String{
    String::from_utf16_lossy(&s[..s.iter().position(|x|*x==0).unwrap_or(s.len())])
}
fn check(code:i64, op:&str)->Result<()>{
    if code==0 {Ok(())} else {Err(format!("{op} failed ({code})"))}
}

// Blocked is the documented refusal when this process cannot reach the current
// desktop. It says nothing about the route, so it is neither a match nor a change.
pub enum RouteError{Blocked,Query(String),Topology(&'static str)}
pub fn route()->Result<Path>{
    query_route().map_err(|e|match e{
        RouteError::Blocked=>"Windows is not allowing display queries. Unlock the PC and try again".into(),
        RouteError::Query(s)=>s,
        RouteError::Topology(s)=>s.into()
    })
}
pub fn blocked()->bool{matches!(query_route(),Err(RouteError::Blocked))}
pub const ONLY_LAPTOP:&str="Use only the laptop screen";
// Another screen is in use, beside the laptop screen or instead of it.
pub fn other_screen()->bool{crowded(&query_route())}
fn crowded(answer:&std::result::Result<Path,RouteError>)->bool{
    match answer{
        Err(RouteError::Topology(reason))=>*reason==ONLY_LAPTOP,
        Ok(path)=>!path.internal(),
        _=>false
    }
}
fn query_error(code:i32,op:&str)->std::result::Result<(),RouteError>{
    if code==5{return Err(RouteError::Blocked)}
    check(code as i64,op).map_err(RouteError::Query)
}
pub fn query_route()->std::result::Result<Path,RouteError>{settled(ask_route)}
// The topology can change between the two calls of a query. Windows then says that the
// buffer is too small, and its documentation tells the caller to ask again.
fn settled<T>(ask:impl Fn()->std::result::Result<T,RouteError>)->std::result::Result<T,RouteError>{
    for _ in 0..4{
        match ask(){
            Err(RouteError::Query(e)) if e==RESIZED=>continue,
            answer=>return answer
        }
    }
    ask()
}
const RESIZED:&str="Display route failed (122)";
fn ask_route()->std::result::Result<Path,RouteError>{
    let (mut n,mut m)=(0,0);
    unsafe {
        query_error(GetDisplayConfigBufferSizes(2,&mut n,&mut m),"Display count")?;
        if !(1..=64).contains(&n) || !(1..=256).contains(&m){return Err(RouteError::Topology("Unexpected topology"))}
        let mut paths=vec![Path::default();n as usize];
        let mut modes=vec![[0u64;8];m as usize];
        query_error(QueryDisplayConfig(2,&mut n,paths.as_mut_ptr(),&mut m,modes.as_mut_ptr(),null_mut()),"Display route")?;
        if n!=1 {return Err(RouteError::Topology(ONLY_LAPTOP))}
        Ok(paths[0])
    }
}
impl Path {
    pub fn adapter_luid(&self)->[u32;2]{[self.target[0],self.target[1]]}
    pub fn same(&self,other:&Self)->bool{
        self.source[..3]==other.source[..3] && self.target[..3]==other.target[..3]
    }
    pub fn internal(&self)->bool{matches!(self.target[4],6|11|0x80000000)}
    pub fn panel(&self)->Result<String>{
        if !self.internal(){return Err("No internal panel".into())}
        let mut name:Name=unsafe{zeroed()};
        name.header=[2,size_of::<Name>() as u32,self.target[0],self.target[1],self.target[2]];
        check(unsafe{DisplayConfigGetDeviceInfo(&mut name)} as i64,"Panel identity")?;
        // Windows gives no usable name while the monitor is disabled.
        panel_id(&read(&name.path)).map_err(|_|"Built-in monitor unavailable. Restart Windows and try again".into())
    }
    // The resolution that the active screen itself prefers.
    pub fn native(&self)->Result<[u32;2]>{
        use windows_sys::Win32::Devices::Display::DISPLAYCONFIG_TARGET_PREFERRED_MODE as Preferred;
        let mut answer:Preferred=unsafe{zeroed()};
        let header=(&mut answer as *mut Preferred).cast::<[u32;5]>();
        unsafe{*header=[3,size_of::<Preferred>() as u32,self.target[0],self.target[1],self.target[2]];}
        check(unsafe{DisplayConfigGetDeviceInfo((&mut answer as *mut Preferred).cast())} as i64,"Recommended resolution")?;
        Ok([answer.width,answer.height])
    }
}
pub fn panel_id(path:&str)->Result<String>{
    let path=path.to_ascii_uppercase();
    let parts:Vec<_>=path.split('#').collect();
    if parts.len()!=4 || parts[0]!=r"\\?\DISPLAY" || !parts[3].starts_with('{')
        || parts[1..3].iter().any(|s|s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b"&_-".contains(&b))){
        return Err("Unrecognized display interface".into())
    }
    Ok(format!(r"DISPLAY\{}\{}",parts[1],parts[2]))
}
fn node(id:&str)->Result<u32>{
    let mut dev=0;
    check(unsafe{CM_Locate_DevNodeW(&mut dev,wide(id).as_mut_ptr(),0)} as i64,"Locate panel")?;
    Ok(dev)
}
pub fn problem(id:&str)->Result<u32>{
    let (mut flags,mut code)=(0,0);
    check(unsafe{CM_Get_DevNode_Status(&mut flags,&mut code,node(id)?,0)} as i64,"Panel status")?;
    Ok(if flags & 0x400!=0 {code} else {0})
}
pub fn toggle(id:&str,enable:bool)->Result<()>{
    let dev=node(id)?;
    if problem(id)?!=if enable {22}else{0}{return Err("Panel state changed".into())}
    // CM_DISABLE_UI_NOT_OK only. Never persist a disable across reboot.
    let code=unsafe{if enable{CM_Enable_DevNode(dev,0)}else{CM_Disable_DevNode(dev,1)}};
    check(code as i64,"Panel transition")
}
fn mode(index:u32)->Option<DevMode>{
    let mut dm:DevMode=unsafe{zeroed()};
    dm.size=size_of::<DevMode>() as u16;
    (unsafe{EnumDisplaySettingsW(null(),index,&mut dm)}!=0).then_some(dm)
}
// Every mode Windows offers on the main display.
pub fn modes()->Vec<Mode>{(0..4096).map_while(mode).map(|dm|dm.value()).collect()}
impl DevMode {
    fn value(&self)->Mode{[self.width,self.height,self.hz,self.depth]}
}
pub fn current()->Result<Mode>{
    mode(u32::MAX).map(|dm| dm.value()).ok_or_else(||"Cannot read desktop".into())
}
// The mode Windows returns to when a full-screen program lets go of the screen.
pub fn saved()->Result<Mode>{
    mode(u32::MAX-1).map(|dm| dm.value()).ok_or_else(||"Cannot read the saved desktop".into())
}
// Without a route the mode is only tested. With one it is applied, not saved, and only
// while that route is still the active one.
pub fn change(wanted:Mode,on:Option<&Path>)->Result<()>{
    commit(wanted,on.map(|path|(path,None)))
}
// Applies the mode and saves it as the desktop: CDS_UPDATEREGISTRY. Saving alone, with
// CDS_NORESET, reported success in a live test but was not kept during a full-screen game.
pub fn keep(wanted:Mode,path:&Path,id:&str,previous:Mode)->Result<()>{
    commit(wanted,Some((path,Some((id,previous)))))
}
type Saving<'a>=Option<(&'a str,Mode)>;
fn commit(wanted:Mode,on:Option<(&Path,Saving)>)->Result<()>{
    for i in 0..4096 {
        let Some(mut dm)=mode(i) else {break};
        if dm.value()!=wanted {continue}
        dm.fields=0x5c0000;
        if unsafe{ChangeDisplaySettingsExW(null(),&mut dm,0,2,0)}!=0 {continue}
        let Some((path,persistent))=on else{return Ok(())};
        // Pin persistent writes to the original GDI source, even if the primary changes.
        #[repr(C)]
        struct Source{header:[u32;5],name:[u16;32]}
        let mut source:Source=unsafe{zeroed()};
        let device=if let Some((id,previous))=persistent{
            source.header=[1,size_of::<Source>() as u32,path.source[0],path.source[1],path.source[2]];
            check(unsafe{DisplayConfigGetDeviceInfo((&mut source as *mut Source).cast())} as i64,"Desktop source")?;
            let now=route()?;
            if source.name[0]==0 || !source.name.contains(&0) || !now.same(path) || now.panel()?!=id || problem(id)?!=0 || saved()?!=previous{
                return Err("Display changed before saving desktop".into())
            }
            source.name.as_ptr()
        }else{
            // The monitor entry may be disabled here, which hides the name of the panel.
            if !route()?.same(path){return Err("Display changed before the mode was applied".into())}
            null()
        };
        let flags=persistent.is_some() as u32;
        return check(unsafe{ChangeDisplaySettingsExW(device,&mut dm,0,flags,0)} as i64,"Change mode")
    }
    Err(format!("Windows does not offer {} x {} at {} Hz on this screen. Choose another resolution",wanted[0],wanted[1],wanted[2]))
}
pub fn game()->Result<(bool,bool)>{
    let ids=game_ids()?;
    Ok((!ids.is_empty(),ids.contains(&foreground_pid())))
}
pub fn foreground_pid()->u32{
    let mut fg=0;
    unsafe{GetWindowThreadProcessId(GetForegroundWindow(),&mut fg);}
    fg
}
pub fn game_ids()->Result<Vec<u32>>{
    unsafe {
        let mut session=0;
        if ProcessIdToSessionId(std::process::id(),&mut session)==0 || session==0{return Err("No interactive session".into())}
        let snapshot=CreateToolhelp32Snapshot(2,0);
        if snapshot == -1 {return Err("Cannot list processes".into())}
        let mut p:Process=zeroed();
        p.size=size_of::<Process>() as u32;

        let mut ok=Process32FirstW(snapshot,&mut p);
        let mut found=Vec::new();
        while ok!=0 {
            if p.name[0]==86 || p.name[0]==118 {
                let name=read(&p.name);
                if name.eq_ignore_ascii_case("VALORANT.exe") || name.eq_ignore_ascii_case("VALORANT-Win64-Shipping.exe"){
                    let mut other=0;
                    if ProcessIdToSessionId(p.pid,&mut other)!=0 && other==session{
                        found.push(p.pid);
                    }
                }
            }
            ok=Process32NextW(snapshot,&mut p);
        }
        let end=GetLastError();
        CloseHandle(snapshot);
        if end!=18 {return Err(format!("Process enumeration failed ({end})"))}
        Ok(found)
    }
}
static STOP:AtomicBool=AtomicBool::new(false);
pub static ACTIVE:AtomicBool=AtomicBool::new(false);
// Why the app itself is ending. A stop alone only ends detection.
pub const QUIT:u8=1;
pub const SIGN_OUT:u8=2;
static LEAVING:AtomicU8=AtomicU8::new(0);
pub fn stop(){STOP.store(true,Ordering::SeqCst)}
// Windows can end the session after the user has chosen Quit, never the other way round.
pub fn leave(why:u8){LEAVING.fetch_max(why,Ordering::SeqCst);stop()}
pub fn leaving()->u8{LEAVING.load(Ordering::SeqCst)}
pub fn reset(){LEAVING.store(0,Ordering::SeqCst);STOP.store(false,Ordering::SeqCst)}
pub struct Lock(isize);
impl Drop for Lock{
    fn drop(&mut self){
        unsafe{
            windows_sys::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey(0,41);
            windows_sys::Win32::System::Threading::ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}
pub fn stopped()->bool{
    let mut msg=[0u64;6];
    // Reading the message removes it, so remember the hotkey for everyone who asks later.
    if unsafe{PeekMessageW(&mut msg,0,0x312,0x312,1)}!=0{stop()}
    STOP.load(Ordering::SeqCst)
}
pub fn arm()->Result<Lock>{
    unsafe{
        if IsUserAnAdmin()==0{return Err("Restart as administrator for live tests".into())}
        // Held to worker exit, using the stable engine's own exclusion name.
        let name=wide(r"Local\ValorantStretchV2");
        let lock=CreateMutexW(0,1,name.as_ptr());
        if lock==0 || GetLastError()==183{if lock!=0{CloseHandle(lock);}return Err("Another StretchPilot is using the display. Quit it, or wait a moment and try again".into())}
        let guard=Lock(lock);
        if RegisterHotKey(0,41,0x4003,0x79)==0{
            return Err("Could not arm Ctrl+Alt+F10".into())
        }
        Ok(guard)
    }
}

pub fn recovery_lock()->Result<()>{
    #[link(name="kernel32")]
    extern "system" { fn WaitForSingleObject(handle:isize,timeout:u32)->u32; }
    unsafe{
        if IsUserAnAdmin()==0{return Err("Administrator required".into())}
        let lock=CreateMutexW(0,0,wide(r"Local\ValorantStretchV2").as_ptr());
        if lock==0 || !matches!(WaitForSingleObject(lock,8000),0|128){
            return Err("Recovery guard could not acquire lock".into())
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn another_screen_is_told_apart_from_other_answers(){
        let on=|kind|{let mut path=Path::default();path.target[4]=kind;Ok(path)};
        // Embedded DisplayPort, LVDS and internal. Then HDMI, DisplayPort and wireless.
        for kind in [11,6,0x80000000]{assert!(!crowded(&on(kind)));}
        for kind in [5,10,15]{assert!(crowded(&on(kind)));}
        assert!(crowded(&Err(RouteError::Topology(ONLY_LAPTOP))));
        for other in [RouteError::Blocked,RouteError::Query("x".into()),RouteError::Topology("Unexpected topology")]{
            assert!(!crowded(&Err(other)));
        }
    }
    #[test] fn a_query_is_repeated_when_the_topology_changes_during_it(){
        let asked=std::cell::Cell::new(0);
        let changing=|times:u32,then:fn()->std::result::Result<u8,RouteError>|{
            asked.set(0);
            settled(||{asked.set(asked.get()+1);if asked.get()<=times{query_error(122,"Display route")?}then()})
        };
        for times in 0..5{assert!(matches!(changing(times,||Ok(7)),Ok(7)) && asked.get()==times+1);}
        // Not for ever, and no other answer is asked for twice.
        assert!(matches!(changing(1000,||Ok(7)),Err(RouteError::Query(_))) && asked.get()==5);
        assert!(matches!(changing(0,||Err(RouteError::Blocked)),Err(RouteError::Blocked)) && asked.get()==1);
        assert!(matches!(changing(0,||Err(RouteError::Query("Display route failed (31)".into()))),Err(RouteError::Query(_))) && asked.get()==1);
    }
    #[test] fn the_reason_for_leaving_is_kept_and_includes_a_stop(){
        reset();
        assert!(leaving()==0 && !stopped());
        stop();
        assert!(leaving()==0 && stopped());
        // Leaving stops without a stop before it.
        reset();
        for why in [QUIT,SIGN_OUT,QUIT]{leave(why);}
        assert!(leaving()==SIGN_OUT && stopped());
        reset();
        assert!(leaving()==0 && !stopped());
    }
    #[test] fn the_hotkey_is_remembered(){
        use windows_sys::Win32::{System::Threading::GetCurrentThreadId,UI::WindowsAndMessaging::PostThreadMessageW};
        reset();
        unsafe{
            let mut msg=[0u64;6];
            PeekMessageW(&mut msg,0,0x312,0x312,0);
            assert!(PostThreadMessageW(GetCurrentThreadId(),0x312,41,0)!=0);
        }
        assert!(stopped() && stopped());
        reset();
        assert!(!stopped());
    }
    #[test] fn only_access_denied_counts_as_blocked(){
        assert!(query_error(0,"x").is_ok());
        assert!(matches!(query_error(5,"x"),Err(RouteError::Blocked)));
        for code in [1,31,50,87,122,-5]{
            assert!(matches!(query_error(code,"x"),Err(RouteError::Query(s)) if s==format!("x failed ({code})")));
        }
    }
}
