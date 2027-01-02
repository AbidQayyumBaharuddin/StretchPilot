// Replaces an installed copy with a newer stable release that the user agreed to.
// UPDATES.md describes the whole path. Any doubt ends it before the setup starts.
use crate::{guard,installed_dir,journal,pause,preferences::{patiently,wide},win,Result,VERSION};
use std::{ffi::c_void,fs::{self,File,OpenOptions},io::{Read,Write},os::windows::fs::{MetadataExt,OpenOptionsExt},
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
    update(&mut github(),version,VERSION,SESSION)
}
// The newest stable release. GitHub's website names it in a redirect. Its API allows only 60
// requests an hour for everyone behind the same internet address, which many people share.
pub fn latest()->Result<String>{newest(GITHUB)}
fn newest(from:Server)->Result<String>{release(&moved(from,LATEST,Duration::from_secs(30))?)}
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
    // Only these. The user may start another update meanwhile, which saves its own.
    let old=used(&folder);
    if old.is_empty(){return}
    std::thread::spawn(move||for _ in 0..20{
        if clear(&old){return}
        pause(500);
    });
}
// The name under which a setup is saved, always with 16 digits. 1.3.0 used 32.
fn package(stamp:u64)->String{format!("update-{stamp:016x}.exe")}
// Exactly these names, and only files. Folders, links and everything else here belong to someone else.
fn ours(name:&str,attributes:u32)->bool{
    // 0x10 is a folder, 0x400 a link.
    attributes&0x410==0 &&
        name.strip_prefix("update-").and_then(|n|n.strip_suffix(".exe")).is_some_and(|n|
            [16,32].contains(&n.len()) && n.bytes().all(|b|matches!(b,b'0'..=b'9'|b'a'..=b'f')))
}
fn used(folder:&Path)->Vec<PathBuf>{
    let Ok(list)=fs::read_dir(folder) else{return vec![]};
    list.flatten().filter(|f|f.metadata().is_ok_and(|m|f.file_name().to_str().is_some_and(|n|ours(n,m.file_attributes()))))
        .map(|f|f.path()).collect()
}
// Whether all of them are gone.
fn clear(files:&[PathBuf])->bool{
    files.iter().filter(|f|fs::remove_file(f).is_err_and(|e|e.kind()!=std::io::ErrorKind::NotFound)).count()==0
}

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
fn update(steps:&mut impl Steps,version:&str,current:&str,session:&str)->Result<()>{
    let wanted=newer(version,current)?;
    steps.ready()?;
    let idle=Idle::hold(session)?;
    guard(steps.latest()?==wanted,CHANGED)?;
    let asset=asset(&steps.sums(&wanted)?,&wanted)?;
    let setup=steps.package(&asset)?;
    asset.verify(&setup)?;
    // The release may have been withdrawn while the download was in progress.
    guard(steps.latest()?==wanted,CHANGED)?;
    // VALORANT may have opened during either network request.
    steps.ready()?;
    steps.start(&asset,&setup)?;
    // Kept until this process ends, so that no session starts before the setup.
    std::mem::forget(idle);
    Ok(())
}
// The setup waits for this process, installs, and opens the new version.
fn switches()->Vec<String>{vec!["/SILENT".into(),"/NORESTART".into(),format!("/UPDATE={}",std::process::id())]}
// GitHub and Program Files. Tests put a server on this PC and a temporary folder in their place.
struct Live<F>{from:Server,allowed:fn(&str)->bool,time:Duration,folder:F,args:Vec<String>}
fn github()->Live<fn()->Result<PathBuf>>{
    Live{from:GITHUB,allowed:trusted,time:Duration::from_secs(150),folder,args:switches()}
}
impl<F:FnMut()->Result<PathBuf>> Steps for Live<F>{
    fn ready(&mut self)->Result<()>{(self.folder)().map(|_|())}
    fn latest(&mut self)->Result<String>{newest(self.from)}
    fn sums(&mut self,version:&str)->Result<Vec<u8>>{
        fetch(self.from,&format!("{DOWNLOADS}/{version}/{SUMS}"),self.allowed,4096,Duration::from_secs(30))
    }
    fn package(&mut self,asset:&Asset)->Result<Vec<u8>>{fetch(self.from,&asset.path,self.allowed,LIMIT,self.time)}
    fn start(&mut self,asset:&Asset,setup:&[u8])->Result<()>{
        let folder=(self.folder)()?;
        clear(&used(&folder));
        start(&folder,asset,setup,&self.args,Duration::from_secs(2))
    }
}

