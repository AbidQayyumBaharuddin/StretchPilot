use super::*;
use preferences::{Settings,wide};
#[path="startup.rs"]
pub(crate) mod startup;
use std::{mem::{size_of,zeroed},ptr::null,sync::{Mutex,atomic::{AtomicIsize,AtomicBool}}};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::{LibraryLoader::GetModuleHandleW,Threading::CreateMutexW},
    UI::{Input::KeyboardAndMouse::{EnableWindow,IsWindowEnabled,GetFocus,SetFocus},Controls::*,Shell::*,WindowsAndMessaging::*,HiDpi::GetDpiForSystem}
};

const TRAY:u32=WM_APP+1;
const ACTION:u32=WM_APP+2;
const BG:u32=0x0b0b0b;
const WHITE:u32=0xf7f7f7;

static HOST:AtomicIsize=AtomicIsize::new(0);
static SHELL:std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(0);
static BUSY:AtomicBool=AtomicBool::new(false);
static CHECKING:AtomicBool=AtomicBool::new(false);
static STATUS:Mutex<String>=Mutex::new(String::new());
static UPDATE:Mutex<String>=Mutex::new(String::new());
static AVAILABLE:Mutex<Option<String>>=Mutex::new(None);
static HANDED_OVER:AtomicBool=AtomicBool::new(false);
static INSTALLING:AtomicBool=AtomicBool::new(false);
// An action has run and the dashboard has not seen its result yet, so nobody knows whether a record is left.
static UNSEEN:AtomicBool=AtomicBool::new(false);

// A size from the menu, as one code above all others.
const SIZES:usize=640<<16;
fn size_code([w,h]:[u32;2])->usize{(w<<16|h) as usize}
fn size_of_code(code:usize)->[u32;2]{[(code>>16) as u32,(code&0xffff) as u32]}
fn post(code:usize){
    let hwnd=HOST.load(Ordering::Relaxed);
    if hwnd!=0{unsafe{PostMessageW(hwnd,ACTION,code,0);}}
}
fn status(s:&str){*STATUS.lock().unwrap()=s.into();post(80)}
// Stopping cannot finish before the user has done this, so keep saying it.
const DISCONNECT:&str="Disconnect the other screen to finish restoring";
const CLOSE_GAME:&str="Desktop restored. Waiting for VALORANT to close";
fn progress(s:&str){if ![DISCONNECT,CLOSE_GAME].contains(&STATUS.lock().unwrap().as_str()){status(s)}}
const STANDBY:&str="Standby. Press Start before you press Play";
// Why nothing can be chosen on this desktop, or None if it can be used. One line on the Display page.
fn unusable(other:bool,now:&Result<Mode>)->Option<&'static str>{
    if other{return Some("Use only the built-in laptop screen. Turn off any other screen.")}
    let Ok(mode)=now else{return Some("Windows gives no answer about the desktop. Unlock the PC first.")};
    if modes::desktop(*mode){return None}
    let [w,h,_,bits]=*mode;
    Some(if bits!=32{"Set Windows to 32-bit colour first."}
        else if w<h{"Turn the desktop to landscape in the display settings first."}
        else if w<800 || h<600{"Desktop too small. Choose at least 800 × 600 in Windows."}
        else{"This desktop resolution or refresh rate is not supported."})
}
// The reason why the last action failed, in full for the Recovery page.
static TROUBLE:Mutex<String>=Mutex::new(String::new());
// The status has room for two lines at the bottom. A longer reason would lose its end there,
// which is the part that says what to do.
fn short(reason:&str)->String{
    match reason.split_once(". "){
        Some((first,_)) if reason.chars().count()>90=>format!("{first}. Activity shows the rest"),
        _=>reason.into()
    }
}
const LEFT_ALONE:&str="Launch skipped. Activity shows the reason";
// The status for a line of the log, if the line changes it.
fn headline(s:&str,now:&str)->Option<String>{
    if s.starts_with("Ready."){
        // The next wait starts as soon as that game has closed, often before anyone looks.
        if now.starts_with(BACK){return Some(format!("Ready. {now}"))}
        return Some(if now==LEFT_ALONE{"Ready. The last launch was skipped, Activity shows why"}else{"Ready. Press Play in Riot Client"}.into())
    }
    if s.starts_with("Target verified"){return Some(format!("Game display active at {} Hz",desktop()[2]))}
    if let Some(rate)=s.strip_prefix(RATE){return Some(format!("Game display active at {}",rate.split('.').next().unwrap_or("")))}
    if s.starts_with("Check passed") || s.starts_with(BACK){return Some(s.into())}
    [
        ("VALORANT detected","VALORANT detected. Preparing the display…"),
        (SKIPPED,LEFT_ALONE),
        ("Restoring","Restoring desktop and brightness…"),
        ("Desktop restored. Waiting",CLOSE_GAME),
        ("Launch detection interrupted","Reconnecting launch detection…"),
        ("Windows is not allowing","Unlock the PC to finish restoring"),
        (OTHER_SCREEN,DISCONNECT),
    ].into_iter().find(|(start,_)|s.starts_with(start)).map(|(_,text)|text.into())
}
pub fn event(s:&str){
    if HOST.load(Ordering::Relaxed)==0{return}
    let now=STATUS.lock().unwrap().clone();
    match headline(s,&now){Some(text)=>status(&text),None=>post(81)}
    if s==OTHER_SCREEN{post(85)}
}
// Engine and system actions that arrive while a message box or menu runs its own
// message loop. Without this they are lost, and the dashboard misses a session
// ending or a Quit. Clicks made behind a dialog are still dropped.
static DEFERRED:Mutex<Vec<usize>>=Mutex::new(vec![]);
fn defer(code:usize){
    let mut waiting=DEFERRED.lock().unwrap();
    if matches!(code,71|73|74|80..=91) && !waiting.contains(&code){waiting.push(code);}
}
fn deferred()->Option<usize>{
    let mut waiting=DEFERRED.lock().unwrap();
    (!waiting.is_empty()).then(||waiting.remove(0))
}
// Windows ends the process soon after WM_ENDSESSION returns, and gives a window
// five seconds. Use them to restore the desktop and brightness.
fn settle(mut busy:impl FnMut()->bool,mut turn:impl FnMut(),limit:Duration){
    let start=Instant::now();
    while busy() && start.elapsed()<limit{turn();}
}
fn keep_icon(mut notify:impl FnMut(u32)->bool)->bool{notify(NIM_MODIFY) || notify(NIM_ADD)}
pub fn alert(s:&str){warn(0,s)}
fn warn(h:HWND,s:&str){unsafe{MessageBoxW(h,wide(s).as_ptr(),wide("StretchPilot").as_ptr(),MB_ICONWARNING);}}
fn confirm(h:HWND,s:&str)->bool{unsafe{
    MessageBoxW(h,wide(s).as_ptr(),wide("StretchPilot").as_ptr(),MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2)==IDYES
}}
fn check_update(){
    if CHECKING.swap(true,Ordering::SeqCst){return}
    *AVAILABLE.lock().unwrap()=None;
    *UPDATE.lock().unwrap()="Checking GitHub…".into();
    std::thread::spawn(||{
        let (message,version)=preferences::check_release().unwrap_or_else(|e|(format!("Check failed. {e}"),None));
        *UPDATE.lock().unwrap()=message;
        *AVAILABLE.lock().unwrap()=version;
        CHECKING.store(false,Ordering::SeqCst);
        post(82);
    });
}
fn install(version:String){
    INSTALLING.store(true,Ordering::SeqCst);
    *UPDATE.lock().unwrap()="Downloading and verifying the installer…".into();
    std::thread::spawn(move||{
        match std::panic::catch_unwind(||updater::install(&version)).unwrap_or_else(|_|Err("Installer interrupted".into())){
            Ok(())=>post(88),
            Err(e)=>{
                log(format!("Update stopped. {e}"));
                *UPDATE.lock().unwrap()=format!("Update stopped. {e}");
                INSTALLING.store(false,Ordering::SeqCst);
                post(82);
            }
        }
    });
}
fn installing()->bool{INSTALLING.load(Ordering::SeqCst)}
// The copy in Program Files. Any other one is portable.
fn installed()->bool{
    static HERE:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
    *HERE.get_or_init(||installed_dir().is_ok())
}
fn pending()->bool{!matches!(journal().try_exists(),Ok(false))}
fn busy()->bool{BUSY.load(Ordering::SeqCst)}
fn consume_handoff(flag:&AtomicBool)->bool{
    flag.swap(false,Ordering::SeqCst)
}
// What the retry timer does for approved detection that waits. None: nothing. False: look again later.
fn retry_approved(later:bool,detect:bool,held:bool)->Option<bool>{
    later.then_some(detect && !held)
}
// The status while approved detection waits. Another one belongs to something else and stays.
fn says_waiting(s:&str)->bool{["VALORANT is already open. Detection",WAITING,PAUSED].iter().any(|start|s.starts_with(start))}
fn close_after_work(quit:bool,running:bool,pending:bool,handed:bool)->bool{
    quit && !running && (!pending || handed)
}
fn rates([w,h]:[u32;2],modes:&[Mode])->String{
    let mut hz=modes.iter().filter(|m|m[..2]==[w,h] && m[3]==desktop()[3]).map(|m|m[2]).collect::<Vec<_>>();
    hz.sort_unstable();hz.dedup();
    if hz.is_empty(){return format!("No Windows modes for {w} × {h}.")}
    format!("{w} × {h} at {} Hz",hz.iter().map(u32::to_string).collect::<Vec<_>>().join(", "))
}
fn recent(folder:&std::path::Path)->String{
    use std::io::{Seek,SeekFrom,Read};
    let tail=|name:&str,most:u64|{
        let mut data=Vec::new();
        if let Ok(mut f)=fs::File::open(folder.join(name)){
            let len=f.metadata().map(|m|m.len()).unwrap_or(0);
            let _=f.seek(SeekFrom::Start(len.saturating_sub(most)));
            let _=f.take(most).read_to_end(&mut data);
        }
        data
    };
    // Two hours of play are about 50 KB, mostly measurements.
    const TAIL:u64=200_000;
    let new=tail("alpha3.log",TAIL);
    // Just after the log has moved, the events of the last days are in the older one.
    let mut data=tail("alpha3.old.log",TAIL-new.len() as u64);
    data.extend(new);
    String::from_utf8_lossy(&data).into_owned()
}
fn summary(log:&str)->String{
    let mut lines=vec![format!("StretchPilot {VERSION}"),"Recent event counts".into()];
    for prefix in ["VALORANT detected","Target verified",SKIPPED,"Restored ","RECOVERY PENDING","Stopped:","Interrupted:"]{
        lines.push(format!("{}  {}",prefix.trim(),log.lines().filter(|line|line.contains(prefix)).count()));
    }
    lines.join("\r\n")
}
// The newest 80 events. Without details these are the milestones in plain words. Problems
// and everything the user has to do or know are logged as full sentences already.
const PAUSED:&str="Automatic start paused. ";
const WAITING:&str="Detection waits. Windows does not offer";
fn waiting([w,h,hz,_]:Mode)->String{format!("{WAITING} {w} x {h} at {hz} Hz.")}
fn activity(raw:&str,details:bool,warnings:bool)->String{
    let mut events:Vec<String>=raw.lines().rev().filter_map(|line|{
        let (stamp,event)=line.split_once("  ").unwrap_or(("",line));
        let lower=event.to_ascii_lowercase();
        let problem=["failed","unavailable","pending","mismatch","error","unsupported","interrupted","launch skipped","stopped","unexpected"]
            .iter().any(|pattern|lower.contains(pattern));
        if warnings && !problem{return None}
        if details{return Some(line.into())}
        let text=if problem || [RATE,OTHER_SCREEN,"VALORANT is already open","Windows is not allowing","Desktop restored. Waiting","Automatic start paused",WAITING,UNSAVED,BACK,"App CPU "].iter().any(|start|event.starts_with(start)){event}
            else{[
                ("Ready.","Ready. Press Play in Riot Client."),
                ("VALORANT detected","VALORANT opened."),
                ("Target verified","Game resolution applied."),
                ("Restoring","Restoring the desktop."),
                ("Restored ","Desktop restored."),
                ("Check passed","Profile check passed."),
                ("Stop requested","Stop requested."),
            ].into_iter().find(|(start,_)|event.starts_with(start))?.1};
        Some(format!("{}   {text}",stamp.get(11..19).unwrap_or("")))
    }).take(80).collect();
    if events.is_empty(){return if warnings{"No warnings."}else{"Nothing has happened yet."}.into()}
    events.reverse();events.join("\r\n")
}
// Set when a saved session is of no use but the display is already normal.
static LEFTOVER:Mutex<Option<recovery::Leftover>>=Mutex::new(None);
fn recover()->Result<()>{
    let Some(left)=recovery::manual()? else{return Ok(())};
    *LEFTOVER.lock().unwrap()=Some(left);
    Err("Your display is normal. The saved session is still pending".into())
}
fn set_aside()->Result<()>{
    let left=LEFTOVER.lock().unwrap().take();
    recovery::set_aside(&left.ok_or("Open Recovery and try again")?)
}
fn leftover_question(brightness:Option<u8>)->String{
    format!("StretchPilot could not use the saved display session, but the built-in display passed its checks.\n\n{}\n\nDoes the screen look right? Choose Yes to put the saved session away so that StretchPilot can start again. The file is kept.",
        brightness.map_or("Its original brightness is unknown, so please set it yourself.".into(),
            |b|format!("Your brightness was {b}% before that session. Please set it yourself if it is different.")))
}
fn work(id:usize,p:Settings){
    if BUSY.swap(true,Ordering::SeqCst){return}
    HANDED_OVER.store(false,Ordering::SeqCst);
    UNSEEN.store(true,Ordering::SeqCst);
    let approved=desktop();
    win::reset();
    status(match id{31=>"Checking display…",34=>"Restoring…",36=>"Checking display…",_=>"Starting…"});
    std::thread::spawn(move||{
        let outcome=std::panic::catch_unwind(||{
            select_desktop(approved)?;
            set_event_only(!p.poll);
            p.apply();
            match id{31=>benchmark(),32=>execute(false),33=>execute(true),34=>recover(),36=>set_aside(),_=>Err("Invalid action".into())}
        }).unwrap_or_else(|_|Err("Engine interrupted. Check Recovery.".into()));
        *TROUBLE.lock().unwrap()=match &outcome{Err(e) if e!="Stop requested" && e!=HANDED=>e.clone(),_=>String::new()};
        match outcome{
            Ok(()) if id==31=>(),
            Ok(()) if id==36=>{log("Saved session put away. The display was already normal.");status("Standby. The saved session was put away")}
            Ok(())=>status("Standby. Desktop restored"),
            Err(e) if e=="Stop requested"=>{log("Stop requested");status("Standby. Detection stopped");}
            // Only after Quit. The record stays for the helper, so closing is fine.
            Err(e) if e==HANDED=>{log(&e);HANDED_OVER.store(true,Ordering::SeqCst);}
            Err(e)=>{log(format!("Stopped: {e}"));status(&short(&e));post(85);}
        }
        BUSY.store(false,Ordering::SeqCst);
        post(83);
        if id==34{post(86);}
    });
}

