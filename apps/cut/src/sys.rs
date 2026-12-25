//! Windows itself: clipboard, shortcuts, tray, installing.
use crate::shot::Img;
use crate::{Act, post};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount64};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

pub const APP: &str = "Cut";
const HIDDEN: u32 = 0x0800_0000;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
/// A file's time, as it is on the clock here.
pub fn when(t: std::time::SystemTime) -> String {
    let n = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64 / 100).unwrap_or(0) + 116_444_736_000_000_000;
    let f = FILETIME { dwLowDateTime: n as u32, dwHighDateTime: (n >> 32) as u32 };
    let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        let _ = windows::Win32::System::Time::FileTimeToSystemTime(&f, &mut u);
        let _ = windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime(None, &u, &mut l);
    }
    stamp(l)[..16].into()
}
/// Local time, to the second.
pub fn now() -> String {
    stamp(unsafe { GetLocalTime() })
}
fn stamp(t: SYSTEMTIME) -> String {
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
pub fn message(s: &str) {
    unsafe { MessageBoxW(None, PCWSTR(wide(s).as_ptr()), w!("Cut"), MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND) };
}

// ------------------------------------------------------------ clipboard

fn clipboard<T>(f: impl FnOnce() -> T) -> Option<T> {
    unsafe {
        // another program may be holding it for a moment
        for _ in 0..25 {
            if OpenClipboard(Some(crate::main_window())).is_ok() {
                let v = f();
                let _ = CloseClipboard();
                return Some(v);
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        None
    }
}
unsafe fn give(format: u32, bytes: &[u8]) -> bool {
    unsafe {
        let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false };
        let to = GlobalLock(m) as *mut u8;
        if to.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
        let _ = GlobalUnlock(m);
        SetClipboardData(format, Some(HANDLE(m.0))).is_ok()
    }
}
/// As PNG for programs that understand it, and as a plain bitmap for the rest.
pub fn copy_image(img: &Img) -> bool {
    let png = img.png();
    let mut dib = vec![0u8; 40 + img.w * img.h * 4];
    for (i, v) in [40u32, img.w as u32, img.h as u32, 1 | 32 << 16, 0, (img.w * img.h * 4) as u32].into_iter().enumerate() {
        dib[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    for (y, row) in img.px.chunks_exact(img.w * 4).rev().enumerate() {
        let to = &mut dib[40 + y * img.w * 4..][..img.w * 4];
        for (d, s) in to.chunks_exact_mut(4).zip(row.chunks_exact(4)) {
            // bitmaps have no see-through parts: those become white
            let a = s[3] as u32;
            for i in 0..3 {
                d[i] = ((s[i] as u32 * a + 255 * (255 - a)) / 255) as u8;
            }
            d[3] = 255;
        }
    }
    clipboard(|| unsafe {
        let _ = EmptyClipboard();
        let a = give(RegisterClipboardFormatW(w!("PNG")), &png);
        let b = give(8, &dib);
        a && b
    })
    .unwrap_or(false)
}
pub fn copy_text(s: &str) -> bool {
    let b: Vec<u8> = wide(&s.replace("\r\n", "\n").replace('\n', "\r\n")).iter().flat_map(|c| c.to_le_bytes()).collect();
    clipboard(|| unsafe {
        let _ = EmptyClipboard();
        give(13, &b)
    })
    .unwrap_or(false)
}
pub fn clipboard_text() -> Option<String> {
    clipboard(|| unsafe {
        let h = GetClipboardData(13).ok()?;
        let m = HGLOBAL(h.0);
        let p = GlobalLock(m) as *const u16;
        if p.is_null() {
            return None;
        }
        let n = GlobalSize(m) / 2;
        let v = std::slice::from_raw_parts(p, n);
        let s = String::from_utf16_lossy(&v[..v.iter().position(|c| *c == 0).unwrap_or(n)]);
        let _ = GlobalUnlock(m);
        Some(s)
    })?
}

// ------------------------------------------------------------ keys and windows

fn key(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}
fn send(v: &[INPUT]) {
    unsafe { SendInput(v, size_of::<INPUT>() as i32) };
}
/// Presses keys together, then lets go of them.
pub fn press(keys: &[VIRTUAL_KEY]) {
    let mut v: Vec<INPUT> = keys.iter().map(|k| key(*k, 0, KEYBD_EVENT_FLAGS(0))).collect();
    v.extend(keys.iter().rev().map(|k| key(*k, 0, KEYEVENTF_KEYUP)));
    send(&v);
}
pub fn type_char(c: char) {
    let mut b = [0u16; 2];
    for u in c.encode_utf16(&mut b) {
        send(&[key(VIRTUAL_KEY(0), *u, KEYEVENTF_UNICODE), key(VIRTUAL_KEY(0), *u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]);
    }
}
pub fn key_down(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) < 0 }
}
/// An unassigned key: harmless, but it counts as input from us, and it stops a lone Win press opening Start.
const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
pub fn front(h: HWND) -> bool {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        if !SetForegroundWindow(h).as_bool() || GetForegroundWindow() != h {
            press(&[NOTHING]);
            let _ = SetForegroundWindow(h);
        }
        GetForegroundWindow() == h
    }
}
pub fn elevated() -> bool {
    unsafe { IsUserAnAdmin().as_bool() }
}
/// Stow, the file explorer that goes with Cut, if it is on this PC.
fn stow() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs\\Stow\\stow.exe");
    p.exists().then_some(p)
}
/// Runs a program as the person at the desk, never as administrator.
fn plainly(exe: &Path, args: &str) -> bool {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    if elevated() { as_user(&exe.to_string_lossy(), args).is_ok() } else { Command::new(exe).raw_arg(args).spawn().is_ok() }
}
pub fn open_folder(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    if stow().is_some_and(|s| plainly(&s, &format!("\"{}\"", dir.display()))) {
        return;
    }
    // through Explorer, so nothing we open inherits administrator rights
    let _ = Command::new(windir().join("explorer.exe")).arg(dir).spawn();
}
pub fn reveal(file: &str) {
    if stow().is_some_and(|s| plainly(&s, &format!("--select \"{file}\""))) {
        return;
    }
    let _ = Command::new(windir().join("explorer.exe")).raw_arg(format!("/select,\"{file}\"")).spawn();
}
/// Asks for a file or a folder, in Stow if it is here, and posts what was chosen. Nothing waits.
pub fn pick(what: &'static str, then: crate::For) {
    static BUSY: AtomicU32 = AtomicU32::new(0);
    // asking again means the last question no longer matters
    let me = BUSY.fetch_add(1, Relaxed) + 1;
    let Some(stow) = stow() else {
        let c = crate::store::cfg();
        let got = if what == "picture" { pick_picture() } else { pick_folder(if then == crate::For::Bugs { &c.bug_dir } else { &c.snip_dir }) };
        if let Some(f) = got {
            post(Act::Picked(then, f.into()));
        }
        return;
    };
    std::thread::spawn(move || {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        let out = std::env::temp_dir().join(format!("cut-pick-{}-{me}.txt", std::process::id()));
        let _ = std::fs::remove_file(&out);
        if !plainly(&stow, &format!("--pick \"{}\" {what}", out.display())) {
            return;
        }
        // half an hour is long enough to choose
        for _ in 0..18_000 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if let Ok(s) = std::fs::read_to_string(&out) {
                let _ = std::fs::remove_file(&out);
                if let Some(f) = s.lines().next().map(PathBuf::from).filter(|f| f.exists()) {
                    post(Act::Picked(then, f));
                }
                return;
            }
            if BUSY.load(Relaxed) != me {
                return;
            }
        }
    });
}
fn windir() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()))
}
pub fn recycle(file: &str) {
    let mut from = wide(file);
    from.push(0);
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0 | FOF_NOERRORUI.0 | FOF_WANTNUKEWARNING.0) as u16, ..Default::default() };
    unsafe { SHFileOperationW(&mut op) };
}
pub fn pick_folder(start: &str) -> Option<String> {
    use windows::Win32::System::Com::*;
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        if let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide(start).as_ptr()), None) {
            let _ = d.SetFolder(&i);
        }
        d.Show(Some(GetForegroundWindow())).ok()?;
        let s = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let r = s.to_string().ok();
        CoTaskMemFree(Some(s.0 as _));
        r
    }
}

