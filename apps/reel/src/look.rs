//! What is behind everything: which background, its colour, and how it answers the pointer. Shared with Stow.
use crate::glass::{Drop, Fx, Ink, Room, spring};
use crate::ui::*;
use eframe::egui::{self, Align2, Color32, Id, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

pub const BACKS: [&str; 9] = ["Ribbon", "Aurora", "Silk", "Stars", "Water", "Lava", "Glow", "Dots", "None"];
/// Chosen colours, by hue. Empty means the theme's own.
pub const COLOURS: [(&str, u32); 9] =
    [("Rose", 0xFF5C8A), ("Red", 0xFF5246), ("Orange", 0xFF9340), ("Gold", 0xF5C542), ("Green", 0x4CD68A), ("Teal", 0x35D0D0), ("Blue", 0x4C9BFF), ("Violet", 0x9B7BFF), ("White", 0xE8ECF6)];

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Back {
    pub kind: String,
    /// "" for the theme's, or one of COLOURS
    pub colour: String,
    pub accent: String,
    pub speed: f32,
    pub strength: f32,
    /// answers the pointer
    pub react: bool,
    /// how large everything is drawn
    pub size: f32,
}
impl Default for Back {
    fn default() -> Self {
        Back { kind: "Ribbon".into(), colour: String::new(), accent: String::new(), speed: 1.0, strength: 0.8, react: true, size: 1.0 }
    }
}
/// One frame's worth of all that, for the shader.
#[derive(Clone, Copy, PartialEq)]
pub struct Scene {
    pub kind: i32,
    pub at: [f32; 2],
    pub react: f32,
    pub rings: [[f32; 4]; 10],
    pub glow: [f32; 3],
    pub glow2: [f32; 3],
    pub light: [f32; 3],
}
fn hex(name: &str) -> Option<[f32; 3]> {
    COLOURS.iter().find(|c| c.0 == name).map(|c| [16, 8, 0].map(|s| (c.1 >> s & 255) as f32 / 255.0))
}
fn blend(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}
/// The same colour a little way around the wheel.
fn turn(c: [f32; 3], by: f32) -> [f32; 3] {
    let mut h = egui::ecolor::Hsva::from_rgb(c);
    h.h = (h.h + by).rem_euclid(1.0);
    h.to_rgb()
}
impl Back {
    pub fn number(&self) -> i32 {
        BACKS.iter().position(|b| *b == self.kind).unwrap_or(0) as i32
    }
    /// The theme with this accent and these walls.
    pub fn dress(&self, mut t: Theme) -> Theme {
        if let Some(c) = hex(&self.accent) {
            let c = if t.room.dark > 0.5 { blend(c, [1.0; 3], 0.12) } else { blend(c, [0.0; 3], 0.45) };
            t.accent = Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8);
        }
        t.room = self.scene(&t).0;
        t
    }
    /// The room and the lights in it. `theme` is the plain one: the accent has nothing to do with the background.
    pub fn scene(&self, theme: &Theme) -> (Room, Scene) {
        let mut room = theme.room;
        let dark = room.dark > 0.5;
        let own = hex(&self.colour);
        let base = own.unwrap_or(match theme.name {
            "Orchid" => [0.74, 0.40, 0.86],
            "Lagoon" => [0.10, 0.66, 0.74],
            "Ember" => [1.0, 0.50, 0.24],
            "Midnight" => [0.50, 0.40, 1.0],
            "Graphite" => [0.56, 0.64, 0.80],
            _ => [0.42, 0.52, 0.86],
        });
        let by = if own.is_some() { 0.045 } else { 0.10 };
        let glow = if dark { base } else { blend(base, room.c1, 0.25) };
        let glow2 = if dark { turn(base, by) } else { blend(turn(base, by), [1.0; 3], 0.35) };
        let mut light = [1.0; 3];
        if let Some(c) = own {
            light = blend([1.0; 3], c, 0.62);
            let black = room.c1.iter().sum::<f32>() < 0.04;
            let k = if black { 0.03 } else if dark { 0.22 } else { 0.42 };
            for v in [&mut room.c0, &mut room.c1, &mut room.c2] {
                *v = blend(*v, if dark { blend([0.0; 3], c, 0.5) } else { c }, if black { 0.0 } else { k });
            }
            if black {
                room.c2 = blend(room.c2, c, k);
            }
        }
        (room, Scene { kind: self.number(), at: [0.0; 2], react: 0.0, rings: [[0.0; 4]; 10], glow, glow2, light })
    }
}
/// The pointer, as the background sees it: trailing a little, leaving rings.
#[derive(Default)]
pub struct Stir {
    at: Vec2,
    pull: Vec2,
    react: f32,
    rings: Vec<[f32; 4]>,
    last: Vec2,
    was: Option<f64>,
}
impl Stir {
    /// Moves on by one frame and fills in `s`. Asks for another frame only while something still moves.
    pub fn tick(&mut self, ctx: &egui::Context, back: &Back, quiet: bool, s: &mut Scene) {
        let full = ctx.content_rect();
        let now = ctx.time();
        let dt = (now - self.was.replace(now).unwrap_or(now)).clamp(0.0, 0.05) as f32;
        let (pos, down) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.any_pressed()));
        let on = back.react && !quiet && s.kind != 8;
        let to = pos.map(|p| vec2((p.x - full.center().x) / full.height().max(1.0), (full.center().y - p.y) / full.height().max(1.0)));
        if let Some(to) = to.filter(|_| on) {
            if self.react < 0.01 {
                (self.at, self.pull, self.last) = (to, Vec2::ZERO, to);
            }
            // a soft spring: the light has weight
            let k = (dt * 9.0).min(1.0);
            self.at += (to - self.at) * k;
            let wet = s.kind == 4;
            if (wet || s.kind == 7) && down {
                self.ring(to, 1.0);
            } else if wet && (to - self.last).length() > 0.075 {
                self.ring(to, 0.30);
            }
            if (to - self.at).length() > 0.0015 {
                ctx.request_repaint_after(std::time::Duration::from_millis(15));
            }
        }
        let want = if on && to.is_some() { 1.0 } else { 0.0 };
        self.react += (want - self.react) * (dt * 5.0).min(1.0);
        if (want - self.react).abs() > 0.01 {
            ctx.request_repaint_after(std::time::Duration::from_millis(15));
        }
        self.rings.iter_mut().for_each(|r| r[2] += dt);
        self.rings.retain(|r| r[2] < 4.0);
        if !self.rings.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(15));
        }
        s.at = [self.at.x, self.at.y];
        s.react = self.react;
        for (to, r) in s.rings.iter_mut().zip(&self.rings) {
            *to = *r;
        }
    }
    fn ring(&mut self, at: Vec2, strength: f32) {
        self.last = at;
        if self.rings.len() >= 10 {
            self.rings.remove(0);
        }
        self.rings.push([at.x, at.y, 0.0, strength]);
    }
}