fn start(folder:&Path,asset:&Asset,setup:&[u8],args:&[String],settle:Duration)->Result<()>{
    let stamp=SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos() as u64;
    let path=folder.join(package(stamp));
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
        host.split_once('.').is_some_and(|(prefix,domain)|{
            domain=="githubusercontent.com" && !prefix.is_empty() &&
                prefix.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'-')
        })
}
struct Internet(*mut c_void);
impl Drop for Internet{fn drop(&mut self){unsafe{WinHttpCloseHandle(self.0);}}}
impl Internet{
    fn new(handle:*mut c_void)->Result<Self>{if handle.is_null(){Err(OFFLINE.into())}else{Ok(Self(handle))}}
}
const OFFLINE:&str="GitHub cannot be reached. Check your internet connection.";
const SLOW:&str="GitHub took too long. Try again later.";
#[derive(Clone,Copy)]
struct Server{host:&'static str,port:u16,secure:bool}
const GITHUB:Server=Server{host:"github.com",port:443,secure:true};
// WinHTTP only limits single steps, and a server that sends a byte now and then can stretch each of
// them. So the work runs beside, and nobody waits for it longer than this.
fn within<T:Send+'static>(time:Duration,work:impl FnOnce()->Result<T>+Send+'static)->Result<T>{
    let (done,result)=std::sync::mpsc::channel();
    std::thread::spawn(move||{let _=done.send(work());});
    result.recv_timeout(time).unwrap_or_else(|_|Err(SLOW.into()))
}
// Closed in this order.
struct Reply{request:Internet,_server:Internet,_session:Internet}
fn ask(from:Server,path:&str,expected:u32,follow:bool)->Result<Reply>{unsafe{
    // With the proxy from Windows settings, as in 1.3.0. Only tests use open addresses, on this PC.
    let access=if from.secure{WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY}else{WINHTTP_ACCESS_TYPE_NO_PROXY};
    let session=Internet::new(WinHttpOpen(wide(&format!("StretchPilot/{VERSION}")).as_ptr(),access,null(),null(),0))?;
    WinHttpSetTimeouts(session.0,10000,10000,10000,15000);
    // 1 follows redirects, but never from a secure address to an open one.
    let policy=follow as u32;
    guard(WinHttpSetOption(session.0,WINHTTP_OPTION_REDIRECT_POLICY,(&policy as *const u32).cast(),4)!=0,OFFLINE)?;
    let server=Internet::new(WinHttpConnect(session.0,wide(from.host).as_ptr(),from.port,0))?;
    let request=Internet::new(WinHttpOpenRequest(server.0,wide("GET").as_ptr(),wide(path).as_ptr(),null(),null(),null(),
        if from.secure{WINHTTP_FLAG_SECURE}else{0}))?;
    guard(WinHttpSendRequest(request.0,null(),0,null_mut(),0,0,0)!=0 && WinHttpReceiveResponse(request.0,null_mut())!=0,OFFLINE)?;
    let (mut status,mut size)=(0u32,4u32);
    guard(WinHttpQueryHeaders(request.0,WINHTTP_QUERY_STATUS_CODE|WINHTTP_QUERY_FLAG_NUMBER,null(),
        (&mut status as *mut u32).cast(),&mut size,null_mut())!=0,OFFLINE)?;
    guard(status==expected,&format!("GitHub refused the request ({status}). Try again later."))?;
    Ok(Reply{request,_server:server,_session:session})
}}
// Where a page sends its visitors, without going there.
fn moved(from:Server,path:&'static str,time:Duration)->Result<String>{within(time,move||{
    let reply=ask(from,path,302,false)?;
    let mut to=vec![0u16;2048];
    let mut size=(to.len()*2) as u32;
    guard(unsafe{WinHttpQueryHeaders(reply.request.0,WINHTTP_QUERY_LOCATION,null(),to.as_mut_ptr().cast(),&mut size,null_mut())}!=0,
        "GitHub gave an unexpected answer.")?;
    Ok(String::from_utf16_lossy(&to[..size as usize/2]))
})}
fn fetch(from:Server,path:&str,allowed:fn(&str)->bool,limit:usize,time:Duration)->Result<Vec<u8>>{
    let (path,end)=(path.to_owned(),Instant::now()+time);
    within(time,move||{
        let reply=ask(from,&path,200,true)?;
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
                // Nobody waits for the rest any more.
                guard(Instant::now()<end,SLOW)?;
                guard(WinHttpReadData(reply.request.0,part.as_mut_ptr().cast(),part.len() as u32,&mut count)!=0,OFFLINE)?;
                if count==0{return Ok(data)}
                data.extend_from_slice(&part[..count as usize]);
                guard(data.len()<=limit,"The download is larger than expected.")?;
            }
        }
    })
}

