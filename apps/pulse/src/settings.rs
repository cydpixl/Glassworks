//! The first start and the settings.
use crate::app::{App, Sheet};
use crate::chrome::{TOP, on_accent, shield};
use crate::glass::{Drop, Glass, Ink};
use crate::pages::{bar, enter_page};
use crate::system;
use crate::ui::*;
use eframe::egui::{self, Align2, Color32, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

fn theme_height(w: f32) -> f32 {
    if w < 460.0 { 218.0 } else { 102.0 }
}

/// The first start: the name, and which look to wear. Everything behind it changes as you choose.
pub fn welcome(a: &mut App, ui: &mut Ui, full: Rect) {
    let ctx = ui.ctx().clone();
    shield(ui, full, "welcome");
    let now = ctx.time();
    let born = ctx.data_mut(|d| *d.get_temp_mut_or(Id::unique("welcomeborn"), now));
    let age = (ctx.time() - born) as f32;
    let part = |from: f32| {
        let k = ((age - from) / 0.55).clamp(0.0, 1.0);
        1.0 - (1.0 - k).powi(3)
    };
    if age < 1.8 {
        ctx.request_repaint();
    }
    let ink = a.ink();
    let w = (full.width() - 80.0).min(860.0);
    let tiles = if w < 460.0 { 260.0 } else { (w / 6.0) * 0.86 + 24.0 };
    let backs = crate::look::backs_height(w) + 34.0;
    let backs = if full.height() > 560.0 + tiles + backs { backs } else { 0.0 };
    let h = 96.0 + 74.0 + 40.0 + tiles + 40.0 + backs + 34.0 + 40.0 + 48.0;
    let mut y = full.center().y - h / 2.0;
    let x = full.center().x;
    // the mark rises first, the rest follows
    let k = part(0.0);
    let logo = a.logo.get_or_insert_with(|| logo(&ctx)).id();
    let size = 96.0 * (0.8 + 0.2 * k);
    ui.painter().image(logo, Rect::from_center_size(pos2(x, y + 48.0 + 40.0 * (1.0 - part(0.35))), Vec2::splat(size)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), fade(Color32::WHITE, k));
    y += 96.0;
    let k = part(0.35);
    text(ui.painter(), pos2(x, y + 40.0 + 12.0 * (1.0 - k)), Align2::CENTER_CENTER, "Pulse", 46.0, 700, fade(ink, k));
    y += 74.0;
    text(ui.painter(), pos2(x, y + 14.0 + 12.0 * (1.0 - k)), Align2::CENTER_CENTER, "Choose your look", 16.0, 500, fade(ink, 0.75 * k));
    y += 40.0;
    let k = part(0.55);
    if k > 0.02 {
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(full).id_salt("welcometiles"));
        c.set_opacity(k);
        let r = Rect::from_min_size(pos2(x - w / 2.0, y + 18.0 * (1.0 - k)), vec2(w, tiles));
        if let Some(n) = theme_row(&c, &a.fx, &a.cfg.back, r, &a.cfg.theme, ink, "welcome") {
            a.wear(&ctx, n);
        }
        y += tiles + 34.0;
        if backs > 0.0 {
            let r = Rect::from_min_size(pos2(x - w / 2.0, y), vec2(w, backs - 34.0));
            let plain = theme(&a.cfg.theme);
            crate::look::back_tiles(&c, &a.fx, r, &mut a.cfg.back, &plain, ink, a.room_time);
            y += backs;
        }
        y += 6.0;
        let r = Rect::from_center_size(pos2(x, y + 17.0), vec2(420.0f32.min(w), 46.0));
        let glass = Glass::sheet(vec![Drop::pill(r)]).alpha(k).paint(c.painter(), &a.fx, "welcomeglass");
        text(c.painter(), pos2(r.min.x + 24.0, r.center().y), Align2::LEFT_CENTER, "Glass", 14.5, 600, glass.full());
        let mut knobs = vec![];
        slider(&c, Rect::from_min_max(pos2(r.min.x + 90.0, r.center().y - 8.0), pos2(r.max.x - 28.0, r.center().y + 8.0)), "welcomewet", &mut a.cfg.glass, 0.0, 1.0, glass, &mut knobs);
        crate::glass::set_liquid(a.cfg.glass);
        let mut g = Glass::clear(knobs).merge(1.0).alpha(k);
        (g.bevel, g.thick, g.blur, g.calm, g.shadow) = (10.0, 8.0, 0.0, 0.0, 0.8);
        g.tint = [1.0, 1.0, 1.0, 0.45];
        g.paint(c.painter(), &a.fx, "welcomeknob");
        y += 34.0 + 40.0;
        let b = Rect::from_center_size(pos2(x, y + 24.0), vec2(170.0, 48.0));
        if solid(&c, b, "welcomego", "", "Start", on_accent(a), a.theme().accent) || ctx.input(|i| i.key_pressed(Key::Enter)) && age > 0.8 {
            a.cfg.welcomed = true;
        }
    }
}
fn logo(ctx: &egui::Context) -> egui::TextureHandle {
    let i = image::load_from_memory(include_bytes!("../assets/icon-512.png")).map(|i| i.into_rgba8()).unwrap_or_default();
    let i = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i);
    ctx.load_texture("logo", i, egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR })
}

