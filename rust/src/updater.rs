// Replaces an installed copy with a newer stable release that the user agreed to.
// UPDATES.md describes the whole path. Any doubt ends it before the setup starts.
use crate::{guard,installed_dir,journal,pause,preferences::{patiently,wide},win,Result,VERSION};
use std::{ffi::c_void,fs::{self,File,OpenOptions},io::{Read,Write},os::windows::fs::OpenOptionsExt,
    path::{Path,PathBuf},process::Command,ptr::{null,null_mut},time::{Duration,Instant,SystemTime}};
use windows_sys::Win32::{Foundation::{CloseHandle,GetLastError,ERROR_ALREADY_EXISTS},Networking::WinHttp::*,
    System::Threading::CreateMutexW,UI::Shell::IsUserAnAdmin};

// The same names as in 1.3.0, whose updater looks for exactly this file.
const SETUP:&str="StretchPilot-Setup.exe";
const SUMS:&str="SHA256.txt";
const LATEST:&str="/AbidQayyumBaharuddin/StretchPilot/releases/latest";
const RELEASE:&str="https://github.com/AbidQayyumBaharuddin/StretchPilot/releases/tag/";
const DOWNLOADS:&str="/AbidQayyumBaharuddin/StretchPilot/releases/download";
const SESSION:&str=r"Local\ValorantStretchV2";
const LIMIT:usize=32*1024*1024;
const CHANGED:&str="The release does not match the one you chose. Check for updates again.";
const UNVERIFIED:&str="The installer could not be verified. It was not started.";

// Blocks for the download, so call it from a worker thread. Ok means that the
// setup runs and waits for this process to end.
pub fn install(version:&str)->Result<()>{
    newer(version,VERSION)?;
    ready()?;
    let idle=Idle::hold(SESSION)?;
    update(&mut Live,version,VERSION)?;
    // Kept until this process ends, so that no session starts before the setup.
    std::mem::forget(idle);
    Ok(())
}
// The newest stable release. GitHub's website names it in a redirect. Its API allows only 60
// requests an hour for everyone behind the same internet address, which many people share.
pub fn latest()->Result<String>{release(&moved(&Address{host:"github.com",port:443,path:LATEST,secure:true})?)}
fn release(address:&str)->Result<String>{
    address.strip_prefix(RELEASE).map(String::from).ok_or_else(||"GitHub gave an unexpected answer.".into())
}
// Whether this copy can be updated now. Ask this before asking the user.
pub fn ready()->Result<()>{folder().map(|_|())}
fn folder()->Result<PathBuf>{
    // Only Program Files is writable for administrators alone. A setup saved anywhere
    // else could be exchanged before it starts.
    let folder=installed_dir().map_err(|_|"This is a portable copy. Download the new version from GitHub Releases.")?;
    idle(unsafe{IsUserAnAdmin()}!=0,win::game(),journal().try_exists())?;
    Ok(folder)
}
fn idle(admin:bool,game:Result<(bool,bool)>,pending:std::io::Result<bool>)->Result<()>{
    guard(admin,"Open StretchPilot as administrator first.")?;
    guard(!game?.0,"Close VALORANT first.")?;
    guard(matches!(pending,Ok(false)),"A display recovery is pending. Open Recovery first.")
}
// Deletes the setup of the last update. It cannot delete itself, and may still be
// closing when the new version opens.
pub fn tidy(){
    let Ok(folder)=installed_dir() else{return};
    if used(&folder).is_empty(){return}
    std::thread::spawn(move||for _ in 0..20{
        if clear(&folder){return}
        pause(500);
    });
}
fn used(folder:&Path)->Vec<PathBuf>{
    let Ok(list)=fs::read_dir(folder) else{return vec![]};
    list.flatten().filter(|f|f.file_name().to_str().is_some_and(|n|n.starts_with("update-") && n.ends_with(".exe")))
        .map(|f|f.path()).collect()
}
fn clear(folder:&Path)->bool{used(folder).iter().filter(|f|fs::remove_file(f).is_err()).count()==0}

