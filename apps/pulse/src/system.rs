//! Windows integration: settings on disk, one window at a time, the shortcut, the taskbar icon, administrator rights,
//! standing in for Task Manager, installing.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, w};
use winreg::RegKey;
use winreg::enums::*;

pub const APP: &str = "Pulse";
const HIDDEN: u32 = 0x0800_0000;

windows_core::link!("advapi32.dll" "system" fn ConvertStringSecurityDescriptorToSecurityDescriptorW(s: PCWSTR, rev: u32, sd: *mut PSECURITY_DESCRIPTOR, n: *mut u32) -> BOOL);

pub fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn env(n: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(n).unwrap_or_default())
}
/// PULSE_DATA points tests at a profile of their own.
pub fn data_dir() -> PathBuf {
    let d = std::env::var_os("PULSE_DATA").map(PathBuf::from).unwrap_or_else(|| env("LOCALAPPDATA").join(APP));
    let _ = std::fs::create_dir_all(&d);
    d
}
pub fn elevated() -> bool {
    static E: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *E.get_or_init(|| unsafe { IsUserAnAdmin().as_bool() })
}

// ------------------------------------------------------------ settings

/// A program somebody wants to keep an eye on.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Pin {
    pub key: String,
    pub name: String,
    pub path: String,
    /// say so above this much of the processor; 0 never
    pub cpu: f32,
    /// say so above this many MB; 0 never
    pub mem: f32,
    pub closes: bool,
    /// start it again when it stops
    pub keep: bool,
}
/// What a program gets every time it starts.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Rule {
    pub name: String,
    pub priority: u32,
    pub eco: bool,
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Cfg {
    pub glass: f32,
    pub theme: String,
    pub motion: bool,
    pub back: crate::look::Back,
    pub slim: bool,
    pub pins: Vec<Pin>,
    pub rules: BTreeMap<String, Rule>,
    /// milliseconds between readings
    pub every: u64,
    pub start: String,
    /// programs, background and Windows apart from each other
    pub parts: bool,
    pub values: bool,
    pub ask: bool,
    pub on_top: bool,
    pub stay: bool,
    pub autostart: bool,
    pub shortcut: bool,
    pub tray: bool,
    pub hung: bool,
    pub size: [f32; 2],
    pub mini: Option<[f32; 2]>,
    pub max: bool,
    pub welcomed: bool,
}
impl Default for Cfg {
    fn default() -> Self {
        Cfg {
            glass: 0.5,
            theme: "Black".into(),
            motion: true,
            back: Default::default(),
            slim: false,
            pins: vec![],
            rules: BTreeMap::new(),
            every: 1000,
            start: "Home".into(),
            parts: true,
            values: true,
            ask: true,
            on_top: false,
            stay: true,
            autostart: true,
            shortcut: true,
            tray: true,
            hung: true,
            size: [1240.0, 800.0],
            mini: None,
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
    pub page: String,
    pub mini: bool,
    pub quit: bool,
}
fn user() -> String {
    let k = data_dir().to_string_lossy().bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    format!("{}-{k:08x}", std::env::var("USERNAME").unwrap_or_default())
}
/// Holds the name for as long as it lives; None if someone else already has it.
pub struct Only(HANDLE);
impl Only {
    pub fn claim() -> Option<Only> {
        unsafe {
            // refused means a copy with more rights than us has it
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
        unsafe {
            // as administrator we must still hear the plain copy somebody starts. All it can ask is to be shown
            let mut sd = PSECURITY_DESCRIPTOR::default();
            let ok = ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:(A;;GRGW;;;IU)(A;;GA;;;BA)(A;;GA;;;OW)S:(ML;;NW;;;ME)"), 1, &mut sd, std::ptr::null_mut()).as_bool();
            let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
            loop {
                let h = CreateNamedPipeW(&name, PIPE_ACCESS_INBOUND, PIPE_REJECT_REMOTE_CLIENTS, 4, 0, 65536, 0, ok.then_some(&sa as *const _));
                if h == INVALID_HANDLE_VALUE {
                    return;
                }
                if ConnectNamedPipe(h, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED {
                    use std::io::Read;
                    use std::os::windows::io::FromRawHandle;
                    let f = std::fs::File::from_raw_handle(h.0);
                    let mut s = String::new();
                    let _ = f.take(1 << 16).read_to_string(&mut s);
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
/// The size of everything, in thousandths, for `own_corner`.
pub static ZOOM: AtomicU32 = AtomicU32::new(1000);
/// winit keeps one row of pixels above the page for the shadow, and Windows takes it for an edge to resize by. In the
/// top right corner that row belongs to the window buttons, so throwing the pointer there and clicking closes.
pub fn own_corner(h: isize) {
    unsafe extern "system" fn hook(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        unsafe {
            let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
            let r = match m {
                WM_MOUSEMOVE if y == -1 => return DefSubclassProc(h, m, w, LPARAM(x as u16 as isize)),
                _ => DefSubclassProc(h, m, w, l),
            };
            if m == WM_NCHITTEST && matches!(r.0 as u32, HTTOP | HTTOPRIGHT | HTRIGHT) {
                let k = windows::Win32::UI::HiDpi::GetDpiForWindow(h) as f32 / 96.0 * ZOOM.load(Relaxed) as f32 / 1000.0;
                let mut a = RECT::default();
                let _ = GetWindowRect(h, &mut a);
                if x >= a.right - (crate::ui::WIN.x * k) as i32 && y < a.top + (crate::ui::WIN.y * k) as i32 {
                    return LRESULT(HTCLIENT as isize);
                }
            }
            r
        }
    }
    let _ = unsafe { SetWindowSubclass(hwnd(h), Some(hook), 1, 0) };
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
        // a program that hangs would hold us up
        let tied = other != 0 && other != me && !IsHungAppWindow(GetForegroundWindow()).as_bool() && AttachThreadInput(me, other, true).as_bool();
        let _ = BringWindowToTop(w);
        let _ = SetForegroundWindow(w);
        if tied {
            let _ = AttachThreadInput(me, other, false);
        }
    }
}
fn screen(at: POINT) -> Option<(RECT, f32)> {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let m = MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut i).as_bool() {
            return None;
        }
        let (mut dx, mut dy) = (96, 96);
        let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(m, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        Some((i.rcWork, dx as f32 / 96.0))
    }
}
/// Middle of the screen the mouse is on, sized to fit.
pub fn centre(h: isize, size: [f32; 2]) {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let Some((r, s)) = screen(p) else { return };
        let (w, hh) = (((size[0] * s) as i32).min(r.right - r.left), ((size[1] * s) as i32).min(r.bottom - r.top));
        let _ = SetWindowPos(hwnd(h), None, r.left + (r.right - r.left - w) / 2, r.top + (r.bottom - r.top - hh) / 2, w, hh, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}
/// The small view: where it was last time, else the top right corner.
pub fn place_mini(h: isize, size: [f32; 2], at: Option<[f32; 2]>) {
    unsafe {
        let p = at.map_or(POINT::default(), |a| POINT { x: a[0] as i32 + 20, y: a[1] as i32 + 20 });
        let Some((r, s)) = screen(p) else { return };
        let (w, hh) = ((size[0] * s) as i32, (size[1] * s) as i32);
        let (x, y) = at.map_or((r.right - w - 16, r.top + 16), |a| (a[0] as i32, a[1] as i32));
        let _ = SetWindowPos(hwnd(h), None, x.clamp(r.left, (r.right - w).max(r.left)), y.clamp(r.top, (r.bottom - hh).max(r.top)), w, hh, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}
pub fn place(h: isize) -> [f32; 2] {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd(h), &mut r) };
    [r.left as f32, r.top as f32]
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

// ------------------------------------------------------------ other programs

/// What a file says it is, and who made it.
pub fn about(path: &str) -> (String, String) {
    if path.is_empty() {
        return Default::default();
    }
    let i = crate::probe::version(path);
    (i.desc, i.company)
}
pub struct Com(bool);
impl Com {
    pub fn new() -> Com {
        use windows::Win32::System::Com::*;
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}
pub fn link_target(p: &Path) -> Option<String> {
    use windows::Win32::System::Com::*;
    let _com = Com::new();
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(p.as_os_str()), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        l.GetPath(&mut b, std::ptr::null_mut(), 0).ok()?;
        let s = String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?]);
        (!s.is_empty()).then_some(s)
    }
}
/// Starts a program with the rights of the person at the desk, also when Pulse itself has more.
pub fn plainly(exe: &Path, args: &str) -> Result<(), String> {
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    let line = format!("\"{}\" {args}", exe.display());
    if !elevated() {
        return Command::new(exe).raw_arg(args).spawn().map(|_| ()).map_err(|e| e.to_string());
    }
    unsafe {
        // borrowed from the desktop, which always runs plainly
        let mut pid = 0;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid));
        let e = |e: windows::core::Error| e.message().trim().to_string();
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(e)?;
        let mut t = HANDLE::default();
        let r = OpenProcessToken(p, TOKEN_DUPLICATE, &mut t);
        let _ = CloseHandle(p);
        r.map_err(e)?;
        let mut d = HANDLE::default();
        let r = DuplicateTokenEx(t, TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_DUPLICATE | TOKEN_ADJUST_DEFAULT | TOKEN_ADJUST_SESSIONID, None, SecurityImpersonation, TokenPrimary, &mut d);
        let _ = CloseHandle(t);
        r.map_err(e)?;
        let mut l: Vec<u16> = line.encode_utf16().chain([0]).collect();
        let s = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut i = PROCESS_INFORMATION::default();
        let r = CreateProcessWithTokenW(d, CREATE_PROCESS_LOGON_FLAGS(0), None, Some(PWSTR(l.as_mut_ptr())), PROCESS_CREATION_FLAGS(0), None, None, &s, &mut i);
        let _ = CloseHandle(d);
        r.map_err(e)?;
        let _ = CloseHandle(i.hThread);
        let _ = CloseHandle(i.hProcess);
        Ok(())
    }
}
fn stow() -> Option<PathBuf> {
    Some(env("LOCALAPPDATA").join("Programs\\Stow\\stow.exe")).filter(|p| p.exists())
}
/// Shows a file in its folder: in Stow if it is there.
pub fn reveal(file: &str) {
    let dir = Path::new(file).is_dir();
    if let Some(s) = stow() {
        let a = if dir { format!("\"{}\"", file.trim_end_matches('\\')) } else { format!("--select \"{file}\"") };
        if plainly(&s, &a).is_ok() {
            return;
        }
    }
    let _ = Command::new("explorer.exe").raw_arg(if dir { format!("\"{file}\"") } else { format!("/select,\"{file}\"") }).spawn();
}
pub fn open_web(url: &str) {
    let _ = crate::act::run(url, false);
}
/// Windows' own sheet with everything about a file.
pub fn properties(path: &str) {
    let path = path.to_string();
    std::thread::spawn(move || unsafe {
        let _com = Com::new();
        let (f, v) = (HSTRING::from(path), w!("properties"));
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: 0xC, lpVerb: v, lpFile: PCWSTR(f.as_ptr()), nShow: SW_SHOW.0, ..Default::default() };
        if ShellExecuteExW(&mut i).is_ok() {
            // the sheet lives on this thread
            let mut m = MSG::default();
            let t = std::time::Instant::now();
            while t.elapsed() < Duration::from_secs(600) {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        }
    });
}
pub fn copy(text: &str) {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let v: Vec<u16> = text.encode_utf16().chain([0]).collect();
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, v.len() * 2) {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
                let _ = GlobalUnlock(h);
                let _ = SetClipboardData(13, Some(HANDLE(h.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

/// Explorer ends, and Windows starts it again; if it does not, we do.
pub fn restart_explorer() -> Result<(), String> {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid));
        if pid != 0 {
            let h = OpenProcess(PROCESS_TERMINATE, false, pid).map_err(|e| e.message())?;
            let r = TerminateProcess(h, 1);
            let _ = CloseHandle(h);
            r.map_err(|e| e.message())?;
        }
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(100));
            let mut now = 0;
            GetWindowThreadProcessId(GetShellWindow(), Some(&mut now));
            if now != 0 && now != pid {
                return Ok(());
            }
        }
    }
    Command::new(env("SystemRoot").join("explorer.exe")).spawn().map(|_| ()).map_err(|e| e.to_string())
}
/// Win Ctrl Shift B: Windows restarts the graphics driver.
pub fn restart_graphics() {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let k = [VK_LWIN, VK_CONTROL, VK_SHIFT, VK_B];
    let one = |vk: VIRTUAL_KEY, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } } };
    let v: Vec<INPUT> = k.iter().map(|k| one(*k, false)).chain(k.iter().rev().map(|k| one(*k, true))).collect();
    unsafe { SendInput(&v, size_of::<INPUT>() as i32) };
}

// ------------------------------------------------------------ administrator rights

/// Runs `pulse --do …` as administrator and waits for its answer. Windows asks first.
pub fn as_admin(args: &[&str]) -> Result<(), String> {
    let line = args.iter().map(|a| format!("\"{}\"", a.replace('"', "\\\""))).collect::<Vec<_>>().join(" ");
    let (f, a) = (HSTRING::from(exe().as_os_str()), HSTRING::from(format!("--do {line}")));
    unsafe {
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: 0x40, lpVerb: w!("runas"), lpFile: PCWSTR(f.as_ptr()), lpParameters: PCWSTR(a.as_ptr()), nShow: SW_HIDE.0, ..Default::default() };
        ShellExecuteExW(&mut i).map_err(|e| if e.code() == ERROR_CANCELLED.to_hresult() { String::new() } else { e.message().trim().to_string() })?;
        WaitForSingleObject(i.hProcess, 60_000);
        let mut c = 1;
        let _ = GetExitCodeProcess(i.hProcess, &mut c);
        let _ = CloseHandle(i.hProcess);
        if c == 0 { Ok(()) } else { Err("Windows would not allow it".into()) }
    }
}
/// The other side of `as_admin`.
pub fn do_it(a: &[String]) -> Result<(), String> {
    use crate::act;
    if !elevated() {
        return Err("Needs administrator rights".into());
    }
    let s: Vec<&str> = a.iter().map(String::as_str).collect();
    if let [word @ ("end" | "pause" | "priority" | "eco" | "affinity"), arg, who @ ..] = &s[..] {
        let n: u64 = arg.parse().unwrap_or(0);
        for (i, k) in who.chunks_exact(2).enumerate() {
            let (Ok(pid), Ok(born)) = (k[0].parse(), k[1].parse()) else { return Err("?".into()) };
            // gone already is as good as done
            let Some(p) = crate::probe::one(pid, born) else { continue };
            let r = match *word {
                "end" => act::end(&p),
                "pause" => act::pause(&p, *arg == "on"),
                "priority" => act::priority(&p, n as u32),
                "eco" => act::eco(&p, *arg == "on"),
                _ => act::set_affinity(&p, n as usize),
            };
            if i == 0 {
                r?;
            }
        }
        return Ok(());
    }
    match s[..] {
        ["service", name, what] => act::service(name, what),
        ["starter", name, on] => {
            let v = act::starters();
            act::starter(v.iter().find(|s| s.everybody() && s.name == name).ok_or("?")?, on == "on")
        }
        ["clean", name] => {
            let p = act::piles().into_iter().find(|p| p.admin && p.name == name).ok_or("?")?;
            act::clean(&p);
            Ok(())
        }
        ["person", id, off] => act::person(id.parse().map_err(|_| "?")?, off == "off"),
        ["replace", "on"] => install_full(),
        ["replace", "off"] => {
            replace(None);
            Ok(())
        }
        ["taskmgr"] => real_task_manager(),
        _ => Err("?".into()),
    }
}
/// Pulse itself again, with administrator rights.
pub fn restart_as_admin() -> bool {
    let f = HSTRING::from(exe().as_os_str());
    unsafe { ShellExecuteW(None, w!("runas"), &f, w!("--takeover"), None, SW_SHOWNORMAL) }.0 as usize > 32
}

