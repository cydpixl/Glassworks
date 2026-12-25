//! Windows integration: "Open with", autostart, one window at a time, installing.
use crate::probe::{AUDIO, LISTS, VIDEO};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use winreg::RegKey;
use winreg::enums::*;

pub const APP: &str = "Reel";
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn user() -> String {
    // test profiles (REEL_DATA) get their own instance, so they never talk to the real one
    let k = crate::db::data_dir().to_string_lossy().bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    format!("{}-{k:08x}", std::env::var("USERNAME").unwrap_or_default())
}

// ------------------------------------------------------------ one instance

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Message {
    pub open: Vec<String>,
    pub page: String,
}

/// Holds the name for as long as it lives; None if someone else already has it.
pub struct Only(HANDLE);
impl Only {
    pub fn claim(what: &str) -> Option<Only> {
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, wide(&format!("Local\\{APP}-{what}-{}", user())).as_ptr());
            if h.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
                if !h.is_null() {
                    CloseHandle(h);
                }
                return None;
            }
            Some(Only(h))
        }
    }
}
impl Drop for Only {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
fn pipe_name() -> String {
    format!("\\\\.\\pipe\\{APP}-{}", user())
}
/// Hand a request to the window that is already open.
pub fn tell_running(m: &Message) -> bool {
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    for _ in 0..60 {
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(pipe_name()) {
            return f.write_all(serde_json::to_string(m).unwrap().as_bytes()).is_ok();
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    false
}
pub fn listen(tx: Sender<Message>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let name = wide(&pipe_name());
        loop {
            unsafe {
                // inbound, bytes, this machine only
                let h = CreateNamedPipeW(name.as_ptr(), 1, PIPE_REJECT_REMOTE_CLIENTS, 4, 0, 65536, 0, std::ptr::null());
                if h == INVALID_HANDLE_VALUE {
                    return;
                }
                if ConnectNamedPipe(h, std::ptr::null_mut()) != 0 || GetLastError() == ERROR_PIPE_CONNECTED {
                    use std::io::Read;
                    use std::os::windows::io::FromRawHandle;
                    let f = std::fs::File::from_raw_handle(h as _);
                    let mut s = String::new();
                    let _ = f.take(1 << 20).read_to_string(&mut s);
                    if let Ok(m) = serde_json::from_str(&s) {
                        if tx.send(m).is_err() {
                            return;
                        }
                        wake();
                    }
                } else {
                    CloseHandle(h);
                }
            }
        }
    });
}

// ------------------------------------------------------------ small helpers

pub fn keep_awake(on: bool) {
    use windows_sys::Win32::System::Power::*;
    unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) };
}
pub fn shell_open(what: &str) {
    unsafe { ShellExecuteW(std::ptr::null_mut(), wide("open").as_ptr(), wide(what).as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
}
/// The file explorer that goes with this player, if it is installed.
fn stow() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs\\Stow\\stow.exe");
    (p.exists() && std::env::var_os("REEL_NOSTOW").is_none()).then_some(p)
}
/// Asks Stow for files. None if it is not here; an empty list if nothing was chosen.
pub fn pick_in_stow(what: &str) -> Option<Vec<PathBuf>> {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    static BUSY: AtomicU32 = AtomicU32::new(0);
    // asking again means the last question no longer matters
    let me = BUSY.fetch_add(1, Relaxed) + 1;
    let out = std::env::temp_dir().join(format!("reel-pick-{}-{me}.txt", std::process::id()));
    let _ = std::fs::remove_file(&out);
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    std::process::Command::new(stow()?).arg("--pick").arg(&out).arg(what).spawn().ok()?;
    for _ in 0..18_000 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if let Ok(s) = std::fs::read_to_string(&out) {
            let _ = std::fs::remove_file(&out);
            return Some(s.lines().map(PathBuf::from).filter(|f| f.exists()).collect());
        }
        if BUSY.load(Relaxed) != me {
            break;
        }
    }
    Some(vec![])
}
pub fn reveal(path: &str) {
    use std::os::windows::process::CommandExt;
    if let Some(s) = stow() {
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        if std::process::Command::new(s).arg("--select").arg(path).spawn().is_ok() {
            return;
        }
    }
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn();
}
/// winit keeps one row of pixels above the page for the shadow, and Windows takes it for an edge to resize by. In the
/// top right corner that row belongs to the window buttons, so throwing the pointer there and clicking closes.
/// How large the page is drawn, in thousandths: the corner grows with it.
pub static ZOOM: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1000);
pub fn own_corner(hwnd: isize) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn hook(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        unsafe {
            let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
            let r = match m {
                WM_MOUSEMOVE if y == -1 => return DefSubclassProc(h, m, w, x as u16 as isize),
                _ => DefSubclassProc(h, m, w, l),
            };
            if m == WM_NCHITTEST && matches!(r as u32, HTTOP | HTTOPRIGHT | HTRIGHT) {
                let k = GetDpiForWindow(h) as f32 / 96.0 * ZOOM.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0;
                let mut a: RECT = std::mem::zeroed();
                GetWindowRect(h, &mut a);
                if x >= a.right - ((crate::ui::WIN.x + 46.0) * k) as i32 && y < a.top + (crate::ui::WIN.y * k) as i32 {
                    return HTCLIENT as isize;
                }
            }
            r
        }
    }
    unsafe { SetWindowSubclass(hwnd as _, Some(hook), 1, 0) };
}
pub fn round_corners(hwnd: isize, dark: bool) {
    use windows_sys::Win32::Graphics::Dwm::*;
    let (round, dark, none) = (2u32, dark as u32, 0xFFFFFFFEu32);
    unsafe {
        for (k, v) in [(33u32, &round), (20, &dark), (34, &none)] {
            DwmSetWindowAttribute(hwnd as _, k as _, v as *const u32 as _, 4);
        }
    }
}
pub fn to_front(hwnd: isize) {
    unsafe {
        if IsIconic(hwnd as _) != 0 {
            ShowWindow(hwnd as _, SW_RESTORE);
        }
        SetForegroundWindow(hwnd as _);
    }
}
/// A game or presentation is using the whole screen: do not pop anything over it.
pub fn busy_fullscreen() -> bool {
    let mut s = 0;
    unsafe { SHQueryUserNotificationState(&mut s) >= 0 && matches!(s, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE) }
}
pub fn message(text: &str) {
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide(APP).as_ptr(), MB_OK | MB_ICONINFORMATION) };
}

