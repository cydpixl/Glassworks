//! Small drawing vocabulary shared by every screen.
use crate::glass::{Drop, Ink, Room, spring};
use eframe::egui::{self, Align2, Color32, Context, FontFamily, FontId, Id, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
pub use egui_phosphor::regular as ic;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

pub fn setup_fonts(ctx: &Context) {
    let mut f = egui::FontDefinitions::default();
    let mut add = |n: &str, b: &'static [u8]| drop(f.font_data.insert(n.into(), Arc::new(egui::FontData::from_static(b))));
    add("w400", include_bytes!("../assets/fonts/Figtree-400.ttf"));
    add("w500", include_bytes!("../assets/fonts/Figtree-500.ttf"));
    add("w600", include_bytes!("../assets/fonts/Figtree-600.ttf"));
    add("w700", include_bytes!("../assets/fonts/Figtree-700.ttf"));
    f.font_data.insert("ph".into(), Arc::new(egui_phosphor::Variant::Regular.font_data()));
    f.font_data.insert("phf".into(), Arc::new(egui_phosphor::Variant::Fill.font_data()));
    let mut fallback = vec![];
    if let Ok(b) = std::fs::read("C:/Windows/Fonts/segoeui.ttf") {
        f.font_data.insert("segoe".into(), Arc::new(egui::FontData::from_owned(b)));
        fallback.push("segoe".to_string());
    }
    fallback.extend(f.families[&FontFamily::Proportional].iter().filter(|n| f.font_data.contains_key(*n)).cloned());
    for n in ["w400", "w500", "w600", "w700", "ph", "phf"] {
        f.families.insert(FontFamily::Name(n.into()), std::iter::once(n.to_string()).chain(fallback.clone()).collect());
    }
    f.families.insert(FontFamily::Proportional, std::iter::once("w500".to_string()).chain(fallback).collect());
    ctx.set_fonts(f);
}
pub fn font(w: u16, size: f32) -> FontId {
    let n = match w {
        ..=400 => "w400",
        500 => "w500",
        600 => "w600",
        _ => "w700",
    };
    FontId::new(size, FontFamily::Name(n.into()))
}
pub fn icon_font(size: f32, fill: bool) -> FontId {
    FontId::new(size, FontFamily::Name(if fill { "phf" } else { "ph" }.into()))
}

pub fn text(p: &Painter, at: Pos2, al: Align2, s: &str, size: f32, w: u16, c: Color32) -> Rect {
    p.text(at, al, s, font(w, size), c)
}
/// One line, cut with an ellipsis to fit.
pub fn line(p: &Painter, at: Pos2, al: Align2, s: &str, size: f32, w: u16, c: Color32, max: f32) -> Rect {
    para(p, at, al, s, size, w, c, max, 1)
}
#[allow(clippy::too_many_arguments)]
pub fn para(p: &Painter, at: Pos2, al: Align2, s: &str, size: f32, w: u16, c: Color32, max: f32, rows: usize) -> Rect {
    let mut job = egui::text::LayoutJob::simple(s.to_string(), font(w, size), c, max.max(8.0));
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1;
    let g = p.layout_job(job);
    let r = al.anchor_size(at, g.size());
    p.galley(r.min, g, c);
    r
}
pub fn width(p: &Painter, s: &str, size: f32, w: u16) -> f32 {
    p.layout_no_wrap(s.into(), font(w, size), Color32::WHITE).size().x
}
pub fn icon(p: &Painter, at: Pos2, s: &str, size: f32, c: Color32, fill: bool) {
    // Drawn at a whole size and scaled from there. Drawing every step of a growing icon anew snaps each one to
    // other pixels, and the icon trembles.
    let base = size.floor().max(6.0);
    let g = p.layout_no_wrap(s.into(), icon_font(base, fill), c);
    let ppp = p.pixels_per_point();
    let snap = |v: Pos2| pos2((v.x * ppp).round() / ppp, (v.y * ppp).round() / ppp);
    let half = g.size() / 2.0;
    // the icon font sits a touch low in its line box
    let rest = snap(at - vec2(0.0, base * 0.055) - half);
    let k = size / base;
    if k < 1.004 {
        p.galley(rest, g, c);
        return;
    }
    let mut t = egui::epaint::TextShape::new(Pos2::ZERO, g, c);
    t.transform(egui::emath::TSTransform::from_scaling(k));
    let want = rest + half - half * k;
    t.pos = snap(want);
    let slip = want - t.pos;
    Arc::make_mut(&mut t.galley).rows.iter_mut().for_each(|r| r.pos += slip);
    p.add(t);
}
pub fn clock(s: f64) -> String {
    let s = if s.is_finite() { s.max(0.0) as i64 } else { 0 };
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
pub fn long_time(s: f64) -> String {
    let m = (s / 60.0).round() as i64;
    match (m / 60, m % 60) {
        (0, 0) => String::new(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} hr"),
        (h, m) => format!("{h} hr {m} min"),
    }
}

// ------------------------------------------------------------ colour themes

#[derive(Clone, Copy)]
pub struct Theme {
    pub name: &'static str,
    pub room: Room,
    /// page text
    pub ink: Color32,
    pub accent: Color32,
}
const fn c(r: u8, g: u8, b: u8) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}
pub const THEMES: [Theme; 6] = [
    Theme { name: "Orchid", room: Room { c0: c(158, 124, 166), c1: c(206, 184, 214), c2: c(188, 160, 200), dark: 0.0 }, ink: Color32::from_rgb(34, 16, 46), accent: Color32::from_rgb(92, 42, 122) },
    Theme { name: "Midnight", room: Room { c0: c(22, 16, 40), c1: c(44, 34, 78), c2: c(30, 40, 92), dark: 1.0 }, ink: Color32::from_rgb(243, 238, 255), accent: Color32::from_rgb(178, 160, 255) },
    Theme { name: "Lagoon", room: Room { c0: c(118, 170, 178), c1: c(190, 220, 214), c2: c(150, 196, 214), dark: 0.0 }, ink: Color32::from_rgb(8, 36, 44), accent: Color32::from_rgb(0, 92, 108) },
    Theme { name: "Ember", room: Room { c0: c(58, 18, 28), c1: c(128, 46, 44), c2: c(168, 84, 48), dark: 1.0 }, ink: Color32::from_rgb(255, 242, 234), accent: Color32::from_rgb(255, 176, 128) },
    Theme { name: "Graphite", room: Room { c0: c(20, 21, 25), c1: c(50, 53, 60), c2: c(38, 42, 52), dark: 1.0 }, ink: Color32::from_rgb(244, 245, 248), accent: Color32::from_rgb(190, 204, 230) },
    Theme { name: "Black", room: Room { c0: c(0, 0, 0), c1: c(0, 0, 0), c2: c(2, 2, 4), dark: 1.0 }, ink: Color32::from_rgb(246, 246, 250), accent: Color32::from_rgb(205, 212, 232) },
];
pub fn theme(name: &str) -> Theme {
    THEMES.iter().find(|t| t.name == name).copied().unwrap_or(THEMES[5])
}
pub fn fade(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

/// A theme as a little window of itself: the background as it would be, a panel and the accent.
#[allow(clippy::too_many_arguments)]
pub fn theme_tile(ui: &Ui, fx: &crate::glass::Fx, back: &crate::look::Back, r: Rect, t: &Theme, on: bool, ink: Color32, id: &str) -> bool {
    let hit = touch(ui, r.expand2(vec2(3.0, 3.0)), (id, t.name), t.name);
    let p = ui.painter();
    let name = 24.0;
    let q = Rect::from_min_max(r.min, pos2(r.max.x, r.max.y - name)).expand(1.5 * hit.hover - 2.0 * hit.press);
    let rad = (q.height() * 0.2).clamp(10.0, 20.0);
    let sheen = |a: f32| Color32::from_white_alpha((a * 255.0) as u8);
    let dark = t.room.dark > 0.5;
    shadow(p, q, rad, 0.25 * hit.hover.clamp(0.0, 1.0));
    if ui.is_rect_visible(q) {
        let (room, scene) = back.scene(t);
        fx.paint_tile(p, q, rad, room, scene, 41.0);
    }
    // a panel of glass, and the accent
    let g = Rect::from_min_max(q.min + vec2(q.width() * 0.08, q.height() * 0.14), pos2(q.min.x + q.width() * 0.36, q.max.y - q.height() * 0.14));
    p.rect_filled(g, rad * 0.5, if dark { sheen(0.07) } else { sheen(0.35) });
    p.rect_stroke(g, rad * 0.5, Stroke::new(1.0, sheen(if dark { 0.22 } else { 0.7 })), StrokeKind::Inside);
    for i in 0..3 {
        let y = g.min.y + g.height() * (0.24 + 0.25 * i as f32);
        let l = Rect::from_min_max(pos2(g.min.x + g.width() * 0.18, y), pos2(g.min.x + g.width() * [0.82, 0.62, 0.74][i], y + (q.height() * 0.045).max(2.0)));
        p.rect_filled(l, 2.0, if i == 0 { t.accent } else { fade(t.ink, 0.45) });
    }
    p.rect_stroke(q, rad, Stroke::new(1.0, sheen(if dark { 0.16 } else { 0.4 })), StrokeKind::Inside);
    let k = spring(ui.ctx(), Id::unique(("themeon", id, t.name)), on as u8 as f32, 420.0, 26.0).clamp(0.0, 1.1);
    if k > 0.01 {
        p.rect_stroke(q.expand(1.0 + 2.5 * k), rad + 3.0, Stroke::new(2.0, fade(ink, k)), StrokeKind::Outside);
        let o = pos2(q.max.x - 14.0, q.max.y - 14.0);
        p.circle_filled(o, 9.5 * k, t.accent);
        icon(p, o, ic::CHECK, 11.0 * k, if t.accent.r() as u32 + t.accent.g() as u32 + t.accent.b() as u32 > 420 { Color32::from_rgb(16, 14, 22) } else { Color32::WHITE }, false);
    }
    text(p, pos2(q.center().x, r.max.y - 7.0), Align2::CENTER_CENTER, t.name, 12.5, if on { 700 } else { 500 }, fade(ink, if on { 1.0 } else { 0.78 }));
    hit.r.clicked()
}
/// All of them in a row, or two if there is no room. Returns the one that was picked.
pub fn theme_row(ui: &Ui, fx: &crate::glass::Fx, back: &crate::look::Back, r: Rect, now: &str, ink: Color32, id: &str) -> Option<&'static str> {
    let cols = if r.width() < 460.0 { 3 } else { THEMES.len() };
    let rows = THEMES.len().div_ceil(cols);
    let gap = 12.0;
    let (w, h) = ((r.width() - gap * (cols - 1) as f32) / cols as f32, (r.height() - gap * (rows - 1) as f32) / rows as f32);
    let mut hit = None;
    // black first: it is the one Stow and the others start with
    for (i, t) in THEMES.iter().rev().enumerate() {
        let q = Rect::from_min_size(pos2(r.min.x + (w + gap) * (i % cols) as f32, r.min.y + (h + gap) * (i / cols) as f32), vec2(w, h));
        if theme_tile(ui, fx, back, q, t, now == t.name, ink, id) {
            hit = Some(t.name);
        }
    }
    hit
}

// ------------------------------------------------------------ touchable things

pub struct Touch {
    pub r: Response,
    /// 0..1, springy
    pub hover: f32,
    pub press: f32,
}
pub fn touch(ui: &Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str) -> Touch {
    sense(ui, rect, id, label, Sense::click())
}
/// While the dock is sliding in, a click would land on whatever happens to pass by. Nothing listens until it rests.
pub fn still_moving(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(Id::unique("moving")).unwrap_or(false))
}
pub fn set_moving(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("moving"), on));
}
pub fn sense(ui: &Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str, s: Sense) -> Touch {
    let id = Id::unique(("touch", id));
    let r = ui.interact(rect, id, if still_moving(ui.ctx()) { Sense::hover() } else { s });
    let l = label.to_string();
    r.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, true, &l));
    let hover = spring(ui.ctx(), id.with("h"), if r.hovered() || r.has_focus() { 1.0 } else { 0.0 }, 420.0, 26.0);
    let press = spring(ui.ctx(), id.with("p"), if r.is_pointer_button_down_on() { 1.0 } else { 0.0 }, 700.0, 24.0);
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if r.has_focus() && ui.ctx().input(|i| i.focused) && ui.ctx().data(|d| d.get_temp::<bool>(Id::unique("keys")).unwrap_or(false)) {
        ui.painter().rect_stroke(rect.expand(2.0), rect.height().min(28.0) / 2.0, Stroke::new(2.0, Color32::from_rgb(140, 120, 255)), StrokeKind::Outside);
    }
    Touch { r, hover, press }
}
/// Icon that swells as the pointer nears it, like something under the surface rising.
#[allow(clippy::too_many_arguments)]
pub fn icon_button(ui: &Ui, c: Pos2, size: f32, glyph: &str, ink: Ink, id: &str, tip: &str, on: bool) -> Touch {
    let hit = Rect::from_center_size(c, Vec2::splat((size * 1.75).max(32.0)));
    let t = touch(ui, hit, id, tip);
    let near = ui.ctx().pointer_hover_pos().map(|m| (-(m - c).length_sq() / (46.0 * 46.0)).exp()).unwrap_or(0.0);
    let near = spring(ui.ctx(), Id::unique(("near", id)), near, 500.0, 34.0);
    let p = ui.painter();
    if on {
        p.circle_filled(c, size * 0.88, ink.a(0.17));
    } else if t.hover > 0.01 {
        p.circle_filled(c, size * (0.70 + 0.18 * t.hover), ink.a(0.13 * t.hover.clamp(0.0, 1.0)));
    }
    icon(p, c, glyph, size * (1.0 + 0.16 * near - 0.14 * t.press), ink.full(), on);
    tooltip(ui, &t.r, tip);
    t
}
/// Quiet name tag; appears only if the pointer rests.
pub fn tooltip(ui: &Ui, r: &Response, tip: &str) {
    if tip.is_empty() || !r.hovered() || r.is_pointer_button_down_on() {
        return;
    }
    let still = ui.ctx().input(|i| i.pointer.time_since_last_movement());
    if still < 0.45 {
        ui.ctx().request_repaint_after_secs(0.46 - still);
        return;
    }
    let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("tips")));
    let g = p.layout_no_wrap(tip.into(), font(500, 12.0), Color32::WHITE);
    let screen = ui.ctx().content_rect().shrink(8.0);
    let sz = g.size() + vec2(18.0, 10.0);
    let above = r.rect.min.y - sz.y - 8.0 > screen.min.y;
    let mut at = pos2(r.rect.center().x - sz.x / 2.0, if above { r.rect.min.y - sz.y - 6.0 } else { r.rect.max.y + 6.0 });
    at.x = at.x.clamp(screen.min.x, (screen.max.x - sz.x).max(screen.min.x));
    let b = Rect::from_min_size(at, sz);
    p.rect_filled(b, sz.y / 2.0, Color32::from_rgba_unmultiplied(24, 14, 34, 225));
    p.galley(b.min + vec2(9.0, 5.0), g, Color32::WHITE);
}

