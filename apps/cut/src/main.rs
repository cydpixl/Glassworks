#![windows_subsystem = "windows"]
//! Cut. One small program that is always running and answers Win + Shift + S.
//!   cut                opens the library (starting Cut first if it is not running)
//!   cut --background   the part that stays running
//!   cut picture.png    looks at a picture, in a separate program without administrator rights
//!   cut --snip         takes a snip, as the shortcut does
//!   cut --install / --uninstall
mod agent;
mod brain;
mod dev;
mod editor;
mod gfx;
mod gpu;
#[allow(dead_code)]
mod ic;
mod library;
mod look;
mod overlay;
mod pics;
mod shot;
mod store;
mod sys;
mod toast;
mod ui;
mod viewer;

use brain::{Ready, Taken};
use gfx::{P, R, p, r};
use shot::Img;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use store::{Dest, Snip};
use ui::Kind;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Things that can be done with a finished snip.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    Edit,
    Copy,
    Save,
    Words,
    Bug,
    Agent,
    Pin,
    Delete,
}
/// Work for the main thread. Windows only ask; it all happens here, one at a time.
pub enum Act {
    Snip,
    /// from a button, once our own window is out of the way
    SnipSoon,
    PickPicture,
    /// the chosen file, and what it was for
    Picked(For, PathBuf),
    /// a new shortcut was pressed in Settings
    Heard(u8, u16),
    Full(bool),
    Cancel(isize),
    Taken { img: Img, lasso: Option<Vec<P>>, title: String, app: String, from: isize },
    Finished { id: u64, dest: Dest, result: Result<Arc<Ready>, String> },
    Do(Do, Arc<Ready>),
    DoSaved(Do, Snip),
    Edited { what: Do, ready: Arc<Ready>, note: String },
    Tell(Note),
    HandBugs,
    PickFolder(bool),
    Library(usize),
    Close(isize),
    CloseTop,
    CloseToast,
    Minimise,
    Maximise,
    PinZoom(f32),
    Quit,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum For {
    View,
    Snips,
    Bugs,
}
/// News for every open window.
#[derive(Clone)]
pub enum Note {
    Ready(Arc<Ready>),
    Status { id: u64, head: String, sub: String, bad: bool },
    Page(usize),
    Closing,
    Pic(PathBuf, Result<Arc<pics::Pic>, String>),
    Thumb(PathBuf, Option<Arc<Img>>),
}

static MAIN: AtomicIsize = AtomicIsize::new(0);
static COMMAND: AtomicU32 = AtomicU32::new(0);
static QUEUE: Mutex<VecDeque<Act>> = Mutex::new(VecDeque::new());
const WAKE: u32 = WM_APP + 1;

pub fn main_window() -> HWND {
    HWND(MAIN.load(Relaxed) as _)
}
pub fn post(a: Act) {
    QUEUE.lock().unwrap().push_back(a);
    unsafe {
        let _ = PostMessageW(Some(main_window()), WAKE, WPARAM(0), LPARAM(0));
    }
}
/// Hands waiting news to the test bench, which has no message loop.
pub fn deliver(f: &mut dyn FnMut(&Note)) {
    let all: Vec<Act> = QUEUE.lock().unwrap().drain(..).collect();
    for a in all {
        if let Act::Tell(n) = a {
            f(&n);
        }
    }
}
fn say(id: u64, head: &str, sub: &str, bad: bool) {
    post(Act::Tell(Note::Status { id, head: head.into(), sub: sub.into(), bad }));
}
fn find_running() -> Option<HWND> {
    unsafe { FindWindowW(w!("Cut.Main"), None).ok() }
}
pub fn running() -> bool {
    find_running().is_some()
}
/// Asks the Cut that is running: 1 library, 2 snip, 3 quit.
pub fn command(n: usize) -> bool {
    let Some(h) = find_running() else { return false };
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        PostMessageW(Some(h), RegisterWindowMessageW(w!("Cut.Command")), WPARAM(n), LPARAM(0)).is_ok()
    }
}

