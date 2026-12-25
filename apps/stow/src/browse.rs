//! Showing files: grid, list and gallery, with sections, picking, dragging, renaming and a closer look.
use crate::app::{Act, App, Drag, Inside, Place, Tab, room_ink};
use crate::chrome::{TOP, enter, field, open_menu, shield};
use crate::files::{self, Entry, Kind, Layout, Sort};
use crate::glass::{Drop, Glass, Ink, spring};
use crate::ui::*;
use eframe::egui::{self, Align2, Color32, Context, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

struct Sec {
    y: f32,
    head: f32,
    start: usize,
    n: usize,
    /// small sections share a row: where this one begins, and how many columns it has
    at: usize,
    cols: usize,
}
/// Where every item sits, worked out once per frame with plain arithmetic, however many there are.
pub struct Flow {
    secs: Vec<Sec>,
    x: f32,
    cell: Vec2,
    gap: Vec2,
    pub height: f32,
}
impl Flow {
    fn new(heads: &[(String, usize)], top: f32, x: f32, w: f32, cell: Vec2, gap: Vec2, wide: bool) -> Flow {
        let cols = if wide { 1 } else { (((w + gap.x) / (cell.x + gap.x)) as usize).max(1) };
        // spread the slack so the last column meets the edge
        let mut cell = cell;
        if wide {
            cell.x = w;
        } else {
            let fit = (w - gap.x * (cols - 1) as f32) / cols as f32;
            cell.y += if cell.x == cell.y { fit - cell.x } else { 0.0 };
            cell.x = fit;
        }
        let (mut y, mut start, mut secs): (f32, usize, Vec<Sec>) = (top, 0, vec![]);
        let mut used = cols;
        for (t, n) in heads {
            let head = if t.is_empty() { 0.0 } else { 44.0 };
            if !wide && head > 0.0 && used + n <= cols {
                let y = secs.last().unwrap().y;
                secs.push(Sec { y, head, start, n: *n, at: used, cols: (*n).max(1) });
                start += n;
                used += n;
                continue;
            }
            secs.push(Sec { y, head, start, n: *n, at: 0, cols });
            start += n;
            used = if *n < cols { *n } else { cols };
            y += head + n.div_ceil(cols) as f32 * (cell.y + gap.y) + if wide { 6.0 } else { 10.0 };
        }
        Flow { secs, x, cell, gap, height: y }
    }
    pub fn rect(&self, i: usize) -> Rect {
        let s = &self.secs[self.secs.partition_point(|s| s.start <= i).max(1) - 1];
        let k = i - s.start;
        Rect::from_min_size(pos2(self.x + (s.at + k % s.cols) as f32 * (self.cell.x + self.gap.x), s.y + s.head + (k / s.cols) as f32 * (self.cell.y + self.gap.y)), self.cell)
    }
    /// Items between two heights.
    fn between(&self, a: f32, b: f32) -> Vec<usize> {
        let mut v = vec![];
        for s in &self.secs {
            let top = s.y + s.head;
            let step = self.cell.y + self.gap.y;
            let rows = s.n.div_ceil(s.cols);
            if top > b || top + rows as f32 * step < a {
                continue;
            }
            let r0 = ((a - top) / step).floor().max(0.0) as usize;
            let r1 = (((b - top) / step).ceil().max(0.0) as usize).min(rows);
            v.extend((r0 * s.cols).min(s.n)..(r1 * s.cols).min(s.n));
            let _ = s.start;
            let from = v.len() - ((r1 * s.cols).min(s.n) - (r0 * s.cols).min(s.n));
            v[from..].iter_mut().for_each(|i| *i += s.start);
        }
        v
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}
/// Does Windows have a picture for this? Some(true) means its icon.
fn pictured(e: &Entry) -> Option<bool> {
    match e.kind {
        Kind::Photo | Kind::Video | Kind::Music => Some(false),
        Kind::Doc if !matches!(e.ext().as_str(), "txt" | "md" | "csv" | "log" | "srt" | "vtt" | "ics" | "vcf" | "rtf") => Some(false),
        Kind::Design if matches!(e.ext().as_str(), "psd" | "ai" | "svg" | "blend" | "stl" | "glb" | "obj") => Some(false),
        Kind::App if !matches!(e.ext().as_str(), "apk" | "jar") => Some(true),
        _ => None,
    }
}
fn folder_color(a: &App) -> Color32 {
    // the theme's own hue, bright enough to stand off the background
    let h = egui::ecolor::Hsva::from(a.theme().accent);
    let grey = h.s < 0.35;
    let (s, v) = if a.dark() { (if grey { 0.28 } else { h.s.max(0.62) }, 0.46) } else { (0.72, 0.52) };
    Color32::from(egui::ecolor::Hsva::new(h.h, s, v, 1.0))
}
/// The face of a file or folder. Folders show the newest pictures inside them, and lift them as you come near.
#[allow(clippy::too_many_arguments)]
pub fn art(a: &mut App, ui: &Ui, r: Rect, e: &Entry, hover: f32, alpha: f32, px: u16) {
    let p = ui.painter();
    let f = |c: Color32| fade(c, alpha);
    if e.dir {
        let w = (r.width()).min(r.height() * 1.24);
        let b = Rect::from_center_size(r.center() + vec2(0.0, w * 0.02), vec2(w, w * 0.74));
        let base = folder_color(a);
        let rad = w * 0.09;
        if w > 60.0 {
            shadow(p, Rect::from_min_max(pos2(b.min.x, b.min.y + b.height() * 0.3), b.max), rad, 0.2 + 0.5 * hover);
        }
        let back = f(mix(base, Color32::BLACK, 0.22));
        p.rect_filled(Rect::from_min_size(b.min, vec2(w * 0.42, b.height() * 0.4)), rad * 0.8, back);
        p.rect_filled(Rect::from_min_max(b.min + vec2(0.0, b.height() * 0.11), b.max), rad, back);
        if w > 60.0 && !e.cloud() {
            let mut inside = a.pics.peek(&e.path);
            inside.retain(|x| !a.pics.failed(x, 256));
            let n = inside.len();
            for (i, x) in inside.iter().enumerate().rev() {
                let s = w * 0.50;
                let cx = b.center().x + (i as f32 - (n as f32 - 1.0) / 2.0) * w * 0.25;
                let up = w * (0.02 + 0.13 * hover.clamp(0.0, 1.3) - 0.03 * i as f32);
                let q = Rect::from_center_size(pos2(cx, b.min.y + b.height() * 0.44 - up), vec2(s, s * 0.80));
                p.rect_filled(q.expand(1.5), 5.0, f(Color32::from_rgb(250, 248, 252)));
                a.pics.cover(p, q, 4.0, x, 256, alpha);
            }
        }
        let front = Rect::from_min_max(pos2(b.min.x, b.min.y + b.height() * (0.30 + 0.05 * hover.clamp(0.0, 1.0))), b.max);
        p.rect_filled(front, rad, f(fade(base, 0.93)));
        // wet light along the top edge, as on the glass
        p.rect_filled(Rect::from_min_size(front.min + vec2(rad * 0.7, w * 0.012), vec2(w - rad * 1.4, (w * 0.016).max(1.0))), 2.0, f(Color32::from_white_alpha(150)));
        let known = a.spots.iter().find(|s| s.path == e.path).map(|s| s.glyph).or((a.lib.projects.iter().any(|x| x.path == e.path)).then_some(ic::CODE));
        if let Some(g) = known {
            icon(p, front.center() + vec2(0.0, w * 0.01), g, w * 0.26, f(Color32::from_white_alpha(225)), true);
        }
        return;
    }
    let icon_only = pictured(e);
    let small = r.height() < 50.0;
    if let Some(ico) = icon_only {
        if let Some((_, sz, _)) = a.pics.get(ui.ctx(), e, px, ico) {
            let k = (r.width() / sz.x).min(r.height() / sz.y).min(if ico { 1.0 } else { 3.0 });
            let q = Rect::from_center_size(r.center(), sz * k);
            if !small && !ico {
                shadow(p, q, 8.0, 0.1 + 0.6 * hover);
            }
            a.pics.contain(p, r, if ico { 0.0 } else if small { 5.0 } else { 9.0 }, e, px, ico, alpha);
            if e.kind == Kind::Video && !small {
                let s = q.height().min(q.width()).min(90.0) * 0.17;
                p.circle_filled(q.center(), s * 1.5, f(Color32::from_black_alpha(120)));
                icon(p, q.center() + vec2(s * 0.08, 0.0), ic::PLAY, s * 1.5, f(Color32::WHITE), true);
            }
            if e.cloud() && !small {
                icon(p, q.right_bottom() - vec2(12.0, 12.0), ic::CLOUD, 16.0, f(Color32::WHITE), true);
            }
            return;
        }
    }
    // no picture to be had: a tile in the colour of its kind
    let h = r.height().min(r.width() * 1.16);
    let q = Rect::from_center_size(r.center(), vec2(h * 0.80, h));
    let c = e.kind.color();
    let rad = h * 0.13;
    if !small {
        shadow(p, q, rad, 0.1 + 0.5 * hover);
    }
    p.rect_filled(q, rad, f(mix(c, Color32::BLACK, 0.10)));
    p.rect_filled(Rect::from_min_max(q.min, pos2(q.max.x, q.min.y + h * 0.62)), egui::CornerRadius { nw: rad as u8, ne: rad as u8, sw: 0, se: 0 }, f(mix(c, Color32::WHITE, 0.10)));
    if !small {
        p.rect_filled(Rect::from_min_size(q.min + vec2(rad * 0.8, h * 0.018), vec2(q.width() - rad * 1.6, (h * 0.014).max(1.0))), 2.0, f(Color32::from_white_alpha(150)));
    }
    let x = e.ext().to_uppercase();
    let glyph = e.kind.glyph();
    if small || x.is_empty() || x.len() > 6 {
        icon(p, q.center(), glyph, h * 0.46, f(Color32::from_white_alpha(238)), !small);
    } else {
        icon(p, q.center() - vec2(0.0, h * 0.13), glyph, h * 0.36, f(Color32::from_white_alpha(238)), true);
        let size = (h * 0.15).min(q.width() * 1.5 / x.len() as f32).max(8.0);
        text(p, pos2(q.center().x, q.max.y - h * 0.19), Align2::CENTER_CENTER, &x, size, 700, f(Color32::from_white_alpha(235)));
    }
    if e.cloud() && !small {
        icon(p, q.right_top() + vec2(-12.0, 13.0), ic::CLOUD, 15.0, f(Color32::WHITE), true);
    }
}

fn subtitle(a: &App) -> String {
    let t = a.t();
    let n = t.order.len();
    let bytes: u64 = t.order.iter().map(|i| t.items[*i].size).sum();
    if let Some(s) = t.loading.filter(|s| s.elapsed().as_millis() > 180) {
        let _ = s;
        return if matches!(t.place, Place::Find { .. }) { format!("Looking everywhere\u{2026} {} so far", files::count(n, "match").replace("matchs", "matches")) } else { "Reading\u{2026}".into() };
    }
    if matches!(t.place, Place::Find { .. }) {
        let s = files::count(n, "match").replace("matchs", "matches");
        return if n > crate::walk::MOST { format!("The first {s}.") } else { s };
    }
    let mut s = files::count(n, "item");
    if bytes > 0 {
        s += &format!(" \u{b7} {}", files::size(bytes));
    }
    if !t.find.is_empty() {
        s += &format!(" of {}", t.items.len());
    }
    s
}

pub fn show(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let z = ctx.input(|i| i.zoom_delta());
    if z != 1.0 && !a.covered() && a.hand.is_some_and(|h| area.contains(h)) {
        a.cfg.zoom = (a.cfg.zoom * z).clamp(0.6, 2.4);
    }
    // glide to the new size instead of jumping
    let zoom = spring(&ctx, Id::unique("zoom"), a.cfg.zoom, 380.0, 32.0);
    let tab = a.t().id;
    let age = ((ctx.time() - a.t().born) / 0.30).clamp(0.0, 1.0) as f32;
    let ease = (1.0 - age).powi(3);
    if age < 1.0 {
        ctx.request_repaint();
    }
    let shown = a.t().shown;
    let list = shown.layout == Layout::List;
    let (cell, gap) = match shown.layout {
        Layout::List => (vec2(0.0, 40.0), vec2(0.0, 2.0)),
        Layout::Gallery => (Vec2::splat(148.0 * zoom), vec2(8.0, 8.0)),
        _ => (vec2(134.0 * zoom, 108.0 * zoom + 56.0), vec2(8.0, 8.0)),
    };
    let head = TOP + if a.tabs.len() > 1 { 40.0 } else { 0.0 } + 84.0 + if list { 30.0 } else { 0.0 };
    let pad = 26.0;
    let mut sc = egui::ScrollArea::vertical().scroll_bar_rect(crate::pages::bar(area)).id_salt(("files", tab)).auto_shrink([false, false]);
    if let Some(j) = a.tm().jump.take() {
        sc = sc.vertical_scroll_offset(j);
    }
    let out = sc.show_viewport(ui, |ui, vp| {
        let o = ui.min_rect().min;
        let flow = Flow::new(&a.t().heads, o.y + head + ease * 14.0, o.x + pad, area.width() - pad * 2.0 - 4.0, cell, gap, list);
        let height = (flow.height - o.y + 110.0).max(area.height());
        let (all, _) = ui.allocate_exact_size(vec2(area.width(), height), Sense::hover());
        let seen = Rect::from_min_size(o + vp.min.to_vec2(), vp.size());
        // empty space: pick with a box, let go, or ask for the folder's menu
        let bg = ui.interact(all, Id::unique(("bg", tab)), Sense::click_and_drag());
        background(a, ui, &bg, &flow, seen);
        header(a, ui, Rect::from_min_size(pos2(o.x + pad, o.y + head - 84.0 - if list { 30.0 } else { 0.0 }), vec2(area.width() - pad * 2.0, 84.0)));
        if a.t().order.is_empty() {
            nothing(a, ui, pos2(area.center().x, seen.center().y + 20.0));
            return flow;
        }
        if list {
            let panel = Rect::from_min_max(pos2(o.x + pad - 10.0, o.y + head - 34.0), pos2(o.x + area.width() - pad + 8.0, flow.height + 4.0));
            ui.painter().rect_filled(panel, 22.0, a.veil(0.26));
            columns(a, ui, Rect::from_min_size(pos2(flow.x, o.y + head - 30.0), vec2(flow.cell.x, 28.0)));
        }
        let heads = a.t().heads.clone();
        for (s, (t, n)) in flow.secs.iter().zip(&heads) {
            if s.head > 0.0 && s.y < seen.max.y && s.y + s.head > seen.min.y {
                let step = flow.cell.x + flow.gap.x;
                let room = if list { flow.cell.x } else { step * s.n.clamp(1, s.cols) as f32 };
                let g = line(ui.painter(), pos2(flow.x + 4.0 + step * s.at as f32, s.y + 26.0), Align2::LEFT_CENTER, t, 16.0, 700, a.ink(), room - 40.0);
                text(ui.painter(), pos2(g.max.x + 9.0, s.y + 26.5), Align2::LEFT_CENTER, &n.to_string(), 12.5, 600, fade(a.ink(), 0.6));
            }
        }
        let cells = flow.between(seen.min.y - 40.0, seen.max.y + 40.0);
        lens(a, ui, &flow, &cells, list);
        for i in cells {
            one(a, ui, flow.rect(i), i, shown.layout, zoom);
        }
        rubber(a, ui);
        flow
    });
    a.tm().scroll = out.state.unclamped_offset().y;
    let flow = out.inner;
    if std::mem::take(&mut a.tm().show_at)
        && let Some(i) = a.t().at.filter(|i| *i < a.t().order.len())
    {
        // bring the picked one clear of the glass at top and bottom
        let r = flow.rect(i);
        let (lo, hi) = (area.min.y + TOP + if a.tabs.len() > 1 { 44.0 } else { 6.0 }, area.max.y - 92.0);
        let now = out.state.unclamped_offset().y;
        if r.min.y < lo {
            a.tm().jump = Some((now - (lo - r.min.y)).max(0.0));
        } else if r.max.y > hi {
            a.tm().jump = Some(now + (r.max.y - hi).min(r.min.y - lo));
        }
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(Id::unique("flow"), Arc::new(flow)));
    if let Some(d) = a.t().place.dir().cloned()
        && a.drop_to.is_none()
        && (a.drag.is_none() || a.drag.as_ref().is_some_and(|x| x.from.as_ref() != Some(&d)))
    {
        // anywhere that is not a folder means the folder you are looking at
        let lit = a.target(ui, area, &d);
        if lit > 0.01 {
            ui.painter().rect_stroke(area.shrink2(vec2(10.0, 8.0)), 24.0, Stroke::new(3.0 * lit, fade(a.theme().accent, 0.7 * lit)), StrokeKind::Inside);
        }
    }
}

fn header(a: &mut App, ui: &mut Ui, r: Rect) {
    let ctx = ui.ctx().clone();
    let ink = a.ink();
    let title = a.t().place.title();
    line(ui.painter(), pos2(r.min.x + 2.0, r.min.y + 26.0), Align2::LEFT_CENTER, &title, 30.0, 700, ink, r.width() - 200.0);
    let mut x = r.min.x + 3.0;
    if let Place::Find { words, root } = a.t().place.clone() {
        // what was understood, as tags
        for s in crate::walk::Query::parse(&words).said {
            let w = width(ui.painter(), &s, 12.5, 600) + 20.0;
            let q = Rect::from_min_size(pos2(x, r.min.y + 49.0), vec2(w, 24.0));
            ui.painter().rect_filled(q, 12.0, fade(a.theme().accent, 0.9));
            text(ui.painter(), q.center(), Align2::CENTER_CENTER, &s, 12.5, 600, if a.dark() { Color32::BLACK } else { Color32::WHITE });
            x += w + 6.0;
        }
        if let Some(d) = root {
            let b = Rect::from_min_size(pos2(r.max.x - 170.0, r.min.y + 10.0), vec2(166.0, 34.0));
            if solid(ui, b, "wider", ic::MAGNIFYING_GLASS, "Look everywhere", if a.dark() { Color32::BLACK } else { Color32::WHITE }, a.theme().accent) {
                a.go(&ctx, Place::Find { words, root: None });
            }
            line(ui.painter(), pos2(b.min.x - 14.0, b.center().y), Align2::RIGHT_CENTER, &format!("in {}", Place::Dir(d).title()), 13.0, 500, fade(ink, 0.7), 220.0);
        }
    }
    text(ui.painter(), pos2(x, r.min.y + 61.0), Align2::LEFT_CENTER, &subtitle(a), 14.0, 500, fade(ink, 0.72));
    if a.t().loading.is_some_and(|s| s.elapsed().as_millis() > 180) {
        ctx.request_repaint();
    }
    let loose = a.t().items.iter().filter(|e| !e.dir && !e.hidden()).count();
    if a.t().place.dir().is_some_and(|d| a.spots.iter().any(|s| s.path == *d && matches!(s.name, "Downloads" | "Desktop"))) && loose > 15 {
        let b = Rect::from_min_size(pos2(r.max.x - 118.0, r.min.y + 10.0), vec2(114.0, 34.0));
        if solid(ui, b, "tidyhead", ic::BROOM, "Tidy up", if a.dark() { Color32::BLACK } else { Color32::WHITE }, a.theme().accent) {
            a.perform(&ctx, Act::Tidy);
        }
    }
}
fn nothing(a: &mut App, ui: &Ui, c: Pos2) {
    let t = a.t();
    if t.loading.is_some() {
        return;
    }
    let (g, s) = if !t.trouble.is_empty() {
        (ic::WARNING_CIRCLE, t.trouble.clone())
    } else if !t.find.is_empty() && !matches!(t.place, Place::Find { .. }) {
        (ic::MAGNIFYING_GLASS, "Nothing here by that name. Press Enter to look inside folders.".into())
    } else {
        match t.place {
            Place::Find { .. } => (ic::MAGNIFYING_GLASS, "Nothing found".into()),
            Place::Bin => (ic::TRASH, "The bin is empty".into()),
            Place::Dir(_) => (ic::FOLDER_OPEN, "Empty. Drop files here, or press + to make something.".into()),
            _ => (ic::SPARKLE, "Nothing on this shelf yet".into()),
        }
    };
    icon(ui.painter(), c - vec2(0.0, 26.0), g, 46.0, fade(a.ink(), 0.55), false);
    text(ui.painter(), c + vec2(0.0, 20.0), Align2::CENTER_CENTER, &s, 15.0, 500, fade(a.ink(), 0.75));
}
fn col_x(r: Rect, a: &Tab) -> (f32, f32, f32, Option<f32>) {
    let far = !matches!(a.place, Place::Dir(_)) && r.width() > 640.0;
    let size = r.max.x - 14.0;
    let kind = size - 92.0;
    let date = kind - 96.0;
    (size, kind, date, far.then_some(date - 130.0))
}
fn columns(a: &mut App, ui: &Ui, r: Rect) {
    let ctx = ui.ctx().clone();
    let (size, kind, date, place) = col_x(r, a.t());
    let s = a.t().shown;
    let ink = room_ink(a);
    if let Some(x) = place {
        text(ui.painter(), pos2(x, r.center().y), Align2::RIGHT_CENTER, "Where", 12.0, 600, ink.a(0.55));
    }
    for (l, x, al, by) in [("Name", r.min.x + 50.0, Align2::LEFT_CENTER, Sort::Name), ("Changed", date, Align2::RIGHT_CENTER, Sort::Date), ("Kind", kind, Align2::RIGHT_CENTER, Sort::Kind), ("Size", size, Align2::RIGHT_CENTER, Sort::Size)] {
        let on = s.sort == by;
        let l2 = if on { format!("{l} {}", if s.up { "\u{2191}" } else { "\u{2193}" }) } else { l.to_string() };
        let g = text(ui.painter(), pos2(x, r.center().y), al, &l2, 12.0, 600, ink.a(if on { 0.95 } else { 0.55 }));
        if touch(ui, g.expand2(vec2(8.0, 6.0)), ("col", l), l).r.clicked() {
            a.perform(&ctx, Act::Sort(by));
        }
    }
}
/// The drop of glass that glides after the pointer, from one file to the next.
fn lens(a: &mut App, ui: &Ui, flow: &Flow, cells: &[usize], list: bool) {
    let ctx = ui.ctx().clone();
    let id = Id::unique("lens");
    let free = !a.covered() && a.drag.is_none() && a.rename.is_none();
    let over = ctx.input(|i| i.pointer.latest_pos()).filter(|m| free && ui.clip_rect().contains(*m) && m.y > TOP - 8.0).and_then(|m| cells.iter().copied().find(|i| flow.rect(*i).contains(m)));
    let hot = over.is_some_and(|i| a.t().entry(i).is_some_and(|e| ctx.data(|d| d.get_temp::<bool>(Id::unique(("hot", &e.path))).unwrap_or(false))));
    let k = spring(&ctx, id.with("k"), if hot { 1.0 } else { 0.0 }, 300.0, 28.0).clamp(0.0, 1.0);
    let goal = over.map(|i| flow.rect(i)).or(ctx.data(|d| d.get_temp::<Rect>(id)));
    let Some(goal) = goal else { return };
    ctx.data_mut(|d| d.insert_temp(id, goal));
    if k < 0.01 {
        for (n, v) in [("x", goal.min.x), ("y", goal.min.y), ("w", goal.width()), ("h", goal.height())] {
            crate::glass::spring_reset(&ctx, id.with(n), v);
        }
        return;
    }
    // scrolling moves everything at once; the lens should not lag behind it
    let s = |n: &str, v: f32| spring(&ctx, id.with(n), v, 520.0, 34.0);
    let (x, y, w, h) = (s("x", goal.min.x), s("y", goal.min.y), s("w", goal.width()), s("h", goal.height()));
    let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
    let pull = ((r.center() - goal.center()).length() * 0.05).min(9.0);
    let mut g = Glass::clear(vec![Drop::new(r.expand2(vec2(pull, -pull * 0.4)), if list { 14.0 } else { 22.0 }).lift(0.15)]).alpha(k);
    (g.shadow, g.thick, g.bevel) = (0.5, if list { 12.0 } else { 26.0 }, if list { 10.0 } else { 18.0 });
    g.paint(ui.painter(), &a.fx, "lens");
}

fn one(a: &mut App, ui: &mut Ui, r: Rect, i: usize, layout: Layout, zoom: f32) {
    let Some(e) = a.t().entry(i).cloned() else { return };
    let ctx = ui.ctx().clone();
    let on = a.t().sel.contains(&e.path);
    let id = ("cell", a.t().id, &e.path);
    let t = sense(ui, r, id, &e.nice, Sense::click_and_drag());
    if t.r.hovered() && !a.cfg.single {
        ctx.set_cursor_icon(egui::CursorIcon::Default);
    }
    ctx.data_mut(|d| d.insert_temp(Id::unique(("hot", &e.path)), t.r.hovered()));
    react(a, &ctx, &t.r, &e, i);
    let lit = if e.dir { a.target(ui, r, &e.path) } else { 0.0 };
    let accent = a.theme().accent;
    let p = ui.painter().clone();
    let faint = if a.cut.contains(&e.path) || a.drag.as_ref().is_some_and(|d| d.items.iter().any(|x| x.path == e.path)) { 0.38 } else if e.hidden() { 0.6 } else { 1.0 };
    let ink = room_ink(a).fade_to(faint);
    let editing = a.rename.as_ref().is_some_and(|x| x.path == e.path);
    let k = spring(&ctx, Id::unique(("sel", a.t().id, &e.path)), on as u8 as f32, 600.0, 34.0).clamp(0.0, 1.0);
    let hov = t.hover.clamp(0.0, 1.3) + lit;
    match layout {
        Layout::Gallery => {
            let q = r.expand(2.5 * t.hover - 3.0 * t.press - 6.0 * k);
            if k > 0.01 {
                p.rect_filled(r.expand(1.0), 18.0, fade(accent, 0.9 * k));
            }
            let pic = e.picture() && !a.pics.failed(&e, 256);
            if pic {
                p.rect_filled(q, 14.0, a.veil(0.22));
                a.pics.cover(&p, q, 14.0, &e, 256, faint);
                if e.kind == Kind::Video {
                    icon(&p, q.left_bottom() + vec2(18.0, -18.0), ic::PLAY, 17.0, Color32::from_white_alpha(230), true);
                }
            } else {
                p.rect_filled(q, 14.0, a.veil(0.25));
                art(a, ui, q.shrink(q.width() * 0.2), &e, hov, faint, 256);
            }
            let h = t.hover.clamp(0.0, 1.0).max(if editing || !pic { 1.0 } else { 0.0 });
            if h > 0.01 {
                let b = Rect::from_min_max(pos2(q.min.x + 7.0, q.max.y - 33.0), q.max - vec2(7.0, 7.0));
                p.rect_filled(b, 13.0, Color32::from_black_alpha((150.0 * h) as u8));
                if editing {
                    edit(a, ui, b.shrink2(vec2(8.0, 2.0)), 12.0);
                } else {
                    line(&p, b.center(), Align2::CENTER_CENTER, &e.nice, 12.0, 600, Color32::from_white_alpha((255.0 * h) as u8), b.width() - 16.0);
                }
            }
            if k > 0.01 {
                let c = q.right_top() + vec2(-17.0, 17.0);
                p.circle_filled(c, 11.0 * k, accent);
                icon(&p, c, ic::CHECK, 13.0 * k, if a.dark() { Color32::BLACK } else { Color32::WHITE }, false);
            }
        }
        Layout::List => {
            if k > 0.01 || lit > 0.01 {
                p.rect_filled(r, 13.0, fade(accent, 0.24 * k + 0.35 * lit));
            }
            let y = r.center().y;
            art(a, ui, Rect::from_center_size(pos2(r.min.x + 25.0, y), vec2(34.0, 30.0)), &e, hov, faint, 96);
            let (size, kind, date, place) = col_x(r, a.t());
            let end = place.map_or(date - 100.0, |x| x - 230.0);
            let x = r.min.x + 50.0;
            if editing {
                edit(a, ui, Rect::from_min_max(pos2(x, r.min.y + 6.0), pos2(end.max(x + 160.0), r.max.y - 6.0)), 14.0);
            } else {
                line(&p, pos2(x, y), Align2::LEFT_CENTER, &e.nice, 14.0, if e.dir { 600 } else { 500 }, ink.full(), end - x);
            }
            if let Some(px) = place {
                line(&p, pos2(px, y), Align2::RIGHT_CENTER, &whereabouts(&e), 12.5, 500, ink.a(0.62), 210.0);
            }
            text(&p, pos2(date, y), Align2::RIGHT_CENTER, &files::when(if a.t().shown.sort == Sort::Date { e.arrived() } else { e.modified }), 12.5, 500, ink.a(0.7));
            let x = e.ext();
            text(&p, pos2(kind, y), Align2::RIGHT_CENTER, &if x.is_empty() || x.len() > 6 { e.kind.one().to_string() } else { x.to_uppercase() }, 12.5, 500, ink.a(0.7));
            if !e.dir {
                text(&p, pos2(size, y), Align2::RIGHT_CENTER, &files::size(e.size), 12.5, 500, ink.a(0.7));
            }
        }
        _ => {
            if k > 0.01 || lit > 0.01 {
                p.rect_filled(r, 22.0, fade(accent, 0.20 * k + 0.32 * lit));
                p.rect_stroke(r.shrink(1.0), 21.0, Stroke::new(1.8, fade(accent, 0.85 * k.max(lit))), StrokeKind::Inside);
            }
            let q = Rect::from_min_size(r.min + vec2(12.0, 12.0), vec2(r.width() - 24.0, 108.0 * zoom - 10.0)).expand(3.0 * t.hover - 4.0 * t.press + 4.0 * lit);
            art(a, ui, q, &e, hov, faint, if zoom > 1.6 { 400 } else { 256 });
            let y = r.min.y + 108.0 * zoom + 8.0;
            if editing {
                edit(a, ui, Rect::from_min_size(pos2(r.min.x + 6.0, y - 3.0), vec2(r.width() - 12.0, 26.0)), 13.0);
            } else {
                let two = centred(&p, pos2(r.center().x, y), &e.nice, 13.0, if e.dir { 600 } else { 500 }, ink.full(), r.width() - 14.0, 2);
                if two < 20.0 {
                    let x = e.ext().to_uppercase();
                    let s = if e.dir { a.pics.inside(&e.path).map(|n| if n == 0 { "Empty".into() } else { files::count(n, "item") }).unwrap_or_default() } else if x.is_empty() || !a.cfg.exts { files::size(e.size) } else { format!("{x} \u{b7} {}", files::size(e.size)) };
                    text(&p, pos2(r.center().x, y + 25.0), Align2::CENTER_CENTER, &s, 11.0, 500, ink.a(0.58));
                }
            }
        }
    }
}
/// Several centred lines, cut with an ellipsis. Returns the height used.
#[allow(clippy::too_many_arguments)]
pub fn centred(p: &egui::Painter, at: Pos2, s: &str, size: f32, w: u16, c: Color32, max: f32, rows: usize) -> f32 {
    let mut job = egui::text::LayoutJob::simple(s.to_string(), font(w, size), c, max.max(8.0));
    job.wrap.max_rows = rows;
    job.halign = egui::Align::Center;
    let g = p.layout_job(job);
    let h = g.size().y;
    p.galley(at, g, c);
    h
}
fn whereabouts(e: &Entry) -> String {
    let p = if e.note.is_empty() { e.path.parent().map(|p| p.to_path_buf()) } else { PathBuf::from(&e.note).parent().map(|p| p.to_path_buf()) }.unwrap_or_default();
    let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default());
    let q = p.strip_prefix(&home).map(|x| x.to_path_buf()).unwrap_or(p);
    let v: Vec<String> = q.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).filter(|c| c != "\\").collect();
    match v.len() {
        0 => "Home folder".into(),
        1 | 2 => v.join(" \u{203a} "),
        n => format!("{} \u{203a} \u{2026} \u{203a} {}", v[0], v[n - 1]),
    }
}
fn edit(a: &mut App, ui: &mut Ui, r: Rect, size: f32) {
    let ctx = ui.ctx().clone();
    let Some(mut n) = a.rename.take() else { return };
    ui.painter().rect_filled(r, 9.0, Color32::from_rgb(252, 250, 254));
    ui.painter().rect_stroke(r, 9.0, Stroke::new(2.0, a.theme().accent), StrokeKind::Outside);
    if n.fresh {
        // the ending stays unless you mean to change it
        let s = if n.path.is_dir() { n.text.chars().count() } else { files::stem(&n.text).chars().count() };
        enter(&ctx, "rename", 0, s);
    }
    let e = field(ui, r.shrink2(vec2(8.0, 0.0)), "rename", &mut n.text, "", Ink(1.0, 1.0), size);
    let was = std::mem::take(&mut n.fresh);
    a.rename = Some(n);
    if e.lost_focus() && !was {
        a.finish_rename(&ctx);
    }
}