// ------------------------------------------------------------ registry

fn hkcu() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}
/// Puts Reel in "Open with" and in Windows' default apps list, for this user only.
pub fn register(exe: &Path) -> std::io::Result<()> {
    let exe = exe.to_string_lossy();
    let cmd = format!("\"{exe}\" \"%1\"");
    let classes = hkcu().create_subkey("Software\\Classes")?.0;
    let set = |k: &RegKey, path: &str, name: &str, v: &str| -> std::io::Result<()> { k.create_subkey(path)?.0.set_value(name, &v) };
    let app = classes.create_subkey("Applications\\reel.exe")?.0;
    set(&app, "", "FriendlyAppName", "Reel Media Player")?;
    set(&app, "shell\\open", "FriendlyAppName", "Reel Media Player")?;
    set(&app, "shell\\open\\command", "", &cmd)?;
    set(&app, "DefaultIcon", "", &format!("{exe},0"))?;
    let caps = hkcu().create_subkey("Software\\Reel\\Capabilities")?.0;
    set(&caps, "", "ApplicationName", "Reel Media Player")?;
    set(&caps, "", "ApplicationDescription", "Video and music player")?;
    set(&caps, "", "ApplicationIcon", &format!("{exe},0"))?;
    for (prog, name, list) in [("Reel.Video", "Video", VIDEO), ("Reel.Audio", "Audio", AUDIO), ("Reel.Playlist", "Playlist", LISTS)] {
        let p = classes.create_subkey(prog)?.0;
        set(&p, "", "", name)?;
        set(&p, "DefaultIcon", "", &format!("{exe},0"))?;
        set(&p, "shell\\open", "FriendlyAppName", "Reel Media Player")?;
        set(&p, "shell\\open\\command", "", &cmd)?;
        set(&p, "Application", "ApplicationName", "Reel Media Player")?;
        for e in list {
            // .ts, .mod and .avs belong to programmers too: offered in "Open with", never claimed
            app.create_subkey("SupportedTypes")?.0.set_value(format!(".{e}"), &"")?;
            classes.create_subkey(format!(".{e}\\OpenWithProgids"))?.0.set_value(prog, &"")?;
            caps.create_subkey("FileAssociations")?.0.set_value(format!(".{e}"), &prog)?;
        }
    }
    set(&hkcu(), "Software\\RegisteredApplications", APP, "Software\\Reel\\Capabilities")?;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as _, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
    Ok(())
}
pub fn unregister() {
    if let Ok(c) = hkcu().open_subkey_with_flags("Software\\Classes", KEY_ALL_ACCESS) {
        for k in ["Applications\\reel.exe", "Reel.Video", "Reel.Audio", "Reel.Playlist"] {
            let _ = c.delete_subkey_all(k);
        }
        for (prog, list) in [("Reel.Video", VIDEO), ("Reel.Audio", AUDIO), ("Reel.Playlist", LISTS)] {
            for e in list {
                if let Ok(k) = c.open_subkey_with_flags(format!(".{e}\\OpenWithProgids"), KEY_ALL_ACCESS) {
                    let _ = k.delete_value(prog);
                }
            }
        }
    }
    let _ = hkcu().delete_subkey_all("Software\\Reel");
    if let Ok(k) = hkcu().open_subkey_with_flags("Software\\RegisteredApplications", KEY_ALL_ACCESS) {
        let _ = k.delete_value(APP);
    }
    autostart(false);
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as _, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
}
pub fn autostart(on: bool) {
    if let Ok((k, _)) = hkcu().create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run") {
        let _ = if on { k.set_value(APP, &format!("\"{}\" --background", exe().display())) } else { k.delete_value(APP) };
    }
}
pub fn start_agent() {
    let _ = std::process::Command::new(exe()).arg("--background").spawn();
}
pub fn default_apps() {
    shell_open("ms-settings:defaultapps?registeredAppUser=Reel");
}
/// What Windows opens a type with right now.
fn opener(ext: &str) -> String {
    let mut buf = [0u16; 520];
    let mut n = buf.len() as u32;
    // 2 = the program's path
    let ok = unsafe { AssocQueryStringW(0, 2, wide(&format!(".{ext}")).as_ptr(), std::ptr::null(), buf.as_mut_ptr(), &mut n) } == 0;
    if ok { String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)]).to_lowercase() } else { String::new() }
}
pub const COMMON: [&str; 8] = ["mp4", "mkv", "mov", "avi", "webm", "mp3", "m4a", "flac"];
/// Which of the everyday types already open in Reel.
pub fn ours() -> Vec<&'static str> {
    COMMON.into_iter().filter(|e| opener(e).ends_with("\\reel.exe")).collect()
}
/// Windows' own "choose an app" window for one file, where "Always" sets the default.
pub fn choose_for(path: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("rundll32.exe").raw_arg(format!("shell32.dll,OpenAs_RunDLL {path}")).spawn();
}
pub fn is_registered() -> bool {
    hkcu().open_subkey("Software\\Reel\\Capabilities").is_ok()
}