struct Set<'a> {
    ui: &'a Ui,
    r: Rect,
    y: f32,
    ink: Ink,
    accent: Color32,
    knobs: Vec<Drop>,
}
const ROW: f32 = 50.0;
impl Set<'_> {
    fn label(&self, l: &str, room: f32) {
        line(self.ui.painter(), pos2(self.r.min.x + 26.0, self.y + ROW / 2.0), Align2::LEFT_CENTER, l, 15.0, 500, self.ink.full(), self.r.width() - 52.0 - room);
    }
    fn switch(&mut self, l: &str, v: &mut bool) -> bool {
        self.label(l, 70.0);
        let hit = toggle(self.ui, pos2(self.r.max.x - 50.0, self.y + ROW / 2.0), l, v, self.ink.full(), self.accent, &mut self.knobs);
        self.y += ROW;
        hit
    }
    fn slide(&mut self, l: &str, v: &mut f32, lo: f32, hi: f32, show: &str) -> bool {
        self.label(l, 260.0);
        let r = Rect::from_min_max(pos2(self.r.max.x - 250.0, self.y + ROW / 2.0 - 8.0), pos2(self.r.max.x - 84.0, self.y + ROW / 2.0 + 8.0));
        let hit = slider(self.ui, r, l, v, lo, hi, self.ink, &mut self.knobs);
        text(self.ui.painter(), pos2(self.r.max.x - 28.0, self.y + ROW / 2.0), Align2::RIGHT_CENTER, show, 13.5, 600, self.ink.full());
        self.y += ROW;
        hit
    }
    /// One of a few; returns the one that was picked.
    fn choose(&mut self, l: &str, names: &[&str], on: usize) -> Option<usize> {
        self.label(l, 340.0);
        let p = self.ui.painter();
        let w: Vec<f32> = names.iter().map(|n| width(p, n, 13.0, 600) + 24.0).collect();
        let mut x = self.r.max.x - 24.0 - w.iter().sum::<f32>();
        let mid = self.y + ROW / 2.0;
        p.rect_filled(Rect::from_min_max(pos2(x - 3.0, mid - 17.0), pos2(self.r.max.x - 21.0, mid + 17.0)), 17.0, self.ink.a(0.10));
        let mut hit = None;
        for (i, n) in names.iter().enumerate() {
            let q = Rect::from_min_size(pos2(x, mid - 14.0), vec2(w[i], 28.0));
            x += w[i];
            let t = touch(self.ui, q, (l, i), n);
            if i == on {
                p.rect_filled(q, 14.0, self.accent);
            } else {
                p.rect_filled(q, 14.0, self.ink.a(0.10 * t.hover.clamp(0.0, 1.0)));
            }
            let c = if i == on { if self.accent.r() as u32 + self.accent.g() as u32 + self.accent.b() as u32 > 420 { Color32::from_rgb(16, 14, 22) } else { Color32::WHITE } } else { self.ink.full() };
            text(p, q.center(), Align2::CENTER_CENTER, n, 13.0, 600, c);
            if t.r.clicked() {
                hit = Some(i);
            }
        }
        self.y += ROW;
        hit
    }
    fn button(&mut self, l: &str, b: &str) -> bool {
        let w = width(self.ui.painter(), b, 14.0, 600) + 34.0;
        self.label(l, w + 10.0);
        let r = Rect::from_min_size(pos2(self.r.max.x - 24.0 - w, self.y + (ROW - 36.0) / 2.0), vec2(w, 36.0));
        let t = touch(self.ui, r, (l, b), b);
        self.ui.painter().rect_filled(r.expand(1.5 * t.hover - 2.0 * t.press), 19.0, self.ink.a(0.13 + 0.09 * t.hover.clamp(0.0, 1.0)));
        text(self.ui.painter(), r.center(), Align2::CENTER_CENTER, b, 14.0, 600, self.ink.full());
        self.y += ROW;
        t.r.clicked()
    }
}
/// The slider for how liquid everything is, with a piece of glass to try it on.
fn glassiness(a: &mut App, g: &mut Set) {
    let r = Rect::from_min_size(pos2(g.r.min.x + 16.0, g.y + 8.0), vec2(g.r.width() - 32.0, 150.0));
    let p = g.ui.painter();
    // something colourful to look through: dunes at dusk
    p.rect_filled(r, 24.0, Color32::from_rgb(250, 168, 104));
    let c = p.with_clip_rect(r.shrink(1.0).intersect(p.clip_rect()));
    c.circle_filled(pos2(r.min.x + r.width() * 0.72, r.min.y + 48.0), 30.0, Color32::from_rgb(255, 240, 208));
    for (i, col) in [(236, 110, 98), (186, 70, 120), (112, 48, 128), (52, 30, 92)].into_iter().enumerate() {
        let base = r.min.y + 58.0 + 26.0 * i as f32;
        let mut m = egui::Mesh::default();
        let c32 = Color32::from_rgb(col.0, col.1, col.2);
        for k in 0..=60u32 {
            let x = r.min.x + 9.0 + (r.width() - 18.0) * k as f32 / 60.0;
            let y = base + 11.0 * ((k as f32) * 0.14 + i as f32 * 2.1).sin() + 5.0 * ((k as f32) * 0.31 + i as f32).sin();
            m.colored_vertex(pos2(x, y.min(r.max.y - 9.0)), c32);
            m.colored_vertex(pos2(x, r.max.y - 9.0), c32);
            if k > 0 {
                let n = k * 2;
                m.add_triangle(n - 2, n - 1, n);
                m.add_triangle(n - 1, n + 1, n);
            }
        }
        c.add(m);
    }
    p.rect_stroke(r.shrink(4.5), 20.0, Stroke::new(9.0, Color32::from_rgb(52, 30, 92)), StrokeKind::Middle);
    let t = if a.cfg.motion { g.ui.ctx().time() as f32 } else { 0.8 };
    let c = r.center();
    let pill = Rect::from_center_size(c - vec2(40.0, 0.0), vec2(190.0, 60.0));
    let orb = c + vec2(116.0 + 34.0 * (t * 0.8).sin(), 6.0 * (t * 1.3).cos());
    let ink = Glass::clear(vec![Drop::pill(pill), Drop::orb(orb, 30.0)]).merge(30.0).paint(p, &a.fx, "try");
    for (i, i2) in [ic::TRASH, ic::FOLDER, ic::ARROW_BEND_UP_LEFT].into_iter().enumerate() {
        icon(p, pos2(pill.min.x + 42.0 + 53.0 * i as f32, c.y), i2, 25.0, ink.full(), false);
    }
    icon(p, orb, ic::PLUS, 24.0, ink.full(), false);
    if a.cfg.motion {
        g.ui.ctx().request_repaint();
    }
    g.y += 166.0;
    let v = format!("{:.0}%", a.cfg.glass * 100.0);
    g.slide("Liquid glass", &mut a.cfg.glass, 0.0, 1.0, &v);
    let names = [("A little", 0.0), ("Soft", 0.3), ("Balanced", 0.5), ("Clear", 0.75), ("Super liquid", 1.0)];
    let w = (g.r.width() - 40.0) / names.len() as f32;
    for (i, (n, v)) in names.into_iter().enumerate() {
        let b = Rect::from_min_size(pos2(g.r.min.x + 20.0 + w * i as f32, g.y - 2.0), vec2(w - 6.0, 34.0));
        if row(g.ui, b, g.ink, ("wet", i), n, "", (a.cfg.glass - v).abs() < 0.02, "") {
            a.cfg.glass = v;
        }
    }
    crate::glass::set_liquid(a.cfg.glass);
    g.y += 44.0;
}
fn group(a: &mut App, ui: &mut Ui, area: Rect, title: &str, rows: f32, f: impl FnOnce(&mut App, &mut Set)) {
    let w = (area.width() - 56.0).min(760.0);
    let x = area.min.x + (area.width() - w) / 2.0;
    let (r, _) = ui.allocate_exact_size(vec2(area.width(), rows * ROW + 82.0), Sense::hover());
    text(ui.painter(), pos2(x + 8.0, r.min.y + 28.0), Align2::LEFT_CENTER, title, 19.0, 700, a.ink());
    let g = Rect::from_min_size(pos2(x, r.min.y + 48.0), vec2(w, rows * ROW + 20.0));
    let see = ui.is_rect_visible(g.expand(40.0));
    let ink = if see { Glass::sheet(vec![Drop::new(g, 34.0)]).paint(ui.painter(), &a.fx, title) } else { Ink(1.0, 1.0) };
    let mut s = Set { ui, r: g, y: g.min.y + 10.0, ink, accent: a.theme().accent, knobs: vec![] };
    if see {
        f(a, &mut s);
        let mut k = Glass::clear(std::mem::take(&mut s.knobs)).merge(1.0);
        (k.bevel, k.thick, k.blur, k.calm, k.shadow) = (10.0, 8.0, 0.0, 0.0, 0.8);
        k.tint = [1.0, 1.0, 1.0, 0.45];
        k.paint(ui.painter(), &a.fx, &format!("{title}-k"));
    }
}
pub fn settings(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let out = egui::ScrollArea::vertical().scroll_bar_rect(bar(area)).id_salt("settings").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let d = enter_page(a, ui);
        ui.add_space(TOP + 6.0 + d);
        let tiles = theme_height((area.width() - 56.0).min(760.0) - 52.0);
        group(a, ui, area, "Look", (166.0 + 44.0 + 18.0 + tiles) / ROW + 1.0, |a, g| {
            glassiness(a, g);
            let tiles = Rect::from_min_size(pos2(g.r.min.x + 26.0, g.y + 8.0), vec2(g.r.width() - 52.0, theme_height(g.r.width() - 52.0)));
            if let Some(n) = theme_row(g.ui, &a.fx, &a.cfg.back, tiles, &a.cfg.theme, g.ink.full(), "set") {
                a.wear(g.ui.ctx(), n);
            }
            g.y = tiles.max.y + 10.0;
        });
        let w = (area.width() - 56.0).min(760.0) - 52.0;
        group(a, ui, area, "Background", crate::look::height(w, ROW) / ROW, |a, g| {
            let plain = theme(&a.cfg.theme);
            if crate::look::settings(g.ui, &a.fx, g.r, &mut g.y, ROW, &mut a.cfg.back, &mut a.cfg.motion, &plain, g.ink, g.accent, &mut g.knobs, a.room_time) {
                a.energy = 1.0;
                crate::app::style(g.ui.ctx(), &a.cfg);
            }
        });
        group(a, ui, area, "Readings", 3.0, |a, g| {
            let names = ["Fast", "Normal", "Slow", "Very slow"];
            let ms = [500, 1000, 2000, 5000];
            if let Some(i) = g.choose("How often", &names, ms.iter().position(|m| *m == a.cfg.every).unwrap_or(1)) {
                a.cfg.every = ms[i];
            }
            let pages = ["Home", "Apps", "Performance", "Details"];
            if let Some(i) = g.choose("Open with", &pages, pages.iter().position(|p| *p == a.cfg.start).unwrap_or(0)) {
                a.cfg.start = pages[i].into();
            }
            g.switch("Sort apps into parts", &mut a.cfg.parts);
        });
        group(a, ui, area, "Task Manager", 3.0, |a, g| {
            let mut on = a.replaced;
            if g.switch("Open Pulse instead of Task Manager, everywhere", &mut on) && !crate::testing() {
                a.replace(&ctx, on);
            }
            if g.switch("Ctrl Shift Esc opens Pulse", &mut a.cfg.shortcut) {
                system::desk_set(a.cfg.shortcut, a.cfg.tray);
            }
            if system::elevated() {
                g.label("Running as administrator", 0.0);
                g.y += ROW;
            } else if g.button("Administrator rights", "Restart with them") && !crate::testing() && system::restart_as_admin() {
                a.leaving = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
        group(a, ui, area, "Telling you", 3.0, |a, g| {
            if g.switch("Icon by the clock", &mut a.cfg.tray) {
                system::desk_set(a.cfg.shortcut, a.cfg.tray);
            }
            g.switch("When something stops answering", &mut a.cfg.hung);
            g.switch("Ask before ending an app", &mut a.cfg.ask);
        });
        let rules: Vec<(String, system::Rule)> = a.cfg.rules.iter().map(|(k, r)| (k.clone(), r.clone())).collect();
        if !rules.is_empty() {
            group(a, ui, area, "Always like this", rules.len() as f32, |a, g| {
                for (k, r) in &rules {
                    let how = if r.eco { "Efficiency mode" } else { crate::act::PRIORITIES.iter().find(|p| p.1 == r.priority).map_or("Normal", |p| p.0) };
                    if g.button(&format!("{}   {}", r.name, how), "Forget") {
                        a.cfg.rules.remove(k);
                    }
                }
            });
        }
        group(a, ui, area, "This app", 3.0, |a, g| {
            g.switch("Stay ready in the background", &mut a.cfg.stay);
            if g.switch("Start with Windows", &mut a.cfg.autostart) && !crate::testing() {
                system::autostart(a.cfg.autostart);
            }
            if g.button("Quit Pulse completely", "Quit") {
                a.sheet = Sheet::Leave;
            }
        });
        let keys = [
            ("Ctrl Shift Esc", "Open Pulse"),
            ("Type", "Find"),
            ("Del", "End what is chosen"),
            ("Space", "Hold still, go on"),
            ("Ctrl N", "Run something"),
            ("Ctrl M", "Small view"),
            ("Ctrl 1 to 9", "Go to a page"),
            ("F5", "Read again now"),
            ("Ctrl F", "Find"),
            ("Esc", "Back out"),
        ];
        group(a, ui, area, "Keys", (keys.len() as f32 / 2.0).ceil() * 34.0 / ROW + 0.2, |_, g| {
            let half = g.r.width() / 2.0;
            for (i, (k, d)) in keys.iter().enumerate() {
                let p = pos2(g.r.min.x + 26.0 + half * (i % 2) as f32, g.y + 22.0 + 34.0 * (i / 2) as f32);
                line(g.ui.painter(), p, Align2::LEFT_CENTER, k, 13.5, 700, g.ink.full(), 116.0);
                line(g.ui.painter(), p + vec2(122.0, 0.0), Align2::LEFT_CENTER, d, 13.5, 500, g.ink.dim(), half - 150.0);
            }
        });
        let (r, _) = ui.allocate_exact_size(vec2(area.width(), 70.0), Sense::hover());
        text(ui.painter(), r.center(), Align2::CENTER_CENTER, concat!("Pulse ", env!("CARGO_PKG_VERSION")), 12.5, 500, fade(a.ink(), 0.75));
    });
    a.scroll = out.state.unclamped_offset().y;
}