#[path="skin.rs"]
mod skin;
static SLIDER_PROC:AtomicIsize=AtomicIsize::new(0);
// Whether the user last moved through the window with the keyboard. Only then the
// control in use gets an outline. Windows also shows its own to mouse users.
static KEYS:AtomicBool=AtomicBool::new(false);
fn by_keyboard(message:u32,key:usize)->Option<bool>{
    match message{
        WM_KEYDOWN if matches!(key,9|37..=40)=>Some(true),
        WM_LBUTTONDOWN|WM_RBUTTONDOWN|WM_MBUTTONDOWN=>Some(false),
        _=>None
    }
}
// The resolution menu is open. Windows draws owner-drawn menus with hard corners.
static LIST:AtomicBool=AtomicBool::new(false);
unsafe fn dwm(window:HWND,attribute:u32,value:i32){
    #[link(name="dwmapi")]
    extern "system" {fn DwmSetWindowAttribute(hwnd:isize,attribute:u32,value:*const i32,size:u32)->i32;}
    DwmSetWindowAttribute(window,attribute,&value,4);
}
unsafe extern "system" fn slider(h:HWND,msg:u32,w:usize,l:isize)->isize{
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetCapture,ReleaseCapture,GetCapture};
    match msg{
        WM_LBUTTONDOWN|WM_MOUSEMOVE|WM_LBUTTONUP if msg!=WM_MOUSEMOVE || GetCapture()==h=>{
            if msg==WM_LBUTTONDOWN{SetFocus(h);SetCapture(h);}
            let mut r=zeroed();GetClientRect(h,&mut r);
            let pad=r.right*9/351;
            let x=((l as i16) as i32-pad).clamp(0,(r.right-2*pad).max(1));
            post(210+(x*90/(r.right-2*pad).max(1)) as usize);
            if msg==WM_LBUTTONUP{ReleaseCapture();}
            return 0
        }
        WM_GETDLGCODE=>return 1,
        WM_KEYDOWN if matches!(w,37..=40)=>{post(if matches!(w,37|40){22}else{23});return 0}
        _=>()
    }
    CallWindowProcW(std::mem::transmute::<isize,WNDPROC>(SLIDER_PROC.load(Ordering::Relaxed)),h,msg,w,l)
}
// Where the keyboard goes when the control in use is hidden or disabled. Start and Stop
// replace each other. Otherwise the page itself, which is always available.
fn refuge(lost:i32,page:usize,usable:impl Fn(i32)->bool)->i32{
    let twin=match lost{33=>35,35=>33,_=>0};
    if twin!=0 && usable(twin){twin}else{10+page as i32}
}
unsafe fn usable(control:HWND)->bool{
    control!=0 && GetWindowLongW(control,GWL_STYLE) as u32 & WS_VISIBLE!=0 && IsWindowEnabled(control)!=0
}
// The control that had the keyboard before another window came to the front.
static LAST:AtomicIsize=AtomicIsize::new(0);
unsafe extern "system" fn proc(h:HWND,msg:u32,w:usize,l:isize)->isize{
    match msg{
        WM_PAINT if h!=HOST.load(Ordering::Relaxed)=>{skin::paint(h);return 0}
        WM_ERASEBKGND if h!=HOST.load(Ordering::Relaxed)=>return 1,
        // The menu is on screen. Windows 10 ignores the rounding.
        WM_ENTERIDLE if w==2 && l!=0 && LIST.load(Ordering::Relaxed)=>{dwm(l,33,2);skin::frame(l);}
        WM_MEASUREITEM if l!=0=>{skin::measure(&mut *(l as *mut MEASUREITEMSTRUCT));return 1}
        WM_DRAWITEM if l!=0=>{skin::draw(&*(l as *const DRAWITEMSTRUCT));return 1}
        WM_CTLCOLORSTATIC|WM_CTLCOLOREDIT=>{
            let dc=w as isize;
            let color=match GetDlgCtrlID(l){901|902=>extras::label(),_=>WHITE};
            SetTextColor(dc,color);SetBkColor(dc,BG);
            return GetClassLongPtrW(h,GCLP_HBRBACKGROUND) as isize
        }
        // Windows clears a button before it is drawn. The default is light grey,
        // which shows as a white flash on this background.
        WM_CTLCOLORBTN=>{
            SetDCBrushColor(w as isize,skin::base(GetDlgCtrlID(l) as u32));
            return GetStockObject(DC_BRUSH)
        }
        WM_SETCURSOR if GetDlgCtrlID(w as isize)==75=>{SetCursor(LoadCursorW(0,IDC_HAND));return 1}
        // Windows reports Enter like this, because no button here is the default one.
        WM_COMMAND if w==1 && l==0=>{
            let focus=GetFocus();
            if IsChild(h,focus)!=0 && GetDlgCtrlID(focus)<900{post(GetDlgCtrlID(focus) as usize);}
        }
        WM_COMMAND if w>>16==0=>post(w&65535),
        // Only dialogs give the keyboard back to the control that had it.
        WM_ACTIVATE if h!=HOST.load(Ordering::Relaxed)=>{
            if w&65535==0{LAST.store(GetFocus(),Ordering::Relaxed);return 0}
            let last=LAST.load(Ordering::Relaxed);
            SetFocus(if IsChild(h,last)!=0 && usable(last){last}else{h});
            // The recovery helper can have finished meanwhile.
            post(91);
        }
        WM_CLOSE=>post(70),
        WM_SIZE if w==1=>post(76),
        WM_SYSCOLORCHANGE|WM_THEMECHANGED if h==HOST.load(Ordering::Relaxed)=>post(89),
        WM_DISPLAYCHANGE if h==HOST.load(Ordering::Relaxed)=>post(87),
        WM_TIMER=>{KillTimer(h,w);post(if w==2{91}else{90});}
        WM_QUERYENDSESSION=>{win::stop();return 1}
        WM_ENDSESSION=>if w!=0{
            win::leave(win::SIGN_OUT);
            settle(busy,||{
                // Answer messages sent by the display change while waiting.
                let mut msg:MSG=zeroed();
                PeekMessageW(&mut msg,0,0,0,PM_NOREMOVE);
                pause(25);
            },Duration::from_millis(4500));
        }
        ACTION=>defer(w),
        TRAY=>match l as u32{
            WM_LBUTTONUP=>post(71),
            WM_RBUTTONUP|WM_CONTEXTMENU=>post(72),
            // The only notice is about an update, so a click on it opens About.
            NIN_BALLOONUSERCLICK=>{post(15);post(71);}
            _=>()
        },
        _ if msg==SHELL.load(Ordering::Relaxed) && msg!=0=>post(73),
        _=>return DefWindowProcW(h,msg,w,l)
    }
    0
}

