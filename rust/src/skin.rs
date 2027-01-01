// All geometry is in logical pixels. Each frame is composed off-screen once.
// Native button handles remain alive across navigation for keyboard and focus.
use crate::{LABEL,VERSION};
use super::{STATUS,UPDATE,BG,WHITE,GOLD,guard,Result};
use crate::preferences::{Settings,PRESETS,wide};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::{Controls::DRAWITEMSTRUCT,WindowsAndMessaging::*}};
use std::{cell::Cell,mem::zeroed};

const SIDE:u32=0x161616;
const MUTED:u32=0xb4b4b4;
const CARD:u32=0x1b1b1b;
const FOOT:u32=0x131313;
const LINE:u32=0x303030;
pub const NAV:[&str;6]=["Display","Guide","Activity","Recovery","Settings","About"];
const TITLES:[&str;6]=["Your VALORANT display","How to play","Activity log","Display recovery","Startup and detection","About StretchPilot"];
#[derive(Clone,Copy)]
pub struct Scene{
    pub page:usize,pub fonts:[HFONT;6],pub scale:f64,pub prefs:Settings,pub icon:HICON,
    pub active:bool,pub pending:bool,
}
thread_local! {pub static SCENE:Cell<Option<Scene>>=const{Cell::new(None)};}
// Where the page shows the status text and the profile, in logical pixels.
pub const STATUS_AREAS:[[i32;4];2]=[[231,416,242,69],[212,561,323,47]];
const IN_GAME:[i32;4]=[231,309,248,33];
const PERCENT:[i32;4]=[914,310,62,27];
pub fn affected(old:Settings,new:Settings)->(Vec<i32>,Vec<[i32;4]>){
    let (mut controls,mut areas)=(vec![],vec![]);
    if old.preset!=new.preset{controls.extend([20,24,25,26,27]);areas.push(IN_GAME);}
    if old.brightness!=new.brightness{controls.push(21);areas.push(PERCENT);}
    let switches=|p:Settings|[p.login,p.detect,p.hidden,p.updates];
    for (i,(a,b)) in switches(old).into_iter().zip(switches(new)).enumerate(){
        if a!=b{controls.push(41+i as i32);}
    }
    (controls,areas)
}
// The page colour behind each button.
pub fn base(id:u32)->u32{
    match id{10..=15|70|74=>SIDE,31|33|35=>FOOT,34|62|63=>CARD,_=>BG}
}
struct Canvas{dc:HDC,s:Scene}
impl Canvas{
    fn p(&self,n:i32)->i32{(n as f64*self.s.scale).round() as i32}
    fn rect(&self,x:i32,y:i32,w:i32,h:i32)->RECT{
        RECT{left:self.p(x),top:self.p(y),right:self.p(x+w),bottom:self.p(y+h)}
    }
    unsafe fn block(&self,x:i32,y:i32,w:i32,h:i32,r:i32,color:u32){
        let rect=self.rect(x,y,w,h);
        self.box_px(rect,r,color,color);
    }
    unsafe fn box_px(&self,r:RECT,radius:i32,fill:u32,border:u32){
        let dc=self.dc;
        let old_b=SelectObject(dc,GetStockObject(DC_BRUSH));
        let old_p=SelectObject(dc,GetStockObject(DC_PEN));
        SetDCBrushColor(dc,fill);SetDCPenColor(dc,border);
        if radius==0{FillRect(dc,&r,GetStockObject(DC_BRUSH));}
        else{RoundRect(dc,r.left,r.top,r.right,r.bottom,self.p(radius*2),self.p(radius*2));}
        SelectObject(dc,old_p);SelectObject(dc,old_b);
    }
    unsafe fn write(&self,text:&str,mut rect:RECT,font:usize,color:u32,flags:u32){
        let old=SelectObject(self.dc,self.s.fonts[font]);
        SetBkMode(self.dc,TRANSPARENT as i32);
        SetTextColor(self.dc,color);
        DrawTextW(self.dc,wide(text).as_ptr(),-1,&mut rect,flags|DT_NOPREFIX|DT_END_ELLIPSIS);
        SelectObject(self.dc,old);
    }
    unsafe fn line(&self,text:&str,x:i32,y:i32,w:i32,h:i32,font:usize,color:u32){
        self.write(text,self.rect(x,y,w,h),font,color,DT_SINGLELINE|DT_VCENTER);
    }
    unsafe fn para(&self,text:&str,x:i32,y:i32,w:i32,h:i32,color:u32){
        self.write(text,self.rect(x,y,w,h),0,color,DT_WORDBREAK);
    }
    unsafe fn page(&self){
        let s=self.s;
        let p=s.prefs;
        let status=STATUS.lock().unwrap().clone();
        self.block(0,0,1026,656,0,BG);
        self.block(0,0,185,656,0,SIDE);
        self.block(184,0,1,656,0,LINE);
        DrawIconEx(self.dc,self.p(20),self.p(26),s.icon,self.p(28),self.p(28),0,0,DI_NORMAL);
        self.line("StretchPilot",55,23,125,32,4,WHITE);
        self.line(&format!("WINDOWS    /    {}",LABEL.to_uppercase()),21,62,158,23,3,MUTED);
        self.line("Single display",23,451,150,22,0,MUTED);
        let state=if s.active{"SERVICE ACTIVE"}else if s.pending{"RECOVERY PENDING"}else{"STANDBY"};
        self.line(state,23,475,158,22,5,GOLD);
        self.line("Abid Qayyum",23,513,146,24,0,WHITE);
        self.line(TITLES[s.page],214,20,765,45,2,WHITE);
        match s.page{
            0=>{
                self.line("Close VALORANT      /      Check your profile      /      Press Play when ready",215,76,762,30,1,GOLD);
                self.line("Display status",215,126,255,28,1,WHITE);
                self.line("VALORANT    /    Laptop stretch",513,126,460,28,1,WHITE);
                self.block(215,166,274,92,9,CARD);
                self.line("Desktop profile",231,177,240,24,0,MUTED);
                self.line("2560 × 1600   /   165 Hz",231,204,248,33,1,WHITE);
                self.block(215,270,274,92,9,CARD);
                self.line("In game",231,282,230,24,0,MUTED);
                let m=PRESETS[p.preset].0;
                self.line(&format!("{} × {}   /   {} Hz",m[0],m[1],m[2]),IN_GAME[0],IN_GAME[1],IN_GAME[2],IN_GAME[3],1,WHITE);
                self.block(215,374,274,120,9,CARD);
                self.line("Latest event",231,385,230,24,0,MUTED);
                let [x,y,w,h]=STATUS_AREAS[0];
                self.para(&status,x,y,w,h,WHITE);
                self.line("Windows must support this resolution at 165 Hz.",514,266,465,25,0,MUTED);
                self.line("Game brightness",514,310,258,27,1,WHITE);
                self.line(&format!("{}%",p.brightness),PERCENT[0],PERCENT[1],PERCENT[2],PERCENT[3],1,GOLD);
                self.para("Stretch temporarily disables the built-in monitor entry. The screen may blink. Your original brightness returns after you exit VALORANT.",514,397,455,70,MUTED);
            }
            1=>{
                for (i,(title,description)) in [
                    ("01    Check the desktop","Close VALORANT. Keep Riot Client open and use only the built-in 2560 × 1600 display at 165 Hz."),
                    ("02    Choose your resolution","Choose a ratio or open the resolution list. Try 2320 × 1600 first. Check the profile before saving."),
                    ("03    Preview for 10 seconds","Adjust brightness and preview the change. The brightness slider can be unavailable until the display returns."),
                    ("04    Start before pressing Play","Wait for Ready, then launch VALORANT. Hide in tray to keep detection running. Click the tray icon to return."),
                    ("05    Exit or recover","Exit VALORANT to restore your desktop. Press Ctrl + Alt + F10 to stop. If recovery is pending, open Recovery.")
                ].iter().enumerate(){
                    let y=85+i as i32*89;
                    self.line(title,215,y,760,26,1,GOLD);
                    self.para(description,215,y+31,752,49,MUTED);
                }
            }
            2=>self.line("Recent events and performance samples. Review before sharing.",215,76,748,26,0,MUTED),
            3=>{
                self.block(215,98,758,188,10,CARD);
                self.line(if s.active{"Detection active"}else if s.pending{"Saved display session found"}else{"No recovery pending"},239,117,670,32,4,WHITE);
                self.para("During a live session, use Stop and restore or Ctrl + Alt + F10. Close VALORANT before manual recovery.",239,162,675,62,MUTED);
                self.para("If the screen stays black, restart Windows. Keep recovery.json and use version 1.3.0 if recovery still fails.",216,324,708,70,MUTED);
            }
            4=>{
                self.line("Choose what happens when StretchPilot opens.",215,76,745,26,0,MUTED);
                self.para("Applying settings also saves your display profile. Windows may ask for administrator approval at sign-in. Disable sign-in before moving this portable copy.",216,409,725,65,MUTED);
            }
            _=>{
                self.block(215,98,758,286,10,CARD);
                self.line(&format!("StretchPilot    /    {VERSION}"),239,119,645,36,4,GOLD);
                self.line("Native Windows utility for VALORANT   /   Abid Qayyum",239,168,680,28,1,WHITE);
                self.para("This portable beta checks stable release versions on GitHub. Updates are installed manually.",239,211,672,54,MUTED);
                self.para(&UPDATE.lock().unwrap().clone(),239,326,692,50,GOLD);
                self.line("Apache License 2.0",215,415,500,28,0,MUTED);
            }
        }
        self.block(185,552,840,105,0,FOOT);
        self.block(185,552,840,1,0,LINE);
        let [x,y,w,h]=STATUS_AREAS[1];
        self.para(&status,x,y,w,h,WHITE);
        self.line("Ctrl + Alt + F10 to stop",212,607,320,24,3,MUTED);
    }
    unsafe fn button(&self,item:&DRAWITEMSTRUCT){
        let id=item.CtlID;
        let disabled=item.itemState&4!=0;
        let down=item.itemState&1!=0;
        let nav=(10..16).contains(&id);
        let mut r=item.rcItem;
        let mut text=[0u16;256];
        let len=GetWindowTextW(item.hwndItem,text.as_mut_ptr(),256);
        let label=String::from_utf16_lossy(&text[..len as usize]);
        let active=nav && id==10+self.s.page as u32 ||
            (24..=27).contains(&id) && [25,26,25,27,24][self.s.prefs.preset]==id;
        let primary=matches!(id,33|34|50);
        let base=base(id);
        self.box_px(r,0,base,base);
        let fill=if disabled{0x1d1d1d}else if down && !nav{0x404040}else if primary{GOLD}else if active{0x292929}
            else if nav || id==74 || id==21{base}else if id==20{0x121212}else{0x232323};
        let fg=if disabled{0x888888}else if primary{BG}else if active{GOLD}else if nav || id==74{0xc6c6c6}else{WHITE};
        self.box_px(r,7,fill,if id==20{0x505050}else if active && !nav{GOLD}else{fill});
        if id==21{
            let track=(r.bottom/2)-self.p(2);
            let pad=self.p(9);
            let knob=pad+(r.right-2*pad)*(self.s.prefs.brightness as i32-10)/90;
            let color=if disabled{0x666666}else{GOLD};
            self.box_px(RECT{left:pad,right:r.right-pad,top:track,bottom:track+self.p(4)},2,0x404040,0x404040);
            if knob>pad{self.box_px(RECT{left:pad,right:knob,top:track,bottom:track+self.p(4)},2,color,color);}
            self.box_px(RECT{left:knob-self.p(7),right:knob+self.p(7),top:track-self.p(5),bottom:track+self.p(9)},7,color,color);
        }else{
            let left=nav || id==20 || (41..=44).contains(&id);
            if left{r.left+=self.p(14);}
            if id==20{
                r.right-=self.p(14);
                self.write("165 Hz      ▾",r,0,fg,DT_RIGHT|DT_SINGLELINE|DT_VCENTER);
                r.right-=self.p(25);
            }
            if (41..=44).contains(&id){
                let p=self.s.prefs;
                let on=[p.login,p.detect,p.hidden,p.updates][(id-41) as usize];
                let x=r.right-self.p(62);
                let y=r.bottom/2-self.p(11);
                let color=if on{GOLD}else{0x494949};
                self.box_px(RECT{left:x,top:y,right:x+self.p(42),bottom:y+self.p(22)},11,color,color);
                let k=x+self.p(if on{23}else{3});
                self.box_px(RECT{left:k,top:y+self.p(3),right:k+self.p(16),bottom:y+self.p(19)},8,BG,BG);
                r.right=x-self.p(8);
            }
            self.write(&label,r,if primary || nav || id==20{1}else{0},fg,DT_SINGLELINE|DT_VCENTER|if left{DT_LEFT}else{DT_CENTER});
        }
        if item.itemState&16!=0 && item.itemState&0x200==0{
            let mut focus=item.rcItem;
            InflateRect(&mut focus,-3,-3);DrawFocusRect(self.dc,&focus);
        }
    }
}
// Compose off screen, then show the result in one step.
unsafe fn buffered(out:HDC,r:&RECT,compose:impl FnOnce(HDC)){
    let (w,h)=(r.right-r.left,r.bottom-r.top);
    if w<=0 || h<=0{return}
    let dc=CreateCompatibleDC(out);
    let bmp=CreateCompatibleBitmap(out,w,h);
    let old=SelectObject(dc,bmp);
    SetViewportOrgEx(dc,-r.left,-r.top,std::ptr::null_mut());
    compose(dc);
    BitBlt(out,r.left,r.top,w,h,dc,r.left,r.top,SRCCOPY);
    SelectObject(dc,old);DeleteObject(bmp);DeleteDC(dc);
}
pub unsafe fn draw(item:&DRAWITEMSTRUCT){
    if let Some(s)=SCENE.get(){buffered(item.hDC,&item.rcItem,|dc|Canvas{dc,s}.button(item));}
}
pub unsafe fn paint(h:HWND){
    let mut ps=zeroed();
    let out=BeginPaint(h,&mut ps);
    if let Some(s)=SCENE.get(){buffered(out,&ps.rcPaint,|dc|Canvas{dc,s}.page());}
    EndPaint(h,&ps);
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn a_profile_change_only_affects_what_shows_it(){
        let p=Settings::default();
        let with=|edit:fn(&mut Settings)|{let mut new=p;edit(&mut new);affected(p,new)};
        assert_eq!(affected(p,p),(vec![],vec![]));
        assert_eq!(with(|p|p.brightness=35),(vec![21],vec![PERCENT]));
        assert_eq!(with(|p|p.preset=3),(vec![20,24,25,26,27],vec![IN_GAME]));
        assert_eq!(with(|p|p.login=!p.login).0,[41]);
        assert_eq!(with(|p|p.updates=!p.updates).0,[44]);
    }
    #[test] fn nothing_is_cleared_to_a_light_colour(){
        for id in 0..1000{assert!(base(id).to_le_bytes().iter().all(|&c|c<0x20),"{id}");}
    }
}

