//! The window: what is open, what is going on, and everything that can be done.
use crate::files::{self, Drive, Entry, Group, Kind, Layout, Shown, Sort, Spot, View};
use crate::glass::{Fx, Ink};
use crate::ops::{self, Clash, Job, Outcome, Progress, Undo};
use crate::pics::Pics;
use crate::system::{self, Cfg, Message};
use crate::ui::*;
use crate::walk::{self, Library, Map, Query, Stop, Tally};
use eframe::egui::{self, Color32, Context, Event, Id, Key, PointerButton, Pos2, Rect, Sense, Ui, Vec2, ViewportCommand, pos2};
use notify::Watcher;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    Home,
    Dir(PathBuf),
    Shelf(Kind),
    Projects,
    Find { words: String, root: Option<PathBuf> },
    Bin,
    Space(Option<PathBuf>),
    Settings,
}
impl Place {
    pub fn title(&self) -> String {
        match self {
            Place::Home => "Home".into(),
            Place::Dir(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| files::drives().into_iter().find(|d| d.path == *p).map(|d| d.name).unwrap_or_else(|| p.display().to_string())),
            Place::Shelf(k) => k.plural().into(),
            Place::Projects => "Projects".into(),
            Place::Find { words, .. } => format!("\u{201c}{}\u{201d}", words.trim()),
            Place::Bin => "Bin".into(),
            Place::Space(_) => "Space".into(),
            Place::Settings => "Settings".into(),
        }
    }
    pub fn dir(&self) -> Option<&PathBuf> {
        if let Place::Dir(p) = self { Some(p) } else { None }
    }
    /// shows a list of files
    pub fn lists(&self) -> bool {
        !matches!(self, Place::Home | Place::Space(_) | Place::Settings)
    }
    fn from_text(s: &str) -> Option<Place> {
        match s {
            "stow:home" => return Some(Place::Home),
            "stow:bin" => return Some(Place::Bin),
            "stow:space" => return Some(Place::Space(None)),
            "stow:settings" => return Some(Place::Settings),
            "stow:photos" => return Some(Place::Shelf(Kind::Photo)),
            "stow:videos" => return Some(Place::Shelf(Kind::Video)),
            _ => {}
        }
        // "C:\" arrives as C:" because of how Windows quotes a trailing backslash
        let s = s.trim().trim_matches('"').replace('/', "\\");
        let s = if s.len() == 2 && s.ends_with(':') { format!("{s}\\") } else { s };
        let s = if s.starts_with('~') { std::env::var("USERPROFILE").unwrap_or_default() + &s[1..] } else { s };
        let mut p = s.clone();
        for (k, v) in std::env::vars() {
            if s.contains('%') {
                let tag = format!("%{}%", k.to_lowercase());
                if let Some(i) = p.to_lowercase().find(&tag).filter(|i| p.is_char_boundary(*i) && p.is_char_boundary(i + tag.len())) {
                    p.replace_range(i..i + tag.len(), &v);
                }
            }
        }
        let p = PathBuf::from(p);
        p.is_dir().then_some(Place::Dir(p))
    }
}

pub fn place_from(s: &str) -> Option<Place> {
    Place::from_text(s)
}

pub struct Tab {
    pub id: u64,
    pub place: Place,
    back: Vec<(Place, f32)>,
    fwd: Vec<(Place, f32)>,
    pub items: Arc<Vec<Entry>>,
    pub order: Vec<usize>,
    pub heads: Vec<(String, usize)>,
    pub shown: Shown,
    pub sel: HashSet<PathBuf>,
    /// position in `order` the keyboard is at, and where a Shift range began
    pub at: Option<usize>,
    pub anchor: Option<usize>,
    pub loading: Option<Instant>,
    pub trouble: String,
    pub find: String,
    pub born: f64,
    pub scroll: f32,
    /// scroll here on the next frame
    pub jump: Option<f32>,
    pub show_at: bool,
    want: Vec<PathBuf>,
    turn: u64,
    stop: Stop,
    stale: bool,
}
static TURN: AtomicU64 = AtomicU64::new(1);
fn turn() -> u64 {
    TURN.fetch_add(1, Relaxed)
}
impl Tab {
    fn new(place: Place) -> Tab {
        Tab {
            id: turn(),
            place,
            back: vec![],
            fwd: vec![],
            items: Default::default(),
            order: vec![],
            heads: vec![],
            shown: View::default().settle(&[], false),
            sel: HashSet::new(),
            at: None,
            anchor: None,
            loading: None,
            trouble: String::new(),
            find: String::new(),
            born: 0.0,
            scroll: 0.0,
            jump: None,
            show_at: false,
            want: vec![],
            turn: 0,
            stop: Stop::default(),
            stale: false,
        }
    }
    pub fn entry(&self, pos: usize) -> Option<&Entry> {
        self.items.get(*self.order.get(pos)?)
    }
    /// The chosen items, in the order they are shown.
    pub fn chosen(&self) -> Vec<Entry> {
        if self.sel.is_empty() {
            return vec![];
        }
        self.order.iter().map(|i| &self.items[*i]).filter(|e| self.sel.contains(&e.path)).cloned().collect()
    }
}

pub enum News {
    Listed { turn: u64, items: Vec<Entry>, trouble: String, done: bool },
    More { turn: u64, items: Vec<Entry> },
    Library(Library),
    Drives(Vec<Drive>),
    Done(Outcome),
    Measured(u64, (u64, usize, usize)),
    Mapped(u64, Map),
    Inside(PathBuf, Inside),
    TidyTime,
}
#[derive(Clone, Default)]
pub enum Inside {
    #[default]
    Wait,
    Text(String),
    List(Vec<String>),
    Nothing,
}
/// A closer look at one file, with Space.
pub struct Look {
    pub entry: Entry,
    pub inside: Inside,
    pub born: f64,
}
pub struct Rename {
    pub path: PathBuf,
    pub text: String,
    pub fresh: bool,
}
pub struct Notice {
    pub text: String,
    pub at: Instant,
    pub undo: bool,
    pub bad: bool,
}
pub enum Sheet {
    None,
    Clash { from: Vec<PathBuf>, to: PathBuf, copy: bool, same: Vec<PathBuf> },
    Erase(Vec<PathBuf>),
    EmptyBin,
    Tidy(crate::tidy::Tidy),
    Batch(crate::tidy::Batch),
    Leave,
}
pub struct Drag {
    pub items: Vec<Entry>,
    pub from: Option<PathBuf>,
}
pub struct Item {
    pub glyph: &'static str,
    pub label: String,
    pub right: &'static str,
    pub on: bool,
    pub act: Option<Act>,
}
pub struct Menu {
    pub at: Pos2,
    pub quick: Vec<(&'static str, &'static str, Act)>,
    pub items: Vec<Item>,
    pub born: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Open,
    OpenTab,
    OpenWith,
    Admin,
    Reveal,
    Look,
    Copy,
    Cut,
    Paste,
    Duplicate,
    Rename,
    Recycle,
    Erase,
    Restore,
    EmptyBin,
    Extract,
    Zip,
    CopyPath,
    Properties,
    More,
    Pin,
    Terminal,
    NewFolder,
    NewText,
    SelectAll,
    Refresh,
    Undo,
    Redo,
    Explorer,
    Tidy,
    Info,
    Hidden,
    Layout(Layout),
    Sort(Sort),
    Group(Group),
    Go(Place),
    GoTab(Place),
    Unpin(String),
}
/// The space map, kept while its page is open.
#[derive(Default)]
pub struct Space {
    pub root: PathBuf,
    pub map: Option<Map>,
    pub at: usize,
    pub tally: Arc<Tally>,
    pub since: Option<Instant>,
    turn: u64,
    stop: Stop,
}

