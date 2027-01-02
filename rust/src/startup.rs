// Sign-in registration and settings must agree after an explicit Apply.
// Installed copies use the per-user task. Portable copies retain the Beta Run entry.
use crate::{guard,preferences::{wide,Settings},Result};
use std::{ptr::null_mut,time::{Duration,Instant}};
use windows_sys::Win32::{Foundation::{ERROR_FILE_NOT_FOUND,ERROR_SUCCESS},System::Registry::*};

const RUN:&str=r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME:&str="StretchPilotRustAlpha3";

// A missing file is a normal first launch. An unreadable one may still be valid.
#[derive(Clone,Copy,Debug,PartialEq)]
pub(super) enum Loaded{Saved(Settings),Missing,Damaged,Unavailable}
fn classify(result:std::io::Result<Option<Settings>>)->Loaded{
    match result{
        Ok(Some(p))=>Loaded::Saved(p),
        Ok(None)=>Loaded::Damaged,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Loaded::Missing,
        Err(_)=>Loaded::Unavailable,
    }
}
pub(super) fn load()->Loaded{classify(Settings::load())}

// Automatic detection is approved for one display, driver, executable and
// game profile. Keep only the digest in the local settings file.
pub(crate) fn digest(bytes:&[u8])->Result<[u8;32]>{
    #[link(name="bcrypt")]
    extern "system"{
        fn BCryptOpenAlgorithmProvider(alg:*mut isize,name:*const u16,provider:*const u16,flags:u32)->i32;
        fn BCryptHash(alg:isize,key:*const u8,key_len:u32,input:*const u8,len:u32,output:*mut u8,size:u32)->i32;
        fn BCryptCloseAlgorithmProvider(alg:isize,flags:u32)->i32;
    }
    let mut alg=0;
    let mut output=[0u8;32];
    unsafe{
        guard(BCryptOpenAlgorithmProvider(&mut alg,wide("SHA256").as_ptr(),std::ptr::null(),0)==0,"Cannot prepare profile verification")?;
        let rc=BCryptHash(alg,std::ptr::null(),0,bytes.as_ptr(),bytes.len() as u32,output.as_mut_ptr(),32);
        BCryptCloseAlgorithmProvider(alg,0);
        guard(rc==0,"Cannot verify the profile")?;
    }
    Ok(output)
}
struct Identity{panel:String,drivers:Vec<(String,String)>,exe:Vec<u16>,version:&'static str}
fn fingerprint(s:Settings,id:&Identity,hz:u32)->Result<[u8;32]>{
    guard(!id.drivers.is_empty() && !id.panel.is_empty() && id.drivers.iter().all(|(device,version)|!device.is_empty() && !version.is_empty()),
        "Cannot verify the active display driver")?;
    let ([w,h,_,bits],[sw,sh,..])=(crate::desktop(),s.mode());
    let data=(&id.panel,&id.drivers,&id.exe,id.version,[w,h,hz,bits],[sw,sh],s.keep_brightness,s.brightness,s.disable_stretch,s.poll);
    digest(&serde_json::to_vec(&data).map_err(|e|e.to_string())?)
}
#[test] fn automatic_approval_is_bound_to_display_driver_profile_and_installation(){
    let p=Settings::default();
    let id=|panel:&str,version:&str,exe|Identity{panel:panel.into(),drivers:vec![("adapter".into(),version.into())],exe:vec![exe],version:"2.0.0"};
    let usual=id("panel","32",65);
    let stamp=|s|fingerprint(s,&usual,165).unwrap();
    let key=stamp(p);
    for edited in [Settings{custom:Some([1250,800]),..p},Settings{preset:3,..p},Settings{brightness:40,..p},Settings{keep_brightness:true,..p},Settings{poll:true,..p}]{
        assert_ne!(stamp(edited),key);
    }
    for other in [Identity{version:"2.0.1",..id("panel","32",65)},id("panel","32",66),id("panel2","32",65),id("panel","33",65)]{
        assert_ne!(fingerprint(p,&other,165).unwrap(),key);
    }
    for bad in [id("","32",65),id("panel","",65),Identity{panel:"panel".into(),drivers:vec![],exe:vec![65],version:"2.0.0"}]{
        assert!(fingerprint(p,&bad,165).is_err());
    }
    let smaller=||{crate::select_desktop([1920,1200,165,32]).unwrap();fingerprint(p,&id("panel","32",65),165).unwrap()};
    assert_ne!(std::thread::scope(|s|s.spawn(smaller).join().unwrap()),key);
    // On battery another tool lowers the refresh rate. That is not a new display.
    assert_eq!(compare(key,165,[60,165,120],|hz|fingerprint(p,&usual,hz)),Ok(Approval::Given));
    assert_eq!(compare(key,60,[60,165,120],|hz|fingerprint(p,&usual,hz)),Ok(Approval::Rate(165)));
    assert_eq!(compare(key,60,[60,120],|hz|fingerprint(p,&usual,hz)),Ok(Approval::Missing));
    assert_eq!(compare(key,60,[165],|hz|fingerprint(Settings{preset:3,..p},&usual,hz)),Ok(Approval::Missing));
    assert!(compare(key,60,[165],|_|Err("driver".into())).is_err());
}
// Whether detection may start without a click. Rate means only at that refresh rate.
#[derive(Debug,PartialEq)]
pub(super) enum Approval{Given,Rate(u32),Missing}
fn compare(key:[u8;32],now:u32,offered:impl IntoIterator<Item=u32>,stamp:impl Fn(u32)->Result<[u8;32]>)->Result<Approval>{
    if stamp(now)?==key{return Ok(Approval::Given)}
    for hz in offered{if stamp(hz)?==key{return Ok(Approval::Rate(hz))}}
    Ok(Approval::Missing)
}
pub(super) fn approved(s:Settings,modes:&[crate::Mode])->Result<Approval>{
    let Some(key)=s.approval else{return Ok(Approval::Missing)};
    let (id,desktop)=(identity(s)?,crate::desktop());
    compare(key,desktop[2],modes.iter().filter(|m|m[..2]==desktop[..2]).map(|m|m[2]),|hz|fingerprint(s,&id,hz))
}
pub(super) fn approval(s:Settings)->Result<[u8;32]>{fingerprint(s,&identity(s)?,crate::desktop()[2])}
fn identity(s:Settings)->Result<Identity>{
    use std::os::windows::ffi::OsStrExt;
    #[derive(serde::Deserialize)]
    struct Driver{
        #[serde(rename="PNPDeviceID")] device:String,
        #[serde(rename="DriverVersion")] version:String,
    }
    guard(!s.disable_stretch,"Turn on laptop stretch before automatic detection")?;
    guard(!crate::win::game()?.0,"Close VALORANT before approving detection")?;
    let panel=crate::Display::healthy()?.id;
    let exe=std::env::current_exe().map_err(|e|e.to_string())?;
    let rows:Vec<Driver>=wmi::WMIConnection::new().and_then(|db|
        db.raw_query("SELECT PNPDeviceID, DriverVersion FROM Win32_VideoController WHERE CurrentHorizontalResolution IS NOT NULL"))
        .map_err(|_|"Cannot verify the active display driver")?;
    let mut drivers=rows.into_iter().map(|d|(d.device,d.version)).collect::<Vec<_>>();
    drivers.sort();drivers.dedup();
    Ok(Identity{panel,drivers,exe:exe.as_os_str().encode_wide().collect(),version:crate::VERSION})
}

