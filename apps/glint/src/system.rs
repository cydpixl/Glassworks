//! Windows integration: settings on disk, one window at a time, the icon by the clock, shortcuts, the webcam's place in
//! Windows, installing.
use crate::engine::View;
use crate::net::Identity;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::net::Ipv4Addr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};
use winreg::RegKey;
use winreg::enums::*;

pub const APP: &str = "Glint";
pub const PAGE: &str = "https://cydpixl.github.io/Glassworks/glint/";
const CLSID: &str = "{6B1F3A52-0C4E-4D0B-9A37-5C1D8E2F7A90}";
const HIDDEN: u32 = 0x0800_0000;

pub fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn env(n: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(n).unwrap_or_default())
}
/// GLINT_DATA points tests at a profile of their own.
pub fn data_dir() -> PathBuf {
    let d = std::env::var_os("GLINT_DATA").map(PathBuf::from).unwrap_or_else(|| env("LOCALAPPDATA").join(APP));
    let _ = std::fs::create_dir_all(&d);
    d
}
pub fn elevated() -> bool {
    unsafe { IsUserAnAdmin().as_bool() }
}

// ------------------------------------------------------------ settings

/// A way of being seen: the picture, and the phone's camera it was made with.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Scene {
    pub name: String,
    pub view: View,
    pub cam: String,
    /// put on by itself when this program uses the webcam
    pub app: String,
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Cfg {
    pub glass: f32,
    pub theme: String,
    pub motion: bool,
    pub back: crate::look::Back,
    pub view: View,
    pub scenes: Vec<Scene>,
    /// the user's own names, by phone and camera
    pub names: BTreeMap<String, String>,
    pub phones: BTreeMap<String, String>,
    /// what the phone should send: short side, pictures a second, megabits
    pub lines: u32,
    pub fps: u32,
    pub bits: f32,
    /// what the webcam gives: 0 is whatever is asked for
    pub out: [u32; 2],
    pub webcam: String,
    pub folder: String,
    pub sound: bool,
    pub count: bool,
    pub dark_phone: bool,
    pub open_on_phone: bool,
    pub open_on_use: bool,
    pub tell: bool,
    pub stay: bool,
    pub autostart: bool,
    pub tray: bool,
    pub on_top: bool,
    pub keys: BTreeMap<String, [u32; 2]>,
    pub panel: String,
    pub size: [f32; 2],
    pub max: bool,
}
impl Default for Cfg {
    fn default() -> Self {
        Cfg {
            glass: 0.5,
            theme: "Black".into(),
            motion: true,
            back: Default::default(),
            view: Default::default(),
            scenes: vec![],
            names: Default::default(),
            phones: Default::default(),
            lines: 1080,
            fps: 30,
            bits: 12.0,
            out: [0, 0],
            webcam: APP.into(),
            folder: String::new(),
            sound: true,
            count: false,
            dark_phone: false,
            open_on_phone: true,
            open_on_use: false,
            tell: true,
            stay: true,
            autostart: true,
            tray: true,
            on_top: false,
            keys: Default::default(),
            panel: String::new(),
            size: [1180.0, 760.0],
            max: false,
        }
    }
}
fn save_to(name: &str, v: &impl Serialize) {
    let to = data_dir().join(name);
    let tmp = to.with_extension("new");
    if std::fs::write(&tmp, serde_json::to_vec_pretty(v).unwrap()).is_ok() {
        let _ = std::fs::rename(tmp, to);
    }
}
impl Cfg {
    pub fn load() -> Cfg {
        std::fs::read(data_dir().join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        save_to("settings.json", self);
    }
    pub fn folder(&self) -> PathBuf {
        if !self.folder.is_empty() {
            return PathBuf::from(&self.folder);
        }
        known(&FOLDERID_Pictures).unwrap_or_else(|| env("USERPROFILE").join("Pictures")).join(APP)
    }
}
/// Kept apart from the settings, which people copy around.
pub fn identity(new: bool) -> Identity {
    let old = std::fs::read(data_dir().join("phone.key")).ok().and_then(|b| serde_json::from_slice(&b).ok());
    if let Some(i) = old.filter(|_| !new) {
        return i;
    }
    let i = Identity::new();
    save_to("phone.key", &i);
    i
}
fn known(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

// ------------------------------------------------------------ where this PC is

/// The addresses a phone in the same home can reach, the likeliest first.
pub fn addresses() -> Vec<Ipv4Addr> {
    use windows::Win32::NetworkManagement::IpHelper::*;
    use windows::Win32::Networking::WinSock::*;
    if crate::testing() {
        return vec![Ipv4Addr::LOCALHOST];
    }
    let mut found: Vec<(bool, bool, Ipv4Addr)> = vec![];
    let mut n = 32 * 1024u32;
    let mut b = vec![0u64; n as usize / 8];
    unsafe {
        if GetAdaptersAddresses(AF_INET.0 as u32, GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER, None, Some(b.as_mut_ptr() as _), &mut n) != 0 {
            return vec![];
        }
        let mut a = b.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !a.is_null() {
            let x = &*a;
            a = x.Next;
            let words = format!("{} {}", x.Description.to_string().unwrap_or_default(), x.FriendlyName.to_string().unwrap_or_default()).to_lowercase();
            // cable or Wi-Fi, not something made up by a program
            if x.OperStatus.0 != 1 || !matches!(x.IfType, 6 | 71) || ["hyper-v", "vethernet", "virtualbox", "vmware", "wintun", "tap-", "wireguard", "tailscale", "zerotier"].iter().any(|w| words.contains(w)) {
                continue;
            }
            let mut u = x.FirstUnicastAddress;
            while !u.is_null() {
                let s = &*((*u).Address.lpSockaddr as *const SOCKADDR_IN);
                let ip = Ipv4Addr::from(s.sin_addr.S_un.S_addr.to_ne_bytes());
                if s.sin_family == AF_INET && !ip.is_link_local() && !ip.is_loopback() {
                    found.push((x.FirstGatewayAddress.is_null(), x.IfType != 71, ip));
                }
                u = (*u).Next;
            }
        }
    }
    found.sort_by_key(|f| (f.0, f.1));
    found.into_iter().map(|f| f.2).take(3).collect()
}
pub fn pc_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or("PC".into())
}
/// The program Windows says is using a webcam right now.
pub fn camera_user() -> Option<(String, String)> {
    let k = hkcu().open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\webcam").ok()?;
    let n = k.open_subkey("NonPackaged").ok()?;
    let mut v = vec![];
    for (key, plain) in [(&k, false), (&n, true)] {
        for name in key.enum_keys().flatten() {
            let Ok(s) = key.open_subkey(&name) else { continue };
            let at: u64 = s.get_value("LastUsedTimeStart").unwrap_or(0);
            if at > 0 && s.get_value::<u64, _>("LastUsedTimeStop").is_ok_and(|t| t == 0) {
                let path = if plain { name.replace('#', "\\") } else { name.split('_').next()?.rsplit('.').next()?.to_string() };
                v.push((at, path));
            }
        }
    }
    let (_, p) = v.into_iter().max()?;
    named(Path::new(&p))
}
/// The program with this number: its file, and what people call it.
pub fn program(pid: u32) -> Option<(String, String)> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 1024], 1024);
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok()?;
        named(Path::new(&String::from_utf16_lossy(&b[..n as usize])))
    }
}
fn named(p: &Path) -> Option<(String, String)> {
    let file = p.file_name()?.to_string_lossy().to_lowercase();
    let file = file.trim_end_matches(".exe").to_string();
    Some((file.clone(), program_name(&file)))
}
/// What people call the program in this file.
pub fn program_name(file: &str) -> String {
    match file {
        "msedge" => "Edge".into(),
        "obs64" => "OBS".into(),
        "ms-teams" | "msteams" => "Teams".into(),
        "windowscamera" => "Camera".into(),
        f => {
            let mut c = f.chars();
            c.next().map(|a| a.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    }
}

// ------------------------------------------------------------ one instance

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Message {
    pub show: bool,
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
pub fn cloak(h: isize, on: bool) {
    use windows::Win32::Graphics::Dwm::*;
    let v = on as i32;
    let _ = unsafe { DwmSetWindowAttribute(hwnd(h), DWMWA_CLOAK, &v as *const i32 as _, 4) };
}
pub fn visible(h: isize) -> bool {
    unsafe { IsWindowVisible(hwnd(h)).as_bool() && !IsIconic(hwnd(h)).as_bool() }
}
pub fn hide(h: isize) {
    let _ = unsafe { ShowWindow(hwnd(h), SW_HIDE) };
}
/// `take` also takes the keyboard; without it the window only comes up.
pub fn to_front(h: isize, take: bool) {
    let w = hwnd(h);
    unsafe {
        if !take {
            let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
            return;
        }
        let _ = ShowWindow(w, if IsIconic(w).as_bool() { SW_RESTORE } else { SW_SHOW });
        if SetForegroundWindow(w).as_bool() && GetForegroundWindow() == w {
            return;
        }
        let other = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let me = GetCurrentThreadId();
        let tied = other != 0 && other != me && !IsHungAppWindow(GetForegroundWindow()).as_bool() && AttachThreadInput(me, other, true).as_bool();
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
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut i).as_bool() {
            return;
        }
        let (mut dx, mut dy) = (96, 96);
        let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(m, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let (r, s) = (i.rcWork, dx as f32 / 96.0);
        let (w, hh) = (((size[0] * s) as i32).min(r.right - r.left), ((size[1] * s) as i32).min(r.bottom - r.top));
        let _ = SetWindowPos(hwnd(h), None, r.left + (r.right - r.left - w) / 2, r.top + (r.bottom - r.top - hh) / 2, w, hh, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}
pub fn message(text: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Glint"), MB_OK) };
}
pub fn reveal(file: &Path) {
    let _ = Command::new(env("SystemRoot").join("explorer.exe")).raw_arg(format!("/select,\"{}\"", file.display())).spawn();
}
/// Asks for a picture, or a folder. Blocks, so not on the window's thread.
pub fn pick(owner: isize, folder: bool) -> Option<String> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        if folder {
            d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS).ok()?;
        } else {
            d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Pictures"), pszSpec: w!("*.png;*.jpg;*.jpeg;*.webp;*.bmp") }]).ok()?;
        }
        d.Show(Some(hwnd(owner))).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

// ------------------------------------------------------------ the icon by the clock, and shortcuts

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Knock {
    Show,
    Key(usize),
    Quit,
}
/// What a shortcut can do, by its name in the settings.
pub const ACTS: [(&str, &str); 7] = [("open", "Open Glint"), ("hide", "Hide the picture"), ("hold", "Freeze the picture"), ("photo", "Take a photo"), ("record", "Record"), ("camera", "Next camera"), ("scene", "Next scene")];
static KNOCK: Mutex<Option<Box<dyn Fn(Knock) + Send>>> = Mutex::new(None);
static TRAY: AtomicBool = AtomicBool::new(false);
static DESK: AtomicIsize = AtomicIsize::new(0);
static WORDS: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
static KEYS: Mutex<Vec<(usize, [u32; 2])>> = Mutex::new(vec![]);
const TICK: u32 = WM_APP + 1;
const TOLD: u32 = WM_APP + 2;
const TALK: u32 = WM_APP + 3;
const REKEY: u32 = WM_APP + 4;

fn knock(k: Knock) {
    if let Some(f) = &*KNOCK.lock().unwrap() {
        f(k);
    }
}
fn put(to: &mut [u16], s: &str) {
    let v: Vec<u16> = s.encode_utf16().take(to.len() - 1).collect();
    to[..v.len()].copy_from_slice(&v);
}
unsafe extern "system" fn desk(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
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
                    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
                    d.uCallbackMessage = TOLD;
                    let me = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
                    d.hIcon = LoadIconW(Some(me.into()), PCWSTR(1 as _)).unwrap_or_default();
                    put(&mut d.szTip, &WORDS.lock().unwrap().0);
                    if again || !Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() {
                        let _ = Shell_NotifyIconW(NIM_ADD, &d);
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
            REKEY => {
                for i in 0..ACTS.len() {
                    let _ = UnregisterHotKey(Some(h), i as i32);
                }
                for (i, [mods, key]) in KEYS.lock().unwrap().iter() {
                    let _ = RegisterHotKey(Some(h), *i as i32, HOT_KEY_MODIFIERS(*mods) | MOD_NOREPEAT, *key);
                }
            }
            WM_HOTKEY => knock(Knock::Key(w.0)),
            TOLD => match l.0 as u32 {
                WM_LBUTTONUP | NIN_BALLOONUSERCLICK => knock(Knock::Show),
                WM_RBUTTONUP => {
                    let Ok(menu) = CreatePopupMenu() else { return LRESULT(0) };
                    for (i, (_, name)) in ACTS.iter().enumerate() {
                        let _ = AppendMenuW(menu, MF_STRING, i + 1, &HSTRING::from(*name));
                        if i == 0 {
                            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                        }
                    }
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                    let _ = AppendMenuW(menu, MF_STRING, 99, w!("Quit"));
                    let mut p = POINT::default();
                    let _ = GetCursorPos(&mut p);
                    let _ = SetForegroundWindow(h);
                    match TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, h, None).0 {
                        0 => {}
                        99 => knock(Knock::Quit),
                        i => knock(Knock::Key(i as usize - 1)),
                    }
                    let _ = DestroyMenu(menu);
                }
                _ => {}
            },
            WM_DESTROY => {
                let _ = Shell_NotifyIconW(NIM_DELETE, &d);
            }
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}
pub fn desk_start(f: impl Fn(Knock) + Send + 'static) {
    *KNOCK.lock().unwrap() = Some(Box::new(f));
    std::thread::spawn(|| unsafe {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        let c = w!("GlintDesk");
        let me = GetModuleHandleW(None).unwrap_or_default();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(desk), hInstance: me.into(), lpszClassName: c, ..Default::default() });
        // a real window nobody sees: only those hear that the taskbar has started again
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, c, c, WS_POPUP, 0, 0, 0, 0, None, None, Some(me.into()), None) else { return };
        DESK.store(h.0 as isize, Relaxed);
        post(TICK);
        post(REKEY);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    });
}
fn post(m: u32) {
    let h = DESK.load(Relaxed);
    if h != 0 {
        let _ = unsafe { PostMessageW(Some(hwnd(h)), m, WPARAM(0), LPARAM(0)) };
    }
}
pub fn desk_tray(on: bool, words: &str) {
    TRAY.store(on, Relaxed);
    WORDS.lock().unwrap().0 = words.into();
    post(TICK);
}
pub fn desk_keys(keys: &BTreeMap<String, [u32; 2]>) {
    *KEYS.lock().unwrap() = ACTS.iter().enumerate().filter_map(|(i, a)| Some((i, *keys.get(a.0)?))).collect();
    post(REKEY);
}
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
/// The combination that is held down right now, if it could be a shortcut.
pub fn held() -> Option<[u32; 2]> {
    let down = |k: i32| unsafe { GetAsyncKeyState(k) } < 0;
    let mods = [(VK_MENU, MOD_ALT), (VK_CONTROL, MOD_CONTROL), (VK_SHIFT, MOD_SHIFT)].iter().filter(|(k, _)| down(k.0 as i32)).fold(0, |a, (_, m)| a | m.0);
    let key = (0x30..=0x5A).chain(0x60..=0x87).chain([0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2D, 0xBC, 0xBE, 0xC0]).find(|k| down(*k))?;
    // a bare letter would be taken away from every other program
    ((mods & (MOD_ALT.0 | MOD_CONTROL.0)) != 0 || (0x70..=0x87).contains(&key)).then_some([mods, key as u32])
}
pub fn key_name([mods, key]: [u32; 2]) -> String {
    let mut s = String::new();
    for (m, n) in [(MOD_CONTROL, "Ctrl "), (MOD_ALT, "Alt "), (MOD_SHIFT, "Shift ")] {
        if mods & m.0 != 0 {
            s += n;
        }
    }
    let mut b = [0u16; 32];
    let scan = unsafe { MapVirtualKeyW(key, MAPVK_VK_TO_VSC) } | if matches!(key, 0x21..=0x28 | 0x2D) { 0x100 } else { 0 };
    let n = unsafe { GetKeyNameTextW((scan << 16) as i32, &mut b) };
    s + &String::from_utf16_lossy(&b[..n.max(0) as usize])
}

// ------------------------------------------------------------ the webcam in Windows

/// Are the parts there that only an administrator can put in place?
pub fn webcam_ready() -> bool {
    RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(format!("Software\\Classes\\CLSID\\{CLSID}\\InprocServer32")).and_then(|k| k.get_value::<String, _>("")).is_ok_and(|p| Path::new(&p).is_file())
}
fn camera(name: &str) -> windows::core::Result<IMFVirtualCamera> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        MFCreateVirtualCamera(MFVirtualCameraType_SoftwareCameraSource, MFVirtualCameraLifetime_System, MFVirtualCameraAccess_CurrentUser, &HSTRING::from(name), &HSTRING::from(CLSID), None)
    }
}
/// Puts the webcam into every program's list, under this name. It stays there, also when Glint is closed.
pub fn show_webcam(name: String, old: Option<String>) {
    std::thread::spawn(move || {
        if let Some(o) = old.filter(|o| *o != name) {
            let _ = camera(&o).and_then(|c| unsafe { c.Remove() });
        }
        let r = camera(&name).and_then(|c| unsafe { c.Start(None) });
        *WEBCAM.lock().unwrap() = Some(r.map_err(|e| format!("{} ({:08X})", e.message(), e.code().0)));
    });
}
pub static WEBCAM: Mutex<Option<Result<(), String>>> = Mutex::new(None);