pub struct Picking {
    pub ask: system::Pick,
    /// the window was only opened for this
    away: bool,
}
impl Picking {
    pub fn title(&self) -> &'static str {
        match self.ask.what.as_str() {
            "picture" => "Choose a picture",
            "media" => "Choose something to play",
            "folder" => "Choose a folder",
            _ => "Choose a file",
        }
    }
    pub fn folder(&self) -> bool {
        self.ask.what == "folder"
    }
    pub fn takes(&self, e: &Entry) -> bool {
        match self.ask.what.as_str() {
            "picture" => e.kind == Kind::Photo,
            "media" => matches!(e.kind, Kind::Video | Kind::Music),
            "folder" => e.dir,
            _ => !e.dir,
        }
    }
}
pub struct App {
    pub fx: Fx,
    pub hwnd: isize,
    pub cfg: Cfg,
    saved: Cfg,
    save_at: Option<Instant>,
    pub pics: Pics,
    pub tabs: Vec<Tab>,
    pub tab: usize,
    pub lib: Arc<Library>,
    pub totals: HashMap<Kind, (usize, u64)>,
    pub lib_busy: bool,
    lib_at: Instant,
    pub spots: Vec<Spot>,
    pub drives: Vec<Drive>,
    news: Receiver<News>,
    pub told: Sender<News>,
    inbox: Receiver<Message>,
    pub running: Vec<Arc<Progress>>,
    undos: Vec<Undo>,
    redos: Vec<Undo>,
    pub notice: Option<Notice>,
    pub sheet: Sheet,
    pub menu: Option<Menu>,
    pub look: Option<Look>,
    pub rename: Option<Rename>,
    pub space: Space,
    /// cut files look faint until they are pasted
    pub cut: HashSet<PathBuf>,
    pub clip: usize,
    clip_seq: u32,
    pub drag: Option<Drag>,
    pub drop_to: Option<PathBuf>,
    /// pointer, including while Windows is dragging something over the window
    pub hand: Option<Pos2>,
    arrive: Vec<PathBuf>,
    release: bool,
    pub measured: Option<(u64, Vec<PathBuf>, Option<(u64, usize, usize)>, Stop)>,
    pub path_edit: Option<String>,
    pub focus_search: bool,
    pub taken: bool,
    pub pick_on_open: Option<PathBuf>,
    dirty: Arc<Mutex<HashSet<PathBuf>>>,
    dirty_at: Option<Instant>,
    watcher: Option<notify::RecommendedWatcher>,
    watched: HashSet<PathBuf>,
    pub room_time: f64,
    pub stir: crate::look::Stir,
    pub energy: f32,
    pub dev: Option<crate::dev::Dev>,
    background: bool,
    pub leaving: bool,
    awake: bool,
    /// frames until the window may be seen again after waiting in the background
    veiled: u8,
    was_away: bool,
    pub logo: Option<egui::TextureHandle>,
    /// another program is waiting for something to be chosen
    pub pick: Option<Picking>,
    _only: Option<system::Only>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, open: Vec<String>, select: Vec<String>, pick: Option<system::Pick>, background: bool, only: Option<system::Only>) -> Result<Self, String> {
        let ctx = &cc.egui_ctx;
        let gl = cc.gl.clone().ok_or("OpenGL is not available")?;
        setup_fonts(ctx);
        ctx.options_mut(|o| {
            o.zoom_with_keyboard = false;
            o.reduce_texture_memory = true;
        });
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
        let wake = |c: &Context| {
            let c = c.clone();
            move || {
                // a hidden window hears about it sooner this way
                if !crate::testing() && !system::visible(hwnd) {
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
        system::listen(tx.clone(), wake(ctx));
        system::set_catch(cfg.catch && (!crate::testing() || std::env::var_os("STOW_CATCH").is_some()));
        system::catch_explorer(tx, wake(ctx));
        let (told, news) = channel();
        let spots = files::spots();
        {
            let (told, ctx) = (told.clone(), ctx.clone());
            std::thread::spawn(move || {
                let mut last = vec![];
                for i in 0u32.. {
                    if i.is_multiple_of(12) && i > 0 && told.send(News::TidyTime).is_err() {
                        return;
                    }
                    if system::visible(hwnd) || i == 0 {
                        let d = files::drives();
                        if d != last {
                            last = d.clone();
                            let _ = told.send(News::Drives(d));
                            ctx.request_repaint();
                        }
                    } else if i.is_multiple_of(12) {
                        ctx.request_repaint();
                    }
                    std::thread::sleep(Duration::from_secs(5));
                }
            });
        }
        let dirty: Arc<Mutex<HashSet<PathBuf>>> = Default::default();
        let watcher = {
            let (dirty, ctx) = (dirty.clone(), ctx.clone());
            notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
                let Ok(e) = e else { return };
                if e.kind.is_access() {
                    return;
                }
                let mut d = dirty.lock().unwrap();
                let before = d.len();
                e.paths.iter().filter_map(|p| p.parent()).for_each(|p| _ = d.insert(p.to_path_buf()));
                if d.len() > before {
                    ctx.request_repaint();
                }
            })
            .ok()
        };
        let lib = Arc::new(walk::load(&system::data_dir().join("shelves.txt"), cfg.clean));
        let mut a = App {
            fx: Fx::new(&gl),
            hwnd,
            saved: cfg.clone(),
            save_at: None,
            pics: Pics::new(ctx),
            tabs: vec![],
            tab: 0,
            totals: walk::totals(&lib),
            lib,
            lib_busy: false,
            lib_at: Instant::now(),
            spots,
            drives: files::drives(),
            news,
            told,
            inbox,
            running: vec![],
            undos: vec![],
            redos: vec![],
            notice: None,
            sheet: Sheet::None,
            menu: None,
            look: None,
            rename: None,
            space: Space::default(),
            cut: HashSet::new(),
            clip: 0,
            clip_seq: u32::MAX,
            drag: None,
            drop_to: None,
            hand: None,
            arrive: vec![],
            release: false,
            measured: None,
            path_edit: None,
            focus_search: false,
            taken: system::taken_over(),
            pick_on_open: None,
            dirty,
            dirty_at: None,
            watcher,
            watched: HashSet::new(),
            room_time: 40.0,
            stir: Default::default(),
            energy: 1.0,
            dev: crate::dev::Dev::from_env(),
            background,
            leaving: false,
            veiled: 0,
            was_away: true,
            logo: None,
            pick: None,
            awake: !background,
            cfg,
            _only: only,
        };
        a.receive(ctx, Message { open, select, pick });
        a.scan_library(ctx);
        a.watch();
        Ok(a)
    }

    pub fn theme(&self) -> Theme {
        self.cfg.back.dress(theme(&self.cfg.theme))
    }
    /// The background, `show` strong.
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
    /// Something faint to lay text on: lighter in light rooms, darker in dark ones.
    pub fn veil(&self, a: f32) -> Color32 {
        if self.dark() { Color32::from_white_alpha((a * 0.45 * 255.0) as u8) } else { Color32::from_rgba_unmultiplied(255, 250, 255, (a * 255.0) as u8) }
    }
    pub fn t(&self) -> &Tab {
        &self.tabs[self.tab]
    }
    pub fn tm(&mut self) -> &mut Tab {
        &mut self.tabs[self.tab]
    }
    pub fn say(&mut self, t: impl Into<String>) {
        self.notice = Some(Notice { text: t.into(), at: Instant::now(), undo: false, bad: false });
    }
    pub fn moan(&mut self, t: impl Into<String>) {
        self.notice = Some(Notice { text: t.into(), at: Instant::now(), undo: false, bad: true });
    }
    /// Something lies over the files and takes the clicks.
    pub fn covered(&self) -> bool {
        self.menu.is_some() || self.look.is_some() || !matches!(self.sheet, Sheet::None)
    }

    // ------------------------------------------------ going places

    pub fn go(&mut self, ctx: &Context, p: Place) {
        self.menu = None;
        self.look = None;
        self.path_edit = None;
        self.rename = None;
        let t = self.tm();
        if t.place == p {
            return self.load(ctx, self.tab, false);
        }
        let old = std::mem::replace(&mut t.place, p);
        let live = matches!((&old, &t.place), (Place::Find { .. }, Place::Find { .. }));
        // changing the words of a search is not a new step
        if !live {
            t.back.push((old, t.scroll));
            t.fwd.clear();
        }
        t.jump = Some(0.0);
        self.load(ctx, self.tab, true);
        self.settle(ctx);
    }
    /// Most folders are read in a millisecond or two. Waiting that long is better than showing an empty page first.
    fn settle(&mut self, ctx: &Context) {
        let from = Instant::now();
        while self.t().loading.is_some() && !matches!(self.t().place, Place::Find { .. }) && from.elapsed() < Duration::from_millis(60) {
            self.hear(ctx);
            if self.t().loading.is_some() {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
    pub fn back(&mut self, ctx: &Context, forward: bool) {
        let t = self.tm();
        let Some((p, s)) = (if forward { t.fwd.pop() } else { t.back.pop() }) else { return };
        let old = std::mem::replace(&mut t.place, p);
        let from = old.dir().cloned();
        if forward { t.back.push((old, t.scroll)) } else { t.fwd.push((old, t.scroll)) }
        t.jump = Some(s);
        self.rename = None;
        self.load(ctx, self.tab, true);
        // coming back out of a folder leaves it picked, so you know where you were
        if let Some(d) = from.filter(|_| !forward) {
            self.tm().want = vec![d];
        }
        self.settle(ctx);
    }
    /// Picks a file as soon as the folder has been read.
    pub fn pick_later(&mut self, p: PathBuf) {
        self.tm().want = vec![p];
    }
    pub fn can(&self, forward: bool) -> bool {
        !if forward { &self.t().fwd } else { &self.t().back }.is_empty()
    }
    pub fn up(&mut self, ctx: &Context) {
        match self.t().place.clone() {
            Place::Dir(d) => match d.parent() {
                Some(p) => {
                    let p = p.to_path_buf();
                    self.go(ctx, Place::Dir(p));
                    self.tm().want = vec![d];
                }
                None => self.go(ctx, Place::Home),
            },
            Place::Home => {}
            _ => self.go(ctx, Place::Home),
        }
    }
    pub fn new_tab(&mut self, ctx: &Context, p: Place) {
        self.tabs.insert((self.tab + 1).min(self.tabs.len()), Tab::new(p));
        self.tab = (self.tab + 1).min(self.tabs.len() - 1);
        self.load(ctx, self.tab, true);
    }
    pub fn close_tab(&mut self, ctx: &Context, i: usize) {
        if self.tabs.len() == 1 {
            return ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        self.tabs.remove(i).stop.store(true, Relaxed);
        if self.tab > i || self.tab >= self.tabs.len() {
            self.tab -= 1;
        }
        self.rename = None;
        self.watch();
    }
    /// Gives the program that asked its answer; nothing chosen means never mind.
    pub fn picked(&mut self, ctx: &Context, v: Vec<PathBuf>) {
        if let Some(p) = self.pick.take() {
            p.ask.answer(&v);
            if p.away && self.dev.is_none() {
                self.sleep(ctx);
            }
        }
    }
    /// Puts on a theme.
    pub fn wear(&mut self, ctx: &Context, name: &str) {
        self.cfg.theme = name.into();
        style(ctx, &self.cfg);
        system::round_corners(self.hwnd, self.dark());
    }
    fn receive(&mut self, ctx: &Context, m: Message) {
        if let Some(p) = m.pick.clone() {
            if let Some(old) = self.pick.take() {
                old.ask.answer(&[]);
            }
            self.pick = Some(Picking { ask: p, away: self.was_away });
        }
        let mut places = vec![];
        for o in &m.open {
            match Place::from_text(o) {
                Some(p) => places.push((p, vec![])),
                None => {
                    // a file: go to its folder and pick it
                    let p = PathBuf::from(o.trim_matches('"'));
                    if p.is_file() && let Some(d) = p.parent() {
                        places.push((Place::Dir(d.to_path_buf()), vec![p.clone()]));
                    } else if let Some(s) = o.strip_prefix("::") {
                        system::explorer_shell(&format!("::{s}"));
                        if !self.tabs.is_empty() {
                            return;
                        }
                    } else {
                        self.moan(format!("{o} could not be found"));
                    }
                }
            }
        }
        if let Some(l) = places.last_mut() {
            l.1.extend(m.select.iter().map(PathBuf::from));
        }
        if places.is_empty() && (self.tabs.is_empty() || system::visible(self.hwnd) && self.awake) {
            places.push((Place::Home, vec![]));
        }
        for (p, want) in places {
            if let Some(i) = self.tabs.iter().position(|t| t.place == p) {
                self.tab = i;
                self.load(ctx, i, false);
            } else if self.tabs.len() == 1 && self.t().place == Place::Home && self.t().back.is_empty() {
                self.go(ctx, p);
                self.tm().back.clear();
            } else {
                self.tabs.push(Tab::new(p));
                self.tab = self.tabs.len() - 1;
                self.load(ctx, self.tab, true);
            }
            if !want.is_empty() {
                self.tm().want = want;
            }
        }
        self.watch();
    }
    fn timeline(&self, p: &Place) -> bool {
        match p {
            Place::Dir(d) => self.spots.iter().any(|s| s.name == "Downloads" && s.path == *d),
            Place::Shelf(_) | Place::Projects | Place::Bin => true,
            _ => false,
        }
    }
    pub fn view_key(p: &Place) -> String {
        match p {
            Place::Dir(d) => d.to_string_lossy().to_lowercase(),
            Place::Find { .. } => ":find".into(),
            p => format!(":{}", p.title()),
        }
    }
    pub fn view(&self) -> View {
        self.cfg.views.get(&Self::view_key(&self.t().place)).copied().unwrap_or_default()
    }
    pub fn set_view(&mut self, f: impl FnOnce(&mut View)) {
        let mut v = self.view();
        f(&mut v);
        let k = Self::view_key(&self.t().place);
        if v == View::default() { self.cfg.views.remove(&k) } else { self.cfg.views.insert(k, v) };
        self.arrange(self.tab);
    }
    /// Reads what a tab shows. `fresh` clears what was there first.
    pub fn load(&mut self, ctx: &Context, i: usize, fresh: bool) {
        let clean = self.cfg.clean;
        let hidden = self.cfg.hidden;
        let lib = self.lib.clone();
        let (told, c) = (self.told.clone(), ctx.clone());
        let t = &mut self.tabs[i];
        t.stop.store(true, Relaxed);
        t.stop = Stop::default();
        t.turn = turn();
        t.stale = false;
        if fresh {
            t.items = Default::default();
            t.sel.clear();
            t.want.clear();
            (t.at, t.anchor) = (None, None);
            t.trouble.clear();
            t.born = ctx.time();
            if !matches!(t.place, Place::Find { .. }) {
                t.find.clear();
            }
            ctx.data_mut(|d| d.remove::<Rect>(Id::unique("lens")));
        }
        t.loading = Some(Instant::now());
        let (turn, stop, place) = (t.turn, t.stop.clone(), t.place.clone());
        let send = move |n: News| {
            let _ = told.send(n);
            c.request_repaint();
        };
        let listed = move |items, trouble: String| News::Listed { turn, items, trouble, done: true };
        match place {
            Place::Dir(d) => drop(std::thread::spawn(move || match std::fs::read_dir(&d) {
                Ok(r) => {
                    let v = r.flatten().filter_map(|f| f.metadata().ok().map(|m| Entry::new(f.path(), &m, clean))).filter(|e| hidden || !e.hidden()).collect();
                    send(listed(v, String::new()));
                }
                Err(e) => send(listed(
                    vec![],
                    match e.kind() {
                        std::io::ErrorKind::PermissionDenied => "Windows does not let you look in here".into(),
                        std::io::ErrorKind::NotFound => "This folder is not there any more".into(),
                        _ => format!("This folder could not be read. {e}"),
                    },
                )),
            })),
            Place::Shelf(k) => send(listed(lib.files.iter().filter(|e| e.kind == k).cloned().collect(), String::new())),
            Place::Projects => send(listed(lib.projects.clone(), String::new())),
            Place::Bin => drop(std::thread::spawn(move || send(listed(ops::bin(), String::new())))),
            Place::Find { words, root } => {
                let q = Query::parse(&words);
                if q.empty() {
                    return send(listed(vec![], String::new()));
                }
                let near: Vec<PathBuf> = match &root {
                    Some(r) => vec![r.clone()],
                    None => std::env::var_os("USERPROFILE").map(PathBuf::from).into_iter().collect(),
                };
                std::thread::spawn(move || {
                    let first = std::sync::atomic::AtomicBool::new(true);
                    let give = |v: Vec<Entry>| {
                        let v: Vec<Entry> = v.into_iter().filter(|e| hidden || !e.hidden()).collect();
                        if first.swap(false, Relaxed) {
                            send(News::Listed { turn, items: v, trouble: String::new(), done: false })
                        } else if !v.is_empty() {
                            send(News::More { turn, items: v })
                        }
                    };
                    walk::search(near.clone(), q.clone(), root.is_some(), clean, stop.clone(), give);
                    if root.is_none() && !stop.load(Relaxed) {
                        // then the rest of the PC
                        walk::search(files::drives().into_iter().map(|d| d.path).collect(), q, false, clean, stop.clone(), |v| give(v.into_iter().filter(|e| !e.path.starts_with(&near[0])).collect()));
                    }
                    give(vec![]);
                    send(News::More { turn, items: vec![] });
                });
            }
            Place::Space(root) => {
                let root = root.unwrap_or_else(|| PathBuf::from("C:\\"));
                if self.space.root != root || self.space.map.is_none() && self.space.since.is_none() {
                    self.scan_space(ctx, root);
                }
                self.tabs[i].loading = None;
            }
            Place::Home | Place::Settings => t.loading = None,
        }
        self.watch();
    }
    pub fn scan_space(&mut self, ctx: &Context, root: PathBuf) {
        self.space.stop.store(true, Relaxed);
        self.space = Space { root: root.clone(), since: Some(Instant::now()), turn: turn(), ..Default::default() };
        let (told, c, tally, stop, turn) = (self.told.clone(), ctx.clone(), self.space.tally.clone(), self.space.stop.clone(), self.space.turn);
        std::thread::spawn(move || {
            let m = walk::map(root, &tally, &stop);
            if !stop.load(Relaxed) {
                let _ = told.send(News::Mapped(turn, m));
                c.request_repaint();
            }
        });
    }
    pub fn scan_library(&mut self, ctx: &Context) {
        if self.lib_busy {
            return;
        }
        self.lib_busy = true;
        self.lib_at = Instant::now();
        let mut roots: Vec<PathBuf> = vec![];
        for s in &self.spots {
            if !roots.iter().any(|r| s.path.starts_with(r)) {
                roots.push(s.path.clone());
            }
        }
        let (told, c, clean) = (self.told.clone(), ctx.clone(), self.cfg.clean);
        std::thread::spawn(move || {
            let l = walk::library(roots, clean, Stop::default());
            walk::save(&l, &system::data_dir().join("shelves.txt"));
            let _ = told.send(News::Library(l));
            c.request_repaint();
        });
    }
    /// Puts a tab's items in order again.
    pub fn arrange(&mut self, i: usize) {
        let v = self.cfg.views.get(&Self::view_key(&self.tabs[i].place)).copied().unwrap_or_default();
        let line = self.timeline(&self.tabs[i].place);
        let t = &mut self.tabs[i];
        let picked = t.at.and_then(|p| t.entry(p)).map(|e| e.path.clone());
        t.shown = v.settle(&t.items, line);
        let find = if matches!(t.place, Place::Find { .. }) { Query { max: u64::MAX, ..Default::default() } } else { Query::parse(&t.find) };
        let today = files::local(files::now());
        let (o, h) = files::arrange(&t.items, |e| find.empty() || find.hit(&e.name, e.dir, e.size, || e.arrived(), today) || find.said.is_empty() && find.words.iter().all(|w| e.nice.to_lowercase().contains(w)), t.shown);
        (t.order, t.heads) = (o, h);
        t.at = picked.and_then(|p| t.order.iter().position(|i| t.items[*i].path == p));
        if t.at.is_none() {
            t.anchor = None;
        }
    }
    fn watch(&mut self) {
        let want: HashSet<PathBuf> = self.tabs.iter().filter_map(|t| t.place.dir().cloned()).chain(self.spots.iter().filter(|s| matches!(s.name, "Downloads" | "Desktop")).map(|s| s.path.clone())).collect();
        if let Some(w) = &mut self.watcher {
            for p in self.watched.difference(&want) {
                let _ = w.unwatch(p);
            }
            for p in want.difference(&self.watched) {
                let _ = w.watch(p, notify::RecursiveMode::NonRecursive);
            }
        }
        self.watched = want;
    }

    // ------------------------------------------------ doing things

    pub fn run(&mut self, ctx: &Context, job: Job, was_undo: bool) {
        let (told, c) = (self.told.clone(), ctx.clone());
        let owner = if crate::testing() { 0 } else { self.hwnd };
        self.running.push(ops::start(job, owner, was_undo, move |o| {
            let _ = told.send(News::Done(o));
            c.request_repaint();
        }));
    }
    pub fn can_undo(&self) -> bool {
        !self.undos.is_empty()
    }
    /// Copies or moves, asking first if something of that name is already there.
    pub fn transfer(&mut self, ctx: &Context, from: Vec<PathBuf>, to: PathBuf, copy: bool) {
        let n = from.len();
        let from: Vec<PathBuf> = from.into_iter().filter(|f| !to.starts_with(f)).collect();
        if from.len() < n {
            self.moan("A folder cannot go inside itself");
        }
        let here = |f: &PathBuf| f.parent() == Some(&to);
        if from.is_empty() || !copy && from.iter().all(here) {
            return;
        }
        let same: Vec<PathBuf> = from.iter().filter(|f| !here(f) && f.file_name().is_some_and(|n| to.join(n).exists())).cloned().collect();
        if same.is_empty() {
            let clash = Clash::KeepBoth;
            self.run(ctx, if copy { Job::Copy { from, to, clash } } else { Job::Move { from, to, clash } }, false);
        } else {
            self.sheet = Sheet::Clash { from, to, copy, same };
        }
    }
    pub fn paste(&mut self, ctx: &Context) {
        let Some(to) = self.t().place.dir().cloned() else { return self.say("Open a folder to paste into") };
        match ops::clip_read() {
            Some((v, cut)) if !v.is_empty() => {
                self.transfer(ctx, v, to, !cut);
                if cut {
                    ops::clip_clear();
                    self.cut.clear();
                }
            }
            _ => self.say("There are no files on the clipboard"),
        }
    }
    pub fn open(&mut self, ctx: &Context, e: &Entry, tab: bool) {
        if self.t().place == Place::Bin {
            return self.say("Restore it first to open it");
        }
        let dir = if e.dir { Some(e.path.clone()) } else if e.ext() == "lnk" { ops::shortcut(&e.path).filter(|p| p.is_dir()) } else { None };
        if self.pick.as_ref().is_some_and(|p| dir.is_none() && p.takes(e)) {
            return self.picked(ctx, vec![e.path.clone()]);
        }
        match dir {
            Some(d) if tab => self.new_tab(ctx, Place::Dir(d)),
            Some(d) => self.go(ctx, Place::Dir(d)),
            None => {
                if crate::testing() {
                    eprintln!("would open {}", e.path.display());
                } else {
                    ops::open(&e.path);
                }
                self.say(format!("Opening {}", e.nice));
            }
        }
    }
    pub fn start_rename(&mut self, e: &Entry) {
        self.rename = Some(Rename { path: e.path.clone(), text: e.name.clone(), fresh: true });
    }
    pub fn finish_rename(&mut self, ctx: &Context) {
        let Some(r) = self.rename.take() else { return };
        let name = r.text.trim().trim_end_matches('.').to_string();
        let to = r.path.with_file_name(&name);
        if name.is_empty() || to == r.path {
            return;
        }
        if let Some(c) = name.chars().find(|c| "\\/:*?\"<>|".contains(*c)) {
            return self.moan(format!("A name cannot have {c} in it"));
        }
        if to.exists() && to.to_string_lossy().to_lowercase() != r.path.to_string_lossy().to_lowercase() {
            return self.moan(format!("There is already something called {name} here"));
        }
        self.run(ctx, Job::Place { pairs: vec![(r.path, to)], said: format!("Renamed to {name}"), sweep: vec![] }, false);
    }
    fn make_new(&mut self, folder: bool) {
        let Some(d) = self.t().place.dir().cloned() else { return self.say("Open a folder first") };
        let p = files::free_path(&d.join(if folder { "New folder" } else { "New note.txt" }));
        let r = if folder { std::fs::create_dir(&p) } else { std::fs::File::create_new(&p).map(drop) };
        match r {
            Ok(_) => {
                self.undos.push(Undo::Recycle(vec![p.clone()]));
                self.rename = Some(Rename { path: p.clone(), text: p.file_name().unwrap().to_string_lossy().into_owned(), fresh: true });
                self.tm().want = vec![p];
                self.dirty.lock().unwrap().insert(d);
            }
            Err(e) => self.moan(format!("Could not make it here. {e}")),
        }
    }
    pub fn perform(&mut self, ctx: &Context, act: Act) {
        self.menu = None;
        let sel = self.t().chosen();
        let paths: Vec<PathBuf> = sel.iter().map(|e| e.path.clone()).collect();
        let here = self.t().place.dir().cloned();
        // things that need something picked
        let one = sel.first().cloned();
        match act {
            Act::Open => {
                if let [e] = &sel[..] {
                    self.open(ctx, e, false);
                } else {
                    for e in sel.iter().take(20) {
                        self.open(ctx, e, true);
                    }
                }
            }
            Act::OpenTab => sel.iter().take(20).for_each(|e| self.open(ctx, e, true)),
            Act::OpenWith => one.iter().for_each(|e| ops::open_with(&e.path)),
            Act::Admin => one.iter().for_each(|e| ops::open_admin(&e.path)),
            Act::Reveal => {
                if let Some(e) = one && let Some(d) = e.path.parent() {
                    self.go(ctx, Place::Dir(d.to_path_buf()));
                    self.tm().want = vec![e.path];
                }
            }
            Act::Look => {
                if let Some(e) = self.t().at.and_then(|i| self.t().entry(i)).filter(|e| self.t().sel.contains(&e.path)).cloned().or(one) {
                    self.look_at(ctx, e);
                }
            }
            Act::Copy | Act::Cut => {
                let cut = act == Act::Cut;
                if !paths.is_empty() && ops::clip_files(&paths, cut) {
                    self.say(format!("{} {}", files::count(paths.len(), "item"), if cut { "ready to move" } else { "copied" }));
                    self.cut = if cut { paths.into_iter().collect() } else { HashSet::new() };
                }
            }
            Act::Paste => self.paste(ctx),
            Act::Duplicate => {
                if let Some(d) = here && !paths.is_empty() {
                    self.run(ctx, Job::Copy { from: paths, to: d, clash: Clash::KeepBoth }, false);
                }
            }
            Act::Rename => match &sel[..] {
                [] => {}
                [e] => self.start_rename(&e.clone()),
                _ => self.sheet = Sheet::Batch(crate::tidy::Batch::new(sel)),
            },
            Act::Recycle if self.t().place == Place::Bin => self.perform(ctx, Act::Erase),
            Act::Recycle => {
                if !paths.is_empty() {
                    self.look = None;
                    self.run(ctx, Job::Recycle(paths), false);
                }
            }
            Act::Erase => {
                if !paths.is_empty() {
                    self.look = None;
                    self.sheet = Sheet::Erase(paths);
                }
            }
            Act::Restore => {
                if !sel.is_empty() {
                    self.run(ctx, Job::Restore(sel.into_iter().map(|e| (e.path, PathBuf::from(e.note))).collect()), false);
                }
            }
            Act::EmptyBin => self.sheet = Sheet::EmptyBin,
            Act::Extract => self.run(ctx, Job::Extract(sel.iter().filter(|e| e.kind == Kind::Archive).map(|e| e.path.clone()).collect()), false),
            Act::Zip => {
                if let Some(e) = one {
                    let n = if sel.len() == 1 { files::stem(&e.name).to_string() } else { e.path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or("Files".into()) };
                    // everything has to sit in one folder for the names inside to make sense
                    let top = e.path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                    if paths.iter().any(|p| p.parent() != Some(&top)) {
                        return self.moan("Pick files from one folder to pack them");
                    }
                    self.run(ctx, Job::Zip { from: paths, to: top.join(format!("{n}.zip")) }, false);
                }
            }
            Act::CopyPath => {
                let v = if paths.is_empty() { here.into_iter().collect() } else { paths };
                ctx.copy_text(v.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\r\n"));
                self.say("Path copied");
            }
            Act::Properties => one.map(|e| e.path).or(here).iter().for_each(|p| ops::properties(p)),
            Act::More => {
                let v = if paths.is_empty() { here.into_iter().collect() } else { paths };
                let c = ctx.clone();
                if !v.is_empty() {
                    ops::windows_menu(v, move || c.request_repaint());
                }
            }
            Act::Pin => {
                let dirs: Vec<PathBuf> = if sel.is_empty() { here.into_iter().collect() } else { sel.iter().filter(|e| e.dir).map(|e| e.path.clone()).collect() };
                for d in dirs {
                    let s = d.to_string_lossy().into_owned();
                    if !self.cfg.pins.contains(&s) {
                        self.cfg.pins.push(s);
                    }
                }
            }
            Act::Unpin(s) => self.cfg.pins.retain(|p| *p != s),
            Act::Terminal => {
                if let Some(d) = one.filter(|e| e.dir).map(|e| e.path).or(here) {
                    ops::terminal(&d);
                }
            }
            Act::NewFolder => self.make_new(true),
            Act::NewText => self.make_new(false),
            Act::SelectAll => {
                let t = self.tm();
                t.sel = t.order.iter().map(|i| t.items[*i].path.clone()).collect();
            }
            Act::Refresh => {
                self.pics.clear();
                if self.t().place == Place::Home || matches!(self.t().place, Place::Shelf(_) | Place::Projects) {
                    self.scan_library(ctx);
                }
                self.load(ctx, self.tab, false);
            }
            Act::Undo | Act::Redo => {
                let undo = act == Act::Undo;
                match if undo { self.undos.pop() } else { self.redos.pop() } {
                    Some(u) => {
                        self.notice = None;
                        // an undone undo is an ordinary step again
                        self.run(ctx, u.job(), undo);
                    }
                    None => self.say(if undo { "Nothing to undo" } else { "Nothing to redo" }),
                }
            }
            Act::Explorer => {
                if let Some(d) = one.filter(|e| e.dir).map(|e| e.path).or(here) {
                    system::explorer(&d);
                }
            }
            Act::Tidy => {
                if let Some(d) = here {
                    self.sheet = Sheet::Tidy(crate::tidy::Tidy::plan(&d, self.cfg.tidy_names, 0));
                }
            }
            Act::Info => self.cfg.info = !self.cfg.info,
            Act::Hidden => {
                self.cfg.hidden = !self.cfg.hidden;
                self.load(ctx, self.tab, false);
            }
            Act::Layout(l) => self.set_view(|v| v.layout = l),
            Act::Sort(s) => {
                let now = self.t().shown;
                self.set_view(|v| {
                    // pressing the same one again turns it round
                    v.up = (now.sort == s).then_some(!now.up);
                    v.sort = Some(s);
                });
            }
            Act::Group(g) => self.set_view(|v| v.group = g),
            Act::Go(p) => self.go(ctx, p),
            Act::GoTab(p) => self.new_tab(ctx, p),
        }
    }
    pub fn look_at(&mut self, ctx: &Context, e: Entry) {
        let (told, c, p, kind, cloud, dir) = (self.told.clone(), ctx.clone(), e.path.clone(), e.kind, e.cloud(), e.dir);
        let born = self.look.as_ref().map(|l| l.born).unwrap_or(ctx.time());
        let ext = e.ext();
        self.look = Some(Look { entry: e, inside: Inside::Wait, born });
        std::thread::spawn(move || {
            let inside = if cloud {
                Inside::Nothing
            } else if dir {
                let mut v: Vec<String> = std::fs::read_dir(&p).into_iter().flatten().flatten().take(400).map(|f| f.file_name().to_string_lossy().into_owned() + if f.file_type().is_ok_and(|t| t.is_dir()) { "\\" } else { "" }).collect();
                v.sort_by(|a, b| b.ends_with('\\').cmp(&a.ends_with('\\')).then_with(|| files::natural(a, b)));
                Inside::List(v)
            } else if kind == Kind::Archive && ext != "img" && ext != "iso" {
                Inside::List(ops::peek_archive(&p))
            } else if matches!(kind, Kind::Code | Kind::Other) || matches!(ext.as_str(), "txt" | "md" | "csv" | "log" | "srt" | "vtt" | "svg" | "ics" | "vcf") {
                use std::io::Read;
                let mut b = vec![];
                let _ = std::fs::File::open(&p).map(|f| f.take(200_000).read_to_end(&mut b));
                if b.iter().take(4000).any(|c| *c == 0) { Inside::Nothing } else { Inside::Text(String::from_utf8_lossy(&b).replace('\t', "    ").replace('\r', "")) }
            } else {
                Inside::Nothing
            };
            let _ = told.send(News::Inside(p, inside));
            c.request_repaint();
        });
    }

    // ------------------------------------------------ news from the threads

    fn background(&mut self, ctx: &Context) {
        while let Ok(m) = self.inbox.try_recv() {
            self.was_away = !self.awake;
            self.wake(ctx);
            self.receive(ctx, m);
        }
        self.hear(ctx);
        // a search pours in; put it in order now and then rather than for every folder
        for i in 0..self.tabs.len() {
            if self.tabs[i].stale {
                self.tabs[i].stale = false;
                self.arrange(i);
            }
        }
        self.look_after(ctx);
    }
    fn hear(&mut self, ctx: &Context) {
        let news: Vec<News> = self.news.try_iter().collect();
        for n in news {
            match n {
                News::Listed { turn, items, trouble, done } => {
                    let Some(i) = self.tabs.iter().position(|t| t.turn == turn) else { continue };
                    let t = &mut self.tabs[i];
                    (t.items, t.trouble) = (Arc::new(items), trouble);
                    if done {
                        t.loading = None;
                    }
                    let there: HashSet<&PathBuf> = t.items.iter().map(|e| &e.path).collect();
                    t.sel.retain(|p| there.contains(p));
                    drop(there);
                    self.arrange(i);
                    self.point_out(i);
                }
                News::More { turn, items } => {
                    let Some(i) = self.tabs.iter().position(|t| t.turn == turn) else { continue };
                    let t = &mut self.tabs[i];
                    if items.is_empty() {
                        t.loading = None;
                    } else {
                        Arc::make_mut(&mut t.items).extend(items);
                        t.stale = true;
                    }
                }
                News::Library(l) => {
                    self.lib_busy = false;
                    self.totals = walk::totals(&l);
                    self.lib = Arc::new(l);
                    for i in 0..self.tabs.len() {
                        if matches!(self.tabs[i].place, Place::Shelf(_) | Place::Projects) {
                            self.load(ctx, i, false);
                        }
                    }
                }
                News::Drives(d) => self.drives = d,
                News::Done(o) => self.finished(ctx, o),
                News::Measured(id, m) => {
                    if let Some(x) = self.measured.as_mut().filter(|x| x.0 == id) {
                        x.2 = Some(m);
                    }
                }
                News::Mapped(turn, m) => {
                    if self.space.turn == turn {
                        self.space.map = Some(m);
                        self.space.at = 0;
                    }
                }
                News::Inside(p, i) => {
                    if let Some(l) = self.look.as_mut().filter(|l| l.entry.path == p) {
                        l.inside = i;
                    }
                }
                News::TidyTime => self.tidy_time(ctx),
            }
        }
    }
    fn look_after(&mut self, ctx: &Context) {
        // folders that changed on disk, once things calm down for a moment
        if !self.dirty.lock().unwrap().is_empty() && self.dirty_at.is_none() {
            self.dirty_at = Some(Instant::now());
        }
        if let Some(t) = self.dirty_at {
            if t.elapsed() > Duration::from_millis(140) {
                self.dirty_at = None;
                let d = std::mem::take(&mut *self.dirty.lock().unwrap());
                d.iter().for_each(|d| self.pics.forget_peek(d));
                for i in 0..self.tabs.len() {
                    if self.tabs[i].place.dir().is_some_and(|p| d.contains(p)) {
                        self.load(ctx, i, false);
                    }
                }
                if self.lib_at.elapsed() > Duration::from_secs(20) && self.spots.iter().any(|s| d.contains(&s.path)) {
                    self.scan_library(ctx);
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
        }
        let seq = unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        if seq != self.clip_seq {
            self.clip_seq = seq;
            let c = ops::clip_read();
            self.clip = c.as_ref().map_or(0, |c| c.0.len());
            // somebody else's clipboard now
            if !c.is_some_and(|(v, cut)| cut && v.iter().all(|p| self.cut.contains(p))) {
                self.cut.clear();
            }
        }
        if self.cfg != self.saved {
            let at = *self.save_at.get_or_insert_with(Instant::now);
            if at.elapsed() > Duration::from_millis(400) {
                self.cfg.save();
                self.saved = self.cfg.clone();
                self.save_at = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(420));
            }
        }
    }
    /// Picks and scrolls to things that were asked for or have just been made.
    fn point_out(&mut self, i: usize) {
        let t = &mut self.tabs[i];
        if t.want.is_empty() {
            return;
        }
        let same = |a: &Path, b: &Path| a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy());
        let hits: Vec<usize> = t.order.iter().enumerate().filter(|(_, k)| t.want.iter().any(|w| same(w, &t.items[**k].path))).map(|(p, _)| p).collect();
        if let Some(first) = hits.first() {
            t.sel = hits.iter().filter_map(|p| t.entry(*p)).map(|e| e.path.clone()).collect();
            (t.at, t.anchor, t.show_at) = (Some(*first), Some(*first), true);
            t.want.clear();
        }
    }
    fn finished(&mut self, ctx: &Context, o: Outcome) {
        if let Some(u) = o.undo.clone() {
            if o.was_undo {
                self.redos.push(u);
            } else {
                self.undos.push(u);
                if self.undos.len() > 60 {
                    self.undos.remove(0);
                }
            }
        }
        let worked = o.undo.is_some() || !o.made.is_empty() || o.trouble.is_none();
        match &o.trouble {
            Some(t) if t == "Stopped" => self.say("Stopped"),
            Some(t) => self.moan(t.clone()),
            None if !o.said.is_empty() => self.notice = Some(Notice { text: o.said.clone(), at: Instant::now(), undo: o.undo.is_some() && !o.was_undo, bad: false }),
            None => {}
        }
        if worked {
            let moved: Vec<&PathBuf> = match &o.undo {
                Some(ops::Undo::Place(v, _) | ops::Undo::Restore(v)) => v.iter().flat_map(|(a, b)| [a, b]).collect(),
                _ => vec![],
            };
            for p in o.made.iter().chain(moved) {
                p.ancestors().take(3).for_each(|d| self.pics.forget_peek(d));
            }
            let here = self.t().place.dir().cloned();
            let made: Vec<PathBuf> = o.made.iter().filter(|p| p.parent() == here.as_deref()).cloned().collect();
            if !made.is_empty() {
                self.tm().want = made;
            }
            // a folder on a network may not say that it changed
            for i in 0..self.tabs.len() {
                if matches!(self.tabs[i].place, Place::Dir(_) | Place::Bin) {
                    self.load(ctx, i, false);
                }
            }
            for t in &mut self.tabs {
                if matches!(t.place, Place::Find { .. } | Place::Shelf(_)) {
                    Arc::make_mut(&mut t.items).retain(|e| std::fs::symlink_metadata(&e.path).is_ok());
                    t.stale = true;
                }
            }
            if self.lib_at.elapsed() > Duration::from_secs(5) {
                self.scan_library(ctx);
            }
        }
    }
    /// New downloads put themselves away, once they have been left alone for five minutes.
    fn tidy_time(&mut self, ctx: &Context) {
        if !self.cfg.auto_tidy || !self.running.is_empty() || self.covered() {
            return;
        }
        if let Some(s) = self.spots.iter().find(|s| s.name == "Downloads") {
            let mut t = crate::tidy::Tidy::plan(&s.path, self.cfg.tidy_names, self.cfg.tidy_since);
            t.settled(300);
            if let Some(j) = t.job() {
                self.run(ctx, j, false);
            }
        }
    }
    pub fn measure(&mut self, ctx: &Context, paths: Vec<PathBuf>) -> Option<(u64, usize, usize)> {
        if let Some(m) = self.measured.as_ref().filter(|m| m.1 == paths) {
            return m.2;
        }
        if let Some(m) = &self.measured {
            m.3.store(true, Relaxed);
        }
        let (id, stop) = (turn(), Stop::default());
        self.measured = Some((id, paths.clone(), None, stop.clone()));
        let (told, c) = (self.told.clone(), ctx.clone());
        std::thread::spawn(move || {
            let m = walk::measure(paths, stop.clone());
            if !stop.load(Relaxed) {
                let _ = told.send(News::Measured(id, m));
                c.request_repaint();
            }
        });
        None
    }

    // ------------------------------------------------ the window itself

    /// Back from waiting in the background.
    fn wake(&mut self, ctx: &Context) {
        if !self.awake {
            self.awake = true;
            if !crate::testing() {
                system::centre(self.hwnd, self.cfg.size);
            }
            if self.cfg.max {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
            }
            self.scan_library(ctx);
        }
        if !crate::testing() {
            self.veiled = 2;
            system::to_front(self.hwnd);
            // the window library must hear about it too, or it will not hide the window later
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        }
        self.energy = 1.0;
        ctx.request_repaint();
    }
    /// Closing only hides the window, so the next folder opens at once. "Quit" in settings really ends it.
    fn sleep(&mut self, ctx: &Context) {
        self.awake = false;
        self.tabs.iter().for_each(|t| t.stop.store(true, Relaxed));
        self.space.stop.store(true, Relaxed);
        self.space = Space::default();
        self.tabs = vec![Tab::new(Place::Home)];
        self.tab = 0;
        (self.menu, self.look, self.rename, self.path_edit) = (None, None, None, None);
        self.sheet = Sheet::None;
        self.pics.clear();
        self.watch();
        self.cfg.save();
        self.saved = self.cfg.clone();
        if let Some(p) = self.pick.take() {
            p.ask.answer(&[]);
        }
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
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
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

    fn keys(&mut self, ctx: &Context) {
        let typing = ctx.text_edit_focused();
        let (esc, enter) = ctx.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::Enter)));
        if esc {
            if self.menu.take().is_some() || self.rename.take().is_some() || self.path_edit.take().is_some() || self.look.take().is_some() {
            } else if !matches!(self.sheet, Sheet::None) {
                self.sheet = Sheet::None;
            } else if self.drag.take().is_some() {
            } else if matches!(self.t().place, Place::Find { .. }) {
                self.back(ctx, false);
            } else if !self.t().find.is_empty() {
                self.tm().find.clear();
                self.arrange(self.tab);
            } else {
                self.tm().sel.clear();
            }
            ctx.memory_mut(|m| m.stop_text_input());
            return;
        }
        let hit = |c: bool, s: bool, al: bool, k: Key| ctx.input(|i| i.modifiers.command == c && i.modifiers.shift == s && i.modifiers.alt == al && i.key_pressed(k));
        let mouse = ctx.input(|i| (i.pointer.button_pressed(PointerButton::Extra1), i.pointer.button_pressed(PointerButton::Extra2)));
        if hit(true, false, false, Key::T) || hit(true, false, false, Key::N) {
            return self.new_tab(ctx, Place::Home);
        }
        if hit(true, false, false, Key::W) {
            return self.close_tab(ctx, self.tab);
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Tab)) {
            let n = self.tabs.len();
            self.tab = if ctx.input(|i| i.modifiers.shift) { (self.tab + n - 1) % n } else { (self.tab + 1) % n };
            self.rename = None;
            return;
        }
        if hit(true, false, false, Key::F) {
            self.focus_search = true;
            return;
        }
        if hit(true, false, false, Key::L) || hit(false, false, true, Key::D) {
            self.path_edit = Some(self.t().place.dir().map(|p| p.display().to_string()).unwrap_or_default());
            return;
        }
        if typing || self.menu.is_some() || !matches!(self.sheet, Sheet::None) {
            return;
        }
        if hit(false, false, true, Key::ArrowLeft) || mouse.0 {
            return self.back(ctx, false);
        }
        if hit(false, false, true, Key::ArrowRight) || mouse.1 {
            return self.back(ctx, true);
        }
        if hit(false, false, true, Key::ArrowUp) || hit(false, false, false, Key::Backspace) {
            return self.up(ctx);
        }
        for (c, s, al, k, act) in [
            (true, false, false, Key::Z, Act::Undo),
            (true, false, false, Key::Y, Act::Redo),
            (true, true, false, Key::Z, Act::Redo),
            (true, false, false, Key::V, Act::Paste),
            (true, true, false, Key::N, Act::NewFolder),
            (false, false, false, Key::F5, Act::Refresh),
            (true, false, false, Key::R, Act::Refresh),
            (true, false, false, Key::H, Act::Hidden),
            (false, false, true, Key::P, Act::Info),
            (true, false, false, Key::A, Act::SelectAll),
            (true, false, false, Key::C, Act::Copy),
            (true, false, false, Key::X, Act::Cut),
            (true, false, false, Key::D, Act::Duplicate),
            (true, true, false, Key::C, Act::CopyPath),
            (false, false, false, Key::F2, Act::Rename),
            (false, false, false, Key::Delete, Act::Recycle),
            (false, true, false, Key::Delete, Act::Erase),
            (false, false, true, Key::Enter, Act::Properties),
            (true, false, false, Key::Enter, Act::OpenTab),
            (true, false, false, Key::Num1, Act::Layout(Layout::Auto)),
            (true, false, false, Key::Num2, Act::Layout(Layout::Grid)),
            (true, false, false, Key::Num3, Act::Layout(Layout::List)),
            (true, false, false, Key::Num4, Act::Layout(Layout::Gallery)),
        ] {
            if hit(c, s, al, k) && (self.t().place.lists() || matches!(act, Act::Undo | Act::Redo | Act::Refresh | Act::Info)) {
                return self.perform(ctx, act);
            }
        }
        if hit(true, false, false, Key::Comma) {
            return self.go(ctx, Place::Settings);
        }
        if !self.t().place.lists() {
            if let Some(s) = typed(ctx) {
                self.search_text(ctx, s);
                self.focus_search = true;
            }
            return;
        }
        if hit(false, false, false, Key::Space) {
            if self.look.take().is_none() {
                self.perform(ctx, Act::Look);
            }
            return;
        }
        if enter && ctx.input(|i| i.modifiers.is_none()) {
            return self.perform(ctx, Act::Open);
        }
        crate::browse::arrows(self, ctx);
        // just start typing to narrow a folder down
        if self.look.is_none() && let Some(s) = typed(ctx) {
            self.tm().find = s;
            self.arrange(self.tab);
            self.focus_search = true;
        }
    }
    /// What the search box does: narrows a folder as you type, looks everywhere from the other pages.
    pub fn search_text(&mut self, ctx: &Context, s: String) {
        match self.t().place.clone() {
            Place::Find { root, .. } if s.trim().is_empty() => {
                let _ = root;
                self.back(ctx, false);
            }
            Place::Find { root, .. } => {
                self.go(ctx, Place::Find { words: s.clone(), root });
                self.tm().find = s;
            }
            Place::Home | Place::Space(_) | Place::Settings => {
                if !s.trim().is_empty() {
                    self.go(ctx, Place::Find { words: s.clone(), root: None });
                    self.tm().find = s;
                }
            }
            _ => {
                self.tm().find = s;
                self.arrange(self.tab);
            }
        }
    }

    // ------------------------------------------------ drag and drop

    /// Marks `r` as somewhere the dragged files could go. Returns how lit up it should be.
    pub fn target(&mut self, ui: &Ui, r: Rect, to: &Path) -> f32 {
        let live = self.drag.is_some() || !self.arrive.is_empty() || ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
        let ok = live && self.hand.is_some_and(|h| r.contains(h) && ui.clip_rect().contains(h)) && self.drag.as_ref().is_none_or(|d| !d.items.iter().any(|e| to.starts_with(&e.path)));
        if ok {
            self.drop_to = Some(to.to_path_buf());
        }
        crate::glass::spring(ui.ctx(), Id::unique(("target", to, r.min.x as i32)), ok as u8 as f32, 500.0, 26.0).clamp(0.0, 1.2)
    }
    fn dragging(&mut self, ui: &Ui) {
        let ctx = ui.ctx().clone();
        let copy_key = ctx.input(|i| i.modifiers.command);
        let volume = |p: &Path| p.components().next().map(|c| c.as_os_str().to_ascii_lowercase());
        if !self.arrive.is_empty() {
            // dropped here by another program, or by us after a trip outside
            let v = std::mem::take(&mut self.arrive);
            if let Some(to) = self.drop_to.take().or(self.t().place.dir().cloned()) {
                let copy = copy_key || v.first().and_then(|p| volume(p)) != volume(&to);
                self.transfer(&ctx, v, to, copy);
            } else {
                self.say("Drop files on a folder");
            }
        }
        let over = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if over {
            ctx.request_repaint();
        }
        let Some(d) = &self.drag else { return };
        let down = ctx.input(|i| i.pointer.primary_down());
        let Some(at) = self.hand else { return };
        if !down {
            let paths: Vec<PathBuf> = d.items.iter().map(|e| e.path.clone()).collect();
            self.drag = None;
            if let Some(to) = self.drop_to.take() {
                let copy = copy_key || paths.first().and_then(|p| volume(p)) != volume(&to);
                self.transfer(&ctx, paths, to, copy);
            }
            return;
        }
        if (!crate::testing() || std::env::var_os("STOW_POINTER").is_some()) && !ctx.content_rect().shrink(2.0).contains(at) && self.t().place != Place::Bin {
            // out of the window: from here on it is a Windows drag, into any program
            let paths: Vec<PathBuf> = d.items.iter().map(|e| e.path.clone()).collect();
            self.drag = None;
            ops::drag_out(self.hwnd, &paths);
            self.release = true;
            ctx.request_repaint();
            return;
        }
        let items: Vec<Entry> = d.items.iter().take(3).cloned().collect();
        let n = d.items.len();
        let verb = self.drop_to.as_ref().map(|t| {
            let copy = copy_key || d.items.first().and_then(|e| volume(&e.path)) != volume(t);
            format!("{} to {}", if copy { "Copy" } else { "Move" }, Place::Dir(t.clone()).title())
        });
        crate::browse::ghost(self, ui, at, &items, n, verb);
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        ctx.request_repaint();
    }
}
fn typed(ctx: &Context) -> Option<String> {
    ctx.input_mut(|i| {
        if i.modifiers.command || i.modifiers.alt {
            return None;
        }
        let s: String = i.events.iter().filter_map(|e| if let Event::Text(t) = e { Some(t.as_str()) } else { None }).collect();
        if s.trim().is_empty() {
            return None;
        }
        // the search field gets the cursor this same frame and must not hear it twice
        i.events.retain(|e| !matches!(e, Event::Text(_)));
        Some(s)
    })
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

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut egui::RawInput) {
        if let Some(d) = &mut self.dev {
            d.feed(raw);
        }
        if std::mem::take(&mut self.release) {
            // Windows kept the button's release to itself
            let pos = ctx.pointer_latest_pos().unwrap_or_default();
            raw.events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: ctx.input(|i| i.modifiers) });
        }
        // Copy, cut and paste mean files here, unless somebody is typing
        if ctx.text_edit_focused() {
            let mut out = vec![];
            for e in std::mem::take(&mut raw.events) {
                match e {
                    Event::Key { key: Key::C, pressed: true, modifiers, .. } if modifiers.command && !modifiers.shift => out.push(Event::Copy),
                    Event::Key { key: Key::X, pressed: true, modifiers, .. } if modifiers.command => out.push(Event::Cut),
                    Event::Key { key: Key::V, pressed: true, modifiers, .. } if modifiers.command => out.extend(ops::clip_text().map(|t| Event::Paste(t.replace(['\r', '\n'], " ").trim().to_string()))),
                    e => out.push(e),
                }
            }
            raw.events = out;
        }
    }
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        let c = self.theme().room.c1;
        [c[0], c[1], c[2], 1.0]
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(p) = self.pick.take() {
            p.ask.answer(&[]);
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
        self.background(&ctx);
        if self.veiled > 0 {
            self.veiled -= 1;
            if self.veiled == 0 {
                system::cloak(self.hwnd, false);
            }
            ctx.request_repaint();
        }
        self.running.retain(|p| Arc::strong_count(p) > 1);
        let zoom = self.cfg.back.size.clamp(0.8, 1.5);
        ctx.set_zoom_factor(zoom);
        system::ZOOM.store((zoom * 1000.0) as u32, std::sync::atomic::Ordering::Relaxed);
        if !self.awake && self.dev.is_none() {
            return;
        }
        let (tab, tap, moved, dt, focused, scale) = ctx.input(|i| (i.key_pressed(Key::Tab), i.pointer.any_pressed(), !i.raw.events.is_empty(), i.stable_dt, i.focused, i.pixels_per_point()));
        // focus rings are for people using the keyboard
        if tab || tap {
            ctx.data_mut(|d| d.insert_temp(Id::unique("keys"), tab));
        }
        // the ribbon drifts while you are doing something and comes to rest when you stop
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
        if !self.cfg.max && !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            let s = ctx.content_rect().size();
            if s.x > 500.0 && (s.x - self.cfg.size[0]).abs() + (s.y - self.cfg.size[1]).abs() > 1.0 {
                self.cfg.size = [s.x, s.y];
            }
        }
        self.hand = ctx.pointer_latest_pos();
        let (over, dropped) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>()));
        if (over || !dropped.is_empty()) && let Some((x, y, _)) = system::mouse_in(self.hwnd) {
            self.hand = Some(pos2(x / scale, y / scale));
        }
        self.arrive = dropped;
        self.drop_to = None;
        self.pics.tick(&ctx);
        self.keys(&ctx);

        let full = ctx.content_rect();
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(full).id_salt("root"));
        ui.set_clip_rect(full);
        let ui = &mut ui;
        if self.cfg.welcomed || self.pick.is_some() || self.dev.is_some() && std::env::var_os("STOW_WELCOME").is_none() {
            crate::chrome::show(self, ui);
        } else {
            crate::chrome::first(self, ui);
        }
        self.dragging(ui);
        self.resize_edges(ui);
        if let Some(f) = self.dev.as_ref().and_then(|d| d.film.clone()) {
            self.fx.record(ui.painter(), full, f);
        }
        if let Some(d) = &mut self.dev {
            d.tick(&ctx);
        }
    }
}

/// Ink for writing straight on the room.
pub fn room_ink(a: &App) -> Ink {
    Ink(if a.dark() { 0.0 } else { 1.0 }, 1.0)
}
