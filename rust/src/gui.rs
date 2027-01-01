use super::*;
use preferences::{Settings,wide};
#[path="startup.rs"]
mod startup;
use std::{mem::{size_of,zeroed},ptr::null,sync::{Mutex,atomic::{AtomicIsize,AtomicBool}}};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::{LibraryLoader::GetModuleHandleW,Threading::CreateMutexW},
    UI::{Input::KeyboardAndMouse::{EnableWindow,IsWindowEnabled},Controls::*,Shell::*,WindowsAndMessaging::*,HiDpi::GetDpiForSystem}
};

const TRAY:u32=WM_APP+1;
const ACTION:u32=WM_APP+2;
const BG:u32=0x0b0b0b;
const WHITE:u32=0xf7f7f7;
const GOLD:u32=0x00bdff;

static HOST:AtomicIsize=AtomicIsize::new(0);
static SHELL:std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(0);
static BUSY:AtomicBool=AtomicBool::new(false);
static CHECKING:AtomicBool=AtomicBool::new(false);
static STATUS:Mutex<String>=Mutex::new(String::new());
static UPDATE:Mutex<String>=Mutex::new(String::new());

fn post(code:usize){
    let hwnd=HOST.load(Ordering::Relaxed);
    if hwnd!=0{unsafe{PostMessageW(hwnd,ACTION,code,0);}}
}
fn status(s:&str){*STATUS.lock().unwrap()=s.into();post(80)}
// Stopping cannot finish before the user has done this, so keep saying it.
const DISCONNECT:&str="Disconnect the other screen to finish restoring";
fn progress(s:&str){if *STATUS.lock().unwrap()!=DISCONNECT{status(s)}}
pub fn event(s:&str){
    if HOST.load(Ordering::Relaxed)==0{return}
    if s.starts_with("Ready."){status("Ready. Press Play in Riot Client")}
    else if s.starts_with("VALORANT detected"){status("VALORANT detected. Preparing the display…")}
    else if s.starts_with("Target verified"){status("Game display active at 165 Hz")}
    else if let Some(rate)=s.strip_prefix(RATE){status(&format!("Game display active at {}",rate.split('.').next().unwrap_or("")))}
    else if s.starts_with("Restoring"){status("Restoring desktop and brightness…")}
    else if s.starts_with("Desktop restored. Waiting"){status("Desktop restored. Waiting for VALORANT to close")}
    else if s.starts_with("Launch detection interrupted"){status("Reconnecting launch detection…")}
    else if s.starts_with("Windows is not allowing"){status("Unlock the PC to finish restoring")}
    else if s==OTHER_SCREEN{status(DISCONNECT);post(85)}
    else if s.starts_with("Check passed"){status(s)}
    else{post(81)}
}
// Engine and system actions that arrive while a message box or menu runs its own
// message loop. Without this they are lost, and the dashboard misses a session
// ending or a Quit. Clicks made behind a dialog are still dropped.
static DEFERRED:Mutex<Vec<usize>>=Mutex::new(vec![]);
fn defer(code:usize){
    let mut waiting=DEFERRED.lock().unwrap();
    if matches!(code,71|73|74|80..=86) && !waiting.contains(&code){waiting.push(code);}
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
    *UPDATE.lock().unwrap()="Checking GitHub…".into();
    std::thread::spawn(||{
        *UPDATE.lock().unwrap()=preferences::check_release().unwrap_or_else(|e|format!("Check failed. {e}"));
        CHECKING.store(false,Ordering::SeqCst);
        post(82);
    });
}
fn busy()->bool{BUSY.load(Ordering::SeqCst)}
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
    format!("StretchPilot could not use the saved display session, but your screen is already back to 2560 x 1600 at 165 Hz with the monitor on.\n\n{}\n\nDoes the screen look right? Choose Yes to put the saved session away so that StretchPilot can start again. The file is kept.",
        brightness.map_or("Its original brightness is unknown, so please set it yourself.".into(),
            |b|format!("Your brightness was {b}% before that session. Please set it yourself if it is different.")))
}
fn work(id:usize,p:Settings){
    if BUSY.swap(true,Ordering::SeqCst){return}
    win::reset();
    status(match id{31=>"Checking display…",34=>"Restoring…",36=>"Checking display…",_=>"Starting…"});
    std::thread::spawn(move||{
        let outcome=std::panic::catch_unwind(||{
            p.apply();
            match id{31=>benchmark(),32=>execute(false),33=>execute(true),34=>recover(),36=>set_aside(),_=>Err("Invalid action".into())}
        }).unwrap_or_else(|_|Err("Engine interrupted. Check Recovery.".into()));
        match outcome{
            Ok(()) if id==31=>(),
            Ok(()) if id==36=>{log("Saved session put away. The display was already normal.");status("Standby. The saved session was put away")}
            Ok(())=>status("Standby. Desktop restored"),
            Err(e) if e=="Stop requested"=>{log("Stop requested");status("Standby. Detection stopped");}
            Err(e)=>{log(format!("Stopped: {e}"));status(&e);post(85);}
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
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetCapture,ReleaseCapture,GetCapture,SetFocus};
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
        WM_KEYDOWN if w==37 || w==39=>{post(if w==37{22}else{23});return 0}
        _=>()
    }
    CallWindowProcW(std::mem::transmute::<isize,WNDPROC>(SLIDER_PROC.load(Ordering::Relaxed)),h,msg,w,l)
}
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
            let color=match GetDlgCtrlID(l){901|9010=>GOLD,902=>0xababab,_=>WHITE};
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
        WM_COMMAND if w>>16==0=>post(w&65535),
        WM_CLOSE=>post(70),
        WM_SIZE if w==1=>post(70),
        WM_QUERYENDSESSION=>{win::stop();return 1}
        WM_ENDSESSION=>if w!=0{
            win::stop();
            settle(busy,||{
                // Answer messages sent by the display change while waiting.
                let mut msg:MSG=zeroed();
                PeekMessageW(&mut msg,0,0,0,PM_NOREMOVE);
                pause(25);
            },Duration::from_millis(4500));
        }
        ACTION=>defer(w),
        TRAY=>match l as u32{WM_LBUTTONUP=>post(71),WM_RBUTTONUP|WM_CONTEXTMENU=>post(72),_=>()},
        _ if msg==SHELL.load(Ordering::Relaxed) && msg!=0=>post(73),
        _=>return DefWindowProcW(h,msg,w,l)
    }
    0
}

