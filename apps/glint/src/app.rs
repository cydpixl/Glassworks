//! The window: what it remembers between frames, and its comings and goings.
use crate::engine::{Do, LOOKS, TILE};
use crate::glass::Fx;
use crate::hub::{self, Hub, Shares};
use crate::system::{self, Cfg, Knock, Message};
use crate::ui::*;
use eframe::egui::{self, Color32, Context, Id, Key, Pos2, Rect, Sense, Ui, Vec2, ViewportCommand, pos2};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Panel {
    Looks,
    Frame,
    Back,
    Camera,
    Scenes,
}
pub const PANELS: [(Panel, &str, &str); 5] = [(Panel::Looks, "Looks", ic::SPARKLE), (Panel::Frame, "Frame", ic::CROP), (Panel::Back, "Background", ic::USER_FOCUS), (Panel::Camera, "Camera", ic::DEVICE_MOBILE_CAMERA), (Panel::Scenes, "Scenes", ic::STACK)];

/// What came from a question to Windows that had to wait for an answer.
pub enum Picked {
    Back(String),
    Over(String),
    Folder(String),
    Installed(Result<(), String>),
}
pub struct App {
    pub fx: Fx,
    pub hub: Shares,
    pub hwnd: isize,
    pub theme: Theme,
    pub panel: Option<Panel>,
    pub settings: bool,
    pub pic: Option<(egui::TextureHandle, [usize; 2])>,
    pub looks: Option<egui::TextureHandle>,
    pub walls: Option<Vec<egui::TextureHandle>>,
    pub thumbs: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    pub qr: Option<(String, Vec<Rect>, usize)>,
    pub naming: Option<(String, String)>,
    /// the shortcut that waits for its keys
    pub keying: Option<&'static str>,
    pub scene_open: Option<usize>,
    pub ask_leave: bool,
    pub quiet_since: Instant,
    pub room_time: f64,
    stir: crate::look::Stir,
    pub energy: f32,
    pub dev: Option<crate::dev::Dev>,
    background: bool,
    pub leaving: bool,
    veiled: u8,
    awake: bool,
    told: (Sender<Picked>, Receiver<Picked>),
    inbox: Receiver<Message>,
    knocks: Receiver<Knock>,
    preview: u32,
    tiles: bool,
    pub installing: bool,
    pub webcam_ready: bool,
    _only: system::Only,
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
    pub fn new(cc: &eframe::CreationContext, cfg: Cfg, background: bool, only: system::Only) -> Result<Self, String> {
        let ctx = &cc.egui_ctx;
        let gl = cc.gl.clone().ok_or("OpenGL is not available")?;
        setup_fonts(ctx);
        ctx.options_mut(|o| {
            o.zoom_with_keyboard = false;
            o.reduce_texture_memory = true;
        });
        style(ctx, &cfg);
        crate::glass::set_liquid(cfg.glass);
        let hwnd = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => 0,
        };
        let dressed = cfg.back.dress(theme(&cfg.theme));
        system::round_corners(hwnd, dressed.room.dark > 0.5);
        system::own_corner(hwnd);
        let (tx, inbox) = channel();
        let (kt, knocks) = channel();
        // a hidden window hears about it sooner this way
        let rouse = {
            let c = ctx.clone();
            move || {
                if !crate::testing() && !system::visible(hwnd) {
                    system::to_front(hwnd, true);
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
        let hub = hub::start(cfg.clone(), !background, {
            let c = ctx.clone();
            move || {
                if system::visible(hwnd) || crate::testing() {
                    c.request_repaint();
                }
            }
        })?;
        // the window may be hidden when the phone comes: somebody must bring it up
        std::thread::spawn({
            let (hub, rouse) = (hub.clone(), rouse.clone());
            move || {
                loop {
                    std::thread::sleep(Duration::from_millis(120));
                    let h = hub::lock(&hub);
                    let up = h.want_open && !h.seen;
                    drop(h);
                    if up {
                        rouse();
                    }
                }
            }
        });
        system::listen(tx, rouse.clone());
        if !crate::testing() {
            let (hub, rouse) = (hub.clone(), rouse);
            system::desk_start(move |k| match k {
                Knock::Key(i) if system::ACTS[i].0 != "open" => hub::lock(&hub).act(system::ACTS[i].0),
                k => {
                    let _ = kt.send(k);
                    rouse();
                }
            });
            system::desk_tray(cfg.tray, "Glint");
            system::desk_keys(&cfg.keys);
            if system::webcam_ready() {
                system::show_webcam(cfg.webcam.clone(), None);
            }
        }
        Ok(App {
            fx: Fx::new(&gl),
            hub,
            hwnd,
            theme: dressed,
            panel: PANELS.iter().find(|p| p.1 == cfg.panel).map(|p| p.0),
            settings: false,
            pic: None,
            looks: None,
            walls: None,
            thumbs: Default::default(),
            qr: None,
            naming: None,
            keying: None,
            scene_open: None,
            ask_leave: false,
            quiet_since: Instant::now(),
            room_time: 40.0,
            stir: Default::default(),
            energy: 1.0,
            dev: crate::dev::Dev::from_env(),
            background,
            leaving: false,
            veiled: 0,
            awake: !background,
            told: channel(),
            inbox,
            knocks,
            preview: u32::MAX,
            tiles: false,
            installing: false,
            webcam_ready: system::webcam_ready(),
            _only: only,
        })
    }

    pub fn room(&mut self, h: &Hub, ui: &Ui, show: f32) {
        let (room, mut scene) = h.cfg.back.scene(&theme(&h.cfg.theme));
        let ctx = ui.ctx();
        let quiet = !ctx.input(|i| i.focused) && self.dev.is_none();
        self.stir.tick(ctx, &h.cfg.back, quiet, &mut scene);
        self.fx.paint_room(ui.painter(), ctx.content_rect(), room, scene, self.room_time, 0.0, show * h.cfg.back.strength);
    }
    pub fn ink(&self) -> Color32 {
        self.theme.ink
    }
    pub fn dark(&self) -> bool {
        self.theme.room.dark > 0.5
    }
    pub fn on_accent(&self) -> Color32 {
        on(self.theme.accent)
    }
    pub fn wear(&mut self, h: &mut Hub, ctx: &Context, name: &str) {
        h.cfg.theme = name.into();
        self.redress(h, ctx);
    }
    pub fn redress(&mut self, h: &Hub, ctx: &Context) {
        self.theme = h.cfg.back.dress(theme(&h.cfg.theme));
        style(ctx, &h.cfg);
        system::round_corners(self.hwnd, self.dark());
    }
    /// Asks Windows something that waits for a person, off the window's thread.
    pub fn later(&self, ctx: &Context, f: impl FnOnce() -> Option<Picked> + Send + 'static) {
        if crate::testing() {
            return;
        }
        let (t, c) = (self.told.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Some(p) = f() {
                let _ = t.send(p);
            }
            c.request_repaint();
        });
    }
    pub fn install(&mut self, h: &mut Hub, ctx: &Context) {
        h.save();
        self.installing = true;
        self.later(ctx, || Some(Picked::Installed(system::install())));
    }
    pub fn open_panel(&mut self, h: &mut Hub, p: Option<Panel>) {
        self.panel = p;
        self.settings = false;
        self.naming = None;
        h.cfg.panel = PANELS.iter().find(|x| Some(x.0) == p).map(|x| x.1).unwrap_or("").into();
    }

    // ------------------------------------------------ the window itself

    fn hear(&mut self, h: &mut Hub, ctx: &Context) {
        while let Ok(m) = self.inbox.try_recv() {
            if m.quit {
                self.leaving = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            self.wake(h, ctx);
        }
        while let Ok(k) = self.knocks.try_recv() {
            if k == Knock::Quit {
                self.leaving = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else {
                self.wake(h, ctx);
            }
        }
        if std::mem::take(&mut h.want_open) {
            self.wake(h, ctx);
        }
        while let Ok(p) = self.told.1.try_recv() {
            match p {
                Picked::Back(f) => (h.cfg.view.person, h.cfg.view.back) = (3, f),
                Picked::Over(f) => h.cfg.view.over = f,
                Picked::Folder(f) => h.cfg.folder = f,
                Picked::Installed(r) => {
                    self.installing = false;
                    self.webcam_ready = system::webcam_ready();
                    match r {
                        Ok(()) => h.tell("The webcam is ready", false),
                        Err(e) => h.tell(e, true),
                    }
                }
            }
        }
        let w = system::WEBCAM.lock().unwrap().take();
        if let Some(Err(e)) = w {
            h.tell(format!("Windows did not take the webcam: {e}"), true);
        }
    }
    fn wake(&mut self, h: &mut Hub, ctx: &Context) {
        let was = self.awake;
        self.awake = true;
        h.seen = true;
        if !crate::testing() {
            if !was {
                self.veiled = 2;
                if !h.cfg.max {
                    system::centre(self.hwnd, h.cfg.size);
                }
            }
            system::to_front(self.hwnd, true);
            // the window library must hear about it too, or it will not hide the window later
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        }
        self.energy = 1.0;
        ctx.request_repaint();
    }
    fn sleep(&mut self, h: &mut Hub, ctx: &Context) {
        self.awake = false;
        h.seen = false;
        h.save();
        h.engine(Do::Preview(0));
        h.engine(Do::Tiles(false));
        (self.preview, self.tiles) = (0, false);
        (self.settings, self.ask_leave, self.pic) = (false, false, None);
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        system::hide(self.hwnd);
        // when it comes back, nobody should see the picture it was left on
        if !crate::testing() {
            system::cloak(self.hwnd, true);
        }
    }
    pub fn maximise(&mut self, h: &mut Hub, ctx: &Context) {
        h.cfg.max = !ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        ctx.send_viewport_cmd(ViewportCommand::Maximized(h.cfg.max));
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
    fn keys(&mut self, h: &mut Hub, ctx: &Context) {
        if let Some(k) = self.keying {
            ctx.request_repaint_after(Duration::from_millis(30));
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.keying = None;
            } else if ctx.input(|i| i.key_pressed(Key::Backspace) || i.key_pressed(Key::Delete)) {
                h.cfg.keys.remove(k);
                self.keying = None;
                system::desk_keys(&h.cfg.keys);
            } else if let Some(v) = system::held().filter(|_| self.dev.is_none()) {
                h.cfg.keys.retain(|_, o| *o != v);
                h.cfg.keys.insert(k.into(), v);
                self.keying = None;
                system::desk_keys(&h.cfg.keys);
            }
            return;
        }
        let press = |k: Key| ctx.input(|i| i.key_pressed(k) && i.modifiers.is_none());
        if press(Key::Escape) {
            if self.ask_leave {
                self.ask_leave = false;
            } else if self.naming.take().is_some() {
            } else if self.settings {
                self.settings = false;
            } else {
                self.open_panel(h, None);
            }
        }
        if ctx.text_edit_focused() {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Comma) && i.modifiers.command) {
            self.settings = !self.settings;
        }
        if self.settings || h.phone.is_none() {
            return;
        }
        for (k, a) in [(Key::Space, "photo"), (Key::R, "record"), (Key::F, "hold"), (Key::H, "hide"), (Key::C, "camera"), (Key::S, "scene")] {
            if press(k) {
                h.act(a);
            }
        }
        if press(Key::M) {
            h.cfg.view.mirror = !h.cfg.view.mirror;
        }
    }
    /// The newest picture, and the looks, onto the graphics card.
    fn pictures(&mut self, h: &Hub, ctx: &Context) {
        if h.phone.is_none() && !demo() {
            self.pic = None;
        }
        let new = h.shared.preview.lock().unwrap().take();
        if let Some((w, hh, b)) = new {
            let s = [w as usize, hh as usize];
            let i = egui::ColorImage::from_rgba_premultiplied(s, &b);
            match &mut self.pic {
                Some((t, was)) if *was == s => t.set(i, egui::TextureOptions::LINEAR),
                p => *p = Some((ctx.load_texture("picture", i, egui::TextureOptions::LINEAR), s)),
            }
        }
        let tiles = h.shared.tiles.lock().unwrap().take();
        if let Some(b) = tiles {
            let i = egui::ColorImage::from_rgba_premultiplied([TILE.0 as usize, TILE.1 as usize * LOOKS.len()], &b);
            match &mut self.looks {
                Some(t) => t.set(i, egui::TextureOptions::LINEAR),
                t => *t = Some(ctx.load_texture("looks", i, egui::TextureOptions::LINEAR)),
            }
        }
    }
    /// How large the picture is wanted, in real pixels.
    pub fn wants(&mut self, h: &Hub, px: f32, tiles: bool) {
        // in steps, so that dragging the window's edge does not remake everything all the time
        let p = ((px / 160.0).ceil() * 160.0).clamp(320.0, 1920.0) as u32;
        if p != self.preview {
            self.preview = p;
            h.engine(Do::Preview(p));
        }
        if tiles != self.tiles {
            self.tiles = tiles;
            h.engine(Do::Tiles(tiles));
        }
    }
}
/// Black or white, whichever can be read on it.
pub fn on(c: Color32) -> Color32 {
    if c.r() as u32 + c.g() as u32 + c.b() as u32 > 420 { Color32::from_rgb(16, 14, 22) } else { Color32::WHITE }
}
/// Pretend there is a phone, for pictures of the window.
pub fn demo() -> bool {
    std::env::var_os("GLINT_DEMO").is_some()
}
/// Is the pointer moving, or was it a moment ago?
pub fn stirred(a: &mut App, ctx: &Context) -> bool {
    if ctx.input(|i| i.pointer.velocity() != Vec2::ZERO || i.pointer.any_down() || i.smooth_scroll_delta() != Vec2::ZERO) || a.dev.is_some() {
        a.quiet_since = Instant::now();
    }
    let over: Option<Pos2> = ctx.pointer_latest_pos();
    over.is_some() && a.quiet_since.elapsed() < Duration::from_millis(2600)
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &Context, raw: &mut egui::RawInput) {
        if let Some(d) = &mut self.dev {
            d.feed(raw);
        }
    }
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        let c = self.theme.room.c1;
        [c[0], c[1], c[2], 1.0]
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let mut h = hub::lock(&self.hub);
        let rec = h.shared.info.lock().unwrap().recording.is_some();
        if rec {
            // the film's end has to be written, or it cannot be played
            h.engine(Do::Record(None, false));
            drop(h);
            let until = Instant::now() + Duration::from_secs(4);
            while Instant::now() < until && hub::lock(&self.hub).notice.as_ref().is_none_or(|n| n.file.is_none() || n.at.elapsed() > Duration::from_secs(5)) {
                std::thread::sleep(Duration::from_millis(40));
            }
            h = hub::lock(&self.hub);
        }
        h.save();
        if !crate::testing() {
            system::desk_end();
        }
    }
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let hub = self.hub.clone();
        let mut g = hub::lock(&hub);
        let h = &mut *g;
        if self.background && ctx.cumulative_frame_nr() >= 1 {
            // started with Windows: drawn once, off the screen, and now it waits
            self.background = false;
            self.sleep(h, &ctx);
        }
        if ctx.input(|i| i.viewport().close_requested()) && h.cfg.stay && !self.leaving && self.dev.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.sleep(h, &ctx);
        }
        self.hear(h, &ctx);
        if self.veiled > 0 {
            self.veiled -= 1;
            if self.veiled == 0 {
                system::cloak(self.hwnd, false);
            }
            ctx.request_repaint();
        }
        let z = h.cfg.back.size.clamp(0.8, 1.5);
        ctx.set_zoom_factor(z);
        system::ZOOM.store((z * 1000.0) as u32, Relaxed);
        if !self.awake && self.dev.is_none() {
            return;
        }
        if ctx.cumulative_frame_nr() == 1 && h.cfg.on_top {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
        }
        let (tab, tap, moved, dt, focused) = ctx.input(|i| (i.key_pressed(Key::Tab), i.pointer.any_pressed(), !i.raw.events.is_empty(), i.stable_dt, i.focused));
        // focus rings are for people using the keyboard
        if tab || tap {
            ctx.data_mut(|d| d.insert_temp(Id::unique("keys"), tab));
        }
        // the background drifts while you are doing something and comes to rest when you stop
        if h.cfg.motion && (focused || self.dev.is_some()) {
            if moved {
                self.energy = 1.0;
            }
            self.room_time += (dt.min(0.05) * self.energy.min(1.0) * h.cfg.back.speed) as f64;
            self.energy *= (-dt.min(0.05) * 1.3).exp();
            if self.energy > 0.02 && h.cfg.back.speed > 0.0 && h.cfg.back.kind != "None" && self.pic.is_none() {
                ctx.request_repaint_after(Duration::from_millis(15));
            }
        }
        if !h.cfg.max && !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            let s = ctx.content_rect().size() * z;
            if s.x > 500.0 && (s.x - h.cfg.size[0]).abs() + (s.y - h.cfg.size[1]).abs() > 1.0 {
                h.cfg.size = [s.x, s.y];
            }
        }
        // a picture dropped on the window goes behind you
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_string_lossy().into_owned())) {
            (h.cfg.view.person, h.cfg.view.back) = (3, p);
            self.open_panel(h, Some(Panel::Back));
        }
        self.pictures(h, &ctx);
        self.keys(h, &ctx);

        let full = ctx.content_rect();
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(full).id_salt("root"));
        ui.set_clip_rect(full);
        let ui = &mut ui;
        crate::view::show(self, h, ui);
        self.resize_edges(ui);
        h.push();
        if let Some(f) = self.dev.as_ref().and_then(|d| d.film.clone()) {
            self.fx.record(ui.painter(), full, f);
        }
        if let Some(d) = &mut self.dev {
            d.tick(&ctx);
        }
    }
}
