#![windows_subsystem = "windows"]
//! Glassworks: installs Cut, Stow, Reel and Pulse, and opens them afterwards.
//!   glassworks                    the window
//!   glassworks --admin cut pulse  the part that needs administrator rights (started by the window)
//!   glassworks --install          keeps this window in the Start menu
//!   glassworks --uninstall        removes this window; the apps stay
mod dev;
#[allow(dead_code)]
mod glass;
#[allow(dead_code)]
mod look;
#[allow(dead_code)]
mod ui;
mod work;

use eframe::egui::{self, Align2, Color32, Context, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, ViewportCommand, pos2, vec2};
use glass::{Drop, Fx, Glass, set_liquid, spring};
use look::{Back, Stir};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use ui::*;
use work::APPS;

fn testing() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var_os("GLASSWORKS_SCRIPT").is_some())
}

fn main() {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    match args.first().map(String::as_str) {
        Some("--admin") => std::process::exit(work::admin(&args[1..])),
        Some("--install") => std::process::exit(work::stay().is_err() as i32),
        Some("--uninstall") => return work::leave(),
        _ => {}
    }
    let icon = image::load_from_memory(include_bytes!("../assets/icon-64.png")).map(|i| i.into_rgba8()).unwrap_or_default();
    let mut view = egui::ViewportBuilder::default()
        .with_title("Glassworks")
        .with_inner_size([860.0, 640.0])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_decorations(false)
        .with_active(!testing())
        .with_taskbar(!testing())
        .with_icon(egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() });
    if testing() {
        view = view.with_position([200.0, 9000.0]);
    }
    let opt = eframe::NativeOptions { viewport: view, centered: !testing(), renderer: eframe::Renderer::Glow, multisampling: 0, depth_buffer: 0, stencil_buffer: 0, persist_window: false, ..Default::default() };
    let _ = eframe::run_native("Glassworks", opt, Box::new(|cc| Ok(Box::new(Main::new(cc)?))));
}