// ------------------------------------------------------------ standing in for Task Manager

const TASKMGR: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\taskmgr.exe";
/// Windows starts the program named here in place of Task Manager, wherever it was asked for. Process Explorer does the
/// same. It has to be a file only administrators can change.
fn replace(with: Option<&Path>) {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    match with {
        Some(p) => {
            if let Ok((k, _)) = hklm.create_subkey(TASKMGR) {
                let _ = k.set_value("Debugger", &format!("\"{}\" --instead", p.display()));
            }
        }
        None => {
            if let Ok(k) = hklm.open_subkey_with_flags(TASKMGR, KEY_ALL_ACCESS)
                && k.get_value::<String, _>("Debugger").is_ok_and(|v| v.to_lowercase().contains("pulse.exe"))
            {
                let _ = k.delete_value("Debugger");
            }
        }
    }
}
pub fn replaced() -> bool {
    RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(TASKMGR).and_then(|k| k.get_value::<String, _>("Debugger")).is_ok_and(|v| v.to_lowercase().contains("pulse.exe"))
}
/// Windows' own Task Manager, past the redirection: Windows skips it for a program that starts under a debugger, so
/// that is what we are for a moment.
fn real_task_manager() -> Result<(), String> {
    use windows::Win32::System::Diagnostics::Debug::*;
    unsafe {
        let mut l: Vec<u16> = format!("\"{}\"", env("SystemRoot").join("System32\\taskmgr.exe").display()).encode_utf16().chain([0]).collect();
        let s = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut i = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(l.as_mut_ptr())), None, None, false, DEBUG_ONLY_THIS_PROCESS, None, None, &s, &mut i).map_err(|e| e.message().trim().to_string())?;
        let _ = DebugSetProcessKillOnExit(false);
        let _ = DebugActiveProcessStop(i.dwProcessId);
        let _ = CloseHandle(i.hThread);
        let _ = CloseHandle(i.hProcess);
        Ok(())
    }
}
pub fn task_manager() -> Result<(), String> {
    if !replaced() {
        return crate::act::run("taskmgr.exe", false);
    }
    if elevated() { real_task_manager() } else { as_admin(&["taskmgr"]) }
}