// ------------------------------------------------------------ picking

fn react(a: &mut App, ctx: &Context, r: &egui::Response, e: &Entry, i: usize) {
    let m = ctx.input(|i| i.modifiers);
    if r.drag_started_by(egui::PointerButton::Primary) {
        if !a.t().sel.contains(&e.path) {
            a.tm().sel = [e.path.clone()].into();
            (a.tm().at, a.tm().anchor) = (Some(i), Some(i));
        }
        let items = a.t().chosen();
        a.drag = Some(Drag { items, from: a.t().place.dir().cloned() });
        a.rename = None;
        return;
    }
    if r.secondary_clicked() {
        if !a.t().sel.contains(&e.path) {
            a.tm().sel = [e.path.clone()].into();
            (a.tm().at, a.tm().anchor) = (Some(i), Some(i));
        }
        let at = r.interact_pointer_pos().unwrap_or(r.rect.center());
        return open_menu(a, ctx, at);
    }
    if r.middle_clicked() {
        return a.open(ctx, e, true);
    }
    if r.double_clicked() && !m.command && !m.shift || r.clicked() && a.cfg.single && !m.command && !m.shift {
        return a.open(ctx, e, false);
    }
    if r.clicked() {
        choose(a, i, m.command, m.shift);
        ctx.memory_mut(|m| m.stop_text_input());
    }
}
fn choose(a: &mut App, i: usize, add: bool, range: bool) {
    let t = a.tm();
    let Some(p) = t.entry(i).map(|e| e.path.clone()) else { return };
    if range {
        let from = t.anchor.unwrap_or(0).min(t.order.len() - 1);
        let v: Vec<PathBuf> = (from.min(i)..=from.max(i)).filter_map(|k| t.entry(k)).map(|e| e.path.clone()).collect();
        if !add {
            t.sel.clear();
        }
        t.sel.extend(v);
    } else {
        if !add {
            t.sel = [p].into();
        } else if !t.sel.remove(&p) {
            t.sel.insert(p);
        }
        t.anchor = Some(i);
    }
    t.at = Some(i);
}
pub fn arrows(a: &mut App, ctx: &Context) {
    let n = a.t().order.len();
    let Some(flow) = ctx.data(|d| d.get_temp::<Arc<Flow>>(Id::unique("flow"))) else { return };
    let (dx, dy, home, end, m) = ctx.input(|i| {
        let p = |k| i.num_presses(k) as i32;
        (p(Key::ArrowRight) - p(Key::ArrowLeft), p(Key::ArrowDown) - p(Key::ArrowUp) + 5 * (p(Key::PageDown) - p(Key::PageUp)), i.key_pressed(Key::Home), i.key_pressed(Key::End), i.modifiers)
    });
    if n == 0 || m.alt || (dx, dy, home, end) == (0, 0, false, false) {
        return;
    }
    let laid = flow.secs.iter().map(|s| s.n).sum::<usize>();
    let to = match a.t().at.filter(|i| *i < n && *i < laid) {
        _ if home => 0,
        _ if end => n - 1,
        None => 0,
        Some(i) if dy != 0 => {
            // the nearest one straight above or below, across sections too
            let mut i = i;
            for _ in 0..dy.abs() {
                let r = flow.rect(i);
                let down = dy > 0;
                let c = (0..n.min(laid)).filter(|k| if down { flow.rect(*k).min.y > r.min.y + 1.0 } else { flow.rect(*k).min.y < r.min.y - 1.0 });
                let far = |k: &usize| {
                    let q = flow.rect(*k);
                    ((q.min.y - r.min.y).abs() * 1000.0 + (q.min.x - r.min.x).abs()) as i64
                };
                match c.min_by_key(far) {
                    Some(k) => i = k,
                    None => break,
                }
            }
            i
        }
        Some(i) => (i as i32 + dx).clamp(0, n as i32 - 1) as usize,
    };
    choose(a, to, false, m.shift);
    a.tm().show_at = true;
    if a.look.is_some() && let Some(e) = a.t().entry(to).cloned() {
        a.look_at(ctx, e);
    }
}
fn background(a: &mut App, ui: &Ui, r: &egui::Response, flow: &Flow, seen: Rect) {
    let ctx = ui.ctx().clone();
    let id = Id::unique("rubber");
    let m = ctx.input(|i| i.modifiers);
    if r.clicked() {
        if !m.command && !m.shift {
            a.tm().sel.clear();
        }
        ctx.memory_mut(|m| m.stop_text_input());
    }
    if r.secondary_clicked() {
        a.tm().sel.clear();
        let at = r.interact_pointer_pos().unwrap_or_default();
        open_menu(a, &ctx, at);
    }
    let top = r.rect.min.y;
    if r.drag_started_by(egui::PointerButton::Primary) && let Some(p) = ctx.input(|i| i.pointer.press_origin()) {
        let keep = if m.command || m.shift { a.t().sel.clone() } else { HashSet::new() };
        // remembered in page terms, so it stays put while scrolling
        ctx.data_mut(|d| d.insert_temp(id, Some((vec2(p.x, p.y - top), Arc::new(keep)))));
    }
    let held: Option<(Vec2, Arc<HashSet<PathBuf>>)> = ctx.data(|d| d.get_temp(id)).flatten();
    let Some((from, keep)) = held else { return };
    if !r.dragged() {
        ctx.data_mut(|d| {
            d.insert_temp::<Option<(Vec2, Arc<HashSet<PathBuf>>)>>(id, None);
            d.remove::<Rect>(id.with("r"));
        });
        return;
    }
    let Some(now) = ctx.pointer_latest_pos() else { return };
    let b = Rect::from_two_pos(pos2(from.x, from.y + top), now);
    ctx.data_mut(|d| d.insert_temp(id.with("r"), b));
    let mut sel = (*keep).clone();
    for i in flow.between(b.min.y, b.max.y) {
        if flow.rect(i).shrink(6.0).intersects(b) && let Some(e) = a.t().entry(i) {
            sel.insert(e.path.clone());
        }
    }
    a.tm().sel = sel;
    // near the edge the page scrolls along
    let push = if now.y > seen.max.y - 50.0 { now.y - seen.max.y + 50.0 } else if now.y < seen.min.y + TOP { now.y - seen.min.y - TOP } else { 0.0 };
    if push != 0.0 {
        let s = a.t().scroll;
        a.tm().jump = Some((s + push * 0.3).clamp(0.0, (r.rect.height() - seen.height()).max(0.0)));
        ctx.request_repaint();
    }
}
fn rubber(a: &App, ui: &Ui) {
    if let Some(b) = ui.ctx().data(|d| d.get_temp::<Rect>(Id::unique("rubber").with("r"))) {
        ui.painter().rect_filled(b, 10.0, fade(a.theme().accent, 0.14));
        ui.painter().rect_stroke(b, 10.0, Stroke::new(1.5, fade(a.theme().accent, 0.8)), StrokeKind::Inside);
    }
}