// A session holds this name while it runs, and refuses to start while it exists.
struct Idle(isize);
impl Drop for Idle{fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
impl Idle{
    fn hold(name:&str)->Result<Self>{unsafe{
        let handle=CreateMutexW(null(),0,wide(name).as_ptr());
        let known=GetLastError();
        guard(handle!=0,"Cannot prepare the update.")?;
        let idle=Self(handle);
        guard(known!=ERROR_ALREADY_EXISTS,"Press Stop and restore first.")?;
        Ok(idle)
    }}
}

// Stable versions only, written as v1.2.3. Returns that form if it is newer.
fn newer(version:&str,current:&str)->Result<String>{
    fn numbers(text:&str)->Option<[u32;3]>{
        let parts:Vec<u32>=text.split('.').map(|p|{
            let plain=(1..=5).contains(&p.len()) && p.bytes().all(|b|b.is_ascii_digit()) && (p=="0" || !p.starts_with('0'));
            if plain{p.parse().ok()}else{None}
        }).collect::<Option<_>>()?;
        parts.try_into().ok()
    }
    let wanted=numbers(version.strip_prefix('v').unwrap_or(version)).ok_or("Only stable versions can be installed.")?;
    let (base,early)=current.split_once('-').map_or((current,false),|(base,_)|(base,true));
    let base=numbers(base).ok_or("Unrecognized app version.")?;
    // 2.0.0 is newer than 2.0.0-beta.5.
    guard(wanted>base || (early && wanted==base),"This version is not newer than the one you have.")?;
    Ok(format!("v{}.{}.{}",wanted[0],wanted[1],wanted[2]))
}

#[derive(Debug,PartialEq)]
struct Asset{path:String,hash:[u8;32]}
// The setup of this release, with the checksum that was published beside it.
fn asset(sums:&[u8],wanted:&str)->Result<Asset>{
    let sums=std::str::from_utf8(sums).map_err(|_|UNVERIFIED)?;
    // One line for each file: the checksum, a space, a space or an asterisk, the name.
    let mut setups=sums.lines().filter_map(|l|l.split_once(' ')).filter(|(_,name)|name.strip_prefix([' ','*'])==Some(SETUP));
    let (Some((hash,_)),None)=(setups.next(),setups.next()) else{return Err("This release has no installer.".into())};
    Ok(Asset{path:format!("{DOWNLOADS}/{wanted}/{SETUP}"),hash:digest(hash).ok_or(UNVERIFIED)?})
}
fn digest(hex:&str)->Option<[u8;32]>{
    if hex.len()!=64 || !hex.bytes().all(|b|b.is_ascii_hexdigit()){return None}
    let mut hash=[0;32];
    for (i,byte) in hash.iter_mut().enumerate(){*byte=u8::from_str_radix(&hex[2*i..2*i+2],16).ok()?;}
    Some(hash)
}
impl Asset{
    fn verify(&self,data:&[u8])->Result<()>{
        guard(sha256(data)?==self.hash && data.starts_with(b"MZ"),UNVERIFIED)
    }
}
fn sha256(data:&[u8])->Result<[u8;32]>{
    #[link(name="bcrypt")]
    extern "system"{
        fn BCryptHash(alg:isize,key:*const u8,key_len:u32,input:*const u8,len:u32,output:*mut u8,size:u32)->i32;
    }
    let mut hash=[0;32];
    let length=u32::try_from(data.len()).map_err(|_|UNVERIFIED)?;
    // 0x41 is the SHA-256 provider that Windows keeps open.
    guard(unsafe{BCryptHash(0x41,null(),0,data.as_ptr(),length,hash.as_mut_ptr(),32)}==0,UNVERIFIED)?;
    Ok(hash)
}

// The steps that reach outside, so that tests can replace them.
trait Steps{
    fn ready(&mut self)->Result<()>;
    fn latest(&mut self)->Result<String>;
    fn sums(&mut self,version:&str)->Result<Vec<u8>>;
    fn package(&mut self,asset:&Asset)->Result<Vec<u8>>;
    fn start(&mut self,asset:&Asset,setup:&[u8])->Result<()>;
}
fn update(steps:&mut impl Steps,version:&str,current:&str)->Result<()>{
    let wanted=newer(version,current)?;
    steps.ready()?;
    guard(steps.latest()?==wanted,CHANGED)?;
    let asset=asset(&steps.sums(&wanted)?,&wanted)?;
    let setup=steps.package(&asset)?;
    asset.verify(&setup)?;
    // The download takes a while, and VALORANT may have been opened.
    steps.ready()?;
    steps.start(&asset,&setup)
}
struct Live;
impl Steps for Live{
    fn ready(&mut self)->Result<()>{ready()}
    fn latest(&mut self)->Result<String>{latest()}
    fn sums(&mut self,version:&str)->Result<Vec<u8>>{download(&format!("{DOWNLOADS}/{version}/{SUMS}"),4096,30)}
    fn package(&mut self,asset:&Asset)->Result<Vec<u8>>{download(&asset.path,LIMIT,150)}
    fn start(&mut self,asset:&Asset,setup:&[u8])->Result<()>{
        let folder=folder()?;
        clear(&folder);
        // The setup waits for this process, installs, and opens the new version.
        let args=["/SILENT".into(),"/NORESTART".into(),format!("/UPDATE={}",std::process::id())];
        start(&folder,asset,setup,&args,Duration::from_secs(2))
    }
}

fn start(folder:&Path,asset:&Asset,setup:&[u8],args:&[String],settle:Duration)->Result<()>{
    let stamp=SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();
    let path=folder.join(format!("update-{stamp:x}.exe"));
    let held=save(&path,asset,setup)?;
    let result=(||{
        let mut child=Command::new(&path).args(args).current_dir(folder).spawn().map_err(|e|format!("Windows did not start the installer. {e}"))?;
        // It has to wait for this process, so ending this early means it gave up.
        let end=Instant::now()+settle;
        while Instant::now()<end{
            guard(matches!(child.try_wait(),Ok(None)),"The installer stopped early. Nothing was changed.")?;
            pause(50);
        }
        Ok(())
    })();
    drop(held);
    if result.is_err(){remove(&path);}
    result
}
fn remove(path:&Path){let _=patiently(||pause(100),||fs::remove_file(path));}
// While the returned file is open, others can only read it. What gets started is
// therefore what was verified.
fn save(path:&Path,asset:&Asset,setup:&[u8])->Result<File>{
    // Never opens something that is already there.
    let mut file=OpenOptions::new().write(true).create_new(true).open(path).map_err(|e|format!("Cannot save the installer. {e}"))?;
    let result=(||{
        file.write_all(setup).and_then(|()|file.sync_all()).map_err(|e|format!("Cannot save the installer. {e}"))?;
        drop(file);
        let mut held=patiently(||pause(100),||OpenOptions::new().read(true).share_mode(1).open(path)).map_err(|_|UNVERIFIED)?;
        let mut saved=Vec::with_capacity(setup.len());
        held.read_to_end(&mut saved).map_err(|_|UNVERIFIED)?;
        asset.verify(&saved)?;
        Ok(held)
    })();
    if result.is_err(){remove(path);}
    result
}

// GitHub hands downloads over to its own storage.
fn trusted(url:&str)->bool{
    let Some(host)=url.strip_prefix("https://").and_then(|u|u.split(['/','?','#']).next()) else{return false};
    host=="github.com" ||
        host.strip_suffix(".githubusercontent.com").is_some_and(|n|!n.is_empty() && n.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'-'))
}
struct Internet(*mut c_void);
impl Drop for Internet{fn drop(&mut self){unsafe{WinHttpCloseHandle(self.0);}}}
impl Internet{
    fn new(handle:*mut c_void)->Result<Self>{if handle.is_null(){Err(OFFLINE.into())}else{Ok(Self(handle))}}
}
const OFFLINE:&str="GitHub cannot be reached. Check your internet connection.";
struct Address<'a>{host:&'a str,port:u16,path:&'a str,secure:bool}
// Closed in this order.
struct Reply{request:Internet,_server:Internet,_session:Internet}
fn ask(from:&Address,expected:u32,follow:bool)->Result<Reply>{unsafe{
    let session=Internet::new(WinHttpOpen(wide(&format!("StretchPilot/{VERSION}")).as_ptr(),0,null(),null(),0))?;
    WinHttpSetTimeouts(session.0,10000,10000,10000,15000);
    // 1 follows redirects, but never from a secure address to an open one.
    let policy=follow as u32;
    guard(WinHttpSetOption(session.0,WINHTTP_OPTION_REDIRECT_POLICY,(&policy as *const u32).cast(),4)!=0,OFFLINE)?;
    let server=Internet::new(WinHttpConnect(session.0,wide(from.host).as_ptr(),from.port,0))?;
    let request=Internet::new(WinHttpOpenRequest(server.0,wide("GET").as_ptr(),wide(from.path).as_ptr(),null(),null(),null(),
        if from.secure{WINHTTP_FLAG_SECURE}else{0}))?;
    guard(WinHttpSendRequest(request.0,null(),0,null_mut(),0,0,0)!=0 && WinHttpReceiveResponse(request.0,null_mut())!=0,OFFLINE)?;
    let (mut status,mut size)=(0u32,4u32);
    guard(WinHttpQueryHeaders(request.0,WINHTTP_QUERY_STATUS_CODE|WINHTTP_QUERY_FLAG_NUMBER,null(),
        (&mut status as *mut u32).cast(),&mut size,null_mut())!=0,OFFLINE)?;
    guard(status==expected,&format!("GitHub refused the request ({status}). Try again later."))?;
    Ok(Reply{request,_server:server,_session:session})
}}
// Where a page sends its visitors, without going there.
fn moved(from:&Address)->Result<String>{
    let reply=ask(from,302,false)?;
    let mut to=vec![0u16;2048];
    let mut size=(to.len()*2) as u32;
    guard(unsafe{WinHttpQueryHeaders(reply.request.0,WINHTTP_QUERY_LOCATION,null(),to.as_mut_ptr().cast(),&mut size,null_mut())}!=0,
        "GitHub gave an unexpected answer.")?;
    Ok(String::from_utf16_lossy(&to[..size as usize/2]))
}
fn download(path:&str,limit:usize,seconds:u64)->Result<Vec<u8>>{
    fetch(&Address{host:"github.com",port:443,path,secure:true},trusted,limit,Duration::from_secs(seconds))
}
fn fetch(from:&Address,allowed:fn(&str)->bool,limit:usize,time:Duration)->Result<Vec<u8>>{
    let end=Instant::now()+time;
    let reply=ask(from,200,true)?;
    unsafe{
        let mut url=vec![0u16;8192];
        let mut size=(url.len()*2) as u32;
        guard(WinHttpQueryOption(reply.request.0,WINHTTP_OPTION_URL,url.as_mut_ptr().cast(),&mut size)!=0,UNVERIFIED)?;
        url.truncate(url.iter().position(|&c|c==0).unwrap_or(0));
        guard(allowed(&String::from_utf16_lossy(&url)),"The download came from an unexpected address.")?;
        let mut data=Vec::new();
        let mut part=vec![0u8;65536];
        loop{
            let mut count=0;
            guard(Instant::now()<end,"The download took too long. Try again later.")?;
            guard(WinHttpReadData(reply.request.0,part.as_mut_ptr().cast(),part.len() as u32,&mut count)!=0,OFFLINE)?;
            if count==0{return Ok(data)}
            data.extend_from_slice(&part[..count as usize]);
            guard(data.len()<=limit,"The download is larger than expected.")?;
        }
    }
}