/// A row in a panel. Returns true when chosen.
pub fn row(ui: &Ui, r: Rect, ink: Ink, id: impl std::hash::Hash + std::fmt::Debug, label: &str, right: &str, on: bool, glyph: &str) -> bool {
    let t = touch(ui, r, id, label);
    let p = ui.painter();
    if on || t.hover > 0.01 {
        p.rect_filled(r, 12.0, ink.a(if on { 0.15 } else { 0.10 * t.hover.clamp(0.0, 1.0) }));
    }
    let mut x = r.min.x + 12.0;
    if !glyph.is_empty() {
        icon(p, pos2(x + 9.0, r.center().y), glyph, 18.0, ink.full(), on);
        x += 29.0;
    }
    let rw = if right.is_empty() { 0.0 } else { width(p, right, 12.5, 500) + 10.0 };
    line(p, pos2(x, r.center().y), Align2::LEFT_CENTER, label, 14.0, if on { 600 } else { 500 }, ink.full(), r.max.x - x - rw - 12.0);
    if !right.is_empty() {
        text(p, pos2(r.max.x - 12.0, r.center().y), Align2::RIGHT_CENTER, right, 12.5, 500, ink.dim());
    }
    t.r.clicked()
}
/// Pill button drawn as solid ink; for the one main action.
pub fn solid(ui: &Ui, at: Rect, id: &str, glyph: &str, label: &str, fg: Color32, bg: Color32) -> bool {
    let t = touch(ui, at, id, label);
    let r = at.expand(1.5 * t.hover - 2.5 * t.press);
    let p = ui.painter();
    p.rect_filled(r, r.height() / 2.0, bg);
    let w = width(p, label, 14.5, 600);
    let iw = if glyph.is_empty() { 0.0 } else { 24.0 };
    let x = r.center().x - (w + iw) / 2.0;
    if !glyph.is_empty() {
        icon(p, pos2(x + 8.0, r.center().y), glyph, 17.0, fg, true);
    }
    text(p, pos2(x + iw, r.center().y), Align2::LEFT_CENTER, label, 14.5, 600, fg);
    t.r.clicked()
}
/// Slider whose knob is handed back as a drop, so the caller can melt it into its glass.
pub fn slider(ui: &Ui, r: Rect, id: &str, v: &mut f32, lo: f32, hi: f32, ink: Ink, knobs: &mut Vec<Drop>) -> bool {
    let t = sense(ui, r.expand2(vec2(8.0, 9.0)), id, id, Sense::click_and_drag());
    let mut changed = false;
    if let Some(m) = t.r.interact_pointer_pos()
        && t.r.is_pointer_button_down_on()
    {
        let n = lo + ((m.x - r.min.x) / r.width()).clamp(0.0, 1.0) * (hi - lo);
        changed = n != *v;
        *v = n;
    }
    if t.r.has_focus() {
        let d = ui.input(|i| i.num_presses(egui::Key::ArrowRight) as f32 - i.num_presses(egui::Key::ArrowLeft) as f32);
        if d != 0.0 {
            *v = (*v + d * (hi - lo) / 40.0).clamp(lo, hi);
            changed = true;
        }
    }
    let k = ((*v - lo) / (hi - lo)).clamp(0.0, 1.0);
    let h = 5.0 + 2.0 * t.hover;
    let track = Rect::from_center_size(r.center(), vec2(r.width(), h));
    let p = ui.painter();
    let x = r.min.x + 9.0 + (r.width() - 18.0) * k;
    p.rect_filled(track, h / 2.0, ink.a(0.20));
    let from = if lo < 0.0 && hi > 0.0 { r.center().x } else { r.min.x };
    p.rect_filled(Rect::from_x_y_ranges(from.min(x)..=from.max(x), track.y_range()), h / 2.0, ink.a(0.85));
    // the drop stretches along its travel
    let sx = spring(ui.ctx(), Id::unique(("sx", id)), x, 900.0, 38.0);
    let stretch = ((x - sx).abs() * 0.5).min(12.0);
    knobs.push(Drop::pill(Rect::from_center_size(pos2(sx, r.center().y), vec2(20.0 + 5.0 * t.hover + stretch, 16.0 + 3.0 * t.hover - stretch * 0.25))).lift(0.6 + t.press));
    changed
}
pub fn toggle(ui: &Ui, c: Pos2, id: &str, v: &mut bool, ink: Color32, accent: Color32, knobs: &mut Vec<Drop>) -> bool {
    let r = Rect::from_center_size(c, vec2(50.0, 28.0));
    let t = touch(ui, r.expand(5.0), id, id);
    if t.r.clicked() {
        *v = !*v;
    }
    let k = spring(ui.ctx(), Id::unique(("tg", id)), if *v { 1.0 } else { 0.0 }, 520.0, 27.0);
    let a = k.clamp(0.0, 1.0);
    let p = ui.painter();
    p.rect_filled(r, 14.0, fade(ink, 0.22));
    p.rect_filled(r, 14.0, fade(accent, a));
    let stretch = (1.0 - (2.0 * a - 1.0).abs()) * 9.0 + 5.0 * t.press;
    knobs.push(Drop::pill(Rect::from_center_size(pos2(r.min.x + 15.0 + 20.0 * k, c.y), vec2(24.0 + stretch, 23.0 - stretch * 0.2))).lift(1.0));
    t.r.clicked()
}