#[derive(Default)]
struct App {
    overlay: Option<HWND>,
    toast: Option<HWND>,
    library: Option<HWND>,
    /// this is the picture viewer: a separate program that keeps no snips
    viewer: bool,
    /// where a window was before it filled the screen
    before: Option<(HWND, WINDOWPLACEMENT)>,
}
fn alive(h: &mut Option<HWND>) -> Option<HWND> {
    if h.is_some_and(|h| unsafe { !IsWindow(Some(h)).as_bool() }) {
        *h = None;
    }
    *h
}
fn work_area() -> (R, f32) {
    unsafe {
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let m = MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        let a = i.rcWork;
        (R { l: a.left as f32, t: a.top as f32, r: a.right as f32, b: a.bottom as f32 }, x as f32 / 96.0)
    }
}
fn send(id: u64, words: String, what: agent::What, enter: bool) {
    let Some(t) = agent::find() else {
        let what = if store::cfg().agent == "Auto" { "No AI app is open".to_string() } else { format!("{} is not open", store::cfg().agent) };
        return say(id, &what, "It is copied", true);
    };
    std::thread::spawn(move || match agent::give(&t, what, &words, enter) {
        Ok(()) => say(id, &format!("{} {}", if enter { "Sent to" } else { "Pasted into" }, t.name), "", false),
        Err(e) => say(id, "Copied, not pasted", &e, true),
    });
}
impl App {
    fn close_toast(&mut self) {
        if let Some(h) = alive(&mut self.toast) {
            ui::close(h);
        }
        self.toast = None;
    }
    fn close_overlay(&mut self, back_to: isize) {
        if let Some(h) = alive(&mut self.overlay) {
            ui::close(h);
            if back_to != 0 {
                sys::front(HWND(back_to as _));
            }
        }
        self.overlay = None;
    }
    fn snip(&mut self) {
        if alive(&mut self.overlay).is_some() {
            return;
        }
        let t = std::time::Instant::now();
        let from = shot::describe(unsafe { GetForegroundWindow() });
        let Some(s) = shot::grab() else { return };
        let mut at = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut at);
        }
        let o = overlay::Overlay::new(s, from, p(at.x as f32, at.y as f32));
        let a = o.area();
        self.overlay = ui::open(Kind::Overlay, "Cut", a, Box::new(o));
        dev::log(&format!("overlay up in {} ms", t.elapsed().as_millis()));
    }
    fn status_for(r: &Ready) -> String {
        let mut s = format!("{} × {}", r.out.w, r.out.h);
        if !r.hides.is_empty() {
            s += ", private info covered";
        }
        s
    }
    fn perform(&mut self, what: Do, r: Arc<Ready>, note: String) {
        let id = r.snip.id;
        match what {
            Do::Edit => {
                self.close_toast();
                let (a, k) = work_area();
                let w = (r.raw.w as f32 / k + 150.0).clamp(980.0, (a.w() / k * 0.86).max(900.0)) * k;
                let h = (r.raw.h as f32 / k + 190.0).clamp(600.0, (a.h() / k * 0.88).max(540.0)) * k;
                ui::open(Kind::Normal, "Cut", R::mid(a.c(), w, h), Box::new(editor::Editor::new(r)));
            }
            Do::Copy => {
                if sys::copy_image(&r.out) {
                    say(id, "Copied", &Self::status_for(&r), false);
                } else {
                    say(id, "Could not copy", "Another program is using the clipboard. Try again", true);
                }
            }
            Do::Save => say(id, "Saved", "", false),
            Do::Words => {
                if r.snip.text.trim().is_empty() {
                    say(id, "No words found", "", true);
                } else if sys::copy_text(&r.snip.text) {
                    say(id, "Words copied", &format!("{} words", r.snip.text.split_whitespace().count()), false);
                }
            }
            Do::Bug => {
                let place = if r.snip.app.is_empty() { r.snip.name() } else { format!("{}, \"{}\"", r.snip.app, r.snip.name()) };
                std::thread::spawn(move || match store::add_bug(&r.out, &place, &note, &r.snip.text) {
                    Ok(n) => say(id, &format!("Added as Bug {n}"), "", false),
                    Err(e) => say(id, "Not added", &e, true),
                });
            }
            Do::Agent => {
                if !sys::copy_image(&r.out) {
                    return say(id, "Could not copy", "Another program is using the clipboard. Try again", true);
                }
                // a typed note is a finished message, so it goes
                let enter = store::cfg().agent_enter || !note.is_empty();
                send(id, note, agent::What::Paste, enter);
            }
            Do::Pin => {
                self.close_toast();
                let (a, k) = work_area();
                let (w, h) = (r.snip_w(), r.snip_h());
                let z = (a.w() * 0.5 / w).min(a.h() * 0.5 / h).min(k);
                ui::open(Kind::Pin, "Cut pin", R::mid(a.c(), (w * z).max(80.0), (h * z).max(50.0)), Box::new(toast::Pin(r.out.clone())));
            }
            Do::Delete => {
                store::remove(&r.snip);
                self.close_toast();
                ui::tell(&Note::Status { id, head: "Deleted".into(), sub: String::new(), bad: false });
            }
        }
    }
    fn act(&mut self, a: Act) {
        match a {
            Act::Snip => self.snip(),
            Act::SnipSoon => {
                if let Some(h) = alive(&mut self.library) {
                    unsafe {
                        let _ = ShowWindow(h, SW_MINIMIZE);
                    }
                }
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(260));
                    post(Act::Snip);
                });
            }
            Act::PickPicture => {
                sys::pick("picture", For::View);
            }
            Act::Picked(what, f) => {
                let s = f.to_string_lossy().into_owned();
                match what {
                    For::View => sys::view(&s),
                    For::Snips => store::change(|c| c.snip_dir = s),
                    For::Bugs => store::change(|c| c.bug_dir = s),
                }
                if what != For::View {
                    ui::tell(&Note::Page(2));
                }
            }
            Act::Heard(mods, key) => {
                sys::heard(mods, key);
                ui::tell(&Note::Page(2));
            }
            Act::Full(on) => self.full(on),
            Act::Cancel(from) => self.close_overlay(from),
            Act::Taken { img, lasso, title, app, from } => {
                self.close_overlay(from);
                self.close_toast();
                let id = store::new_id();
                let (a, k) = work_area();
                let (w, h) = (toast::W * k, toast::H * k);
                let toast = toast::Toast::new(id, &img);
                self.toast = ui::open(Kind::Popup, "Cut", r(a.r - w - 16.0 * k, a.b - h - 16.0 * k, w, h), Box::new(toast));
                let dest = store::cfg().dest;
                std::thread::spawn(move || {
                    brain::threads_ready();
                    let t = std::time::Instant::now();
                    let result = brain::work(Taken { id, img, lasso, title, app }).map(Arc::new);
                    dev::log(&format!("snip ready in {} ms", t.elapsed().as_millis()));
                    post(Act::Finished { id, dest, result });
                });
            }
            Act::Finished { id, dest, result } => match result {
                Ok(r) => {
                    ui::tell(&Note::Ready(r.clone()));
                    let copied = sys::copy_image(&r.out);
                    let sub = Self::status_for(&r);
                    match dest {
                        Dest::Copy if copied => ui::tell(&Note::Status { id, head: "Copied".into(), sub, bad: false }),
                        Dest::Copy => ui::tell(&Note::Status { id, head: "Saved, not copied".into(), sub: "Another program is using the clipboard".into(), bad: true }),
                        Dest::Bugs => {
                            ui::tell(&Note::Status { id, head: "Adding to Bugs".into(), sub, bad: false });
                            self.perform(Do::Bug, r, String::new());
                        }
                        Dest::Agent => {
                            ui::tell(&Note::Status { id, head: "Pasting".into(), sub, bad: false });
                            self.perform(Do::Agent, r, String::new());
                        }
                    }
                }
                Err(e) => ui::tell(&Note::Status { id, head: "That snip was not saved".into(), sub: e, bad: true }),
            },
            Act::Do(what, r) => self.perform(what, r, String::new()),
            Act::DoSaved(Do::Delete, s) => {
                store::remove(&s);
                ui::tell(&Note::Status { id: s.id, head: "Deleted".into(), sub: String::new(), bad: false });
            }
            Act::DoSaved(what, s) => match brain::reopen(&s) {
                Some(r) => self.perform(what, Arc::new(r), String::new()),
                None => say(s.id, "That picture is gone", "Its file was moved or deleted", true),
            },
            Act::Edited { what, ready, note } if self.viewer => {
                if what != Do::Save {
                    return self.perform(what, ready, note);
                }
                // the picture itself is never written over
                let f = Path::new(&ready.snip.file);
                let stem = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let to = (1..).map(|n| f.with_file_name(if n == 1 { format!("{stem} (edited).png") } else { format!("{stem} (edited {n}).png") })).find(|p| !p.exists()).unwrap();
                match std::fs::write(&to, ready.out.png()) {
                    Ok(()) => say(ready.snip.id, "Saved beside it", &to.file_name().unwrap_or_default().to_string_lossy(), false),
                    Err(e) => say(ready.snip.id, "Not saved", &e.to_string(), true),
                }
            }
            Act::Edited { what, ready, note } => {
                let mut s = ready.snip.clone();
                match store::keep(&mut s, &ready.out) {
                    Ok(()) => {
                        let ready = Arc::new(Ready { snip: s, raw: ready.raw.clone(), base: ready.base.clone(), out: ready.out.clone(), hides: vec![] });
                        ui::tell(&Note::Ready(ready.clone()));
                        self.perform(what, ready, note);
                    }
                    Err(e) => say(s.id, "Not saved", &e, true),
                }
            }
            Act::Tell(n) => ui::tell(&n),
            Act::HandBugs => {
                let words = store::bug_prompt();
                sys::copy_text(&words);
                send(0, words, agent::What::Nothing, true);
            }
            Act::PickFolder(bugs) => {
                sys::pick("folder", if bugs { For::Bugs } else { For::Snips });
            }
            Act::Library(page) => {
                if let Some(h) = alive(&mut self.library) {
                    ui::tell(&Note::Page(page));
                    sys::front(h);
                } else {
                    let (a, k) = work_area();
                    let (w, h) = ((1160.0 * k).min(a.w() * 0.92), (760.0 * k).min(a.h() * 0.92));
                    self.library = ui::open(Kind::Normal, "Cut", R::mid(a.c(), w, h), Box::new(library::Library::new(page)));
                }
            }
            Act::Close(h) => ui::close_kindly(HWND(h as _)),
            Act::CloseTop => ui::close_kindly(ours()),
            Act::CloseToast => self.close_toast(),
            Act::Minimise => unsafe {
                let _ = ShowWindow(ours(), SW_MINIMIZE);
            },
            Act::Maximise => unsafe {
                let h = ours();
                let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
            },
            Act::PinZoom(d) => unsafe {
                let mut at = POINT::default();
                let _ = GetCursorPos(&mut at);
                let h = WindowFromPoint(at);
                let mut a = RECT::default();
                if ui::is_ours(h) && GetWindowRect(h, &mut a).is_ok() {
                    let (w, ht) = ((a.right - a.left) as f32, (a.bottom - a.top) as f32);
                    let z = 1.1f32.powf(d).clamp(80.0 / w.min(ht * 2.0), 6000.0 / w.max(ht));
                    let b = R::mid(p((a.left + a.right) as f32 / 2.0, (a.top + a.bottom) as f32 / 2.0), w * z, ht * z);
                    let _ = SetWindowPos(h, None, b.l as i32, b.t as i32, b.w() as i32, b.h() as i32, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            },
            Act::Quit => unsafe { PostQuitMessage(0) },
        }
    }
}
impl App {
    /// Fills the whole screen with the window in use, or puts it back.
    fn full(&mut self, on: bool) {
        unsafe {
            let h = ours();
            if h.is_invalid() {
                return;
            }
            if on {
                let mut was = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let _ = GetWindowPlacement(h, &mut was);
                self.before = Some((h, was));
                let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut i);
                let a = i.rcMonitor;
                SetWindowLongPtrW(h, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as isize);
                let _ = SetWindowPos(h, Some(HWND_TOP), a.left, a.top, a.right - a.left, a.bottom - a.top, SWP_FRAMECHANGED);
            } else if let Some((_, was)) = self.before.take_if(|b| b.0 == h) {
                SetWindowLongPtrW(h, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE).0 as isize);
                let _ = SetWindowPlacement(h, &was);
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
            }
        }
    }
}
unsafe extern "system" fn plain_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, wp, lp) }
}
/// Looks at one picture, in a program of its own: files from anywhere are never opened with administrator rights.
fn look_at(f: PathBuf) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain_proc), hInstance: inst, lpszClassName: w!("Cut.Viewer"), ..Default::default() });
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("Cut.Viewer"), w!("Cut"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None) else { return };
        MAIN.store(h.0 as isize, Relaxed);
        let (a, k) = work_area();
        let (w, ht) = pics::size(&f).unwrap_or((900, 600));
        // snug around the picture, but never so small that the controls do not fit
        let w = (w as f32 + 40.0 * k).min(a.w() * 0.84).max(900.0 * k).min(a.w());
        let ht = (ht as f32 + 220.0 * k).min(a.h() * 0.88).max(600.0 * k).min(a.h());
        let title = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if ui::open(Kind::Normal, &title, R::mid(a.c(), w, ht), Box::new(viewer::Viewer::new(f))).is_none() {
            return;
        }
        let mut app = App { viewer: true, ..Default::default() };
        let mut m = MSG::default();
        while ui::count() > 0 && GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            loop {
                let a = QUEUE.lock().unwrap().pop_front();
                let Some(a) = a else { break };
                app.act(a);
            }
        }
        gfx::finish();
    }
}
impl Ready {
    /// Size as it was on screen, before any enlarging.
    fn snip_w(&self) -> f32 {
        self.raw.w as f32
    }
    fn snip_h(&self) -> f32 {
        self.raw.h as f32
    }
}
/// The Cut window in use, never anyone else's.
fn ours() -> HWND {
    let used = HWND(ui::USED.load(Relaxed) as _);
    [used, unsafe { GetForegroundWindow() }].into_iter().find(|h| ui::is_ours(*h)).unwrap_or_default()
}