/// Opens a picture in a separate Cut. When we are administrator it starts the way the desktop would, so it is not one too.
pub fn view(f: &str) {
    let there = home().join("cut.exe");
    let there = if there.exists() { there } else { exe() };
    if elevated() {
        if let Err(e) = as_user(&there.to_string_lossy(), &format!("\"{f}\"")) {
            crate::dev::log(&format!("view: {e}"));
        }
    } else {
        let _ = Command::new(there).arg(f).spawn();
    }
}
/// Starts a program without our rights, by asking the desktop to do it.
fn as_user(exe: &str, args: &str) -> windows::core::Result<()> {
    use windows::Win32::System::Com::*;
    use windows::Win32::System::Variant::VARIANT;
    use windows::core::{BSTR, Interface};
    unsafe {
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let mut h = 0;
        let desk = all.FindWindowSW(&VARIANT::from(0i32), &VARIANT::default(), SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH)?;
        let b: IShellBrowser = desk.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        let v: IDispatch = b.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
        let s: IShellDispatch2 = v.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
        s.ShellExecute(&BSTR::from(exe), &VARIANT::from(BSTR::from(args)), &VARIANT::default(), &VARIANT::default(), &VARIANT::from(1i32))
    }
}
pub fn pick_picture() -> Option<String> {
    use windows::Win32::System::Com::*;
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let kinds = wide(&crate::pics::KINDS.map(|k| format!("*.{k}")).join(";"));
        d.SetFileTypes(&[Common::COMDLG_FILTERSPEC { pszName: w!("Pictures"), pszSpec: PCWSTR(kinds.as_ptr()) }]).ok()?;
        d.Show(Some(GetForegroundWindow())).ok()?;
        let s = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let r = s.to_string().ok();
        CoTaskMemFree(Some(s.0 as _));
        r
    }
}
/// Windows' own page for choosing what opens pictures. No program may choose for you.
pub fn default_apps() {
    let _ = Command::new(windir().join("explorer.exe")).arg("ms-settings:defaultapps?registeredAppMachine=Cut").spawn();
}

