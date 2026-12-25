//! Home, the space map, settings, and the sheets that ask before something happens.
use crate::app::{App, Place, Sheet, room_ink};
use crate::browse::{art, centred, mix};
use crate::chrome::{TOP, field, shield, tube};
use crate::files::{self, Entry, Kind, SHELVES};
use crate::glass::{Drop, Glass, Ink, spring};
use crate::ops::{Clash, Job};
use crate::system;
use crate::tidy::How;
use crate::ui::*;
use crate::walk::Map;
use eframe::egui::{self, Align2, Color32, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;

fn on_accent(a: &App) -> Color32 {
    if a.dark() { Color32::from_rgb(20, 18, 28) } else { Color32::WHITE }
}
fn enter_page(a: &App, ui: &mut Ui) -> f32 {
    let age = ((ui.ctx().time() - a.t().born) / 0.32).clamp(0.0, 1.0) as f32;
    if age < 1.0 {
        ui.ctx().request_repaint();
    }
    (1.0 - age).powi(3) * 14.0
}

/// The scroll bar stays below the glass at the top, so it never runs under the window buttons.
pub fn bar(area: Rect) -> Rect {
    Rect::from_min_max(pos2(area.min.x, TOP + 4.0), pos2(area.max.x, area.max.y - 14.0))
}
fn theme_height(w: f32) -> f32 {
    if w < 460.0 { 218.0 } else { 102.0 }
}

// ------------------------------------------------------------ welcome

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
    text(ui.painter(), pos2(x, y + 40.0 + 12.0 * (1.0 - k)), Align2::CENTER_CENTER, "Stow", 46.0, 700, fade(ink, k));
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

// ------------------------------------------------------------ home

pub fn home(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let out = egui::ScrollArea::vertical().scroll_bar_rect(bar(area)).id_salt(("home", a.t().id)).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let drop = enter_page(a, ui);
        let tabs = if a.tabs.len() > 1 { 38.0 } else { 0.0 };
        let w = (area.width() - 56.0).min(1180.0);
        let x = area.min.x + (area.width() - w) / 2.0;
        let ink = a.ink();
        let block = |ui: &mut Ui, h: f32| Rect::from_min_size(pos2(x, ui.allocate_exact_size(vec2(area.width(), h), Sense::hover()).0.min.y), vec2(w, h));
        ui.add_space(TOP + tabs + 22.0 + drop);

        // greeting
        let r = block(ui, 92.0);
        let hour = files::local(files::now()).hh;
        let hi = match hour {
            5..=11 => "Good morning",
            12..=17 => "Good afternoon",
            _ => "Good evening",
        };
        text(ui.painter(), pos2(r.min.x, r.min.y + 24.0), Align2::LEFT_CENTER, hi, 38.0, 700, ink);
        let today = files::local(files::now()).day();
        let fresh = a.lib.files.iter().take(400).filter(|e| files::local(e.arrived()).day() == today).count();
        let free: u64 = a.drives.iter().map(|d| d.free).sum();
        let s = if fresh > 0 { format!("{} today \u{b7} {} free", files::count(fresh, "new file"), files::size(free)) } else { format!("{} free", files::size(free)) };
        text(ui.painter(), pos2(r.min.x + 2.0, r.min.y + 62.0), Align2::LEFT_CENTER, &s, 15.5, 500, fade(ink, 0.75));

        // latest
        let recent: Vec<Entry> = a.lib.files.iter().filter(|e| e.kind != Kind::App || e.ext() != "lnk").take(24).cloned().collect();
        if !recent.is_empty() {
            let r = block(ui, 38.0);
            heading(ui, r, "Just in", ink);
            let n = ((w + 14.0) / 176.0).floor().max(2.0);
            let cw = (w - 14.0 * (n - 1.0)) / n;
            let r = block(ui, 178.0);
            for (i, e) in recent.iter().take(n as usize).enumerate() {
                card(a, ui, Rect::from_min_size(pos2(r.min.x + (cw + 14.0) * i as f32, r.min.y), vec2(cw, 164.0)), e, i);
            }
        } else if a.lib_busy {
            let r = block(ui, 60.0);
            text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, "Finding your files\u{2026}", 15.0, 500, fade(ink, 0.75));
        }

        // places
        let r = block(ui, 38.0);
        heading(ui, r, "Places", ink);
        let mut dirs: Vec<Entry> = a.spots.iter().filter_map(|s| Entry::at(&s.path, false)).collect();
        dirs.extend(a.cfg.pins.iter().filter_map(|p| Entry::at(p.as_ref(), false)));
        let n = ((w + 10.0) / 150.0).floor().clamp(3.0, dirs.len().max(3) as f32);
        let cw = (w - 10.0 * (n - 1.0)) / n;
        let rows = (dirs.len() as f32 / n).ceil();
        let r = block(ui, rows * 152.0 + 4.0);
        for (i, e) in dirs.iter().enumerate() {
            let q = Rect::from_min_size(pos2(r.min.x + (cw + 10.0) * (i as f32 % n), r.min.y + 152.0 * (i as f32 / n).floor()), vec2(cw, 144.0));
            let t = touch(ui, q, ("place", i), &e.name);
            let lit = a.target(ui, q, &e.path);
            ui.painter().rect_filled(q, 24.0, a.veil(0.16 + 0.20 * t.hover.clamp(0.0, 1.0) + 0.3 * lit));
            art(a, ui, Rect::from_min_max(q.min + vec2(16.0, 14.0), q.max - vec2(16.0, 40.0)).expand(3.0 * t.hover - 4.0 * t.press), e, t.hover + lit, 1.0, 256);
            centred(ui.painter(), pos2(q.center().x, q.max.y - 31.0), &e.name, 14.0, 600, ink, cw - 14.0, 1);
            if t.r.clicked() {
                a.go(&ctx, Place::Dir(e.path.clone()));
            }
            if t.r.middle_clicked() {
                a.new_tab(&ctx, Place::Dir(e.path.clone()));
            }
        }

        // shelves
        let r = block(ui, 38.0);
        heading(ui, r, "Shelves", ink);
        let mut shelves: Vec<(Place, &'static str, String, String, Color32)> = SHELVES
            .iter()
            .filter_map(|k| {
                let (n, b) = a.totals.get(k).copied()?;
                Some((Place::Shelf(*k), k.glyph(), k.plural().to_string(), format!("{} \u{b7} {}", files::count(n, "file"), files::size(b)), k.color()))
            })
            .collect();
        if !a.lib.projects.is_empty() {
            shelves.push((Place::Projects, ic::CODE, "Projects".into(), files::count(a.lib.projects.len(), "project"), Kind::Code.color()));
        }
        let n = ((w + 10.0) / 270.0).floor().max(1.0);
        let cw = (w - 10.0 * (n - 1.0)) / n;
        let r = block(ui, (shelves.len() as f32 / n).ceil() * 76.0 + 6.0);
        for (i, (p, g, l, s, c)) in shelves.into_iter().enumerate() {
            let q = Rect::from_min_size(pos2(r.min.x + (cw + 10.0) * (i as f32 % n), r.min.y + 76.0 * (i as f32 / n).floor()), vec2(cw, 66.0));
            let t = touch(ui, q, ("shelf", i), &l);
            ui.painter().rect_filled(q, 22.0, a.veil(0.22 + 0.20 * t.hover.clamp(0.0, 1.0)));
            let o = pos2(q.min.x + 35.0, q.center().y);
            ui.painter().circle_filled(o, 21.0 + 2.0 * t.hover - 2.0 * t.press, c);
            ui.painter().circle_filled(o - vec2(0.0, 1.2), 19.5 + 2.0 * t.hover - 2.0 * t.press, mix(c, Color32::WHITE, 0.10));
            icon(ui.painter(), o, g, 21.0 + 2.0 * t.hover, Color32::WHITE, true);
            line(ui.painter(), pos2(q.min.x + 68.0, q.center().y - 10.0), Align2::LEFT_CENTER, &l, 15.5, 600, ink, cw - 80.0);
            line(ui.painter(), pos2(q.min.x + 68.0, q.center().y + 11.0), Align2::LEFT_CENTER, &s, 12.5, 500, fade(ink, 0.7), cw - 80.0);
            if t.r.clicked() {
                a.go(&ctx, p);
            }
        }

        // drives
        let r = block(ui, 38.0);
        heading(ui, r, "Drives", ink);
        for d in a.drives.clone() {
            let r = block(ui, 88.0);
            let q = Rect::from_min_size(r.min, vec2(w, 78.0));
            let t = touch(ui, q, ("homedrive", &d.path), &d.name);
            let lit = a.target(ui, q, &d.path);
            ui.painter().rect_filled(q, 24.0, a.veil(0.22 + 0.16 * t.hover.clamp(0.0, 1.0) + 0.2 * lit));
            icon(ui.painter(), pos2(q.min.x + 34.0, q.center().y), ic::HARD_DRIVE, 28.0, ink, true);
            text(ui.painter(), pos2(q.min.x + 66.0, q.min.y + 24.0), Align2::LEFT_CENTER, &d.name, 15.5, 600, ink);
            let bw = w - 66.0 - 200.0;
            text(ui.painter(), pos2(q.min.x + 66.0 + bw, q.min.y + 24.0), Align2::RIGHT_CENTER, &format!("{} free of {}", files::size(d.free), files::size(d.total)), 13.0, 500, fade(ink, 0.75));
            tube(ui, Rect::from_min_size(pos2(q.min.x + 66.0, q.min.y + 42.0), vec2(bw, 16.0)), &d, room_ink(a), a.theme().accent);
            let b = Rect::from_center_size(pos2(q.max.x - 92.0, q.center().y), vec2(146.0, 36.0));
            let go = t.r.clicked();
            if solid(ui, b, &format!("sp{}", d.name), ic::CHART_PIE_SLICE, "What is on it", on_accent(a), a.theme().accent) {
                a.go(&ctx, Place::Space(Some(d.path.clone())));
            } else if go {
                a.go(&ctx, Place::Dir(d.path));
            }
        }
        ui.add_space(50.0);
    });
    a.tm().scroll = out.state.unclamped_offset().y;
}
fn heading(ui: &Ui, r: Rect, s: &str, ink: Color32) {
    text(ui.painter(), pos2(r.min.x + 2.0, r.min.y + 17.0), Align2::LEFT_CENTER, s, 18.0, 700, ink);
}
fn card(a: &mut App, ui: &mut Ui, r: Rect, e: &Entry, i: usize) {
    let ctx = ui.ctx().clone();
    let t = touch(ui, r, ("recent", i), &e.nice);
    let q = r.expand(2.0 * t.hover - 3.0 * t.press);
    ui.painter().rect_filled(q, 22.0, a.veil(0.24 + 0.18 * t.hover.clamp(0.0, 1.0)));
    let pic = Rect::from_min_size(q.min + vec2(6.0, 6.0), vec2(q.width() - 12.0, 98.0));
    let shown = e.picture() && a.pics.cover(ui.painter(), pic, 17.0, e, 256, 1.0);
    if !shown {
        ui.painter().rect_filled(pic, 17.0, fade(e.kind.color(), 0.14));
        art(a, ui, pic.shrink2(vec2(10.0, 12.0)), e, t.hover, 1.0, 256);
    } else if e.kind == Kind::Video {
        icon(ui.painter(), pic.left_bottom() + vec2(17.0, -17.0), ic::PLAY, 17.0, Color32::from_white_alpha(235), true);
    }
    line(ui.painter(), pos2(q.min.x + 14.0, pic.max.y + 19.0), Align2::LEFT_CENTER, &e.nice, 13.5, 600, a.ink(), q.width() - 26.0);
    let d = e.path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    line(ui.painter(), pos2(q.min.x + 14.0, pic.max.y + 39.0), Align2::LEFT_CENTER, &format!("{} \u{b7} {d}", files::when(e.arrived())), 12.0, 500, fade(a.ink(), 0.68), q.width() - 26.0);
    tooltip(ui, &t.r, &e.name);
    if t.r.clicked() {
        if a.pick.is_some() { a.open(&ctx, e, false) } else { a.look_at(&ctx, e.clone()) }
    }
    if t.r.double_clicked() {
        a.look = None;
        a.open(&ctx, e, false);
    }
    if t.r.secondary_clicked() {
        // its own folder, with it picked, is where its menu makes sense
        a.go(&ctx, Place::Dir(e.path.parent().unwrap_or(&e.path).to_path_buf()));
        a.pick_later(e.path.clone());
    }
}