unsafe extern "system" fn main_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if m == COMMAND.load(Relaxed) && m != 0 {
            match wp.0 {
                1 => post(Act::Library(0)),
                2 => post(Act::Snip),
                3 => post(Act::Quit),
                _ => {}
            }
            return LRESULT(0);
        }
        match m {
            sys::TRAY => match lp.0 as u32 {
                WM_LBUTTONUP => post(Act::Library(0)),
                WM_RBUTTONUP => sys::tray_menu(h),
                _ => {}
            },
            _ => return DefWindowProcW(h, m, wp, lp),
        }
        LRESULT(0)
    }
}
/// The part that stays. Returns when Cut quits.
fn stay(library: bool) {
    unsafe {
        // a test profile runs beside the real one and leaves the keyboard and the tray alone
        let test = std::env::var_os("CUT_DATA").is_some();
        let Ok(_only) = CreateMutexW(None, false, if test { w!("Local\\Cut.Test") } else { w!("Local\\Cut.Only") }) else { return };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(main_proc), hInstance: inst, lpszClassName: w!("Cut.Main"), ..Default::default() });
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("Cut.Main"), w!("Cut"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None) else { return };
        MAIN.store(h.0 as isize, Relaxed);
        let cmd = RegisterWindowMessageW(w!("Cut.Command"));
        COMMAND.store(cmd, Relaxed);
        // Cut runs as administrator; the Start menu entry does not, and still has to reach it
        let _ = ChangeWindowMessageFilterEx(h, cmd, MSGFLT_ALLOW, None);
        let taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
        let _ = ChangeWindowMessageFilterEx(h, taskbar, MSGFLT_ALLOW, None);
        if !test {
            sys::tray(h, true);
            if store::cfg().print_screen {
                sys::windows_print_screen(false);
            }
            sys::watch_keys();
        }
        // warm up fonts and graphics, so the first snip is as quick as the rest
        let _ = gfx::core().paint(64, 64, true, |g| {
            g.text("Cut", p(0.0, 4.0), gfx::Al::L, 14.0, 600, gfx::rgb(0xFFFFFF), 50.0);
            g.icon(ic::X, p(20.0, 20.0), 14.0, gfx::rgb(0xFFFFFF), false);
            let l = ui::look();
            let (room, scene) = l.back.scene(&l.plain);
            g.room(&room, &scene, 0.0, 1.0);
            g.glass(&gfx::Glass::clear(vec![gfx::Drop::pill(r(4.0, 4.0, 50.0, 30.0))]), 0.5, 0.0, 0.0, p(0.0, 0.0), true);
        });
        if library {
            post(Act::Library(0));
        }
        let mut app = App::default();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == taskbar && m.hwnd == h {
                // Explorer restarted
                sys::tray(h, true);
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            // wakes can be lost inside a menu or a dialog, so always look
            loop {
                let a = QUEUE.lock().unwrap().pop_front();
                let Some(a) = a else { break };
                app.act(a);
            }
        }
        sys::tray(h, false);
        ui::close_all();
        gfx::finish();
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let a: Vec<String> = std::env::args().skip(1).collect();
    let file = a.first().filter(|s| !s.starts_with("--")).and_then(|s| std::path::absolute(s).ok());
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(if file.is_some() { w!("Cut.Viewer") } else { w!("Cut.App") });
    }
    if let Some(f) = file {
        return look_at(f);
    }
    match a.first().map(String::as_str) {
        Some("--background") => stay(false),
        Some("--install") => {
            if let Err(e) = sys::install() {
                sys::message(&e);
                std::process::exit(1);
            }
        }
        Some("--uninstall") => sys::uninstall(),
        Some("--snip") => {
            command(2);
        }
        Some("--dev") => dev::run(&a[1..]),
        _ => {
            if command(1) {
                return;
            }
            if std::env::var_os("CUT_DATA").is_none() && sys::start_installed() {
                for _ in 0..60 {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    if command(1) {
                        return;
                    }
                }
            }
            stay(true);
        }
    }
}
