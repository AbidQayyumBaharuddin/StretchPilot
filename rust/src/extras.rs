// Appearance is independent of profiles, startup approval and detection.
use crate::{preferences::patiently, root, Result};
use std::{
    cell::Cell,
    fs::{self, File},
    io::{self, Read, Write},
    mem::{size_of, zeroed},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::FILETIME,
    Graphics::Dwm::DwmGetColorizationColor,
    System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        Threading::{GetCurrentProcess, GetProcessTimes},
    },
    UI::Controls::Dialogs::{
        ChooseColorW, CommDlgExtendedError, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW,
    },
};

// Keep stored colours in RGB order. GDI uses the opposite byte order.
const GOLD: u32 = 0xffbd00;
const fn reverse(rgb: u32) -> u32 {
    rgb.swap_bytes() >> 8
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Theme {
    windows: bool,
    custom: u32,
    details: bool,
}
const DEFAULT: Theme = Theme { windows: false, custom: GOLD, details: false };
thread_local! {
    static THEME: Cell<Theme> = const {Cell::new(DEFAULT)};
    static SMOKE: Cell<bool> = const {Cell::new(false)};
    static ACTIVE: Cell<u32> = const {Cell::new(GOLD)};
    static CONTRAST: Cell<(u32,u32)> = const {Cell::new((0,reverse(GOLD)))};
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Appearance {
    windows: bool,
    hex: String,
    details: bool,
}
fn parse(s: &str) -> Option<u32> {
    let hex = s.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}
fn read(folder: &Path) -> Option<Theme> {
    // Read 1.3 without modifying it. A broken Rust file must not resurrect old settings.
    let file = match File::open(folder.join("appearance-rust.json")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => File::open(folder.join("appearance.json")),
        other => other,
    }.ok()?;
    let mut bytes = Vec::new();
    file.take(4097).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 4096 { return None; }
    let body = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    if body.iter().find(|b| !b" \t\r\n".contains(b)) != Some(&b'{') { return None; }
    let data: Appearance = serde_json::from_slice(body).ok()?;
    Some(Theme { windows: data.windows, custom: parse(&data.hex)?, details: data.details })
}
fn save(folder: &Path, theme: Theme) -> io::Result<()> {
    let data = Appearance { windows: theme.windows, hex: format!("#{:06X}",theme.custom), details: theme.details };
    let draft = folder.join(format!("appearance-{}.tmp",std::process::id()));
    let mut file = File::create_new(&draft)?;
    let result = (|| {
        file.write_all(&serde_json::to_vec_pretty(&data)?)?;
        file.sync_all()?;
        drop(file);
        patiently(||crate::pause(50), ||fs::rename(&draft,folder.join("appearance-rust.json")))
    })();
    if result.is_err() { let _ = fs::remove_file(draft); }
    result
}
pub fn load(smoke: bool) {
    SMOKE.set(smoke);
    THEME.set(if smoke { DEFAULT } else { read(&root()).unwrap_or(DEFAULT) });
    refresh();
}
pub fn refresh() {
    let t = THEME.get();
    let (mut color, mut opaque) = (0,0);
    let rgb = if t.windows && unsafe { DwmGetColorizationColor(&mut color,&mut opaque) } == 0 {
        color & 0xffffff
    } else { t.custom };
    // Painting a dashboard uses the same contrast decision across many controls.
    if ACTIVE.replace(rgb) != rgb {
        let light = luminance(rgb);
        let ink = if light > 0.179 { 0 } else { 0xffffff };
        let label = if light > 0.34 { reverse(rgb) } else { 0xf5f5f5 };
        CONTRAST.set((ink,label));
    }
}
pub fn accent() -> u32 { reverse(ACTIVE.get()) }
pub fn hex() -> String { format!("#{:06X}", ACTIVE.get()) }
pub fn system() -> bool { THEME.get().windows }
pub fn details() -> bool { THEME.get().details }
fn luminance(rgb: u32) -> f64 {
    let linear = |channel: u32| {
        let s = (channel & 255) as f64 / 255.;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126*linear(rgb >> 16) + 0.7152*linear(rgb >> 8) + 0.0722*linear(rgb)
}
pub fn ink() -> u32 { CONTRAST.get().0 }
pub fn label() -> u32 { CONTRAST.get().1 }
fn update(theme: Theme) -> Result<()> {
    if !SMOKE.get() {
        save(&root(),theme).map_err(|e|format!("Could not save appearance. {e}"))?;
    }
    THEME.set(theme);
    refresh();
    Ok(())
}
pub fn use_system(windows: bool) -> Result<()> {
    update(Theme { windows, ..THEME.get() })
}
pub fn set_details(details: bool) -> Result<()> {
    update(Theme { details, ..THEME.get() })
}
pub fn set_hex(text: &str) -> Result<()> {
    let custom = parse(text).ok_or("Enter six hex digits after #, for example #FFBD00.")?;
    update(Theme { windows: false, custom, ..THEME.get() })
}
pub fn choose(owner: isize) -> Result<()> {
    let mut colors = [
        0xffbc09,0xff865a,0xfa6388,0xbf91ff,0x7d98ff,0x5ad8eb,0x60dcab,0xe5e5e5,
        GOLD,THEME.get().custom,0xffffff,0xffffff,0xffffff,0xffffff,0xffffff,0xffffff,
    ].map(reverse);
    let mut dialog = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32, hwndOwner: owner,
        rgbResult: accent(), lpCustColors: colors.as_mut_ptr(), Flags: CC_FULLOPEN | CC_RGBINIT,
        ..unsafe { zeroed() }
    };
    if unsafe { ChooseColorW(&mut dialog) } == 0 {
        let code = unsafe { CommDlgExtendedError() };
        return crate::guard(code == 0,&format!("Colour chooser unavailable ({code})"));
    }
    update(Theme { windows: false, custom: reverse(dialog.rgbResult), ..THEME.get() })
}

// Rust runs the dashboard and the watcher in one process. Exclude the separate
// recovery helper and WMI hosts, and identify the scope and CPU basis explicitly.
static SAMPLING: AtomicBool = AtomicBool::new(false);
pub fn measuring() -> bool { SAMPLING.load(Ordering::Acquire) }
fn sample() -> Option<(u64,usize)> {
    let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    unsafe {
        let process = GetCurrentProcess();
        let (mut start,mut end,mut kernel,mut user) = zeroed();
        let mut mem: PROCESS_MEMORY_COUNTERS_EX = zeroed();
        mem.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        if GetProcessTimes(process,&mut start,&mut end,&mut kernel,&mut user)==0 ||
            K32GetProcessMemoryInfo(process,(&mut mem as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),mem.cb)==0 {
            return None;
        }
        Some((ticks(kernel)+ticks(user),mem.PrivateUsage))
    }
}
fn report(first: u64,last: (u64,usize),elapsed: Duration,cores: usize) -> Option<String> {
    if elapsed.is_zero() || cores==0 {return None}
    let core = last.0.checked_sub(first)? as f64 / 100_000. / elapsed.as_secs_f64();
    Some(format!("App CPU {:.3}% total, {:.3}% of one core. Private memory {:.1} MiB.",
        core / cores as f64,core,last.1 as f64 / 1_048_576.))
}
pub fn measure(done: impl FnOnce(String)+Send+'static) -> Result<()> {
    measure_with(||std::thread::sleep(Duration::from_secs(30)), done)
}
fn measure_with(wait: impl FnOnce()+Send+'static, done: impl FnOnce(String)+Send+'static) -> Result<()> {
    let (base,_) = sample().ok_or("Unable to read app resource usage.")?;
    let start = Instant::now();
    let cores = std::thread::available_parallelism().map_err(|e|e.to_string())?.get();
    crate::guard(!SAMPLING.swap(true,Ordering::AcqRel),"Already measuring app resource usage.")?;
    std::thread::Builder::new().spawn(move || {
        wait();
        let result = sample().and_then(|end|report(base,end,start.elapsed(),cores));
        SAMPLING.store(false,Ordering::Release);
        done(result.unwrap_or_else(||"Unable to read app resource usage.".into()));
    }).map_err(|e| {
        SAMPLING.store(false,Ordering::Release);
        e.to_string()
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;
    #[test]
    fn exact_hex_gdi_and_contrast() {
        load(true);
        assert_eq!((accent(),ink(),label()),(0x00bdff,0,0x00bdff));
        set_hex(" #0011ff ").unwrap();
        assert_eq!((accent(),hex(),ink(),label()),(0xff1100,"#0011FF".into(),0xffffff,0xf5f5f5));
        for bad in ["","#12345","#1234567","123456","#+12345","#ééé","#00$000"] {
            assert!(set_hex(bad).is_err());
            assert_eq!(hex(),"#0011FF");
        }
        set_details(true).unwrap();
        assert!(details() && !system());
        load(true);
        assert!(!details());
    }
    #[test]
    fn legacy_theme_is_imported_and_preserved() {
        let dir = std::env::temp_dir().join(format!("stretchpilot-appearance-{}",std::process::id()));
        fs::create_dir(&dir).unwrap();
        let old = dir.join("appearance.json");
        let bytes = b"\xef\xbb\xbf{\"hex\":\"#ff865A\",\"windows\":true,\"details\":false}\r\n";
        fs::write(&old,bytes).unwrap();
        let initial = read(&dir).unwrap();
        assert_eq!(initial,Theme {custom:0xff865a,windows:true,details:false});
        save(&dir,initial).unwrap();
        save(&dir,DEFAULT).unwrap();
        assert_eq!(read(&dir),Some(DEFAULT));
        assert_eq!(fs::read(&old).unwrap(),bytes);
        let file = dir.join("appearance-rust.json");
        fs::write(&file,b"[]").unwrap();
        assert_eq!(read(&dir),None);
        fs::write(&file,[b' ';4097]).unwrap();
        assert_eq!(read(&dir),None);
        // Nor does one that cannot be opened right now.
        save(&dir,initial).unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        assert_eq!(read(&dir),None);
        drop(held);
        assert_eq!(read(&dir),Some(initial));
        fs::remove_file(file).unwrap();
        fs::remove_file(old).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn cpu_units_and_private_bytes() {
        let span=Duration::from_secs(30);
        let data=(30_000_001,15*1024*1024);
        assert_eq!(report(1,data,span,8).unwrap(),"App CPU 1.250% total, 10.000% of one core. Private memory 15.0 MiB.");
        assert_eq!(report(1,data,Duration::ZERO,8),None);
        assert_eq!(report(1,data,span,0),None);
        assert_eq!(report(data.0+1,data,span,8),None);
        assert!(sample().unwrap().1>0);
    }
    #[test]
    fn measurement_is_nonblocking_and_single_flight() {
        use std::sync::mpsc::channel;
        let (release,blocked) = channel();
        let (result,done) = channel();
        let timeout=Duration::from_secs(5);
        measure_with(move ||blocked.recv_timeout(timeout).unwrap(),move |s|result.send(s).unwrap()).unwrap();
        assert!(measuring());
        assert!(measure(|_|panic!("second sample started")).is_err());
        release.send(()).unwrap();
        assert!(done.recv_timeout(timeout).unwrap().starts_with("App CPU "));
        assert!(!measuring());
    }
}