// ------------------------------------------------------------ the shortcut

static WANT_S: AtomicBool = AtomicBool::new(false);
static WANT_P: AtomicBool = AtomicBool::new(false);
/// a shortcut of one's own: its keys held in the high half, 0 for none
static WANT_K: AtomicU32 = AtomicU32::new(0);
/// until when, in milliseconds since Windows started, the next key pressed is the new shortcut
static LISTEN: AtomicU64 = AtomicU64::new(0);
pub const CTRL: u8 = 1;
pub const SHIFT: u8 = 2;
pub const ALT: u8 = 4;
pub const WIN: u8 = 8;
pub fn listen(on: bool) {
    LISTEN.store(if on { 8000 + unsafe { GetTickCount64() } } else { 0 }, Relaxed);
    renew_keys();
}
pub fn listening() -> bool {
    LISTEN.load(Relaxed) > unsafe { GetTickCount64() }
}
pub fn held() -> u8 {
    [(VK_CONTROL, CTRL), (VK_SHIFT, SHIFT), (VK_MENU, ALT), (VK_LWIN, WIN), (VK_RWIN, WIN)].into_iter().filter(|k| key_down(k.0)).fold(0, |a, k| a | k.1)
}
/// Whether this could be a shortcut: a plain letter would make typing impossible.
pub fn fits(mods: u8, key: u16) -> bool {
    let alone = matches!(VIRTUAL_KEY(key), VK_SNAPSHOT | VK_PAUSE | VK_SCROLL | VK_INSERT) || (VK_F1.0..=VK_F24.0).contains(&key);
    alone || mods & (CTRL | ALT | WIN) != 0
}
fn only_a_modifier(key: u16) -> bool {
    matches!(VIRTUAL_KEY(key), VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_MENU | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN | VK_CAPITAL) || key == NOTHING.0 || key == 0
}
/// A key came while listening. Escape gives up; anything unfit is ignored.
pub fn heard(mods: u8, key: u16) {
    if key == VK_ESCAPE.0 && mods == 0 {
        return listen(false);
    }
    if only_a_modifier(key) || !fits(mods, key) {
        return;
    }
    crate::store::change(|c| c.key = Some((mods, key)));
    listen(false);
}
pub fn key_name((mods, key): (u8, u16)) -> String {
    let mut v: Vec<String> = [(CTRL, "Ctrl"), (WIN, "Win"), (ALT, "Alt"), (SHIFT, "Shift")].into_iter().filter(|m| mods & m.0 != 0).map(|m| m.1.to_string()).collect();
    let name = match VIRTUAL_KEY(key) {
        VK_SNAPSHOT => "Print Screen".into(),
        VK_PAUSE => "Pause".into(),
        _ => unsafe {
            let scan = MapVirtualKeyW(key as u32, MAPVK_VK_TO_VSC_EX);
            let mut b = [0u16; 40];
            let far = matches!(VIRTUAL_KEY(key), VK_INSERT | VK_DELETE | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_DIVIDE);
            let n = GetKeyNameTextW(((scan & 0xFF) << 16 | (far as u32) << 24) as i32, &mut b);
            let s = String::from_utf16_lossy(&b[..n.max(0) as usize]);
            if s.is_empty() { format!("Key {key}") } else { s }
        },
    };
    v.push(name);
    v.join(" + ")
}
static EATEN: AtomicU32 = AtomicU32::new(0);
pub static GAME: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
const RENEW: u32 = WM_APP + 9;