struct App{
    host:HWND,window:HWND,instance:HINSTANCE,icon:HICON,scale:f64,
    fonts:[HFONT;6],p:Settings,page:usize,controls:Vec<HWND>,
    tray:bool,quit:bool,smoke:bool,saved:startup::Loaded,modes:Vec<Mode>,
}
impl App{
    fn px(&self,v:i32)->i32{(v as f64*self.scale).round() as i32}
    unsafe fn notify(&self,op:u32)->bool{
        let mut data:NOTIFYICONDATAW=zeroed();
        data.cbSize=size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd=self.host;data.uID=1;data.uCallbackMessage=TRAY;
        data.hIcon=self.icon;data.uFlags=NIF_ICON|NIF_MESSAGE|NIF_TIP;
        let tip=wide(&format!("StretchPilot  •  {}",STATUS.lock().unwrap()));
        let len=tip.len().min(126);
        data.szTip[..len].copy_from_slice(&tip[..len]);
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
    fn offered(&self)->bool{self.modes.is_empty() || self.modes.contains(&preferences::PRESETS[self.p.preset].0)}
    unsafe fn hide(&mut self){
        if self.window==0{return}
        if !self.tray && !self.smoke{ShowWindow(self.window,SW_RESTORE);warn(self.window,"Tray unavailable. Use Quit to close.");return}
        DestroyWindow(self.window);
        self.window=0;self.controls.clear();skin::SCENE.set(None);
        for f in self.fonts{DeleteObject(f);}
    }
    unsafe fn add(&mut self,id:i32,text:&str,x:i32,y:i32,w:i32,h:i32){
        let (class,style)=if id==900{("EDIT",ES_MULTILINE as u32|ES_READONLY as u32|ES_AUTOVSCROLL as u32|WS_VSCROLL|WS_TABSTOP)}
            else{("BUTTON",BS_OWNERDRAW as u32|WS_TABSTOP)};
        let c=CreateWindowExW(0,wide(class).as_ptr(),wide(text).as_ptr(),WS_CHILD|style,
            self.px(x),self.px(y),self.px(w),self.px(h),self.window,id as isize,self.instance,null());
        SendMessageW(c,WM_SETFONT,self.fonts[0] as usize,0);
        if id==21{
            let old=SetWindowLongPtrW(c,GWLP_WNDPROC,slider as *const () as isize);
            SLIDER_PROC.store(old,Ordering::Relaxed);
        }
        self.controls.push(c);
    }
    unsafe fn build(&mut self){
        for (i,title) in skin::NAV.iter().enumerate(){self.add(10+i as i32,title,14,105+i as i32*50,156,42);}
        self.add(75,"Abid Qayyum",14,508,156,34);
        self.add(70,"Hide in tray",18,551,148,38);
        self.add(74,"Quit",18,593,148,35);
        self.add(31,"Check profile",544,574,131,47);
        self.add(35,"Stop and restore",685,574,158,47);
        self.add(33,"▶   Start",853,574,121,47);
        for (i,ratio) in skin::BUTTONS.iter().enumerate(){
            self.add(24+i as i32,ratio,514+i as i32*117,166,108,38);
        }
        self.add(20,"Resolution",514,216,459,43);
        self.add(22,"−",514,344,42,36);
        self.add(21,"Brightness",568,344,351,36);
        self.add(23,"+",931,344,42,36);
        self.add(40,"Save profile",514,468,146,41);
        self.add(32,"Preview 10 seconds",672,468,198,41);
        self.add(900,"",215,116,758,349);
        self.add(60,"Copy recent log",215,483,181,40);
        self.add(61,"Refresh",408,483,118,40);
        self.add(34,"Recover saved session",239,227,235,40);
        for (i,title) in ["Start StretchPilot at sign-in","Start detection when StretchPilot opens","Open in the notification area","Check GitHub for stable releases at launch"].iter().enumerate(){
            self.add(41+i as i32,title,215,124+i as i32*69,758,56);
        }
        self.add(50,"Apply settings",215,479,177,41);
        self.add(62,"Check for updates",239,266,200,40);
        self.add(63,"Open releases",453,266,166,40);
    }
    unsafe fn refresh_log(&self){
        let edit=GetDlgItem(self.window,900);
        if edit==0{return}
        let mut text=String::new();
        if let Ok(mut f)=fs::File::open(root().join("alpha3.log")){
            use std::io::{Seek,SeekFrom,Read};
            let len=f.metadata().map(|m|m.len()).unwrap_or(0);
            let _=f.seek(SeekFrom::Start(len.saturating_sub(24000)));
            let mut data=Vec::new();let _=f.take(24000).read_to_end(&mut data);
            text=String::from_utf8_lossy(&data).replace('\n',"\r\n");
        }
        SetWindowTextW(edit,wide(&text).as_ptr());
        SendMessageW(edit,0xb1,usize::MAX,-1);
        SendMessageW(edit,WM_VSCROLL,7,0);
    }
    unsafe fn render(&mut self){
        if self.window==0{return}
        let running=busy();
        let pending=journal().exists();
        // A disabled monitor entry can change the list, so read it only on the normal desktop.
        if !running && !pending{self.modes=win::modes();}
        let old=skin::SCENE.replace(Some(skin::Scene{page:self.page,fonts:self.fonts,scale:self.scale,prefs:self.p,icon:self.icon,active:running,pending,offered:self.offered()}));
        let previous=old.map(|s|s.page);
        self.resolution_text();
        for &c in &self.controls{
            let id=GetDlgCtrlID(c);
            let visible=match id{
                20..=27|32|40=>self.page==0,
                60|61|900=>self.page==2,
                34=>self.page==3,
                41..=44|50=>self.page==4,
                62|63=>self.page==5,
                _=>true
            };
            let shown=GetWindowLongW(c,GWL_STYLE) as u32 & WS_VISIBLE!=0;
            if visible!=shown{ShowWindow(c,if visible{SW_SHOWNA}else{SW_HIDE});}
            if !visible{continue}
            let enabled=match id{
                35=>running,
                34=>!running && pending,
                20..=33|40..=50=>!running && !pending,
                _=>true
            };
            if (IsWindowEnabled(c)!=0)!=enabled{EnableWindow(c,enabled as i32);}
            if !(10..16).contains(&id) || previous==Some((id-10) as usize) || self.page==(id-10) as usize{
                InvalidateRect(c,null(),0);
            }
        }
        if self.page==2 && previous!=Some(2){self.refresh_log();}
        InvalidateRect(self.window,null(),0);
    }
    // Dragging the slider arrives here many times a second. Repaint only what a
    // profile change can affect, because a full render redraws every button.
    unsafe fn adjust(&mut self){
        if self.window==0{return}
        let Some(mut scene)=skin::SCENE.get() else{return self.render()};
        let old=std::mem::replace(&mut scene.prefs,self.p);
        scene.offered=self.offered();
        skin::SCENE.set(Some(scene));
        if old.preset!=self.p.preset{self.resolution_text();}
        let (controls,areas)=skin::affected(old,self.p);
        for id in controls{InvalidateRect(GetDlgItem(self.window,id),null(),0);}
        self.repaint(&areas);
    }
    unsafe fn resolution_text(&self){
        let m=preferences::PRESETS[self.p.preset].0;
        SetWindowTextW(GetDlgItem(self.window,20),wide(&format!("{} × {}",m[0],m[1])).as_ptr());
    }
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
        self.modes=win::modes();
        // The rows have to outlive the menu, which only keeps their addresses.
        let rows=skin::rows(self.p.preset,&self.modes);
        let menu=CreatePopupMenu();
        let back=CreateSolidBrush(skin::CARD);
        let mut info:MENUINFO=zeroed();
        (info.cbSize,info.fMask,info.hbrBack)=(size_of::<MENUINFO>() as u32,MIM_BACKGROUND,back);
        SetMenuInfo(menu,&info);
        for row in &rows{
            let (flags,id)=match row.choice{
                Some(i) if i==self.p.preset=>(MF_CHECKED,100+i),
                Some(i)=>(MF_STRING,100+i),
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
        if selected!=0{post(selected as usize);}
    }
    unsafe fn menu(&self){
        let m=CreatePopupMenu();
        for (id,title) in [(71,"Open StretchPilot"),(33,"Start detection"),(35,"Stop and restore"),(74,"Quit")]{
            let disabled=(id==33 && busy()) || (id==35 && !busy());
            AppendMenuW(m,if disabled{MF_GRAYED}else{MF_STRING},id,wide(title).as_ptr());
        }
        let mut pt=zeroed();GetCursorPos(&mut pt);
        SetForegroundWindow(self.host);
        let selected=TrackPopupMenu(m,TPM_RETURNCMD|TPM_RIGHTBUTTON,pt.x,pt.y,0,self.host,null());
        DestroyMenu(m);
        if selected!=0{post(selected as usize)}
    }
    unsafe fn action(&mut self,id:usize)->bool{
        if busy() && matches!(id,20..=34|40..=50|100..=139|210..=300){return true}
        if matches!(id,22..=27|100..=139|210..=300){
            if (210..=300).contains(&id) && self.p.brightness==(id-200) as u8{return true}
            const CHANGED:&str="Profile changed. Check before starting.";
            let mut status=STATUS.lock().unwrap();
            if *status!=CHANGED{
                *status=CHANGED.into();
                self.repaint(&skin::STATUS_AREAS);
            }
        }
        match id{
            10..=15=>{if self.page==id-10{return true}self.page=id-10;}
            20=>{self.resolutions();return true}
            21=>return true,
            24..=27=>self.p.preset=preferences::best(skin::BUTTONS[id-24],&self.modes),
            100..=139=>self.p.preset=(id-100).min(preferences::PRESETS.len()-1),
            210..=300=>self.p.brightness=(id-200) as u8,
            22=>self.p.brightness=self.p.brightness.saturating_sub(10).max(10),
            23=>self.p.brightness=(self.p.brightness+10).min(100),
            31=>work(id,self.p),
            32|33=>{
                if journal().exists(){self.page=3;}
                else if id==33 || confirm(self.window,&format!("Preview {} The built-in monitor entry will be disabled for ten seconds. Continue?",self.p.summary())){
                    work(id,self.p)
                }
            }
            34=>if !journal().exists(){status("No recovery pending")}else if confirm(self.window,"Restore the saved monitor, desktop and brightness?"){work(id,self.p)},
            35=>if busy(){progress("Stopping…");win::stop()},
            40|50=>{
                match startup::save(self.p,id==50,self.saved,|question|confirm(self.window,question)){
                    Ok(true)=>{self.saved=startup::Loaded::Saved(self.p);status("Profile and settings saved");}
                    Ok(false)=>return true,
                    Err(e)=>{status("Settings could not be saved");warn(self.window,&e);}
                }
            }
            41=>self.p.login=!self.p.login,
            42=>self.p.detect=!self.p.detect,
            43=>self.p.hidden=!self.p.hidden,
            44=>self.p.updates=!self.p.updates,
            60=>{
                let edit=GetDlgItem(self.window,900);
                SendMessageW(edit,0xb1,0,-1);SendMessageW(edit,WM_COPY,0,0);
                return true
            }
            61=>{self.refresh_log();return true}
            62=>check_update(),
            63=>{ShellExecuteW(self.window,wide("open").as_ptr(),wide("https://github.com/AbidQayyumBaharuddin/StretchPilot/releases").as_ptr(),null(),null(),SW_SHOWNORMAL);return true}
            75=>{ShellExecuteW(self.window,wide("open").as_ptr(),wide("https://github.com/AbidQayyumBaharuddin/StretchPilot").as_ptr(),null(),null(),SW_SHOWNORMAL);return true}
            70=>{self.hide();return true}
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
                if busy(){self.quit=true;win::stop();progress("Restoring before exit…");}
                else{return false}
            }
            80=>{
                self.tray=keep_icon(|op|self.notify(op));
                if self.page==2 && self.window!=0{self.refresh_log();}
                if self.window!=0{self.repaint(&skin::STATUS_AREAS);}
                return true
            }
            81=>{if self.page==2 && self.window!=0{self.refresh_log()}return true}
            82=>{if self.page!=5{return true}}
            83=>{
                if self.quit && !journal().exists(){return false}
                self.quit=false;
                if journal().exists(){self.page=3;self.open();}
            }
            85=>{self.open();}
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
        if matches!(id,22..=27|41..=44|100..=139|210..=300){self.adjust();}else{self.render();}
        true
    }
}
unsafe fn launch(smoke:bool,at_login:bool)->Result<()>{
    let saved=if smoke{startup::Loaded::Missing}else{startup::load()};
    let (p,warning)=saved.initial();
    let pending=!smoke && journal().try_exists()
        .map_err(|e|format!("Cannot check pending recovery. Detection is stopped. {e}"))?;
    let detect=match startup::launch_plan(at_login,&saved,pending){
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
    let mut app=App{host,window:0,instance,icon,scale,fonts:[0;6],p,page:0,controls:vec![],tray:false,quit:false,smoke,saved,modes:vec![]};
    status(warning.unwrap_or("Standby. Press Start before you press Play"));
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
            for (code,expected) in [(260,vec![21]),(23,vec![21]),(24,vec![20,24,25,26,27])]{
                RedrawWindow(app.window,null(),0,RDW_UPDATENOW|RDW_ALLCHILDREN);
                guard(app.waiting().is_empty(),"Controls still waiting to be drawn")?;
                app.action(code);
                let redrawn=app.waiting();
                guard(redrawn.iter().all(|id|expected.contains(id)) && !redrawn.is_empty(),
                    &format!("Action {code} redraws {redrawn:?}"))?;
            }
            (app.p.brightness,app.p.preset)=(p.brightness,p.preset);
            status("Standby. Press Start before you press Play");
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
            app.hide();
            guard(app.window==0 && app.controls.is_empty(),"Window not unloaded")?;
        }
        DestroyWindow(host);
        return Ok(())
    }
    app.tray=app.notify(NIM_ADD);
    log(format!("StretchPilot Rust {VERSION}"));
    if let Some(message)=warning{log(message);}
    if let Some(detect)=detect{
        if !p.hidden || !app.tray{app.open();}
        if detect{work(33,p);}
    }else{
        app.page=3;status("Recovery pending. Close VALORANT first");app.open();
    }
    if p.updates{check_update();}
    let mut msg:MSG=zeroed();
    while GetMessageW(&mut msg,0,0,0)>0{
        let mut open=true;
        if let Some(keys)=by_keyboard(msg.message,msg.wParam){
            if KEYS.swap(keys,Ordering::Relaxed)!=keys{InvalidateRect(windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus(),null(),0);}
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
    win::stop();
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
        for code in [80,33,83,86,80,50,41,36,74,71]{PostMessageW(h,ACTION,code,0);}
        let mut msg:MSG=zeroed();
        while PeekMessageW(&mut msg,h,0,0,PM_REMOVE)!=0{DispatchMessageW(&msg);}
        DestroyWindow(h);
        assert_eq!(std::iter::from_fn(deferred).collect::<Vec<_>>(),[80,83,86,74,71]);
    }}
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
            include_str!("session.rs"),include_str!("monitor.rs"),include_str!("service.rs"),include_str!("recovery.rs"),include_str!("win.rs")]{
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
    #[test] fn stopping_does_not_hide_what_the_user_has_to_do(){
        for (shown,expected) in [("Ready","Stopping…"),(DISCONNECT,DISCONNECT)]{
            *STATUS.lock().unwrap()=shown.into();
            progress("Stopping…");
            assert_eq!(*STATUS.lock().unwrap(),expected);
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
