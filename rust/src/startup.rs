// Sign-in registration and settings must agree after an explicit Apply.
// Only the app's own per-user Run value is ever read or changed.
use crate::{guard,preferences::{wide,Settings},Result};
use std::ptr::null_mut;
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
pub(super) fn save(next:Settings,apply:bool,baseline:Loaded,confirm:impl FnMut(&str)->bool)->Result<bool>{
    let action=prepare(next,apply,baseline,load,confirm)?;
    if action==Action::Cancel{return Ok(false)}
    persist(action==Action::Reconcile,
        ||crate::preferences::startup_entry(next.login,std::env::current_exe).map(|v|v.map(Entry::command)),
        Key::read,Key::write,||next.save())?;
    Ok(true)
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
    if next.detect && (!old.detect || old.preset!=next.preset || old.brightness!=next.brightness) &&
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
        for changed in [Settings{preset:1,..p},Settings{brightness:50,..p}]{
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