// ------------------------------------------------------------ space

/// Squares as near to square as they come, largest first.
fn squarify(mut r: Rect, sizes: &[f64]) -> Vec<Rect> {
    let total: f64 = sizes.iter().sum();
    let mut out = vec![];
    if total <= 0.0 {
        return out;
    }
    let k = r.area() as f64 / total;
    let mut i = 0;
    while i < sizes.len() {
        let side = r.width().min(r.height()).max(0.01) as f64;
        let worst = |sum: f64, lo: f64, hi: f64| (side * side * hi / (sum * sum)).max(sum * sum / (side * side * lo));
        let (mut sum, mut j, mut best) = (0.0, i, f64::MAX);
        while j < sizes.len() {
            let v = (sizes[j] * k).max(1e-6);
            let w = worst(sum + v, v, sizes[i] * k);
            if w > best {
                break;
            }
            (best, sum) = (w, sum + v);
            j += 1;
        }
        let thick = (sum / side) as f32;
        let mut at = 0.0f32;
        for s in &sizes[i..j] {
            let len = ((s * k) / sum * side) as f32;
            out.push(if r.width() >= r.height() { Rect::from_min_size(pos2(r.min.x, r.min.y + at), vec2(thick, len)) } else { Rect::from_min_size(pos2(r.min.x + at, r.min.y), vec2(len, thick)) });
            at += len;
        }
        if r.width() >= r.height() { r.min.x += thick } else { r.min.y += thick }
        i = j;
    }
    out
}
#[derive(Clone)]
struct Piece {
    name: String,
    size: u64,
    node: Option<usize>,
    kind: Kind,
}
fn pieces(m: &Map, at: usize, most: usize) -> Vec<Piece> {
    let n = &m.nodes[at];
    let mut v: Vec<Piece> = n.kids.iter().map(|k| Piece { name: m.nodes[*k].name.clone(), size: m.nodes[*k].size, node: Some(*k), kind: Kind::Folder }).collect();
    v.extend(n.big.iter().map(|(s, b)| Piece { name: s.clone(), size: *b, node: None, kind: Kind::of(&files::ext(s)) }));
    v.sort_by_key(|p| std::cmp::Reverse(p.size));
    v.truncate(most);
    // too small to see
    let least = n.size / 900;
    v.retain(|p| p.size > least);
    let rest = n.size.saturating_sub(v.iter().map(|p| p.size).sum());
    if rest > least {
        v.push(Piece { name: "Everything smaller".into(), size: rest, node: None, kind: Kind::Other });
    }
    v
}
pub fn space(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    enter_page(a, ui);
    let ink = a.ink();
    let top = TOP + if a.tabs.len() > 1 { 40.0 } else { 0.0 };
    let r = Rect::from_min_max(pos2(area.min.x + 24.0, top + 8.0), area.max - vec2(24.0, 20.0));
    if a.space.map.is_none() {
        let (f, b) = (a.space.tally.files.load(Relaxed), a.space.tally.bytes.load(Relaxed));
        let c = r.center();
        // filling up as it is read
        let used = a.drives.iter().find(|d| d.path == a.space.root).map(|d| d.total - d.free).unwrap_or(0);
        let k = if used > 0 { (b as f32 / used as f32).min(0.98) } else { 0.0 };
        text(ui.painter(), c - vec2(0.0, 60.0), Align2::CENTER_CENTER, &format!("Reading {}", Place::Dir(a.space.root.clone()).title()), 26.0, 700, ink);
        text(ui.painter(), c - vec2(0.0, 24.0), Align2::CENTER_CENTER, &format!("{}, {}", files::count(f, "file"), files::size(b)), 15.0, 500, fade(ink, 0.75));
        let bar = Rect::from_center_size(c + vec2(0.0, 16.0), vec2(360.0, 14.0));
        tube(ui, bar, &files::Drive { path: "reading".into(), name: String::new(), total: 10000, free: (10000.0 * (1.0 - k)) as u64 + 501 }, room_ink(a), a.theme().accent);
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        return;
    }
    let m = a.space.map.take().unwrap();
    let at = a.space.at.min(m.nodes.len() - 1);
    let mut go = None;
    // the way back up
    let mut chain = vec![at];
    while *chain.last().unwrap() != 0 {
        chain.push(m.nodes[*chain.last().unwrap()].up);
    }
    let mut x = r.min.x + 2.0;
    for (i, k) in chain.iter().rev().enumerate() {
        let last = *k == at;
        let n = if *k == 0 { Place::Dir(m.root.clone()).title() } else { m.nodes[*k].name.clone() };
        let size = if last { 28.0 } else { 18.0 };
        let g = line(ui.painter(), pos2(x, r.min.y + 24.0), Align2::LEFT_CENTER, &n, size, 700, if last { ink } else { fade(ink, 0.6) }, 320.0);
        if !last && touch(ui, g.expand(4.0), ("spacecrumb", i), &n).r.clicked() {
            go = Some(*k);
        }
        x = g.max.x + 10.0;
        if !last {
            icon(ui.painter(), pos2(x + 4.0, r.min.y + 25.0), ic::CARET_RIGHT, 13.0, fade(ink, 0.5), false);
            x += 18.0;
        }
    }
    text(ui.painter(), pos2(r.min.x + 3.0, r.min.y + 56.0), Align2::LEFT_CENTER, &format!("{} in {}", files::size(m.nodes[at].size), files::count(m.nodes[at].files, "file")), 14.0, 500, fade(ink, 0.75));
    let mut open = None;
    let open_b = Rect::from_min_size(pos2(r.max.x - 128.0, r.min.y + 8.0), vec2(126.0, 34.0));
    if solid(ui, open_b, "openspace", ic::FOLDER_OPEN, "Open folder", on_accent(a), a.theme().accent) {
        open = Some(m.path(at));
    }
    let mut again = false;
    if icon_button(ui, pos2(open_b.min.x - 26.0, open_b.center().y), 18.0, ic::ARROW_CLOCKWISE, room_ink(a), "respace", "Read again", false).r.clicked() {
        again = true;
    }
    let mapr = Rect::from_min_max(pos2(r.min.x, r.min.y + 80.0), r.max);
    let v = pieces(&m, at, 40);
    let rects = squarify(mapr, &v.iter().map(|p| p.size as f64).collect::<Vec<_>>());
    for (i, (p, q)) in v.iter().zip(rects).enumerate() {
        let q = q.shrink(3.0);
        if q.width() < 3.0 || q.height() < 3.0 {
            continue;
        }
        let t = touch(ui, q, ("piece", at, i), &p.name);
        let c = if p.node.is_some() {
            // folders walk round the colour wheel from the accent, so neighbours tell apart
            let h = egui::ecolor::Hsva::from(a.theme().accent);
            Color32::from(egui::ecolor::Hsva::new((h.h + i as f32 * 0.071).fract(), 0.66, if a.dark() { 0.30 } else { 0.36 }, 1.0))
        } else {
            mix(p.kind.color(), Color32::GRAY, if p.kind == Kind::Other { 0.5 } else { 0.1 })
        };
        let q = q.expand(1.5 * t.hover - 2.0 * t.press);
        let rad = 14.0f32.min(q.width().min(q.height()) / 3.0);
        ui.painter().rect_filled(q, rad, mix(c, Color32::WHITE, 0.12 * t.hover.clamp(0.0, 1.0)));
        let head = q.height() > 34.0 && q.width() > 54.0;
        if let Some(n) = p.node.filter(|_| q.width() > 90.0 && q.height() > 90.0) {
            // one level deeper, faintly, so you can see where to go next
            let sub = pieces(&m, n, 14);
            let box_ = Rect::from_min_max(q.min + vec2(7.0, 46.0), q.max - vec2(7.0, 7.0));
            for (s, z) in sub.iter().zip(squarify(box_, &sub.iter().map(|p| p.size as f64).collect::<Vec<_>>())) {
                let z = z.shrink(1.5);
                if z.width() > 4.0 && z.height() > 4.0 {
                    ui.painter().rect_filled(z, 8.0f32.min(z.width().min(z.height()) / 3.0), Color32::from_white_alpha(34));
                    if z.width() > 70.0 && z.height() > 24.0 {
                        line(ui.painter(), z.min + vec2(8.0, 13.0), Align2::LEFT_CENTER, &s.name, 11.5, 500, Color32::from_white_alpha(215), z.width() - 14.0);
                    }
                }
            }
        }
        ui.painter().rect_filled(Rect::from_min_size(q.min + vec2(rad, 1.5), vec2((q.width() - rad * 2.0).max(0.0), 1.4)), 1.0, Color32::from_white_alpha(110));
        if head {
            line(ui.painter(), q.min + vec2(12.0, 15.0), Align2::LEFT_CENTER, &p.name, 14.0, 600, Color32::WHITE, q.width() - 20.0);
            if q.height() > 46.0 {
                line(ui.painter(), q.min + vec2(12.0, 32.0), Align2::LEFT_CENTER, &files::size(p.size), 12.0, 500, Color32::from_white_alpha(215), q.width() - 20.0);
            }
        }
        tooltip(ui, &t.r, &format!("{}  {}", p.name, files::size(p.size)));
        if t.r.clicked() {
            match p.node {
                Some(n) if m.nodes[n].kids.is_empty() && m.nodes[n].big.is_empty() => open = Some(m.path(n)),
                Some(mut n) => {
                    // straight through folders that hold little more than one other folder
                    while let [k, ..] = m.nodes[n].kids[..]
                        && m.nodes[k].size as f64 > m.nodes[n].size as f64 * 0.97
                        && !m.nodes[k].kids.is_empty()
                    {
                        n = k;
                    }
                    go = Some(n)
                }
                None if p.name != "Everything smaller" => {
                    a.pick_on_open = Some(m.path(at).join(&p.name));
                    open = Some(m.path(at));
                }
                None => open = Some(m.path(at)),
            }
        }
        if t.r.secondary_clicked() {
            open = Some(p.node.map(|n| m.path(n)).unwrap_or(m.path(at)));
        }
    }
    if let Some(g) = go {
        a.space.at = g;
        a.tm().born = ctx.time();
    }
    a.space.map = Some(m);
    if again {
        let root = a.space.root.clone();
        a.scan_space(&ctx, root);
    }
    if let Some(p) = open {
        a.go(&ctx, Place::Dir(p));
        if let Some(f) = a.pick_on_open.take() {
            a.pick_later(f);
        }
    }
}