// ------------------------------------------------------------ the shortcut and the icon by the clock

/// What the thread by the clock hands to the window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Knock {
    Show,
    Mini,
}
static KNOCK: Mutex<Option<Box<dyn Fn(Knock) + Send>>> = Mutex::new(None);
static SHORTCUT: AtomicBool = AtomicBool::new(false);
static TRAY: AtomicBool = AtomicBool::new(false);
static DESK: AtomicIsize = AtomicIsize::new(0);
static LOAD: AtomicU32 = AtomicU32::new(0);
static WORDS: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
const TICK: u32 = WM_APP + 1;
const TOLD: u32 = WM_APP + 2;
const TALK: u32 = WM_APP + 3;

fn knock(k: Knock) {
    if let Some(f) = &*KNOCK.lock().unwrap() {
        f(k);
    }
}
unsafe extern "system" fn keys(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe {
        if code == 0 && SHORTCUT.load(Relaxed) && (w.0 as u32 == WM_KEYDOWN || w.0 as u32 == WM_SYSKEYDOWN) {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            let down = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
            if k.vkCode == VK_ESCAPE.0 as u32 && down(VK_CONTROL) && down(VK_SHIFT) && !down(VK_MENU) {
                let _ = PostMessageW(Some(hwnd(DESK.load(Relaxed))), WM_APP + 4, WPARAM(0), LPARAM(0));
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}
/// A bar that fills with the work the processor is doing.
fn meter(load: u32) -> HICON {
    const N: usize = 32;
    let mut px = vec![0u8; N * N * 4];
    let level = N - 3 - (load as usize * (N - 6) / 100).min(N - 6);
    let hot = load > 85;
    for y in 0..N {
        for x in 0..N {
            let d = |a: usize, b: usize, r: f32| {
                let (cx, cy) = ((x as f32 + 0.5).clamp(a as f32 + r, (N - a) as f32 - r), (y as f32 + 0.5).clamp(b as f32 + r, (N - b) as f32 - r));
                r - ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt()
            };
            let (out, inn) = ((d(6, 1, 7.0) + 0.5).clamp(0.0, 1.0), (d(9, 4, 4.5) + 0.5).clamp(0.0, 1.0));
            let rim = out * (1.0 - inn);
            let fill = if y >= level { inn } else { inn * 0.18 };
            let c = if hot && y >= level { [92.0, 84.0, 240.0] } else { [255.0, 246.0, 240.0] };
            let a = rim.max(fill);
            let i = (y * N + x) * 4;
            for k in 0..3 {
                px[i + k] = c[k] as u8;
            }
            px[i + 3] = (a * 255.0) as u8;
        }
    }
    let mask = [0u8; N * N / 8];
    unsafe { CreateIcon(None, N as i32, N as i32, 1, 32, mask.as_ptr(), px.as_ptr()) }.unwrap_or_default()
}
fn put(to: &mut [u16], s: &str) {
    let v: Vec<u16> = s.encode_utf16().take(to.len() - 1).collect();
    to[..v.len()].copy_from_slice(&v);
}
unsafe extern "system" fn desk(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static ICON: AtomicIsize = AtomicIsize::new(0);
    static AGAIN: AtomicU32 = AtomicU32::new(0);
    unsafe {
        let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, ..Default::default() };
        if m == WM_CREATE {
            AGAIN.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);
        }
        let again = m == AGAIN.load(Relaxed) && m != 0;
        match m {
            _ if m == TICK || again => {
                if TRAY.load(Relaxed) {
                    let new = meter(LOAD.load(Relaxed));
                    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
                    d.uCallbackMessage = TOLD;
                    d.hIcon = new;
                    put(&mut d.szTip, &WORDS.lock().unwrap().0);
                    if again || !Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() {
                        let _ = Shell_NotifyIconW(NIM_ADD, &d);
                    }
                    let old = ICON.swap(new.0 as isize, Relaxed);
                    if old != 0 {
                        let _ = DestroyIcon(HICON(old as _));
                    }
                } else {
                    let _ = Shell_NotifyIconW(NIM_DELETE, &d);
                }
            }
            TALK => {
                d.uFlags = NIF_INFO;
                let s = WORDS.lock().unwrap().1.clone();
                let (a, b) = s.split_once('\n').unwrap_or((&s, " "));
                put(&mut d.szInfoTitle, a);
                put(&mut d.szInfo, b);
                d.dwInfoFlags = NIIF_NONE;
                let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
            }
            TOLD => match l.0 as u32 {
                WM_LBUTTONUP | NIN_BALLOONUSERCLICK => knock(Knock::Show),
                WM_RBUTTONUP => knock(Knock::Mini),
                _ => {}
            },
            _ if m == WM_APP + 4 => knock(Knock::Show),
            WM_DESTROY => {
                let _ = Shell_NotifyIconW(NIM_DELETE, &d);
            }
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}
/// One thread for the shortcut and the icon, so a slow page never holds up the keyboard.
pub fn desk_start(f: impl Fn(Knock) + Send + 'static) {
    *KNOCK.lock().unwrap() = Some(Box::new(f));
    std::thread::spawn(|| unsafe {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let c = w!("PulseDesk");
        let me = GetModuleHandleW(None).unwrap_or_default();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(desk), hInstance: me.into(), lpszClassName: c, ..Default::default() });
        // a real window nobody sees: only those hear that the taskbar has started again
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, c, c, WS_POPUP, 0, 0, 0, 0, None, None, Some(me.into()), None) else { return };
        DESK.store(h.0 as isize, Relaxed);
        let mut hook = None;
        let mut m = MSG::default();
        let _ = SetTimer(Some(h), 1, 500, None);
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let want = SHORTCUT.load(Relaxed);
            if want && hook.is_none() {
                hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keys), Some(me.into()), 0).ok();
            } else if !want && let Some(k) = hook.take() {
                let _ = UnhookWindowsHookEx(k);
            }
            DispatchMessageW(&m);
        }
    });
}
pub fn desk_set(shortcut: bool, tray: bool) {
    SHORTCUT.store(shortcut, Relaxed);
    TRAY.store(tray, Relaxed);
    post(TICK);
}
fn post(m: u32) {
    let h = DESK.load(Relaxed);
    if h != 0 {
        let _ = unsafe { PostMessageW(Some(hwnd(h)), m, WPARAM(0), LPARAM(0)) };
    }
}
pub fn desk_tick(load: f32, words: String) {
    LOAD.store(load as u32, Relaxed);
    WORDS.lock().unwrap().0 = words;
    if TRAY.load(Relaxed) {
        post(TICK);
    }
}
/// A Windows notification: title, then one line.
pub fn notify(title: &str, body: &str) {
    WORDS.lock().unwrap().1 = format!("{title}\n{body}");
    post(TALK);
}
pub fn desk_end() {
    TRAY.store(false, Relaxed);
    let h = DESK.load(Relaxed);
    if h != 0 {
        unsafe { SendMessageTimeoutW(hwnd(h), TICK, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 500, None) };
    }
}