// ------------------------------------------------------------ install

pub fn install_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Programs").join(APP)
}
fn powershell(script: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", script]).creation_flags(0x0800_0000).status();
}
fn start_menu() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Microsoft\\Windows\\Start Menu\\Programs\\Reel.lnk")
}
/// The same program under its old name: gone from Windows' lists. Its library folder is not touched.
fn leave_echelon() {
    let old = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Programs\\Echelon");
    let d = old.to_string_lossy().replace('\'', "''");
    if old.join("echelon.exe").exists() {
        powershell(&format!("Get-Process echelon -EA 0 | ? {{ $_.Path -like '{d}\\*' }} | Stop-Process -Force; Start-Sleep -Milliseconds 500"));
    }
    if let Ok(c) = hkcu().open_subkey_with_flags("Software\\Classes", KEY_ALL_ACCESS) {
        for k in ["Applications\\echelon.exe", "Echelon.Video", "Echelon.Audio", "Echelon.Playlist"] {
            let _ = c.delete_subkey_all(k);
        }
        for (prog, list) in [("Echelon.Video", VIDEO), ("Echelon.Audio", AUDIO), ("Echelon.Playlist", LISTS)] {
            for e in list {
                if let Ok(k) = c.open_subkey_with_flags(format!(".{e}\\OpenWithProgids"), KEY_ALL_ACCESS) {
                    let _ = k.delete_value(prog);
                }
            }
        }
    }
    let _ = hkcu().delete_subkey_all("Software\\Echelon");
    let _ = hkcu().delete_subkey_all("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Echelon");
    for k in ["Software\\RegisteredApplications", "Software\\Microsoft\\Windows\\CurrentVersion\\Run"] {
        if let Ok(k) = hkcu().open_subkey_with_flags(k, KEY_ALL_ACCESS) {
            let _ = k.delete_value("Echelon");
        }
    }
    let _ = std::fs::remove_file(start_menu().with_file_name("Echelon.lnk"));
    // only what its installer put there
    for f in ["echelon.exe", "libmpv-2.dll", "LICENSES.txt"] {
        let _ = std::fs::remove_file(old.join(f));
    }
    let _ = std::fs::remove_dir(old);
}
pub fn install() -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    let from = exe().parent().unwrap().to_path_buf();
    let to = install_dir();
    std::fs::create_dir_all(&to).map_err(e)?;
    let there = to.join("reel.exe");
    if from != to {
        // an older copy may be running from there (at least its helper is)
        if there.exists() {
        powershell(&format!("Get-Process reel -EA 0 | ? {{ $_.Path -eq '{}' }} | Stop-Process -Force; Start-Sleep -Milliseconds 400", there.to_string_lossy().replace('\'', "''")));
        }
        leave_echelon();
        for f in ["reel.exe", "libmpv-2.dll", "LICENSES.txt"] {
            let src = from.join(f);
            if !src.exists() {
                return Err(format!("{f} is missing next to the installer"));
            }
            std::fs::copy(&src, to.join(f)).map_err(|x| format!("Could not copy {f}: {x}. Close Reel and try again."))?;
        }
    }
    register(&there).map_err(e)?;
    let q = |p: &Path| p.to_string_lossy().replace('\'', "''");
    powershell(&format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.Description='Reel Media Player';$s.Save()",
        q(&start_menu()),
        q(&there),
        q(&to)
    ));
    let k = hkcu().create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Reel").map_err(e)?.0;
    for (n, v) in [
        ("DisplayName", "Reel Media Player".to_string()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").into()),
        ("DisplayIcon", format!("{},0", there.display())),
        ("InstallLocation", to.display().to_string()),
        ("UninstallString", format!("\"{}\" --uninstall", there.display())),
    ] {
        k.set_value(n, &v).map_err(e)?;
    }
    let _ = k.set_value("NoModify", &1u32);
    let _ = k.set_value("NoRepair", &1u32);
    let cfg = crate::db::Db::open().map(|d| d.settings()).unwrap_or_default();
    if let Ok((k, _)) = hkcu().create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
        && cfg.autostart
    {
        let _ = k.set_value(APP, &format!("\"{}\" --background", there.display()));
    }
    let _ = std::process::Command::new(&there).arg("--background").spawn();
    Ok(())
}
/// Removes the program and its registrations. The library stays, and no media is touched.
pub fn uninstall() {
    unregister();
    let _ = hkcu().delete_subkey_all("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Reel");
    let _ = std::fs::remove_file(start_menu());
    let dir = install_dir();
    message("Reel has been removed. Your videos and music were not touched.");
    if exe().parent() == Some(dir.as_path()) {
        // a running program cannot delete itself: a helper waits, then removes only the files we installed
        use std::os::windows::process::CommandExt;
        let d = dir.to_string_lossy().replace('\'', "''");
        let s = format!("Get-Process reel -EA 0 | ? {{ $_.Path -like '{d}\\*' }} | Stop-Process -Force; Start-Sleep 2; 'reel.exe','libmpv-2.dll','LICENSES.txt' | % {{ Remove-Item -LiteralPath (Join-Path '{d}' $_) -EA 0 }}; Remove-Item -LiteralPath '{d}' -EA 0");
        let _ = std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &s]).creation_flags(0x0800_0000).spawn();
    }
}
