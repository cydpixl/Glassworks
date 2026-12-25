//! Minimal, safe-enough binding to libmpv (loaded at runtime from beside the exe).
//! libmpv decodes through FFmpeg, which is where "plays everything" comes from.
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::PathBuf;
use std::sync::OnceLock;

type H = *mut c_void;
#[repr(C)]
pub struct RawEvent {
    pub id: c_int,
    pub error: c_int,
    pub userdata: u64,
    pub data: *mut c_void,
}
#[repr(C)]
struct EndFile {
    reason: c_int,
    error: c_int,
}
#[repr(C)]
struct Property {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Param {
    kind: c_int,
    data: *mut c_void,
}
#[repr(C)]
struct GlInit {
    get_proc: extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    ctx: *mut c_void,
}
#[repr(C)]
struct GlFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    fmt: c_int,
}

macro_rules! api { ($($n:ident : fn($($a:ty),*) $(-> $r:ty)?;)*) => {
    struct Api { _lib: Library, $($n: unsafe extern "C" fn($($a),*) $(-> $r)?,)* }
    impl Api { unsafe fn load(lib: Library) -> Result<Api, String> { unsafe {
        $( let $n = *lib.get::<unsafe extern "C" fn($($a),*) $(-> $r)?>(concat!("mpv_", stringify!($n)).as_bytes()).map_err(|e| e.to_string())?; )*
        Ok(Api { $($n,)* _lib: lib })
    } } }
} }
api! {
    create: fn() -> H;
    initialize: fn(H) -> c_int;
    terminate_destroy: fn(H);
    set_option_string: fn(H, *const c_char, *const c_char) -> c_int;
    set_property_string: fn(H, *const c_char, *const c_char) -> c_int;
    get_property_string: fn(H, *const c_char) -> *mut c_char;
    free: fn(*mut c_void);
    command: fn(H, *mut *const c_char) -> c_int;
    set_property_async: fn(H, u64, *const c_char, c_int, *mut c_void) -> c_int;
    command_async: fn(H, u64, *mut *const c_char) -> c_int;
    wait_event: fn(H, f64) -> *mut RawEvent;
    set_wakeup_callback: fn(H, Option<extern "C" fn(*mut c_void)>, *mut c_void);
    observe_property: fn(H, u64, *const c_char, c_int) -> c_int;
    error_string: fn(c_int) -> *const c_char;
    render_context_create: fn(*mut H, H, *mut Param) -> c_int;
    render_context_set_update_callback: fn(H, Option<extern "C" fn(*mut c_void)>, *mut c_void);
    render_context_update: fn(H) -> u64;
    render_context_render: fn(H, *mut Param) -> c_int;
    render_context_free: fn(H);
}
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

pub fn warm() {
    let _ = api();
}
fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| {
        let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default();
        // Only ever load from known folders, never from the current directory.
        let places = [dir.join("libmpv-2.dll"), dir.join("../../vendor/mpv/libmpv-2.dll"), dir.join("../../../vendor/mpv/libmpv-2.dll")];
        let p = places.iter().find(|p| p.exists()).ok_or("libmpv-2.dll is missing from the Reel folder")?;
        let p = p.canonicalize().map_err(|e| e.to_string())?;
        unsafe { Api::load(Library::new(&p).map_err(|e| e.to_string())?) }
    })
    .as_ref()
    .map_err(|e| e.clone())
}

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}

#[derive(Debug, PartialEq, Clone)]
pub enum Event {
    None,
    Loaded,
    Eof,
    Failed(String),
    Restart,
    /// a watched property and its new value
    Changed(String, Option<String>),
    Other,
}

type Waker = Box<dyn Fn() + Send + Sync>;
extern "C" fn wake(ctx: *mut c_void) {
    unsafe { (*(ctx as *const Waker))() }
}

pub struct Mpv {
    api: &'static Api,
    h: H,
    rc: H,
    _wakers: Vec<Box<Waker>>,
    windowed: bool,
}
unsafe impl Send for Mpv {}