struct App{
    host:HWND,window:HWND,instance:HINSTANCE,icon:HICON,logo:HICON,scale:f64,
    fonts:[HFONT;6],p:Settings,page:usize,controls:Vec<HWND>,
    tray:bool,quit:bool,smoke:bool,saved:startup::Loaded,modes:Vec<Mode>,fresh:bool,
    warnings:bool,
    // Approved detection that waits for the display it was approved for.
    later:bool,
    // Why this desktop cannot be used.
    unusable:Option<&'static str>,
    // A record was there when somebody last looked. The window can be closed meanwhile.
    pended:bool,
}
impl App{
    fn px(&self,v:i32)->i32{(v as f64*self.scale).round() as i32}
    unsafe fn notify(&self,op:u32)->bool{self.tell(op,"")}
    unsafe fn tell(&self,op:u32,notice:&str)->bool{
        let mut data:NOTIFYICONDATAW=zeroed();
        data.cbSize=size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd=self.host;data.uID=1;data.uCallbackMessage=TRAY;
        data.hIcon=self.icon;data.uFlags=NIF_ICON|NIF_MESSAGE|NIF_TIP;
        let tip=wide(&format!("StretchPilot  •  {}",STATUS.lock().unwrap()));
        let len=tip.len().min(126);
        data.szTip[..len].copy_from_slice(&tip[..len]);
        if !notice.is_empty(){
            data.uFlags|=NIF_INFO;data.dwInfoFlags=NIIF_INFO;
            for (field,text) in [(&mut data.szInfoTitle[..],"StretchPilot update"),(&mut data.szInfo[..],notice)]{
                let text=wide(text);
                let len=text.len().min(field.len()-1);
                field[..len].copy_from_slice(&text[..len]);
            }
        }
        Shell_NotifyIconW(op,&data)!=0
    }
    unsafe fn open(&mut self){
        if self.window==0{
            let style=WS_CAPTION|WS_SYSMENU|WS_MINIMIZEBOX|WS_CLIPCHILDREN;
            let mut bounds=RECT{left:0,top:0,right:self.px(1000),bottom:self.px(644)};
            AdjustWindowRectEx(&mut bounds,style,0,WS_EX_COMPOSITED);
            let (width,height)=(bounds.right-bounds.left,bounds.bottom-bounds.top);
            let x=(GetSystemMetrics(SM_CXSCREEN)-width).max(0)/2;
            let y=(GetSystemMetrics(SM_CYSCREEN)-height-40).max(0)/2;
            self.window=CreateWindowExW(WS_EX_COMPOSITED,wide("StretchPilotAlpha3").as_ptr(),wide(&format!("StretchPilot {LABEL} for VALORANT")).as_ptr(),
                style,x,y,width,height,0,0,self.instance,null());
            if self.window==0{return}
            dwm(self.window,20,1);
            for (i,size) in [15,16,27,12,19,12].iter().enumerate(){
                self.fonts[i]=CreateFontW(-self.px(*size),0,0,0,if i==0 || i==3{400}else if i==2 || i==4{700}else{600},0,0,0,1,0,0,5,0,wide("Segoe UI").as_ptr());
            }
            self.build();
            self.render();
        }
        ShowWindow(self.window,SW_RESTORE);
        SetForegroundWindow(self.window);
    }
    fn offered(&self)->bool{preferences::fits(self.p.mode()) && self.modes.contains(&self.p.mode())}
    fn refresh_modes(&mut self){
        if self.fresh || busy() || pending(){return}
        if self.smoke{
            self.modes=preferences::PRESETS.map(|p|p.0).to_vec();
        }else{
            // Before the new desktop is selected, because that alone can change the answer.
            let before=self.resting();
            let now=win::current();
            let reason=unusable(win::other_screen(),&now);
            // Modes of another screen say nothing about this one.
            let fine=reason.is_none() && now.as_ref().is_ok_and(|&m|select_desktop(m).is_ok());
            self.adopt(before,reason,if fine{win::modes()}else{vec![]});
            // Without an answer, ask again the next time.
            if now.is_err(){return}
        }
        self.fresh=true;
    }
    // A status that only says what to do next follows the display. Any other one stays.
    fn adopt(&mut self,before:&str,reason:Option<&'static str>,modes:Vec<Mode>){
        (self.unusable,self.modes)=(reason,modes);
        let now=self.resting();
        if now!=before && *STATUS.lock().unwrap()==before{status(now);}
    }
    // The status while nothing runs: what to do next.
    fn resting(&self)->&'static str{
        if let Some(reason)=self.unusable{reason}
        else if self.p.disable_stretch{"Laptop stretch is off. Turn it on in Settings."}
        else if !self.offered(){"Choose an available resolution first."}
        else{STANDBY}
    }
    unsafe fn hide(&mut self){
        if self.window==0{return}
        if !self.tray && !self.smoke{ShowWindow(self.window,SW_RESTORE);warn(self.window,"Tray unavailable. Use Quit to close.");return}
        DestroyWindow(self.window);
        self.window=0;self.controls.clear();skin::SCENE.set(None);
        for f in self.fonts{DeleteObject(f);}
    }
    unsafe fn add(&mut self,id:i32,text:&str,x:i32,y:i32,w:i32,h:i32){
        let (class,style)=if id==900{("EDIT",ES_MULTILINE as u32|ES_READONLY as u32|ES_AUTOVSCROLL as u32|WS_VSCROLL|WS_TABSTOP)}
            else if id==901 || id==902{("EDIT",ES_AUTOHSCROLL as u32|WS_TABSTOP)}
            else{("BUTTON",BS_OWNERDRAW as u32|WS_TABSTOP)};
        let c=CreateWindowExW(0,wide(class).as_ptr(),wide(text).as_ptr(),WS_CHILD|style,
            self.px(x),self.px(y),self.px(w),self.px(h),self.window,id as isize,self.instance,null());
        SendMessageW(c,WM_SETFONT,self.fonts[0] as usize,0);
        if id==901 || id==902{SendMessageW(c,EM_SETLIMITTEXT,20,0);}
        // Only for its scroll bar, which would be white.
        if id==900{SetWindowTheme(c,wide("DarkMode_Explorer").as_ptr(),null());}
        if id==21{
            let old=SetWindowLongPtrW(c,GWLP_WNDPROC,slider as *const () as isize);
            SLIDER_PROC.store(old,Ordering::Relaxed);
        }
        self.controls.push(c);
    }
    unsafe fn build(&mut self){
        for (i,title) in skin::NAV.iter().enumerate(){self.add(10+i as i32,title,14,105+i as i32*50,156,42);}
        // Tab follows this order: the pages, the page itself, the bar below it, then the rest.
        self.add(29,"Check Hz",375,169,102,32);
        for (i,ratio) in skin::BUTTONS.iter().enumerate(){
            self.add(24+i as i32,ratio,514+i as i32*117,166,108,38);
        }
        self.add(20,"Resolution",514,216,459,43);
        self.add(28,"Set brightness",514,304,210,34);
        self.add(22,"−",514,344,42,36);
        self.add(21,"Brightness",568,344,351,36);
        self.add(23,"+",931,344,42,36);
        self.add(40,"Save profile",514,468,146,41);
        self.add(32,"Preview 10 seconds",672,468,198,41);
        self.add(30,"+ Mode",882,468,91,41);
        self.add(900,"",215,116,758,349);
        self.add(60,"Copy event counts",215,483,181,40);
        self.add(61,"Refresh",408,483,118,40);
        self.add(65,"Detailed",538,483,125,40);
        self.add(66,"Warnings",675,483,132,40);
        self.add(67,"Measure 30 s",819,483,154,40);
        self.add(34,"Recover saved session",239,227,235,40);
        self.add(901,"1740x1200",228,397,144,28);
        self.add(37,"Check Hz",399,389,101,40);
        self.add(38,"Use mode",510,389,105,40);
        self.add(39,"Add to AMD",625,389,140,40);
        self.add(47,"Undo last addition",775,389,195,40);
        for (i,title) in ["Start StretchPilot at sign-in","Start detection when the app opens","Hide in the tray at sign-in","Check GitHub for updates at launch","Enable VALORANT laptop stretch","Event-only detection"].iter().enumerate(){
            self.add(41+i as i32,title,215+i as i32%2*386,109+i as i32/2*52,372,43);
        }
        self.add(48,"Minimize to tray",215,265,372,43);
        self.add(51,"Use Windows accent",601,265,372,43);
        self.add(52,"Choose colour",215,337,175,42);
        self.add(902,&extras::hex(),421,346,102,27);
        self.add(53,"Use hex",552,337,123,42);
        self.add(50,"Apply settings",215,479,177,41);
        self.add(62,"Check for updates",239,266,200,40);
        self.add(63,"Open releases",453,266,166,40);
        self.add(64,"Install update",633,266,166,40);
        self.add(31,"Check profile",544,574,131,47);
        self.add(35,"Stop and restore",685,574,158,47);
        self.add(33,"▶   Start",853,574,121,47);
        self.add(75,"Abid Qayyum",14,508,156,34);
        self.add(70,"Hide in tray",18,551,148,38);
        self.add(74,"Quit",18,593,148,35);
    }
    fn recent(&self)->String{recent(&root())}
    unsafe fn refresh_log(&self){
        let edit=GetDlgItem(self.window,900);
        if edit==0{return}
        let text=activity(&self.recent(),extras::details(),self.warnings);
        SetWindowTextW(edit,wide(&text).as_ptr());
        SendMessageW(edit,0xb1,usize::MAX,-1);
        SendMessageW(edit,WM_VSCROLL,7,0);
    }
    unsafe fn render(&mut self){
        if self.window==0{return}
        let running=busy();
        let pending=pending();
        self.pended|=pending;
        // Another process can finish the recovery, so look again while it is pending and visible.
        if pending && !running && IsIconic(self.window)==0{SetTimer(self.host,2,1000,None);}else{KillTimer(self.host,2);}
        let focus=GetFocus();
        // A disabled monitor entry can change the list, so read it only on the normal desktop.
        self.refresh_modes();
        let old=skin::SCENE.replace(Some(skin::Scene{page:self.page,fonts:self.fonts,scale:self.scale,prefs:self.p,icon:self.logo,active:running,pending,offered:self.offered(),unusable:self.unusable}));
        let previous=old.map(|s|s.page);
        self.resolution_text();
        self.speak();
        for &c in &self.controls{
            let id=GetDlgCtrlID(c);
            let visible=match id{
                20..=30|32|40=>self.page==0,
                60|61|65..=67|900=>self.page==2,
                34|37..=39|47|901=>self.page==3,
                41..=46|48|50..=53|902=>self.page==4,
                62..=64=>self.page==5,
                _=>true
            };
            let shown=GetWindowLongW(c,GWL_STYLE) as u32 & WS_VISIBLE!=0;
            if visible!=shown{ShowWindow(c,if visible{SW_SHOWNA}else{SW_HIDE});}
            if !visible{continue}
            if id==66{SetWindowTextW(c,wide(if self.warnings{"All events"}else{"Warnings"}).as_ptr());}
            if id==65{SetWindowTextW(c,wide(if extras::details(){"Simple"}else{"Detailed"}).as_ptr());}
            self.enable(c,running,pending);
            if !(10..16).contains(&id) || previous==Some((id-10) as usize) || self.page==(id-10) as usize{
                InvalidateRect(c,null(),0);
            }
        }
        if self.controls.contains(&focus) && !usable(focus){
            let next=refuge(GetDlgCtrlID(focus),self.page,|id|usable(GetDlgItem(self.window,id)));
            SetFocus(GetDlgItem(self.window,next));
        }
        if self.page==2 && previous!=Some(2){self.refresh_log();}
        InvalidateRect(self.window,null(),0);
    }
    unsafe fn enable(&self,control:HWND,running:bool,pending:bool){
        let id=GetDlgCtrlID(control);
        let idle=!running && !pending && !installing();
        let enabled=match id{
            35=>running,
            34=>!running && !installing() && pending,
            21..=23=>idle && !self.p.keep_brightness,
            24..=27=>idle && preferences::stretch(skin::BUTTONS[(id-24) as usize],&self.modes).is_some(),
            31..=33|40=>idle && self.offered() && !self.p.disable_stretch,
            20=>idle && self.unusable.is_none(),
            20..=33|37..=50|901=>idle,
            62=>!installing() && !CHECKING.load(Ordering::SeqCst),
            64=>idle && !CHECKING.load(Ordering::SeqCst) && AVAILABLE.lock().unwrap().is_some(),
            67=>!extras::measuring(),
            _=>true
        };
        if (IsWindowEnabled(control)!=0)!=enabled{EnableWindow(control,enabled as i32);}
    }
    // Dragging the slider arrives here many times a second. Repaint only what a
    // profile change can affect, because a full render redraws every button.
    unsafe fn adjust(&mut self){
        if self.window==0{return}
        let Some(mut scene)=skin::SCENE.get() else{return self.render()};
        let old=std::mem::replace(&mut scene.prefs,self.p);
        scene.offered=self.offered();
        skin::SCENE.set(Some(scene));
        if old.mode()!=self.p.mode(){self.resolution_text();}
        self.speak();
        // A control that Windows enables or disables is redrawn by Windows.
        for id in [21,22,23,31,32,33,40]{
            let control=GetDlgItem(self.window,id);
            if control!=0{self.enable(control,scene.active,scene.pending);}
        }
        let (controls,areas)=skin::affected(old,self.p);
        for id in controls{
            let control=GetDlgItem(self.window,id);
            if control!=0{InvalidateRect(control,null(),0);}
        }
        // They are all on the Display page.
        if self.page==0{self.repaint(&areas);}
    }
    unsafe fn resolution_text(&self){
        let m=self.p.mode();
        SetWindowTextW(GetDlgItem(self.window,20),wide(&format!("{}{} × {}",skin::SIZE,m[0],m[1])).as_ptr());
    }
    // Screen readers read the text of a button, so switches and the slider carry their state in it.
    unsafe fn speak(&self){
        for &control in &self.controls{
            let Some(state)=skin::spoken(GetDlgCtrlID(control) as u32,self.p) else{continue};
            let mut text=[0u16;96];
            let len=GetWindowTextW(control,text.as_mut_ptr(),text.len() as i32);
            let old=String::from_utf16_lossy(&text[..len as usize]);
            let new=format!("{}{state}",skin::drawn(&old));
            if new!=old{SetWindowTextW(control,wide(&new).as_ptr());}
        }
    }
    // The card is only on the Display page, the line at the bottom on every page.
    unsafe fn repaint_status(&self){self.repaint(&skin::STATUS_AREAS[(self.page!=0) as usize..])}
    unsafe fn repaint(&self,areas:&[[i32;4]]){
        for [x,y,w,h] in areas{
            let r=RECT{left:self.px(*x),top:self.px(*y),right:self.px(x+w),bottom:self.px(y+h)};
            InvalidateRect(self.window,&r,0);
        }
    }
    // Controls waiting to be redrawn, for the interface test.
    unsafe fn waiting(&self)->Vec<i32>{
        self.controls.iter().filter(|&&c|IsWindowVisible(c)!=0 && GetUpdateRect(c,std::ptr::null_mut(),0)!=0)
            .map(|&c|GetDlgCtrlID(c)).collect()
    }
    unsafe fn resolutions(&mut self){
        self.refresh_modes();
        // The rows have to outlive the menu, which only keeps their addresses.
        let rows=skin::rows(self.p,&self.modes);
        let menu=CreatePopupMenu();
        let back=CreateSolidBrush(skin::CARD);
        let mut info:MENUINFO=zeroed();
        (info.cbSize,info.fMask,info.hbrBack)=(size_of::<MENUINFO>() as u32,MIM_BACKGROUND,back);
        SetMenuInfo(menu,&info);
        let m=self.p.mode();
        for (i,row) in rows.iter().enumerate(){
            let (flags,id)=match row.choice{
                Some(size) if size[..]==m[..2]=>(MF_CHECKED,i+1),
                Some(_)=>(MF_STRING,i+1),
                None=>(MF_DISABLED,0),
            };
            AppendMenuW(menu,MF_OWNERDRAW|flags,id,row as *const skin::Row as *const u16);
        }
        let mut rect=zeroed();
        GetWindowRect(GetDlgItem(self.window,20),&mut rect);
        LIST.store(true,Ordering::Relaxed);
        let selected=TrackPopupMenu(menu,TPM_RETURNCMD|TPM_NOANIMATION,rect.left,rect.bottom,0,self.window,null());
        LIST.store(false,Ordering::Relaxed);
        DestroyMenu(menu);
        DeleteObject(back);
        if let Some(size)=(selected as usize).checked_sub(1).and_then(|i|rows[i].choice){post(size_code(size));}
    }
    unsafe fn menu(&self){
        let m=CreatePopupMenu();
        for (id,title) in [(71,"Open StretchPilot"),(33,"Start detection"),(35,"Stop and restore"),(74,"Quit")]{
            let disabled=(id==33 && (busy() || installing() || pending() || self.p.disable_stretch || !self.offered())) || (id==35 && !busy());
            AppendMenuW(m,if disabled{MF_GRAYED}else{MF_STRING},id,wide(title).as_ptr());
        }
        let mut pt=zeroed();GetCursorPos(&mut pt);
        SetForegroundWindow(self.host);
        let selected=TrackPopupMenu(m,TPM_RETURNCMD|TPM_RIGHTBUTTON,pt.x,pt.y,0,self.host,null());
        DestroyMenu(m);
        if selected!=0{post(selected as usize)}
    }
    unsafe fn editor_size(&self)->Result<[u32;2]>{
        let mut text=[0u16;24];
        let len=GetWindowTextW(GetDlgItem(self.window,901),text.as_mut_ptr(),text.len() as i32);
        preferences::dimensions(&String::from_utf16_lossy(&text[..len as usize])).ok_or("Enter width × height, such as 1740 × 1200.".into())
    }
    unsafe fn editor(&mut self,id:usize)->Result<()>{
        self.fresh=false;
        self.refresh_modes();
        // The list is empty then, and "No Windows modes" would be misleading.
        if let Some(reason)=self.unusable.filter(|_|matches!(id,29|37|38)){return Err(reason.into())}
        let [w,h,..]=self.p.mode();
        if id==30{
            self.page=3;
            SetWindowTextW(GetDlgItem(self.window,901),wide(&format!("{w}x{h}")).as_ptr());
            return Ok(())
        }
        let size=match id{29=>Some([w,h]),47=>None,_=>Some(self.editor_size()?)};
        match id{
            29|37=>status(&rates(size.unwrap(),&self.modes)),
            38=>{
                let size=size.unwrap();
                let m=preferences::at_desktop(size);
                guard(preferences::fits(m) && self.modes.contains(&m),"Windows does not offer this at your desktop size and refresh rate. Check Hz shows what it offers.")?;
                self.p.choose(size);self.page=0;
                status("Profile changed. Check before starting.");
            }
            39|47=>{
                // This can take some seconds. The question shows an arrow in between.
                let wait=||SetCursor(LoadCursorW(0,IDC_WAIT));
                wait();
                let done=amd::edit(size,|question|{let yes=confirm(self.window,question);wait();yes});
                SetCursor(LoadCursorW(0,IDC_ARROW));
                if done?{
                    status(if id==39{"AMD list saved. Restart Windows, then check Hz."}else{"Addition undone. Restart Windows."});
                }
            }
            _=>unreachable!(),
        }
        Ok(())
    }
    unsafe fn save(&mut self,id:usize)->Result<()>{
        let mut next=self.p;
        if next.detect || id==40{
            guard(!next.disable_stretch,"Turn on laptop stretch in Settings first.")?;
            guard(self.offered(),self.unusable.unwrap_or("Choose an available resolution before saving."))?;
            guard(!win::game()?.0,"Close VALORANT before saving a profile")?;
            Display::healthy()?;
            win::change(next.mode(),None)?;
        }
        next.approval=if next.detect{Some(startup::approval(next)?)}else{None};
        if startup::save(next,id==50,self.saved,|question|confirm(self.window,question))?{
            self.p=next;
            self.later=false;
            self.saved=startup::Loaded::Saved(next);
            status("Profile and settings saved");
        }
        Ok(())
    }
    // Never in the way of Start.
    unsafe fn remember(&mut self){
        let disk=startup::load();
        if matches!(disk,startup::Loaded::Saved(old) if old.mode()==self.p.mode() && old.brightness==self.p.brightness && old.keep_brightness==self.p.keep_brightness){return}
        match keepable(disk,self.saved,self.p){
            Some(next)=>match next.save(){
                Ok(())=>{self.saved=startup::Loaded::Saved(next);log("Profile saved.")}
                Err(e)=>log(format!("{UNSAVED}{e}")),
            },
            None=>log(format!("{UNSAVED}It is used until you close StretchPilot. Press Save profile to keep it.")),
        }
    }
    // Approved detection starts without a click. Windows may not offer the resolution at the refresh
    // rate of the battery, and beside another screen nothing can be checked. Then it waits for the display to change.
    unsafe fn start_approved(&mut self,again:bool){
        let (later,show,reason)=if win::game().is_ok_and(|g|g.0){
            // The display can be in a mode of that game, so judge it after the game has closed.
            SetTimer(self.host,1,5000,None);
            (true,false,"VALORANT is already open. Detection starts after it closes.".into())
        }else{match startup::approved(self.p){
            Ok(true) if self.offered()=>{
                self.later=false;
                work(33,self.p);
                return self.render()
            }
            Ok(true)=>(true,false,waiting(self.p.mode())),
            Ok(false)=>(false,true,"Automatic start paused. The display, driver, profile or app changed. Apply Settings again.".into()),
            Err(e)=>{
                // Another screen is announced when it goes. Unlocking the PC or a busy Windows service is not.
                if !win::other_screen(){SetTimer(self.host,1,30000,None);}
                (true,true,format!("{PAUSED}{e}."))
            }
        }};
        let show=show && !(again && later);
        // Still waiting, but perhaps for another reason than the one on screen.
        if again && later && {let now=STATUS.lock().unwrap();!says_waiting(&now) || *now==reason}{return}
        self.later=later;
        log(&reason);status(&reason);
        if show{self.open();}
    }
    unsafe fn action(&mut self,id:usize)->bool{
        // Quit stays possible. Until the setup runs nothing is changed, and then it waits for this process.
        if installing() && !matches!(id,10..=15|70..=74|80..=91){return true}
        if busy() && matches!(id,20..=34|37..=50|64|210..=300|SIZES..){return true}
        if matches!(id,20..=33|37..=50|64|210..=300|SIZES..) && pending(){
            self.page=3;self.open();self.render();return true
        }
        if matches!(id,22..=27|210..=300|SIZES..){
            if (210..=300).contains(&id) && self.p.brightness==(id-200) as u8{return true}
            const CHANGED:&str="Profile changed. Check before starting.";
            let mut status=STATUS.lock().unwrap();
            if *status!=CHANGED{
                *status=CHANGED.into();
                self.repaint_status();
            }
        }
        match id{
            10..=15=>{if self.page==id-10{return true}self.page=id-10;}
            20=>{self.resolutions();return true}
            21=>return true,
            24..=27|(SIZES..)=>{
                let Some(size)=(if id<SIZES{preferences::stretch(skin::BUTTONS[id-24],&self.modes)}else{Some(size_of_code(id))}) else{return true};
                let m=preferences::at_desktop(size);
                if !preferences::fits(m) || !self.modes.contains(&m){return true}
                self.p.choose(size);
            }
            28=>self.p.keep_brightness=!self.p.keep_brightness,
            29|30|37..=39|47=>if let Err(e)=self.editor(id){warn(self.window,&e)},
            210..=300=>self.p.brightness=(id-200) as u8,
            22=>self.p.brightness=self.p.brightness.saturating_sub(10).max(10),
            23=>self.p.brightness=(self.p.brightness+10).min(100),
            31..=33=>{
                if self.p.disable_stretch || !self.offered(){status(self.resting());self.open();}
                else if id!=32 || confirm(self.window,&format!("Preview {} The built-in monitor entry will be disabled for ten seconds. Continue?",self.p.summary())){
                    if id==33{self.later=false;self.remember();}
                    work(id,self.p)
                }
            }
            34=>if !journal().exists(){status("No recovery pending")}else if confirm(self.window,"Restore the saved monitor, desktop and brightness?"){work(id,self.p)},
            35=>if busy(){progress("Stopping…");win::stop()},
            40|50=>if let Err(e)=self.save(id){status("Settings could not be saved");warn(self.window,&e);},
            41=>self.p.login=!self.p.login,
            42=>self.p.detect=!self.p.detect,
            43=>self.p.hidden=!self.p.hidden,
            44=>self.p.updates=!self.p.updates,
            45=>{self.p.disable_stretch=!self.p.disable_stretch;if self.p.disable_stretch{self.p.detect=false;}}
            46=>self.p.poll=!self.p.poll,
            48=>self.p.taskbar=!self.p.taskbar,
            51..=53|89=>{
                let result=match id{
                    51=>extras::use_system(!extras::system()),
                    52=>extras::choose(self.window),
                    53=>{
                        let mut buf=[0u16;24];
                        let n=GetWindowTextW(GetDlgItem(self.window,902),buf.as_mut_ptr(),buf.len() as i32);
                        extras::set_hex(&String::from_utf16_lossy(&buf[..n as usize]))
                    }
                    _=>{extras::refresh();Ok(())}
                };
                if let Err(e)=result{warn(self.window,&e);return true}
                if self.window!=0{
                    SetWindowTextW(GetDlgItem(self.window,902),wide(&extras::hex()).as_ptr());
                    for &c in &self.controls{InvalidateRect(c,null(),0);}
                }
            }
            60=>{
                let edit=GetDlgItem(self.window,900);
                if SetWindowTextW(edit,wide(&summary(&self.recent())).as_ptr())==0{return true}
                SendMessageW(edit,0xb1,0,-1);SendMessageW(edit,WM_COPY,0,0);
                self.refresh_log();
                return true
            }
            61=>{self.refresh_log();return true}
            65|66=>{
                if id==66{self.warnings=!self.warnings}
                else if let Err(e)=extras::set_details(!extras::details()){warn(self.window,&e);}
                self.refresh_log();
            }
            67=>{
                match extras::measure(|result|{log(&result);if !busy(){progress(&result)}post(84);}){
                    Err(e)=>warn(self.window,&e),
                    Ok(())=>if !busy(){progress("Measuring app usage for 30 seconds…")},
                }
            }
            62=>check_update(),
            64=>{
                let offer=AVAILABLE.lock().unwrap().clone();
                if let Some(version)=offer.filter(|_|!CHECKING.load(Ordering::SeqCst)){
                    // Everything is checked again after the download.
                    if let Err(e)=updater::ready(){warn(self.window,&e)}
                    else if confirm(self.window,&format!("Install {version}? StretchPilot downloads it from GitHub and compares it with the checksum of that release. Then it closes, installs the new version and opens again. The setup is not signed. Keep VALORANT closed meanwhile.")){
                        install(version);
                    }
                }
            }
            63=>{ShellExecuteW(self.window,wide("open").as_ptr(),wide("https://github.com/AbidQayyumBaharuddin/StretchPilot/releases").as_ptr(),null(),null(),SW_SHOWNORMAL);return true}
            75=>{ShellExecuteW(self.window,wide("open").as_ptr(),wide("https://github.com/AbidQayyumBaharuddin/StretchPilot").as_ptr(),null(),null(),SW_SHOWNORMAL);return true}
            70=>{self.hide();return true}
            76=>{if !self.p.taskbar{self.hide();}return true}
            71=>{self.open();return true}
            72=>{self.menu();return true}
            73=>{
                // Explorer also announces the taskbar when display scaling changes,
                // with the icon still there. Never open over a running game.
                self.tray=keep_icon(|op|self.notify(op));
                if !self.tray && !win::ACTIVE.load(Ordering::SeqCst){self.open();}
                return true
            }
            74=>{
                if busy(){self.quit=true;win::leave(win::QUIT);progress("Restoring before exit…");}
                // It has just ended. What it left behind decides, as if Quit had come a moment earlier.
                else if UNSEEN.load(Ordering::SeqCst){self.quit=true;post(83);}
                else{return false}
            }
            80=>{
                self.tray=keep_icon(|op|self.notify(op));
                if self.page==2 && self.window!=0{self.refresh_log();}
                if self.window!=0{self.repaint_status();}
                return true
            }
            81=>{if self.page==2 && self.window!=0{self.refresh_log()}return true}
            82=>{
                let offer=AVAILABLE.lock().unwrap().clone();
                if let Some(version)=offer.filter(|_|self.window==0 && !installing()){
                    self.tell(NIM_MODIFY,&format!("{version} is available. Open About to review it."));
                }
                if self.page!=5{return true}
            }
            84=>{if self.page!=2{return true}}
            83=>{
                // A queued completion may arrive after another worker has started.
                if busy(){return true}
                UNSEEN.store(false,Ordering::SeqCst);
                self.pended=pending();
                self.fresh=false;
                self.refresh_modes();
                if close_after_work(self.quit,busy(),pending(),consume_handoff(&HANDED_OVER)){return false}
                self.quit=false;
                if journal().exists(){self.page=3;self.open();}
            }
            85=>{self.open();}
            87=>{
                self.fresh=false;
                // Changes often come in groups, so look again when the display has settled.
                if self.later{SetTimer(self.host,1,2000,None);}
                if busy(){return true}
                self.refresh_modes();
            }
            90=>{
                // After Quit, one of the first two is true until the app closes or stays for a recovery.
                let held=busy() || UNSEEN.load(Ordering::SeqCst) || installing() || pending();
                match retry_approved(self.later,self.p.detect,held){
                    None=>return true,
                    Some(false)=>{SetTimer(self.host,1,5000,None);return true}
                    Some(true)=>(),
                }
                self.fresh=false;
                self.refresh_modes();
                self.start_approved(true);
            }
            88=>if installing(){return false},
            91=>{
                if busy() || UNSEEN.load(Ordering::SeqCst){return true}
                let now=pending();
                if self.pended && !now{
                    TROUBLE.lock().unwrap().clear();
                    self.fresh=false;
                    status("Standby. Recovery is no longer pending");
                }
                self.pended=now;
                let Some(shown)=skin::SCENE.get() else{return true};
                if shown.pending==now{
                    // Keeps looking while it is pending.
                    if now && IsIconic(self.window)==0{SetTimer(self.host,2,1000,None);}
                    return true
                }
            }
            86=>{
                // Released before the question, which runs its own message loop.
                let found=LEFTOVER.lock().unwrap().as_ref().map(|left|left.brightness);
                if let Some(brightness)=found{
                    if confirm(self.window,&leftover_question(brightness)){work(36,self.p)}
                    else{LEFTOVER.lock().unwrap().take();}
                }
                return true
            }
            _=>return true
        }
        if matches!(id,22..=28|41..=46|48|210..=300|SIZES..){self.adjust();}else{self.render();}
        true
    }
}
// Opening the app by hand always shows the window. Only the start at sign-in can be quiet.
fn shown(at_login:bool,hidden:bool,tray:bool)->bool{!at_login || !hidden || !tray}
// What a manual Start saves, as 1.3.0 did: the profile and nothing else. Saved automatic detection
// was approved for one profile, and without a settings file the sign-in choice is not known yet.
// Then only Save profile may save, which asks.
fn keepable(disk:startup::Loaded,opened:startup::Loaded,p:Settings)->Option<Settings>{
    match disk{
        startup::Loaded::Saved(old) if disk==opened && !old.detect=>
            Some(Settings{preset:p.preset,custom:p.custom,brightness:p.brightness,keep_brightness:p.keep_brightness,..old}),
        _=>None
    }
}
const UNSAVED:&str="Profile not saved. ";
// The interface test: every usable control can be reached with Tab, in the order of the page,
// Enter presses it, and the keyboard never stays on a control that is hidden or disabled.
unsafe fn keyboard(app:&mut App)->Result<()>{
    let named=|app:&App,id:i32|GetDlgItem(app.window,id);
    for page in 0..6{
        app.action(10+page);
        let first=named(app,10);
        let (mut control,mut order)=(first,vec![]);
        loop{
            guard(usable(control),"Tab reaches an unusable control")?;
            order.push(GetDlgCtrlID(control));
            control=GetNextDlgTabItem(app.window,control,0);
            if control==first || order.len()>app.controls.len(){break}
        }
        guard(order.len()==app.controls.iter().filter(|&&c|usable(c)).count(),"Tab misses a control")?;
        guard(order.starts_with(&[10,11,12,13,14,15]) && order.ends_with(&[31,33,75,70,74]),&format!("Tab order {order:?}"))?;
    }
    app.action(10);
    SetFocus(named(app,24));
    let mut msg:MSG=zeroed();
    while PeekMessageW(&mut msg,app.host,ACTION,ACTION,PM_REMOVE)!=0{}
    let enter=MSG{hwnd:named(app,24),message:WM_KEYDOWN,wParam:13,..zeroed()};
    IsDialogMessageW(app.window,&enter);
    guard(PeekMessageW(&mut msg,app.host,ACTION,ACTION,PM_REMOVE)!=0 && msg.wParam==24,"Enter does not press a button")?;
    // Another window comes to the front and goes away again.
    SendMessageW(app.window,WM_ACTIVATE,0,0);
    SetFocus(app.window);
    SendMessageW(app.window,WM_ACTIVATE,1,0);
    guard(GetFocus()==named(app,24),"The keyboard lost its place")?;
    app.action(14);
    guard(GetFocus()==named(app,14),"The keyboard stays on a hidden control")?;
    SetFocus(named(app,33));
    BUSY.store(true,Ordering::SeqCst);
    app.render();
    let stop=GetFocus();
    BUSY.store(false,Ordering::SeqCst);
    app.render();
    guard(stop==named(app,35) && GetFocus()==named(app,33),"The keyboard does not follow Start and Stop")
}
// Opening and hiding the window and changing the colour must not use up anything.
unsafe fn leaks(app:&mut App)->Result<()>{
    use windows_sys::Win32::System::Threading::{GetCurrentProcess,GetGuiResources};
    let used=||[0,1].map(|kind|GetGuiResources(GetCurrentProcess(),kind));
    let mut before=[0;2];
    for round in 0..30{
        app.open();
        for page in 0..6{
            app.action(10+page);
            SetWindowTextW(GetDlgItem(app.window,902),wide(["#FFBD00","#0011FF"][page%2]).as_ptr());
            app.action(53);
            RedrawWindow(app.window,null(),0,RDW_INVALIDATE|RDW_UPDATENOW|RDW_ALLCHILDREN);
        }
        app.hide();
        // Windows sets up a few objects of its own within the first five rounds, and the
        // moment varies, and frees some later. A leak adds at least one in each of the last twenty.
        if round==9{before=used();}
    }
    extras::load(true);
    let after=used();
    guard(before[0]!=0 && (0..2).all(|i|after[i]<before[i]+10),&format!("Drawing objects {before:?} became {after:?}"))
}
unsafe fn launch(smoke:bool,at_login:bool)->Result<()>{
    let saved=if smoke{startup::Loaded::Missing}else{startup::load()};
    let (mut p,mut warning)=saved.initial();
    if !smoke && saved==startup::Loaded::Missing{
        if let Some(previous)=preferences::legacy(){
            p=previous;
            warning=Some("Previous VALORANT profile found. Review and save it.");
        }
    }
    let pending=!smoke && journal().try_exists()
        .map_err(|e|format!("Cannot check pending recovery. Detection is stopped. {e}"))?;
    if !smoke{p.login=startup::sign_in(&saved);}
    let detect=match startup::launch_plan(at_login && !p.login,&saved,pending){
        startup::Launch::Skip=>return Ok(()),
        startup::Launch::Recovery=>None,
        startup::Launch::Dashboard{detect}=>Some(detect),
    };
    let _=SetProcessDPIAware();
    let instance=GetModuleHandleW(null());
    let class=wide("StretchPilotAlpha3");
    if !smoke {
        let name=wide(r"Local\StretchPilotAlpha3Dashboard");
        let handle=CreateMutexW(null(),0,name.as_ptr());
        guard(handle!=0,"Cannot initialize dashboard lock")?;
        if GetLastError()==183{
            let old=FindWindowW(class.as_ptr(),wide("StretchPilot.Tray.3").as_ptr());
            if old!=0{PostMessageW(old,ACTION,71,0);}
            return Ok(())
        }
    }
    let mut icon=LoadIconW(instance,1 as *const u16);
    if icon==0{icon=LoadIconW(0,IDI_APPLICATION);}
    let logo=LoadImageW(instance,1 as *const u16,IMAGE_ICON,skin::LOGO,skin::LOGO,LR_SHARED);
    let logo=if logo==0{icon}else{logo};
    let wc=WNDCLASSW{lpfnWndProc:Some(proc),hInstance:instance,lpszClassName:class.as_ptr(),hIcon:icon,
        hCursor:LoadCursorW(0,IDC_ARROW),hbrBackground:CreateSolidBrush(BG),..zeroed()};
    guard(RegisterClassW(&wc)!=0,"Cannot register dashboard")?;
    let host=CreateWindowExW(0,class.as_ptr(),wide("StretchPilot.Tray.3").as_ptr(),0,0,0,0,0,0,0,instance,null());
    guard(host!=0,"Cannot create tray host")?;
    HOST.store(host,Ordering::Relaxed);
    SHELL.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),Ordering::Relaxed);
    // Explorer is not elevated. Without this Windows discards its announcement
    // and the tray icon never returns after Explorer restarts.
    ChangeWindowMessageFilterEx(host,SHELL.load(Ordering::Relaxed),MSGFLT_ALLOW,std::ptr::null_mut());
    let scale=(GetDpiForSystem() as f64/96.0).min(GetSystemMetrics(SM_CYSCREEN) as f64/740.0).min(GetSystemMetrics(SM_CXSCREEN) as f64/1040.0);
    extras::load(smoke);
    let mut app=App{host,window:0,instance,icon,logo,scale,fonts:[0;6],p,page:0,controls:vec![],tray:false,quit:false,smoke,saved,modes:vec![],fresh:false,warnings:false,later:false,unusable:None,pended:pending};
    app.refresh_modes();
    if !smoke && warning.is_none() && saved==startup::Loaded::Missing && !app.offered(){
        if let Some(size)=["1.45 : 1","3 : 2","16 : 10","16 : 9","4 : 3","5 : 4"].into_iter().find_map(|r|preferences::stretch(r,&app.modes)){
            app.p.choose(size);
        }
    }
    status(warning.unwrap_or(app.resting()));
    if smoke{
        for factor in [1.0,1.75]{
            app.scale=factor;
            app.open();
            guard(app.window!=0,"Dashboard window missing")?;
            let nav=GetDlgItem(app.window,10);
            for page in 0..6{
                app.action(10+page);
                UpdateWindow(app.window);
                guard(nav!=0 && GetDlgItem(app.window,10)==nav,"Sidebar handle changed")?;
                guard(app.controls.len()>=12 && !app.controls.contains(&0),"Missing dashboard control")?;
            }
            app.action(10);
            // A slider step may only redraw the slider, or the other buttons flash.
            for (page,code,expected) in [(0,260,vec![21]),(0,23,vec![21]),(0,24,vec![20,24,25,26,27]),(0,28,vec![21,22,23,28]),(0,28,vec![21,22,23,28]),
                (4,41,vec![41]),(4,42,vec![42]),(4,45,vec![31,33,42,45]),(4,45,vec![31,33,45]),(4,46,vec![46]),(4,48,vec![48])]{
                app.action(10+page);
                RedrawWindow(app.window,null(),0,RDW_UPDATENOW|RDW_ALLCHILDREN);
                guard(app.waiting().is_empty(),"Controls still waiting to be drawn")?;
                app.action(code);
                let redrawn=app.waiting();
                // On a small screen the larger window does not fit, and nothing outside the screen is redrawn.
                guard(redrawn.iter().all(|id|expected.contains(id)) && (!redrawn.is_empty() || factor>1.0),
                    &format!("Action {code} redraws {redrawn:?}"))?;
            }
            app.p=p;
            app.action(10);
            status(STANDBY);
            app.render();
            if factor==1.0 && std::env::var_os("CI").is_some(){skin::sample(app.window)?;}
            BUSY.store(true,Ordering::SeqCst);
            app.render();
            guard(IsWindowEnabled(GetDlgItem(app.window,20))==0 &&
                  IsWindowEnabled(GetDlgItem(app.window,33))==0 &&
                  IsWindowEnabled(GetDlgItem(app.window,35))!=0,"Unsafe running controls")?;
            BUSY.store(false,Ordering::SeqCst);
            app.render();
            guard(IsWindowEnabled(GetDlgItem(app.window,20))!=0 &&
                  IsWindowEnabled(GetDlgItem(app.window,35))==0,"Standby controls did not reset")?;
            if factor==1.0{keyboard(&mut app)?;}
            app.hide();
            guard(app.window==0 && app.controls.is_empty(),"Window not unloaded")?;
            if factor==1.0{leaks(&mut app)?;}
        }
        DestroyWindow(host);
        return Ok(())
    }
    app.tray=app.notify(NIM_ADD);
    updater::tidy();
    log(format!("StretchPilot Rust {VERSION}"));
    if let Some(message)=warning{log(message);}
    if let Some(detect)=detect{
        if shown(at_login,p.hidden,app.tray){app.open();}
        if detect{
            // Checking the approval asks Windows for the display driver, which takes about a second.
            if app.window!=0{RedrawWindow(app.window,null(),0,RDW_UPDATENOW|RDW_ALLCHILDREN);}
            app.start_approved(false);
        }
    }else{
        app.page=3;status("Recovery pending. Close VALORANT first");app.open();
    }
    if p.updates && !pending{check_update();}
    let mut msg:MSG=zeroed();
    while GetMessageW(&mut msg,0,0,0)>0{
        let mut open=true;
        if let Some(keys)=by_keyboard(msg.message,msg.wParam){
            if KEYS.swap(keys,Ordering::Relaxed)!=keys{
                let focus=GetFocus();
                if focus!=0 && app.controls.contains(&focus){InvalidateRect(focus,null(),0);}
            }
        }
        if msg.hwnd==host && msg.message==ACTION{
            open=app.action(msg.wParam);
        }else if app.window==0 || IsDialogMessageW(app.window,&msg)==0{
            TranslateMessage(&msg);DispatchMessageW(&msg);
        }
        while open{
            let Some(code)=deferred() else{break};
            open=app.action(code);
        }
        if !open{break}
    }
    win::leave(win::QUIT);
    while busy(){pause(50);}
    app.notify(NIM_DELETE);
    app.smoke=true;app.hide();DestroyWindow(host);
    Ok(())
}
pub fn run(smoke:bool)->Result<()>{
    let at_login=!smoke && std::env::args_os().skip(1).any(|arg|arg==startup::LOGIN_ARG);
    fs::create_dir_all(root()).map_err(|e|e.to_string())?;
    unsafe{
        if !smoke && IsUserAnAdmin()==0{
            // Avoid a stale sign-in prompt. If journal access is uncertain,
            // leave the check to the elevated process, which re-reads both.
            if at_login && startup::skip_sign_in(journal().try_exists(),startup::load){
                log("Sign-in start skipped. Sign-in is off in the saved settings.");
                return Ok(())
            }
            use std::os::windows::ffi::OsStrExt;
            let exe:Vec<u16>=std::env::current_exe().map_err(|e|e.to_string())?.as_os_str().encode_wide().chain(Some(0)).collect();
            let args=startup::elevation_args(at_login);
            guard(ShellExecuteW(0,wide("runas").as_ptr(),exe.as_ptr(),args.as_ref().map_or(null(),|s|s.as_ptr()),null(),SW_SHOWNORMAL)>32,"Administrator approval required for monitor recovery.")?;
            return Ok(())
        }
        launch(smoke,at_login)
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    // Pumps a message-only window the way a message box or menu does.
    #[test] fn actions_posted_during_a_dialog_reach_the_main_loop(){unsafe{
        let name=wide("StretchPilotDeferTest");
        let class=WNDCLASSW{lpfnWndProc:Some(proc),lpszClassName:name.as_ptr(),..zeroed()};
        assert_ne!(RegisterClassW(&class),0);
        let h=CreateWindowExW(0,name.as_ptr(),null(),0,0,0,0,0,HWND_MESSAGE,0,0,null());
        assert_ne!(h,0);
        // A start, save and toggle click are dropped. Repeats are merged.
        for code in [80,33,83,86,80,50,41,90,36,91,74,71]{PostMessageW(h,ACTION,code,0);}
        let mut msg:MSG=zeroed();
        while PeekMessageW(&mut msg,h,0,0,PM_REMOVE)!=0{DispatchMessageW(&msg);}
        DestroyWindow(h);
        assert_eq!(std::iter::from_fn(deferred).collect::<Vec<_>>(),[80,83,86,90,91,74,71]);
    }}
    // Losing one of these leaves the app open while a setup waits for it, or hides a finished session.
    #[test] fn nothing_the_app_or_windows_reports_is_lost_behind_a_dialog(){
        let reports=[71,73,74].into_iter().chain(80..=91);
        for code in 0..=300{
            while deferred().is_some(){}
            defer(code);
            assert_eq!(deferred(),reports.clone().find(|&r|r==code),"{code}");
        }
    }
    #[test] fn end_of_session_waits_for_restoration_but_not_forever(){
        let mut left=3;
        let mut turns=0;
        settle(||{left-=1;left>=0},||turns+=1,Duration::from_secs(60));
        assert_eq!(turns,3);
        settle(||false,||panic!(),Duration::from_secs(60));
        let start=Instant::now();
        settle(||true,||pause(5),Duration::from_millis(60));
        assert!(start.elapsed()>=Duration::from_millis(60) && start.elapsed()<Duration::from_secs(5));
    }
    #[test] fn putting_a_session_away_says_what_is_known_about_brightness(){
        assert!(leftover_question(Some(60)).contains("was 60%"));
        assert!(leftover_question(None).contains("unknown"));
        // Only ever follows a question, so without one there is nothing to put away.
        assert_eq!(set_aside(),Err("Open Recovery and try again".into()));
    }
    #[test] fn only_the_keyboard_outlines_a_control(){
        for key in [9,37,38,39,40]{assert_eq!(by_keyboard(WM_KEYDOWN,key),Some(true));}
        for button in [WM_LBUTTONDOWN,WM_RBUTTONDOWN,WM_MBUTTONDOWN]{assert_eq!(by_keyboard(button,0),Some(false));}
        // Moving the mouse, typing and repainting change nothing.
        for (message,key) in [(WM_MOUSEMOVE,0),(WM_KEYDOWN,32),(WM_KEYUP,9),(WM_PAINT,0)]{assert_eq!(by_keyboard(message,key),None);}
    }
    // Every text the user can see, including the activity log. Addresses are fine.
    #[test] fn no_slash_is_shown(){
        for source in [include_str!("gui.rs"),include_str!("skin.rs"),include_str!("startup.rs"),include_str!("preferences.rs"),include_str!("main.rs"),
            include_str!("session.rs"),include_str!("monitor.rs"),include_str!("service.rs"),include_str!("recovery.rs"),include_str!("win.rs"),
            include_str!("amd.rs"),include_str!("extras.rs")]{
            let code=source.split("#[cfg(test)]\nmod").next().unwrap().split("#[cfg(test)]\r\nmod").next().unwrap().replace("'\"'","");
            for line in code.lines(){
                let (mut text,mut inside,mut last)=(String::new(),false,' ');
                for c in line.chars(){
                    if !inside && c=='/' && last=='/'{break}
                    if c=='"' && last!='\\'{
                        let address=text.starts_with("https://") || text.starts_with("/repos/") || text=="StretchPilot/{VERSION}";
                        assert!(!inside || address || !text.contains('/'),"{text}");
                        inside= !inside;text.clear();
                    }else if inside{text.push(c);}
                    last=c;
                }
            }
        }
    }
    #[test] fn a_skipped_launch_is_explained(){
        let reason="Launch skipped. Set Windows to 2560 x 1600 at 165 Hz first. It is now 1920 x 1080 at 60 Hz.";
        assert!(reason.starts_with(SKIPPED));
        assert_eq!(headline(reason,"Ready").as_deref(),Some(LEFT_ALONE));
        // Detection is ready again as soon as that game closes, so the hint stays.
        assert!(headline("Ready. Launch VALORANT.",LEFT_ALONE).unwrap().contains("skipped"));
        assert!(!headline("Ready. Launch VALORANT.","Standby").unwrap().contains("skipped"));
        let log=format!("2027-01-02 20:00:00.000  Ready. Launch VALORANT.\n2027-01-02 20:01:02.345  VALORANT detected\n2027-01-02 20:01:02.400  {reason}\n{}2027-01-02 21:00:00.000  Ready. Launch VALORANT.\n",
            "2027-01-02 20:30:00.000  Monitor wall time | snapshots 1\n".repeat(200));
        // Measurements do not push the events of one evening out of sight.
        assert_eq!(activity(&log,false,false),
            format!("20:00:00   Ready. Press Play in Riot Client.\r\n20:01:02   VALORANT opened.\r\n20:01:02   {reason}\r\n21:00:00   Ready. Press Play in Riot Client."));
        assert_eq!(activity(&log,false,true),format!("20:01:02   {reason}"));
        assert_eq!(activity(&log,true,true),format!("2027-01-02 20:01:02.400  {reason}"));
        assert_eq!(activity("",false,false),"Nothing has happened yet.");
        assert_eq!(activity("2027-01-02 12:00:00.000  Ready. Launch VALORANT.",true,true),"No warnings.");
        // What the app says when it starts, at sign-in above all.
        for start in ["VALORANT is already open. Close it","Windows is not allowing display changes","Automatic start paused. Check",&waiting([2320,1600,60,32]),UNSAVED,"The desktop is back at 60 Hz, as before the game."]{
            assert_eq!(activity(&format!("2027-01-02 20:00:00.000  {start}"),false,false),format!("20:00:00   {start}"));
        }
        // The list stays short, and the newest entries win.
        let many:String=(0..200).map(|n|format!("2027-01-02 20:00:00.000  Check passed {n}\n")).collect();
        let shown=activity(&many,true,false);
        assert!(shown.lines().count()==80 && shown.ends_with("Check passed 199"));
        // A cut first line or another language must not break it.
        assert_eq!(activity("é\n×  Ready.",false,false),"   Ready. Press Play in Riot Client.");
    }
    #[test] fn events_stay_visible_when_the_log_moves(){
        let dir=std::env::temp_dir().join(format!("stretchpilot-test-{}-recent",std::process::id()));
        fs::create_dir(&dir).unwrap();
        let none=recent(&dir);
        fs::write(dir.join("alpha3.old.log"),"x".repeat(300_000)+"\n2027-01-02 20:00:00.000  VALORANT detected\n").unwrap();
        fs::write(dir.join("alpha3.log"),"2027-01-02 21:00:00.000  Stop requested\n").unwrap();
        let text=recent(&dir);
        fs::write(dir.join("alpha3.log"),"y".repeat(300_000)).unwrap();
        let full=recent(&dir);
        fs::remove_dir_all(&dir).unwrap();
        assert!(none.is_empty());
        assert_eq!(activity(&text,false,false),"20:00:00   VALORANT opened.\r\n21:00:00   Stop requested.");
        // The newer one comes first, and never more than 200 KB.
        assert_eq!((text.len(),full),(200_000,"y".repeat(200_000)));
    }
    #[test] fn the_log_drives_the_status(){
        for (line,expected) in [
            ("VALORANT detected",Some("VALORANT detected. Preparing the display…")),
            ("Target verified 2320x1600 @ 165 Hz in 1ms",Some("Game display active at 165 Hz")),
            ("The refresh rate is now 60 Hz. The stretch stays on.",Some("Game display active at 60 Hz")),
            ("Restoring original display...",Some("Restoring desktop and brightness…")),
            (OTHER_SCREEN,Some(DISCONNECT)),
            ("The desktop is back at 60 Hz, as before the game.",Some("The desktop is back at 60 Hz, as before the game.")),
            ("Idle | 30.0s | CPU 0.000% of one core",None),
        ]{assert_eq!(headline(line,"").as_deref(),expected,"{line}");}
        // The next wait begins at once, and nobody would see it otherwise.
        assert_eq!(headline("Ready. Launch VALORANT.","The desktop is back at 60 Hz, as before the game.").unwrap(),"Ready. The desktop is back at 60 Hz, as before the game.");
    }
    #[test] fn stopping_does_not_hide_what_the_user_has_to_do(){
        for (shown,expected) in [("Ready","Stopping…"),(DISCONNECT,DISCONNECT),(CLOSE_GAME,CLOSE_GAME)]{
            *STATUS.lock().unwrap()=shown.into();
            progress("Stopping…");
            assert_eq!(*STATUS.lock().unwrap(),expected);
        }
    }
    #[test] fn a_size_survives_the_message(){
        for size in [[640,480],[2610,1800],[8192,4320]]{assert!(size_code(size)>=SIZES && size_of_code(size_code(size))==size);}
    }
    #[test] fn an_unusable_desktop_is_explained(){
        let fine=Ok([2560,1600,165,32]);
        assert_eq!(unusable(false,&fine),None);
        for (other,now,word) in [(true,fine,"laptop screen"),(true,Err("x".into()),"laptop screen"),(false,Err("x".into()),"Unlock"),(false,Ok([1920,1080,60,16]),"32-bit"),
            (false,Ok([1080,1920,60,32]),"landscape"),(false,Ok([800,599,60,32]),"800 × 600"),(false,Ok([640,480,60,32]),"800 × 600"),(false,Ok([1920,1080,0,32]),"refresh rate")]{
            let reason=unusable(other,&now).unwrap();
            assert!(reason.contains(word) && reason.ends_with('.') && reason.chars().count()<=66,"{reason}");
        }
    }
    #[test] fn the_standby_text_follows_the_display(){
        let all=preferences::PRESETS.map(|p|p.0).to_vec();
        let mut app=App{host:0,window:0,instance:0,icon:0,logo:0,scale:1.0,fonts:[0;6],p:Settings::default(),page:0,controls:vec![],tray:false,quit:false,smoke:true,
            saved:startup::Loaded::Missing,modes:all.clone(),fresh:false,warnings:false,later:false,unusable:None,pended:false};
        let said=||STATUS.lock().unwrap().clone();
        *STATUS.lock().unwrap()=app.resting().into();
        assert_eq!(said(),STANDBY);
        for (reason,modes,text) in [(Some("Other screen."),vec![],"Other screen."),(None,vec![],"Choose an available resolution first."),(None,all,STANDBY)]{
            let before=app.resting();
            app.adopt(before,reason,modes);
            assert_eq!((said().as_str(),app.resting()),(text,text));
        }
        *STATUS.lock().unwrap()="Profile and settings saved".into();
        app.adopt(STANDBY,Some("Other screen."),vec![]);
        assert_eq!(said(),"Profile and settings saved");
        app.adopt("",None,vec![]);
        app.p.disable_stretch=true;
        assert!(app.resting().starts_with("Laptop stretch is off"));
    }
    // Real messages to a window that only receives them. Nothing here can start the engine: it counts
    // as running, or the saved approval does not match.
    unsafe fn waiting_app(name:&str)->App{
        let name=wide(name);
        let class=WNDCLASSW{lpfnWndProc:Some(DefWindowProcW),lpszClassName:name.as_ptr(),..zeroed()};
        assert_ne!(RegisterClassW(&class),0);
        let host=CreateWindowExW(0,name.as_ptr(),null(),0,0,0,0,0,HWND_MESSAGE,0,0,null());
        assert_ne!(host,0);
        App{host,window:0,instance:0,icon:0,logo:0,scale:1.0,fonts:[0;6],p:Settings{detect:true,..Settings::default()},page:0,controls:vec![],tray:false,quit:false,smoke:true,
            saved:startup::Loaded::Missing,modes:vec![],fresh:false,warnings:false,later:true,unusable:None,pended:false}
    }
    #[test] fn approved_detection_keeps_waiting_through_an_update_or_another_action(){unsafe{
        let mut app=waiting_app("StretchPilotRetryTest");
        for flag in [&INSTALLING,&BUSY,&UNSEEN]{
            flag.store(true,Ordering::SeqCst);
            let open=app.action(90);
            flag.store(false,Ordering::SeqCst);
            assert!(open && app.later);
            // True only if the timer was running.
            assert_ne!(KillTimer(app.host,1),0);
        }
        app.later=false;
        assert!(app.action(90));
        assert_eq!(KillTimer(app.host,1),0);
        DestroyWindow(app.host);
    }}
    #[test] fn a_failed_check_after_the_game_is_shown_and_repeated(){unsafe{
        let mut app=waiting_app("StretchPilotFailedTest");
        let said=||STATUS.lock().unwrap().clone();
        // This check fails before it asks Windows for anything.
        app.p.disable_stretch=true;
        app.p.approval=Some([0;32]);
        for (before,replaced) in [("VALORANT is already open. Detection starts after it closes.",true),("Profile changed. Check before starting.",false)]{
            *STATUS.lock().unwrap()=before.into();
            app.start_approved(true);
            assert!(app.later && app.window==0);
            assert_eq!(said().starts_with("Automatic start paused. Turn on laptop stretch"),replaced,"{}",said());
            assert_eq!(KillTimer(app.host,1)!=0,!win::other_screen());
        }
        DestroyWindow(app.host);
    }}
    #[test] fn only_detection_that_is_wanted_and_free_starts_by_itself(){
        for bits in 0..8{
            let [later,detect,held]=[1,2,4].map(|b|bits&b!=0);
            assert_eq!(retry_approved(later,detect,held),if later{Some(detect && !held)}else{None});
        }
    }
    #[test] fn only_a_waiting_status_is_replaced_by_the_next_one(){
        for text in ["VALORANT is already open. Detection starts after it closes.",&waiting([2320,1600,60,32]),"Automatic start paused. Cannot verify the active display driver."]{assert!(says_waiting(text),"{text}");}
        for text in [STANDBY,DISCONNECT,CLOSE_GAME,"Profile changed. Check before starting."]{assert!(!says_waiting(text),"{text}");}
    }
    #[test] fn quit_waits_for_a_result_that_nobody_has_seen(){unsafe{
        let mut app=waiting_app("StretchPilotQuitTest");
        UNSEEN.store(true,Ordering::SeqCst);
        assert!(app.action(74) && app.quit);
        // Tests have no record, so now it can close.
        assert!(!app.action(83) && !UNSEEN.load(Ordering::SeqCst));
        app.quit=false;
        assert!(!app.action(74));
        DestroyWindow(app.host);
    }}
    #[test] fn a_recovery_that_ends_behind_a_closed_window_is_noticed(){unsafe{
        let mut app=waiting_app("StretchPilotPendingTest");
        let said=||STATUS.lock().unwrap().clone();
        *STATUS.lock().unwrap()="Recovery pending. Close VALORANT first".into();
        app.pended=true;
        // The result of an action of our own comes first.
        UNSEEN.store(true,Ordering::SeqCst);
        app.action(91);
        UNSEEN.store(false,Ordering::SeqCst);
        assert!(said().starts_with("Recovery pending"));
        app.action(91);
        assert!(said().ends_with("no longer pending") && !app.pended);
        *STATUS.lock().unwrap()=STANDBY.into();
        app.action(91);
        assert_eq!(said(),STANDBY);
        DestroyWindow(app.host);
    }}
    #[test] fn a_long_reason_points_to_the_rest(){
        for fine in ["No internal panel","Set Windows to 2560 x 1600 at 165 Hz first. It is now 2560 x 1600 at 60 Hz"]{assert_eq!(short(fine),fine);}
        assert_eq!(short("RECOVERY PENDING: Desktop mode changed after restoration. Check display settings before restarting. Restart Windows, then open Recovery."),
            "RECOVERY PENDING: Desktop mode changed after restoration. Activity shows the rest");
        let endless="x".repeat(200);
        assert_eq!(short(&endless),endless);
    }
    #[test] fn the_keyboard_moves_to_something_usable(){
        let only=|free:i32|move |id:i32|id==free;
        assert_eq!((refuge(33,0,only(35)),refuge(35,0,only(33))),(35,33));
        assert_eq!((refuge(33,3,only(0)),refuge(35,3,only(0)),refuge(24,4,|_|true)),(13,13,14));
    }
    #[test] fn a_handoff_only_authorizes_one_completion(){
        let handed=AtomicBool::new(true);
        assert!(close_after_work(true,false,true,consume_handoff(&handed)));
        assert!(!close_after_work(true,false,true,consume_handoff(&handed)));
    }
    #[test] fn quit_with_a_pending_record_requires_a_handoff(){
        for running in [false,true]{
            for handed in [false,true]{
                assert!(!close_after_work(false,running,true,handed));
                assert_eq!(close_after_work(true,running,true,handed),!running && handed);
                assert_eq!(close_after_work(true,running,false,handed),!running);
            }
        }
    }
    #[test] fn only_sign_in_opens_quietly(){
        assert!(!shown(true,true,true));
        for (login,hidden,tray) in [(false,true,true),(true,false,true),(true,true,false)]{assert!(shown(login,hidden,tray));}
    }
    #[test] fn start_keeps_the_profile_and_nothing_else(){
        use startup::Loaded::*;
        let old=Settings{login:true,hidden:true,updates:true,poll:true,..Settings::default()};
        let p=Settings{custom:Some([1500,1000]),preset:3,brightness:40,keep_brightness:true,detect:true,taskbar:true,disable_stretch:false,approval:Some([1;32]),..Settings::default()};
        assert_eq!(keepable(Saved(old),Saved(old),p),Some(Settings{custom:p.custom,preset:3,brightness:40,keep_brightness:true,..old}));
        // An approved profile, a file that changed meanwhile, and no file that can be trusted.
        let detecting=Settings{detect:true,approval:Some([2;32]),..old};
        for (disk,opened) in [(Saved(detecting),Saved(detecting)),(Saved(old),Saved(Settings{login:false,..old})),(Saved(old),Missing),(Missing,Missing),(Damaged,Damaged),(Unavailable,Unavailable)]{
            assert_eq!(keepable(disk,opened,p),None);
        }
    }
    #[test] fn icon_is_added_only_when_it_is_missing(){
        for (modify,add,expected,calls) in [(true,false,true,1),(false,true,true,2),(false,false,false,2)]{
            let mut seen=vec![];
            assert_eq!(keep_icon(|op|{seen.push(op);if op==NIM_MODIFY{modify}else{add}}),expected);
            assert_eq!(seen,[NIM_MODIFY,NIM_ADD][..calls]);
        }
    }
}