// ------------------------------------------------------------ settings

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
        ui.add_space(TOP + 14.0 + d);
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
        group(a, ui, area, "Files", 4.0, |a, g| {
            if g.switch("Tidy names", &mut a.cfg.clean) {
                a.scan_library(&ctx);
            }
            g.switch("Show hidden files", &mut a.cfg.hidden);
            g.switch("Show the type under each file", &mut a.cfg.exts);
            g.switch("Open with a single click", &mut a.cfg.single);
        });
        group(a, ui, area, "Tidy up", 2.0, |a, g| {
            if g.switch("Keep Downloads tidy by itself", &mut a.cfg.auto_tidy) {
                // only what arrives from now on
                a.cfg.tidy_since = files::now();
            }
            g.switch("Tidy the names of files too", &mut a.cfg.tidy_names);
        });
        group(a, ui, area, "File Explorer", 4.0, |a, g| {
            let mut on = a.taken;
            if g.switch("Open folders in Stow", &mut on) && !crate::testing() {
                if on {
                    if let Err(e) = system::take_over(&system::exe()) {
                        a.moan(format!("Windows refused: {e}"));
                    }
                } else {
                    system::give_back();
                }
                a.taken = system::taken_over();
            }
            if g.switch("Catch \u{201c}Show in folder\u{201d}", &mut a.cfg.catch) {
                system::set_catch(a.cfg.catch);
            }
            g.switch("Stay ready in the background", &mut a.cfg.stay);
            if g.switch("Start with Windows", &mut a.cfg.autostart) && !crate::testing() {
                system::autostart(a.cfg.autostart);
            }
        });
        group(a, ui, area, "This app", 1.0, |a, g| {
            if g.button("Quit Stow completely", "Quit") {
                a.sheet = Sheet::Leave;
            }
        });
        let keys = [
            ("Type", "Find in this folder"),
            ("Ctrl F", "Find"),
            ("Space", "A closer look"),
            ("Enter", "Open"),
            ("F2", "Rename, or rename many"),
            ("Del", "Move to the bin"),
            ("Shift Del", "Erase for good"),
            ("Ctrl Z  Ctrl Y", "Undo, redo"),
            ("Ctrl C X V", "Copy, cut, paste"),
            ("Ctrl D", "Duplicate"),
            ("Ctrl Shift N", "New folder"),
            ("Ctrl L", "Type a path"),
            ("Ctrl T  Ctrl W", "New tab, close tab"),
            ("Ctrl Tab", "Next tab"),
            ("Alt \u{2190} \u{2192} \u{2191}", "Back, forward, up"),
            ("Ctrl wheel", "Bigger or smaller"),
            ("Ctrl 1 2 3 4", "Automatic, grid, list, gallery"),
            ("Ctrl H", "Hidden files"),
            ("Alt P", "Details"),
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
        text(ui.painter(), r.center(), Align2::CENTER_CENTER, concat!("Stow ", env!("CARGO_PKG_VERSION")), 12.5, 500, fade(a.ink(), 0.75));
    });
    a.tm().scroll = out.state.unclamped_offset().y;
}

