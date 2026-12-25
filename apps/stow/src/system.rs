//! Windows integration: settings on disk, one window at a time, taking over from File Explorer, installing.
use crate::files::View;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface};
use winreg::RegKey;
use winreg::enums::*;

pub const APP: &str = "Stow";

pub fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
/// STOW_DATA points tests at a profile of their own.
pub fn data_dir() -> PathBuf {
    let d = std::env::var_os("STOW_DATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(APP));
    let _ = std::fs::create_dir_all(&d);
    d
}

// ------------------------------------------------------------ settings

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Cfg {
    /// 0 a little glass, 1 all of it
    pub glass: f32,
    pub theme: String,
    pub motion: bool,
    pub back: crate::look::Back,
    /// show tidied names
    pub clean: bool,
    pub hidden: bool,
    pub exts: bool,
    pub single: bool,
    pub info: bool,
    pub slim: bool,
    pub zoom: f32,
    pub pins: Vec<String>,
    pub views: HashMap<String, View>,
    pub auto_tidy: bool,
    pub tidy_since: i64,
    pub tidy_names: bool,
    pub catch: bool,
    pub autostart: bool,
    pub stay: bool,
    pub size: [f32; 2],
    pub max: bool,
    /// has been through the first start
    pub welcomed: bool,
}
impl Default for Cfg {
    fn default() -> Self {
        Cfg {
            glass: 0.5,
            theme: "Black".into(),
            motion: true,
            back: Default::default(),
            clean: true,
            hidden: false,
            exts: true,
            single: false,
            info: false,
            slim: false,
            zoom: 1.0,
            pins: vec![],
            views: HashMap::new(),
            auto_tidy: false,
            tidy_since: 0,
            tidy_names: false,
            catch: true,
            autostart: true,
            stay: true,
            size: [1280.0, 820.0],
            max: false,
            welcomed: false,
        }
    }
}
impl Cfg {
    pub fn load() -> Cfg {
        std::fs::read(data_dir().join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let to = data_dir().join("settings.json");
        let tmp = to.with_extension("new");
        if std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap()).is_ok() {
            let _ = std::fs::rename(tmp, to);
        }
    }
}

// ------------------------------------------------------------ one instance

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Message {
    pub open: Vec<String>,
    pub select: Vec<String>,
    pub pick: Option<Pick>,
}
/// Another program wants something chosen. The answer is written to `out`, one path per line; empty means never mind.
#[derive(Serialize, Deserialize, Default, Debug, Clone)]
pub struct Pick {
    pub out: PathBuf,
    /// "picture", "media", "file" or "folder"
    pub what: String,
}
impl Pick {
    pub fn answer(&self, v: &[PathBuf]) {
        let s: Vec<String> = v.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        // in one go, so nobody reads half of it
        let tmp = self.out.with_extension("part");
        if std::fs::write(&tmp, s.join("\n")).is_ok() {
            let _ = std::fs::rename(tmp, &self.out);
        }
    }
    pub fn start(&self) -> String {
        match self.what.as_str() {
            "picture" => "stow:photos",
            "media" => "stow:videos",
            _ => "stow:home",
        }
        .into()
    }
}
fn user() -> String {
    // test profiles get their own instance, so they never talk to the real one
    let k = data_dir().to_string_lossy().bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    format!("{}-{k:08x}", std::env::var("USERNAME").unwrap_or_default())
}
/// Holds the name for as long as it lives; None if someone else already has it.
pub struct Only(HANDLE);
impl Only {
    pub fn claim() -> Option<Only> {
        unsafe {
            let h = CreateMutexW(None, false, &HSTRING::from(format!("Local\\{APP}-{}", user()))).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(h);
                return None;
            }
            Some(Only(h))
        }
    }
}
impl Drop for Only {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
fn pipe_name() -> String {
    format!("\\\\.\\pipe\\{APP}-{}", user())
}
/// Hand a request to the window that is already there.
pub fn tell_running(m: &Message) -> bool {
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    for _ in 0..60 {
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(pipe_name()) {
            return f.write_all(&serde_json::to_vec(m).unwrap()).is_ok();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}
pub fn listen(tx: Sender<Message>, wake: impl Fn() + Send + 'static) {
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_INBOUND;
    std::thread::spawn(move || {
        let name = HSTRING::from(pipe_name());
        loop {
            unsafe {
                let h = CreateNamedPipeW(&name, PIPE_ACCESS_INBOUND, PIPE_REJECT_REMOTE_CLIENTS, 4, 0, 65536, 0, None);
                if h == INVALID_HANDLE_VALUE {
                    return;
                }
                if ConnectNamedPipe(h, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED {
                    use std::io::Read;
                    use std::os::windows::io::FromRawHandle;
                    let f = std::fs::File::from_raw_handle(h.0);
                    let mut s = String::new();
                    let _ = f.take(1 << 20).read_to_string(&mut s);
                    if let Ok(m) = serde_json::from_str(&s) {
                        if tx.send(m).is_err() {
                            return;
                        }
                        wake();
                    }
                } else {
                    let _ = CloseHandle(h);
                }
            }
        }
    });
}

// ------------------------------------------------------------ the window

pub fn hwnd(h: isize) -> HWND {
    HWND(h as _)
}
/// "Size of everything", in thousandths.
pub static ZOOM: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1000);
/// winit keeps one row of pixels above the page for the shadow, and Windows takes it for an edge to resize by. In the
/// top right corner that row belongs to the window buttons, so throwing the pointer there and clicking closes.
pub fn own_corner(h: isize) {
    unsafe extern "system" fn hook(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        unsafe {
            let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
            let r = match m {
                WM_MOUSEMOVE if y == -1 => return windows::Win32::UI::Shell::DefSubclassProc(h, m, w, LPARAM(x as u16 as isize)),
                _ => windows::Win32::UI::Shell::DefSubclassProc(h, m, w, l),
            };
            if m == WM_NCHITTEST && matches!(r.0 as u32, HTTOP | HTTOPRIGHT | HTRIGHT) {
                let k = windows::Win32::UI::HiDpi::GetDpiForWindow(h) as f32 / 96.0 * ZOOM.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0;
                let mut a = RECT::default();
                let _ = GetWindowRect(h, &mut a);
                if x >= a.right - (crate::ui::WIN.x * k) as i32 && y < a.top + (crate::ui::WIN.y * k) as i32 {
                    return LRESULT(HTCLIENT as isize);
                }
            }
            r
        }
    }
    let _ = unsafe { windows::Win32::UI::Shell::SetWindowSubclass(hwnd(h), Some(hook), 1, 0) };
}
pub fn round_corners(h: isize, dark: bool) {
    use windows::Win32::Graphics::Dwm::*;
    let (round, dark, none) = (2u32, dark as u32, 0xFFFF_FFFEu32);
    for (k, v) in [(33, &round), (20, &dark), (34, &none)] {
        let _ = unsafe { DwmSetWindowAttribute(hwnd(h), DWMWINDOWATTRIBUTE(k), v as *const u32 as _, 4) };
    }
}
/// Keeps the window off the screen without hiding it, so its first picture can be ready before anyone sees it.
pub fn cloak(h: isize, on: bool) {
    use windows::Win32::Graphics::Dwm::*;
    let v = on as i32;
    let _ = unsafe { DwmSetWindowAttribute(hwnd(h), DWMWA_CLOAK, &v as *const i32 as _, 4) };
}
pub fn visible(h: isize) -> bool {
    unsafe { IsWindowVisible(hwnd(h)).as_bool() }
}
/// Shows the window over whatever is in front, even when another program asked for it.
pub fn hide(h: isize) {
    let _ = unsafe { ShowWindow(hwnd(h), SW_HIDE) };
}
pub fn to_front(h: isize) {
    let w = hwnd(h);
    unsafe {
        let _ = ShowWindow(w, if IsIconic(w).as_bool() { SW_RESTORE } else { SW_SHOW });
        if SetForegroundWindow(w).as_bool() && GetForegroundWindow() == w {
            return;
        }
        let other = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let me = GetCurrentThreadId();
        let tied = other != 0 && other != me && AttachThreadInput(me, other, true).as_bool();
        let _ = BringWindowToTop(w);
        let _ = SetForegroundWindow(w);
        if tied {
            let _ = AttachThreadInput(me, other, false);
        }
    }
}
/// Middle of the screen the mouse is on, sized to fit.
pub fn centre(h: isize, size: [f32; 2]) {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let m = MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY);
        let mut i = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut i).as_bool() {
            return;
        }
        let (mut dx, mut dy) = (96, 96);
        let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(m, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let r = i.rcWork;
        let s = dx as f32 / 96.0;
        let (w, hh) = (((size[0] * s) as i32).min(r.right - r.left), ((size[1] * s) as i32).min(r.bottom - r.top));
        let _ = SetWindowPos(hwnd(h), None, r.left + (r.right - r.left - w) / 2, r.top + (r.bottom - r.top - hh) / 2, w, hh, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}
/// Where the mouse is inside the window, in physical pixels. Windows does not tell egui during a drag.
pub fn mouse_in(h: isize) -> Option<(f32, f32, bool)> {
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p).ok()?;
        let mut r = RECT::default();
        let _ = ScreenToClient(hwnd(h), &mut p);
        GetClientRect(hwnd(h), &mut r).ok()?;
        Some((p.x as f32, p.y as f32, p.x >= 0 && p.y >= 0 && p.x < r.right && p.y < r.bottom))
    }
}
/// Gives memory back while nothing is shown.
pub fn rest() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}
pub fn message(text: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), MB_OK | MB_ICONINFORMATION) };
}