// CI runs this only on the default profile in a fresh temporary directory.
// Compose the same GDI controls without capturing any desktop pixels.
pub unsafe fn sample(window:HWND)->Result<()>{
    let mut r=zeroed();
    GetClientRect(window,&mut r);
    let dc=CreateCompatibleDC(0);
    let mut info:BITMAPINFO=zeroed();
    info.bmiHeader.biSize=std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth=r.right;
    info.bmiHeader.biHeight= -r.bottom;
    info.bmiHeader.biPlanes=1;
    info.bmiHeader.biBitCount=32;
    let mut data=std::ptr::null_mut();
    let bmp=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&mut data,0,0);
    guard(bmp!=0 && !data.is_null(),"Cannot render test sample")?;
    let old=SelectObject(dc,bmp);
    Canvas{dc,s:SCENE.get().unwrap()}.page();
    let mut child=GetWindow(window,GW_CHILD);
    while child!=0{
        if IsWindowVisible(child)!=0{
            let mut origin=POINT{x:0,y:0};
            MapWindowPoints(child,window,&mut origin,1);
            let saved=SaveDC(dc);
            SetViewportOrgEx(dc,origin.x,origin.y,std::ptr::null_mut());
            SendMessageW(child,WM_PRINTCLIENT,dc as usize,4);
            RestoreDC(dc,saved);
        }
        child=GetWindow(child,GW_HWNDNEXT);
    }
    GdiFlush();
    let raw=std::slice::from_raw_parts(data as *const u8,(r.right*r.bottom*4) as usize);
    let path=crate::root().join(format!("screen-{}-{}.raw",r.right,r.bottom));
    let result=std::fs::write(path,raw).map_err(|e|e.to_string());
    SelectObject(dc,old);DeleteObject(bmp);DeleteDC(dc);
    result
}
