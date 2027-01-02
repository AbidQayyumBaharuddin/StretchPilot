// All geometry is in logical pixels. Each frame is composed off-screen once.
// Native button handles remain alive across navigation for keyboard and focus.
use crate::{LABEL,VERSION};
use super::{STATUS,TROUBLE,UPDATE,AVAILABLE,KEYS,BG,WHITE,guard,Result};
use crate::{extras,Mode,preferences::{Settings,PRESETS,RATIOS,TOO_NARROW,fits,listed,native,ratio,too_narrow,wide}};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::{Controls::{DRAWITEMSTRUCT,MEASUREITEMSTRUCT,ODT_MENU},WindowsAndMessaging::*}};
use std::{cell::Cell,mem::zeroed};

const SIDE:u32=0x161616;
const MUTED:u32=0xb4b4b4;
pub const CARD:u32=0x1b1b1b;
const FOOT:u32=0x131313;
const LINE:u32=0x303030;
const PILL:u32=0x2b2b2b;
const WARNING:u32=0x5a8cff;
const OUTLINE:u32=0x9a9a9a;
// The ratio buttons, 24 to 27.
pub const BUTTONS:[&str;4]=["16 : 9","1.45 : 1","3 : 2","4 : 3"];
pub const NAV:[&str;6]=["Display","Guide","Activity","Recovery","Settings","About"];
const TITLES:[&str;6]=["Your VALORANT display","How to play","Activity log","Display recovery","Startup and detection","About StretchPilot"];
#[derive(Clone,Copy)]
pub struct Scene{
    pub page:usize,pub fonts:[HFONT;6],pub scale:f64,pub prefs:Settings,pub icon:HICON,
    pub active:bool,pub pending:bool,
    // Whether Windows has the chosen resolution.
    pub offered:bool,
    pub unusable:Option<&'static str>,
}
thread_local! {pub static SCENE:Cell<Option<Scene>>=const{Cell::new(None)};}
// Where the page shows the status text and the profile, in logical pixels.
pub const STATUS_AREAS:[[i32;4];2]=[[231,416,242,69],[212,561,323,47]];
const IN_GAME:[i32;4]=[231,309,248,33];
const PERCENT:[i32;4]=[914,310,62,27];
const NOTE:[i32;4]=[514,264,462,38];
pub fn affected(old:Settings,new:Settings)->(Vec<i32>,Vec<[i32;4]>){
    let (mut controls,mut areas)=(vec![],vec![]);
    if old.mode()!=new.mode(){controls.extend([20,24,25,26,27]);areas.extend([IN_GAME,NOTE]);}
    if old.brightness!=new.brightness{controls.push(21);areas.push(PERCENT);}
    if old.keep_brightness!=new.keep_brightness{areas.push(PERCENT);}
    if old.disable_stretch!=new.disable_stretch{areas.push(NOTE);}
    for id in SWITCHES{
        if switched(id,old)!=switched(id,new){controls.push(id as i32);}
    }
    (controls,areas)
}
// Controls drawn as a switch. 51 belongs to the appearance and not to the profile.
const SWITCHES:[u32;8]=[28,41,42,43,44,45,46,48];
fn switched(id:u32,p:Settings)->bool{
    match id{
        28=>!p.keep_brightness,41=>p.login,42=>p.detect,43=>p.hidden,44=>p.updates,
        45=>!p.disable_stretch,46=>!p.poll,48=>!p.taskbar,
        _=>extras::system(),
    }
}
// The text of a control is for screen readers too. These parts are spoken but not drawn.
pub const SIZE:&str="Resolution ";
const ON:&str=", on";
const OFF:&str=", off";
pub fn spoken(id:u32,p:Settings)->Option<String>{
    match id{
        21=>Some(format!(", {}%",p.brightness)),
        _ if id==51 || SWITCHES.contains(&id)=>Some(if switched(id,p){ON}else{OFF}.into()),
        _=>None
    }
}
pub fn drawn(text:&str)->&str{
    let text=text.strip_prefix(SIZE).unwrap_or(text);
    text.split_once(", ").map_or(text,|(name,_)|name)
}
// The page colour behind each button.
pub fn base(id:u32)->u32{
    match id{10..=15|70|74|75=>SIDE,31|33|35=>FOOT,29|34|62..=64=>CARD,_=>BG}
}
// The GitHub mark as Bezier curves, in hundredths of a 16 x 16 square.
const GITHUB:[(i32,i32);76]=[
    (800,0),(1242,0),(1600,358),(1600,800),(1600,1144),(1381,1449),(1055,1559),(1015,1567),(1000,1542),(1000,1521),(1000,1494),(1001,1408),
    (1001,1301),(1001,1226),(976,1178),(947,1153),(1125,1133),(1312,1065),(1312,758),(1312,670),(1281,599),(1230,543),(1238,523),(1266,441),
    (1222,331),(1222,331),(1155,309),(1002,413),(938,395),(870,386),(802,386),(734,386),(666,395),(602,413),(449,310),(382,331),(382,331),(338,441),
    (366,523),(374,543),(323,599),(292,671),(292,758),(292,1064),(478,1133),(656,1153),(633,1173),(612,1208),(605,1260),(559,1281),(444,1315),
    (372,1194),(357,1170),(312,1111),(249,1112),(182,1113),(222,1150),(250,1165),(284,1184),(323,1255),(332,1278),(348,1323),(400,1409),(601,1372),
    (601,1439),(602,1502),(602,1521),(602,1542),(587,1566),(547,1559),(220,1450),(0,1144),(0,800),(0,358),(358,0),(800,0),
];
// Around the slider when the keyboard is used: the accent, well below its full strength.
fn halo(accent:u32)->u32{
    let [b,g,r,_]=accent.to_le_bytes().map(|c|(c as u32*45/100+6) as u8);
    u32::from_le_bytes([b,g,r,0])
}
// Why the settings of a page are greyed out.
fn locked(s:&Scene)->Option<&'static str>{
    if s.active{Some("Press Stop and restore before you change anything here.")}
    else if s.pending{Some("Open Recovery first. Until then nothing can be changed here.")}
    else if super::installing(){Some("An update is being installed. Nothing can be changed meanwhile.")}
    else{None}
}
// A radius for circles and round ends: never more than half the shape.
const FULL:i32=999;
// The size of the logo that is loaded for the page.
pub const LOGO:i32=128;
// One pixel of a rounded shape, with its colour already multiplied by its opacity, as GdiAlphaBlend wants it.
fn edge([x,y]:[i32;2],[w,h]:[i32;2],radius:f64,fill:Option<u32>,border:u32,line:i32)->u32{
    // How far the centre of the pixel is outside the edge.
    let beyond=|at:i32,size:i32|(at as f64+0.5-size as f64/2.0).abs()-size as f64/2.0+radius;
    let (dx,dy)=(beyond(x,w),beyond(y,h));
    let outside=dx.max(0.0).hypot(dy.max(0.0))+dx.max(dy).min(0.0)-radius;
    let covered=|d:f64|(0.5-d).clamp(0.0,1.0);
    let inner=covered(outside+line as f64);
    let ring=covered(outside)-inner;
    let (fill,inner)=fill.map_or((0,0.0),|color|(color,inner));
    let [r,g,b,_]=std::array::from_fn(|i|(fill.to_le_bytes()[i] as f64*inner+border.to_le_bytes()[i] as f64*ring).round() as u8);
    u32::from_le_bytes([b,g,r,((inner+ring)*255.0).round() as u8])
}
// One pixel of a square picture that is shown smaller. Pixels that are only partly inside count partly.
fn average(from:&[[u8;4]],big:usize,size:usize,i:usize)->[u8;4]{
    let step=big as f64/size as f64;
    let span=|n:usize|{
        let (start,end)=(n as f64*step,(n+1) as f64*step);
        (start as usize..(end.ceil() as usize).min(big)).map(move |k|(k,(end.min(k as f64+1.0)-start.max(k as f64)).max(0.0)))
    };
    let mut sum=[0.0;4];
    for (y,down) in span(i/size){for (x,across) in span(i%size){
        for (total,part) in sum.iter_mut().zip(from[y*big+x]){*total+=part as f64*down*across;}
    }}
    sum.map(|total|(total/(step*step)).round() as u8)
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
        if radius==0{self.flat(r.left,r.top,r.right,r.bottom,fill);}
        else{self.round(r,radius,Some(fill),border,1);}
    }
    unsafe fn flat(&self,left:i32,top:i32,right:i32,bottom:i32,color:u32){
        if left>=right || top>=bottom{return}
        SetDCBrushColor(self.dc,color);
        FillRect(self.dc,&RECT{left,top,right,bottom},GetStockObject(DC_BRUSH));
    }
    // GDI does not smooth edges. So the corners are a small picture in which every pixel of the
    // edge is as opaque as the shape covers it. The straight parts between them need no smoothing.
    unsafe fn round(&self,r:RECT,radius:i32,fill:Option<u32>,border:u32,line:i32){
        let (w,h)=(r.right-r.left,r.bottom-r.top);
        if w<=0 || h<=0{return}
        let radius=(radius as f64*self.s.scale).min(w.min(h) as f64/2.0);
        let corner=2*radius.ceil() as i32+2;
        let (tw,th)=(w.min(corner),h.min(corner));
        // Each corner takes half of the picture.
        let (x,y)=(tw/2,th/2);
        let (right,bottom)=(r.right-(tw-x),r.bottom-(th-y));
        if let Some(fill)=fill{
            self.flat(r.left+x,r.top+line,right,r.bottom-line,fill);
            self.flat(r.left+line,r.top+y,r.left+x,bottom,fill);
            self.flat(right,r.top+y,r.right-line,bottom,fill);
        }
        self.flat(r.left+x,r.top,right,r.top+line,border);
        self.flat(r.left+x,r.bottom-line,right,r.bottom,border);
        self.flat(r.left,r.top+y,r.left+line,bottom,border);
        self.flat(r.right-line,r.top+y,r.right,bottom,border);
        let dc=CreateCompatibleDC(self.dc);
        let mut info:BITMAPINFO=zeroed();
        info.bmiHeader.biSize=std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        (info.bmiHeader.biWidth,info.bmiHeader.biHeight)=(tw,-th);
        (info.bmiHeader.biPlanes,info.bmiHeader.biBitCount)=(1,32);
        let mut data=std::ptr::null_mut();
        let bmp=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&mut data,0,0);
        if bmp!=0 && !data.is_null(){
            let pixels=std::slice::from_raw_parts_mut(data as *mut u32,(tw*th) as usize);
            for (i,pixel) in pixels.iter_mut().enumerate(){
                *pixel=edge([i as i32%tw,i as i32/tw],[tw,th],radius,fill,border,line);
            }
            let old=SelectObject(dc,bmp);
            let blend=BLENDFUNCTION{BlendOp:AC_SRC_OVER as u8,BlendFlags:0,SourceConstantAlpha:255,AlphaFormat:AC_SRC_ALPHA as u8};
            for (left,from,w) in [(r.left,0,x),(right,x,tw-x)]{
                for (top,below,h) in [(r.top,0,y),(bottom,y,th-y)]{
                    if w>0 && h>0{GdiAlphaBlend(self.dc,left,top,w,h,dc,from,below,w,h,blend);}
                }
            }
            SelectObject(dc,old);
        }
        DeleteObject(bmp);DeleteDC(dc);
    }
    // Composes a large picture and shows it smaller. Every pixel is the average of the area that it
    // stands for. The scaling of Windows leaves a dark line around bright shapes.
    unsafe fn reduced(&self,x:i32,y:i32,size:i32,big:i32,compose:impl FnOnce(&Canvas)){
        let sheet=|size:i32|{
            let dc=CreateCompatibleDC(self.dc);
            let mut info:BITMAPINFO=zeroed();
            info.bmiHeader.biSize=std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            (info.bmiHeader.biWidth,info.bmiHeader.biHeight)=(size,-size);
            (info.bmiHeader.biPlanes,info.bmiHeader.biBitCount)=(1,32);
            let mut data=std::ptr::null_mut();
            let bmp=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&mut data,0,0);
            (dc,bmp,data as *mut [u8;4],SelectObject(dc,bmp))
        };
        let (from,to)=(sheet(big),sheet(size));
        if !from.2.is_null() && !to.2.is_null(){
            compose(&Canvas{dc:from.0,s:self.s});
            GdiFlush();
            let pixels=std::slice::from_raw_parts(from.2,(big*big) as usize);
            let small=std::slice::from_raw_parts_mut(to.2,(size*size) as usize);
            for (i,pixel) in small.iter_mut().enumerate(){*pixel=average(pixels,big as usize,size as usize,i);}
            BitBlt(self.dc,x,y,size,size,to.0,0,0,SRCCOPY);
        }
        for (dc,bmp,_,old) in [from,to]{SelectObject(dc,old);DeleteObject(bmp);DeleteDC(dc);}
    }
    unsafe fn github(&self,x:i32,y:i32,size:i32,color:u32,back:u32){
        let big=size*4;
        self.reduced(x,y,size,big,|c|{
            c.flat(0,0,big,big,back);
            let points=GITHUB.map(|(x,y)|POINT{x:x*big/1600,y:y*big/1600});
            BeginPath(c.dc);PolyBezier(c.dc,points.as_ptr(),points.len() as u32);EndPath(c.dc);
            let old=SelectObject(c.dc,GetStockObject(DC_BRUSH));
            SetDCBrushColor(c.dc,color);FillPath(c.dc);SelectObject(c.dc,old);
        });
    }
    // From the large picture in the file. Windows would stretch a small one without smoothing.
    unsafe fn logo(&self,x:i32,y:i32,size:i32,back:u32){
        self.reduced(x,y,size,LOGO,|c|{
            c.flat(0,0,LOGO,LOGO,back);
            DrawIconEx(c.dc,0,0,self.s.icon,LOGO,LOGO,0,0,DI_NORMAL);
        });
    }
    unsafe fn outline(&self,r:RECT,radius:i32,color:u32){
        self.round(r,radius,None,color,self.p(1).max(1));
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
    unsafe fn width(&self,text:&str,font:usize)->i32{
        let old=SelectObject(self.dc,self.s.fonts[font]);
        let mut r=zeroed();
        DrawTextW(self.dc,wide(text).as_ptr(),-1,&mut r,DT_SINGLELINE|DT_CALCRECT|DT_NOPREFIX);
        SelectObject(self.dc,old);
        r.right
    }
    unsafe fn pill(&self,text:&str,x:i32,y:i32,w:i32,h:i32,color:u32){
        self.block(x,y,w,h,FULL,PILL);
        self.write(text,self.rect(x,y,w,h),3,color,DT_SINGLELINE|DT_VCENTER|DT_CENTER);
    }
    unsafe fn size(&self,m:Mode,[x,y,w,h]:[i32;4]){
        self.line(&format!("{} × {}",m[0],m[1]),x,y,w-70,h,1,WHITE);
        self.pill(&format!("{} Hz",m[2]),x+w-66,y+5,60,23,MUTED);
    }
    // One row of the resolution menu.
    unsafe fn row(&self,item:&DRAWITEMSTRUCT,row:&Row){
        let mut r=item.rcItem;
        self.box_px(r,0,CARD,CARD);
        let (left,right)=(r.left+self.p(14),r.right-self.p(14));
        if row.choice.is_some() && item.itemState&1!=0{
            self.box_px(RECT{left:r.left+self.p(5),top:r.top+1,right:r.right-self.p(5),bottom:r.bottom-1},6,0x383838,0x383838);
        }
        let chosen=item.itemState&8!=0;
        if chosen{
            let (x,y,d)=(left+self.p(3),(r.top+r.bottom)/2,self.p(3));
            self.box_px(RECT{left:x-d,top:y-d,right:x+d+1,bottom:y+d+1},FULL,extras::accent(),extras::accent());
        }
        let heading=row.choice.is_none() && !row.empty;
        if heading && !row.first{self.box_px(RECT{left,top:r.top+self.p(3),right,bottom:r.top+self.p(3)+1},0,LINE,LINE);}
        if heading{r.top+=self.p(6);}
        r.left=left+if heading{0}else{self.p(16)};r.right=right;
        let flags=DT_SINGLELINE|DT_VCENTER;
        self.write(&row.title,r,if heading{1}else{0},if heading || chosen{extras::label()}else if row.empty{0x888888}else{WHITE},flags);
        self.write(row.note,r,3,if row.warn{WARNING}else{MUTED},flags|DT_RIGHT);
    }
    unsafe fn page(&self){
        let s=self.s;
        let p=s.prefs;
        // The colour itself, and a readable version of it for text on the dark page.
        let (accent,bright)=(extras::accent(),extras::label());
        let status=STATUS.lock().unwrap().clone();
        self.block(0,0,1026,656,0,BG);
        self.block(0,0,185,656,0,SIDE);
        self.block(184,0,1,656,0,LINE);
        self.logo(self.p(20),self.p(26),self.p(28),SIDE);
        self.line("StretchPilot",55,23,125,32,4,WHITE);
        self.pill(LABEL,21,62,58,23,bright);
        self.line("for Windows",88,62,90,23,3,MUTED);
        self.line("Single display",23,451,150,22,0,MUTED);
        let state=if s.active{"SERVICE ACTIVE"}else if s.pending{"RECOVERY PENDING"}else{"STANDBY"};
        self.line(state,23,475,158,22,5,bright);
        self.line(TITLES[s.page],214,20,765,45,2,WHITE);
        match s.page{
            0=>{
                let mut x=self.p(215);
                let (y,d)=(self.p(79),self.p(24));
                for (number,step) in [("1","Close VALORANT"),("2","Check your profile"),("3","Press Play when ready")]{
                    let circle=RECT{left:x,top:y,right:x+d,bottom:y+d};
                    self.box_px(circle,FULL,accent,accent);
                    self.write(number,circle,5,extras::ink(),DT_SINGLELINE|DT_VCENTER|DT_CENTER);
                    x+=d+self.p(9);
                    let w=self.width(step,1);
                    self.write(step,RECT{left:x,top:y,right:x+w,bottom:y+d},1,WHITE,DT_SINGLELINE|DT_VCENTER);
                    x+=w+self.p(30);
                }
                self.line("Display status",215,126,255,28,1,WHITE);
                self.line("Game resolution",513,126,460,28,1,WHITE);
                self.block(215,166,274,92,9,CARD);
                self.line("Desktop profile",231,177,135,24,0,MUTED);
                let shown=|m:Mode,[x,y,w,h]:[i32;4]|if s.unusable.is_none(){self.size(m,[x,y,w,h])}else{self.line("Not usable",x,y,w,h,1,MUTED)};
                shown(crate::desktop(),[231,204,248,33]);
                self.block(215,270,274,92,9,CARD);
                self.line("In game",231,282,230,24,0,MUTED);
                let m=p.mode();
                shown(m,IN_GAME);
                self.block(215,374,274,120,9,CARD);
                self.line("Latest event",231,385,230,24,0,MUTED);
                let [x,y,w,h]=STATUS_AREAS[0];
                self.para(&status,x,y,w,h,WHITE);
                let (note,color)=if let Some(reason)=s.unusable{(reason,WARNING)}
                    else if p.disable_stretch{("Laptop stretch is off. Turn it on in Settings.",WARNING)}
                    else if !s.offered{("Not available at your desktop size and refresh rate.",WARNING)}
                    else if too_narrow(m){(TOO_NARROW,WARNING)}
                    else if native(m){("This is your desktop resolution. Nothing is stretched.",MUTED)}
                    else{("Available at your desktop refresh rate.",MUTED)};
                self.para(note,NOTE[0],NOTE[1],NOTE[2],NOTE[3],color);
                let light=if p.keep_brightness{"Off".into()}else{format!("{}%",p.brightness)};
                self.line(&light,PERCENT[0],PERCENT[1],PERCENT[2],PERCENT[3],1,bright);
                self.para(locked(&s).unwrap_or("Stretch temporarily disables the built-in monitor entry. The screen may blink. If you set brightness here, the original level returns after play."),514,397,455,70,MUTED);
            }
            1=>{
                for (i,(title,description)) in [
                    ("01    Check the desktop","Close VALORANT. Keep Riot Client open and use only the built-in display at its normal resolution and refresh rate."),
                    ("02    Choose your resolution","Choose a ratio or open the resolution list. Use + Mode to enter another size. Check the profile before saving."),
                    ("03    Preview for 10 seconds","Adjust brightness and preview the change. The slider in Windows can be unavailable until the display returns."),
                    ("04    Start before pressing Play","Wait for Ready, then launch VALORANT. Hide in tray to keep detection running. Click the tray icon to return."),
                    ("05    Exit or recover","Exit VALORANT to restore your desktop. Press Ctrl + Alt + F10 to restore it at once and stop detection. If recovery is pending, open Recovery.")
                ].iter().enumerate(){
                    let y=85+i as i32*89;
                    self.line(title,215,y,760,26,1,bright);
                    self.para(description,215,y+31,752,49,MUTED);
                }
            }
            2=>self.line("Recent events and performance samples. Review before sharing.",215,76,748,26,0,MUTED),
            3=>{
                self.block(215,98,758,188,10,CARD);
                self.line(if s.active && s.pending{"Display session active"}else if s.active{"Detection active"}else if s.pending{"Saved display session found"}else{"No recovery pending"},239,117,670,32,4,WHITE);
                let trouble=TROUBLE.lock().unwrap().clone();
                let (text,color)=if s.active{("To end a live session, use Stop and restore or Ctrl + Alt + F10.",MUTED)}
                    else if !s.pending{("After a crash or a restart, restore the display here. Stop and restore or Ctrl + Alt + F10 end a live session.",MUTED)}
                    else if trouble.is_empty(){("Close VALORANT and wait a few seconds. If this does not disappear by itself, press Recover saved session.",MUTED)}
                    else{(trouble.as_str(),WHITE)};
                self.para(text,239,162,710,62,color);
                self.para("If the screen stays black, restart Windows, then return here.",216,299,728,38,MUTED);
                self.line("Custom resolution     ·     Width × height",215,342,735,35,1,bright);
                self.outline(self.rect(215,389,174,40),7,LINE);
                self.para("Use mode selects a Windows resolution. Adding a mode on AMD changes the driver list for all users and saves an undo backup. Restart Windows after adding or undoing a mode.",215,453,754,85,MUTED);
            }
            4=>{
                self.line(locked(&s).unwrap_or("Choose what happens when StretchPilot opens."),215,76,745,26,0,MUTED);
                self.outline(self.rect(408,337,132,42),7,LINE);
                self.para(if super::installed(){"Applying settings also saves your display profile. At sign-in, Task Scheduler opens StretchPilot as administrator without asking."}
                    else{"Applying settings also saves your display profile. Windows asks for administrator approval at each sign-in. Turn off sign-in before you move this portable copy."},216,409,725,65,MUTED);
            }
            _=>{
                self.block(215,98,758,286,10,CARD);
                self.line(&format!("StretchPilot {VERSION}"),239,119,645,36,4,bright);
                self.line("Native Windows utility for VALORANT by Abid Qayyum",239,168,680,28,1,WHITE);
                self.para("Check for stable releases on GitHub. Installed copies can verify and run an update. For portable copies, open Releases.",239,211,672,54,MUTED);
                let mut update=UPDATE.lock().unwrap().clone();
                if s.active && AVAILABLE.lock().unwrap().is_some(){update=format!("{}. Press Stop and restore before you install it.",update.trim_end_matches('.'));}
                self.para(&update,239,326,692,50,bright);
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
        let (accent,ink)=(extras::accent(),extras::ink());
        let disabled=item.itemState&4!=0;
        let down=item.itemState&1!=0;
        let nav=(10..16).contains(&id);
        let mut r=item.rcItem;
        let mut text=[0u16;256];
        let len=GetWindowTextW(item.hwndItem,text.as_mut_ptr(),256);
        let label=String::from_utf16_lossy(&text[..len as usize]);
        let label=drawn(&label);
        let active=nav && id==10+self.s.page as u32 ||
            (24..=27).contains(&id) && ratio(size(self.s.prefs.mode()))==Some(BUTTONS[id as usize-24]);
        let primary=matches!(id,33|34|50);
        let base=base(id);
        let focus=item.itemState&16!=0 && KEYS.load(std::sync::atomic::Ordering::Relaxed);
        self.box_px(r,0,base,base);
        // Nothing to recover is the normal case, so this one has to stay easy to find.
        let waiting=disabled && id==34;
        let fill=if waiting{0x303030}else if disabled{0x1d1d1d}else if down && !nav{0x404040}else if primary{accent}else if active{0x292929}
            else if nav || matches!(id,21|74|75){base}else if id==20{0x121212}else{0x232323};
        let fg=if waiting{0xb0b0b0}else if disabled{0x888888}else if primary{ink}else if active{extras::label()}else if nav || id==74{0xc6c6c6}else{WHITE};
        self.box_px(r,7,fill,if id==20 || waiting{0x505050}else if active && !nav{accent}else{fill});
        if id==21{
            let track=(r.bottom/2)-self.p(2);
            let pad=self.p(9);
            let knob=pad+(r.right-2*pad)*(self.s.prefs.brightness as i32-10)/90;
            let color=if disabled{0x666666}else{accent};
            self.box_px(RECT{left:pad,right:r.right-pad,top:track,bottom:track+self.p(4)},FULL,0x404040,0x404040);
            if knob>pad{self.box_px(RECT{left:pad,right:knob,top:track,bottom:track+self.p(4)},FULL,color,color);}
            if focus{self.box_px(RECT{left:knob-self.p(11),right:knob+self.p(11),top:track-self.p(9),bottom:track+self.p(13)},FULL,halo(accent),halo(accent));}
            self.box_px(RECT{left:knob-self.p(7),right:knob+self.p(7),top:track-self.p(5),bottom:track+self.p(9)},FULL,color,color);
        }else{
            if id==75{
                let size=self.p(18);
                self.github(r.left+self.p(9),r.top+(r.bottom-r.top-size)/2,size,WHITE,fill);
                r.left+=self.p(21);
            }
            let toggle=id==51 || SWITCHES.contains(&id);
            let left=nav || matches!(id,20|75) || toggle;
            if left{r.left+=self.p(14);}
            if id==20{
                r.right-=self.p(14);
                let hz=if self.s.unusable.is_some(){String::new()}else{format!("{} Hz      ",crate::desktop()[2])};
                self.write(&format!("{hz}▾"),r,0,fg,DT_RIGHT|DT_SINGLELINE|DT_VCENTER);
                r.right-=self.p(25);
            }
            if toggle{
                let on=switched(id,self.s.prefs);
                let x=r.right-self.p(62);
                let y=r.bottom/2-self.p(11);
                let color=if on{accent}else{0x494949};
                self.box_px(RECT{left:x,top:y,right:x+self.p(42),bottom:y+self.p(22)},FULL,color,color);
                let k=x+self.p(if on{23}else{3});
                self.box_px(RECT{left:k,top:y+self.p(3),right:k+self.p(16),bottom:y+self.p(19)},FULL,if on{ink}else{BG},if on{ink}else{BG});
                r.right=x-self.p(8);
            }
            self.write(label,r,if primary || nav || id==20{1}else{0},fg,DT_SINGLELINE|DT_VCENTER|if left{DT_LEFT}else{DT_CENTER});
        }
        if focus && id!=21{
            let mut r=item.rcItem;
            let inset=if primary{self.p(3)}else{0};
            InflateRect(&mut r,-inset,-inset);
            self.outline(r,if primary{5}else{7},if primary{ink}else{OUTLINE});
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
    let Some(s)=SCENE.get() else{return};
    buffered(item.hDC,&item.rcItem,|dc|{
        let canvas=Canvas{dc,s};
        if item.CtlType==ODT_MENU{canvas.row(item,&*(item.itemData as *const Row));}else{canvas.button(item);}
    });
}
// Paints over the light grey frame of the menu, which the app cannot draw otherwise.
pub unsafe fn frame(menu:HWND){
    let (mut outer,mut inner)=(zeroed::<RECT>(),zeroed::<RECT>());
    let mut origin=POINT{x:0,y:0};
    GetWindowRect(menu,&mut outer);GetClientRect(menu,&mut inner);
    MapWindowPoints(menu,0,&mut origin,1);
    OffsetRect(&mut inner,origin.x-outer.left,origin.y-outer.top);
    OffsetRect(&mut outer,-outer.left,-outer.top);
    let dc=GetWindowDC(menu);
    ExcludeClipRect(dc,inner.left,inner.top,inner.right,inner.bottom);
    SetDCBrushColor(dc,CARD);
    FillRect(dc,&outer,GetStockObject(DC_BRUSH));
    ReleaseDC(menu,dc);
}
pub unsafe fn measure(item:&mut MEASUREITEMSTRUCT){
    let Some(s)=SCENE.get() else{return};
    if item.CtlType!=ODT_MENU{return}
    let row=&*(item.itemData as *const Row);
    let canvas=Canvas{dc:0,s};
    item.itemHeight=canvas.p(if row.choice.is_some() || row.empty{28}else{36}) as u32;
    // Windows adds the width of a check mark.
    item.itemWidth=(canvas.p(459)-GetSystemMetrics(SM_CXMENUCHECK)) as u32;
}
// Windows gives the first three fields to screen readers, as drawn rows have no text.
#[repr(C)]
pub struct Row{
    signature:u32,len:u32,text:*const u16,spoken:Vec<u16>,
    title:String,note:&'static str,warn:bool,first:bool,empty:bool,
    // Headings have none.
    pub choice:Option<[u32;2]>,
}
fn size([w,h,..]:Mode)->[u32;2]{[w,h]}
pub fn rows(current:Settings,offered:&[Mode])->Vec<Row>{
    let mut rows=vec![];
    let mut add=|title:String,note:&'static str,warn:bool,empty:bool,choice:Option<[u32;2]>|{
        let spoken=wide(&format!("{title} {note}"));
        rows.push(Row{signature:0xaa0df00d,len:spoken.len() as u32-1,text:spoken.as_ptr(),spoken,title,note,warn,first:rows.is_empty(),empty,choice});
    };
    let m=current.mode();
    for heading in RATIOS{
        let found=listed(heading,offered);
        let narrow=PRESETS.iter().any(|p|p.1==heading && too_narrow(p.0));
        add(heading.into(),match heading{"1.45 : 1"=>"Most stretch VALORANT allows",_ if narrow=>"Black bars likely",_=>""},narrow,false,None);
        if ratio(size(m))==Some(heading) && !(fits(m) && offered.contains(&m)){
            add(format!("{} × {}",m[0],m[1]),"Not available",true,true,None);
        }
        if found.is_empty(){add("None offered by Windows on this screen".into(),"",false,true,None);}
        for [w,h] in found{
            add(format!("{w} × {h}"),if native([w,h,0,0]){"Your desktop"}else{""},false,false,Some([w,h]));
        }
    }
    rows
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
        assert_eq!(with(|p|p.preset=3),(vec![20,24,25,26,27],vec![IN_GAME,NOTE]));
        assert_eq!(with(|p|p.login=!p.login).0,[41]);
        assert_eq!(with(|p|p.updates=!p.updates).0,[44]);
        assert_eq!(with(|p|p.keep_brightness=true),(vec![28],vec![PERCENT]));
        assert_eq!(with(|p|{p.disable_stretch=true;p.detect=true}),(vec![42,45],vec![NOTE]));
        assert_eq!(with(|p|p.taskbar=true).0,[48]);
    }
    #[test] fn switches_and_slider_say_their_state_but_do_not_show_it(){
        let on=Settings{login:true,brightness:40,..Settings::default()};
        let text=|id|spoken(id,on).unwrap();
        assert_eq!((text(41),text(42),text(21)),(", on".into(),", off".into(),", 40%".into()));
        assert!(SWITCHES.into_iter().all(|id|spoken(id,on).is_some()) && spoken(33,on).is_none());
        for (name,label) in [("Event-only detection, off","Event-only detection"),("Brightness, 40%","Brightness"),("Resolution 2320 × 1600","2320 × 1600"),("1.45 : 1","1.45 : 1")]{
            assert_eq!(drawn(name),label);
        }
    }
    #[test] fn a_locked_page_says_what_to_do(){
        let mut s=Scene{page:0,fonts:[0;6],scale:1.0,prefs:Settings::default(),icon:0,active:false,pending:false,offered:true,unusable:None};
        assert_eq!(locked(&s),None);
        s.pending=true;assert!(locked(&s).unwrap().contains("Recovery"));
        s.active=true;assert!(locked(&s).unwrap().contains("Stop"));
    }
    // The dotted rectangle of Windows was visible to mouse users on every control.
    #[test] fn a_control_used_with_the_mouse_looks_like_any_other(){unsafe{
        SCENE.set(Some(Scene{page:0,fonts:[0;6],scale:1.0,prefs:Settings::default(),icon:0,active:false,pending:false,offered:true,unusable:None}));
        let picture=|id:u32,state:u32,keys:bool|{
            KEYS.store(keys,std::sync::atomic::Ordering::Relaxed);
            let dc=CreateCompatibleDC(0);
            let mut info:BITMAPINFO=zeroed();
            (info.bmiHeader.biSize,info.bmiHeader.biWidth,info.bmiHeader.biHeight)=(40,200,40);
            (info.bmiHeader.biPlanes,info.bmiHeader.biBitCount)=(1,32);
            let mut data=std::ptr::null_mut();
            let bmp=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&mut data,0,0);
            assert!(!data.is_null());
            let old=SelectObject(dc,bmp);
            let mut item:DRAWITEMSTRUCT=zeroed();
            (item.CtlID,item.itemState,item.hDC,item.rcItem)=(id,state,dc,RECT{left:0,top:0,right:200,bottom:40});
            draw(&item);
            GdiFlush();
            let pixels=std::slice::from_raw_parts(data as *const u32,200*40).to_vec();
            SelectObject(dc,old);DeleteObject(bmp);DeleteDC(dc);
            pixels
        };
        for id in [10,11,20,21,22,24,31,33,34,40,41,50,62,70,74,75]{
            // 16 is the focus. 0x200 is set while Windows hides its own rectangle.
            for state in [16,16|0x200]{
                assert!(picture(id,state,false)==picture(id,0,false),"{id}");
                assert!(picture(id,state,true)!=picture(id,0,true),"{id}");
            }
        }
        KEYS.store(false,std::sync::atomic::Ordering::Relaxed);
        SCENE.set(None);
    }}
    // Without this, circles and corners look like stairs.
    #[test] fn edges_are_smooth_and_stay_inside(){unsafe{
        let scene=|scale|Scene{page:0,fonts:[0;6],scale,prefs:Settings::default(),icon:0,active:false,pending:false,offered:true,unusable:None};
        const N:i32=64;
        const BACK:u32=0x101010;
        let picture=|compose:&dyn Fn(HDC)|{
            let dc=CreateCompatibleDC(0);
            let mut info:BITMAPINFO=zeroed();
            (info.bmiHeader.biSize,info.bmiHeader.biWidth,info.bmiHeader.biHeight)=(40,N,-N);
            (info.bmiHeader.biPlanes,info.bmiHeader.biBitCount)=(1,32);
            let mut data=std::ptr::null_mut();
            let bmp=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&mut data,0,0);
            let old=SelectObject(dc,bmp);
            Canvas{dc,s:scene(1.0)}.flat(0,0,N,N,BACK);
            compose(dc);
            GdiFlush();
            let pixels=std::slice::from_raw_parts(data as *const u32,(N*N) as usize).iter().map(|p|p&0xffffff).collect::<Vec<_>>();
            SelectObject(dc,old);DeleteObject(bmp);DeleteDC(dc);
            pixels
        };
        for (w,h,radius,scale) in [(24,24,12,1.0),(21,21,7,1.5),(42,22,11,1.75),(43,37,7,1.0),(50,7,2,1.75),(5,5,9,1.0),(1,1,3,1.0)]{
            let r=RECT{left:6,top:5,right:6+w,bottom:5+h};
            let at=|p:&[u32],x:i32,y:i32|p[((5+y)*N+6+x) as usize];
            for (name,fill,border,line) in [("plain",Some(0xffffff),0xffffff,1),("bordered",Some(0x404040),0xffffff,1),("outline",None,0xffffff,2)]{
                let p=picture(&|dc|Canvas{dc,s:scene(scale)}.round(r,radius,fill,border,line));
                let name=format!("{name} {w} x {h}");
                for y in 0..N{for x in 0..N{
                    if !(6..6+w).contains(&x) || !(5..5+h).contains(&y){assert_eq!(p[(y*N+x) as usize],BACK,"{name}: {x} {y}");}
                }}
                // The four corners are the same, and the parts meet without a gap.
                for y in 0..h{for x in 0..w{
                    let here=at(&p,x,y);
                    assert!(here==at(&p,w-1-x,y) && here==at(&p,x,h-1-y),"{name}: {x} {y}");
                }}
                if w<20 || h<20{continue}
                assert_eq!(at(&p,w/2,h/2),fill.unwrap_or(BACK),"{name}");
                // Even the top of a circle is a little round.
                assert!(at(&p,w/2,0)&0xff>0xf0 && at(&p,0,0)==BACK,"{name}");
                let between=p.iter().filter(|&&c|c!=BACK && c!=0xffffff && Some(c)!=fill).count();
                assert!(between>=12,"{name}: {between}");
            }
        }
    }}
    #[test] fn a_smaller_picture_keeps_its_colours(){
        let plain=[[9,200,255,0];128*128];
        for size in [1,28,42,49,128]{for i in 0..size*size{assert_eq!(average(&plain,128,size,i),plain[0],"{size} {i}");}}
        // Half of the middle pixel is white.
        assert_eq!([0,1,2].map(|i|average(&[[0;4],[0;4],[0;4],[255;4],[255;4],[255;4],[0;4],[0;4],[0;4],[255;4],[255;4],[255;4],[0;4],[0;4],[0;4],[255;4],[255;4],[255;4],
            [0;4],[0;4],[0;4],[255;4],[255;4],[255;4],[0;4],[0;4],[0;4],[255;4],[255;4],[255;4],[0;4],[0;4],[0;4],[255;4],[255;4],[255;4]],6,3,i)[0]),[0,128,255]);
    }
    #[test] fn the_menu_lists_every_ratio_and_marks_problems(){
        let offered=[PRESETS[0].0,PRESETS[2].0,PRESETS[6].0,PRESETS[10].0,crate::BASE];
        let text=|preset|rows(Settings{preset,..Settings::default()},&offered).into_iter().map(|r|{
            assert_eq!(r.len as usize,r.spoken.len()-1);
            assert!(r.text==r.spoken.as_ptr());
            format!("{}{}{}|{}",if r.choice.is_some(){"  "}else{""},r.title,if r.warn{" !"}else{""},r.note)
        }).collect::<Vec<_>>();
        let none="None offered by Windows on this screen|";
        assert_eq!(text(0),["5 : 4 !|Black bars likely",none,"4 : 3 !|Black bars likely","  2048 × 1536|","  1024 × 768|",
            "1.45 : 1|Most stretch VALORANT allows","  2320 × 1600|","  1740 × 1200|","3 : 2|",none,
            "16 : 10|","  2560 × 1600|Your desktop","16 : 9|",none]);
        assert!(text(1).contains(&"2400 × 1600 !|Not available".into()));
        // An entered size: missing ones are named, and one that Windows offers is never called missing.
        let entered=|size,offered:&[Mode]|rows(Settings{custom:Some(size),..Settings::default()},offered).iter().filter(|r|r.note=="Not available").count();
        assert_eq!((entered([800,600],&offered),entered([800,600],&[[800,600,165,32]]),entered([2200,1250],&offered)),(1,0,0));
        // A screen whose own size and best stretch are not among PRESETS.
        std::thread::spawn(||{
            crate::select_desktop([2880,1800,120,32]).unwrap();
            let rows=rows(Settings{custom:Some([2610,1800]),..Settings::default()},&[[2880,1800,120,32],[2610,1800,120,32]]);
            let found:Vec<_>=rows.iter().filter(|r|r.choice.is_some() || r.warn && r.empty).map(|r|(r.choice,r.note)).collect();
            assert_eq!(found,[(Some([2610,1800]),""),(Some([2880,1800]),"Your desktop")]);
        }).join().unwrap();
    }
    #[test] fn the_github_mark_is_one_closed_shape(){
        assert_eq!((GITHUB.len()%3,GITHUB[0]),(1,GITHUB[GITHUB.len()-1]));
        assert!(GITHUB.iter().all(|&(x,y)|(0..=1600).contains(&x) && (0..=1600).contains(&y)));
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