// Temporary folders, a server on this PC and harmless programs only. Nothing here
// reaches GitHub, Program Files or the user's data, except the two ignored tests.
#[cfg(test)]
mod tests{
    use super::*;
    use std::{net::TcpListener,sync::{Arc,Mutex,atomic::{AtomicU32,Ordering}}};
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
        // A tab, a lone return at the end, a mark in front of the line, and text in another encoding.
        for text in [format!("{hash}\t{SETUP}"),format!("{hash} \t{SETUP}"),format!("{hash}\t {SETUP}"),format!("{hash}\t*{SETUP}"),format!("{hash}  {SETUP}\r"),format!("{hash}  {SETUP}\0")]{
            assert!(asset(text.as_bytes(),"v2.0.0").unwrap_err().contains("no installer"),"{text}");
        }
        for text in [format!("\u{feff}{hash}  {SETUP}").into_bytes(),[format!("{hash}  {SETUP}\n").as_bytes(),b"\xe9"].concat()]{
            assert_eq!(asset(&text,"v2.0.0"),Err(UNVERIFIED.into()));
        }
        // A mark in front of another file changes nothing about the setup.
        assert_eq!(asset(format!("\u{feff}{}",sums(&setup)).as_bytes(),"v2.0.0").unwrap(),found);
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
    fn free_name()->String{
        static COUNT:AtomicU32=AtomicU32::new(0);
        format!(r"Local\StretchPilotUpdaterTest{}-{}",std::process::id(),COUNT.fetch_add(1,Ordering::Relaxed))
    }
    const PATH:[&str;7]=["ready","latest","sums","package","latest","ready","start"];
    #[test] fn every_failure_ends_the_update_before_the_setup_starts(){
        let mut all=Fake::new();
        update(&mut all,"2.0.0","2.0.0-beta.5",&free_name()).unwrap();
        assert_eq!(all.steps,PATH);
        for fail in 0..PATH.len(){
            let mut fake=Fake{fail,..Fake::new()};
            assert_eq!(update(&mut fake,"v2.0.0","2.0.0-beta.5",&free_name()),Err("stopped here".into()));
            assert_eq!(fake.steps,PATH[..=fail]);
        }
        // Nothing is asked from GitHub for a version that cannot be installed.
        for version in ["v1.3.0","v2.0.0-beta.6","nightly"]{
            let mut fake=Fake::new();
            assert!(update(&mut fake,version,"2.0.0-beta.5",&free_name()).is_err() && fake.steps.is_empty());
        }
        // Another release than the one the user agreed to, or none.
        for latest in ["v2.0.1","v1.3.0","2.0.0","v2.0.0-beta.6","v2.0.0 ",""]{
            let mut moved=Fake{latest,..Fake::new()};
            assert_eq!(update(&mut moved,"v2.0.0","2.0.0-beta.5",&free_name()),Err(CHANGED.into()),"{latest}");
            assert_eq!(moved.steps,PATH[..2]);
        }
        let mut changed=Fake::new();
        changed.setup[100]^=1;
        assert_eq!(update(&mut changed,"v2.0.0","2.0.0-beta.5",&free_name()),Err(UNVERIFIED.into()));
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
        let name=free_name();
        let first=Idle::hold(&name).unwrap();
        assert!(Idle::hold(&name).is_err());
        // The refused attempt must not keep the name alive.
        drop(first);
        drop(Idle::hold(&name).unwrap());
    }

    #[test] fn only_addresses_of_github_are_trusted(){
        for good in [URL,"https://release-assets.githubusercontent.com/a?b=c","https://objects.githubusercontent.com"]{assert!(trusted(good),"{good}");}
        for bad in ["","http://github.com/a","https://api.github.com/repos","https://github.com.example/a","https://example.com/github.com","https://github.com@example.com/a",
            "https://github.com:444/a","https://github.com\\@example.com/a","https://example.com\\.githubusercontent.com/a","https://github.com.","https://","https://githubusercontent.com/a","https://.githubusercontent.com/a","https://a.b.githubusercontent.com/a",
            "https://example.com?.githubusercontent.com","https://example.com#.githubusercontent.com","https://xgithubusercontent.com/a","https://assets.evilgithubusercontent.com/a","https://assets.githubusercontent.com.example.org/a","ftp://github.com/a"]{
            assert!(!trusted(bad),"{bad}");
        }
    }
    // Windows refuses an answer that comes before its request, so servers read that first.
    fn request(stream:&mut std::net::TcpStream)->Vec<u8>{
        let (mut request,mut byte)=(vec![],[0]);
        while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0)==1{request.push(byte[0]);}
        request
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
    fn here(port:u16)->Server{Server{host:"127.0.0.1",port,secure:false}}
    const LONG:Duration=Duration::from_secs(20);
    fn target(port:u16)->Result<String>{moved(here(port),"/start",LONG)}
    fn get(port:u16,limit:usize)->Result<Vec<u8>>{fetch(here(port),"/start",|url|url.starts_with("http://127.0.0.1"),limit,LONG)}
    // What GitHub answers when too many people share one internet address.
    const BUSY:[&str;2]=["403 rate limit exceeded","429 Too Many Requests"];
    #[test] fn the_version_is_read_from_a_redirect_without_following_it(){
        let to=format!("{RELEASE}v2.0.0");
        let (port,server)=serve(vec![redirect(&to)]);
        assert_eq!(target(port).as_deref().and_then(|to|Ok(release(to).unwrap())),Ok("v2.0.0".into()));
        assert_eq!(server.join().unwrap(),["/start"]);
        for status in BUSY.iter().chain(&["404 Not Found","500 Error","200 OK","301 Moved Permanently"]){
            let (port,_)=serve(vec![answer(status,&format!("Location: {to}\r\nContent-Length: 0\r\n"),"")]);
            let error=target(port).unwrap_err();
            assert!(error.contains(&status[..3]) && error.contains("Try again later"),"{error}");
        }
        // No target, and one that is too long to be read whole.
        for to in ["",&format!("Location: {RELEASE}v{}\r\n","1".repeat(3000))]{
            let (port,_)=serve(vec![answer("302 Found",&format!("{to}Content-Length: 0\r\n"),"")]);
            assert!(target(port).unwrap_err().contains("unexpected answer"));
        }
        let port=TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert_eq!(target(port),Err(OFFLINE.into()));
    }
    // rust-alpha.yml tells an outage of GitHub from a fault by these words. Change both together.
    #[test] fn the_workflow_recognises_an_outage(){
        assert!(OFFLINE.contains("GitHub cannot be reached") && SLOW.contains("took too long"));
        let (port,_)=serve(vec![answer("503 Service Unavailable","","")]);
        assert!(get(port,5).unwrap_err().contains("GitHub refused the request (503)"));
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
        assert!(fetch(here(port),"/start",|url|!url.ends_with("/next"),5,LONG).unwrap_err().contains("unexpected address"));
        // No plain connection is ever accepted for an update.
        let (port,_)=serve(vec![ok()]);
        assert!(fetch(here(port),"/start",trusted,5,LONG).is_err());
        let (port,_)=serve(vec![ok()]);
        assert!(fetch(Server{secure:true,..here(port)},"/start",|_|true,5,LONG).is_err());
    }
    // Sends the start at once and then one more byte every tenth of a second, for six seconds.
    fn dripping(start:&'static str)->u16{
        let server=TcpListener::bind("127.0.0.1:0").unwrap();
        let port=server.local_addr().unwrap().port();
        std::thread::spawn(move||{
            let (mut stream,_)=server.accept().unwrap();
            request(&mut stream);
            let _=stream.write_all(start.as_bytes());
            for _ in 0..60{if stream.write_all(b"x").is_err(){return} pause(100);}
        });
        port
    }
    #[test] fn a_slow_server_cannot_stretch_the_time_limit(){
        let second=Duration::from_secs(1);
        for start in ["HTTP/1.1 200 OK\r\nContent-Length: 60\r\n\r\n","HTTP/1.1 200 OK\r\nX-Slow: "]{
            let began=Instant::now();
            let error=fetch(here(dripping(start)),"/start",|_|true,100,second).unwrap_err();
            assert!(error.contains("too long") && began.elapsed()<3*second,"{error} after {:?}",began.elapsed());
        }
        let began=Instant::now();
        let error=moved(here(dripping("HTTP/1.1 302 Found\r\nX-Slow: ")),"/start",second).unwrap_err();
        assert!(error.contains("too long") && began.elapsed()<3*second,"{error} after {:?}",began.elapsed());
    }
    // Otherwise it would go on in the background, up to the size limit.
    #[test] fn a_download_that_took_too_long_is_given_up(){
        let server=TcpListener::bind("127.0.0.1:0").unwrap();
        let port=server.local_addr().unwrap().port();
        let sending=std::thread::spawn(move||{
            let (mut stream,_)=server.accept().unwrap();
            request(&mut stream);
            let began=Instant::now();
            let _=stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
            while began.elapsed()<LONG && stream.write_all(&[0;65536]).is_ok(){pause(20);}
            began.elapsed()
        });
        assert_eq!(fetch(here(port),"/start",|_|true,usize::MAX,Duration::from_millis(500)),Err(SLOW.into()));
        assert!(sending.join().unwrap()<Duration::from_secs(5));
    }

    // Programs of Windows stand in for the setup. Never this test program: with a fault in the
    // arguments, a copy of it would run all tests and start copies of its own.
    fn stand_in()->(Vec<u8>,Asset){
        let program=fs::read(Path::new(&std::env::var_os("SystemRoot").unwrap()).join("System32").join("PING.EXE")).unwrap();
        let hash=sha256(&program).unwrap();
        (program,Asset{path:String::new(),hash})
    }
    // Keeps it busy for about four seconds. With the real switches it ends at once.
    fn waiting()->Vec<String>{["-n","5","127.0.0.1"].map(String::from).to_vec()}
    #[test] fn a_verified_setup_is_saved_started_and_kept(){
        let (program,asset)=stand_in();
        let folder=Folder::new();
        start(&folder.0,&asset,&program,&waiting(),Duration::from_millis(1000)).unwrap();
        let names=folder.names();
        assert!(names.len()==1 && ours(&names[0],0x20),"{names:?}");
        // Still running, so it cannot be deleted yet. Later it can.
        assert!(!clear(&used(&folder.0)));
        let end=Instant::now()+Duration::from_secs(20);
        while !clear(&used(&folder.0)){assert!(Instant::now()<end);pause(100);}
        assert!(folder.names().is_empty());
    }
    #[test] fn a_setup_that_gives_up_or_cannot_run_leaves_nothing_behind(){
        let (program,asset)=stand_in();
        let folder=Folder::new();
        fs::write(folder.0.join("StretchPilot.exe"),"x").unwrap();
        let error=start(&folder.0,&asset,&program,&switches(),Duration::from_secs(20)).unwrap_err();
        assert!(error.contains("stopped early"),"{error}");
        assert_eq!(folder.names(),["StretchPilot.exe"]);
        // The saved file does not match.
        let mut bad=program;
        bad[5000]^=1;
        assert_eq!(start(&folder.0,&asset,&bad,&switches(),Duration::ZERO),Err(UNVERIFIED.into()));
        assert_eq!(folder.names(),["StretchPilot.exe"]);
        // It matches, but Windows cannot run it.
        let broken=setup();
        let unstarted=start(&folder.0,&known(&broken),&broken,&switches(),Duration::ZERO).unwrap_err();
        assert_eq!(folder.names(),["StretchPilot.exe"]);
        let unsaved=start(&folder.0.join("missing"),&asset,&bad,&switches(),Duration::ZERO).unwrap_err();
        assert!(unstarted.contains("did not start") && unsaved.contains("Cannot save"));
        // The reason goes to the log, which people share. So it names no folder.
        for error in [unstarted,unsaved]{assert!(!error.contains('\\') && !error.contains("stretchpilot-updater"),"{error}");}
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
        // Written by this version and by 1.3.0.
        for name in ["update-18a6f0c2b3d4e5f6.exe","update-0123456789abcdef0123456789abcdef.exe"]{fs::write(folder.0.join(name),"x").unwrap();}
        let mut kept:Vec<String>=["README.md","StretchPilot.exe","unins000.dat","unins000.exe","update-notes.txt","update-.exe","update-1f.exe","update-2027.exe",
            "update-28a6f0c2b3d4e5f.exe","update-28a6f0c2b3d4e5f67.exe","update-28a6f0c2b3d4e5fg.exe","update-28A6F0C2B3D4E5F6.exe","Update-38a6f0c2b3d4e5f6.exe",
            "update-48a6f0c2b3d4e5f6.EXE","update-58a6f0c2b3d4e5f6.exe.bak","update-58a6f0c2b3d4e5f6.txt","update-58a6f0c2b3d4e5f6..exe","update-58a6f0c2 b3d4e5f.exe",
            "update- 58a6f0c2b3d4e5f.exe","update--58a6f0c2b3d4e5f.exe","xupdate-58a6f0c2b3d4e5f6.exe","58a6f0c2b3d4e5f6.exe","update-58a6f0c2b3d4e5f6-setup.exe"].map(String::from).to_vec();
        kept.extend([31,33,48].map(|n|format!("update-{}.exe","a".repeat(n))));
        for name in &kept{fs::write(folder.0.join(name),"x").unwrap();}
        // A folder and a link to a folder, both with a name that would fit.
        let (inner,link)=("update-68a6f0c2b3d4e5f6.exe","update-78a6f0c2b3d4e5f6.exe");
        fs::create_dir(folder.0.join(inner)).unwrap();
        fs::write(folder.0.join(inner).join("file"),"x").unwrap();
        assert!(Command::new("cmd").args(["/c","mklink","/J"]).args([folder.0.join(link),folder.0.join(inner)]).stdout(std::process::Stdio::null()).status().unwrap().success());
        kept.extend([inner,link].map(String::from));
        let old=used(&folder.0);
        // Saved after the cleanup has begun, so it belongs to a new update.
        let new=package(0xffff).to_string();
        fs::write(folder.0.join(&new),"x").unwrap();
        // The second time there is nothing left to do.
        assert!(old.len()==2 && clear(&old) && clear(&old));
        kept.push(new);
        kept.sort();
        assert_eq!(folder.names(),kept);
        assert!(folder.0.join(inner).join("file").exists() && used(&folder.0.join("missing")).is_empty());
        // The names that start() gives. A link to a file needs special rights, so only its attributes are tried.
        for stamp in [0,0x1f,u64::MAX]{assert!(ours(&package(stamp),0x20) && !ours(&package(stamp),0x420) && !ours(&package(stamp),0x10));}
    }

    // The whole path from the click to the handover, with a pretend GitHub on this PC.
    #[derive(Clone)]
    struct World{latest:String,sums:Option<Vec<u8>>,setup:Option<Vec<u8>>,storage:&'static str,slow:bool,game:bool,recovery:bool}
    impl World{
        fn new()->Self{
            let setup=stand_in().0;
            Self{latest:format!("{RELEASE}v2.0.0"),sums:Some(sums(&setup).into()),setup:Some(setup),storage:"/storage",slow:false,game:false,recovery:false}
        }
    }
    struct Run{result:Result<()>,asked:Vec<String>,looks:usize,held:bool,free:bool}
    // `meanwhile` happens while the setup is being downloaded.
    fn simulate(folder:&Folder,world:World,meanwhile:fn(&mut World),version:&str,current:&str,args:Vec<String>)->Run{
        let session=free_name();
        let (world,asked,held)=(Arc::new(Mutex::new(world)),Arc::new(Mutex::new(vec![])),Arc::new(Mutex::new(false)));
        let server=TcpListener::bind("127.0.0.1:0").unwrap();
        let port=server.local_addr().unwrap().port();
        let (seen,log,lock,name)=(world.clone(),asked.clone(),held.clone(),session.clone());
        // Waits for more requests until the tests end.
        std::thread::spawn(move||for stream in server.incoming(){
            let mut stream=stream.unwrap();
            let request=request(&mut stream);
            let path=String::from_utf8(request).unwrap().split(' ').nth(1).unwrap_or("").to_owned();
            log.lock().unwrap().push(path.rsplit('/').next().unwrap().to_owned());
            let file=|data:&Option<Vec<u8>>|data.as_ref().map_or(answer("404 Not Found","Content-Length: 0\r\n","").into_bytes(),
                |d|[answer("200 OK",&format!("Content-Length: {}\r\n",d.len()),"").into_bytes(),d.clone()].concat());
            let mut now=seen.lock().unwrap();
            let reply=if path==LATEST{redirect(&now.latest).into_bytes()}
                else if path==format!("{DOWNLOADS}/v2.0.0/{SUMS}"){file(&now.sums)}
                else if path==format!("{DOWNLOADS}/v2.0.0/{SETUP}"){redirect(now.storage).into_bytes()}
                else if path==now.storage{
                    *lock.lock().unwrap()=Idle::hold(&name).is_err();
                    meanwhile(&mut now);
                    file(&now.setup)
                }else{answer("404 Not Found","Content-Length: 0\r\n","").into_bytes()};
            let slow=now.slow;
            drop(now);
            for part in reply.chunks(if slow{1}else{reply.len()}){
                if stream.write_all(part).is_err(){break}
                if slow{pause(50);}
            }
        });
        let mut looks=0;
        let result=update(&mut Live{from:here(port),allowed:|url|url.starts_with("http://127.0.0.1:") && !url.contains("elsewhere"),time:Duration::from_secs(2),
            folder:||{
                looks+=1;
                let now=world.lock().unwrap();
                idle(true,Ok((now.game,false)),Ok(now.recovery)).map(|()|folder.0.clone())
            },args},version,current,&session);
        let (asked,held)=(asked.lock().unwrap().clone(),*held.lock().unwrap());
        Run{result,asked,looks,held,free:Idle::hold(&session).is_ok()}
    }
    const ALL:[&str;5]=["latest",SUMS,SETUP,"storage","latest"];
    #[test] fn a_simulated_update_stops_at_the_first_doubt(){
        let good=World::new();
        let lines=String::from_utf8(good.sums.clone().unwrap()).unwrap();
        let other=sums(b"MZ another program");
        let folder=Folder::new();
        fs::write(folder.0.join("StretchPilot.exe"),"old version").unwrap();
        let nothing:fn(&mut World)=|_|();
        let to=|latest:&str|World{latest:latest.into(),..good.clone()};
        let listed=|sums:Option<String>|World{sums:sums.map(String::into_bytes),..good.clone()};
        // Name, GitHub, what happens during the download, how many requests are made, how often the PC is checked, the message.
        let cases:Vec<(&str,World,fn(&mut World),usize,usize,&str)>=vec![
            ("a newer release came out",to(&format!("{RELEASE}v2.0.1")),nothing,1,1,CHANGED),
            ("the release was withdrawn",to(&format!("{RELEASE}v1.3.0")),nothing,1,1,CHANGED),
            ("the latest is a beta",to(&format!("{RELEASE}v2.0.0-beta.6")),nothing,1,1,CHANGED),
            ("another repository",to("https://github.com/someone/StretchPilot/releases/tag/v2.0.0"),nothing,1,1,"unexpected answer"),
            ("another website",to("https://example.com/AbidQayyumBaharuddin/StretchPilot/releases/tag/v2.0.0"),nothing,1,1,"unexpected answer"),
            ("no checksum file",listed(None),nothing,2,1,"404"),
            ("empty checksum file",listed(Some(String::new())),nothing,2,1,"no installer"),
            ("the setup is not listed",listed(Some(lines.replace(SETUP,"Setup.exe"))),nothing,2,1,"no installer"),
            ("the setup is listed twice",listed(Some(format!("{lines}{other}"))),nothing,2,1,"no installer"),
            ("huge checksum file",listed(Some(format!("{lines}{}"," ".repeat(4096)))),nothing,2,1,"larger"),
            ("wrong checksum",listed(Some(other.clone())),nothing,4,1,UNVERIFIED),
            ("no setup",World{setup:None,..good.clone()},nothing,4,1,"404"),
            ("one wrong byte",good.clone(),|w|w.setup.as_mut().unwrap()[9000]^=1,4,1,UNVERIFIED),
            ("half a setup",good.clone(),|w|{let s=w.setup.as_mut().unwrap();s.truncate(s.len()/2)},4,1,UNVERIFIED),
            ("the files were replaced during the download",good.clone(),|w|{w.setup=Some(b"MZ another program".to_vec());w.sums=Some(sums(b"MZ another program").into())},4,1,UNVERIFIED),
            ("redirect to another place",World{storage:"/elsewhere",..good.clone()},nothing,4,1,"unexpected address"),
            ("slow server",good.clone(),|w|w.slow=true,4,1,SLOW),
            ("withdrawn during the download",good.clone(),|w|w.latest=format!("{RELEASE}v1.3.0"),5,1,CHANGED),
            ("VALORANT opened during the download",good.clone(),|w|w.game=true,5,2,"Close VALORANT"),
            ("recovery appeared during the download",good.clone(),|w|w.recovery=true,5,2,"recovery is pending"),
            ("VALORANT is open",World{game:true,..good.clone()},nothing,0,1,"Close VALORANT"),
            ("recovery is pending",World{recovery:true,..good.clone()},nothing,0,1,"recovery is pending"),
            // Ends at once, because it is no setup and does not know the switches.
            ("the setup gives up",good.clone(),nothing,5,3,"stopped early"),
        ];
        for (name,world,meanwhile,requests,looks,message) in cases{
            let run=simulate(&folder,world,meanwhile,"v2.0.0","2.0.0-beta.5",switches());
            let error=run.result.unwrap_err();
            assert!(error.contains(message),"{name}: {error}");
            let mut expected=ALL[..requests].to_vec();
            if name.starts_with("redirect"){expected[3]="elsewhere";}
            // The third look is the one of the start, so with fewer nothing was saved or started.
            assert_eq!((run.asked,run.looks),(expected.into_iter().map(String::from).collect(),looks),"{name}");
            assert!(run.free && (run.held || requests<4),"{name}");
            assert_eq!(folder.names(),["StretchPilot.exe"],"{name}");
        }
        for (version,current) in [("v2.0.0","2.0.0"),("v1.3.0","2.0.0"),("v2.0.0","2.0.1-beta.1"),("v2.0.0-beta.6","2.0.0-beta.5")]{
            let run=simulate(&folder,good.clone(),nothing,version,current,switches());
            assert!(run.result.is_err() && run.asked.is_empty() && run.looks==0,"{version} {current}");
        }
    }
    #[test] fn a_simulated_update_is_handed_over(){
        let folder=Folder::new();
        // Left by a power loss while saving.
        let old=folder.0.join(package(1));
        fs::write(&old,"MZ incomplete").unwrap();
        let run=simulate(&folder,World::new(),|_|(),"v2.0.0","2.0.0-beta.5",waiting());
        run.result.unwrap();
        assert_eq!((run.asked,run.looks),(ALL.map(String::from).to_vec(),3));
        // No session can start until this process has ended.
        assert!(run.held && !run.free && !old.exists());
        let saved=used(&folder.0);
        assert!(saved.len()==1 && folder.names().len()==1);
        assert!(stand_in().0==fs::read(&saved[0]).unwrap() && !clear(&saved));
    }
    // The simulations replace these, so they would not notice a mistake here.
    #[test] fn a_real_update_uses_github_and_its_checks(){
        let real=github();
        assert!(real.from.secure && real.from.host=="github.com" && real.from.port==443 && real.args==switches());
        assert!((real.allowed)(URL) && !(real.allowed)("http://127.0.0.1/a") && !(real.allowed)("https://example.com/a"));
        assert!((real.folder)().unwrap_err().contains("portable") && real.time<=Duration::from_secs(150));
    }
    #[test] fn the_setup_learns_which_process_to_wait_for(){
        assert_eq!(switches(),["/SILENT".into(),"/NORESTART".into(),format!("/UPDATE={}",std::process::id())]);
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
        // Used setups go by the rule of ours(), and everything is asked again after the program checked itself.
        assert!(script.contains("UsedSetup(Found.Name) and (Found.Attributes and $410 = 0)") && !script.contains("[UninstallDelete]"));
        assert_eq!(script.matches("Result := Problem();").count(),2);
        let in_place=script.split("procedure CheckInPlace();").nth(1).unwrap();
        assert!(in_place.find("Reason := Problem();").unwrap()<in_place.find("Ready := CopyFile(").unwrap());
        // Removing it asks twice as well, the second time after the user has confirmed and before anything goes.
        let removing=script.split("procedure CurUninstallStepChanged(").nth(1).unwrap();
        let again=removing.find("if CurUninstallStep = usAppMutexCheck then\n    if not CanRemove() then\n      Abort;").unwrap();
        assert!(again<removing.find("RemoveTasks();").unwrap() && script.contains("Result := CanRemove();"));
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

    // Files that are about to be published, in the folder that STRETCHPILOT_RELEASE names. For the workflow.
    #[test] #[ignore="needs built release files"] fn built_release_files_are_accepted(){
        let folder=PathBuf::from(std::env::var_os("STRETCHPILOT_RELEASE").expect("STRETCHPILOT_RELEASE"));
        let (sums,setup)=(fs::read(folder.join(SUMS)).unwrap(),fs::read(folder.join(SETUP)).unwrap());
        assert!(sums.len()<=4096 && setup.len()<=LIMIT);
        asset(&sums,"v2.0.0").unwrap().verify(&setup).unwrap();
    }
    // The real GitHub, reading only. Run on purpose, see UPDATES.md.
    #[test] #[ignore="uses the internet"] fn github_still_answers_as_expected(){
        let tag=latest().unwrap();
        assert!(newer(&tag,"1.2.9").unwrap()==tag);
        let setup=asset(&github().sums(&tag).unwrap(),&tag).unwrap();
        if tag=="v1.3.0"{assert_eq!(hex(setup.hash),"f7d0faf288e9d311d1a1bf3dfe3aa10a78e8b97088526e8e61a2cc2227f4db7e");}
        setup.verify(&github().package(&setup).unwrap()).unwrap();
        // With the reason, as the workflow reads from it whether GitHub was just out of reach.
        let error=github().sums("v0.0.0").unwrap_err();
        assert!(error.contains("404"),"{error}");
    }
}
