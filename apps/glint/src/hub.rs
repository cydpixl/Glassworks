//! What goes on whether or not anybody looks at the window: the phone, the webcam's users, scenes, photos, settings.
use crate::engine::{self, Do, Shared, Told, View};
use crate::net::{self, Ask, Identity, News};
use crate::system::{self, Cfg, Scene};
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;
use std::sync::mpsc::{RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Cam {
    pub id: String,
    pub label: String,
    /// front, ultra, main, tele or auto
    pub kind: String,
}
#[derive(Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct State {
    pub cam: String,
    pub zoom: f32,
    pub zooms: Option<[f32; 3]>,
    pub exposure: f32,
    pub exposures: Option<[f32; 3]>,
    pub torch: bool,
    pub light: bool,
    pub w: u32,
    pub h: u32,
    pub fps: u32,
    pub battery: Option<f32>,
    /// the page is not in front: phones stop the camera then
    pub away: bool,
}
#[derive(Clone, Default, Debug)]
pub struct Phone {
    pub id: String,
    pub name: String,
    pub cams: Vec<Cam>,
    pub state: State,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Hello {
    id: String,
    device: String,
    cams: Vec<Cam>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Said {
    hello: Option<Hello>,
    state: Option<State>,
    /// a camera, and what the person calls it
    name: Option<(String, String)>,
    /// the phone as a remote control
    act: Option<String>,
    /// pinched, on a phone whose camera cannot zoom
    crop: Option<f32>,
    /// lines and pictures a second, chosen there
    quality: Option<(u32, u32)>,
}
pub struct Notice {
    pub text: String,
    pub at: Instant,
    pub bad: bool,
    pub file: Option<PathBuf>,
}
pub struct Hub {
    pub cfg: Cfg,
    saved: Cfg,
    save_at: Option<Instant>,
    pub phone: Option<Phone>,
    /// a program looks at the webcam: its file and its name
    pub used: Option<(String, String)>,
    pub hold: bool,
    pub hide: bool,
    pub count: Option<Instant>,
    pub notice: Option<Notice>,
    pub scene: Option<usize>,
    pub link: String,
    pub id: Identity,
    /// is the window there to be seen
    pub seen: bool,
    pub want_open: bool,
    rest: Option<bool>,
    now: Option<[bool; 3]>,
    sent: Option<View>,
    size: [u32; 2],
    say: Sender<Ask>,
    engine: Sender<Do>,
    pub shared: Arc<Shared>,
}
pub type Shares = Arc<Mutex<Hub>>;
pub fn lock(h: &Shares) -> MutexGuard<'_, Hub> {
    h.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn start(cfg: Cfg, seen: bool, wake: impl Fn() + Clone + Send + 'static) -> Result<Shares, String> {
    str0m::crypto::from_feature_flags().install_process_default();
    let net = net::start(system::identity(false), || {}).map_err(|e| format!("The network is not available: {e}"))?;
    let eng = engine::start(wake.clone());
    let hub = Arc::new(Mutex::new(Hub {
        saved: cfg.clone(),
        save_at: None,
        phone: None,
        used: None,
        hold: false,
        hide: false,
        count: None,
        notice: None,
        scene: None,
        link: String::new(),
        id: net.id,
        seen,
        want_open: false,
        rest: None,
        now: None,
        sent: None,
        size: [0, 0],
        say: net.ask,
        engine: eng.ask.clone(),
        shared: eng.shared.clone(),
        cfg,
    }));
    std::thread::spawn({
        let (hub, wake) = (Arc::downgrade(&hub), wake.clone());
        move || {
            // where this PC is changes with the Wi-Fi
            while let Some(h) = hub.upgrade() {
                let id = lock(&h).id.clone();
                let new = format!("{}#{}", std::env::var("GLINT_PAGE").unwrap_or(system::PAGE.into()), id.code(&system::addresses()));
                let mut g = lock(&h);
                if g.link != new && g.id.port == id.port {
                    if crate::testing() {
                        eprintln!("link {new}");
                    }
                    g.link = new;
                    wake();
                }
                drop(g);
                drop(h);
                std::thread::sleep(Duration::from_secs(4));
            }
        }
    });
    let h = hub.clone();
    std::thread::Builder::new()
        .name("hub".into())
        .spawn(move || {
            let mut ticked = Instant::now();
            loop {
                match net.news.recv_timeout(Duration::from_millis(60)) {
                    // pictures wait for nobody
                    Ok(News::Picture(d, whole)) => drop(eng.ask.send(Do::Coded(d, whole))),
                    Ok(n) => {
                        lock(&h).news(n);
                        wake();
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(_) => return,
                }
                for t in eng.told.try_iter() {
                    lock(&h).told(t);
                }
                if ticked.elapsed() > Duration::from_millis(50) {
                    ticked = Instant::now();
                    if lock(&h).tick() {
                        wake();
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(hub)
}

impl Hub {
    pub fn tell(&mut self, text: impl Into<String>, bad: bool) {
        self.notice = Some(Notice { text: text.into(), at: Instant::now(), bad, file: None });
    }
    pub fn say(&self, v: serde_json::Value) {
        let _ = self.say.send(Ask::Say(v.to_string()));
    }
    pub fn engine(&self, d: Do) {
        let _ = self.engine.send(d);
    }
    fn news(&mut self, n: News) {
        match n {
            News::Here => {
                self.phone = Some(Phone::default());
                (self.rest, self.now) = (None, None);
                self.quality();
            }
            News::Gone => {
                self.phone = None;
                (self.hold, self.count) = (false, None);
                self.engine(Do::Hold(false));
                self.engine(Do::Gone);
            }
            News::Said(s) => {
                let Ok(m) = serde_json::from_str::<Said>(&s) else { return };
                if let Some(h) = m.hello {
                    let short = |s: String, n: usize| s.chars().filter(|c| !c.is_control()).take(n).collect::<String>();
                    let id = short(h.id, 40);
                    let new = self.phone.as_ref().is_none_or(|p| p.id.is_empty());
                    let name = self.cfg.phones.entry(id.clone()).or_insert(short(h.device, 40)).clone();
                    let state = self.phone.take().map(|p| p.state).unwrap_or_default();
                    self.phone = Some(Phone { id, name, cams: h.cams.into_iter().take(24).collect(), state });
                    self.names();
                    if new && self.cfg.open_on_phone && !self.seen {
                        self.want_open = true;
                    }
                }
                if let (Some(s), Some(p)) = (m.state, &mut self.phone) {
                    p.state = s;
                }
                if let Some((label, name)) = m.name {
                    self.rename(&label, &name);
                }
                if let Some(a) = m.act.filter(|a| matches!(a.as_str(), "photo" | "record" | "hide" | "hold")) {
                    self.act(&a);
                }
                if let Some((l, f)) = m.quality.filter(|q| [720, 1080, 2160].contains(&q.0) && [24, 30, 60].contains(&q.1)) {
                    if l != self.cfg.lines {
                        self.cfg.bits = [6.0, 12.0, 30.0][(l > 720) as usize + (l > 1080) as usize];
                    }
                    (self.cfg.lines, self.cfg.fps) = (l, f);
                    self.quality();
                }
                if let Some(z) = m.crop.filter(|z| z.is_finite()) {
                    self.cfg.view.zoom = z.clamp(1.0, 8.0);
                }
            }
            News::Picture(..) => {}
        }
    }
    fn told(&mut self, t: Told) {
        match t {
            Told::NeedFresh => drop(self.say.send(Ask::Fresh)),
            Told::Photo(r) | Told::Recorded(r) => match r {
                Ok(f) => {
                    self.tell("Saved", false);
                    self.notice.as_mut().unwrap().file = Some(f);
                }
                Err(e) => self.tell(e, true),
            },
        }
    }
    /// Every now and then. True if the window has something new to show.
    fn tick(&mut self) -> bool {
        let mut new = false;
        self.push();
        if self.count.is_some_and(|c| c.elapsed() > Duration::from_secs(3)) {
            self.count = None;
            self.shoot();
            new = true;
        }
        let used = self.shared.info.lock().unwrap().used;
        if used.is_some() != self.used.is_some() {
            self.used = used.map(|u| system::camera_user().or_else(|| system::program(u[3])).unwrap_or(("".into(), "A program".into())));
            new = true;
            let name = self.used.as_ref().map(|u| u.1.clone());
            self.say(json!({ "used": name }));
            if let Some((file, nice)) = self.used.clone() {
                if let Some(i) = self.cfg.scenes.iter().position(|s| !s.app.is_empty() && s.app == file) {
                    self.wear(i);
                }
                if self.cfg.open_on_use && !self.seen {
                    self.want_open = true;
                }
                if self.cfg.tell && self.phone.is_none() && !crate::testing() {
                    system::notify(&format!("{nice} is using your webcam"), "Open Glint on your phone");
                }
            }
        }
        // nobody looks: the phone may save its battery
        let rest = !self.seen && self.used.is_none() && self.shared.info.lock().unwrap().recording.is_none();
        if self.phone.is_some() && self.rest != Some(rest) {
            self.rest = Some(rest);
            self.say(json!({ "rest": rest }));
            if !rest {
                let _ = self.say.send(Ask::Fresh);
            }
        }
        let now = [self.shared.info.lock().unwrap().recording.is_some(), self.hide, self.hold];
        if self.phone.is_some() && self.now != Some(now) {
            self.now = Some(now);
            self.say(json!({ "now": { "rec": now[0], "hide": now[1], "hold": now[2] } }));
        }
        if self.cfg != self.saved {
            if self.save_at.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(600) {
                self.save();
            }
        } else {
            self.save_at = None;
        }
        new
    }
    pub fn save(&mut self) {
        self.cfg.save();
        self.saved = self.cfg.clone();
        self.save_at = None;
    }
    /// Hands what was changed to the picture.
    pub fn push(&mut self) {
        if self.sent.as_ref() != Some(&self.cfg.view) {
            self.sent = Some(self.cfg.view.clone());
            self.engine(Do::View(Box::new(self.cfg.view.clone())));
        }
        if self.size != self.cfg.out {
            self.size = self.cfg.out;
            self.engine(Do::Size(self.size[0], self.size[1]));
        }
    }
    /// Everything the phone should know after coming, or after a change here.
    pub fn quality(&self) {
        self.say(json!({ "pc": system::pc_name(), "used": self.used.as_ref().map(|u| &u.1), "set": { "lines": self.cfg.lines, "fps": self.cfg.fps, "bits": (self.cfg.bits * 1e6) as u32, "dim": self.cfg.dark_phone } }));
    }
    fn key(&self, label: &str) -> String {
        format!("{}/{label}", self.phone.as_ref().map_or("", |p| &p.id))
    }
    fn names(&self) {
        if let Some(p) = &self.phone {
            let m: std::collections::BTreeMap<&str, String> = p.cams.iter().filter_map(|c| Some((c.label.as_str(), self.cfg.names.get(&self.key(&c.label))?.clone()))).collect();
            self.say(json!({ "names": m }));
        }
    }
    pub fn rename(&mut self, label: &str, name: &str) {
        let k = self.key(label);
        let n: String = name.trim().chars().filter(|c| !c.is_control()).take(24).collect();
        if n.is_empty() { drop(self.cfg.names.remove(&k)) } else { drop(self.cfg.names.insert(k, n)) }
        self.names();
    }
    pub fn own_name(&self, c: &Cam) -> Option<String> {
        self.cfg.names.get(&self.key(&c.label)).cloned()
    }
    /// What the person calls it, or what it is.
    pub fn cam_name(&self, c: &Cam) -> String {
        if let Some(n) = self.own_name(c) {
            return n;
        }
        let plain = match c.kind.as_str() {
            "ultra" => "Ultra wide",
            "main" => "Main",
            "tele" => "Telephoto",
            "front" => "Front",
            "auto" => "Every lens",
            _ => return c.label.clone(),
        };
        let twins = self.phone.as_ref().map_or(0, |p| p.cams.iter().filter(|o| o.kind == c.kind).count());
        if twins > 1 { format!("{plain} {}", 1 + self.phone.as_ref().unwrap().cams.iter().filter(|o| o.kind == c.kind).position(|o| o.id == c.id).unwrap_or(0)) } else { plain.into() }
    }
    pub fn set(&self, what: &str, v: impl serde::Serialize) {
        self.say(json!({ "set": { what: v } }));
    }
    pub fn use_cam(&mut self, id: &str) {
        self.set("cam", id);
        if let Some(p) = &mut self.phone {
            p.state.cam = id.into();
        }
    }
    pub fn next_cam(&mut self) {
        let Some(p) = &self.phone else { return };
        let v: Vec<&Cam> = p.cams.iter().filter(|c| c.kind != "auto").collect();
        if v.is_empty() {
            return;
        }
        let i = v.iter().position(|c| c.id == p.state.cam).map_or(0, |i| (i + 1) % v.len());
        let id = v[i].id.clone();
        self.use_cam(&id);
    }
    pub fn set_hold(&mut self, on: bool) {
        self.hold = on && self.phone.is_some();
        self.engine(Do::Hold(self.hold));
        if !on {
            let _ = self.say.send(Ask::Fresh);
        }
    }
    pub fn set_hide(&mut self, on: bool) {
        self.hide = on;
        self.engine(Do::Hide(on));
    }
    pub fn photo(&mut self) {
        if self.count.take().is_some() {
            return;
        }
        if self.cfg.count { self.count = Some(Instant::now()) } else { self.shoot() }
    }
    fn file(&self, end: &str) -> PathBuf {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        self.cfg.folder().join(format!("Glint {:04}-{:02}-{:02} {:02}.{:02}.{:02}.{:03}.{end}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds))
    }
    fn shoot(&mut self) {
        self.engine(Do::Photo(self.file("jpg")));
    }
    pub fn record(&mut self) {
        let on = self.shared.info.lock().unwrap().recording.is_some();
        if !on {
            let _ = std::fs::create_dir_all(self.cfg.folder());
        }
        self.engine(Do::Record((!on).then(|| self.file("mp4")), self.cfg.sound));
    }
    pub fn wear(&mut self, i: usize) {
        let Some(s) = self.cfg.scenes.get(i).cloned() else { return };
        self.cfg.view = s.view;
        self.scene = Some(i);
        let cam = self.phone.as_ref().and_then(|p| p.cams.iter().find(|c| !s.cam.is_empty() && c.label == s.cam && c.id != p.state.cam)).map(|c| c.id.clone());
        if let Some(c) = cam {
            self.use_cam(&c);
        }
        self.push();
    }
    pub fn next_scene(&mut self) {
        if !self.cfg.scenes.is_empty() {
            self.wear(self.scene.map_or(0, |i| (i + 1) % self.cfg.scenes.len()));
        }
    }
    /// The picture and camera as they are now.
    pub fn snapshot(&self, name: String, app: String) -> Scene {
        let cam = self.phone.as_ref().and_then(|p| p.cams.iter().find(|c| c.id == p.state.cam)).map(|c| c.label.clone()).unwrap_or_default();
        Scene { name, view: self.cfg.view.clone(), cam, app }
    }
    pub fn hang_up(&self) {
        self.say(json!({ "bye": true }));
        let s = self.say.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            let _ = s.send(Ask::Drop);
        });
    }
    /// A new code: every phone that knew the old one is a stranger again.
    pub fn new_code(&mut self) {
        let port = self.id.port;
        self.id = system::identity(true);
        self.id.port = port;
        self.link = format!("{}#{}", system::PAGE, self.id.code(&system::addresses()));
        let _ = self.say.send(Ask::Become(Box::new(self.id.clone())));
    }
    pub fn act(&mut self, name: &str) {
        match name {
            "open" => self.want_open = true,
            "hide" => self.set_hide(!self.hide),
            "hold" => self.set_hold(!self.hold),
            "photo" => self.photo(),
            "record" => self.record(),
            "camera" => self.next_cam(),
            "scene" => self.next_scene(),
            _ => {}
        }
    }
}
