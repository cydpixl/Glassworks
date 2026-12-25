//! The settings, and the rows both they and the panels are made of.
use crate::app::{App, Picked, on};
use crate::glass::{Drop, Fx, Glass, Ink};
use crate::hub::Hub;
use crate::system;
use crate::ui::*;
use crate::view::field;
use eframe::egui::{self, Align2, Color32, Id, Rect, Sense, Ui, Vec2, pos2, vec2};

pub struct Set {
    pub r: Rect,
    pub y: f32,
    pub ink: Ink,
    pub accent: Color32,
    pub knobs: Vec<Drop>,
    /// in a panel beside the picture: sliders go below their names
    pub small: bool,
}
const ROW: f32 = 50.0;
impl Set {
    fn pad(&self) -> f32 {
        if self.small { 4.0 } else { 26.0 }
    }
    fn tall(&self) -> f32 {
        if self.small { 44.0 } else { ROW }
    }
    fn label(&self, ui: &Ui, l: &str, room: f32) {
        line(ui.painter(), pos2(self.r.min.x + self.pad(), self.y + self.tall() / 2.0), Align2::LEFT_CENTER, l, if self.small { 14.0 } else { 15.0 }, 500, self.ink.full(), self.r.width() - self.pad() * 2.0 - room);
    }
    pub fn head(&mut self, ui: &Ui, l: &str) {
        text(ui.painter(), pos2(self.r.min.x + self.pad(), self.y + 26.0), Align2::LEFT_CENTER, l, 15.0, 700, self.ink.full());
        self.y += 46.0;
    }
    pub fn switch(&mut self, ui: &Ui, l: &str, v: &mut bool) -> bool {
        self.label(ui, l, 70.0);
        let hit = toggle(ui, pos2(self.r.max.x - self.pad() - 24.0, self.y + self.tall() / 2.0), l, v, self.ink.full(), fade(self.accent, self.ink.1), &mut self.knobs);
        self.y += self.tall();
        hit
    }
    pub fn slide(&mut self, ui: &Ui, l: &str, v: &mut f32, lo: f32, hi: f32, show: &str) -> bool {
        if self.small {
            let (x0, x1) = (self.r.min.x + 4.0, self.r.max.x - 4.0);
            text(ui.painter(), pos2(x0, self.y + 14.0), Align2::LEFT_CENTER, l, 14.0, 500, self.ink.full());
            text(ui.painter(), pos2(x1, self.y + 14.0), Align2::RIGHT_CENTER, show, 13.0, 600, self.ink.dim());
            let r = Rect::from_min_max(pos2(x0, self.y + 28.0), pos2(x1, self.y + 44.0));
            let hit = slider(ui, r, l, v, lo, hi, self.ink, &mut self.knobs);
            self.y += 54.0;
            return hit;
        }
        self.label(ui, l, 260.0);
        let c = self.y + ROW / 2.0;
        let hit = slider(ui, Rect::from_min_max(pos2(self.r.max.x - 250.0, c - 8.0), pos2(self.r.max.x - 84.0, c + 8.0)), l, v, lo, hi, self.ink, &mut self.knobs);
        text(ui.painter(), pos2(self.r.max.x - 28.0, c), Align2::RIGHT_CENTER, show, 13.5, 600, self.ink.full());
        self.y += ROW;
        hit
    }
    /// One of a few; returns the one that was picked. Without a name it takes the whole row.
    pub fn choose(&mut self, ui: &Ui, l: &str, names: &[&str], now: usize) -> Option<usize> {
        self.label(ui, l, 200.0);
        let p = ui.painter();
        let mut w: Vec<f32> = names.iter().map(|n| width(p, n, 13.0, 600) + 22.0).collect();
        if l.is_empty() {
            let more = (self.r.width() - 6.0 - w.iter().sum::<f32>()) / w.len() as f32;
            w.iter_mut().for_each(|w| *w += more);
        }
        let end = self.r.max.x - if self.small { 3.0 } else { 24.0 };
        let mut x = end - w.iter().sum::<f32>();
        let mid = self.y + self.tall() / 2.0;
        p.rect_filled(Rect::from_min_max(pos2(x - 3.0, mid - 17.0), pos2(end + 3.0, mid + 17.0)), 17.0, self.ink.a(0.10));
        let mut hit = None;
        for (i, n) in names.iter().enumerate() {
            let q = Rect::from_min_size(pos2(x, mid - 14.0), vec2(w[i], 28.0));
            x += w[i];
            let t = touch(ui, q, (l, i, names[0]), n);
            p.rect_filled(q, 14.0, if i == now { fade(self.accent, self.ink.1) } else { self.ink.a(0.10 * t.hover.clamp(0.0, 1.0)) });
            text(p, q.center(), Align2::CENTER_CENTER, n, 13.0, 600, if i == now { fade(on(self.accent), self.ink.1) } else { self.ink.full() });
            if t.r.clicked() {
                hit = Some(i);
            }
        }
        self.y += self.tall();
        hit
    }
    pub fn button(&mut self, ui: &Ui, l: &str, b: &str) -> bool {
        let w = width(ui.painter(), b, 14.0, 600) + 34.0;
        self.label(ui, l, w + 10.0);
        let r = Rect::from_min_size(pos2(self.r.max.x - self.pad() - w + 2.0, self.y + (self.tall() - 36.0) / 2.0), vec2(w, 36.0));
        let t = touch(ui, r, (l, b), b);
        ui.painter().rect_filled(r.expand(1.5 * t.hover - 2.0 * t.press), 19.0, self.ink.a(0.13 + 0.09 * t.hover.clamp(0.0, 1.0)));
        text(ui.painter(), r.center(), Align2::CENTER_CENTER, b, 14.0, 600, self.ink.full());
        self.y += self.tall();
        t.r.clicked()
    }
    /// The knobs, all in one piece of glass on top.
    pub fn finish(&mut self, ui: &Ui, fx: &Fx, key: &str, alpha: f32) {
        let k = std::mem::take(&mut self.knobs);
        if !k.is_empty() {
            let mut g = Glass::clear(k).merge(1.0).alpha(alpha);
            (g.bevel, g.thick, g.blur, g.calm, g.shadow) = (10.0, 8.0, 0.0, 0.0, 0.8);
            g.tint = [1.0, 1.0, 1.0, 0.45];
            g.paint(ui.painter(), fx, &format!("{key}-k"));
        }
    }
}
fn theme_height(w: f32) -> f32 {
    if w < 460.0 { 218.0 } else { 102.0 }
}
#[allow(clippy::too_many_arguments)]
fn group(a: &mut App, h: &mut Hub, ui: &mut Ui, area: Rect, title: &str, rows: f32, f: impl FnOnce(&mut App, &mut Hub, &mut Ui, &mut Set)) {
    let w = (area.width() - 56.0).min(760.0);
    let x = area.min.x + (area.width() - w) / 2.0;
    let (r, _) = ui.allocate_exact_size(vec2(area.width(), rows * ROW + 82.0), Sense::hover());
    text(ui.painter(), pos2(x + 8.0, r.min.y + 28.0), Align2::LEFT_CENTER, title, 19.0, 700, a.ink());
    let g = Rect::from_min_size(pos2(x, r.min.y + 48.0), vec2(w, rows * ROW + 20.0));
    if !ui.is_rect_visible(g.expand(40.0)) {
        return;
    }
    let ink = Glass::sheet(vec![Drop::new(g, 34.0)]).paint(ui.painter(), &a.fx, title);
    let mut s = Set { r: g, y: g.min.y + 10.0, ink, accent: a.theme.accent, knobs: vec![], small: false };
    f(a, h, ui, &mut s);
    s.finish(ui, &a.fx, title, 1.0);
}
pub fn show(a: &mut App, h: &mut Hub, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let bar = Rect::from_min_max(pos2(area.max.x - 12.0, area.min.y + 60.0), pos2(area.max.x, area.max.y - 14.0));
    let mut page = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("setpage"));
    page.set_clip_rect(area);
    let out = egui::ScrollArea::vertical().scroll_bar_rect(bar).id_salt("settings").auto_shrink([false, false]).show(&mut page, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.add_space(54.0);
        group(a, h, ui, area, "Webcam", 6.0, |a, h, ui, g| {
            // its name in every program's list
            g.label(ui, "Name", 240.0);
            let q = Rect::from_min_size(pos2(g.r.max.x - 240.0, g.y + 7.0), vec2(216.0, 36.0));
            ui.painter().rect_filled(q, 18.0, g.ink.a(0.12));
            let id = Id::unique("camname");
            let mut n = ctx.data(|d| d.get_temp::<String>(id)).unwrap_or(h.cfg.webcam.clone());
            let r = field(ui, q.shrink2(vec2(16.0, 0.0)), "webcamname", &mut n, "Glint", g.ink, 14.5);
            if r.lost_focus() {
                let new: String = n.trim().chars().filter(|c| !c.is_control()).take(30).collect();
                let old = std::mem::replace(&mut h.cfg.webcam, if new.is_empty() { "Glint".into() } else { new });
                if old != h.cfg.webcam && !crate::testing() && system::webcam_ready() {
                    system::show_webcam(h.cfg.webcam.clone(), Some(old));
                }
                ctx.data_mut(|d| d.remove::<String>(id));
            } else if r.has_focus() {
                ctx.data_mut(|d| d.insert_temp(id, n));
            }
            g.y += ROW;
            if a.webcam_ready {
                g.label(ui, "In Windows", 40.0);
                icon(ui.painter(), pos2(g.r.max.x - 40.0, g.y + ROW / 2.0), ic::CHECK_CIRCLE, 22.0, g.ink.full(), true);
                g.y += ROW;
            } else if g.button(ui, "In Windows", if a.installing { "One moment" } else { "Add" }) && !a.installing && !crate::testing() {
                a.install(h, &ctx);
            }
            g.switch(ui, "Open when the phone connects", &mut h.cfg.open_on_phone);
            g.switch(ui, "Open when a program uses the webcam", &mut h.cfg.open_on_use);
            g.switch(ui, "Tell me when a program waits for the phone", &mut h.cfg.tell);
            if g.button(ui, "Phones that know this PC", "Forget them all") {
                h.new_code();
                h.cfg.phones.clear();
                h.tell("Scan again to connect", false);
            }
        });
        group(a, h, ui, area, "Photos and films", 3.0, |a, h, ui, g| {
            let hwnd = a.hwnd;
            let f = h.cfg.folder();
            if g.button(ui, &format!("Kept in {}", f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), "Change") {
                a.later(&ctx, move || system::pick(hwnd, true).map(Picked::Folder));
            }
            g.switch(ui, "Count to three before a photo", &mut h.cfg.count);
            g.switch(ui, "Microphone in films", &mut h.cfg.sound);
        });
        group(a, h, ui, area, "Shortcuts everywhere in Windows", system::ACTS.len() as f32, |a, h, ui, g| {
            for (key, name) in system::ACTS {
                let now = h.cfg.keys.get(key).map(|k| system::key_name(*k)).unwrap_or("None".into());
                let wait = a.keying == Some(key);
                if g.button(ui, name, if wait { "Press the keys" } else { &now }) {
                    a.keying = (!wait).then_some(key);
                }
            }
        });
        let tiles = theme_height((area.width() - 56.0).min(760.0) - 52.0);
        group(a, h, ui, area, "Look", (18.0 + tiles) / ROW + 1.0, |a, h, ui, g| {
            let v = format!("{:.0}%", h.cfg.glass * 100.0);
            g.slide(ui, "Liquid glass", &mut h.cfg.glass, 0.0, 1.0, &v);
            crate::glass::set_liquid(h.cfg.glass);
            let q = Rect::from_min_size(pos2(g.r.min.x + 26.0, g.y + 8.0), vec2(g.r.width() - 52.0, theme_height(g.r.width() - 52.0)));
            if let Some(n) = theme_row(ui, &a.fx, &h.cfg.back, q, &h.cfg.theme, g.ink.full(), "set") {
                a.wear(h, &ctx, n);
            }
        });
        let w = (area.width() - 56.0).min(760.0) - 52.0;
        group(a, h, ui, area, "Background", crate::look::height(w, ROW) / ROW, |a, h, ui, g| {
            let plain = theme(&h.cfg.theme);
            if crate::look::settings(ui, &a.fx, g.r, &mut g.y, ROW, &mut h.cfg.back, &mut h.cfg.motion, &plain, g.ink, g.accent, &mut g.knobs, a.room_time) {
                a.energy = 1.0;
                a.redress(h, &ctx);
            }
        });
        group(a, h, ui, area, "This app", 5.0, |a, h, ui, g| {
            if g.switch(ui, "Stay on top", &mut h.cfg.on_top) {
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if h.cfg.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
            }
            if g.switch(ui, "Icon by the clock", &mut h.cfg.tray) && !crate::testing() {
                system::desk_tray(h.cfg.tray, "Glint");
            }
            g.switch(ui, "Stay ready in the background", &mut h.cfg.stay);
            if g.switch(ui, "Start with Windows", &mut h.cfg.autostart) && !crate::testing() {
                system::autostart(h.cfg.autostart);
            }
            if g.button(ui, "Quit Glint completely", "Quit") {
                a.ask_leave = true;
            }
        });
        let (r, _) = ui.allocate_exact_size(vec2(area.width(), 70.0), Sense::hover());
        text(ui.painter(), r.center(), Align2::CENTER_CENTER, concat!("Glint ", env!("CARGO_PKG_VERSION")), 12.5, 500, fade(a.ink(), 0.75));
    });
    // what scrolls away dissolves before it reaches the glass at the top
    let s = (out.state.unclamped_offset().y / 60.0).clamp(0.0, 1.0);
    if s > 0.0 {
        let r = a.theme.room.c0.map(|c| (c * 255.0) as u8);
        let mut m = egui::Mesh::default();
        for (y, k) in [(0.0, 0.96), (40.0, 0.88), (62.0, 0.5), (84.0, 0.0)] {
            for x in [area.min.x, area.max.x] {
                m.colored_vertex(pos2(x, y), Color32::from_rgb(r[0], r[1], r[2]).gamma_multiply(k * s));
            }
        }
        for i in [0, 2, 4] {
            m.add_triangle(i, i + 1, i + 2);
            m.add_triangle(i + 1, i + 3, i + 2);
        }
        ui.painter().add(m);
    }
}
