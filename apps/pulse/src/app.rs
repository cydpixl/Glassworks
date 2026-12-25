//! What Pulse knows and does: pages, choices, actions, life in the background.
use crate::act::{self, Did};
use crate::glass::{Fx, Ink};
use crate::guard::Guard;
use crate::icons::Icons;
use crate::probe::{self, Group, Kind, Proc, Shared, Snap};
use crate::system::{self, Cfg, Knock, Message, Pin, Rule};
use crate::ui::*;
use eframe::egui::{self, Color32, Context, Id, Key, Pos2, Rect, Sense, Ui, Vec2, ViewportCommand, pos2};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub type PKey = (u32, i64);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Page {
    Home,
    Apps,
    Performance,
    History,
    Startup,
    Cleanup,
    Tools,
    Services,
    Connections,
    Users,
    Details,
    Settings,
}
pub const PAGES: [(Page, &str, &str); 11] = [
    (Page::Home, "Home", ic::HOUSE),
    (Page::Apps, "Apps", ic::SQUARES_FOUR),
    (Page::Performance, "Performance", ic::PULSE),
    (Page::History, "History", ic::CLOCK_COUNTER_CLOCKWISE),
    (Page::Startup, "Startup", ic::ROCKET_LAUNCH),
    (Page::Cleanup, "Clean up", ic::BROOM),
    (Page::Tools, "Tools", ic::WRENCH),
    (Page::Services, "Services", ic::GEAR_FINE),
    (Page::Connections, "Connections", ic::PLUGS_CONNECTED),
    (Page::Users, "Users", ic::USERS),
    (Page::Details, "Details", ic::LIST_BULLETS),
];
impl Page {
    pub fn title(self) -> &'static str {
        PAGES.iter().find(|p| p.0 == self).map_or("Settings", |p| p.1)
    }
    pub fn from(s: &str) -> Option<Page> {
        let s = s.to_lowercase();
        if s == "settings" { Some(Page::Settings) } else { PAGES.iter().find(|p| p.1.to_lowercase() == s || p.1.to_lowercase().replace(' ', "") == s).map(|p| p.0) }
    }
}
/// What is chosen: a program with all its processes, or one process.
#[derive(Clone, PartialEq, Debug)]
pub enum Sel {
    Group(Arc<str>),
    Proc(PKey),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Close(Sel),
    End(Sel),
    EndTree(PKey),
    Restart(Sel),
    Pause(Sel, bool),
    Eco(Sel, bool),
    Priority(Sel, u32),
    Priorities(Sel),
    Cores(Sel),
    Trim(Sel),
    Dump(PKey),
    Show(Sel),
    Reveal(String),
    Properties(String),
    Search(String),
    Copy(String),
    Pin(Sel),
    Unpin(String),
    Watch(String),
    Always(Sel),
    Never(String),
    Boost(Arc<str>),
    Go(Page),
    Details(PKey),
    Service(String, &'static str),
    Starter(usize),
    Person(u32, bool),
    Web(String),
    Explorer,
}
pub struct Item {
    pub glyph: &'static str,
    pub label: String,
    pub right: String,
    pub on: bool,
    pub act: Option<Act>,
}
pub struct Menu {
    pub at: Pos2,
    pub items: Vec<Item>,
    pub born: f64,
}
pub enum Sheet {
    None,
    Ask { title: String, body: String, go: &'static str, act: Act },
    Run,
    Cores { who: Sel, name: String, mask: usize, all: usize },
    Watch(String),
    Leave,
}
pub struct Notice {
    pub text: String,
    pub at: Instant,
    pub bad: bool,
}
pub enum News {
    Did(String, Did),
    Services(Vec<act::Service>),
    Starters(Vec<act::Starter>),
    People(Vec<act::Person>),
    Links(Vec<act::Link>),
    Pile(usize, act::Pile),
    Weighed,
    Cleaned(u64),
    Holders(PathBuf, Result<Vec<(u32, String)>, String>),
    Knock(Knock),
    Replaced(Did),
}
pub struct Boost {
    pub key: Arc<str>,
    pub name: String,
    /// what was changed, and how it was
    changed: Vec<(PKey, u32)>,
}

pub struct App {
    pub fx: Fx,
    pub hwnd: isize,
    pub cfg: Cfg,
    saved: Cfg,
    save_at: Option<Instant>,
    pub shared: Arc<Shared>,
    pub snap: Arc<Snap>,
    pub guard: Arc<Mutex<Guard>>,
    pub icons: Icons,
    pub page: Page,
    pub born: f64,
    pub scroll: f32,
    pub find: String,
    pub sel: Option<Sel>,
    pub open: HashSet<Arc<str>>,
    pub sort: HashMap<Page, (usize, bool)>,
    pub menu: Option<Menu>,
    pub sheet: Sheet,
    pub notice: Option<Notice>,
    news: Receiver<News>,
    told: Sender<News>,
    inbox: Receiver<Message>,
    pub services: Vec<act::Service>,
    pub service: Option<String>,
    pub starters: Vec<act::Starter>,
    pub people: Vec<act::Person>,
    pub links: Vec<act::Link>,
    pub piles: Vec<act::Pile>,
    pub weighing: bool,
    pub cleaning: bool,
    pub freed: u64,
    fresh: HashMap<Page, Instant>,
    /// the order rows had, by page
    pub held: HashMap<Page, HashMap<String, usize>>,
    pub view: (String, bool),
    pub days: usize,
    pub run_line: String,
    pub run_admin: bool,
    pub holding: Option<(PathBuf, Option<Result<Vec<(u32, String)>, String>>)>,
    pub boost: Option<Boost>,
    pub replaced: bool,
    pub room_time: f64,
    pub stir: crate::look::Stir,
    pub energy: f32,
    pub dev: Option<crate::dev::Dev>,
    background: bool,
    pub leaving: bool,
    veiled: u8,
    pub logo: Option<egui::TextureHandle>,
    awake: bool,
    pub mini: bool,
    pub focus_find: bool,
    pub made_up: bool,
    _only: Option<system::Only>,
}

fn weight(ctx: &Context) {
    ctx.options_mut(|o| {
        o.zoom_with_keyboard = false;
        o.reduce_texture_memory = true;
    });
}
pub fn style(ctx: &Context, cfg: &Cfg) {
    let t = cfg.back.dress(theme(&cfg.theme));
    let mut v = if t.room.dark > 0.5 { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.selection.bg_fill = fade(t.accent, 0.35);
    v.selection.stroke.color = t.ink;
    v.override_text_color = Some(t.ink);
    v.text_cursor.stroke.color = t.accent;
    ctx.set_visuals_of(egui::Theme::Dark, v.clone());
    ctx.set_visuals_of(egui::Theme::Light, v);
    ctx.all_styles_mut(|s| {
        s.interaction.selectable_labels = false;
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.spacing.scroll.bar_width = 7.0;
        s.spacing.scroll.floating_width = 4.0;
        s.spacing.scroll.bar_outer_margin = 3.0;
        (s.spacing.scroll.dormant_background_opacity, s.spacing.scroll.active_background_opacity, s.spacing.scroll.interact_background_opacity) = (0.0, 0.0, 0.0);
        (s.spacing.scroll.dormant_handle_opacity, s.spacing.scroll.active_handle_opacity, s.spacing.scroll.interact_handle_opacity) = (0.0, 0.35, 0.7);
    });
}

impl App {
    pub fn new(cc: &eframe::CreationContext, m: Message, background: bool, only: Option<system::Only>) -> Result<Self, String> {
        let ctx = &cc.egui_ctx;
        let gl = cc.gl.clone().ok_or("OpenGL is not available")?;
        setup_fonts(ctx);
        weight(ctx);
        let cfg = Cfg::load();
        style(ctx, &cfg);
        crate::glass::set_liquid(cfg.glass);
        let hwnd = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => 0,
        };
        system::round_corners(hwnd, theme(&cfg.theme).room.dark > 0.5);
        system::own_corner(hwnd);
        let (tx, inbox) = channel();
        let (told, news) = channel();
        let wake = |c: &Context| {
            let c = c.clone();
            move || {
                if !crate::testing() && !system::visible(hwnd) {
                    // a hidden window hears about it sooner this way
                    system::to_front(hwnd);
                    // should drawing ever fail, a window nobody can see would be worse than an old picture
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(1500));
                        if system::visible(hwnd) {
                            system::cloak(hwnd, false);
                        }
                    });
                }
                c.request_repaint();
            }
        };
        system::listen(tx, wake(ctx));
        if !crate::testing() {
            let (t, w) = (told.clone(), wake(ctx));
            system::desk_start(move |k| {
                let _ = t.send(News::Knock(k));
                w();
            });
            std::thread::spawn({
                let (a, b) = (cfg.shortcut, cfg.tray);
                move || {
                    std::thread::sleep(Duration::from_millis(400));
                    system::desk_set(a, b);
                }
            });
        }
        let guard = Arc::new(Mutex::new(Guard { pins: cfg.pins.clone(), rules: cfg.rules.clone(), hung: cfg.hung, dry: crate::testing(), ..Default::default() }));
        let made_up = std::env::var_os("PULSE_DEMO").is_some();
        let shared = {
            let (c, g) = (ctx.clone(), guard.clone());
            probe::start(cfg.every, !background, made_up, move |s, seen| {
                let mut g = g.lock().unwrap();
                let w = g.look(s);
                let dry = g.dry;
                drop(g);
                if !dry && !w.is_empty() {
                    Guard::carry_out(w, s);
                }
                if !dry {
                    system::desk_tick(s.cpu, format!("Processor {}\nMemory {}", crate::know::percent(s.cpu), crate::know::percent(s.mem_part())));
                }
                if seen {
                    c.request_repaint();
                }
            })
        };
        let mut a = App {
            fx: Fx::new(&gl),
            hwnd,
            saved: cfg.clone(),
            save_at: None,
            shared,
            snap: Default::default(),
            guard,
            icons: Icons::new(ctx),
            page: Page::from(&m.page).or(Page::from(&cfg.start)).unwrap_or(Page::Home),
            born: 0.0,
            scroll: 0.0,
            find: String::new(),
            sel: None,
            open: HashSet::new(),
            sort: HashMap::new(),
            menu: None,
            sheet: Sheet::None,
            notice: None,
            news,
            told,
            inbox,
            services: vec![],
            service: None,
            starters: vec![],
            people: vec![],
            links: vec![],
            piles: act::piles(),
            weighing: false,
            cleaning: false,
            freed: 0,
            fresh: HashMap::new(),
            held: HashMap::new(),
            view: ("cpu".into(), false),
            days: 1,
            run_line: String::new(),
            run_admin: false,
            holding: None,
            boost: None,
            replaced: system::replaced(),
            room_time: 40.0,
            stir: Default::default(),
            energy: 1.0,
            dev: crate::dev::Dev::from_env(),
            background,
            leaving: false,
            veiled: 0,
            logo: None,
            awake: !background,
            mini: false,
            focus_find: false,
            made_up,
            cfg,
            _only: only,
        };
        if m.mini {
            a.set_mini(ctx, true);
        }
        Ok(a)
    }

    // ------------------------------------------------ looks

    pub fn theme(&self) -> Theme {
        self.cfg.back.dress(theme(&self.cfg.theme))
    }
    pub fn room(&mut self, ui: &Ui, show: f32) {
        let plain = theme(&self.cfg.theme);
        let (room, mut scene) = self.cfg.back.scene(&plain);
        let ctx = ui.ctx();
        let quiet = !ctx.input(|i| i.focused) && self.dev.is_none();
        self.stir.tick(ctx, &self.cfg.back, quiet, &mut scene);
        self.fx.paint_room(ui.painter(), ctx.content_rect(), room, scene, self.room_time, 0.0, show * self.cfg.back.strength);
    }
    pub fn ink(&self) -> Color32 {
        self.theme().ink
    }
    pub fn dark(&self) -> bool {
        self.theme().room.dark > 0.5
    }
    /// Something faint to lay things on: lighter in light rooms, darker in dark ones.
    pub fn veil(&self, a: f32) -> Color32 {
        if self.dark() { Color32::from_white_alpha((a * 0.45 * 255.0) as u8) } else { Color32::from_rgba_unmultiplied(255, 250, 255, (a * 255.0) as u8) }
    }
    pub fn wear(&mut self, ctx: &Context, name: &str) {
        self.cfg.theme = name.into();
        style(ctx, &self.cfg);
        system::round_corners(self.hwnd, self.dark());
    }

    // ------------------------------------------------ what is there

    pub fn go(&mut self, ctx: &Context, p: Page) {
        if self.page != p {
            self.page = p;
            self.find.clear();
            self.service = None;
            if !matches!(p, Page::Apps | Page::Details | Page::Home) {
                self.sel = None;
            }
        }
        self.menu = None;
        self.scroll = 0.0;
        self.born = ctx.time();
        self.energy = 1.0;
    }
    /// The processes behind a choice, the first one leading.
    pub fn procs(&self, s: &Sel) -> Vec<Proc> {
        match s {
            Sel::Group(k) => self.snap.group(k).map(|g| g.procs.iter().map(|i| self.snap.procs[*i].clone()).collect()).unwrap_or_default(),
            Sel::Proc(k) => self.snap.find(*k).cloned().into_iter().collect(),
        }
    }
    pub fn group_of(&self, s: &Sel) -> Option<&Group> {
        match s {
            Sel::Group(k) => self.snap.group(k),
            Sel::Proc(k) => {
                let i = self.snap.procs.iter().position(|p| p.key() == *k)?;
                self.snap.groups.iter().find(|g| g.procs.contains(&i))
            }
        }
    }
    pub fn name(&self, s: &Sel) -> String {
        match s {
            Sel::Group(k) => self.snap.group(k).map(|g| g.name.to_string()).unwrap_or_default(),
            Sel::Proc(k) => self.snap.find(*k).map(|p| if p.services.len() == 1 { p.services[0].to_string() } else { p.title().to_string() }).unwrap_or_default(),
        }
    }
    pub fn say(&mut self, t: impl Into<String>) {
        self.notice = Some(Notice { text: t.into(), at: Instant::now(), bad: false });
    }
    pub fn moan(&mut self, t: impl Into<String>) {
        self.notice = Some(Notice { text: t.into(), at: Instant::now(), bad: true });
    }
    /// Work off the window thread, with news when it is done.
    pub fn spawn(&self, ctx: &Context, f: impl FnOnce() -> News + Send + 'static) {
        let (t, c) = (self.told.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = t.send(f());
            c.request_repaint();
        });
    }
    /// Does it; if Windows wants an administrator for that, asks for one and does it again.
    pub fn task(&mut self, ctx: &Context, done: String, f: impl FnOnce() -> Did + Send + 'static, admin: Vec<Vec<String>>) {
        if crate::testing() {
            return self.say(done);
        }
        let shared = self.shared.clone();
        self.spawn(ctx, move || {
            let mut r = f();
            if r.as_ref().is_err_and(|e| e.contains("administrator")) && !admin.is_empty() && !system::elevated() {
                r = admin.iter().try_for_each(|a| system::as_admin(&a.iter().map(String::as_str).collect::<Vec<_>>()));
            }
            shared.kick.store(true, Relaxed);
            News::Did(done, r)
        });
    }
    /// The same for every process of a choice. One that is already gone is no trouble.
    fn each(&mut self, ctx: &Context, s: &Sel, done: String, word: &str, arg: Option<String>, f: impl Fn(&Proc) -> Did + Send + 'static) {
        let v = self.procs(s);
        let admin = if word.is_empty() { vec![] } else { vec![for_admin(word, arg, &v)] };
        self.task(
            ctx,
            done,
            move || {
                let mut bad = Ok(());
                for (i, p) in v.iter().enumerate() {
                    if let Err(e) = f(p)
                        && !e.contains("already")
                        && (i == 0 || bad.is_ok())
                    {
                        bad = Err(e);
                    }
                }
                bad
            },
            admin,
        );
    }
    fn meant(&self, s: &Sel) {
        if let Some(g) = self.group_of(s) {
            self.guard.lock().unwrap().meant.insert(g.key.to_string(), Instant::now());
        }
    }
    pub fn perform(&mut self, ctx: &Context, act: Act) {
        self.menu = None;
        match act {
            Act::Close(s) => {
                self.meant(&s);
                let v = self.procs(&s);
                if !crate::testing() {
                    v.iter().for_each(act::close);
                }
                self.shared.kick.store(true, Relaxed);
            }
            Act::End(s) => {
                self.meant(&s);
                let n = self.name(&s);
                self.each(ctx, &s, format!("{n} ended"), "end", None, act::end);
            }
            Act::EndTree(k) => {
                self.meant(&Sel::Proc(k));
                let v = self.tree(k);
                let n = self.name(&Sel::Proc(k));
                self.task(ctx, format!("{n} and {} more ended", v.len().saturating_sub(1)), move || v.iter().map(act::end).fold(Ok(()), |a, b| if a.is_err() || b.as_ref().is_err_and(|e| e.contains("already")) { a } else { b }), vec![]);
            }
            Act::Restart(s) => {
                self.meant(&s);
                let n = self.name(&s);
                let v = self.procs(&s);
                self.task(
                    ctx,
                    format!("{n} started again"),
                    move || {
                        let Some(first) = v.first() else { return Ok(()) };
                        v.iter().skip(1).for_each(|p| _ = act::end(p));
                        act::restart(first)
                    },
                    vec![],
                );
            }
            Act::Pause(s, on) => {
                let n = self.name(&s);
                self.each(ctx, &s, format!("{n} {}", if on { "paused" } else { "goes on" }), "pause", Some(if on { "on" } else { "off" }.into()), move |p| act::pause(p, on));
            }
            Act::Eco(s, on) => {
                let n = self.name(&s);
                self.each(ctx, &s, format!("{n}: efficiency mode {}", if on { "on" } else { "off" }), "eco", Some(if on { "on" } else { "off" }.into()), move |p| act::eco(p, on));
            }
            Act::Priority(s, c) => {
                let n = self.name(&s);
                let w = act::PRIORITIES.iter().find(|p| p.1 == c).map_or("", |p| p.0).to_lowercase();
                self.each(ctx, &s, format!("{n}: {w} priority"), "priority", Some(c.to_string()), move |p| act::priority(p, c));
            }
            Act::Priorities(s) => {
                let now = self.procs(&s).first().map_or("", |p| act::priority_name(p.priority));
                let items = act::PRIORITIES.iter().map(|(n, c, _)| Item { glyph: "", label: n.to_string(), right: String::new(), on: *n == now, act: Some(Act::Priority(s.clone(), *c)) }).collect();
                let at = ctx.pointer_latest_pos().unwrap_or_default();
                self.menu = Some(Menu { at, items, born: ctx.time() });
            }
            Act::Cores(s) => {
                let p = self.procs(&s);
                match p.first().and_then(act::affinity) {
                    Some((mask, all)) => self.sheet = Sheet::Cores { name: self.name(&s), who: s, mask, all },
                    None => self.moan("Windows would not say"),
                }
            }
            Act::Trim(s) => {
                let n = self.name(&s);
                let before = self.procs(&s).iter().map(|p| p.working).sum::<u64>();
                let _ = before;
                self.each(ctx, &s, format!("{n} gave back what it was not using"), "", None, act::trim);
            }
            Act::Dump(k) => {
                if let Some(p) = self.snap.find(k).cloned() {
                    self.task(ctx, "Memory saved to a file".into(), move || act::dump(&p).map(|f| system::reveal(&f.to_string_lossy())), vec![]);
                }
            }
            Act::Show(s) => {
                if !crate::testing() && let Some(p) = self.procs(&s).iter().find(|p| !p.windows.is_empty()) {
                    act::show(p);
                }
            }
            Act::Reveal(p) => {
                if !crate::testing() {
                    system::reveal(&p);
                }
            }
            Act::Properties(p) => {
                if !crate::testing() {
                    system::properties(&p);
                }
            }
            Act::Search(q) => {
                let q: String = q.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
                self.perform(ctx, Act::Web(format!("https://www.google.com/search?q={q}")));
            }
            Act::Web(u) => {
                if !crate::testing() {
                    system::open_web(&u);
                }
            }
            Act::Explorer => self.task(ctx, "Explorer started again".into(), system::restart_explorer, vec![]),
            Act::Copy(t) => {
                if !crate::testing() {
                    system::copy(&t);
                }
                self.say("Copied");
            }
            Act::Pin(s) => {
                if let Some(g) = self.group_of(&s) {
                    let p = Pin { key: g.key.to_string(), name: g.name.to_string(), path: g.path.to_string(), ..Default::default() };
                    if !self.cfg.pins.iter().any(|q| q.key == p.key) {
                        self.say(format!("Watching {}", p.name));
                        self.cfg.pins.push(p);
                    }
                }
            }
            Act::Unpin(k) => self.cfg.pins.retain(|p| p.key != k),
            Act::Watch(k) => self.sheet = Sheet::Watch(k),
            Act::Always(s) => {
                let Some(p) = self.procs(&s).first().cloned() else { return };
                let Some(g) = self.group_of(&s) else { return };
                let c = act::PRIORITIES.iter().find(|x| x.0 == act::priority_name(p.priority)).map_or(0x20, |x| x.1);
                let (k, r) = (g.key.to_string(), Rule { name: g.name.to_string(), priority: c, eco: g.eco });
                self.say(format!("{} starts like this from now on", r.name));
                self.cfg.rules.insert(k, r);
            }
            Act::Never(k) => {
                self.cfg.rules.remove(&k);
                self.guard.lock().unwrap().forget(&k, &self.snap);
            }
            Act::Boost(k) => self.toggle_boost(k),
            Act::Go(p) => self.go(ctx, p),
            Act::Details(k) => {
                self.go(ctx, Page::Details);
                self.sel = Some(Sel::Proc(k));
                ctx.data_mut(|d| d.insert_temp(Id::unique("jump"), true));
            }
            Act::Service(n, w) => {
                let title = self.services.iter().find(|s| s.name == n).map_or(n.clone(), |s| s.title.clone());
                let done = match w {
                    "start" => "started",
                    "stop" => "stopped",
                    "restart" => "started again",
                    "auto" => "starts with Windows",
                    "manual" => "starts when needed",
                    _ => "is switched off",
                };
                self.fresh.remove(&Page::Services);
                let m = n.clone();
                self.task(ctx, format!("{title} {done}"), move || act::service(&n, w), vec![vec!["service".into(), m, w.into()]]);
            }
            Act::Starter(i) => {
                let Some(s) = self.starters.get(i).cloned() else { return };
                let on = !s.on;
                self.starters[i].on = on;
                let admin = if s.everybody() { vec![vec!["starter".into(), s.name.clone(), if on { "on" } else { "off" }.into()]] } else { vec![] };
                self.fresh.remove(&Page::Startup);
                self.task(ctx, format!("{} {}", s.title, if on { "starts with Windows" } else { "no longer starts with Windows" }), move || act::starter(&s, on), admin);
            }
            Act::Person(id, off) => {
                self.fresh.remove(&Page::Users);
                self.task(ctx, if off { "Signed out" } else { "Disconnected" }.into(), move || act::person(id, off), vec![vec!["person".into(), id.to_string(), if off { "off" } else { "away" }.into()]]);
            }
        }
    }
    /// A process and everything it started, itself first.
    pub fn tree(&self, k: PKey) -> Vec<Proc> {
        let Some(first) = self.snap.find(k) else { return vec![] };
        let mut v = vec![first.clone()];
        let mut i = 0;
        while i < v.len() && v.len() < 2000 {
            let (pid, born) = v[i].key();
            let more: Vec<Proc> = self.snap.procs.iter().filter(|p| p.parent == pid && p.born >= born && !v.iter().any(|q| q.key() == p.key())).cloned().collect();
            v.extend(more);
            i += 1;
        }
        v
    }
    /// Puts one program ahead of everything that is not in use; the same again puts it all back.
    pub fn toggle_boost(&mut self, key: Arc<str>) {
        if let Some(b) = self.boost.take() {
            let snap = self.snap.clone();
            if !crate::testing() {
                std::thread::spawn(move || {
                    for (k, class) in b.changed {
                        if let Some(p) = snap.find(k) {
                            let _ = act::eco(p, false);
                            let _ = act::priority(p, class);
                        }
                    }
                });
            }
            self.say(format!("{} is no longer first", b.name));
            if b.key == key {
                return;
            }
        }
        let Some(g) = self.snap.group(&key) else { return };
        let class = |p: &Proc| act::PRIORITIES.iter().find(|x| x.0 == act::priority_name(p.priority)).map_or(0x20, |x| x.1);
        let mine: Vec<Proc> = g.procs.iter().map(|i| self.snap.procs[*i].clone()).collect();
        let front = Some(&self.snap);
        let rest: Vec<Proc> = front
            .iter()
            .flat_map(|s| s.groups.iter())
            .filter(|o| o.kind == Kind::Back && o.key != key && !o.eco && &*crate::know::stem(&o.name) != "pulse")
            .flat_map(|o| &o.procs)
            .map(|i| self.snap.procs[*i].clone())
            .filter(|p| p.pid != std::process::id())
            .collect();
        let changed = mine.iter().chain(&rest).map(|p| (p.key(), class(p))).collect();
        self.boost = Some(Boost { key, name: g.name.to_string(), changed });
        self.say(format!("{} comes first", g.name));
        if !crate::testing() {
            std::thread::spawn(move || {
                mine.iter().for_each(|p| _ = act::priority(p, 0x8000));
                rest.iter().for_each(|p| _ = act::eco(p, true));
            });
        }
    }
    /// Lists that cost a little are read when their page is open, and again now and then.
    fn look_after(&mut self, ctx: &Context) {
        let p = self.page;
        let every = match p {
            Page::Services => 4,
            Page::Startup | Page::Home => 30,
            Page::Users => 5,
            Page::Connections => 2,
            Page::Cleanup => 100_000,
            _ => return,
        };
        if self.fresh.get(&p).is_some_and(|t| t.elapsed() < Duration::from_secs(every)) || self.mini {
            return;
        }
        self.fresh.insert(p, Instant::now());
        let demo = self.made_up;
        match p {
            Page::Services => self.spawn(ctx, move || News::Services(if demo { crate::demo::services() } else { act::services() })),
            Page::Startup | Page::Home => self.spawn(ctx, move || {
                let _com = system::Com::new();
                News::Starters(if demo { crate::demo::starters() } else { act::starters() })
            }),
            Page::Users => self.spawn(ctx, move || News::People(if demo { crate::demo::people() } else { act::people() })),
            Page::Connections => self.spawn(ctx, move || News::Links(if demo { crate::demo::links() } else { act::links() })),
            Page::Cleanup => self.weigh(ctx),
            _ => {}
        }
    }
    pub fn weigh(&mut self, ctx: &Context) {
        if self.weighing {
            return;
        }
        self.weighing = true;
        let (t, c, v, demo) = (self.told.clone(), ctx.clone(), self.piles.clone(), self.made_up);
        std::thread::spawn(move || {
            for (i, mut p) in v.into_iter().enumerate() {
                if demo { crate::demo::pile(&mut p, i) } else { act::weigh(&mut p) }
                let _ = t.send(News::Pile(i, p));
                c.request_repaint();
            }
            let _ = t.send(News::Weighed);
            c.request_repaint();
        });
    }
    pub fn clean(&mut self, ctx: &Context) {
        let v: Vec<act::Pile> = self.piles.iter().filter(|p| p.on && p.size > 0).cloned().collect();
        if self.cleaning || v.is_empty() {
            return;
        }
        self.cleaning = true;
        let test = crate::testing();
        self.spawn(ctx, move || {
            let mut freed = 0;
            for p in v {
                if test {
                    freed += p.size;
                } else if p.admin && !system::elevated() {
                    if system::as_admin(&["clean", p.name]).is_ok() {
                        let mut q = p.clone();
                        act::weigh(&mut q);
                        freed += p.size.saturating_sub(q.size);
                    }
                } else {
                    freed += act::clean(&p);
                }
            }
            News::Cleaned(freed)
        });
    }
    /// Who has this file open?
    pub fn hold(&mut self, ctx: &Context, p: PathBuf) {
        self.holding = Some((p.clone(), None));
        self.spawn(ctx, move || {
            let r = act::holders(&p);
            News::Holders(p, r)
        });
    }
    fn hear(&mut self, ctx: &Context) {
        while let Ok(m) = self.inbox.try_recv() {
            if m.quit {
                self.leaving = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            self.wake(ctx, m.mini);
            if let Some(p) = Page::from(&m.page) {
                self.go(ctx, p);
            }
        }
        for n in self.news.try_iter().collect::<Vec<_>>() {
            match n {
                News::Did(t, Ok(())) => self.say(t),
                // the person said no to the question of Windows; nothing to add
                News::Did(_, Err(e)) if e.is_empty() => {}
                News::Did(_, Err(e)) => self.moan(e),
                News::Services(v) => self.services = v,
                News::Starters(v) => self.starters = v,
                News::People(v) => self.people = v,
                News::Links(v) => self.links = v,
                News::Pile(i, p) => {
                    let on = self.piles[i].on;
                    self.piles[i] = act::Pile { on, ..p };
                }
                News::Weighed => self.weighing = false,
                News::Cleaned(n) => {
                    self.cleaning = false;
                    self.freed = n;
                    self.say(format!("{} of room made", crate::know::bytes(n)));
                    if crate::testing() { self.piles.iter_mut().filter(|p| p.on).for_each(|p| (p.size, p.files) = (0, 0)) } else { self.weigh(ctx) }
                }
                News::Holders(p, r) => {
                    if self.holding.as_ref().is_some_and(|h| h.0 == p) {
                        self.holding = Some((p, Some(r)));
                    }
                }
                News::Replaced(r) => {
                    self.replaced = system::replaced();
                    match r {
                        Ok(()) => self.say(if self.replaced { "Pulse opens instead of Task Manager" } else { "Windows' own Task Manager is back" }),
                        Err(e) if e.is_empty() => {}
                        Err(e) => self.moan(e),
                    }
                }
                News::Knock(k) => self.wake(ctx, k == Knock::Mini),
            }
        }
    }

    // ------------------------------------------------ the window itself

    fn wake(&mut self, ctx: &Context, mini: bool) {
        let was = self.awake;
        self.awake = true;
        self.shared.seen.store(true, Relaxed);
        self.shared.kick.store(true, Relaxed);
        if self.mini != mini || !was {
            self.mini = !mini;
            self.set_mini(ctx, mini);
        }
        if !crate::testing() {
            if !was {
                self.veiled = 2;
            }
            system::to_front(self.hwnd);
            // the window library must hear about it too, or it will not hide the window later
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        }
        self.energy = 1.0;
        ctx.request_repaint();
    }
    pub fn mini_size(&self) -> Vec2 {
        egui::vec2(300.0, 176.0 + if self.cfg.pins.is_empty() { 0.0 } else { 10.0 + 34.0 * self.cfg.pins.len().min(8) as f32 })
    }
    /// The small view that stays on top, and back.
    pub fn set_mini(&mut self, ctx: &Context, on: bool) {
        if self.mini == on {
            return;
        }
        self.mini = on;
        (self.menu, self.sheet) = (None, Sheet::None);
        if on && ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        }
        let z = self.cfg.back.size.clamp(0.8, 1.5);
        let s = self.mini_size() * z;
        if !crate::testing() {
            if on { system::place_mini(self.hwnd, [s.x, s.y], self.cfg.mini) } else { system::centre(self.hwnd, self.cfg.size) }
        } else {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(if on { s } else { self.cfg.size.into() }));
        }
        if !on && self.cfg.max {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        }
        self.on_top(ctx);
    }
    pub fn on_top(&self, ctx: &Context) {
        let l = if self.mini || self.cfg.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(l));
    }
    /// Closing only hides the window, so it opens at once next time.
    fn sleep(&mut self, ctx: &Context) {
        self.awake = false;
        self.shared.seen.store(false, Relaxed);
        (self.menu, self.sheet, self.sel) = (None, Sheet::None, None);
        self.find.clear();
        if self.mini {
            self.cfg.mini = Some(system::place(self.hwnd));
        }
        self.page = Page::from(&self.cfg.start).unwrap_or(Page::Home);
        self.cfg.save();
        self.saved = self.cfg.clone();
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        system::hide(self.hwnd);
        // when it comes back, nobody should see the page it was left on
        if !crate::testing() {
            system::cloak(self.hwnd, true);
        }
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(2));
            system::rest();
        });
    }
    pub fn maximise(&mut self, ctx: &Context) {
        self.cfg.max = !ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        ctx.send_viewport_cmd(ViewportCommand::Maximized(self.cfg.max));
    }
    fn resize_edges(&self, ui: &Ui) {
        use egui::{CursorIcon as C, ResizeDirection as D};
        let ctx = ui.ctx();
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) || self.mini {
            return;
        }
        let r = ctx.content_rect();
        let (e, k) = (5.0, 14.0);
        // the top right corner belongs to the close button
        let list = [
            (Rect::from_min_max(pos2(r.min.x + k, r.min.y), pos2(r.max.x - WIN.x, r.min.y + e)), D::North, C::ResizeVertical),
            (Rect::from_min_max(pos2(r.min.x + k, r.max.y - e), pos2(r.max.x - k, r.max.y)), D::South, C::ResizeVertical),
            (Rect::from_min_max(pos2(r.min.x, r.min.y + k), pos2(r.min.x + e, r.max.y - k)), D::West, C::ResizeHorizontal),
            (Rect::from_min_max(pos2(r.max.x - e, r.min.y + WIN.y), pos2(r.max.x, r.max.y - k)), D::East, C::ResizeHorizontal),
            (Rect::from_min_size(r.min, Vec2::splat(k)), D::NorthWest, C::ResizeNwSe),
            (Rect::from_min_max(r.max - Vec2::splat(k), r.max), D::SouthEast, C::ResizeNwSe),
            (Rect::from_min_max(pos2(r.min.x, r.max.y - k), pos2(r.min.x + k, r.max.y)), D::SouthWest, C::ResizeNeSw),
        ];
        for (i, (rect, d, c)) in list.into_iter().enumerate() {
            let t = ui.interact(rect, Id::unique(("edge", i)), Sense::drag());
            if t.hovered() {
                ctx.set_cursor_icon(c);
            }
            if t.drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
            }
        }
    }
    pub fn ask_end(&mut self, ctx: &Context, s: Sel) {
        use crate::know::Safe;
        let v = self.procs(&s);
        let Some(p) = v.first() else { return };
        let safe = crate::know::safe(&p.name, &p.path);
        let n = self.name(&s);
        if safe == Safe::Never {
            return self.moan("Windows cannot run without it");
        }
        // things of Windows always ask; the rest only if somebody wants to be asked
        if safe == Safe::Care || self.cfg.ask && safe == Safe::Work {
            let body = safe.text().to_string() + ".";
            self.sheet = Sheet::Ask { title: format!("End {n}?"), body, go: "End", act: Act::End(s) };
        } else {
            self.perform(ctx, Act::End(s));
        }
    }
    fn keys(&mut self, ctx: &Context) {
        let typing = ctx.text_edit_focused();
        let press = |k: Key| ctx.input(|i| i.key_pressed(k) && i.modifiers.is_none());
        let ctrl = |k: Key| ctx.input(|i| i.key_pressed(k) && i.modifiers.command);
        if press(Key::Escape) {
            if self.menu.is_some() {
                self.menu = None;
            } else if !matches!(self.sheet, Sheet::None) {
                self.sheet = Sheet::None;
            } else if !self.find.is_empty() || typing {
                self.find.clear();
                ctx.memory_mut(|m| m.stop_text_input());
            } else {
                self.sel = None;
            }
            return;
        }
        if !matches!(self.sheet, Sheet::None) || self.mini {
            return;
        }
        if ctrl(Key::F) {
            self.focus_find = true;
        }
        if ctrl(Key::N) {
            self.sheet = Sheet::Run;
        }
        if ctrl(Key::M) {
            self.set_mini(ctx, true);
        }
        if press(Key::F5) {
            self.shared.kick.store(true, Relaxed);
            self.fresh.clear();
        }
        if ctrl(Key::Comma) {
            self.go(ctx, Page::Settings);
        }
        for (i, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9].into_iter().enumerate() {
            if ctrl(k) {
                self.go(ctx, PAGES[i].0);
            }
        }
        if typing {
            return;
        }
        if press(Key::Delete) && let Some(s) = self.sel.clone() {
            self.ask_end(ctx, s);
        }
        if press(Key::Space) && matches!(self.page, Page::Home | Page::Apps | Page::Details | Page::Performance) {
            self.toggle_pause();
        }
        // start typing and it looks for it
        if matches!(self.page, Page::Apps | Page::Details | Page::Services | Page::Connections | Page::Startup | Page::History) {
            let t: String = ctx.input(|i| if i.modifiers.command || i.modifiers.alt { String::new() } else { i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None }).collect() });
            if !t.trim().is_empty() {
                self.find.push_str(&t);
                self.focus_find = true;
            }
        }
    }
    /// Task Manager's place, or its own again. Windows asks for an administrator.
    pub fn replace(&mut self, ctx: &Context, on: bool) {
        if on {
            // the copy that is put in place starts by itself and takes over from this one
            self.cfg.save();
        }
        self.spawn(ctx, move || {
            let r = if system::elevated() { system::do_it(&["replace".into(), if on { "on" } else { "off" }.into()]) } else { system::as_admin(&["replace", if on { "on" } else { "off" }]) };
            News::Replaced(r)
        });
    }
    /// Programs in the background hand back what they are not using.
    pub fn free_memory(&mut self, ctx: &Context) {
        let s = self.snap.clone();
        let v: Vec<Proc> = s.groups.iter().filter(|g| g.kind == Kind::Back).flat_map(|g| &g.procs).map(|i| s.procs[*i].clone()).collect();
        let (test, shared) = (crate::testing(), self.shared.clone());
        self.spawn(ctx, move || {
            let free = || unsafe {
                use windows::Win32::System::SystemInformation::*;
                let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
                let _ = GlobalMemoryStatusEx(&mut m);
                m.ullAvailPhys
            };
            let before = free();
            if !test {
                v.iter().for_each(|p| _ = act::trim(p));
                std::thread::sleep(Duration::from_millis(400));
            }
            shared.kick.store(true, Relaxed);
            News::Did(format!("{} freed", crate::know::bytes(free().saturating_sub(before))), Ok(()))
        });
    }
    pub fn toggle_pause(&mut self) {
        let on = self.shared.every.load(Relaxed) == 0;
        self.shared.every.store(if on { self.cfg.every } else { 0 }, Relaxed);
    }
    pub fn paused(&self) -> bool {
        self.shared.every.load(Relaxed) == 0
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &Context, raw: &mut egui::RawInput) {
        if let Some(d) = &mut self.dev {
            d.feed(raw);
        }
    }
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        let c = self.theme().room.c1;
        [c[0], c[1], c[2], 1.0]
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // whatever was put aside for a boost gets its turn back
        if let Some(b) = self.boost.take()
            && !crate::testing()
        {
            for (k, class) in b.changed {
                if let Some(p) = self.snap.find(k) {
                    let _ = act::eco(p, false);
                    let _ = act::priority(p, class);
                }
            }
        }
        if !crate::testing() {
            system::desk_end();
            self.shared.trail.lock().unwrap().save();
        }
        self.cfg.save();
    }
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.background && ctx.cumulative_frame_nr() >= 1 {
            // started with Windows: drawn once, off the screen, and now it waits
            self.background = false;
            self.sleep(&ctx);
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.cfg.stay && !self.leaving && self.dev.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.sleep(&ctx);
        }
        self.hear(&ctx);
        if self.veiled > 0 {
            self.veiled -= 1;
            if self.veiled == 0 {
                system::cloak(self.hwnd, false);
            }
            ctx.request_repaint();
        }
        let z = self.cfg.back.size.clamp(0.8, 1.5);
        ctx.set_zoom_factor(z);
        system::ZOOM.store((z * 1000.0) as u32, Relaxed);
        if !self.awake && self.dev.is_none() {
            return;
        }
        let new = self.shared.snap.lock().unwrap().clone();
        if new.n != self.snap.n {
            self.snap = new;
        }
        if ctx.cumulative_frame_nr() == 1 {
            self.on_top(&ctx);
        }
        self.look_after(&ctx);
        let (tab, tap, moved, dt, focused) = ctx.input(|i| (i.key_pressed(Key::Tab), i.pointer.any_pressed(), !i.raw.events.is_empty(), i.stable_dt, i.focused));
        // focus rings are for people using the keyboard
        if tab || tap {
            ctx.data_mut(|d| d.insert_temp(Id::unique("keys"), tab));
        }
        // the background drifts while you are doing something and comes to rest when you stop
        if self.cfg.motion && (focused || self.dev.is_some()) {
            if moved {
                self.energy = 1.0;
            }
            self.room_time += (dt.min(0.05) * self.energy.min(1.0) * self.cfg.back.speed) as f64;
            self.energy *= (-dt.min(0.05) * 1.3).exp();
            if self.energy > 0.02 && self.cfg.back.speed > 0.0 && self.cfg.back.kind != "None" {
                ctx.request_repaint_after(Duration::from_millis(15));
            }
        }
        if !self.mini && !self.cfg.max && !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            let s = ctx.content_rect().size() * z;
            if s.x > 500.0 && (s.x - self.cfg.size[0]).abs() + (s.y - self.cfg.size[1]).abs() > 1.0 {
                self.cfg.size = [s.x, s.y];
            }
        }
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) {
            self.go(&ctx, Page::Tools);
            self.hold(&ctx, p);
        }
        self.icons.tick(&ctx);
        self.keys(&ctx);

        let full = ctx.content_rect();
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(full).id_salt("root"));
        ui.set_clip_rect(full);
        let ui = &mut ui;
        if self.mini {
            crate::chrome::mini(self, ui);
        } else if self.cfg.welcomed || self.dev.is_some() && std::env::var_os("PULSE_WELCOME").is_none() {
            crate::chrome::show(self, ui);
        } else {
            crate::chrome::first(self, ui);
        }
        self.resize_edges(ui);
        // settings go to disk once they have been left alone for a moment
        if self.cfg != self.saved {
            let t = *self.save_at.get_or_insert(Instant::now());
            if t.elapsed() > Duration::from_millis(600) {
                {
                    let mut g = self.guard.lock().unwrap();
                    (g.pins, g.rules, g.hung) = (self.cfg.pins.clone(), self.cfg.rules.clone(), self.cfg.hung);
                }
                if !self.paused() {
                    self.shared.every.store(self.cfg.every, Relaxed);
                }
                self.cfg.save();
                self.saved = self.cfg.clone();
                self.save_at = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(650));
            }
        }
        if let Some(f) = self.dev.as_ref().and_then(|d| d.film.clone()) {
            self.fx.record(ui.painter(), full, f);
        }
        if let Some(d) = &mut self.dev {
            d.tick(&ctx);
        }
    }
}

/// The line a copy with more rights is started with: the job, how, and every process it is about.
pub fn for_admin(word: &str, arg: Option<String>, v: &[Proc]) -> Vec<String> {
    [word.to_string(), arg.unwrap_or("-".into())].into_iter().chain(v.iter().take(200).flat_map(|p| [p.pid.to_string(), p.born.to_string()])).collect()
}
/// Ink for writing straight on the room.
pub fn room_ink(a: &App) -> Ink {
    Ink(if a.dark() { 0.0 } else { 1.0 }, 1.0)
}