#[derive(Debug,PartialEq)]
pub(super) enum Launch{Skip,Recovery,Dashboard{detect:bool}}
pub(super) const LOGIN_ARG:&str="--login";
pub(super) fn launch_plan(at_login:bool,file:&Loaded,pending:bool)->Launch{
    if pending{return Launch::Recovery}
    match file{
        // A Run entry may survive a failed save. It is not consent to start.
        Loaded::Saved(p) if at_login && !p.login=>Launch::Skip,
        Loaded::Missing if at_login=>Launch::Skip,
        Loaded::Saved(p)=>Launch::Dashboard{detect:p.detect},
        // The user may have asked for sign-in. Show the warning instead of
        // closing silently, and never start detection from a guess.
        _=>Launch::Dashboard{detect:false},
    }
}
pub(super) fn elevation_args(at_login:bool)->Option<Vec<u16>>{
    at_login.then(||wide(LOGIN_ARG))
}
pub(super) fn skip_sign_in(pending:std::io::Result<bool>,read:impl FnOnce()->Loaded)->bool{
    matches!(pending,Ok(false)) && launch_plan(true,&read(),false)==Launch::Skip
}

fn prepare(next:Settings,apply:bool,baseline:Loaded,mut read:impl FnMut()->Loaded,
    mut confirm:impl FnMut(&str)->bool)->Result<Action>{
    let current=read();
    let mut prompted=false;
    let action=plan(&current,next,apply,baseline!=current,|message|{
        prompted=true;
        confirm(message)
    })?;
    // A dialog can stay open indefinitely. Revalidate before either write.
    if prompted && action!=Action::Cancel{
        guard(read()==current,"Settings changed or became unavailable during confirmation. Nothing was saved. Review settings and try again.")?;
    }
    Ok(action)
}
pub(super) fn save(next:Settings,apply:bool,baseline:Loaded,mut confirm:impl FnMut(&str)->bool)->Result<bool>{
    let action=prepare(next,apply,baseline,load,&mut confirm)?;
    if action==Action::Cancel{return Ok(false)}
    if action==Action::Reconcile && crate::installed_dir().is_ok(){
        return save_task(next.login,load,confirm,task,||persist(true,||Ok(None),Key::read,Key::write,||next.save()))
    }
    persist(action==Action::Reconcile,
        ||crate::preferences::startup_entry(next.login,std::env::current_exe).map(|v|v.map(Entry::command)),
        Key::read,Key::write,||next.save())?;
    Ok(true)
}
// A task that no saved settings explain is usually the choice made in 1.3.0. It never goes without a question.
fn save_task(enable:bool,mut read:impl FnMut()->Loaded,mut confirm:impl FnMut(&str)->bool,
    mut run:impl FnMut(&str)->Result<bool>,save:impl FnOnce()->Result<()>)->Result<bool>{
    let (before,checked)=(run("read")?,read());
    let question=match (before,enable){
        (false,true)=>Some("Allow Task Scheduler to start the installed StretchPilot as administrator at your sign-in?"),
        (true,false) if !matches!(checked,Loaded::Saved(_))=>
            Some("StretchPilot starts at your sign-in, as you chose earlier. Turn that off? Choose No to keep it. Nothing is saved then."),
        _=>None,
    };
    if let Some(question)=question{
        if !confirm(question){return Ok(false)}
        guard(checked==read(),"Settings changed during confirmation")?;
    }
    reconcile_task(before,enable,run,save).map(|_|true)
}
// The sign-in choice. Without saved settings, as in the first start after 1.3.0, the task
// itself is the answer. It says nothing about detection, which stays off until it is approved.
pub(super) fn sign_in(file:&Loaded)->bool{sign_in_choice(file,||task("read"))}
fn sign_in_choice(file:&Loaded,read:impl FnOnce()->Result<bool>)->bool{
    match file{Loaded::Saved(p)=>p.login,_=>read()==Ok(true)}
}
fn reconcile_task(before:bool,enable:bool,mut run:impl FnMut(&str)->Result<bool>,save:impl FnOnce()->Result<()>)->Result<()>{
    if before==enable{return save()}
    let change=|on|if on{"add"}else{"remove"};
    guard(run(change(enable))?==enable,"Could not verify sign-in task")?;
    if let Err(e)=save(){
        guard(run("read")==Ok(enable) && run(change(before))==Ok(before),"Settings save failed. Check Task Scheduler before trying again")?;
        return Err(e)
    }
    Ok(())
}
fn task(action:&str)->Result<bool>{
    use std::{os::windows::{process::CommandExt,ffi::OsStringExt},process::{Command,Stdio}};
    guard(!cfg!(test) && matches!(action,"read"|"add"|"remove"),"Sign-in task unavailable")?;
    let dir=crate::installed_dir()?;
    #[link(name="kernel32")]
    extern "system"{fn GetSystemDirectoryW(buf:*mut u16,size:u32)->u32;}
    let mut buf=[0u16;260];
    let n=unsafe{GetSystemDirectoryW(buf.as_mut_ptr(),260)} as usize;
    guard(n>0 && n<buf.len(),"Windows folder unavailable")?;
    let system=std::path::PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
    let mut helper=Command::new(system.join(r"WindowsPowerShell\v1.0\powershell.exe"))
        .current_dir(dir).creation_flags(0x08000000)
        .args(["-NoProfile","-NonInteractive","-Command",include_str!("login.ps1")])
        .env("STRETCHPILOT_OPERATION",action).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map_err(|_|"Cannot open Task Scheduler")?;
    match finish(&mut helper,Duration::from_secs(30))?{Some(10)=>Ok(true),Some(11)=>Ok(false),_=>Err("Cannot verify the StretchPilot sign-in task. Check Task Scheduler.".into())}
}
// The window waits for this answer, which usually takes half a second. Without a limit, a
// Task Scheduler that never answers would freeze it for good.
fn finish(helper:&mut std::process::Child,limit:Duration)->Result<Option<i32>>{
    let end=Instant::now()+limit;
    loop{
        match helper.try_wait(){
            Ok(Some(status))=>return Ok(status.code()),
            Ok(None) if Instant::now()<end=>std::thread::sleep(Duration::from_millis(20)),
            _=>{
                let _=helper.kill();
                let _=helper.wait();
                return Err("Task Scheduler did not answer. Nothing was saved. Check the StretchPilot task there and try again.".into())
            }
        }
    }
}
impl Loaded{
    pub(super) fn initial(&self)->(Settings,Option<&'static str>){
        let warning=match self{
            Self::Saved(p)=>return (*p,None),
            Self::Missing=>None,
            Self::Damaged=>Some("Saved settings are damaged. Using defaults with detection off."),
            Self::Unavailable=>Some("Cannot read saved settings. Using defaults with detection off."),
        };
        (Settings::default(),warning)
    }
}

