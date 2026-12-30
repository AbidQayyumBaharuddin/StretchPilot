use super::*;
use preferences::{Settings,wide};
use std::{mem::{size_of,zeroed},ptr::null,sync::{Mutex,atomic::{AtomicIsize,AtomicBool}}};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::{LibraryLoader::GetModuleHandleW,Threading::CreateMutexW},
    UI::{Input::KeyboardAndMouse::{EnableWindow,IsWindowEnabled},Controls::*,Shell::*,WindowsAndMessaging::*,HiDpi::GetDpiForSystem}
};

const TRAY:u32=WM_APP+1;
const ACTION:u32=WM_APP+2;
const BG:u32=0x101010;
const WHITE:u32=0xf7f7f7;
const GOLD:u32=0x00bdff;
const PAGES:[&str;5]=["Display","Activity","Recovery","Settings","About"];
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
pub fn event(s:&str){
    if HOST.load(Ordering::Relaxed)==0{return}
    if s.starts_with("Ready."){status("Ready   /   Press Play in Riot Client")}
    else if s.starts_with("VALORANT detected"){status("VALORANT detected   /   Preparing display")}
    else if s.starts_with("Target verified"){status("Stretch active   /   165 Hz")}
    else if s.starts_with("Restoring"){status("Restoring desktop and brightness…")}
    else if s.starts_with("Check passed"){status(s)}
    else{post(81)}
}
pub fn alert(s:&str){unsafe{MessageBoxW(0,wide(s).as_ptr(),wide("StretchPilot").as_ptr(),MB_ICONWARNING);}}
fn confirm(h:HWND,s:&str)->bool{unsafe{
    MessageBoxW(h,wide(s).as_ptr(),wide("StretchPilot   /   Confirm").as_ptr(),MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2)==IDYES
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
fn work(id:usize,p:Settings){
    if BUSY.swap(true,Ordering::SeqCst){return}
    win::reset();
    status(match id{31=>"Checking display…",34=>"Restoring…",_=>"Starting…"});
    std::thread::spawn(move||{
        let outcome=std::panic::catch_unwind(||{
            p.apply();
            match id{31=>benchmark(),32=>execute(false),33=>execute(true),34=>recovery::manual(),_=>Err("Invalid action".into())}
        }).unwrap_or_else(|_|Err("Engine interrupted. Check Recovery.".into()));
        match outcome{
            Ok(()) if id==31=>(),
            Ok(())=>status("Desktop restored   /   Standby"),
            Err(e) if e=="Stop requested"=>{log("Stop requested");status("Stopped   /   Standby");}
            Err(e)=>{log(format!("Stopped: {e}"));status(&e);post(85);}
        }
        BUSY.store(false,Ordering::SeqCst);
        post(83);
    });
}

unsafe fn draw(item:&DRAWITEMSTRUCT){
    let mut text=[0u16;256];
    let n=GetWindowTextW(item.hwndItem,text.as_mut_ptr(),256);
    let id=item.CtlID;
    let primary=matches!(id,33|34|50);
    let nav=id<20;
    let disabled=item.itemState&4!=0;
    let active=nav && GetWindowLongPtrW(item.hwndItem,GWLP_USERDATA)==1;
    let bg=if disabled{0x191919}else if item.itemState&1!=0{0x454545}else if primary{GOLD}else if nav && !active{BG}else{0x292929};
    let fg=if disabled{0x858585}else if primary{BG}else if active{GOLD}else{WHITE};
    let brush=CreateSolidBrush(bg);
    FillRect(item.hDC,&item.rcItem,brush);
    DeleteObject(brush);
    SetBkMode(item.hDC,1);
    SetTextColor(item.hDC,fg);
    let old=SelectObject(item.hDC,SendMessageW(item.hwndItem,WM_GETFONT,0,0));
    let mut rect=item.rcItem;
    if nav{rect.left+=14;}
    DrawTextW(item.hDC,text.as_ptr(),n,&mut rect,DT_SINGLELINE|DT_VCENTER|DT_NOPREFIX|if nav{DT_LEFT}else{DT_CENTER});
    SelectObject(item.hDC,old);
    if item.itemState&16!=0{DrawFocusRect(item.hDC,&item.rcItem);}
}
unsafe extern "system" fn proc(h:HWND,msg:u32,w:usize,l:isize)->isize{
    match msg{
        WM_DRAWITEM if l!=0=>{draw(&*(l as *const DRAWITEMSTRUCT));return 1}
        WM_CTLCOLORSTATIC|WM_CTLCOLOREDIT=>{
            let dc=w as isize;
            let color=match GetDlgCtrlID(l){901|9010=>GOLD,902=>0xababab,_=>WHITE};
            SetTextColor(dc,color);SetBkColor(dc,BG);
            return GetClassLongPtrW(h,GCLP_HBRBACKGROUND) as isize
        }
        WM_COMMAND if w>>16==0=>post(w&65535),
        WM_CLOSE=>post(70),
        WM_SIZE if w==1=>post(70),
        WM_QUERYENDSESSION=>{win::stop();return 1}
        TRAY=>match l as u32{WM_LBUTTONUP=>post(71),WM_RBUTTONUP|WM_CONTEXTMENU=>post(72),_=>()},
        _ if msg==SHELL.load(Ordering::Relaxed) && msg!=0=>post(73),
        _=>return DefWindowProcW(h,msg,w,l)
    }
    0
}

struct App{
    host:HWND,window:HWND,instance:HINSTANCE,icon:HICON,scale:f64,
    fonts:[HFONT;4],p:Settings,page:usize,controls:Vec<HWND>,
    tray:bool,quit:bool,smoke:bool,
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
            let (width,height)=(self.px(864),self.px(570));
            let x=(GetSystemMetrics(SM_CXSCREEN)-width).max(0)/2;
            let y=(GetSystemMetrics(SM_CYSCREEN)-height-40).max(0)/2;
            self.window=CreateWindowExW(0,wide("StretchPilotAlpha3").as_ptr(),wide("StretchPilot    /    VALORANT     •     Alpha 3").as_ptr(),
                WS_CAPTION|WS_SYSMENU|WS_MINIMIZEBOX|WS_CLIPCHILDREN,x,y,width,height,0,0,self.instance,null());
            if self.window==0{return}
            #[link(name="dwmapi")]
            extern "system" {fn DwmSetWindowAttribute(hwnd:isize,attribute:u32,value:*const i32,size:u32)->i32;}
            DwmSetWindowAttribute(self.window,20,&1,4);
            for (i,size) in [15,17,26,12].iter().enumerate(){
                self.fonts[i]=CreateFontW(-self.px(*size),0,0,0,if i==0{400}else{600},0,0,0,1,0,0,5,0,wide("Segoe UI").as_ptr());
            }
            self.render();
        }
        ShowWindow(self.window,SW_RESTORE);
        SetForegroundWindow(self.window);
    }
    unsafe fn hide(&mut self){
        if self.window==0{return}
        if !self.tray && !self.smoke{ShowWindow(self.window,SW_RESTORE);alert("Tray unavailable. Use Quit to close.");return}
        DestroyWindow(self.window);
        self.window=0;self.controls.clear();
        for f in self.fonts{DeleteObject(f);}
    }
    unsafe fn control(&mut self,id:i32,text:&str,x:i32,y:i32,w:i32,h:i32,font:usize)->HWND{
        let (class,style)=if id==900{("EDIT",ES_MULTILINE as u32|ES_READONLY as u32|ES_AUTOVSCROLL as u32|WS_VSCROLL|WS_TABSTOP)}
            else if id>900{("STATIC",0x80)}else{("BUTTON",BS_OWNERDRAW as u32|WS_TABSTOP)};
        let c=CreateWindowExW(0,wide(class).as_ptr(),wide(text).as_ptr(),WS_VISIBLE|WS_CHILD|style,
            self.px(x),self.px(y),self.px(w),self.px(h),self.window,id as isize,self.instance,null());
        SendMessageW(c,WM_SETFONT,self.fonts[font] as usize,1);
        self.controls.push(c);
        c
    }
    unsafe fn label(&mut self,id:i32,text:&str,y:i32,font:usize){self.control(id,text,225,y,590,42,font);}
    unsafe fn button(&mut self,id:i32,text:&str,x:i32,y:i32,w:i32){
        let c=self.control(id,text,x,y,w,39,0);
        if id==10+self.page as i32{SetWindowLongPtrW(c,GWLP_USERDATA,1);}
        if (busy() && matches!(id,20..=34|40..=50)) || (id==35 && !busy()) || (journal().exists() && matches!(id,31..=33)){
            EnableWindow(c,0);
        }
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
        for c in self.controls.drain(..){DestroyWindow(c);}
        self.control(901,"//  StretchPilot",23,28,175,41,2);
        self.control(902,"RUST    /    ALPHA  3",26,72,155,20,3);
        for (i,title) in PAGES.iter().enumerate(){self.button(10+i as i32,title,22,116+i as i32*48,168);}
        self.button(70,"Hide in tray",22,404,168);
        self.button(74,"Quit",22,453,168);
        self.label(903,PAGES[self.page],27,2);
        self.label(9010,&STATUS.lock().unwrap().clone(),71,0);
        let p=self.p;
        match self.page{
            0=>{
                self.label(902,"VALORANT    /    BUILT-IN DISPLAY",118,3);
                self.label(903,&p.summary(),145,1);
                self.button(20,"‹   Resolution",225,186,140);self.button(21,"Resolution   ›",373,186,140);
                self.button(22,"−  10%",538,186,125);self.button(23,"+  10%",672,186,125);
                self.label(902,"Desktop after exit     2560 × 1600 at 165 Hz     •     Original brightness",247,0);
                self.label(903,"Start detection before pressing Play in Riot Client. The monitor entry is temporarily disabled during stretch. Your display may blink.",290,0);
                self.button(31,"Check profile",225,354,180);
                self.button(32,"Preview 10 seconds",415,354,202);
                self.button(40,"Save profile",627,354,170);
                self.button(33,"Start detection",225,408,280); self.button(35,"Stop and restore",517,408,280);
                self.label(902,"Ctrl + Alt + F10   /   Emergency stop",468,3);
            }
            1=>{
                self.control(900,"",225,115,585,306,0);self.refresh_log();
                self.button(60,"Copy recent log",225,445,188);
                self.button(61,"Refresh",425,445,126);
                self.label(902,"Review the log before sharing.",493,3);
            }
            2=>{
                self.label(903,if journal().exists(){"Saved display session found"}else{"No recovery pending"},122,1);
                self.label(902,"Close VALORANT before manual recovery. During a live session use Stop and restore or Ctrl + Alt + F10.",170,0);
                self.button(35,"Stop and restore",225,233,216);
                self.button(34,"Recover saved session",453,233,245);
                self.label(902,"If the screen stays black, restart Windows. Keep recovery.json and use version 1.3.0 if recovery still fails.",305,0);
            }
            3=>{
                for (i,(title,v)) in [("Start StretchPilot at sign-in (Windows will ask for approval)",p.login),("Start detection when StretchPilot opens",p.detect),("Open in the notification area",p.hidden),("Check GitHub for stable releases at launch",p.updates)].iter().enumerate(){
                    self.button(41+i as i32,&format!("{}     •     {title}",if *v{"ON"}else{"OFF"}),225,116+i as i32*52,580);
                }
                self.label(902,"Apply saves the current display profile too. Disable sign-in before moving or deleting this portable copy.",338,0);
                self.button(50,"Apply settings",225,408,214);
            }
            _=>{
                self.label(903,"StretchPilot  2.0.0-alpha.3",120,1);
                self.label(902,"Native Windows utility for VALORANT   /   Abid Qayyum",163,0);
                self.label(903,"This portable alpha checks stable release versions. Download updates manually from GitHub Releases.",220,0);
                self.button(62,"Check for updates",225,285,205);
                self.button(63,"Open releases",445,285,185);
                self.label(901,&UPDATE.lock().unwrap().clone(),347,0);
                self.label(902,"Apache License 2.0",440,3);
            }
        }
        InvalidateRect(self.window,null(),1);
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
        if busy() && matches!(id,20..=34|40..=50){return true}
        if matches!(id,20..=23){status("Profile changed   /   Check before starting");}
        match id{
            10..=14=>self.page=id-10,
            20|21=>{
                let n=preferences::PRESETS.len();
                self.p.preset=(self.p.preset+if id==21{1}else{n-1})%n;
            }
            22=>self.p.brightness=self.p.brightness.saturating_sub(10).max(10),
            23=>self.p.brightness=(self.p.brightness+10).min(100),
            31=>work(id,self.p),
            32|33=>{
                if journal().exists(){self.page=2;}
                else if id==33 || confirm(self.window,&format!("Preview {} for ten seconds? The built-in monitor entry will be temporarily disabled.",self.p.summary())){
                    work(id,self.p)
                }
            }
            34=>if !journal().exists(){status("No recovery pending")}else if confirm(self.window,"Restore the saved monitor, desktop and brightness?"){work(id,self.p)},
            35=>if busy(){status("Stopping…");win::stop()},
            40|50=>{
                let old=Settings::load();
                if self.p.detect && (!old.detect || old.preset!=self.p.preset || old.brightness!=self.p.brightness) &&
                    !confirm(self.window,&format!("Start detection automatically for {}? The monitor entry will be temporarily disabled when VALORANT opens.",self.p.summary())){return true}
                let result=(||->Result<()>{
                    if old.login!=self.p.login{preferences::login(self.p.login)?;}
                    if let Err(e)=self.p.save(){
                        if old.login!=self.p.login{let _=preferences::login(old.login);}
                        return Err(e)
                    }
                    Ok(())
                })();
                match result{Ok(())=>status("Profile and settings saved"),Err(e)=>alert(&e)}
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
            70=>{self.hide();return true}
            71=>{self.open();return true}
            72=>{self.menu();return true}
            73=>{self.tray=self.notify(NIM_ADD);if !self.tray{self.open();}return true}
            74=>{
                if busy(){self.quit=true;win::stop();status("Restoring before exit…");}
                else{return false}
            }
            80=>{
                if self.tray{self.notify(NIM_MODIFY);}
                if self.page==1 && self.window!=0{self.refresh_log();}
                if self.window!=0{
                    SetWindowTextW(GetDlgItem(self.window,9010),wide(&STATUS.lock().unwrap()).as_ptr());
                }
                return true
            }
            81=>{if self.page==1 && self.window!=0{self.refresh_log()}return true}
            82=>{if self.page!=4{return true}}
            83=>{
                if self.quit && !journal().exists(){return false}
                self.quit=false;
                if journal().exists(){self.page=2;self.open();}
            }
            85=>{self.open();}
            _=>return true
        }
        self.render();
        true
    }
}
unsafe fn launch(smoke:bool)->Result<()>{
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
    let scale=(GetDpiForSystem() as f64/96.0).min(GetSystemMetrics(SM_CYSCREEN) as f64/650.0).min(GetSystemMetrics(SM_CXSCREEN) as f64/900.0);
    let p=if smoke{Settings::default()}else{Settings::load()};
    let mut app=App{host,window:0,instance,icon,scale,fonts:[0;4],p,page:0,controls:vec![],tray:false,quit:false,smoke};
    status("Standby   /   Start before pressing Play");
    if smoke{
        for _ in 0..2{
            app.open();
            guard(app.window!=0,"Dashboard window missing")?;
            for page in 0..5{
                app.action(10+page);
                UpdateWindow(app.window);
                guard(app.controls.len()>=12 && !app.controls.contains(&0),"Missing dashboard control")?;
            }
            app.action(10);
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
    log("StretchPilot Rust 2.0.0-alpha.3");
    if journal().exists(){
        app.page=2;status("Recovery pending   /   Close VALORANT first");app.open();
    }else{
        if !p.hidden || !app.tray{app.open();}
        if p.detect{work(33,p);}
    }
    if p.updates{check_update();}
    let mut msg:MSG=zeroed();
    while GetMessageW(&mut msg,0,0,0)>0{
        if msg.hwnd==host && msg.message==ACTION{
            if !app.action(msg.wParam){break}
        }else if app.window==0 || IsDialogMessageW(app.window,&msg)==0{
            TranslateMessage(&msg);DispatchMessageW(&msg);
        }
    }
    win::stop();
    while busy(){pause(50);}
    app.notify(NIM_DELETE);
    app.smoke=true;app.hide();DestroyWindow(host);
    Ok(())
}
pub fn run(smoke:bool)->Result<()>{
    fs::create_dir_all(root()).map_err(|e|e.to_string())?;
    unsafe{
        if !smoke && IsUserAnAdmin()==0{
            use std::os::windows::ffi::OsStrExt;
            let exe:Vec<u16>=std::env::current_exe().map_err(|e|e.to_string())?.as_os_str().encode_wide().chain(Some(0)).collect();
            guard(ShellExecuteW(0,wide("runas").as_ptr(),exe.as_ptr(),null(),null(),SW_SHOWNORMAL)>32,"Administrator approval required for monitor recovery.")?;
            return Ok(())
        }
        launch(smoke)
    }
}