// ------------------------------------------------------------ sheets

struct Ask<'a> {
    title: String,
    body: String,
    buttons: Vec<(&'a str, bool)>,
}
/// A question on glass. Returns which button was pressed.
fn ask(a: &App, ui: &mut Ui, full: Rect, q: Ask, extra: f32, mut draw: impl FnMut(&mut Ui, Rect, Ink)) -> Option<usize> {
    let ctx = ui.ctx().clone();
    let k = spring(&ctx, Id::unique("sheetk"), 1.0, 420.0, 28.0);
    ui.painter().rect_filled(full, 0.0, Color32::from_rgba_unmultiplied(14, 6, 24, (110.0 * k.clamp(0.0, 1.0)) as u8));
    let w = if extra > 0.0 { 600.0 } else { 440.0f32 }.min(full.width() - 40.0);
    let g = ui.painter().layout(q.body.clone(), font(500, 14.5), Color32::WHITE, w - 60.0);
    let h = 76.0 + g.size().y + extra + 74.0;
    let r = Rect::from_center_size(full.center(), vec2(w, h) * (0.92 + 0.08 * k));
    let ink = Glass::sheet(vec![Drop::new(r, 32.0)]).paint(ui.painter(), &a.fx, "sheet");
    shield(ui, r, "sheetbody");
    text(ui.painter(), pos2(r.min.x + 30.0, r.min.y + 38.0), Align2::LEFT_CENTER, &q.title, 21.0, 700, ink.full());
    ui.painter().galley_with_override_text_color(pos2(r.min.x + 30.0, r.min.y + 62.0), g.clone(), ink.a(0.85));
    if extra > 0.0 {
        draw(ui, Rect::from_min_size(pos2(r.min.x + 30.0, r.min.y + 76.0 + g.size().y), vec2(w - 60.0, extra)), ink);
    }
    let mut x = r.max.x - 24.0;
    let mut hit = None;
    for (i, (b, main)) in q.buttons.iter().enumerate() {
        let bw = width(ui.painter(), b, 14.5, 600) + 40.0;
        let s = Rect::from_min_size(pos2(x - bw, r.max.y - 58.0), vec2(bw, 40.0));
        x -= bw + 8.0;
        let (fg, bg) = if *main { (on_accent(a), a.theme().accent) } else { (ink.full(), ink.a(0.13)) };
        if solid(ui, s, &format!("ask{i}{b}"), "", b, fg, bg) {
            hit = Some(i);
        }
    }
    if ctx.input(|i| i.key_pressed(Key::Enter)) && ctx.cumulative_frame_nr() > ctx.data(|d| d.get_temp::<u64>(Id::unique("sheetborn"))).unwrap_or(0) + 3 {
        hit = q.buttons.iter().position(|b| b.1).or(hit);
    }
    hit
}
pub fn sheet(a: &mut App, ui: &mut Ui, full: Rect) {
    let ctx = ui.ctx().clone();
    let last = ctx.data(|d| d.get_temp::<u64>(Id::unique("sheetseen"))).unwrap_or(0);
    let now = ctx.cumulative_frame_nr();
    if last + 2 < now {
        crate::glass::spring_reset(&ctx, Id::unique("sheetk"), 0.0);
        ctx.data_mut(|d| d.insert_temp(Id::unique("sheetborn"), now));
    }
    ctx.data_mut(|d| d.insert_temp(Id::unique("sheetseen"), now));
    let away = shield(ui, full, "sheet");
    let s = std::mem::replace(&mut a.sheet, Sheet::None);
    let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let things = |v: &[PathBuf]| if v.len() == 1 { format!("\u{201c}{}\u{201d}", name(&v[0])) } else { files::count(v.len(), "item") };
    let q = |t: &str, b: String, l: Vec<(&'static str, bool)>| Ask { title: t.into(), body: b, buttons: l };
    let none = |_: &mut Ui, _: Rect, _: Ink| {};
    if away.clicked() {
        return;
    }
    a.sheet = match s {
        Sheet::None => Sheet::None,
        Sheet::Clash { from, to, copy, same } => {
            let t = Place::Dir(to.clone()).title();
            let b = if same.len() == 1 { format!("{t} already has something called {}.", things(&same)) } else { format!("{t} already has {} of the same name.", files::count(same.len(), "item")) };
            let mut l = vec![("Keep both", true), ("Replace", false)];
            if same.len() < from.len() {
                l.push(("Skip those", false));
            }
            l.push(("Cancel", false));
            let n = l.len();
            let job = |from, to, clash| if copy { Job::Copy { from, to, clash } } else { Job::Move { from, to, clash } };
            match ask(a, ui, full, q("Already there", b, l), 0.0, none) {
                Some(0) => a.run(&ctx, job(from, to, Clash::KeepBoth), false),
                Some(1) => a.run(&ctx, job(from, to, Clash::Replace), false),
                Some(i) if i + 1 == n => {}
                Some(_) => a.run(&ctx, job(from.into_iter().filter(|f| !same.contains(f)).collect(), to, Clash::KeepBoth), false),
                None => return a.sheet = Sheet::Clash { from, to, copy, same },
            }
            Sheet::None
        }
        Sheet::Erase(v) => match ask(a, ui, full, q("Erase for good?", format!("{} will not go to the bin and cannot be brought back.", things(&v)), vec![("Erase", false), ("Keep", true)]), 0.0, none) {
            Some(0) => {
                a.run(&ctx, Job::Erase(v), false);
                Sheet::None
            }
            Some(_) => Sheet::None,
            None => Sheet::Erase(v),
        },
        Sheet::EmptyBin => match ask(a, ui, full, q("Empty the bin?", "Everything in it is gone for good.".into(), vec![("Empty", false), ("Keep", true)]), 0.0, none) {
            Some(0) => {
                match crate::ops::empty_bin() {
                    Ok(_) => a.say("The bin is empty"),
                    Err(e) if e.trim().is_empty() => a.say("The bin was already empty"),
                    Err(e) => a.moan(e),
                }
                a.load(&ctx, a.tab, false);
                Sheet::None
            }
            Some(_) => Sheet::None,
            None => Sheet::EmptyBin,
        },
        Sheet::Leave => match ask(a, ui, full, q("Quit Stow?", String::new(), vec![("Quit", false), ("Stay", true)]), 0.0, none) {
            Some(0) => {
                a.leaving = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                Sheet::None
            }
            Some(_) => Sheet::None,
            None => Sheet::Leave,
        },
        Sheet::Tidy(mut t) => {
            if t.heaps.is_empty() {
                a.say("Nothing loose here to put away");
                return;
            }
            let n = t.count();
            let b = format!("{} in {}", files::count(n, "loose file"), Place::Dir(t.dir.clone()).title());
            let (accent, mark) = (a.theme().accent, on_accent(a));
            let rows = t.heaps.len() as f32;
            let extra = rows * 44.0 + 60.0;
            let mut names = t.names;
            let heaps = &mut t.heaps;
            let hit = ask(a, ui, full, q("Tidy up", b, vec![("Tidy up", true), ("Cancel", false)]), extra, |ui, r, ink| {
                for (i, h) in heaps.iter_mut().enumerate() {
                    let q = Rect::from_min_size(pos2(r.min.x - 8.0, r.min.y + 8.0 + 44.0 * i as f32), vec2(r.width() + 16.0, 40.0));
                    let t = touch(ui, q, ("heap", i), h.folder);
                    ui.painter().rect_filled(q, 14.0, ink.a(0.08 * t.hover.clamp(0.0, 1.0)));
                    if t.r.clicked() {
                        h.on = !h.on;
                    }
                    check(ui, pos2(q.min.x + 22.0, q.center().y), h.on, accent, mark, ink);
                    let dim = if h.on { ink } else { ink.fade_to(0.5) };
                    ui.painter().circle_filled(pos2(q.min.x + 56.0, q.center().y), 14.0, fade(h.kind.color(), dim.1));
                    icon(ui.painter(), pos2(q.min.x + 56.0, q.center().y), h.kind.glyph(), 15.0, Color32::WHITE, true);
                    text(ui.painter(), pos2(q.min.x + 80.0, q.center().y), Align2::LEFT_CENTER, h.folder, 14.5, 600, dim.full());
                    let s: Vec<String> = h.items.iter().take(4).map(|e| e.nice.clone()).collect();
                    line(ui.painter(), pos2(q.min.x + 224.0, q.center().y), Align2::LEFT_CENTER, &s.join(", "), 12.5, 500, dim.a(0.65), q.width() - 290.0);
                    text(ui.painter(), pos2(q.max.x - 14.0, q.center().y), Align2::RIGHT_CENTER, &h.items.len().to_string(), 14.0, 600, dim.full());
                }
                let q = Rect::from_min_size(pos2(r.min.x - 8.0, r.max.y - 48.0), vec2(r.width() + 16.0, 38.0));
                if touch(ui, q, "tidynames", "Tidy names").r.clicked() {
                    names = !names;
                }
                check(ui, pos2(q.min.x + 22.0, q.center().y), names, accent, mark, ink);
                text(ui.painter(), pos2(q.min.x + 44.0, q.center().y), Align2::LEFT_CENTER, "Give them tidy names as well", 14.0, 500, ink.full());
            });
            t.names = names;
            a.cfg.tidy_names = names;
            match hit {
                Some(0) => {
                    if let Some(j) = t.job() {
                        a.run(&ctx, j, false);
                    }
                    Sheet::None
                }
                Some(_) => Sheet::None,
                None => Sheet::Tidy(t),
            }
        }
        Sheet::Batch(mut b) => {
            let n = b.items.len();
            let show = n.min(7);
            let accent = a.theme().accent;
            let hit = ask(a, ui, full, q(&format!("Rename {}", files::count(n, "item")), String::new(), vec![("Rename", true), ("Cancel", false)]), 104.0 + show as f32 * 28.0, |ui, r, ink| {
                let w = r.width() / 3.0;
                for (i, (l, h)) in [("Number them", How::Number), ("Replace words", How::Replace), ("Tidy names", How::Clean)].into_iter().enumerate() {
                    let q = Rect::from_min_size(pos2(r.min.x + w * i as f32, r.min.y + 8.0), vec2(w - 6.0, 36.0));
                    let on = b.how == h;
                    if solid(ui, q, l, "", l, if on { Color32::WHITE } else { ink.full() }, if on { mix(accent, Color32::BLACK, if accent.r() > 150 { 0.45 } else { 0.0 }) } else { ink.a(0.10) }) {
                        b.how = h;
                    }
                }
                let y = r.min.y + 54.0;
                let line_in = |ui: &mut Ui, x: f32, w: f32, id: &str, s: &mut String, hint: &str| {
                    let q = Rect::from_min_size(pos2(x, y), vec2(w, 36.0));
                    ui.painter().rect_filled(q, 13.0, ink.a(0.10));
                    field(ui, q.shrink2(vec2(14.0, 0.0)), id, s, hint, ink, 14.5);
                };
                match b.how {
                    How::Number => line_in(ui, r.min.x, r.width(), "bbase", &mut b.base, "Name"),
                    How::Replace => {
                        let h = r.width() / 2.0;
                        line_in(ui, r.min.x, h - 5.0, "bfind", &mut b.find, "Find");
                        line_in(ui, r.min.x + h + 5.0, h - 5.0, "bwith", &mut b.with, "Replace with");
                    }
                    How::Clean => {}
                }
                for i in 0..show {
                    let y = r.min.y + 112.0 + 28.0 * i as f32;
                    let h = r.width() / 2.0;
                    let new = b.name(i);
                    let same = new == b.items[i].name;
                    line(ui.painter(), pos2(r.min.x + 4.0, y), Align2::LEFT_CENTER, &b.items[i].name, 13.0, 500, ink.a(0.6), h - 34.0);
                    icon(ui.painter(), pos2(r.min.x + h - 12.0, y), ic::ARROW_RIGHT, 13.0, ink.a(0.5), false);
                    line(ui.painter(), pos2(r.min.x + h + 6.0, y), Align2::LEFT_CENTER, &new, 13.0, 600, if same { ink.a(0.5) } else { ink.full() }, h - 10.0);
                }
            });
            match hit {
                Some(0) => {
                    match b.job() {
                        Some(j) => a.run(&ctx, j, false),
                        None => a.say("The names are already like that"),
                    }
                    Sheet::None
                }
                Some(_) => Sheet::None,
                None => Sheet::Batch(b),
            }
        }
    };
}
fn check(ui: &Ui, c: egui::Pos2, on: bool, accent: Color32, mark: Color32, ink: Ink) {
    let r = Rect::from_center_size(c, Vec2::splat(20.0));
    if on {
        ui.painter().rect_filled(r, 7.0, accent);
        icon(ui.painter(), c, ic::CHECK, 13.0, mark, false);
    } else {
        ui.painter().rect_stroke(r, 7.0, Stroke::new(1.6, ink.a(0.5)), StrokeKind::Inside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn squares_fill_the_space() {
        let r = Rect::from_min_size(pos2(5.0, 7.0), vec2(600.0, 400.0));
        let s = [500.0, 300.0, 120.0, 60.0, 15.0, 4.0, 1.0];
        let v = squarify(r, &s);
        assert_eq!(v.len(), s.len());
        assert!((v.iter().map(|q| q.area()).sum::<f32>() - r.area()).abs() < 5.0);
        assert!((v[0].area() / r.area() - 0.5).abs() < 0.001);
        assert!(v.iter().all(|q| r.expand(0.5).contains_rect(*q)));
    }
}
