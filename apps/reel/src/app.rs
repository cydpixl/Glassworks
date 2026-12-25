//! The window: owns the player, the library and whatever page is showing.
use crate::db::{Db, Item, Settings, now};
use crate::glass::{Drop, Fx, Glass, Ink, lerp_rect, spring};
use crate::player::Player;
use crate::stage::Stage;
use crate::system::Message;
use crate::ui::*;
use eframe::egui::{self, Align2, Color32, Context, Id, Key, Pos2, Rect, Sense, Ui, Vec2, ViewportCommand, pos2, vec2};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Debug)]
pub enum Page {
    Home,
    Movies,
    Shows,
    Music,
    Clips,
    Show(String),
    Album(String, String),
    Artist(String),
    Detail(i64),
    Settings,
}
#[derive(Clone)]
pub enum Sheet {
    None,
    Menu(Pos2, i64),
    Add,
    Url(String),
    Edit(Box<Item>),
}
pub enum Job {
    /// a file, and when it arrived if a folder scan found it
    Path(PathBuf, Option<i64>),
    /// ask the internet about a file that has been read
    Look(Box<Item>),
    /// look the edited item up again
    Again(Box<Item>),
    /// fetch better pictures
    Art(Box<Item>),
}
pub enum News {
    /// a scan found this many files
    Found(usize),
    /// something changed that is not worth a word
    Quiet,
    Added(String),
    Failed(String),
    Updated(String),
    /// where a missing file is now, if it is anywhere
    Moved(String, Option<String>),
}
pub struct Notice {
    pub text: String,
    pub at: Instant,
    pub undo: Option<Box<Item>>,
}

/// Everything about captions for what is playing now.
#[derive(Default)]
pub struct Cc {
    pub finder: Option<crate::captions::Finder>,
    pub note: String,
    pub lyrics: Vec<crate::captions::Cue>,
    pub lyrics_on: bool,
    /// nothing exists for this one, and the listening part could be fetched
    pub ask: bool,
    pub match_id: String,
    file: String,
    label: String,
    /// newer words are waiting for the engine to finish taking the file in
    reload: bool,
    skip: Vec<String>,
    due: bool,
    /// started by itself, so failures stay quiet
    quiet: bool,
}