pub type ProcLoader<'a> = &'a dyn Fn(&CStr) -> *const c_void;
extern "C" fn get_proc(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    unsafe { (*(ctx as *const ProcLoader))(CStr::from_ptr(name)) as *mut c_void }
}

impl Mpv {
    pub fn new(opts: &[(&str, &str)]) -> Result<Self, String> {
        let api = api()?;
        unsafe {
            let h = (api.create)();
            if h.is_null() {
                return Err("The media engine could not start".into());
            }
            let me = Mpv { api, h, rc: std::ptr::null_mut(), _wakers: vec![], windowed: false };
            for (k, v) in opts {
                let r = (api.set_option_string)(h, c(k).as_ptr(), c(v).as_ptr());
                if r < 0 {
                    eprintln!("mpv option {k}={v}: {}", me.err(r));
                }
            }
            let r = (api.initialize)(h);
            if r < 0 {
                return Err(me.err(r));
            }
            Ok(me)
        }
    }
    fn err(&self, code: c_int) -> String {
        unsafe { CStr::from_ptr((self.api.error_string)(code)).to_string_lossy().into_owned() }
    }
    pub fn on_wake(&mut self, f: impl Fn() + Send + Sync + 'static) {
        let b: Box<Waker> = Box::new(Box::new(f));
        unsafe { (self.api.set_wakeup_callback)(self.h, Some(wake), &*b as *const Waker as *mut c_void) }
        self._wakers.push(b);
    }
    pub fn init_gl(&mut self, loader: ProcLoader, on_frame: impl Fn() + Send + Sync + 'static) -> Result<(), String> {
        let init = GlInit { get_proc, ctx: &loader as *const ProcLoader as *mut c_void };
        self.windowed = true;
        self.make_rc(c"opengl", Some(&init), on_frame)
    }
    pub fn init_sw(&mut self) -> Result<(), String> {
        self.make_rc(c"sw", None, || {})
    }
    fn make_rc(&mut self, kind: &CStr, gl: Option<&GlInit>, on_frame: impl Fn() + Send + Sync + 'static) -> Result<(), String> {
        let mut p = vec![Param { kind: 1, data: kind.as_ptr() as *mut c_void }];
        if let Some(g) = gl {
            p.push(Param { kind: 2, data: g as *const GlInit as *mut c_void });
        }
        p.push(Param { kind: 0, data: std::ptr::null_mut() });
        unsafe {
            let r = (self.api.render_context_create)(&mut self.rc, self.h, p.as_mut_ptr());
            if r < 0 {
                return Err(self.err(r));
            }
            let b: Box<Waker> = Box::new(Box::new(on_frame));
            (self.api.render_context_set_update_callback)(self.rc, Some(wake), &*b as *const Waker as *mut c_void);
            self._wakers.push(b);
        }
        Ok(())
    }
    /// True when a new frame should be drawn.
    pub fn frame_ready(&self) -> bool {
        !self.rc.is_null() && unsafe { (self.api.render_context_update)(self.rc) & 1 != 0 }
    }
    pub fn render_gl(&self, fbo: u32, w: i32, h: i32) {
        if self.rc.is_null() {
            return;
        }
        let mut f = GlFbo { fbo: fbo as c_int, w, h, fmt: 0x8058 };
        let (mut flip, mut block): (c_int, c_int) = (1, 0);
        let mut p = [
            Param { kind: 3, data: &mut f as *mut _ as *mut c_void },
            Param { kind: 4, data: &mut flip as *mut _ as *mut c_void },
            Param { kind: 12, data: &mut block as *mut _ as *mut c_void },
            Param { kind: 0, data: std::ptr::null_mut() },
        ];
        unsafe { (self.api.render_context_render)(self.rc, p.as_mut_ptr()) };
    }
    /// Software render to tightly packed RGBA.
    pub fn render_sw(&self, w: usize, h: usize) -> Option<Vec<u8>> {
        let mut size = [w as c_int, h as c_int];
        // libmpv wants a 64-byte aligned stride for speed; it accepts any multiple of 4.
        let mut stride: usize = w * 4;
        let mut buf = vec![0u8; stride * h];
        let mut p = [
            Param { kind: 17, data: size.as_mut_ptr() as *mut c_void },
            Param { kind: 18, data: c"rgb0".as_ptr() as *mut c_void },
            Param { kind: 19, data: &mut stride as *mut _ as *mut c_void },
            Param { kind: 20, data: buf.as_mut_ptr() as *mut c_void },
            Param { kind: 0, data: std::ptr::null_mut() },
        ];
        let r = unsafe { (self.api.render_context_render)(self.rc, p.as_mut_ptr()) };
        if r < 0 {
            return None;
        }
        buf.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        Some(buf)
    }
    pub fn cmd(&self, args: &[&str]) -> Result<(), String> {
        let cs: Vec<CString> = args.iter().map(|a| c(a)).collect();
        let mut ps: Vec<*const c_char> = cs.iter().map(|a| a.as_ptr()).chain([std::ptr::null()]).collect();
        let r = unsafe { (self.api.command)(self.h, ps.as_mut_ptr()) };
        if r < 0 { Err(self.err(r)) } else { Ok(()) }
    }
    /// Fire and forget: never blocks the UI thread.
    pub fn send(&self, args: &[&str]) {
        let cs: Vec<CString> = args.iter().map(|a| c(a)).collect();
        let mut ps: Vec<*const c_char> = cs.iter().map(|a| a.as_ptr()).chain([std::ptr::null()]).collect();
        unsafe { (self.api.command_async)(self.h, 0, ps.as_mut_ptr()) };
    }
    /// In the window this only queues the change, in order with `send`: waiting for the engine, while the
    /// engine waits for the window to take a frame, is how a player freezes.
    pub fn set(&self, k: &str, v: &str) -> bool {
        if self.windowed {
            let v = c(v);
            let mut p = v.as_ptr();
            return unsafe { (self.api.set_property_async)(self.h, 0, c(k).as_ptr(), 1, &mut p as *mut _ as *mut c_void) >= 0 };
        }
        unsafe { (self.api.set_property_string)(self.h, c(k).as_ptr(), c(v).as_ptr()) >= 0 }
    }
    pub fn get(&self, k: &str) -> Option<String> {
        unsafe {
            let p = (self.api.get_property_string)(self.h, c(k).as_ptr());
            if p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.api.free)(p as *mut c_void);
            Some(s)
        }
    }
    pub fn num(&self, k: &str) -> Option<f64> {
        self.get(k)?.parse().ok()
    }
    pub fn json(&self, k: &str) -> serde_json::Value {
        self.get(k).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn observe(&self, k: &str) {
        unsafe { (self.api.observe_property)(self.h, 1, c(k).as_ptr(), 1) };
    }
    pub fn poll(&self, timeout: f64) -> Event {
        unsafe {
            let e = &*(self.api.wait_event)(self.h, timeout);
            match e.id {
                0 => Event::None,
                7 => {
                    let f = &*(e.data as *const EndFile);
                    match f.reason {
                        0 => Event::Eof,
                        4 => Event::Failed(self.err(f.error)),
                        _ => Event::Other,
                    }
                }
                8 => Event::Loaded,
                21 => Event::Restart,
                22 => {
                    let p = &*(e.data as *const Property);
                    let name = CStr::from_ptr(p.name).to_string_lossy().into_owned();
                    let val = (p.format == 1 && !p.data.is_null()).then(|| CStr::from_ptr(*(p.data as *const *const c_char)).to_string_lossy().into_owned());
                    Event::Changed(name, val)
                }
                _ => Event::Other,
            }
        }
    }
}
impl Drop for Mpv {
    fn drop(&mut self) {
        unsafe {
            if !self.rc.is_null() {
                (self.api.render_context_free)(self.rc);
            }
            (self.api.set_wakeup_callback)(self.h, None, std::ptr::null_mut());
            (self.api.terminate_destroy)(self.h);
        }
    }
}