#[derive(Debug,PartialEq)]
enum Action{Cancel,Save,Reconcile}
fn plan(loaded:&Loaded,next:Settings,apply:bool,changed:bool,mut confirm:impl FnMut(&str)->bool)->Result<Action>{
    match loaded{
        Loaded::Unavailable=>return Err("Cannot read the saved settings. Check file access and try again. No changes were made.".into()),
        Loaded::Damaged if !confirm("The saved settings are invalid. Replace them with the current settings?")=>return Ok(Action::Cancel),
        Loaded::Saved(saved) if changed && *saved!=next &&
            !confirm("The saved settings differ from the ones you opened. Replace them with the current settings? Choose No to keep the saved version.")=>return Ok(Action::Cancel),
        _=>()
    }
    let (old,_)=loaded.initial();
    if next.detect && (!old.detect || old.preset!=next.preset || old.custom!=next.custom || old.brightness!=next.brightness ||
        old.keep_brightness!=next.keep_brightness || old.approval!=next.approval || old.poll!=next.poll) &&
        !confirm(&format!("Start detection automatically with {} The monitor entry will be temporarily disabled when VALORANT opens. Continue?",next.summary())){
        return Ok(Action::Cancel)
    }
    // Without readable settings nobody knows whether an old entry remains.
    Ok(if apply || !matches!(loaded,Loaded::Saved(_)) || old.login!=next.login{Action::Reconcile}else{Action::Save})
}