pub struct App {
    pub cc: Cc,
    /// what the viewer last chose with the button, kept while the queue plays on
    cc_choice: Option<bool>,
    pub gl: Arc<eframe::glow::Context>,
    pub fx: Fx,
    pub hwnd: isize,
    pub db: Db,
    pub cfg: Settings,
    pub items: Arc<Vec<Item>>,
    pub pics: Pictures,
    pub player: Player,
    pub stage: Stage,
    /// the player is on screen (rather than the library)
    pub watching: bool,
    pub page: Page,
    pub back: Vec<Page>,
    pub sheet: Sheet,
    pub search: String,
    pub searching: bool,
    pub clip_filter: String,
    pub notice: Option<Notice>,
    jobs: Sender<Job>,
    news: Receiver<News>,
    told: Sender<News>,
    /// the shelves are out of date
    stale: bool,
    loaded_at: Instant,
    pub todo: usize,
    pub total: usize,
    inbox: Receiver<Message>,
    picked: Receiver<(Pick, Vec<PathBuf>)>,
    pick_tx: Sender<(Pick, Vec<PathBuf>)>,
    keys: Receiver<MediaControlEvent>,
    os: Sender<Os>,
    version: i64,
    checked: Instant,
    saved: Instant,
    last_open: Instant,
    told_os: (String, bool, i64, bool),
    pub fullscreen: bool,
    pub mini: Option<Vec2>,
    pub pinned: bool,
    awake: bool,
    pub registered: bool,
    epoch: Instant,
    pub room_time: f64,
    pub stir: crate::look::Stir,
    energy: f32,
    pub logo: Option<egui::TextureHandle>,
    /// a file that was not where it should be, while it is being looked for
    seeking: Option<String>,
    pub dev: Option<crate::dev::Dev>,
    _only: Option<crate::system::Only>,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Pick {
    Play,
    Library,
    Watch,
    Subs,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, open: Vec<String>, page: String, only: Option<crate::system::Only>) -> Result<Self, String> {
        let ctx = &cc.egui_ctx;
        let gl = cc.gl.clone().ok_or("OpenGL is not available")?;
        crate::mark("window and OpenGL");
        setup_fonts(ctx);
        crate::mark("fonts");
        ctx.options_mut(|o| {
            o.zoom_with_keyboard = false;
            o.reduce_texture_memory = true;
        });
        let db = Db::open().map_err(|e| format!("The library could not be opened: {e}"))?;
        let cfg = db.settings();
        style(ctx, &cfg);
        crate::glass::set_liquid(cfg.glass);
        let hwnd = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => 0,
        };
        crate::system::round_corners(hwnd, theme(&cfg.theme).room.dark > 0.5);
        crate::system::own_corner(hwnd);
        let loader = cc.get_proc_address.clone().ok_or("No OpenGL loader")?;
        crate::mark("library");
        let player = Player::new(ctx, &|n| loader(n), &cfg)?;
        crate::mark("engine");
        let (tx, inbox) = channel();
        let c = ctx.clone();
        crate::system::listen(tx, move || c.request_repaint());
        crate::import::mend(&db);
        let (jobs, told, news) = crate::import::workers(ctx.clone());
        let (pick_tx, picked) = channel();
        let (os, keys) = media_keys(ctx.clone(), hwnd);
        watch_for_hangs(hwnd);
        crate::mark("media keys");
        let fx = Fx::new(&gl);
        crate::mark("shaders");
        let mut app = App {
            cc: Cc::default(),
            cc_choice: None,
            fx,
            gl,
            hwnd,
            items: Arc::new(db.all()),
            version: db.version(),
            db,
            pics: Pictures::new(ctx),
            player,
            stage: Stage::default(),
            watching: false,
            page: Page::Home,
            back: vec![],
            sheet: Sheet::None,
            search: String::new(),
            searching: false,
            clip_filter: String::new(),
            notice: None,
            jobs,
            news,
            told,
            stale: false,
            loaded_at: Instant::now(),
            todo: 0,
            total: 0,
            inbox,
            picked,
            pick_tx,
            keys,
            os,
            checked: Instant::now(),
            saved: Instant::now(),
            last_open: Instant::now() - Duration::from_secs(60),
            told_os: Default::default(),
            fullscreen: false,
            mini: None,
            pinned: false,
            awake: false,
            registered: crate::system::is_registered(),
            epoch: Instant::now(),
            room_time: 40.0,
            stir: Default::default(),
            energy: 1.0,
            logo: None,
            seeking: None,
            dev: crate::dev::Dev::from_env(),
            cfg,
            _only: only,
        };
        app.reload();
        app.receive(ctx, Message { open, page });
        // pick up anything added to library folders while Reel was closed
        if !app.cfg.welcomed {
            // the first time, everything already on this PC finds its shelf by itself
            app.cfg.welcomed = true;
            for d in crate::import::home_folders() {
                if !app.cfg.folders.iter().any(|f| f.eq_ignore_ascii_case(&d)) {
                    app.cfg.folders.push(d);
                }
            }
            app.save_cfg();
        }
        let dirs = app.cfg.folders.iter().map(PathBuf::from).collect();
        app.scan(dirs);
        for i in app.items.iter().filter(|i| (i.kind == "episode" || i.kind == "song" && i.poster.is_empty() && !i.artist.is_empty()) && app.cfg.online && app.db.kv(&format!("art2:{}", i.id)).is_none()) {
            let _ = app.jobs.send(Job::Art(Box::new(i.clone())));
        }
        Ok(app)
    }

    pub fn theme(&self) -> Theme {
        self.cfg.back.dress(theme(&self.cfg.theme))
    }
    pub fn dark(&self) -> bool {
        self.theme().room.dark > 0.5
    }
    pub fn wear(&mut self, ctx: &Context, name: &str) {
        self.cfg.theme = name.into();
        style(ctx, &self.cfg);
        crate::system::round_corners(self.hwnd, self.dark());
    }
    pub fn save_cfg(&mut self) {
        crate::glass::set_liquid(self.cfg.glass);
        self.db.save_settings(&self.cfg);
    }
    pub fn say(&mut self, t: impl Into<String>) {
        self.notice = Some(Notice { text: t.into(), at: Instant::now(), undo: None });
    }
    pub fn go(&mut self, p: Page) {
        if self.page != p {
            self.back.push(std::mem::replace(&mut self.page, p));
            if self.back.len() > 30 {
                self.back.remove(0);
            }
        }
        self.search.clear();
        self.searching = false;
    }
    pub fn reload(&mut self) {
        let mut all = self.db.all();
        // one song's cover does for the whole album
        let covers: std::collections::HashMap<String, String> = all.iter().filter(|i| i.kind == "song" && !i.poster.is_empty()).map(|i| (i.album_key(), i.poster.clone())).collect();
        for i in all.iter_mut().filter(|i| i.kind == "song" && i.art().is_empty() && !i.album.is_empty()) {
            if let Some(c) = covers.get(&i.album_key()) {
                i.poster.clone_from(c);
            }
        }
        self.items = Arc::new(all);
    }
    pub fn item(&self, id: i64) -> Option<Item> {
        self.items.iter().find(|i| i.id == id).cloned()
    }
    pub fn playing_item(&self) -> Option<&Item> {
        self.items.iter().find(|i| i.path.eq_ignore_ascii_case(&self.player.path))
    }

    // ------------------------------------------------ opening and playing

    fn receive(&mut self, ctx: &Context, m: Message) {
        if m.page == "settings" {
            self.watching = false;
            self.go(Page::Settings);
        } else if let Some(id) = m.page.strip_prefix("item:").and_then(|i| i.parse().ok()) {
            self.watching = false;
            self.reload();
            self.go(Page::Detail(id));
        }
        if !m.open.is_empty() {
            // Explorer starts one copy per selected file; gather those into one queue
            if self.last_open.elapsed() < Duration::from_millis(1500) && self.player.active {
                if !self.player.explicit_queue {
                    self.player.queue = vec![self.player.path.clone()];
                    self.player.at = 0;
                    self.player.explicit_queue = true;
                }
                self.player.queue.extend(m.open);
            } else {
                self.play(ctx, &m.open);
            }
            self.last_open = Instant::now();
        }
    }
    pub fn play(&mut self, ctx: &Context, what: &[String]) {
        self.keep_place(false);
        self.cc_choice = None;
        if self.player.open(what) {
            self.start(ctx);
        } else {
            self.say("There was nothing playable in there");
        }
    }
    pub fn play_list(&mut self, ctx: &Context, list: Vec<String>, at: usize) {
        self.keep_place(false);
        self.cc_choice = None;
        self.player.queue = list;
        self.player.at = at;
        self.player.explicit_queue = true;
        self.start(ctx);
    }
    pub fn play_item(&mut self, ctx: &Context, i: &Item) {
        // an episode brings the rest of its show
        if i.kind == "episode" {
            let mut eps: Vec<&Item> = self.items.iter().filter(|e| e.kind == "episode" && e.show == i.show).collect();
            eps.sort_by_key(|e| (e.season, e.episode));
            let at = eps.iter().position(|e| e.id == i.id).unwrap_or(0);
            let list = eps.iter().map(|e| e.path.clone()).collect();
            self.play_list(ctx, list, at);
        } else {
            self.play_list(ctx, vec![i.path.clone()], 0);
        }
    }
    pub fn start(&mut self, ctx: &Context) {
        let Some(p) = self.player.queue.get(self.player.at).cloned() else { return };
        self.seeking = None;
        if !p.contains("://") && !Path::new(&p).exists() {
            return self.seek_out(ctx, &p);
        }
        let (pos, dur) = match self.db.by_path(&p) {
            Some(i) if !i.finished => (i.position, i.duration),
            Some(_) => (0.0, 0.0),
            None => self.db.kv(&format!("pos:{p}")).and_then(|v| v.split_once('/').map(|(a, b)| (a.parse().unwrap_or(0.0), b.parse().unwrap_or(0.0)))).unwrap_or((0.0, 0.0)),
        };
        // short things always start at the start
        let from = if self.cfg.resume && dur > 180.0 && pos > 8.0 && pos < dur * 0.96 { pos } else { 0.0 };
        self.cc = Cc { due: true, ..Default::default() };
        self.player.start(from);
        if from > 0.0 {
            self.stage.flash(ic::CLOCK_COUNTER_CLOCKWISE, &format!("Resumed at {}", clock(from)));
        }
        self.watching = true;
        self.stage.wake(ctx);
        self.sheet = Sheet::None;
        self.saved = Instant::now();
        ctx.send_viewport_cmd(ViewportCommand::Title(format!("{} | Reel", self.now_title().0)));
    }
    /// It is not where it was: look for it, and play it when it turns up.
    fn seek_out(&mut self, ctx: &Context, p: &str) {
        self.player.stop();
        self.watching = false;
        self.seeking = Some(p.into());
        let i = self.db.by_path(p).unwrap_or_else(|| Item { path: p.into(), title: crate::player::name_of(p), ..Default::default() });
        self.say(format!("Finding {}", i.title));
        crate::import::seek(ctx.clone(), i, self.told.clone());
    }
    fn moved(&mut self, ctx: &Context, old: String, new: Option<String>) {
        let wanted = self.seeking.as_deref() == Some(&old);
        let Some(new) = new else {
            if wanted {
                self.seeking = None;
                self.say(format!("{} is not on this PC any more", crate::player::name_of(&old)));
            }
            return;
        };
        if let Some(i) = self.db.by_path(&old) {
            self.db.rehome(i.id, &new);
            self.reload();
        }
        self.player.queue.iter_mut().filter(|q| **q == old).for_each(|q| q.clone_from(&new));
        if wanted {
            self.notice = None;
            self.start(ctx);
        }
    }
    pub fn step(&mut self, ctx: &Context, d: i32) {
        // "previous" first goes back to the start, as everywhere else
        if d < 0 && self.player.pos > 4.0 || d < 0 && self.player.at == 0 {
            self.player.seek(0.0, true);
            return;
        }
        self.keep_place(false);
        if d < 0 {
            self.player.at -= 1;
            self.start(ctx);
        } else if let Some(i) = self.player.next_index(&self.cfg, true) {
            self.player.at = i;
            self.start(ctx);
        }
    }
    pub fn close_media(&mut self, ctx: &Context) {
        self.keep_place(false);
        self.player.stop();
        self.watching = false;
        self.leave_mini(ctx);
        ctx.send_viewport_cmd(ViewportCommand::Title("Reel".into()));
        self.reload();
    }
    /// Remember how far in we are.
    pub fn keep_place(&mut self, ended: bool) {
        let p = &self.player;
        if !p.active || !p.loaded || p.dur <= 0.0 {
            return;
        }
        let done = ended || p.pos > p.dur * 0.96;
        // short clips and songs always start at the beginning; films, shows and long audio carry on
        let short = p.dur <= if p.has_video { 180.0 } else { 1200.0 };
        let pos = if done || short { 0.0 } else { p.pos };
        if self.items.iter().any(|i| i.path.eq_ignore_ascii_case(&p.path)) {
            self.db.progress(&p.path, pos, done);
            if let Some(i) = Arc::make_mut(&mut self.items).iter_mut().find(|i| i.path.eq_ignore_ascii_case(&self.player.path)) {
                (i.position, i.finished, i.played_at) = (pos, done, now());
            }
        } else if !short {
            self.db.set_kv(&format!("pos:{}", p.path), &format!("{pos:.1}/{:.1}", p.dur));
        }
    }
    /// Best name for what is playing: library first, then the file's own tags, then its name.
    pub fn now_title(&self) -> (String, String) {
        if let Some(i) = self.playing_item() {
            return match i.kind.as_str() {
                "episode" => (if i.title.is_empty() { i.show.clone() } else { i.title.clone() }, format!("{}  S{:02}E{:02}", i.show, i.season, i.episode)),
                "song" => (i.title.clone(), [&i.artist, &i.album].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("  ")),
                _ => (i.title.clone(), i.subline()),
            };
        }
        let t = |k: &str| self.player.tags.get(k).cloned().unwrap_or_default();
        if !self.player.has_video && !t("title").is_empty() {
            return (t("title"), [t("artist"), t("album")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  "));
        }
        let g = &self.player.guess;
        match g.kind.as_str() {
            "song" if !g.artist.is_empty() => (g.title.clone(), g.artist.clone()),
            "episode" => (g.show.clone(), format!("S{:02}E{:02} {}", g.season, g.episode, g.title.trim_matches(|c: char| !c.is_alphanumeric())).trim().into()),
            "clip" => (g.title.clone(), g.subline()),
            _ => {
                // release names become titles; everything else keeps the name it was given
                let (t, y, tagged) = crate::identify::clean(&self.player.title);
                if tagged && !t.is_empty() && !self.player.path.contains("://") { (t, if y > 0 { y.to_string() } else { String::new() }) } else { (self.player.title.clone(), String::new()) }
            }
        }
    }

    // ------------------------------------------------ captions

    fn cc_want(&self) -> crate::captions::Want {
        let p = &self.player;
        let item = self.playing_item().cloned().unwrap_or_else(|| if p.path.contains("://") { Item::default() } else { crate::identify::offline(Path::new(&p.path), "", &p.tags, p.dur, p.has_video) });
        crate::captions::Want {
            path: p.path.clone(),
            item,
            video: p.has_video,
            dur: p.dur,
            pos: p.pos,
            fps: p.mpv.num("container-fps").unwrap_or(0.0),
            aid: p.tracks.iter().find(|t| t.kind == "audio" && t.on).map(|t| t.id.to_string()).unwrap_or_default(),
            lang: if self.cfg.sub_lang.is_empty() { "en".into() } else { self.cfg.sub_lang.clone() },
            online: self.cfg.cc_online,
            listen: self.cfg.cc_listen,
            skip: self.cc.skip.clone(),
        }
    }
    pub fn cc_on(&self) -> bool {
        if self.player.has_video { self.player.tracks.iter().any(|t| t.kind == "sub" && t.on) } else { self.cc.lyrics_on && !self.cc.lyrics.is_empty() }
    }
    /// The captions button: one press finds the best and shows it, the next hides it.
    pub fn cc_button(&mut self, ctx: &Context) {
        if !self.player.loaded {
            return;
        }
        if self.cc_on() {
            self.player.mpv.set("sid", "no");
            self.cc.lyrics_on = false;
            self.cc_choice = Some(false);
            self.like_lyrics(false);
            self.stage.flash(ic::CLOSED_CAPTIONING, if self.player.has_video { "Captions off" } else { "Lyrics off" });
        } else if self.cc.finder.is_some() {
            self.cc.finder = None;
            self.stage.flash(ic::CLOSED_CAPTIONING, "Stopped looking");
        } else {
            self.cc_choice = Some(true);
            self.like_lyrics(true);
            self.cc_show(ctx, false);
        }
    }
    /// Songs remember whether the words are wanted.
    fn like_lyrics(&mut self, on: bool) {
        if !self.player.has_video && self.cfg.lyrics != on {
            self.cfg.lyrics = on;
            self.save_cfg();
        }
    }
    /// The best that is already here, or else go and find it.
    fn cc_show(&mut self, ctx: &Context, quiet: bool) {
        self.cc.quiet = quiet;
        if !self.player.has_video {
            self.cc.lyrics_on = true;
            return if self.cc.lyrics.is_empty() { self.cc_find(ctx) };
        }
        let w = self.cc_want();
        let mine = crate::player::language(&w.lang);
        let subs: Vec<_> = self.player.tracks.iter().filter(|t| t.kind == "sub").cloned().collect();
        let talk = self.player.tracks.iter().find(|t| t.kind == "audio" && t.on).map(|t| t.lang.clone()).unwrap_or_default();
        let score = |t: &crate::player::Track| {
            let n = t.name.to_lowercase();
            let has = |l: &[&str]| l.iter().any(|x| n.contains(x));
            let lang = if t.lang == mine { 100 } else if t.lang.is_empty() && (!t.file.is_empty() || subs.len() == 1 && talk.is_empty()) { 60 } else { return -1 };
            lang - if t.forced || has(&["forced", "sign", "song", "commentary"]) { 50 } else { 0 } - if has(&["sdh", "hearing", "(cc)"]) { 5 } else { 0 }
        };
        if let Some(t) = subs.iter().filter(|t| score(t) > 40).max_by_key(|t| score(t)) {
            self.player.mpv.set("sid", &t.id.to_string());
            if same_file(&t.file, &self.cc.file) {
                self.player.mpv.send(&["sub-reload", &t.id.to_string()]);
            }
            self.cc.note = t.name.clone();
            if !quiet {
                self.stage.flash(ic::CLOSED_CAPTIONING, &t.name);
            }
        } else if let Some((f, label)) = crate::captions::remembered(&w) {
            self.cc_add(&f, &label);
        } else {
            self.cc_find(ctx);
        }
    }
    pub fn cc_find(&mut self, ctx: &Context) {
        self.cc.ask = false;
        self.cc.finder = Some(crate::captions::find(ctx, self.cc_want()));
    }
    /// The panel's own rows: always look, whatever is showing now.
    pub fn cc_search(&mut self, ctx: &Context, another: bool) {
        self.cc.quiet = false;
        self.cc_choice = Some(true);
        self.cc.lyrics_on = true;
        if another {
            let id = std::mem::take(&mut self.cc.match_id);
            self.cc.skip.push(id);
        }
        self.cc_find(ctx);
    }
    pub fn cc_write(&mut self, ctx: &Context) {
        self.cc.quiet = false;
        self.cc.ask = false;
        self.cc_choice = Some(true);
        self.cc.finder = Some(if crate::captions::ear_ready() {
            crate::captions::find(ctx, crate::captions::Want { online: false, listen: true, ..self.cc_want() })
        } else {
            crate::captions::get_ear(ctx, self.player.path.clone())
        });
    }
    fn cc_add(&mut self, f: &Path, label: &str) {
        let f = f.to_string_lossy().into_owned();
        (self.cc.note, self.cc.label) = (label.into(), label.into());
        if self.cc.file == f && let Some(t) = self.player.tracks.iter().find(|t| same_file(&t.file, &f)) {
            self.player.mpv.set("sid", &t.id.to_string());
            self.player.mpv.send(&["sub-reload", &t.id.to_string()]);
        } else if self.cc.file == f {
            self.cc.reload = true;
        } else {
            let lang = if self.cfg.sub_lang.is_empty() { "en" } else { &self.cfg.sub_lang };
            self.player.mpv.send(&["sub-add", &f, "select", label, lang]);
            self.cc.file = f;
        }
        if !self.cc.quiet {
            self.stage.flash(ic::CLOSED_CAPTIONING, label);
        }
    }
    fn captions(&mut self, ctx: &Context) {
        if self.cc.due && self.player.loaded && self.player.dur > 0.0 && !self.player.tracks.is_empty() {
            self.cc.due = false;
            let mine = crate::player::language(if self.cfg.sub_lang.is_empty() { "en" } else { &self.cfg.sub_lang });
            let foreign = self.player.tracks.iter().any(|t| t.kind == "audio" && t.on && !t.lang.is_empty() && t.lang != mine);
            let go = if !self.player.has_video { self.cfg.lyrics } else { self.cc_choice.unwrap_or(self.cfg.cc_auto == 2 || self.cfg.cc_auto == 1 && foreign) };
            if go {
                self.cc_show(ctx, true);
            } else if self.player.tracks.iter().any(|t| t.kind == "sub" && t.on && !t.forced) {
                self.player.mpv.set("sid", "no");
            }
        }
        // a reload makes the engine forget what we called it
        for t in self.player.tracks.iter_mut().filter(|t| same_file(&t.file, &self.cc.file)) {
            t.name.clone_from(&self.cc.label);
        }
        if self.cc.reload && let Some(t) = self.player.tracks.iter().find(|t| same_file(&t.file, &self.cc.file)) {
            self.cc.reload = false;
            self.player.mpv.send(&["sub-reload", &t.id.to_string()]);
        }
        let Some(f) = &self.cc.finder else { return };
        if f.path != self.player.path {
            self.cc.finder = None;
            return;
        }
        use crate::captions::Tell;
        loop {
            let Some(got) = self.cc.finder.as_ref().map(|f| f.rx.try_recv()) else { return };
            match got {
                Ok(Tell::Status(s)) => {
                    // say each new step once; percentages only tick over in the panel
                    let step = |s: &str| s.split(',').next().unwrap_or_default().to_string();
                    if !self.cc.quiet && step(&s) != step(&self.cc.note) {
                        self.stage.flash(ic::CLOSED_CAPTIONING, &step(&s));
                    }
                    self.cc.note = s;
                }
                Ok(Tell::Ready { file, label, id, more }) => {
                    let first = self.cc.file != file.to_string_lossy();
                    let hidden = !first && !self.cc_on();
                    let was = self.cc.quiet;
                    self.cc.quiet |= !first && (more || id.is_empty());
                    if !hidden {
                        self.cc_add(&file, &label);
                    }
                    self.cc.quiet = was;
                    self.cc.match_id = id;
                    if !more {
                        self.cc.finder = None;
                    }
                }
                Ok(Tell::Lyrics(c)) => {
                    self.cc.lyrics = c;
                    self.cc.note = "Lyrics".into();
                    self.cc.finder = None;
                }
                Ok(Tell::EarReady) => {
                    self.cc.finder = None;
                    self.cc_write(ctx);
                }
                Ok(Tell::NeedEar) => {
                    self.cc.finder = None;
                    self.cc.note = "Nothing found".into();
                    if !self.cc.quiet && !self.cc_other() {
                        self.cc.ask = true;
                        self.stage.panel = crate::stage::Panel::Tracks;
                        self.stage.wake(ctx);
                    }
                }
                Ok(Tell::Nothing(s)) => {
                    self.cc.finder = None;
                    if !self.cc.quiet && !self.cc_other() {
                        self.stage.flash(ic::CLOSED_CAPTIONING, &s);
                    }
                    self.cc.note = s;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => {
                    self.cc.finder = None;
                    return;
                }
            }
        }
    }
    /// Captions in some other language are better than none.
    fn cc_other(&mut self) -> bool {
        if !self.cc.skip.is_empty() || self.cc_on() {
            return false;
        }
        let Some(t) = self.player.tracks.iter().find(|t| t.kind == "sub" && !t.forced).cloned() else { return false };
        self.player.mpv.set("sid", &t.id.to_string());
        self.stage.flash(ic::CLOSED_CAPTIONING, &format!("Only in {}", if t.lang.is_empty() { &t.name } else { &t.lang }));
        true
    }

    // ------------------------------------------------ library

    pub fn import(&mut self, p: &Path) {
        let p = std::path::absolute(p).unwrap_or(p.to_path_buf());
        if p.is_dir() {
            return self.scan(vec![p]);
        }
        let s = p.to_string_lossy();
        if !self.items.iter().any(|i| i.path.eq_ignore_ascii_case(&s)) && self.jobs.send(Job::Path(p, None)).is_ok() {
            self.expect(1);
        }
    }
    /// Folders are searched in the background; what they hold appears as it is found.
    pub fn scan(&self, dirs: Vec<PathBuf>) {
        if !dirs.is_empty() && self.dev.as_ref().is_none_or(|_| std::env::var_os("REEL_NOSCAN").is_none()) {
            crate::import::scan(self.pics.ctx.clone(), dirs, self.jobs.clone(), self.told.clone());
        }
    }
    fn expect(&mut self, n: usize) {
        if self.todo == 0 {
            self.total = 0;
        }
        self.todo += n;
        self.total += n;
    }
    pub fn add_folder(&mut self, p: &Path) {
        let s = p.to_string_lossy().into_owned();
        self.db.unignore_under(&s);
        if !self.cfg.folders.contains(&s) {
            self.cfg.folders.push(s);
            self.save_cfg();
        }
        self.import(p);
    }
    pub fn again(&mut self, i: Item) {
        self.expect(1);
        let _ = self.jobs.send(Job::Again(Box::new(i)));
    }
    pub fn remove(&mut self, id: i64) {
        if let Some(i) = self.item(id) {
            self.db.ignore(&i.path);
            self.db.remove(id);
            self.reload();
            if self.page == Page::Detail(id) {
                self.page = self.back.pop().unwrap_or(Page::Home);
            }
            self.notice = Some(Notice { text: format!("Removed {}", i.title), at: Instant::now(), undo: Some(Box::new(i)) });
        }
    }
    pub fn pick(&self, ctx: &Context, what: Pick) {
        let (tx, ctx) = (self.pick_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let ours = crate::system::pick_in_stow(match what {
                Pick::Play => "media",
                Pick::Subs => "file",
                _ => "folder",
            });
            let d = rfd::FileDialog::new();
            let got = match what {
                _ if ours.is_some() => ours.unwrap_or_default(),
                Pick::Play => {
                    let all: Vec<&str> = crate::probe::VIDEO.iter().chain(crate::probe::AUDIO).chain(crate::probe::LISTS).copied().collect();
                    d.set_title("Play").add_filter("Video and music", &all).add_filter("All files", &["*"]).pick_files().unwrap_or_default()
                }
                Pick::Subs => d.set_title("Add subtitles").add_filter("Subtitles", crate::probe::SUBS).pick_files().unwrap_or_default(),
                _ => d.set_title("Choose a folder").pick_folders().unwrap_or_default(),
            };
            let _ = tx.send((what, got));
            ctx.request_repaint();
        });
    }

    // ------------------------------------------------ window

    pub fn set_fullscreen(&mut self, ctx: &Context, on: bool) {
        self.fullscreen = on;
        // a test run must never reach the real screen
        if self.dev.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(on));
        }
        self.stage.wake(ctx);
    }
    pub fn toggle_mini(&mut self, ctx: &Context) {
        if self.mini.is_some() {
            self.leave_mini(ctx);
        } else {
            if self.fullscreen {
                self.set_fullscreen(ctx, false);
            }
            self.maximise(ctx, false);
            self.mini = Some(ctx.content_rect().size());
            let (w, h) = self.player.size;
            let ar = if self.player.has_video && h > 0.0 { (w / h) as f32 } else { 1.78 };
            let w = self.cfg.mini_w.clamp(320.0, 1100.0);
            let room = ctx.input(|i| i.viewport().monitor_size).map(|m| m.y * 0.8).unwrap_or(800.0);
            let size = if ar >= 1.0 { vec2(w, w / ar.min(2.4)) } else { let h = (w * 0.64 / ar).min(room); vec2(h * ar, h) };
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
        }
    }
    pub fn leave_mini(&mut self, ctx: &Context) {
        if let Some(s) = self.mini.take() {
            // it comes back the size it was left
            let now = ctx.content_rect().size();
            let w = if now.x >= now.y { now.x } else { now.x / 0.64 };
            if (w - self.cfg.mini_w).abs() > 4.0 {
                self.cfg.mini_w = w;
                self.save_cfg();
            }
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(s));
            if !self.pinned {
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
            }
        }
    }
    pub fn toggle_pin(&mut self, ctx: &Context) {
        self.pinned = !self.pinned;
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if self.pinned { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
        let s = if self.pinned { "Always on top" } else { "No longer on top" };
        if self.watching {
            self.stage.flash(ic::PUSH_PIN, s);
        } else {
            self.say(s);
        }
    }
    fn maximise(&self, ctx: &Context, on: bool) {
        if self.dev.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(on));
        }
    }
    /// Pin, minimise, maximise, close: in the very corner, where every other program has them.
    pub fn window_buttons(&mut self, ui: &Ui, full: Rect, ink: Ink, key: &str) {
        let ctx = ui.ctx().clone();
        let max = self.fullscreen || ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let a = Rect::from_min_size(pos2(full.max.x - CORNER, full.min.y), vec2(46.0, WIN.y));
        let t = touch(ui, a, ("winpin", key), "Always on top");
        let lit = Rect::from_min_max(pos2(a.min.x, a.min.y - 20.0), a.max - vec2(2.0, 3.0));
        ui.painter().rect_filled(lit, 14.0, ink.a(0.13 * t.hover.clamp(0.0, 1.0)));
        icon(ui.painter(), pos2(a.center().x, a.min.y + 18.0), ic::PUSH_PIN, 15.0 - 1.5 * t.press, ink.full(), self.pinned);
        tooltip(ui, &t.r, if self.pinned { "Always on top is on" } else { "Always on top" });
        if t.r.clicked() {
            self.toggle_pin(&ctx);
        }
        if win_button(ui, full, 0, ic::MINUS, "Minimise", ink, key) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        if win_button(ui, full, 1, if max { ic::COPY_SIMPLE } else { ic::SQUARE }, if max { "Restore" } else { "Maximise" }, ink, key) {
            if self.fullscreen {
                self.set_fullscreen(&ctx, false);
            } else {
                self.maximise(&ctx, !max);
            }
        }
        if win_button(ui, full, 2, ic::X, "Close", ink, key) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
    fn resize_edges(&self, ui: &Ui) {
        use egui::{CursorIcon as C, ResizeDirection as D};
        let ctx = ui.ctx();
        if self.fullscreen || ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let r = ctx.content_rect();
        let (e, k) = (5.0, 14.0);
        // the top right corner belongs to the close button
        let list = [
            (Rect::from_min_max(pos2(r.min.x + k, r.min.y), pos2(r.max.x - CORNER, r.min.y + e)), D::North, C::ResizeVertical),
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
    /// Empty glass between the controls moves the window.
    pub fn drag_strip(&self, ui: &Ui, r: Rect, id: &str) {
        let t = ui.interact(r, Id::unique(id), Sense::click_and_drag());
        if t.drag_started() && !self.fullscreen {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if t.double_clicked() {
            let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
            self.maximise(ui.ctx(), !max);
        }
    }

    // ------------------------------------------------ every frame

    fn background(&mut self, ctx: &Context) {
        while let Ok(m) = self.inbox.try_recv() {
            self.receive(ctx, m);
            crate::system::to_front(self.hwnd);
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        while let Ok((what, got)) = self.picked.try_recv() {
            let s: Vec<String> = got.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            if s.is_empty() {
                continue;
            }
            match what {
                Pick::Play => self.play(ctx, &s),
                Pick::Library => got.iter().for_each(|p| self.add_folder(p)),
                Pick::Watch => {
                    for d in s {
                        if !self.cfg.watch.contains(&d) {
                            self.cfg.watch.push(d);
                        }
                    }
                    self.save_cfg();
                }
                Pick::Subs => s.iter().for_each(|f| self.player.mpv.send(&["sub-add", f, "select"])),
            }
        }
        let mut fresh = false;
        while let Ok(n) = self.news.try_recv() {
            match &n {
                News::Found(k) => self.expect(*k),
                News::Quiet | News::Moved(..) => {}
                _ => self.todo = self.todo.saturating_sub(1),
            }
            fresh = true;
            match n {
                News::Found(_) | News::Quiet => continue,
                News::Moved(old, new) => {
                    self.moved(ctx, old, new);
                    continue;
                }
                News::Failed(f) if self.total == 1 => self.say(format!("Could not read {f}")),
                News::Added(t) if self.total == 1 => self.say(format!("Added {t}")),
                News::Updated(t) => {
                    self.say(t);
                    self.pics.forget("");
                }
                _ => {}
            }
            if self.todo == 0 && self.total > 1 {
                self.say("Your library is up to date");
            }
        }
        // the background helper may have added something
        if self.checked.elapsed() > Duration::from_millis(900) {
            self.checked = Instant::now();
            let v = self.db.version();
            if v != self.version {
                self.version = v;
                self.cfg = self.db.settings();
                fresh = true;
            }
        }
        self.stale |= fresh;
        // during a big import, a few times a second is plenty
        if self.stale && (self.todo < 3 || self.loaded_at.elapsed() > Duration::from_millis(500)) {
            self.stale = false;
            self.loaded_at = Instant::now();
            self.reload();
        } else if self.stale {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            let p = PathBuf::from(f.path());
            let s = p.to_string_lossy().into_owned();
            if crate::probe::SUBS.contains(&crate::probe::ext(&p).as_str()) && self.player.active {
                self.player.mpv.send(&["sub-add", &s, "select"]);
                self.stage.flash(ic::SUBTITLES, "Subtitles added");
            } else if p.is_dir() && !self.watching {
                self.add_folder(&p);
            } else {
                self.receive(ctx, Message { open: vec![s], page: String::new() });
            }
        }
        while let Ok(e) = self.keys.try_recv() {
            use MediaControlEvent as E;
            match e {
                E::Play => drop(self.player.mpv.set("pause", "no")),
                E::Pause | E::Stop => drop(self.player.mpv.set("pause", "yes")),
                E::Toggle => self.player.toggle(),
                E::Next => self.step(ctx, 1),
                E::Previous => self.step(ctx, -1),
                E::Seek(d) => self.player.skip(if d == SeekDirection::Forward { self.cfg.skip } else { -self.cfg.skip }),
                E::SeekBy(d, t) => self.player.skip(if d == SeekDirection::Forward { t.as_secs_f64() } else { -t.as_secs_f64() }),
                E::SetPosition(p) => self.player.seek(p.0.as_secs_f64(), true),
                _ => {}
            }
        }
    }
    fn playback(&mut self, ctx: &Context) {
        let told = self.player.tick();
        self.captions(ctx);
        if told.loaded {
            ctx.send_viewport_cmd(ViewportCommand::Title(format!("{} | Reel", self.now_title().0)));
        }
        if let Some(e) = told.failed {
            let p = self.player.path.clone();
            if crate::import::is_lost(&p) {
                return self.seek_out(ctx, &p);
            }
            let n = crate::player::name_of(&p);
            self.player.stop();
            self.watching = false;
            eprintln!("playback failed: {} {e}", self.player.path);
            self.say(format!("{n} could not be played: {e}"));
        }
        if told.ended {
            self.keep_place(true);
            let flows = self.player.explicit_queue || !self.player.has_video || self.playing_item().is_some_and(|i| i.kind == "episode");
            match self.player.next_index(&self.cfg, false) {
                Some(_) if self.cfg.repeat == 2 => {
                    self.player.seek(0.0, true);
                    self.player.mpv.set("pause", "no");
                }
                Some(i) if self.cfg.autoplay && flows => {
                    self.player.at = i;
                    let was = self.watching;
                    self.start(ctx);
                    self.watching = was;
                }
                _ => self.stage.wake(ctx),
            }
        }
        if self.saved.elapsed() > Duration::from_secs(6) {
            self.saved = Instant::now();
            self.keep_place(false);
        }
        let run = self.player.active && self.player.loaded && !self.player.paused;
        if run != self.awake {
            self.awake = run;
            crate::system::keep_awake(run && self.player.has_video);
        }
        // volume keys on the keyboard, the lock screen and headsets
        let art = self.playing_item().map(|i| i.art().to_string()).filter(|a| !a.is_empty()).map(|a| format!("file://{a}"));
        let mark = (self.player.path.clone(), self.player.paused, (self.player.pos / 5.0) as i64, art.is_some());
        if mark != self.told_os && self.player.loaded {
            let (t, s) = self.now_title();
            if mark.0 != self.told_os.0 || mark.3 != self.told_os.3 {
                let _ = self.os.send(Os::Now(t, s, art, self.player.dur.max(0.0)));
            }
            let _ = self.os.send(Os::At(self.player.paused, self.player.pos.max(0.0)));
            self.told_os = mark;
        } else if !self.player.active && !self.told_os.0.is_empty() {
            self.told_os = Default::default();
            let _ = self.os.send(Os::Stop);
        }
    }
    /// The ribbon room, tinted by the theme. Rests when the window does.
    pub fn room(&mut self, ui: &Ui, tint: Option<crate::glass::Room>, level: f32, show: f32) {
        let ctx = ui.ctx();
        let (mut room, mut scene) = self.cfg.back.scene(&theme(&self.cfg.theme));
        if let Some(t) = tint {
            // the cover's own colours, bright enough to glow
            let lift = |c: [f32; 3]| { let m = c.iter().cloned().fold(0.05, f32::max); c.map(|v| (v / m * 0.85).min(1.0)) };
            (room, scene.glow, scene.glow2, scene.light) = (t, lift(t.c2), lift(t.c0), [1.0; 3]);
        }
        let quiet = !ctx.input(|i| i.focused) && self.dev.is_none();
        let dt = self.epoch.elapsed().as_secs_f32().min(0.05);
        self.epoch = Instant::now();
        // it drifts while you are doing something or music plays, and comes to rest when you stop
        if self.cfg.motion && !quiet {
            if level > 0.01 || ctx.input(|i| !i.raw.events.is_empty()) {
                self.energy = 1.0;
            }
            self.room_time += (dt * self.energy * self.cfg.back.speed * (1.0 + level * 1.5)) as f64;
            self.energy *= (-dt * 1.3).exp();
            if self.energy > 0.02 && self.cfg.back.speed > 0.0 && self.cfg.back.kind != "None" {
                ctx.request_repaint_after(Duration::from_millis(15));
            }
        }
        self.stir.tick(ctx, &self.cfg.back, quiet, &mut scene);
        self.fx.paint_room(ui.painter(), ctx.content_rect(), room, scene, self.room_time, level, spring(ctx, Id::unique("ribbon"), show, 60.0, 15.0) * self.cfg.back.strength);
    }

    fn notices(&mut self, ui: &Ui) {
        let ctx = ui.ctx().clone();
        if self.seeking.is_some() && let Some(n) = &mut self.notice {
            n.at = Instant::now();
        }
        let busy = self.todo > 0 && self.total > 1 && !self.watching;
        let live = self.notice.as_ref().is_some_and(|n| n.at.elapsed() < Duration::from_secs(if n.undo.is_some() { 8 } else { 5 }));
        let k = spring(&ctx, Id::unique("notice"), if live || busy { 1.0 } else { 0.0 }, 260.0, 24.0);
        if k < 0.01 {
            if !live {
                self.notice = None;
            }
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(200));
        let (text_, undo) = match &self.notice {
            Some(n) if live || !busy => (n.text.clone(), n.undo.is_some()),
            _ => (format!("Adding to your library, {} of {}", self.total - self.todo.min(self.total), self.total), false),
        };
        let p = ui.painter();
        let s = ctx.content_rect();
        let w = (width(p, &text_, 14.0, 500) + 44.0 + if undo { 70.0 } else { 0.0 }).min(s.width() - 40.0);
        let lift = if self.watching || self.player.active { 150.0 } else { 34.0 };
        let r = Rect::from_center_size(pos2(s.center().x, s.max.y - lift - 22.0 + (1.0 - k) * 60.0), vec2(w, 44.0));
        let mut g = Glass::sheet(vec![Drop::pill(r)]).alpha(k.clamp(0.0, 1.0));
        g.bevel = 18.0;
        let ink = g.paint(p, &self.fx, "notice");
        line(p, pos2(r.min.x + 22.0, r.center().y), Align2::LEFT_CENTER, &text_, 14.0, 500, ink.full(), w - 40.0 - if undo { 70.0 } else { 0.0 });
        if undo {
            let b = Rect::from_min_max(pos2(r.max.x - 76.0, r.min.y + 6.0), pos2(r.max.x - 7.0, r.max.y - 6.0));
            if row(ui, b, ink, "undo", "Undo", "", true, "")
                && let Some(i) = self.notice.take().and_then(|n| n.undo)
            {
                self.db.unignore_under(&i.path);
                let _ = self.db.put(&i);
                self.reload();
            }
        }
    }
    /// Lets a sheet of glass grow out of `from`.
    pub fn grow(&self, ctx: &Context, id: &str, from: Rect, to: Rect) -> (Rect, f32) {
        let k = spring(ctx, Id::unique(("grow", id)), 1.0, 300.0, 25.0);
        (lerp_rect(from, to, k), ((k - 0.45) / 0.5).clamp(0.0, 1.0))
    }
}

pub fn style(ctx: &Context, cfg: &Settings) {
    let t = theme(&cfg.theme);
    let mut v = if t.room.dark > 0.5 { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.selection.bg_fill = fade(t.accent, 0.35);
    v.selection.stroke.color = t.ink;
    v.override_text_color = Some(t.ink);
    v.text_cursor.stroke.color = t.accent;
    v.handle_shape = egui::style::HandleShape::Circle;
    ctx.set_visuals_of(egui::Theme::Dark, v.clone());
    ctx.set_visuals_of(egui::Theme::Light, v);
    ctx.all_styles_mut(|s| {
        s.interaction.selectable_labels = false;
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.spacing.scroll.bar_width = 7.0;
        s.spacing.scroll.floating_width = 3.0;
    });
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &Context, raw: &mut egui::RawInput) {
        if let Some(d) = &mut self.dev {
            d.feed(raw);
        }
    }
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        if self.watching { [0.0, 0.0, 0.0, 1.0] } else { let c = self.theme().room.c1; [c[0], c[1], c[2], 1.0] }
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::mark("closing");
        self.keep_place(false);
        self.cfg.volume = self.player.volume;
        // the tray may have changed settings since; only write what is ours
        let mut s = self.db.settings();
        s.volume = self.player.volume;
        self.db.save_settings(&s);
        crate::system::keep_awake(false);
    }
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.request_repaint_after(Duration::from_millis(1000));
        let zoom = self.cfg.back.size.clamp(0.8, 1.5);
        ctx.set_zoom_factor(zoom);
        crate::system::ZOOM.store((zoom * 1000.0) as u32, std::sync::atomic::Ordering::Relaxed);
        // focus rings are for people using the keyboard
        let (tab, tap) = ctx.input(|i| (i.key_pressed(Key::Tab), i.pointer.any_pressed()));
        if tab || tap {
            ctx.data_mut(|d| d.insert_temp(Id::unique("keys"), tab));
        }
        if ctx.cumulative_frame_nr() < 3 {
            crate::mark("frame");
        }
        phase("reading the library");
        self.background(&ctx);
        phase("talking to the engine");
        self.playback(&ctx);
        phase("loading pictures");
        self.pics.tick(&ctx);
        phase(if self.watching { "drawing the player" } else { "drawing the library" });
        let full = ctx.content_rect();
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(full).id_salt("root"));
        ui.set_clip_rect(full);
        let ui = &mut ui;
        if self.watching {
            crate::stage::show(self, ui);
        } else if !self.cfg.dressed && (self.dev.is_none() || std::env::var_os("REEL_WELCOME").is_some()) {
            crate::settings::first(self, ui);
        } else {
            crate::library::show(self, ui);
        }
        self.notices(ui);
        self.resize_edges(ui);
        if let Some(f) = self.dev.as_ref().and_then(|d| d.film.clone()) {
            self.fx.record(ui.painter(), full, f);
        }
        if let Some(d) = &mut self.dev {
            d.tick(&ctx);
        }
        phase("painting, or a window command");
    }
}

/// The engine may lean its slashes the other way.
fn same_file(a: &str, b: &str) -> bool {
    !a.is_empty() && a.replace('/', "\\").eq_ignore_ascii_case(&b.replace('/', "\\"))
}
/// What Windows is told, for media keys, the volume flyout and the lock screen.
enum Os {
    Now(String, String, Option<String>, f64),
    At(bool, f64),
    Stop,
}
/// Runs on its own thread: Windows can take its time over a cover picture.
fn media_keys(ctx: Context, hwnd: isize) -> (Sender<Os>, Receiver<MediaControlEvent>) {
    let (tx, rx) = channel::<Os>();
    let (ktx, keys) = channel();
    std::thread::spawn(move || {
        let Ok(mut m) = MediaControls::new(PlatformConfig { display_name: "Reel", dbus_name: "reel", hwnd: Some(hwnd as *mut _) }) else { return };
        let _ = m.attach(move |e| {
            let _ = ktx.send(e);
            ctx.request_repaint();
        });
        while let Ok(o) = rx.recv() {
            let _ = match &o {
                Os::Now(t, s, art, d) => m.set_metadata(MediaMetadata { title: Some(t), artist: Some(s), album: None, cover_url: art.as_deref(), duration: Some(Duration::from_secs_f64(*d)) }),
                Os::At(p, t) => {
                    let progress = Some(MediaPosition(Duration::from_secs_f64(*t)));
                    m.set_playback(if *p { MediaPlayback::Paused { progress } } else { MediaPlayback::Playing { progress } })
                }
                Os::Stop => m.set_playback(MediaPlayback::Stopped),
            };
        }
    });
    (tx, keys)
}
static PHASE: Mutex<&str> = Mutex::new("starting");
fn phase(s: &'static str) {
    *PHASE.lock().unwrap() = s;
}
/// If the window ever stops answering, write down what it was doing, on this PC only.
fn watch_for_hangs(hwnd: isize) {
    std::thread::spawn(move || {
        let mut was = false;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let is = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsHungAppWindow(hwnd as _) } != 0;
            if is && !was {
                use std::io::Write;
                let line = format!("{} stopped answering while {}\n", now(), PHASE.lock().map(|p| *p).unwrap_or("?"));
                let _ = std::fs::OpenOptions::new().create(true).append(true).open(crate::db::data_dir().join("freezes.txt")).and_then(|mut f| f.write_all(line.as_bytes()));
            }
            was = is;
        }
    });
}

/// How far the window buttons reach in from the right: the usual three, and the pin.
pub const CORNER: f32 = WIN.x + 46.0;
/// The piece of glass they sit on.
pub fn corner_drop(full: Rect) -> Drop {
    Drop::new(Rect::from_min_max(pos2(full.max.x - CORNER - 4.0, full.min.y - 60.0), pos2(full.max.x + 60.0, full.min.y + WIN.y)), 20.0)
}
pub fn page_ink(app: &App) -> Color32 {
    app.theme().ink
}