/// Sits in front of Windows and takes Win+Shift+S, Print Screen and your own shortcut before it does.
/// Looks at nothing else (except for the one key pressed while Settings asks for a shortcut), and must answer at once or Windows drops it.
unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let vk = VIRTUAL_KEY(k.vkCode as u16);
            if !down && EATEN.load(Relaxed) == k.vkCode {
                EATEN.store(0, Relaxed);
                return LRESULT(1);
            }
            let own = WANT_K.load(Relaxed);
            let ask = down && listening() && !only_a_modifier(vk.0);
            if down && (ask || vk == VK_S || vk == VK_SNAPSHOT || own & 0xFFFF == k.vkCode && own != 0) {
                let mods = held();
                let mine = ask || vk == VK_S && mods == WIN | SHIFT && WANT_S.load(Relaxed) || vk == VK_SNAPSHOT && mods == 0 && WANT_P.load(Relaxed) || own == (mods as u32) << 16 | k.vkCode;
                if mine {
                    if EATEN.swap(k.vkCode, Relaxed) != k.vkCode {
                        // let go of alone, Win would open Start and Alt the menu
                        if mods & (WIN | ALT) != 0 {
                            press(&[NOTHING]);
                        }
                        post(if ask { Act::Heard(mods, vk.0) } else { Act::Snip });
                    }
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}
/// Games whose anti-cheat may dislike keyboard hooks. While one runs, the hook is taken out completely.
const GAMES: [&str; 13] = [
    "fortniteclient-win64-shipping.exe", "valorant-win64-shipping.exe", "valorant.exe", "league of legends.exe", "r5apex.exe", "r5apex_dx12.exe", "cod.exe", "cod24-cod.exe", "bf6.exe", "easyanticheat.exe",
    "easyanticheat_eos.exe", "beservice.exe", "faceitclient.exe",
];
fn game_running() -> bool {
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut ok = Process32FirstW(s, &mut e).is_ok();
        while ok && !found {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            found = GAMES.contains(&String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase().as_str());
            ok = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
        found
    }
}
pub fn renew_keys() {
    unsafe {
        let _ = PostThreadMessageW(THREAD.load(Relaxed), RENEW, WPARAM(0), LPARAM(0));
    }
}
pub fn watch_keys() {
    std::thread::spawn(|| unsafe {
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        std::thread::spawn(|| {
            loop {
                let g = game_running();
                if GAME.swap(g, Relaxed) != g {
                    renew_keys();
                }
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
        });
        let mut on: Option<HHOOK> = None;
        // Windows can silently drop a hook, so it is put back every half minute
        SetTimer(None, 0, 30_000, None);
        let mut m = MSG { message: RENEW, ..Default::default() };
        loop {
            if m.message == RENEW || m.message == WM_TIMER {
                let c = crate::store::cfg();
                WANT_S.store(c.win_shift_s, Relaxed);
                WANT_P.store(c.print_screen, Relaxed);
                WANT_K.store(c.key.map_or(0, |k| (k.0 as u32) << 16 | k.1 as u32), Relaxed);
                if let Some(h) = on.take() {
                    let _ = UnhookWindowsHookEx(h);
                }
                if (c.win_shift_s || c.print_screen || c.key.is_some() || listening()) && !GAME.load(Relaxed) {
                    on = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), GetModuleHandleW(None).ok().map(|m| m.into()), 0).ok();
                }
                if m.message == RENEW {
                    // the plain way still answers Print Screen while the hook is out
                    let _ = UnregisterHotKey(None, 1);
                    if c.print_screen {
                        let _ = RegisterHotKey(None, 1, MOD_NOREPEAT, VK_SNAPSHOT.0 as u32);
                    }
                    let _ = UnregisterHotKey(None, 2);
                    if let Some((m, k)) = c.key {
                        let all = [(CTRL, MOD_CONTROL), (SHIFT, MOD_SHIFT), (ALT, MOD_ALT), (WIN, MOD_WIN)];
                        let m = all.into_iter().filter(|x| m & x.0 != 0).fold(MOD_NOREPEAT, |a, x| a | x.1);
                        let _ = RegisterHotKey(None, 2, m, k as u32);
                    }
                }
            } else if m.message == WM_HOTKEY {
                post(Act::Snip);
            }
            if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                break;
            }
        }
    });
}
/// Windows' own "Print Screen opens Snipping Tool" switch.
pub fn windows_print_screen(on: bool) {
    let v = on as u32;
    unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, w!("Control Panel\\Keyboard"), w!("PrintScreenKeyForSnippingEnabled"), REG_DWORD.0, Some(&v as *const u32 as _), 4);
    }
}