// ------------------------------------------------------------ install

fn hkcu() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const UNINSTALL: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Glint";
fn dir() -> PathBuf {
    env("ProgramFiles").join(APP)
}
pub fn installed() -> bool {
    exe().parent().is_some_and(|p| p == dir())
}
fn tool(name: &str) -> PathBuf {
    env("SystemRoot").join("System32").join(name)
}
fn powershell(s: &str) -> Command {
    let mut c = Command::new(tool("WindowsPowerShell\\v1.0\\powershell.exe"));
    c.args(["-NoProfile", "-NonInteractive", "-Command", s]).creation_flags(HIDDEN);
    c
}
fn quoted(p: &Path) -> String {
    p.to_string_lossy().replace('\'', "''")
}
fn start_menu() -> PathBuf {
    env("ProgramData").join("Microsoft\\Windows\\Start Menu\\Programs\\Glint.lnk")
}
pub fn autostart(on: bool) {
    if let Ok((k, _)) = hkcu().create_subkey(RUN) {
        let _ = if on { k.set_value(APP, &format!("\"{}\" --background", exe().display())) } else { k.delete_value(APP) };
    }
}
/// Runs this program again as administrator and waits for it. False if the answer was no.
pub fn as_admin(arg: &str) -> bool {
    let (f, a) = (HSTRING::from(exe().as_os_str()), HSTRING::from(arg));
    unsafe {
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS, lpVerb: w!("runas"), lpFile: PCWSTR(f.as_ptr()), lpParameters: PCWSTR(a.as_ptr()), nShow: SW_HIDE.0, ..Default::default() };
        if ShellExecuteExW(&mut i).is_err() {
            return false;
        }
        WaitForSingleObject(i.hProcess, INFINITE);
        let mut c = 1;
        let _ = GetExitCodeProcess(i.hProcess, &mut c);
        let _ = CloseHandle(i.hProcess);
        c == 0
    }
}
fn stop_running() {
    if Only::claim().is_none() {
        tell_running(&Message { quit: true, ..Default::default() });
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(100));
            if Only::claim().is_some() {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}
/// Copies a file into place. The camera service may hold the old one: that is moved aside, and goes with the next start
/// of Windows.
fn place(from: &Path, to: &Path) -> Result<(), String> {
    for _ in 0..12 {
        if std::fs::copy(from, to).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    let aside = to.with_extension(format!("old{}", std::process::id()));
    std::fs::rename(to, &aside).map_err(|e| format!("Glint could not be copied into place: {e}"))?;
    unsafe { drop(windows::Win32::Storage::FileSystem::MoveFileExW(&HSTRING::from(aside.as_os_str()), None, windows::Win32::Storage::FileSystem::MOVEFILE_DELAY_UNTIL_REBOOT)) };
    std::fs::copy(from, to).map(|_| ()).map_err(|e| format!("Glint could not be copied into place: {e}"))
}
/// In Program Files, since Windows' camera service loads a part of it, and phones must get through the firewall.
pub fn install() -> Result<(), String> {
    if !elevated() {
        return if as_admin("--install") { Ok(()) } else { Err("Glint needs your permission to add a webcam to Windows.".into()) };
    }
    stop_running();
    let (d, here) = (dir(), exe());
    let from = here.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    if from != d {
        for f in ["glint.exe", "glintcam.dll", "LICENSES.txt"] {
            place(&from.join(f), &d.join(f))?;
        }
    }
    let there = d.join("glint.exe");
    let lm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let set = || -> std::io::Result<()> {
        let (k, _) = lm.create_subkey(format!("Software\\Classes\\CLSID\\{CLSID}"))?;
        k.set_value("", &APP)?;
        let (k, _) = lm.create_subkey(format!("Software\\Classes\\CLSID\\{CLSID}\\InprocServer32"))?;
        k.set_value("", &d.join("glintcam.dll").to_string_lossy().into_owned())?;
        k.set_value("ThreadingModel", &"Both")?;
        let (k, _) = lm.create_subkey(UNINSTALL)?;
        for (n, v) in [("DisplayName", APP.to_string()), ("DisplayVersion", env!("CARGO_PKG_VERSION").into()), ("DisplayIcon", format!("{},0", there.display())), ("InstallLocation", d.display().to_string()), ("UninstallString", format!("\"{}\" --uninstall", there.display()))] {
            k.set_value(n, &v)?;
        }
        k.set_value("NoModify", &1u32)?;
        k.set_value("NoRepair", &1u32)
    };
    set().map_err(|e| format!("Windows would not take the webcam: {e}"))?;
    firewall(Some(&there));
    let _ = powershell(&format!("$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.Description='Glint, a phone as a webcam';$s.Save()", quoted(&start_menu()), quoted(&there), quoted(&d))).status();
    if Cfg::load().autostart
        && let Ok((k, _)) = hkcu().create_subkey(RUN)
    {
        let _ = k.set_value(APP, &format!("\"{}\" --background", there.display()));
    }
    // with the person's own rights, not ours
    if !plainly(&there, "--background") {
        let _ = Command::new(&there).arg("--background").spawn();
    }
    Ok(())
}
fn firewall(on: Option<&Path>) {
    let netsh = |a: &[&str]| drop(Command::new(tool("netsh.exe")).args(["advfirewall", "firewall"]).args(a).creation_flags(HIDDEN).status());
    netsh(&["delete", "rule", "name=Glint"]);
    if let Some(p) = on {
        // only from the same network, only this program, only what video needs
        netsh(&["add", "rule", "name=Glint", "dir=in", "action=allow", "protocol=UDP", "remoteip=localsubnet", "profile=any", &format!("program={}", p.display())]);
    }
}
/// Starts a program through the desktop, so that it does not get an administrator's rights.
fn plainly(exe: &Path, args: &str) -> bool {
    powershell(&format!(
        "$t='GlintOnce{}';$a=New-ScheduledTaskAction -Execute '{}' -Argument '{}';$p=New-ScheduledTaskPrincipal -UserId ([Security.Principal.WindowsIdentity]::GetCurrent().Name) -LogonType Interactive -RunLevel Limited;$s=New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit 0;Register-ScheduledTask $t -Action $a -Principal $p -Settings $s -Force -EA Stop|Out-Null;Start-ScheduledTask $t;Start-Sleep 2;Unregister-ScheduledTask $t -Confirm:$false",
        std::process::id(),
        quoted(exe),
        args
    ))
    .status()
    .is_ok_and(|s| s.success())
}
pub fn uninstall() {
    if !elevated() {
        // the webcam belongs to this person: it goes first
        stop_running();
        let _ = camera(&Cfg::load().webcam).and_then(|c| unsafe { c.Remove() });
        if let Ok((k, _)) = hkcu().create_subkey(RUN) {
            let _ = k.delete_value(APP);
        }
        let f = HSTRING::from(exe().as_os_str());
        unsafe { ShellExecuteW(None, w!("runas"), &f, w!("--uninstall"), None, SW_SHOWNORMAL) };
        return;
    }
    stop_running();
    let _ = camera(&Cfg::load().webcam).and_then(|c| unsafe { c.Remove() });
    if let Ok((k, _)) = hkcu().create_subkey(RUN) {
        let _ = k.delete_value(APP);
    }
    let lm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let _ = lm.delete_subkey_all(format!("Software\\Classes\\CLSID\\{CLSID}"));
    let _ = lm.delete_subkey_all(UNINSTALL);
    firewall(None);
    let _ = std::fs::remove_file(start_menu());
    message("Glint has been removed.");
    if installed() {
        // a running program cannot delete itself: a helper waits, then removes only what was installed
        let d = quoted(&dir());
        let _ = powershell(&format!("Start-Sleep 2; 'glint.exe','glintcam.dll','LICENSES.txt' | % {{ Remove-Item -LiteralPath (Join-Path '{d}' $_) -EA 0 }}; Remove-Item -LiteralPath '{d}' -EA 0")).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_settings_still_read() {
        let c: Cfg = serde_json::from_str(r#"{"fps":60,"unknown":1,"view":{"zoom":2.0}}"#).unwrap();
        assert!(c.fps == 60 && c.lines == 1080 && c.view.zoom == 2.0 && c.view.fill);
        assert_eq!(serde_json::from_slice::<Cfg>(&serde_json::to_vec(&c).unwrap()).unwrap(), c);
    }
}