#[derive(Clone,Debug,PartialEq)]
struct Entry{kind:u32,data:Vec<u8>}
impl Entry{
    fn command(value:Vec<u16>)->Self{
        let mut data=Vec::with_capacity(crate::preferences::byte_count(&value) as usize);
        data.extend(value.into_iter().flat_map(u16::to_le_bytes));
        Self{kind:REG_SZ,data}
    }
}

struct Key(HKEY);
impl Drop for Key{fn drop(&mut self){unsafe{RegCloseKey(self.0);}}}
impl Key{
    fn open(access:u32,create:bool)->Result<Option<Self>>{
        let mut handle=0;
        let path=wide(RUN);
        let code=unsafe{
            if create{
                RegCreateKeyExW(HKEY_CURRENT_USER,path.as_ptr(),0,std::ptr::null(),0,access,
                    std::ptr::null(),&mut handle,null_mut())
            }else{
                RegOpenKeyExW(HKEY_CURRENT_USER,path.as_ptr(),0,access,&mut handle)
            }
        };
        if !create && code==ERROR_FILE_NOT_FOUND{return Ok(None)}
        guard(code==ERROR_SUCCESS,"Cannot access Windows startup settings")?;
        Ok(Some(Self(handle)))
    }
    fn read()->Result<Option<Entry>>{
        let Some(key)=Self::open(KEY_QUERY_VALUE,false)? else{return Ok(None)};
        // Preserve the exact type and bytes, even for a stale command. Refuse
        // unusually large values instead of saving a truncated rollback copy.
        let mut data=vec![0u8;8192];
        let mut size=data.len() as u32;
        let mut kind=0;
        let code=unsafe{RegQueryValueExW(key.0,wide(NAME).as_ptr(),null_mut(),&mut kind,data.as_mut_ptr(),&mut size)};
        if code==ERROR_FILE_NOT_FOUND{return Ok(None)}
        guard(code==ERROR_SUCCESS,"Cannot read the existing StretchPilot sign-in entry")?;
        data.truncate(size as usize);
        Ok(Some(Entry{kind,data}))
    }
    fn write(entry:Option<&Entry>)->Result<()>{
        let Some(key)=Self::open(KEY_SET_VALUE,entry.is_some())? else{return Ok(())};
        let name=wide(NAME);
        let code=unsafe{match entry{
            Some(value)=>RegSetValueExW(key.0,name.as_ptr(),0,value.kind,value.data.as_ptr(),value.data.len() as u32),
            None=>RegDeleteValueW(key.0,name.as_ptr()),
        }};
        guard(code==ERROR_SUCCESS || (entry.is_none() && code==ERROR_FILE_NOT_FOUND),
            "Cannot change the StretchPilot sign-in entry")
    }
}