// ------------------------------------------------------------ tray

pub const TRAY: u32 = WM_APP + 2;
fn tray_data(h: HWND) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: TRAY, ..Default::default() };
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        d.hIcon = LoadIconW(Some(inst.into()), PCWSTR(1 as _)).unwrap_or_default();
    }
    for (i, c) in "Cut".encode_utf16().enumerate() {
        d.szTip[i] = c;
    }
    d
}
pub fn tray(h: HWND, on: bool) {
    unsafe {
        let _ = Shell_NotifyIconW(if on { NIM_ADD } else { NIM_DELETE }, &tray_data(h));
    }
}
pub fn tray_menu(h: HWND) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (i, s) in ["Take a snip", "Snips", "Bugs", "Settings", "", "Quit Cut"].iter().enumerate() {
            let _ = if s.is_empty() { AppendMenuW(m, MF_SEPARATOR, 0, None) } else { AppendMenuW(m, MF_STRING, i + 1, PCWSTR(wide(s).as_ptr())) };
        }
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let _ = SetForegroundWindow(h);
        let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, h, None).0;
        let _ = DestroyMenu(m);
        match n {
            1 => post(Act::Snip),
            2..=4 => post(Act::Library(n as usize - 2)),
            6 => post(Act::Quit),
            _ => {}
        }
    }
}