// ------------------------------------------------------------ dragging

/// What you are carrying: a small stack that trails the pointer, on a drop of glass.
pub fn ghost(a: &mut App, ui: &Ui, at: Pos2, items: &[Entry], n: usize, verb: Option<String>) {
    let ctx = ui.ctx().clone();
    let id = Id::unique("ghost");
    if ctx.data(|d| d.get_temp::<u64>(id)).is_none_or(|f| f + 2 < ctx.cumulative_frame_nr()) {
        crate::glass::spring_reset(&ctx, id.with("x"), at.x);
        crate::glass::spring_reset(&ctx, id.with("y"), at.y);
        crate::glass::spring_reset(&ctx, id.with("k"), 0.0);
    }
    let nr = ctx.cumulative_frame_nr(); // asked for first: asking inside `data_mut` waits for itself for ever
    ctx.data_mut(|d| d.insert_temp(id, nr));
    let c = pos2(spring(&ctx, id.with("x"), at.x, 700.0, 36.0), spring(&ctx, id.with("y"), at.y, 700.0, 36.0));
    let k = spring(&ctx, id.with("k"), 1.0, 420.0, 24.0);
    let r = Rect::from_center_size(c + vec2(10.0, 12.0), Vec2::splat(96.0 * k.max(0.05)));
    let orb = pos2(r.max.x - 2.0, r.min.y + 6.0);
    let mut drops = vec![Drop::new(r, 28.0)];
    if n > 1 {
        drops.push(Drop::orb(orb, 16.0));
    }
    let ink = Glass::clear(drops).merge(18.0).paint(ui.painter(), &a.fx, "ghost");
    for (i, e) in items.iter().enumerate().rev() {
        let o = i as f32 * 7.0;
        art(a, ui, r.shrink(15.0).translate(vec2(o, -o)), e, 0.0, 0.95, 256);
    }
    if n > 1 {
        text(ui.painter(), orb, Align2::CENTER_CENTER, &n.to_string(), 13.0, 700, ink.full());
    }
    if let Some(v) = verb {
        let w = width(ui.painter(), &v, 13.0, 600) + 28.0;
        let q = Rect::from_center_size(pos2(r.center().x, r.max.y + 22.0), vec2(w, 30.0));
        let ink = Glass::sheet(vec![Drop::pill(q)]).paint(ui.painter(), &a.fx, "ghostverb");
        text(ui.painter(), q.center(), Align2::CENTER_CENTER, &v, 13.0, 600, ink.full());
    }
}