// ------------------------------------------------------------ install

fn hkcu() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const UNINSTALL: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Pulse";
pub fn user_dir() -> PathBuf {
    env("LOCALAPPDATA").join("Programs").join(APP)
}
fn full_dir() -> PathBuf {
    env("ProgramFiles").join(APP)
}
/// Installed for everything, with a task that starts it as administrator.
pub fn full() -> bool {
    exe().parent().is_some_and(|p| p == full_dir())
}
fn installed() -> bool {
    full() || exe().parent().is_some_and(|p| p == user_dir())
}
fn tool(name: &str) -> PathBuf {
    env("SystemRoot").join("System32").join(name)
}
fn schtasks(a: &[&str]) -> bool {
    Command::new(tool("schtasks.exe")).args(a).creation_flags(HIDDEN).status().is_ok_and(|s| s.success())
}
fn powershell(s: &str) {
    let _ = Command::new(tool("WindowsPowerShell\\v1.0\\powershell.exe")).args(["-NoProfile", "-NonInteractive", "-Command", s]).creation_flags(HIDDEN).status();
}
fn quoted(p: &Path) -> String {
    p.to_string_lossy().replace('\'', "''")
}
fn start_menu() -> PathBuf {
    env("APPDATA").join("Microsoft\\Windows\\Start Menu\\Programs\\Pulse.lnk")
}
pub fn autostart(on: bool) {
    if full() {
        schtasks(&["/change", "/tn", APP, if on { "/enable" } else { "/disable" }]);
    } else if let Ok((k, _)) = hkcu().create_subkey(RUN) {
        let _ = if on { k.set_value(APP, &format!("\"{}\" --background", exe().display())) } else { k.delete_value(APP) };
    }
}
fn stop_running() {
    if Only::claim().is_none() {
        tell_running(&Message { quit: true, ..Default::default() });
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(100));
            if Only::claim().is_some() {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}
fn copy_to(dir: &Path) -> Result<PathBuf, String> {
    let there = dir.join("pulse.exe");
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if exe() == there {
        return Ok(there);
    }
    let mut last = Ok(());
    for _ in 0..20 {
        last = std::fs::copy(exe(), &there).map(|_| ()).map_err(|e| format!("Pulse could not be copied into place: {e}"));
        if last.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    last?;
    let l = exe().with_file_name("LICENSES.txt");
    if l.exists() {
        let _ = std::fs::copy(l, dir.join("LICENSES.txt"));
    }
    Ok(there)
}
fn enter_lists(hive: RegKey, there: &Path) -> Result<(), String> {
    let dir = there.parent().unwrap_or(there);
    powershell(&format!("$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.Description='Pulse, a task manager';$s.Save()", quoted(&start_menu()), quoted(there), quoted(dir)));
    let k = hive.create_subkey(UNINSTALL).map_err(|e| e.to_string())?.0;
    for (n, v) in [("DisplayName", APP.to_string()), ("DisplayVersion", env!("CARGO_PKG_VERSION").into()), ("DisplayIcon", format!("{},0", there.display())), ("InstallLocation", dir.display().to_string()), ("UninstallString", format!("\"{}\" --uninstall", there.display()))] {
        k.set_value(n, &v).map_err(|e| e.to_string())?;
    }
    let _ = k.set_value("NoModify", &1u32);
    let _ = k.set_value("NoRepair", &1u32);
    Ok(())
}
/// For this person only, without administrator rights. Ctrl Shift Esc works; a right click on the taskbar still opens
/// Windows' own.
pub fn install() -> Result<(), String> {
    if full_dir().join("pulse.exe").exists() && !elevated() {
        // already here with more rights: renew that one
        return as_admin(&["replace", "on"]);
    }
    stop_running();
    let there = copy_to(&user_dir())?;
    enter_lists(hkcu(), &there)?;
    if Cfg::load().autostart
        && let Ok((k, _)) = hkcu().create_subkey(RUN)
    {
        let _ = k.set_value(APP, &format!("\"{}\" --background", there.display()));
    }
    Command::new(&there).arg("--background").spawn().map(|_| ()).map_err(|e| e.to_string())
}
/// In Program Files, started as administrator without a question, and in Task Manager's place everywhere.
pub fn install_full() -> Result<(), String> {
    if !elevated() {
        return Err("Needs administrator rights".into());
    }
    stop_running();
    let dir = full_dir();
    let there = copy_to(&dir)?;
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let var = |n: &str| std::env::var(n).unwrap_or_default();
    let who = esc(&format!("{}\\{}", var("USERDOMAIN"), var("USERNAME")));
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>Keeps Pulse ready for Ctrl+Shift+Esc.</Description></RegistrationInfo>
<Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{who}</UserId></LogonTrigger></Triggers>
<Principals><Principal id="A"><UserId>{who}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><AllowHardTerminate>true</AllowHardTerminate><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority></Settings>
<Actions Context="A"><Exec><Command>{}</Command><Arguments>--background</Arguments></Exec></Actions>
</Task>"#,
        esc(&there.to_string_lossy())
    );
    // kept beside the program, where only administrators can change it
    let f = dir.join("task.xml");
    let bytes: Vec<u8> = [0xFEFFu16].into_iter().chain(xml.encode_utf16()).flat_map(|c| c.to_le_bytes()).collect();
    std::fs::write(&f, bytes).map_err(|e| e.to_string())?;
    let ok = schtasks(&["/create", "/f", "/tn", APP, "/xml", &f.to_string_lossy()]);
    let _ = std::fs::remove_file(&f);
    if !ok {
        return Err("Windows would not let Pulse start with the PC.".into());
    }
    enter_lists(RegKey::predef(HKEY_LOCAL_MACHINE), &there)?;
    replace(Some(&there));
    // the copy for one person makes way
    if let Ok((k, _)) = hkcu().create_subkey(RUN) {
        let _ = k.delete_value(APP);
    }
    let _ = hkcu().delete_subkey_all(UNINSTALL);
    for f in ["pulse.exe", "LICENSES.txt"] {
        let _ = std::fs::remove_file(user_dir().join(f));
    }
    let _ = std::fs::remove_dir(user_dir());
    if !Cfg::load().autostart {
        schtasks(&["/change", "/tn", APP, "/disable"]);
    }
    if schtasks(&["/run", "/tn", APP]) || Command::new(&there).arg("--background").spawn().is_ok() { Ok(()) } else { Err("Pulse is installed and starts the next time you sign in.".into()) }
}
/// Task Manager comes back first, then the program goes.
pub fn uninstall() {
    if full() && !elevated() {
        let f = HSTRING::from(exe().as_os_str());
        unsafe { ShellExecuteW(None, w!("runas"), &f, w!("--uninstall"), None, SW_SHOWNORMAL) };
        return;
    }
    stop_running();
    if elevated() {
        replace(None);
        schtasks(&["/delete", "/f", "/tn", APP]);
        let _ = RegKey::predef(HKEY_LOCAL_MACHINE).delete_subkey_all(UNINSTALL);
    }
    if let Ok((k, _)) = hkcu().create_subkey(RUN) {
        let _ = k.delete_value(APP);
    }
    let _ = hkcu().delete_subkey_all(UNINSTALL);
    let _ = std::fs::remove_file(start_menu());
    message("Pulse has been removed. Windows' own Task Manager is back.");
    if installed() {
        // a running program cannot delete itself: a helper waits, then removes only what was installed
        let d = quoted(exe().parent().unwrap_or(Path::new("C:\\nowhere")));
        let s = format!("Start-Sleep 2; 'pulse.exe','LICENSES.txt' | % {{ Remove-Item -LiteralPath (Join-Path '{d}' $_) -EA 0 }}; Remove-Item -LiteralPath '{d}' -EA 0");
        let _ = Command::new(tool("WindowsPowerShell\\v1.0\\powershell.exe")).args(["-NoProfile", "-NonInteractive", "-Command", &s]).creation_flags(HIDDEN).spawn();
    }
}