// Temporary folders, a server on this PC and harmless programs only. Nothing here
// reaches GitHub, Program Files or the user's data, except the two ignored tests.
#[cfg(test)]
mod tests{
    use super::*;
    use std::{net::TcpListener,sync::atomic::{AtomicU32,Ordering}};
    const URL:&str="https://github.com/AbidQayyumBaharuddin/StretchPilot/releases/download/v2.0.0/StretchPilot-Setup.exe";
    fn setup()->Vec<u8>{[b"MZ".as_slice(),&[7;5000]].concat()}
    fn hex(hash:[u8;32])->String{hash.iter().map(|b|format!("{b:02x}")).collect()}
    // As the workflow writes it.
    fn sums(setup:&[u8])->String{
        format!("{}  StretchPilot-Beta.exe\r\n{}  StretchPilot-Setup.exe\r\n{}  StretchPilot-2.0.0-win64.zip\r\n",
            "A1".repeat(32),hex(sha256(setup).unwrap()).to_uppercase(),"B2".repeat(32))
    }
    fn known(setup:&[u8])->Asset{asset(sums(setup).as_bytes(),"v2.0.0").unwrap()}
    struct Folder(PathBuf);
    impl Folder{
        fn new()->Self{
            static COUNT:AtomicU32=AtomicU32::new(0);
            let now=SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
            let path=std::env::temp_dir().join(format!("stretchpilot-updater-{now:x}-{}",COUNT.fetch_add(1,Ordering::Relaxed)));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn names(&self)->Vec<String>{
            let mut names:Vec<_>=fs::read_dir(&self.0).unwrap().map(|f|f.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }
    }
    // A virus scanner may look at the copied programs for a while.
    impl Drop for Folder{fn drop(&mut self){for _ in 0..50{if fs::remove_dir_all(&self.0).is_ok(){return} pause(200);}}}

    #[test] fn only_newer_stable_versions(){
        for (version,current) in [("v2.0.0","2.0.0-beta.5"),("2.0.0","2.0.0-beta.5"),("v2.0.1","2.0.0"),("v2.10.0","2.9.9"),("v10.0.0","9.99.99")]{
            assert_eq!(newer(version,current).unwrap(),format!("v{}",version.trim_start_matches('v')));
        }
        for (version,current) in [("v1.3.0","2.0.0-beta.5"),("v2.0.0","2.0.0"),("v1.99.99","2.0.0"),("v2.0.0","2.0.1-beta.1")]{
            assert!(newer(version,current).unwrap_err().contains("not newer"),"{version} {current}");
        }
        for bad in ["","v","v2","v2.0","v2.0.0.0","v2.0.0-beta.6","v2.0.0-rc.1","vv2.0.1","V2.0.1","v2.0.01","v02.0.1","v2.0.1 ","v2.0.+1",
            "v2.0.-1","v2.0.100000","v2..1","v2.0.1/../v1","latest","v２.0.1"]{
            assert!(newer(bad,"1.0.0").unwrap_err().contains("stable"),"{bad}");
        }
        assert!(newer("v2.0.0","nonsense").is_err());
    }
    #[test] fn sha256_matches_published_values(){
        assert_eq!(hex(sha256(b"").unwrap()),"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(sha256(b"abc").unwrap()),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(sha256(&vec![b'a';1_000_000]).unwrap()),"cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }
    #[test] fn the_checksum_file_has_to_name_the_setup_once(){
        let setup=setup();
        let found=known(&setup);
        assert_eq!(format!("https://github.com{}",found.path),URL);
        found.verify(&setup).unwrap();
        // The ways in which sha256sum writes it.
        let hash=hex(found.hash);
        for other in [format!("{hash}  {SETUP}"),format!("{hash} *{SETUP}\n"),format!("{}  other\n{hash}  {SETUP}\n","0".repeat(64))]{
            assert_eq!(asset(other.as_bytes(),"v2.0.0").unwrap(),found,"{other}");
        }
        for name in ["stretchpilot-setup.exe","StretchPilot-Setup.exe.txt","StretchPilot-Setup.exe ","x/StretchPilot-Setup.exe"," StretchPilot-Setup.exe",""]{
            assert!(asset(format!("{hash}  {name}").as_bytes(),"v2.0.0").unwrap_err().contains("no installer"),"{name}");
        }
        for text in ["".into(),"<html>".into(),SETUP.into(),format!("{hash} {SETUP}"),format!("{hash}{SETUP}"),[sums(&setup),format!("{hash}  {SETUP}")].concat()]{
            assert!(asset(text.as_bytes(),"v2.0.0").unwrap_err().contains("no installer"),"{text}");
        }
        for bad in ["".into(),hash[1..].into(),format!("{hash}0"),format!("+{}",&hash[1..]),format!("{}é",&hash[2..]),format!("g{}",&hash[1..]),format!("sha256:{hash}")]{
            assert_eq!(asset(format!("{bad}  {SETUP}").as_bytes(),"v2.0.0"),Err(UNVERIFIED.into()),"{bad}");
        }
        // Written as UTF-16 by mistake.
        let wide:Vec<u8>=sums(&setup).encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(asset(&wide,"v2.0.0").is_err() && asset(&[&[0xff,0xfe],wide.as_slice()].concat(),"v2.0.0").is_err());
    }
    #[test] fn only_the_page_of_a_release_names_a_version(){
        assert_eq!(release("https://github.com/AbidQayyumBaharuddin/StretchPilot/releases/tag/v1.3.0").unwrap(),"v1.3.0");
        for bad in ["","v2.0.0","https://github.com/AbidQayyumBaharuddin/StretchPilot/releases","https://github.com/login",
            "http://github.com/AbidQayyumBaharuddin/StretchPilot/releases/tag/v2.0.0","https://github.com/someone/StretchPilot/releases/tag/v2.0.0",
            "https://github.com.example/AbidQayyumBaharuddin/StretchPilot/releases/tag/v2.0.0","/AbidQayyumBaharuddin/StretchPilot/releases/tag/v2.0.0"]{
            assert!(release(bad).is_err(),"{bad}");
        }
    }
    #[test] fn a_changed_installer_is_refused(){
        let good=setup();
        let asset=known(&good);
        for i in [2,3,2500,5001]{
            let mut bad=good.clone();
            bad[i]^=1;
            assert_eq!(asset.verify(&bad),Err(UNVERIFIED.into()));
        }
        assert!(asset.verify(&good[..5001]).is_err() && asset.verify(&[good.as_slice(),b"\0"].concat()).is_err() && asset.verify(b"").is_err());
        // The right checksum does not make a web page a program.
        let page=b"<html>";
        assert!(known(page).verify(page).is_err());
    }

    // Counts the steps and can fail any of them.
    struct Fake{steps:Vec<&'static str>,fail:usize,latest:&'static str,setup:Vec<u8>}
    impl Fake{
        fn new()->Self{Self{steps:vec![],fail:usize::MAX,latest:"v2.0.0",setup:setup()}}
        fn step(&mut self,name:&'static str)->Result<()>{
            self.steps.push(name);
            guard(self.steps.len()-1!=self.fail,"stopped here")
        }
    }
    impl Steps for Fake{
        fn ready(&mut self)->Result<()>{self.step("ready")}
        fn latest(&mut self)->Result<String>{self.step("latest")?;Ok(self.latest.into())}
        fn sums(&mut self,version:&str)->Result<Vec<u8>>{
            assert_eq!(version,"v2.0.0");
            self.step("sums")?;Ok(sums(&setup()).into())
        }
        fn package(&mut self,asset:&Asset)->Result<Vec<u8>>{
            assert!(asset.path.ends_with("/v2.0.0/StretchPilot-Setup.exe"));
            self.step("package")?;Ok(self.setup.clone())
        }
        fn start(&mut self,asset:&Asset,setup:&[u8])->Result<()>{asset.verify(setup).unwrap();self.step("start")}
    }
    const PATH:[&str;6]=["ready","latest","sums","package","ready","start"];
    #[test] fn every_failure_ends_the_update_before_the_setup_starts(){
        let mut all=Fake::new();
        update(&mut all,"2.0.0","2.0.0-beta.5").unwrap();
        assert_eq!(all.steps,PATH);
        for fail in 0..PATH.len(){
            let mut fake=Fake{fail,..Fake::new()};
            assert_eq!(update(&mut fake,"v2.0.0","2.0.0-beta.5"),Err("stopped here".into()));
            assert_eq!(fake.steps,PATH[..=fail]);
        }
        // Nothing is asked from GitHub for a version that cannot be installed.
        for version in ["v1.3.0","v2.0.0-beta.6","nightly"]{
            let mut fake=Fake::new();
            assert!(update(&mut fake,version,"2.0.0-beta.5").is_err() && fake.steps.is_empty());
        }
        // Another release than the one the user agreed to, or none.
        for latest in ["v2.0.1","v1.3.0","2.0.0","v2.0.0-beta.6","v2.0.0 ",""]{
            let mut moved=Fake{latest,..Fake::new()};
            assert_eq!(update(&mut moved,"v2.0.0","2.0.0-beta.5"),Err(CHANGED.into()),"{latest}");
            assert_eq!(moved.steps,PATH[..2]);
        }
        let mut changed=Fake::new();
        changed.setup[100]^=1;
        assert_eq!(update(&mut changed,"v2.0.0","2.0.0-beta.5"),Err(UNVERIFIED.into()));
        assert_eq!(changed.steps,PATH[..4]);
    }
    #[test] fn this_test_program_cannot_be_updated(){
        for error in [ready(),install("v99.0.0")]{assert!(error.unwrap_err().contains("portable"));}
        assert!(install("v1.3.0").unwrap_err().contains("not newer"));
        tidy();
    }
    #[test] fn an_update_needs_a_quiet_moment(){
        idle(true,Ok((false,false)),Ok(false)).unwrap();
        let refused=|admin,game,pending|idle(admin,game,pending).unwrap_err();
        assert!(refused(false,Ok((false,false)),Ok(false)).contains("administrator"));
        for front in [false,true]{assert!(refused(true,Ok((true,front)),Ok(false)).contains("VALORANT"));}
        assert!(refused(true,Ok((false,false)),Ok(true)).contains("recovery"));
        // Not knowing counts as no.
        assert_eq!(refused(true,Err("Cannot list processes".into()),Ok(false)),"Cannot list processes");
        assert!(refused(true,Ok((false,false)),Err(std::io::ErrorKind::PermissionDenied.into())).contains("recovery"));
    }
    #[test] fn a_running_session_blocks_the_update_and_the_other_way_round(){
        let name=format!(r"Local\StretchPilotUpdaterTest{}",std::process::id());
        let first=Idle::hold(&name).unwrap();
        assert!(Idle::hold(&name).is_err());
        // The refused attempt must not keep the name alive.
        drop(first);
        drop(Idle::hold(&name).unwrap());
    }

    #[test] fn only_addresses_of_github_are_trusted(){
        for good in [URL,"https://release-assets.githubusercontent.com/a?b=c","https://objects.githubusercontent.com"]{assert!(trusted(good),"{good}");}
        for bad in ["","http://github.com/a","https://api.github.com/repos","https://github.com.example/a","https://example.com/github.com","https://github.com@example.com/a",
            "https://github.com:444/a","https://githubusercontent.com/a","https://.githubusercontent.com/a","https://a.b.githubusercontent.com/a",
            "https://example.com?.githubusercontent.com","https://example.com#.githubusercontent.com","https://xgithubusercontent.com/a","ftp://github.com/a"]{
            assert!(!trusted(bad),"{bad}");
        }
    }
    // Answers one connection after the other and returns the requested paths.
    fn serve(answers:Vec<String>)->(u16,std::thread::JoinHandle<Vec<String>>){
        let server=TcpListener::bind("127.0.0.1:0").unwrap();
        let port=server.local_addr().unwrap().port();
        (port,std::thread::spawn(move||answers.into_iter().map(|answer|{
            let (mut stream,_)=server.accept().unwrap();
            let mut request=vec![];
            while !request.ends_with(b"\r\n\r\n"){
                let mut byte=[0];
                if stream.read(&mut byte).unwrap()==0{break}
                request.push(byte[0]);
                // The start of an encrypted connection, which this server does not speak.
                if request[0]!=b'G'{return String::new()}
            }
            let _=stream.write_all(answer.as_bytes());
            String::from_utf8(request).unwrap().split(' ').nth(1).unwrap().into()
        }).collect()))
    }
    fn answer(status:&str,more:&str,body:&str)->String{format!("HTTP/1.1 {status}\r\nConnection: close\r\n{more}\r\n{body}")}
    fn redirect(to:&str)->String{answer("302 Found",&format!("Location: {to}\r\nContent-Length: 0\r\n"),"")}
    fn here<'a>(port:u16)->Address<'a>{Address{host:"127.0.0.1",port,path:"/start",secure:false}}
    fn get(port:u16,limit:usize)->Result<Vec<u8>>{fetch(&here(port),|url|url.starts_with("http://127.0.0.1"),limit,Duration::from_secs(20))}
    // What GitHub answers when too many people share one internet address.
    const BUSY:[&str;2]=["403 rate limit exceeded","429 Too Many Requests"];
    #[test] fn the_version_is_read_from_a_redirect_without_following_it(){
        let to=format!("{RELEASE}v2.0.0");
        let (port,server)=serve(vec![redirect(&to)]);
        assert_eq!(moved(&here(port)).as_deref().and_then(|to|Ok(release(to).unwrap())),Ok("v2.0.0".into()));
        assert_eq!(server.join().unwrap(),["/start"]);
        for status in BUSY.iter().chain(&["404 Not Found","500 Error","200 OK","301 Moved Permanently"]){
            let (port,_)=serve(vec![answer(status,&format!("Location: {to}\r\nContent-Length: 0\r\n"),"")]);
            let error=moved(&here(port)).unwrap_err();
            assert!(error.contains(&status[..3]) && error.contains("Try again later"),"{error}");
        }
        // No target, and one that is too long to be read whole.
        for to in ["",&format!("Location: {RELEASE}v{}\r\n","1".repeat(3000))]{
            let (port,_)=serve(vec![answer("302 Found",&format!("{to}Content-Length: 0\r\n"),"")]);
            assert!(moved(&here(port)).unwrap_err().contains("unexpected answer"));
        }
        let port=TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert_eq!(moved(&here(port)),Err(OFFLINE.into()));
    }
    #[test] fn downloads_end_with_the_whole_file_or_an_error(){
        let (port,server)=serve(vec![answer("200 OK","Content-Length: 5\r\n","hello")]);
        assert_eq!(get(port,5).unwrap(),b"hello");
        assert_eq!(server.join().unwrap(),["/start"]);
        for status in BUSY.iter().chain(&["404 Not Found","500 Error","206 Partial Content","204 No Content"]){
            let (port,_)=serve(vec![answer(status,"","hello")]);
            assert!(get(port,5).unwrap_err().contains(&status[..3]));
        }
        // Too large, announced or not.
        for length in ["Content-Length: 6\r\n",""]{
            let (port,_)=serve(vec![answer("200 OK",length,"hello!")]);
            assert!(get(port,5).unwrap_err().contains("larger"));
        }
        // A connection that breaks off is an error, or leaves a file that verify refuses.
        let (port,_)=serve(vec![answer("200 OK","Content-Length: 5002\r\n","MZ")]);
        assert!(get(port,5002).is_err_and(|e|e==OFFLINE) || known(&setup()).verify(b"MZ").is_err());
        // Nobody answers.
        let port=TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert_eq!(get(port,5),Err(OFFLINE.into()));
    }
    #[test] fn downloads_follow_redirects_and_check_where_they_end(){
        let ok=||answer("200 OK","Content-Length: 2\r\n","ok");
        let (port,server)=serve(vec![redirect("/next"),ok()]);
        assert_eq!(get(port,5).unwrap(),b"ok");
        assert_eq!(server.join().unwrap(),["/start","/next"]);
        // The address at the end decides, not the one asked for.
        let (port,_)=serve(vec![redirect("/next"),ok()]);
        assert!(fetch(&here(port),|url|!url.ends_with("/next"),5,Duration::from_secs(20)).unwrap_err().contains("unexpected address"));
        // No plain connection is ever accepted for an update.
        let (port,_)=serve(vec![ok()]);
        assert!(fetch(&here(port),trusted,5,Duration::from_secs(20)).is_err());
        let (port,_)=serve(vec![ok()]);
        assert!(fetch(&Address{secure:true,..here(port)},|_|true,5,Duration::from_secs(20)).is_err());
    }
    #[test] fn a_download_cannot_go_on_forever(){
        let (port,_)=serve(vec![answer("200 OK","Content-Length: 5\r\n","hello")]);
        assert!(fetch(&here(port),|_|true,5,Duration::ZERO).unwrap_err().contains("too long"));
    }

    // Started as a stand-in for the setup by the tests below.
    #[test] #[ignore="stand-in for the setup"] fn sleeper(){pause(3000)}
    fn stand_in()->(Vec<u8>,Asset){
        let program=fs::read(std::env::current_exe().unwrap()).unwrap();
        let hash=sha256(&program).unwrap();
        (program,Asset{path:String::new(),hash})
    }
    // Always names one test. Without that, the copy would run all of them, and start
    // copies of its own.
    fn args(test:&str)->Vec<String>{["--ignored","--exact",test].map(String::from).to_vec()}
    #[test] fn a_verified_setup_is_saved_started_and_kept(){
        let (program,asset)=stand_in();
        let folder=Folder::new();
        start(&folder.0,&asset,&program,&args("updater::tests::sleeper"),Duration::from_millis(1000)).unwrap();
        let names=folder.names();
        assert!(names.len()==1 && names[0].starts_with("update-") && names[0].ends_with(".exe"),"{names:?}");
        // Still running, so it cannot be deleted yet. Later it can.
        assert!(!clear(&folder.0));
        let end=Instant::now()+Duration::from_secs(20);
        while !clear(&folder.0){assert!(Instant::now()<end);pause(100);}
        assert!(folder.names().is_empty());
    }
    #[test] fn a_setup_that_gives_up_or_cannot_run_leaves_nothing_behind(){
        let (program,asset)=stand_in();
        let folder=Folder::new();
        fs::write(folder.0.join("StretchPilot.exe"),"x").unwrap();
        // Without a test to run, the stand-in ends at once.
        let error=start(&folder.0,&asset,&program,&args("none"),Duration::from_secs(20)).unwrap_err();
        assert!(error.contains("stopped early"),"{error}");
        assert_eq!(folder.names(),["StretchPilot.exe"]);
        // The saved file does not match.
        let mut bad=program;
        bad[5000]^=1;
        assert_eq!(start(&folder.0,&asset,&bad,&args("none"),Duration::ZERO),Err(UNVERIFIED.into()));
        assert_eq!(folder.names(),["StretchPilot.exe"]);
        // It matches, but Windows cannot run it.
        let broken=setup();
        assert!(start(&folder.0,&known(&broken),&broken,&args("none"),Duration::ZERO).unwrap_err().contains("did not start"));
        assert_eq!(folder.names(),["StretchPilot.exe"]);
        assert!(start(&folder.0.join("missing"),&asset,&bad,&args("none"),Duration::ZERO).unwrap_err().contains("Cannot save"));
    }
    #[test] fn nobody_can_exchange_the_setup_between_check_and_start(){
        let folder=Folder::new();
        let path=folder.0.join("update-1.exe");
        let good=setup();
        let held=save(&path,&known(&good),&good).unwrap();
        for access in [OpenOptions::new().write(true),OpenOptions::new().append(true)]{assert!(access.open(&path).is_err());}
        assert!(fs::remove_file(&path).is_err() && fs::rename(&path,folder.0.join("moved.exe")).is_err() && fs::write(&path,"x").is_err());
        fs::write(folder.0.join("other.exe"),"x").unwrap();
        assert!(fs::rename(folder.0.join("other.exe"),&path).is_err());
        assert_eq!(fs::read(&path).unwrap(),good);
        drop(held);
        // Something that is already there is neither used nor touched.
        fs::write(&path,"someone else").unwrap();
        assert!(save(&path,&known(&good),&good).unwrap_err().contains("Cannot save"));
        assert_eq!(fs::read(&path).unwrap(),b"someone else");
    }
    #[test] fn only_used_setups_are_deleted(){
        let folder=Folder::new();
        let kept=["README.md","StretchPilot.exe","unins000.dat","unins000.exe","update-notes.txt"];
        for name in kept.iter().chain(&["update-1f.exe","update-0123456789abcdef0123456789abcdef.exe"]){fs::write(folder.0.join(name),"x").unwrap();}
        assert!(clear(&folder.0));
        assert_eq!(folder.names(),kept);
        assert!(clear(&folder.0.join("missing")));
    }

    // The setup script repeats names from the app. A difference would only show after
    // an update, for example as a sign-in entry that stays behind.
    #[test] fn the_setup_script_fits_the_app(){
        let script=include_str!("../installer/Setup.iss").replace("\r\n","\n");
        let has=|line:&str|assert!(script.lines().any(|l|l.trim()==line),"{line}");
        // Without these, 1.3.0 could not update itself to this version.
        has("AppId=StretchPilotPreview");
        has(r"DefaultDirName={autopf}\StretchPilot");
        has(&format!("OutputBaseFilename={}",SETUP.trim_end_matches(".exe")));
        has("PrivilegesRequired=admin");
        has("CloseApplications=no");
        let value=|source:&str,start:&str|source.split(start).nth(1).unwrap_or_else(||panic!("{start}")).split('"').next().unwrap().to_owned();
        let sign_in=value(include_str!("startup.rs"),"const NAME:&str=\"");
        has(&format!("RunName = '{sign_in}';"));
        let dashboard=value(include_str!("gui.rs"),"let name=wide(r\"Local\\");
        let names=script.lines().find(|l|l.trim().starts_with("Mutexes =")).unwrap();
        for name in [format!(r"Local\{dashboard}"),SESSION.into(),r"Local\StretchPilotDashboard".into()]{assert!(names.contains(&name),"{name}");}
        assert!(include_str!("win.rs").contains(&format!("r\"{SESSION}\"")));
        assert!(script.contains(r"{localappdata}\StretchPilot\recovery.json") && script.contains("{param:UPDATE|0}"));
        // The only mention of the user's data is that check. Nothing there is deleted.
        for word in ["localappdata","userappdata","ModeBackups","alpha3.json","preferences.json"]{
            let uses=script.lines().filter(|l|l.contains(word) && !l.trim_start().starts_with(';')).count();
            assert_eq!(uses,(word=="localappdata") as usize,"{word}");
        }
    }
    #[test] fn no_slash_is_shown(){
        let code=include_str!("updater.rs").split("#[cfg(test)]").next().unwrap();
        let mut texts=0;
        for line in code.lines().filter(|l|!l.trim_start().starts_with("//")){
            for text in line.split('"').skip(1).step_by(2).filter(|t|t.contains('/')){
                let address=["/AbidQayyumBaharuddin/","https://","{DOWNLOADS}/","StretchPilot/{VERSION}","/SILENT","/NORESTART","/UPDATE="];
                assert!(address.iter().any(|a|text.starts_with(a)),"{text}");
                texts+=1;
            }
        }
        assert!(texts>=10);
    }

    // The real GitHub, reading only. Run on purpose, see UPDATES.md.
    #[test] #[ignore="uses the internet"] fn github_still_answers_as_expected(){
        let tag=latest().unwrap();
        assert!(newer(&tag,"1.2.9").unwrap()==tag);
        let setup=asset(&Live.sums(&tag).unwrap(),&tag).unwrap();
        if tag=="v1.3.0"{assert_eq!(hex(setup.hash),"f7d0faf288e9d311d1a1bf3dfe3aa10a78e8b97088526e8e61a2cc2227f4db7e");}
        setup.verify(&Live.package(&setup).unwrap()).unwrap();
        assert!(Live.sums("v0.0.0").unwrap_err().contains("404"));
    }
}