// ------------------------------------------------------------ choosing

fn cols(w: f32) -> usize {
    if w < 460.0 {
        3
    } else if w < 800.0 {
        5
    } else {
        9
    }
}
const TILE: f32 = 92.0;
pub fn backs_height(w: f32) -> f32 {
    BACKS.len().div_ceil(cols(w)) as f32 * (TILE + 12.0) - 12.0
}
/// The backgrounds, each one alive in a little window of its own.
pub fn back_tiles(ui: &Ui, fx: &Fx, r: Rect, back: &mut Back, theme: &Theme, ink: Color32, time: f64) -> bool {
    let n = cols(r.width());
    let gap = 12.0;
    let w = (r.width() - gap * (n - 1) as f32) / n as f32;
    let p = ui.painter();
    let mut hit = false;
    for (i, name) in BACKS.into_iter().enumerate() {
        let q = Rect::from_min_size(pos2(r.min.x + (w + gap) * (i % n) as f32, r.min.y + (TILE + gap) * (i / n) as f32), vec2(w, TILE));
        let t = touch(ui, q, ("back", i), name);
        let pic = Rect::from_min_max(q.min, pos2(q.max.x, q.max.y - 24.0)).expand(1.5 * t.hover - 2.0 * t.press);
        let on = back.number() == i as i32;
        let (room, mut s) = Back { kind: name.into(), ..back.clone() }.scene(theme);
        // each tile is stirred by the pointer over it
        if let Some(m) = ui.ctx().pointer_latest_pos().filter(|m| back.react && pic.contains(*m)) {
            s.at = [(m.x - pic.center().x) / pic.height(), (pic.center().y - m.y) / pic.height()];
            s.react = 1.0;
        }
        let rad = 14.0;
        if ui.is_rect_visible(pic) {
            fx.paint_tile(p, pic, rad, room, s, time);
        }
        p.rect_stroke(pic, rad, Stroke::new(1.0, Color32::from_white_alpha(if theme.room.dark > 0.5 { 40 } else { 100 })), StrokeKind::Inside);
        let k = spring(ui.ctx(), Id::unique(("backon", i)), on as u8 as f32, 420.0, 26.0).clamp(0.0, 1.1);
        if k > 0.01 {
            p.rect_stroke(pic.expand(1.0 + 2.5 * k), rad + 3.0, Stroke::new(2.0, fade(ink, k)), StrokeKind::Outside);
        }
        text(p, pos2(q.center().x, q.max.y - 7.0), Align2::CENTER_CENTER, name, 12.5, if on { 700 } else { 500 }, fade(ink, if on { 1.0 } else { 0.78 }));
        if t.r.clicked() {
            back.kind = name.into();
            hit = true;
        }
    }
    hit
}
/// The theme's own colour, then the others. `right` is where the row ends.
pub fn colour_row(ui: &Ui, right: egui::Pos2, id: &str, now: &mut String, own: Color32, ink: Color32) -> bool {
    let step = 31.0;
    let mut hit = false;
    for i in 0..=COLOURS.len() {
        let (name, key, c) = match i {
            0 => ("The theme's", "", own),
            _ => {
                let (n, h) = COLOURS[i - 1];
                (n, n, Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8))
            }
        };
        let at = pos2(right.x - 12.0 - step * (COLOURS.len() - i) as f32, right.y);
        let t = touch(ui, Rect::from_center_size(at, Vec2::splat(step)), (id, i), name);
        let p = ui.painter();
        let on = *now == key;
        let r = 9.5 + 1.5 * t.hover - t.press;
        if i == 0 {
            // two halves: whatever the theme says
            p.circle_filled(at, r, c);
            p.circle_stroke(at, r - 3.0, Stroke::new(1.6, Color32::from_white_alpha(170)));
        } else {
            p.circle_filled(at, r, c);
        }
        p.circle_stroke(at, r, Stroke::new(1.0, Color32::from_white_alpha(60)));
        if on {
            p.circle_stroke(at, r + 3.5, Stroke::new(2.0, ink));
        }
        tooltip(ui, &t.r, name);
        if t.r.clicked() {
            *now = key.into();
            hit = true;
        }
    }
    hit
}
/// Rows this needs in a settings group, in pixels.
pub fn height(w: f32, row: f32) -> f32 {
    backs_height(w) + 22.0 + row * 7.0
}
/// Everything about the background, in a settings group. Returns whether anything changed.
#[allow(clippy::too_many_arguments)]
pub fn settings(ui: &Ui, fx: &Fx, r: Rect, y: &mut f32, row: f32, back: &mut Back, moving: &mut bool, theme: &Theme, ink: Ink, accent: Color32, knobs: &mut Vec<Drop>, time: f64) -> bool {
    let was = (back.clone(), *moving);
    let tiles = Rect::from_min_size(pos2(r.min.x + 26.0, *y + 10.0), vec2(r.width() - 52.0, backs_height(r.width() - 52.0)));
    back_tiles(ui, fx, tiles, back, theme, ink.full(), time);
    *y = tiles.max.y + 12.0;
    let p = ui.painter();
    let label = |y: f32, s: &str| line(p, pos2(r.min.x + 26.0, y + row / 2.0), Align2::LEFT_CENTER, s, 15.0, 500, ink.full(), r.width() - 330.0);
    let (_, s) = Back { colour: String::new(), ..back.clone() }.scene(theme);
    let own = Color32::from_rgb((s.glow[0] * 255.0) as u8, (s.glow[1] * 255.0) as u8, (s.glow[2] * 255.0) as u8);
    label(*y, "Background colour");
    colour_row(ui, pos2(r.max.x - 26.0, *y + row / 2.0), "backcolour", &mut back.colour, own, ink.full());
    *y += row;
    label(*y, "Accent colour");
    colour_row(ui, pos2(r.max.x - 26.0, *y + row / 2.0), "accent", &mut back.accent, theme.accent, ink.full());
    *y += row;
    for (name, v, lo, hi) in [("Background strength", &mut back.strength, 0.0, 1.0), ("Background speed", &mut back.speed, 0.0, 3.0), ("Size of everything", &mut back.size, 0.8, 1.5)] {
        label(*y, name);
        let c = *y + row / 2.0;
        let mid = Rect::from_min_max(pos2(r.max.x - 250.0, c - 8.0), pos2(r.max.x - 84.0, c + 8.0));
        let mut now;
        // the size of the window's contents cannot follow the pointer that is setting it
        if name == "Size of everything" {
            let id = Id::unique("sizing");
            now = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(*v);
            slider(ui, mid, name, &mut now, lo, hi, ink, knobs);
            now = (now * 20.0).round() / 20.0;
            if ui.input(|i| i.pointer.any_down()) {
                ui.ctx().data_mut(|d| d.insert_temp(id, now));
            } else {
                ui.ctx().data_mut(|d| d.remove::<f32>(id));
                *v = now;
            }
        } else {
            slider(ui, mid, name, v, lo, hi, ink, knobs);
            now = *v;
        }
        text(p, pos2(r.max.x - 28.0, c), Align2::RIGHT_CENTER, &format!("{:.0}%", now * 100.0), 13.5, 600, ink.full());
        *y += row;
    }
    label(*y, "Background moves");
    toggle(ui, pos2(r.max.x - 50.0, *y + row / 2.0), "moves", moving, ink.full(), accent, knobs);
    *y += row;
    label(*y, "Background follows the pointer");
    toggle(ui, pos2(r.max.x - 50.0, *y + row / 2.0), "follows", &mut back.react, ink.full(), accent, knobs);
    *y += row;
    was != (back.clone(), *moving)
}