fn persist(reconcile:bool,desired:impl FnOnce()->Result<Option<Entry>>,
    mut read:impl FnMut()->Result<Option<Entry>>,mut write:impl FnMut(Option<&Entry>)->Result<()>,
    save:impl FnOnce()->Result<()>)->Result<()>{
    if !reconcile{return save()}
    let next=desired()?;
    let before=read()?;
    if before==next{return save()}
    write(next.as_ref())?;
    if let Err(problem)=save(){
        // Another program could have changed the entry while saving.
        let rollback=read().and_then(|current|{
            if current==before{return Ok(())}
            guard(current==next,"The sign-in entry changed during the save")?;
            write(before.as_ref())
        });
        return match rollback{
            Ok(())=>Err(problem),
            Err(reason)=>Err(format!("Settings could not be saved ({problem}). Sign-in could not be restored ({reason}). Check Windows startup settings.")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::cell::RefCell;
    #[test] fn task_changes_require_verification_and_rollback(){
        for on in [true,false]{
            let mut calls=vec![];
            let result=reconcile_task(!on,on,|action|{
                calls.push(action.to_owned());
                Ok(if action=="read"{on}else{action=="add"})
            },||Err("disk".into()));
            assert_eq!(result,Err("disk".into()));
            assert_eq!(calls,if on{["add","read","remove"]}else{["remove","read","add"]});
            assert!(reconcile_task(!on,on,|_|Ok(!on),||panic!()).is_err());
        }
    }
    #[test] fn sign_in_of_1_3_0_survives_the_first_save(){
        for file in [Loaded::Missing,Loaded::Damaged]{
            // The task is there. Whatever the switch says, it only goes after a clear yes.
            for (enable,answer) in [(true,false),(false,false),(false,true)]{
                let (mut calls,mut asked,mut saved)=(vec![],0,false);
                let result=save_task(enable,||file,|_|{asked+=1;answer},|action|{calls.push(action.to_owned());Ok(action=="read")},||{saved=true;Ok(())});
                assert_eq!(result,Ok(enable || answer));
                assert_eq!(asked,usize::from(!enable));
                assert_eq!(calls.contains(&"remove".into()),!enable && answer);
                assert_eq!(saved,enable || answer);
            }
        }
        // Somebody who saved the choice before and turns it off now is not asked again.
        let on=Loaded::Saved(Settings{login:true,..Settings::default()});
        assert_eq!(save_task(false,||on,|_|panic!(),|action|Ok(action=="read"),||Ok(())),Ok(true));
        // A new task needs a yes, and nothing may change during the question.
        assert_eq!(save_task(true,||on,|_|false,|action|{assert_eq!(action,"read");Ok(false)},||panic!()),Ok(false));
        let now=std::cell::Cell::new(Loaded::Missing);
        assert!(save_task(false,||now.get(),|_|{now.set(on);true},|action|{assert_eq!(action,"read");Ok(true)},||panic!()).is_err());
    }
    #[test] fn sign_in_of_1_3_0_opens_the_window_but_never_detection(){
        for file in [Loaded::Missing,Loaded::Damaged,Loaded::Unavailable]{
            assert!(sign_in_choice(&file,||Ok(true)));
            assert!(!sign_in_choice(&file,||Ok(false)));
            assert!(!sign_in_choice(&file,||Err("Task Scheduler".into())));
            // As in gui::launch: a sign-in that was asked for is not skipped.
            assert_eq!(launch_plan(false,&file,false),Launch::Dashboard{detect:false});
        }
        for login in [true,false]{
            let p=Settings{login,detect:true,..Settings::default()};
            assert_eq!(sign_in_choice(&Loaded::Saved(p),||panic!()),login);
        }
    }
    #[test] fn a_helper_that_never_answers_is_ended(){
        use std::{os::windows::process::CommandExt,process::{Command,Stdio}};
        let run=|command:&str|Command::new("cmd.exe").args(["/d","/c",command]).creation_flags(0x08000000)
            .stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap();
        // The answer counts, also one that says no.
        for code in [10,11,1]{assert_eq!(finish(&mut run(&format!("exit {code}")),Duration::from_secs(30)),Ok(Some(code)));}
        let mut stuck=run("ping -n 20 127.0.0.1"); // ends by itself if this test fails
        let start=Instant::now();
        assert!(finish(&mut stuck,Duration::from_millis(200)).unwrap_err().contains("did not answer"));
        assert!(start.elapsed()>=Duration::from_millis(200) && start.elapsed()<Duration::from_secs(10));
        assert!(stuck.try_wait().unwrap().is_some());
    }
    #[test] fn profile_changed_while_dashboard_open_is_not_silently_overwritten(){
        let p=Settings::default();
        let changed=Loaded::Saved(Settings{brightness:55,..p});
        assert_eq!(prepare(p,true,Loaded::Saved(p),||changed,|_|false),Ok(Action::Cancel));
    }
    #[test] fn settings_changed_during_confirmation_block_apply(){
        let p=Settings{detect:true,..Settings::default()};
        let old=Loaded::Saved(Settings::default());
        for after in [Loaded::Unavailable,Loaded::Missing,Loaded::Damaged,Loaded::Saved(Settings{brightness:45,..p})]{
            let current=std::cell::Cell::new(old);
            let result=prepare(p,true,old,||current.get(),|_|{current.set(after);true});
            assert!(result.is_err());
        }
    }
    #[test] fn confirmation_rereads_only_after_acceptance(){
        let p=Settings::default();
        let saved=Loaded::Saved(p);
        for (detect,accept,expected,reads) in [(false,false,Action::Save,1),(true,false,Action::Cancel,1),(true,true,Action::Save,2)]{
            let mut count=0;
            let result=prepare(Settings{detect,..p},false,saved,||{count+=1;saved},|_|accept);
            assert_eq!(result,Ok(expected));
            assert_eq!(count,reads);
        }
    }
    #[test] fn interrupted_enable_must_not_start_detection_at_login(){
        // The Run value was written, but a crash left the previous settings on disk.
        let previous=Settings{login:false,detect:true,hidden:true,..Settings::default()};
        let previous=Loaded::Saved(previous);
        assert_eq!(launch_plan(true,&previous,false),Launch::Skip);
        assert_eq!(launch_plan(false,&previous,false),Launch::Dashboard{detect:true});
    }
    #[test] fn interruption_between_registry_and_file_respects_last_saved_opt_in(){
        for old_login in [false,true]{
            for old_detect in [false,true]{
                let old=Settings{login:old_login,detect:old_detect,..Settings::default()};
                let next=Settings{login:!old_login,detect:!old_detect,..old};
                let entry=RefCell::new(old.login.then(||Entry::command(wide("previous"))));
                let intended=next.login.then(||Entry::command(wide("current")));
                let mut at_boundary=None;
                persist(true,||Ok(intended.clone()),||Ok(entry.borrow().clone()),
                    |value|{entry.replace(value.cloned());Ok(())},||{
                        // Capture what a restart would see before the settings rename.
                        at_boundary=Some((entry.borrow().clone(),old));
                        Ok(())
                    }).unwrap();
                let (registered,saved)=at_boundary.unwrap();
                assert_eq!(registered,intended);
                if registered.is_some(){
                    assert_eq!(launch_plan(true,&Loaded::Saved(saved),false),Launch::Skip);
                    assert_eq!(launch_plan(true,&Loaded::Saved(saved),true),Launch::Recovery);
                    assert_eq!(launch_plan(true,&Loaded::Saved(next),false),Launch::Dashboard{detect:next.detect});
                }
                // Explicit Apply can repair either interrupted direction.
                let wanted=old.login.then(||Entry::command(wide("current")));
                assert_eq!(simulate(registered,wanted.clone(),true),(Ok(()),wanted));
            }
        }
    }
    #[test] fn unreadable_settings_never_start_detection_and_are_not_silent_at_sign_in(){
        for file in [Loaded::Missing,Loaded::Damaged,Loaded::Unavailable]{
            for at_login in [false,true]{
                let quiet=at_login && file==Loaded::Missing;
                let expected=if quiet{Launch::Skip}else{Launch::Dashboard{detect:false}};
                assert_eq!(launch_plan(at_login,&file,false),expected);
                assert_eq!(launch_plan(at_login,&file,true),Launch::Recovery);
                assert!(quiet || !at_login || file.initial().1.is_some());
            }
        }
    }
    #[test] fn recovery_outranks_login_and_detection_for_all_preferences(){
        for bits in 0..16{
            let p=Settings{login:bits&1!=0,detect:bits&2!=0,hidden:bits&4!=0,updates:bits&8!=0,..Settings::default()};
            for login in [true,false]{
                assert_eq!(launch_plan(login,&Loaded::Saved(p),true),Launch::Recovery);
                let expected=if login && !p.login{Launch::Skip}else{Launch::Dashboard{detect:p.detect}};
                assert_eq!(launch_plan(login,&Loaded::Saved(p),false),expected);
            }
        }
    }
    #[test] fn elevated_login_rechecks_opt_in(){
        let p=Settings{login:true,detect:true,..Settings::default()};
        assert_eq!(launch_plan(true,&Loaded::Saved(p),false),Launch::Dashboard{detect:true});
        assert_eq!(elevation_args(true),Some(wide("--login")));
        assert_eq!(elevation_args(false),None);
        assert_eq!(launch_plan(true,&Loaded::Saved(Settings{login:false,..p}),false),Launch::Skip);
    }
    #[test] fn uncertain_recovery_status_defers_to_elevated_check(){
        assert!(!skip_sign_in(Ok(true),||panic!()));
        assert!(!skip_sign_in(Err(std::io::ErrorKind::PermissionDenied.into()),||panic!()));
        for file in [Loaded::Missing,Loaded::Saved(Settings::default())]{
            assert!(skip_sign_in(Ok(false),||file));
        }
        for file in [Loaded::Unavailable,Loaded::Damaged,Loaded::Saved(Settings{login:true,..Settings::default()})]{
            assert!(!skip_sign_in(Ok(false),||file));
        }
    }
    #[test] fn settings_read_outcomes_are_distinct(){
        use std::io::ErrorKind::*;
        assert!(matches!(classify(Err(NotFound.into())),Loaded::Missing));
        assert!(matches!(classify(Err(PermissionDenied.into())),Loaded::Unavailable));
        assert!(matches!(classify(Ok(None)),Loaded::Damaged));
        assert!(matches!(classify(Ok(Some(Settings::default()))),Loaded::Saved(_)));
    }
    #[test] fn registry_bytes_match_utf16_with_terminator(){
        let value=crate::preferences::startup_entry(true,||Ok(r"C:\App Folder\游戏.exe".into())).unwrap().unwrap();
        let entry=Entry::command(value);
        let expected:Vec<u8>=wide("\"C:\\App Folder\\游戏.exe\" --login").into_iter().flat_map(u16::to_le_bytes).collect();
        assert_eq!(entry.kind,REG_SZ);
        assert_eq!(entry.data,expected);
    }
    #[test] fn only_invalid_or_unreadable_files_warn(){
        let defaults=Settings::default();
        assert_eq!(Loaded::Missing.initial(),(defaults,None));
        let saved=Settings{detect:true,hidden:true,..defaults};
        assert_eq!(Loaded::Saved(saved).initial(),(saved,None));
        for state in [Loaded::Damaged,Loaded::Unavailable]{
            let (p,warning)=state.initial();
            assert_eq!(p,defaults);
            assert!(warning.is_some());
        }
    }
    #[test] fn unreadable_file_blocks_save_and_damaged_file_requires_consent(){
        let p=Settings::default();
        assert!(plan(&Loaded::Unavailable,p,true,false,|_|panic!()).is_err());
        assert_eq!(plan(&Loaded::Damaged,p,true,false,|_|false),Ok(Action::Cancel));
        assert_eq!(plan(&Loaded::Damaged,p,true,false,|_|true),Ok(Action::Reconcile));
    }
    #[test] fn settings_that_become_readable_require_consent_before_replacement(){
        let next=Settings::default();
        let saved=Loaded::Saved(Settings{login:true,detect:true,..next});
        assert_eq!(plan(&saved,next,true,true,|_|false),Ok(Action::Cancel));
        assert_eq!(plan(&saved,next,true,true,|_|true),Ok(Action::Reconcile));
    }
    #[test] fn replacing_damaged_settings_does_not_bypass_detection_confirmation(){
        let p=Settings{detect:true,..Settings::default()};
        let mut prompts=vec![];
        let outcome=plan(&Loaded::Damaged,p,true,true,|question|{
            prompts.push(question.to_owned());
            prompts.len()==1
        });
        assert_eq!(outcome,Ok(Action::Cancel));
        assert_eq!(prompts.len(),2);
        assert!(prompts[1].contains("Start detection automatically"));
        let saved=Loaded::Saved(p);
        for changed in [Settings{preset:1,..p},Settings{brightness:50,..p},Settings{poll:true,..p},
            Settings{custom:Some([1500,1000]),..p},Settings{keep_brightness:true,..p}]{
            assert_eq!(plan(&saved,changed,false,false,|_|false),Ok(Action::Cancel));
        }
        assert_eq!(plan(&saved,p,false,false,|_|panic!()),Ok(Action::Save));
    }
    #[test] fn saving_without_readable_settings_also_clears_an_old_entry(){
        for state in [Loaded::Damaged,Loaded::Missing]{
            assert_eq!(plan(&state,Settings::default(),false,false,|_|true),Ok(Action::Reconcile));
        }
    }
    #[test] fn explicit_apply_or_login_change_reconciles(){
        for login in [false,true]{
            let p=Settings{login,..Settings::default()};
            let saved=Loaded::Saved(p);
            assert_eq!(plan(&saved,p,false,false,|_|panic!()),Ok(Action::Save));
            assert_eq!(plan(&saved,p,true,false,|_|panic!()),Ok(Action::Reconcile));
            assert_eq!(plan(&saved,Settings{login:!login,..p},false,false,|_|panic!()),Ok(Action::Reconcile));
        }
    }
    fn command(s:&str)->Option<Entry>{Some(Entry::command(wide(s)))}
    fn simulate(before:Option<Entry>,next:Option<Entry>,success:bool)->(Result<()>,Option<Entry>){
        let state=RefCell::new(before);
        let result=persist(true,||Ok(next),||Ok(state.borrow().clone()),
            |new|{state.replace(new.cloned());Ok(())},||guard(success,"disk"));
        (result,state.into_inner())
    }
    #[test] fn apply_repairs_stale_registration(){
        for previous in [None,command("old")]{
            assert_eq!(simulate(previous,command("new"),true),(Ok(()),command("new")));
        }
    }
    #[test] fn apply_removes_unexpected_registration(){
        assert_eq!(simulate(command("old"),None,true),(Ok(()),None));
    }
    #[test] fn failed_save_restores_exact_previous_entry(){
        for before in [None,command("old"),Some(Entry{kind:REG_EXPAND_SZ,data:vec![1,0,2,0]})]{
            for next in [None,command("new")]{
                assert_eq!(simulate(before.clone(),next,false),(Err("disk".into()),before.clone()));
            }
        }
    }
    #[test] fn rollback_failure_reports_both_errors(){
        let mut reads=[None,command("new")].into_iter();
        let result=persist(true,||Ok(command("new")),||Ok(reads.next().unwrap()),
            |new|guard(new.is_some(),"rollback"),||Err("disk".into()));
        let error=result.unwrap_err();
        assert!(error.contains("disk") && error.contains("rollback"));
    }
    #[test] fn external_change_is_not_overwritten_on_rollback(){
        let mut reads=[None,command("external")].into_iter();
        let mut writes=0;
        let result=persist(true,||Ok(command("new")),||Ok(reads.next().unwrap()),
            |_|{writes+=1;Ok(())},||Err("disk".into()));
        assert!(result.unwrap_err().contains("changed during the save"));
        assert_eq!(writes,1);
    }
    #[test] fn rollback_read_failure_cannot_blindly_overwrite_a_value(){
        let mut reads=[Ok(None),Err("read denied".into())].into_iter();
        let mut writes=0;
        let error=persist(true,||Ok(command("new")),||reads.next().unwrap(),
            |_|{writes+=1;Ok(())},||Err("disk full".into())).unwrap_err();
        assert!(error.contains("read denied") && error.contains("disk full"));
        assert_eq!(writes,1);
    }
    #[test] fn profile_only_skips_registry_and_matching_entry_skips_write(){
        persist(false,||panic!(),||panic!(),|_|panic!(),||Ok(())).unwrap();
        persist(true,||Ok(command("same")),||Ok(command("same")),|_|panic!(),||Ok(())).unwrap();
    }
    #[test] fn registration_errors_prevent_settings_save(){
        assert!(persist(true,||Err("path".into()),||panic!(),|_|panic!(),||panic!()).is_err());
        assert!(persist(true,||Ok(None),||Err("read".into()),|_|panic!(),||panic!()).is_err());
        assert!(persist(true,||Ok(None),||Ok(command("old")),|_|Err("write".into()),||panic!()).is_err());
    }
}