#[derive(Clone, PartialEq)]
enum State {
    Idle,
    Waiting,
    Busy,
    Done,
    Failed(String),
}
enum News {
    At(usize, State),
    Over,
}
#[derive(Default, Clone)]
struct Seen {
    have: Option<String>,
    fresh: Option<String>,
}
impl Seen {
    fn wants(&self) -> bool {
        self.fresh.as_ref().is_some_and(|f| self.have.as_ref().is_none_or(|h| work::newer(f, h)))
    }
}
struct Main {
    fx: Fx,
    back: Back,
    theme: Theme,
    stir: Stir,
    time: f64,
    icons: Vec<egui::TextureHandle>,
    logo: egui::TextureHandle,
    seen: Vec<Seen>,
    looked: Instant,
    on: [bool; APPS.len()],
    state: Vec<State>,
    busy: bool,
    /// the bin was pressed once
    sure: Option<(usize, Instant)>,
    tell: Sender<News>,
    news: Receiver<News>,
    dev: Option<dev::Dev>,
}
fn picture(ctx: &Context, b: &[u8]) -> egui::TextureHandle {
    let i = image::load_from_memory(b).map(|i| i.into_rgba8()).unwrap_or_default();
    let i = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i);
    ctx.load_texture("picture", i, egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR })
}
/// What Stow or Pulse wear, so this window matches them.
fn worn() -> (Back, Theme) {
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Look {
        theme: String,
        back: Back,
        glass: Option<f32>,
    }
    let d = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default());
    let l: Look = if testing() { None } else { ["Stow", "Pulse"].iter().find_map(|a| serde_json::from_slice(&std::fs::read(d.join(a).join("settings.json")).ok()?).ok()) }.unwrap_or_default();
    set_liquid(l.glass.unwrap_or(0.5));
    let t = l.back.dress(theme(&l.theme));
    (l.back, t)
}
fn look_around() -> Vec<Seen> {
    let p = work::packed();
    let made_up = std::env::var("GLASSWORKS_HAVE").ok().filter(|_| testing());
    APPS.iter()
        .map(|a| Seen {
            have: match &made_up {
                Some(m) => m.split(',').find_map(|x| x.strip_prefix(a.name)?.strip_prefix('=')).map(str::to_string),
                None => work::installed(a),
            },
            fresh: p.iter().find(|p| p.name == a.name).map(|p| p.version.clone()),
        })
        .collect()
}
impl Main {
    fn new(cc: &eframe::CreationContext) -> Result<Self, String> {
        let ctx = &cc.egui_ctx;
        let gl = cc.gl.clone().ok_or("OpenGL is not available")?;
        setup_fonts(ctx);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let (back, theme) = worn();
        ctx.all_styles_mut(|s| s.interaction.selectable_labels = false);
        if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
            use windows::Win32::{Foundation::HWND, Graphics::Dwm::*};
            for (k, v) in [(33, 2u32), (20, theme.room.dark as u32), (34, 0xFFFF_FFFE)] {
                let _ = unsafe { DwmSetWindowAttribute(HWND(h.hwnd.get() as _), DWMWINDOWATTRIBUTE(k), &v as *const u32 as _, 4) };
            }
        }
        let (tell, news) = channel();
        let seen = look_around();
        let on = std::array::from_fn(|i| seen[i].wants());
        Ok(Main {
            fx: Fx::new(&gl),
            back,
            theme,
            stir: Default::default(),
            time: 40.0,
            icons: APPS.iter().map(|a| picture(ctx, a.icon)).collect(),
            logo: picture(ctx, include_bytes!("../assets/icon-512.png")),
            seen,
            looked: Instant::now(),
            on,
            state: vec![State::Idle; APPS.len()],
            busy: false,
            sure: None,
            tell,
            news,
            dev: dev::Dev::from_env(),
        })
    }
    fn install(&mut self, ctx: &Context) {
        let list: Vec<usize> = (0..APPS.len()).filter(|&i| self.on[i] && self.seen[i].wants()).collect();
        if self.busy || list.is_empty() {
            return;
        }
        self.busy = true;
        for &i in &list {
            self.state[i] = State::Waiting;
        }
        let (t, c, full) = (self.tell.clone(), ctx.clone(), self.seen.iter().map(|s| s.have.is_some()).collect::<Vec<_>>());
        std::thread::spawn(move || {
            let say = |i: usize, s: State| {
                let _ = t.send(News::At(i, s));
                c.request_repaint();
            };
            let done = |r: Result<(), String>| r.map_or_else(State::Failed, |_| State::Done);
            let (admin, plain): (Vec<usize>, Vec<usize>) = list.into_iter().partition(|&i| APPS[i].admin);
            if testing() {
                for i in plain.into_iter().chain(admin) {
                    say(i, State::Busy);
                    std::thread::sleep(Duration::from_millis(700));
                    say(i, State::Done);
                }
            } else {
                // first the one question Windows asks, while the person is still here
                if !admin.is_empty() {
                    admin.iter().for_each(|&i| say(i, State::Busy));
                    let r = work::install_as_admin(&admin.iter().map(|&i| APPS[i].name).collect::<Vec<_>>());
                    for &i in &admin {
                        say(
                            i,
                            match r {
                                Some(bits) if bits & (1 << i) == 0 => State::Done,
                                Some(_) => State::Failed("It could not be installed".into()),
                                // Pulse also works for one person, only not in Task Manager's place everywhere
                                None if APPS[i].name == "pulse" && !full[i] => done(work::install_here(&APPS[i])),
                                None => State::Failed("Needs your permission".into()),
                            },
                        );
                    }
                }
                for i in plain {
                    say(i, State::Busy);
                    say(i, done(work::install_here(&APPS[i])));
                }
                let _ = work::stay();
            }
            let _ = t.send(News::Over);
            c.request_repaint();
        });
    }
    fn card(&mut self, ui: &Ui, i: usize, r: Rect) {
        let ctx = ui.ctx().clone();
        let (ink, accent, dark) = (self.theme.ink, self.theme.accent, self.theme.room.dark > 0.5);
        let on_accent = if accent.r() as u32 + accent.g() as u32 + accent.b() as u32 > 420 { Color32::from_rgb(16, 14, 22) } else { Color32::WHITE };
        let veil = |a: f32| if dark { Color32::from_white_alpha((a * 110.0) as u8) } else { Color32::from_white_alpha((a * 255.0) as u8) };
        let (seen, state) = (self.seen[i].clone(), self.state[i].clone());
        let wants = seen.wants() && matches!(state, State::Idle | State::Failed(_)) && !self.busy;
        let t = if wants { touch(ui, r, ("card", i), APPS[i].title) } else { sense(ui, r, ("card", i), APPS[i].title, Sense::hover()) };
        if wants && t.r.clicked() {
            self.on[i] = !self.on[i];
        }
        let on = spring(&ctx, Id::unique(("on", i)), (wants && self.on[i]) as u8 as f32, 420.0, 28.0).clamp(0.0, 1.0);
        let q = r.expand(1.5 * t.hover - 2.5 * t.press);
        let p = ui.painter();
        p.rect_filled(q, 26.0, veil(0.16 + 0.10 * t.hover.clamp(0.0, 1.0) + 0.06 * on));
        p.rect_stroke(q, 26.0, Stroke::new(1.0, veil(0.22)), StrokeKind::Inside);
        if on > 0.01 {
            p.rect_stroke(q, 26.0, Stroke::new(2.0, fade(accent, on)), StrokeKind::Inside);
        }
        let c = pos2(q.min.x + 58.0, q.center().y);
        p.image(self.icons[i].id(), Rect::from_center_size(c, Vec2::splat(82.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        let x = q.min.x + 114.0;
        text(p, pos2(x, q.min.y + 42.0), Align2::LEFT_CENTER, APPS[i].title, 21.0, 700, ink);
        let line = match &state {
            State::Failed(e) => e.clone(),
            _ => APPS[i].line.into(),
        };
        text(p, pos2(x, q.min.y + 67.0), Align2::LEFT_CENTER, &line, 13.5, 500, if matches!(state, State::Failed(_)) { Color32::from_rgb(236, 92, 96) } else { fade(ink, 0.72) });
        let y = q.max.y - 32.0;
        let corner = pos2(q.max.x - 30.0, q.min.y + 30.0);
        match state {
            State::Waiting | State::Busy => {
                let track = Rect::from_min_size(pos2(x, y - 3.0), vec2(q.max.x - x - 28.0, 6.0));
                p.rect_filled(track, 3.0, fade(ink, 0.16));
                if state == State::Busy {
                    let k = (ctx.input(|i| i.time) * 0.9).fract() as f32;
                    let w = track.width() * 0.36;
                    let a = track.min.x - w + (track.width() + w) * k;
                    p.with_clip_rect(track).rect_filled(Rect::from_min_size(pos2(a, track.min.y), vec2(w, 6.0)), 3.0, accent);
                    ctx.request_repaint();
                }
            }
            _ if seen.have.is_some() && !(wants && self.on[i]) => {
                // it is there: open it, or take it away
                let b = Rect::from_min_size(pos2(x, y - 16.0), vec2(84.0, 32.0));
                if self.sure.is_some_and(|(n, t)| n == i && t.elapsed() < Duration::from_secs(4)) {
                    if solid(ui, Rect::from_min_size(b.min, vec2(104.0, 32.0)), &format!("sure{i}"), "", "Remove", Color32::WHITE, Color32::from_rgb(206, 62, 72)) {
                        self.sure = None;
                        if !testing() {
                            self.busy = true;
                            self.state[i] = State::Busy;
                            let (t, c) = (self.tell.clone(), ctx.clone());
                            std::thread::spawn(move || {
                                work::remove(&APPS[i]);
                                let _ = t.send(News::At(i, State::Idle));
                                let _ = t.send(News::Over);
                                c.request_repaint();
                            });
                        }
                    }
                    ctx.request_repaint_after(Duration::from_millis(200));
                } else {
                    if solid(ui, b, &format!("open{i}"), "", "Open", on_accent, accent) && !testing() {
                        work::open(&APPS[i]);
                    }
                    let t = touch(ui, Rect::from_center_size(pos2(b.max.x + 26.0, y), Vec2::splat(32.0)), ("bin", i), "Remove");
                    if t.hover > 0.01 {
                        ui.painter().circle_filled(t.r.rect.center(), 16.0, fade(ink, 0.14 * t.hover.clamp(0.0, 1.0)));
                    }
                    icon(ui.painter(), t.r.rect.center(), ic::TRASH, 17.0, fade(ink, 0.8), false);
                    tooltip(ui, &t.r, "Remove");
                    if t.r.clicked() && !self.busy {
                        self.sure = Some((i, Instant::now()));
                    }
                }
                text(ui.painter(), pos2(q.max.x - 24.0, y), Align2::RIGHT_CENTER, seen.have.as_deref().unwrap_or(""), 12.5, 500, fade(ink, 0.55));
            }
            _ => {
                let v = match (&seen.have, &seen.fresh) {
                    (Some(h), Some(f)) => format!("{h}  →  {f}"),
                    (None, Some(f)) => f.clone(),
                    _ => "Not in this download".into(),
                };
                text(p, pos2(x, y), Align2::LEFT_CENTER, &v, 12.5, 500, fade(ink, 0.55));
            }
        }
        let p = ui.painter();
        if wants {
            p.circle_stroke(corner, 10.5, Stroke::new(1.5, fade(ink, 0.35 * (1.0 - on))));
            if on > 0.01 {
                p.circle_filled(corner, 11.5 * on, accent);
                icon(p, corner, ic::CHECK, 13.0 * on, on_accent, false);
            }
        } else if self.state[i] == State::Done {
            icon(p, corner, ic::CHECK_CIRCLE, 24.0, Color32::from_rgb(86, 200, 130), true);
        }
    }
}
impl eframe::App for Main {
    fn raw_input_hook(&mut self, _: &Context, raw: &mut egui::RawInput) {
        if let Some(d) = &mut self.dev {
            d.feed(raw);
        }
    }
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(d) = &mut self.dev {
            d.tick(&ctx);
        }
        for n in self.news.try_iter() {
            match n {
                News::At(i, s) => {
                    if testing() && s == State::Done {
                        self.seen[i].have = self.seen[i].fresh.clone();
                    }
                    self.state[i] = s;
                }
                News::Over => {
                    self.busy = false;
                    self.looked = Instant::now() - Duration::from_secs(60);
                }
            }
        }
        // an app may also have come or gone without us
        if !self.busy && !testing() && self.looked.elapsed() > Duration::from_secs(3) {
            self.looked = Instant::now();
            let now = look_around();
            for i in 0..APPS.len() {
                if now[i].have != self.seen[i].have {
                    self.on[i] = now[i].wants();
                }
            }
            self.seen = now;
        }
        let full = ctx.content_rect();
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(full).id_salt("root"));
        ui.set_clip_rect(full);
        let ui = &mut ui;

        let (room, mut scene) = self.back.scene(&self.theme);
        let quiet = !ctx.input(|i| i.focused) && self.dev.is_none();
        self.stir.tick(&ctx, &self.back, quiet, &mut scene);
        self.time += ctx.input(|i| i.stable_dt).min(0.05) as f64;
        self.fx.paint_room(ui.painter(), full, room, scene, self.time, 0.0, self.back.strength);
        if quiet && !self.busy {
            ctx.request_repaint_after(Duration::from_millis(500));
        } else {
            ctx.request_repaint();
        }

        let strip = ui.interact(Rect::from_min_max(full.min, pos2(full.max.x - 92.0, 60.0)), Id::unique("strip"), Sense::click_and_drag());
        if strip.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let ink = self.theme.ink;
        let x = full.center().x;
        ui.painter().image(self.logo.id(), Rect::from_center_size(pos2(x, 74.0), Vec2::splat(84.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        text(ui.painter(), pos2(x, 142.0), Align2::CENTER_CENTER, "Glassworks", 36.0, 700, ink);

        let (w, h, gap) = (372.0, 134.0, 14.0);
        for i in 0..APPS.len() {
            let at = pos2(x - w - gap / 2.0 + (w + gap) * (i % 2) as f32, 182.0 + (h + gap) * (i / 2) as f32);
            self.card(ui, i, Rect::from_min_size(at, vec2(w, h)));
        }
        let picked: Vec<usize> = (0..APPS.len()).filter(|&i| self.on[i] && self.seen[i].wants()).collect();
        if !self.busy && !picked.is_empty() {
            let word = if picked.iter().all(|&i| self.seen[i].have.is_some()) { "Update" } else { "Install" };
            let shield = if picked.iter().any(|&i| APPS[i].admin) { ic::SHIELD } else { "" };
            let a = self.theme.accent;
            let fg = if a.r() as u32 + a.g() as u32 + a.b() as u32 > 420 { Color32::from_rgb(16, 14, 22) } else { Color32::WHITE };
            if solid(ui, Rect::from_center_size(pos2(x + (w + gap) / 2.0, 182.0 + (h + gap) * 2.0 + h / 2.0), vec2(190.0, 50.0)), "go", shield, word, fg, a) || ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.install(&ctx);
            }
        }
        let corner = Drop::new(Rect::from_min_max(pos2(full.max.x - 96.0, full.min.y - 60.0), pos2(full.max.x + 60.0, full.min.y + WIN.y)), 20.0);
        let ink = Glass::clear(vec![corner]).paint(ui.painter(), &self.fx, "top");
        if win_button(ui, full, 1, ic::MINUS, "Minimise", ink, "g") {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        if win_button(ui, full, 2, ic::X, "Close", ink, "g") || ctx.input(|i| i.viewport().close_requested()) {
            // a half-finished install goes on without the window
            if self.busy {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }
}