// ------------------------------------------------------------ pictures

enum Pic {
    Loading,
    Ready(egui::TextureHandle, u64),
    Bad,
}
type Loaded = (String, Option<egui::ColorImage>);
/// Loads cover art off the UI thread and forgets what has not been seen for a while.
pub struct Pictures {
    pub ctx: Context,
    map: HashMap<String, Pic>,
    ask: Sender<String>,
    got: Receiver<Loaded>,
}
impl Pictures {
    pub fn new(ctx: &Context) -> Self {
        let (ask, jobs) = channel::<String>();
        let (done, got) = channel();
        let jobs = Arc::new(Mutex::new(jobs));
        for _ in 0..3 {
            let (jobs, done, ctx) = (jobs.clone(), done.clone(), ctx.clone());
            std::thread::spawn(move || {
                loop {
                    let Ok(p) = jobs.lock().unwrap().recv() else { return };
                    let img = std::fs::read(PathBuf::from(&p)).ok().and_then(|b| image::load_from_memory(&b).ok()).map(|i| {
                        let i = if i.width().max(i.height()) > 1920 { i.thumbnail(1920, 1920) } else { i };
                        let i = i.into_rgba8();
                        egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i)
                    });
                    if done.send((p, img)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Pictures { map: HashMap::new(), ask, got, ctx: ctx.clone() }
    }
    pub fn tick(&mut self, ctx: &Context) {
        for (p, img) in self.got.try_iter().take(6) {
            let v = match img {
                Some(i) => Pic::Ready(ctx.load_texture(&p, i, egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR }), ctx.cumulative_frame_nr()),
                None => Pic::Bad,
            };
            self.map.insert(p, v);
        }
        if self.map.len() > 220 {
            let mut ages: Vec<u64> = self.map.values().filter_map(|p| if let Pic::Ready(_, f) = p { Some(*f) } else { None }).collect();
            ages.sort_unstable();
            let cut = ages.get(ages.len().saturating_sub(120)).copied().unwrap_or(0);
            let now = ctx.cumulative_frame_nr();
            self.map.retain(|_, p| !matches!(p, Pic::Ready(_, f) if *f < cut && *f + 4 < now));
        }
    }
    pub fn forget(&mut self, p: &str) {
        self.map.remove(p);
    }
    pub fn get(&mut self, ctx: &Context, path: &str) -> Option<(egui::TextureId, Vec2)> {
        if path.is_empty() {
            return None;
        }
        match self.map.get_mut(path) {
            Some(Pic::Ready(t, f)) => {
                *f = ctx.cumulative_frame_nr();
                Some((t.id(), t.resolution_vec2()))
            }
            Some(_) => None,
            None => {
                self.map.insert(path.into(), Pic::Loading);
                let _ = self.ask.send(path.into());
                None
            }
        }
    }
    /// Fills `r`, cropping like a poster frame. Returns false while there is nothing to show.
    pub fn cover(&mut self, p: &Painter, r: Rect, radius: f32, path: &str, tint: Color32) -> bool {
        let Some((tex, sz)) = self.get(p.ctx(), path) else { return false };
        // pictures arrive softly
        let a = p.ctx().animate_value_with_time(Id::unique(("pic", path)), 1.0, 0.25);
        let (ra, ia) = (r.width() / r.height(), sz.x / sz.y);
        let uv = if ia > ra { Rect::from_center_size(pos2(0.5, 0.5), vec2(ra / ia, 1.0)) } else { Rect::from_center_size(pos2(0.5, 0.42f32.max(ia / ra / 2.0)), vec2(1.0, ia / ra)) };
        p.add(egui::epaint::RectShape::filled(r, radius, fade(tint, a)).with_texture(tex, uv));
        true
    }
}
/// Soft drop shadow for solid cards.
pub fn shadow(p: &Painter, r: Rect, radius: f32, lift: f32) {
    let s = egui::Shadow { offset: [0, (5.0 + 8.0 * lift) as i8], blur: (16.0 + 18.0 * lift) as u8, spread: 0, color: Color32::from_black_alpha((52.0 + 20.0 * lift) as u8) };
    p.add(s.as_shape(r, radius));
}

/// Room for minimise, maximise and close, flush in the top right corner of the window.
pub const WIN: Vec2 = Vec2::new(138.0, 38.0);
/// One of the three; `n` 0 minimise, 1 maximise, 2 close. It reaches the very edge, so the pointer can be thrown into the corner.
pub fn win_button(ui: &Ui, full: Rect, n: usize, glyph: &str, tip: &str, ink: Ink, key: &str) -> bool {
    let a = Rect::from_min_size(egui::pos2(full.max.x - WIN.x + 46.0 * n as f32, full.min.y), vec2(46.0, WIN.y));
    let t = touch(ui, a, ("win", key, n), tip);
    let h = t.hover.clamp(0.0, 1.0);
    let lit = Rect::from_min_max(egui::pos2(a.min.x + if n == 0 { 0.0 } else { 2.0 }, a.min.y - 20.0), egui::pos2(if n == 2 { a.max.x + 20.0 } else { a.max.x - 2.0 }, a.max.y - 3.0));
    let k = ink.1;
    ui.painter().rect_filled(lit, 14.0, if n == 2 { Color32::from_rgba_unmultiplied(214, 62, 72, (255.0 * h * k) as u8) } else { ink.a(0.13 * h) });
    let c = if n == 2 && h > 0.5 { Color32::WHITE.gamma_multiply(k) } else { ink.full() };
    icon(ui.painter(), egui::pos2(a.center().x, a.min.y + 18.0), glyph, 15.0 - 1.5 * t.press, c, false);
    tooltip(ui, &t.r, tip);
    t.r.clicked()
}