// ------------------------------------------------------------ catching File Explorer windows

static CATCH: AtomicBool = AtomicBool::new(false);
static QUIET: Mutex<Option<Instant>> = Mutex::new(None);
static SEEN: Mutex<Option<HashSet<isize>>> = Mutex::new(None);
static CAUGHT: Mutex<Option<Sender<isize>>> = Mutex::new(None);
pub static CATCHES: AtomicU64 = AtomicU64::new(0);

pub fn set_catch(on: bool) {
    CATCH.store(on, Relaxed);
}
/// The next File Explorer windows are wanted, so leave them be.
pub fn let_explorer(secs: u64) {
    *QUIET.lock().unwrap() = Some(Instant::now() + Duration::from_secs(secs));
}
pub fn explorer(p: &Path) {
    let_explorer(6);
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("\"{}\"", p.display())).spawn();
}
/// Control Panel and other places that are not folders.
pub fn explorer_shell(what: &str) {
    let_explorer(6);
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("shell:{what}")).spawn();
}
fn is_explorer(h: HWND) -> bool {
    let mut b = [0u16; 32];
    let n = unsafe { GetClassNameW(h, &mut b) } as usize;
    String::from_utf16_lossy(&b[..n]) == "CabinetWClass"
}
unsafe extern "system" fn shown(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if obj != 0 || !CATCH.load(Relaxed) || !is_explorer(h) {
        return;
    }
    if !SEEN.lock().unwrap().get_or_insert_default().insert(h.0 as isize) || QUIET.lock().unwrap().is_some_and(|t| t > Instant::now()) {
        return;
    }
    let _ = unsafe { ShowWindowAsync(h, SW_HIDE) };
    if let Some(t) = &*CAUGHT.lock().unwrap() {
        let _ = t.send(h.0 as isize);
    }
}
unsafe extern "system" fn already(h: HWND, _: LPARAM) -> windows::core::BOOL {
    if is_explorer(h) {
        SEEN.lock().unwrap().get_or_insert_default().insert(h.0 as isize);
    }
    true.into()
}
/// Programs that say "Show in folder" always start File Explorer. Whenever such a window appears, its place is
/// read and opened in Stow instead. Windows already open are left alone, and anything that is not a folder
/// (Control Panel, a phone) is shown as usual. Nothing is injected into any program.
pub fn catch_explorer(tx: Sender<Message>, wake: impl Fn() + Send + 'static) {
    let (t, caught) = channel::<isize>();
    *CAUGHT.lock().unwrap() = Some(t);
    std::thread::spawn(|| unsafe {
        let _ = EnumWindows(Some(already), LPARAM(0));
        // shown = 0x8002; out of context, not our own
        SetWinEventHook(0x8002, 0x8002, None, Some(shown), 0, 0, 2);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    });
    std::thread::spawn(move || {
        let _com = crate::ops::Com::new();
        while let Ok(h) = caught.recv() {
            let w = hwnd(h);
            match place_of(h) {
                Some(m) => {
                    CATCHES.fetch_add(1, Relaxed);
                    let _ = unsafe { PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                    if tx.send(m).is_err() {
                        return;
                    }
                    wake();
                }
                None => unsafe {
                    let _ = ShowWindowAsync(w, SW_SHOW);
                    let _ = SetForegroundWindow(w);
                },
            }
            // handles are reused by Windows; do not remember dead ones
            if let Some(s) = &mut *SEEN.lock().unwrap() {
                s.retain(|h| unsafe { IsWindow(Some(hwnd(*h))).as_bool() });
            }
        }
    });
}
fn place_of(h: isize) -> Option<Message> {
    let end = Instant::now() + Duration::from_millis(3000);
    while Instant::now() < end {
        if let Some(v) = view_of(h) {
            let path = unsafe { v.Folder().and_then(|f| f.cast::<Folder2>()).and_then(|f| f.Self_()).and_then(|i| i.Path()) }.ok().map(|b| b.to_string());
            if let Some(path) = path.filter(|p| !p.is_empty()) {
                let open = special(&path)?;
                // the program that asked picks its file a moment after the window is there
                let mut select = vec![];
                let wait = Instant::now() + Duration::from_millis(350);
                while select.is_empty() && Instant::now() < wait {
                    std::thread::sleep(Duration::from_millis(35));
                    unsafe {
                        if let Ok(s) = v.SelectedItems() {
                            for i in 0..s.Count().unwrap_or(0).min(200) {
                                if let Ok(p) = s.Item(&i.into()).and_then(|x| x.Path()) {
                                    select.push(p.to_string());
                                }
                            }
                        }
                    }
                }
                return Some(Message { open: vec![open], select, pick: None });
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    None
}
fn view_of(h: isize) -> Option<IShellFolderViewDual> {
    unsafe {
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        (0..all.Count().ok()?)
            .filter_map(|i| all.Item(&i.into()).ok()?.cast::<IWebBrowserApp>().ok())
            .find(|b| b.HWND().is_ok_and(|x| x.0 == h))?
            .Document()
            .ok()?
            .cast()
            .ok()
    }
}
/// What Stow makes of a shell address; None means it is Explorer's business.
pub fn special(p: &str) -> Option<String> {
    let low = p.to_lowercase();
    if low.contains("645ff040-5081-101b-9f08-00aa002f954e") {
        return Some("stow:bin".into());
    }
    if ["20d04fe0-3aea-1069-a2d8-08002b30309d", "f874310e-b6b7-47dc-bc84-b9e6b38f5903", "679f85cb-0220-4080-b29b-5540cc05aab6"].iter().any(|g| low.ends_with(&format!("{g}}}"))) {
        return Some("stow:home".into());
    }
    (!p.starts_with("::") && Path::new(p).is_dir()).then(|| p.to_string())
}

// ------------------------------------------------------------ registry

fn hkcu() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}
const NEW_WINDOW: &str = "Software\\Classes\\CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\\shell\\opennewwindow";
fn changed() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}
/// Folders, drives, Win+E and the taskbar button open Stow. For this user only, and nothing of Windows is altered.
pub fn take_over(exe: &Path) -> std::io::Result<()> {
    let exe = exe.display();
    let set = |path: &str, name: &str, v: &str| -> std::io::Result<()> { hkcu().create_subkey(path)?.0.set_value(name, &v) };
    for t in ["Directory", "Drive"] {
        let k = format!("Software\\Classes\\{t}\\shell");
        // whatever was the default before comes back with give_back
        if let Ok(old) = hkcu().open_subkey(&k).and_then(|k| k.get_value::<String, _>(""))
            && old != "stow"
        {
            set("Software\\Stow\\Before", t, &old)?;
        }
        set(&format!("{k}\\stow"), "", "Open in Stow")?;
        set(&format!("{k}\\stow"), "Icon", &format!("{exe},0"))?;
        set(&format!("{k}\\stow\\command"), "", &format!("\"{exe}\" \"%1\""))?;
        set(&k, "", "stow")?;
    }
    set(&format!("{NEW_WINDOW}\\command"), "", &format!("\"{exe}\""))?;
    set(&format!("{NEW_WINDOW}\\command"), "DelegateExecute", "")?;
    changed();
    Ok(())
}
/// Everything goes back to File Explorer.
pub fn give_back() {
    for t in ["Directory", "Drive"] {
        let k = format!("Software\\Classes\\{t}\\shell");
        if let Ok(k) = hkcu().open_subkey_with_flags(&k, KEY_ALL_ACCESS) {
            let _ = k.delete_subkey_all("stow");
            if k.get_value::<String, _>("").is_ok_and(|v| v == "stow") {
                let old = hkcu().open_subkey("Software\\Stow\\Before").and_then(|b| b.get_value::<String, _>(t));
                let _ = match old {
                    Ok(v) => k.set_value("", &v),
                    Err(_) => k.delete_value(""),
                };
            }
        }
    }
    if hkcu().open_subkey(format!("{NEW_WINDOW}\\command")).and_then(|k| k.get_value::<String, _>("")).is_ok_and(|v| v.to_lowercase().contains("stow.exe")) {
        let _ = hkcu().delete_subkey_all(NEW_WINDOW);
    }
    let _ = hkcu().delete_subkey_all("Software\\Stow");
    changed();
}
pub fn taken_over() -> bool {
    hkcu().open_subkey(format!("{NEW_WINDOW}\\command")).and_then(|k| k.get_value::<String, _>("")).is_ok_and(|v| {
        // only counts while the program it points at is there
        v.to_lowercase().contains("stow.exe") && Path::new(v.trim_matches('"')).exists()
    })
}
pub fn autostart(on: bool) {
    if let Ok((k, _)) = hkcu().create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run") {
        let _ = if on { k.set_value(APP, &format!("\"{}\" --background", exe().display())) } else { k.delete_value(APP) };
    }
}

// ------------------------------------------------------------ install

pub fn install_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Programs").join(APP)
}
pub fn installed() -> bool {
    exe().parent().is_some_and(|p| p == install_dir())
}
fn powershell(script: &str) {
    let _ = std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", script]).creation_flags(0x0800_0000).status();
}
fn start_menu() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Microsoft\\Windows\\Start Menu\\Programs\\Stow.lnk")
}
fn quoted(p: &Path) -> String {
    p.to_string_lossy().replace('\'', "''")
}
pub fn install() -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    let to = install_dir();
    let there = to.join("stow.exe");
    std::fs::create_dir_all(&to).map_err(e)?;
    if !installed() {
        // an older copy is probably waiting in the background
        powershell(&format!("Get-Process stow -EA 0 | ? {{ $_.Path -eq '{}' }} | Stop-Process -Force; Start-Sleep -Milliseconds 400", quoted(&there)));
        std::fs::copy(exe(), &there).map_err(|x| format!("Stow could not be copied into place: {x}"))?;
        let licences = exe().with_file_name("LICENSES.txt");
        if licences.exists() {
            let _ = std::fs::copy(licences, to.join("LICENSES.txt"));
        }
    }
    take_over(&there).map_err(e)?;
    powershell(&format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.Description='Stow, a file manager';$s.Save()",
        quoted(&start_menu()),
        quoted(&there),
        quoted(&to)
    ));
    let k = hkcu().create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Stow").map_err(e)?.0;
    for (n, v) in [
        ("DisplayName", APP.to_string()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").into()),
        ("DisplayIcon", format!("{},0", there.display())),
        ("InstallLocation", to.display().to_string()),
        ("UninstallString", format!("\"{}\" --uninstall", there.display())),
    ] {
        k.set_value(n, &v).map_err(e)?;
    }
    let _ = k.set_value("NoModify", &1u32);
    let _ = k.set_value("NoRepair", &1u32);
    if Cfg::load().autostart
        && let Ok((k, _)) = hkcu().create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
    {
        let _ = k.set_value(APP, &format!("\"{}\" --background", there.display()));
    }
    let _ = std::process::Command::new(&there).arg("--background").spawn();
    Ok(())
}
/// Folders go back to File Explorer first, then the program goes. No file of the user's is touched.
pub fn uninstall() {
    give_back();
    autostart(false);
    let _ = hkcu().delete_subkey_all("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Stow");
    let _ = std::fs::remove_file(start_menu());
    message("Stow has been removed and File Explorer is back. Your files were not touched.");
    if installed() {
        // a running program cannot delete itself: a helper waits, then removes only what was installed
        let d = quoted(&install_dir());
        let s = format!("Get-Process stow -EA 0 | ? {{ $_.Path -like '{d}\\*' }} | Stop-Process -Force; Start-Sleep 2; 'stow.exe','LICENSES.txt' | % {{ Remove-Item -LiteralPath (Join-Path '{d}' $_) -EA 0 }}; Remove-Item -LiteralPath '{d}' -EA 0");
        let _ = std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &s]).creation_flags(0x0800_0000).spawn();
    }
}