// ------------------------------------------------------------ a closer look

pub fn look(a: &mut App, ui: &mut Ui, full: Rect) {
    let ctx = ui.ctx().clone();
    let Some(l) = &a.look else { return };
    let (e, inside, born) = (l.entry.clone(), l.inside.clone(), l.born);
    let k = (((ctx.time() - born) / 0.22) as f32).clamp(0.0, 1.0);
    if k < 1.0 {
        ctx.request_repaint();
    }
    let s = 1.0 - (1.0 - k).powi(3);
    let away = shield(ui, full, "look");
    ui.painter().rect_filled(full, 0.0, Color32::from_rgba_unmultiplied(12, 6, 20, (185.0 * s) as u8));
    let room = Rect::from_min_max(full.min + vec2(80.0, 56.0), full.max - vec2(80.0, 104.0));
    let room = Rect::from_center_size(room.center(), room.size() * (0.94 + 0.06 * s));
    let body;
    let photo = matches!(e.kind, Kind::Photo | Kind::Video | Kind::Design) || e.kind == Kind::Doc && pictured(&e) == Some(false);
    let paper = Rect::from_center_size(room.center(), vec2(room.width().min(860.0), room.height()));
    // no larger than what is in it
    let paper = match &inside {
        Inside::List(v) if !photo => Rect::from_center_size(paper.center(), vec2(paper.width().min(560.0), paper.height().min((v.len() as f32 * 28.0 + 44.0).max(150.0)))),
        Inside::Text(t) if t.lines().take(40).count() < 40 && t.len() < 1500 => Rect::from_center_size(paper.center(), vec2(paper.width().min(680.0), paper.height().min(t.lines().map(|l| 1 + l.len() / 80).sum::<usize>() as f32 * 21.0 + 60.0).max(120.0))),
        _ => paper,
    };
    let sheet = |a: &App, ui: &Ui, r: Rect| Glass::sheet(vec![Drop::new(r, 28.0)]).alpha(s).paint(ui.painter(), &a.fx, "lookpaper");
    match &inside {
        Inside::Text(t) => {
            let ink = sheet(a, ui, paper);
            body = paper;
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(paper.shrink(26.0)).id_salt("looktext"));
            egui::ScrollArea::vertical().id_salt(("lookscroll", &e.path)).auto_shrink([false, false]).show(&mut c, |ui| {
                let mono = e.kind == Kind::Code || e.kind == Kind::Other;
                let f = if mono { egui::FontId::monospace(13.0) } else { font(500, 14.5) };
                // only as much as anyone reads at a glance
                let cut: String = t.lines().take(900).collect::<Vec<_>>().join("\n");
                ui.add(egui::Label::new(egui::RichText::new(cut).font(f).color(ink.full())).selectable(true).wrap());
            });
        }
        Inside::List(v) if !photo => {
            let ink = sheet(a, ui, paper);
            body = paper;
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(paper.shrink(20.0)).id_salt("looklist"));
            if v.is_empty() {
                text(ui.painter(), paper.center(), Align2::CENTER_CENTER, "Empty", 16.0, 600, ink.dim());
            }
            egui::ScrollArea::vertical().id_salt(("looklist", &e.path)).auto_shrink([false, false]).show_rows(&mut c, 28.0, v.len(), |ui, rows| {
                for i in rows {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::hover());
                    let n = v[i].trim_end_matches(['/', '\\']).trim_start_matches("./");
                    let g = if n.len() < v[i].trim_start_matches("./").len() { Kind::Folder } else { Kind::of(&files::ext(n)) };
                    icon(ui.painter(), pos2(r.min.x + 14.0, r.center().y), g.glyph(), 17.0, g.color(), true);
                    line(ui.painter(), pos2(r.min.x + 34.0, r.center().y), Align2::LEFT_CENTER, n, 14.0, 500, ink.full(), r.width() - 40.0);
                }
            });
        }
        _ => {
            let big = photo.then(|| a.pics.contain(ui.painter(), room, 16.0, &e, 1600, false, s)).flatten();
            match big {
                Some(r) => {
                    body = r;
                    if e.kind == Kind::Video {
                        let h = touch(ui, Rect::from_center_size(r.center(), Vec2::splat(92.0)), "lookplay", "Play");
                        let ink = Glass::clear(vec![Drop::orb(r.center(), 42.0 + 3.0 * h.hover).lift(0.4)]).paint(ui.painter(), &a.fx, "lookplay");
                        icon(ui.painter(), r.center() + vec2(2.0, 0.0), ic::PLAY, 34.0, ink.full(), true);
                        if h.r.clicked() {
                            a.open(&ctx, &e, false);
                        }
                    }
                }
                None => {
                    // the small picture stands in until the large one is ready
                    let q = Rect::from_center_size(room.center(), Vec2::splat(260.0 * (0.9 + 0.1 * s)));
                    art(a, ui, q, &e, 0.0, s, 256);
                    body = q;
                }
            }
        }
    }
    // caption, with the way to the next one
    let sub = if e.dir { "Folder".to_string() } else { format!("{} \u{b7} {} \u{b7} {}", if e.ext().is_empty() { e.kind.one().into() } else { e.ext().to_uppercase() }, files::size(e.size), files::when(e.arrived())) };
    let w = width(ui.painter(), &e.nice, 15.0, 600).max(width(ui.painter(), &sub, 12.5, 500)).min(full.width() - 420.0) + 48.0;
    let pill = Rect::from_center_size(pos2(full.center().x, full.max.y - 50.0), vec2(w, 54.0));
    let (lo, ro, oo) = (pos2(pill.min.x - 40.0, pill.center().y), pos2(pill.max.x + 40.0, pill.center().y), pos2(pill.max.x + 104.0, pill.center().y));
    let ink = Glass::clear(vec![Drop::pill(pill), Drop::orb(lo, 25.0), Drop::orb(ro, 25.0), Drop::orb(oo, 25.0)]).merge(10.0).alpha(s).paint(ui.painter(), &a.fx, "lookcap");
    line(ui.painter(), pill.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, &e.nice, 15.0, 600, ink.full(), w - 40.0);
    line(ui.painter(), pill.center() + vec2(0.0, 11.0), Align2::CENTER_CENTER, &sub, 12.5, 500, ink.dim(), w - 40.0);
    shield(ui, pill, "lookpill");
    let here = a.t().order.iter().position(|i| a.t().items[*i].path == e.path);
    let mut to = None;
    if icon_button(ui, lo, 20.0, ic::CARET_LEFT, ink, "lookprev", "Previous", false).r.clicked() {
        to = here.and_then(|i| i.checked_sub(1));
    }
    if icon_button(ui, ro, 20.0, ic::CARET_RIGHT, ink, "looknext", "Next", false).r.clicked() {
        to = here.map(|i| i + 1).filter(|i| *i < a.t().order.len());
    }
    if icon_button(ui, oo, 20.0, ic::ARROW_SQUARE_OUT, ink, "lookopen", "Open  Enter", false).r.clicked() {
        a.look = None;
        return a.open(&ctx, &e, false);
    }
    if let Some(i) = to && let Some(n) = a.t().entry(i).cloned() {
        choose(a, i, false, false);
        a.tm().show_at = true;
        return a.look_at(&ctx, n);
    }
    if away.clicked() && !away.interact_pointer_pos().is_some_and(|p| body.contains(p)) {
        a.look = None;
    }
}