// ------------------------------------------------------------ installing

/// Program Files, not the user's own folders: Cut runs as administrator, so ordinary programs must not be able to replace it.
fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or("C:\\Program Files".into())).join(APP)
}
fn tool(name: &str) -> PathBuf {
    windir().join("System32").join(name)
}
fn schtasks(a: &[&str]) -> bool {
    Command::new(tool("schtasks.exe")).args(a).creation_flags(HIDDEN).status().is_ok_and(|s| s.success())
}
fn powershell(s: &str) {
    let _ = Command::new(tool("WindowsPowerShell\\v1.0\\powershell.exe")).args(["-NoProfile", "-NonInteractive", "-Command", s]).creation_flags(HIDDEN).status();
}
fn start_menu() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Microsoft\\Windows\\Start Menu\\Programs\\Cut.lnk")
}
/// Starts the installed copy, as administrator and without a prompt.
pub fn start_installed() -> bool {
    schtasks(&["/run", "/tn", APP])
}
fn stop_running() {
    if crate::command(3) {
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if !crate::running() {
                break;
            }
        }
    }
}
pub fn install() -> Result<(), String> {
    if !elevated() {
        return Err("Installing Cut needs administrator rights.".into());
    }
    let (dir, there) = (home(), home().join("cut.exe"));
    stop_running();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if exe() != there {
        let mut last = String::new();
        for _ in 0..20 {
            match std::fs::copy(exe(), &there) {
                Ok(_) => {
                    last.clear();
                    break;
                }
                Err(e) => last = e.to_string(),
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        if !last.is_empty() {
            return Err(format!("Could not copy Cut into Program Files: {last}"));
        }
    }
    let licences = exe().with_file_name("LICENSES.txt");
    if exe() != there && licences.is_file() {
        let _ = std::fs::copy(licences, dir.join("LICENSES.txt"));
    }
    let env = |n: &str| std::env::var(n).unwrap_or_default();
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let user = esc(&format!("{}\\{}", env("USERDOMAIN"), env("USERNAME")));
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>Keeps Cut ready for Win+Shift+S.</Description></RegistrationInfo>
<Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
<Principals><Principal id="A"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><AllowHardTerminate>true</AllowHardTerminate><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority><RestartOnFailure><Interval>PT1M</Interval><Count>99</Count></RestartOnFailure></Settings>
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
        return Err("Windows would not let Cut start with the PC.".into());
    }
    let q = |p: &Path| p.to_string_lossy().replace('\'', "''");
    powershell(&format!("$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.Description='Cut';$s.Save()", q(&start_menu()), q(&there), q(&dir)));
    let k = "HKLM\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Cut";
    for (n, v) in [("DisplayName", APP.into()), ("DisplayVersion", env!("CARGO_PKG_VERSION").into()), ("Publisher", env("USERNAME")), ("DisplayIcon", format!("{},0", there.display())), ("InstallLocation", dir.display().to_string()), ("UninstallString", format!("\"{}\" --uninstall", there.display()))] {
        let _ = Command::new(tool("reg.exe")).args(["add", k, "/f", "/v", n, "/d", &v]).creation_flags(HIDDEN).status();
    }
    offer_pictures(&there, true);
    if !start_installed() {
        return Err("Cut is installed but did not start. It will start the next time you sign in.".into());
    }
    Ok(())
}
/// Puts Cut in "Open with" and in the list of default programs, for pictures.
fn offer_pictures(exe: &Path, on: bool) {
    unsafe {
        let set = |k: &str, n: &str, v: &str| {
            let v = wide(v);
            let _ = RegSetKeyValueW(HKEY_LOCAL_MACHINE, PCWSTR(wide(k).as_ptr()), PCWSTR(wide(n).as_ptr()), REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2);
        };
        let c = "Software\\Classes\\Cut.Picture";
        let mine = "Software\\Cut\\Capabilities";
        let app = "Software\\Classes\\Applications\\cut.exe";
        if on {
            let e = exe.to_string_lossy();
            let open = format!("\"{e}\" \"%1\"");
            set(c, "", "Picture");
            set(&format!("{c}\\DefaultIcon"), "", &format!("{e},0"));
            set(&format!("{c}\\Application"), "ApplicationName", "Cut");
            set(&format!("{c}\\shell\\open\\command"), "", &open);
            set(app, "FriendlyAppName", "Cut");
            set(&format!("{app}\\shell\\open\\command"), "", &open);
            set(mine, "ApplicationName", "Cut");
            set(mine, "ApplicationDescription", "Snips and pictures");
            set(mine, "ApplicationIcon", &format!("{e},0"));
            for k in crate::pics::KINDS {
                set(&format!("{mine}\\FileAssociations"), &format!(".{k}"), "Cut.Picture");
                set(&format!("Software\\Classes\\.{k}\\OpenWithProgids"), "Cut.Picture", "");
            }
            set("Software\\RegisteredApplications", "Cut", mine);
        } else {
            for k in [c, app, "Software\\Cut"] {
                let _ = RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(wide(k).as_ptr()));
            }
            for k in crate::pics::KINDS {
                let _ = RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, PCWSTR(wide(&format!("Software\\Classes\\.{k}\\OpenWithProgids")).as_ptr()), w!("Cut.Picture"));
            }
            let _ = RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, w!("Software\\RegisteredApplications"), w!("Cut"));
        }
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}
/// Takes the program away and gives the shortcuts back to Windows. Snips and bugs stay.
pub fn uninstall() {
    if !elevated() {
        unsafe { ShellExecuteW(None, w!("runas"), PCWSTR(wide(&exe().to_string_lossy()).as_ptr()), w!("--uninstall"), None, SW_SHOWNORMAL) };
        return;
    }
    stop_running();
    schtasks(&["/delete", "/f", "/tn", APP]);
    offer_pictures(&exe(), false);
    windows_print_screen(true);
    let _ = std::fs::remove_file(start_menu());
    let _ = Command::new(tool("reg.exe")).args(["delete", "HKLM\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Cut", "/f"]).creation_flags(HIDDEN).status();
    message("Cut has been removed. Win + Shift + S opens Snipping Tool again. Your snips and bugs were not touched.");
    if exe().parent() == Some(&home()) {
        // a running program cannot delete itself: a helper waits, then removes only what we installed
        let d = home().to_string_lossy().replace('\'', "''");
        let _ = Command::new(tool("WindowsPowerShell\\v1.0\\powershell.exe"))
            .args(["-NoProfile", "-NonInteractive", "-Command", &format!("Start-Sleep 2; Remove-Item -LiteralPath '{d}\\cut.exe','{d}\\LICENSES.txt' -Force -EA 0; Remove-Item -LiteralPath '{d}'")])
            .creation_flags(HIDDEN)
            .spawn();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcuts() {
        assert!(!fits(0, VK_A.0) && !fits(SHIFT, VK_A.0), "a letter alone is for typing");
        assert!(fits(CTRL | SHIFT, VK_X.0) && fits(0, VK_F9.0));
        assert_eq!(key_name((CTRL | SHIFT, VK_X.0)), "Ctrl + Shift + X");
        assert_eq!(key_name((0, VK_F9.0)), "F9");
    }
}
