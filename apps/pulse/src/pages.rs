//! The pages: home, apps, performance, history, startup, cleaning up, tools, services, connections, people, details.
use crate::act::{self, From, Link, Service, Starter, Tip};
use crate::app::{Act, App, Page, Sel, room_ink};
use crate::chrome::{TOP, item, on_accent, open_menu, shield, tip};
use crate::glass::{Drop, Glass, spring};
use crate::know::{self, Safe};
use crate::probe::{Group, Kind, Proc};
use crate::trail::{self, Moment, POINTS};
use crate::ui::*;
use eframe::egui::{self, Align2, Color32, Id, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

pub fn show(a: &mut App, ui: &mut Ui, area: Rect) {
    match a.page {
        Page::Home => home(a, ui, area),
        Page::Apps => apps(a, ui, area),
        Page::Performance => performance(a, ui, area),
        Page::History => history(a, ui, area),
        Page::Startup => startup(a, ui, area),
        Page::Cleanup => cleanup(a, ui, area),
        Page::Tools => tools(a, ui, area),
        Page::Services => services(a, ui, area),
        Page::Connections => connections(a, ui, area),
        Page::Users => users(a, ui, area),
        Page::Details => details(a, ui, area),
        Page::Settings => crate::settings::settings(a, ui, area),
    }
}
pub fn enter_page(a: &App, ui: &mut Ui) -> f32 {
    let age = ((ui.ctx().time() - a.born) / 0.32).clamp(0.0, 1.0) as f32;
    if age < 1.0 {
        ui.ctx().request_repaint();
    }
    (1.0 - age).powi(3) * 14.0
}
/// The scroll bar stays below the glass at the top, so it never runs under the window buttons.
pub fn bar(area: Rect) -> Rect {
    Rect::from_min_max(pos2(area.min.x, TOP + 4.0), pos2(area.max.x, area.max.y - 14.0))
}
fn heading(ui: &Ui, at: Pos2, s: &str, ink: Color32) {
    text(ui.painter(), at, Align2::LEFT_CENTER, s, 17.0, 700, ink);
}
fn has(find: &str, s: &str) -> bool {
    find.is_empty() || s.to_lowercase().contains(find)
}
/// A small button of faint ink.
fn chip(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str, on: bool, a: &App) -> bool {
    let t = touch(ui, r, id, label);
    let (fg, bg) = if on { (on_accent(a), a.theme().accent) } else { (a.ink(), fade(a.ink(), 0.10 + 0.08 * t.hover.clamp(0.0, 1.0))) };
    let q = r.expand(1.0 * t.hover - 1.5 * t.press);
    ui.painter().rect_filled(q, q.height() / 2.0, bg);
    text(ui.painter(), r.center(), Align2::CENTER_CENTER, label, 13.0, 600, fg);
    t.r.clicked()
}
/// Chips in a row; returns the one that was picked.
fn chips(a: &App, ui: &Ui, at: Pos2, id: &str, names: &[&str], on: usize) -> Option<usize> {
    let mut x = at.x;
    let mut hit = None;
    for (i, n) in names.iter().enumerate() {
        let w = width(ui.painter(), n, 13.0, 600) + 26.0;
        if chip(ui, Rect::from_min_size(pos2(x, at.y - 15.0), vec2(w, 30.0)), (id, i), n, i == on, a) {
            hit = Some(i);
        }
        x += w + 6.0;
    }
    hit
}

// ------------------------------------------------------------ graphs

/// Points from left to right, the newest at the right edge.
fn points(r: Rect, v: &[f32], n: usize, max: f32) -> Vec<Pos2> {
    let step = r.width() / (n - 1) as f32;
    let from = r.max.x - step * (v.len().max(1) - 1) as f32;
    v.iter().enumerate().map(|(i, y)| pos2(from + step * i as f32, r.max.y - (y / max).clamp(0.0, 1.0) * r.height())).collect()
}
fn under(p: &Painter, pts: &[Pos2], base: f32, c: Color32, a: f32) {
    if pts.len() < 2 {
        return;
    }
    let mut m = egui::Mesh::default();
    let top = pts.iter().map(|p| p.y).fold(base, f32::min);
    for (i, q) in pts.iter().enumerate() {
        let k = if base > top { (base - q.y) / (base - top) } else { 0.0 };
        m.colored_vertex(*q, fade(c, a * (0.25 + 0.75 * k)));
        m.colored_vertex(pos2(q.x, base), fade(c, a * 0.06));
        if i > 0 {
            let n = i as u32 * 2;
            m.add_triangle(n - 2, n - 1, n);
            m.add_triangle(n - 1, n + 1, n);
        }
    }
    p.add(m);
}
pub fn spark(p: &Painter, r: Rect, v: &[f32], max: f32, c: Color32) {
    let v = &v[v.len().saturating_sub(60)..];
    if v.len() < 2 {
        return;
    }
    let pts = points(r, v, 60, max.max(0.001));
    under(p, &pts, r.max.y, c, 0.32);
    p.line(pts, Stroke::new(1.6, c));
}
/// Big, with lines to read it by, and a value under the pointer.
#[allow(clippy::too_many_arguments)]
fn graph(a: &App, ui: &Ui, r: Rect, id: &str, lines: &[(&[f32], Color32)], max: f32, secs: f32, show: impl Fn(f32) -> String) {
    let p = ui.painter();
    let ink = a.ink();
    p.rect_filled(r, 18.0, a.veil(0.10));
    let q = r.shrink2(vec2(1.0, 10.0));
    for i in 0..=4 {
        let y = q.min.y + q.height() * i as f32 / 4.0;
        p.hline(r.min.x + 14.0..=r.max.x - 14.0, y, Stroke::new(1.0, fade(ink, 0.07)));
    }
    let max = max.max(0.001);
    for (v, c) in lines {
        let pts = points(q, v, POINTS, max);
        under(p, &pts, q.max.y, *c, 0.30);
        p.line(pts, Stroke::new(2.0, *c));
    }
    text(p, pos2(r.max.x - 14.0, r.min.y + 20.0), Align2::RIGHT_CENTER, &show(max), 11.5, 500, fade(ink, 0.55));
    let h = ui.interact(r, Id::unique(("graph", id)), Sense::hover());
    if let Some(m) = h.hover_pos() {
        let step = q.width() / (POINTS - 1) as f32;
        let back = ((q.max.x - m.x) / step).round().max(0.0) as usize;
        let x = q.max.x - back as f32 * step;
        let vals: Vec<(f32, Color32)> = lines.iter().filter_map(|(v, c)| v.len().checked_sub(back + 1).map(|i| (v[i], *c))).collect();
        if !vals.is_empty() {
            p.vline(x, q.y_range(), Stroke::new(1.0, fade(ink, 0.35)));
            for (v, c) in &vals {
                p.circle_filled(pos2(x, q.max.y - (v / max).clamp(0.0, 1.0) * q.height()), 4.0, *c);
            }
            let ago = (back as f32 * secs).round();
            let s = format!("{}   {}", vals.iter().map(|v| show(v.0)).collect::<Vec<_>>().join("  \u{2022}  "), if ago < 1.0 { "now".into() } else { format!("{ago:.0} s ago") });
            bubble(ui, pos2(x, r.min.y + 8.0), &[s], r);
        }
    }
}
/// A little dark label that follows the pointer.
fn bubble(ui: &Ui, at: Pos2, lines: &[String], within: Rect) {
    let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("tips")));
    let g: Vec<_> = lines.iter().enumerate().map(|(i, l)| p.layout_no_wrap(l.clone(), font(if i == 0 { 600 } else { 500 }, 12.5), Color32::WHITE)).collect();
    let w = g.iter().map(|g| g.size().x).fold(0.0, f32::max) + 24.0;
    let h = g.len() as f32 * 19.0 + 11.0;
    let x = if at.x + w + 14.0 > within.max.x { at.x - w - 10.0 } else { at.x + 10.0 };
    let b = Rect::from_min_size(pos2(x.max(within.min.x), at.y), vec2(w, h));
    p.rect_filled(b, 13.0, Color32::from_rgba_unmultiplied(20, 16, 28, 238));
    p.rect_stroke(b, 13.0, Stroke::new(1.0, Color32::from_white_alpha(28)), egui::StrokeKind::Inside);
    for (i, g) in g.into_iter().enumerate() {
        p.galley(pos2(b.min.x + 12.0, b.min.y + 7.0 + 19.0 * i as f32), g, Color32::WHITE);
    }
}

// ------------------------------------------------------------ lists

#[derive(Clone, Copy)]
struct Col(&'static str, f32, bool);

/// Rows under headings that stay put. Only what can be seen is drawn, so thousands cost no more than twenty.
/// `row(a, ui, i, rect, cells)`; a click on a heading sorts by it.
fn list(a: &mut App, ui: &mut Ui, area: Rect, top: f32, cols: &[Col], n: usize, h: f32, jump: Option<usize>, mut row: impl FnMut(&mut App, &mut Ui, usize, Rect, &[Rect])) {
    let page = a.page;
    a.scroll = 0.0;
    let r = Rect::from_min_max(pos2(area.min.x + 12.0, top), pos2(area.max.x - 14.0, area.max.y));
    // columns give way from the right when there is no room for them
    let mut cut = cols.len();
    while cut > 2 && r.width() - cols[1..cut].iter().map(|c| c.1).sum::<f32>() < 210.0 {
        cut -= 1;
    }
    let fixed: f32 = cols[1..cut].iter().map(|c| c.1).sum();
    let cells = |y: f32, h: f32| {
        let mut x = r.max.x - fixed;
        let mut v = vec![Rect::from_min_max(pos2(r.min.x, y), pos2(x, y + h))];
        for c in &cols[1..cut] {
            v.push(Rect::from_min_size(pos2(x, y), vec2(c.1, h)));
            x += c.1;
        }
        v
    };
    let now = a.sort.get(&page).copied().unwrap_or((usize::MAX, false));
    let ink = a.ink();
    for (i, (c, q)) in cols.iter().zip(cells(top, 30.0)).enumerate() {
        if c.0.is_empty() {
            continue;
        }
        let t = touch(ui, q, ("head", page, i), c.0);
        let on = now.0 == i;
        let s = c.0.to_string();
        let k = fade(ink, if on { 1.0 } else { 0.55 + 0.25 * t.hover.clamp(0.0, 1.0) });
        let (at, al) = if c.2 { (pos2(q.max.x - 12.0, q.center().y), Align2::RIGHT_CENTER) } else { (pos2(q.min.x + 14.0, q.center().y), Align2::LEFT_CENTER) };
        let b = line(ui.painter(), at, al, &s, 12.5, 600, k, q.width() - 26.0);
        if on {
            icon(ui.painter(), pos2(if c.2 { b.min.x - 9.0 } else { b.max.x + 9.0 }, q.center().y), if now.1 { ic::CARET_UP } else { ic::CARET_DOWN }, 10.5, k, false);
        }
        if t.r.clicked() {
            // text runs from A, numbers from the biggest
            a.sort.insert(page, if on { (i, !now.1) } else { (i, !c.2) });
            a.held.remove(&page);
        }
    }
    ui.painter().hline(r.min.x + 8.0..=r.max.x - 4.0, top + 30.5, Stroke::new(1.0, fade(ink, 0.12)));
    let body = Rect::from_min_max(pos2(area.min.x, top + 31.0), area.max);
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(("list", page)));
    c.set_clip_rect(body);
    let mut s = egui::ScrollArea::vertical().id_salt(("rows", page)).auto_shrink([false, false]).scroll_bar_rect(Rect::from_min_max(pos2(body.min.x, body.min.y + 4.0), pos2(area.max.x, area.max.y - 14.0)));
    if let Some(j) = jump {
        s = s.vertical_scroll_offset((j as f32 * h - body.height() / 2.0).max(0.0));
    }
    s.show_viewport(&mut c, |ui, view| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let (all, _) = ui.allocate_exact_size(vec2(body.width(), n as f32 * h + 70.0), Sense::hover());
        let from = (view.min.y / h).floor().max(0.0) as usize;
        let to = ((view.max.y / h).ceil() as usize).min(n);
        for i in from..to {
            let y = all.min.y + i as f32 * h;
            row(a, ui, i, Rect::from_min_max(pos2(r.min.x, y), pos2(r.max.x, y + h)), &cells(y, h));
        }
    });
    if n == 0 && !a.find.is_empty() {
        text(ui.painter(), pos2(area.center().x, area.center().y), Align2::CENTER_CENTER, "Nothing found", 16.0, 600, fade(ink, 0.6));
    }
}
/// Under a pointer that rests on the list, rows keep their places: nothing jumps away from a click.
fn hold<T>(a: &mut App, ui: &Ui, area: Rect, v: &mut Vec<T>, key: impl Fn(&T) -> String) {
    let page = a.page;
    let over = ui.ctx().pointer_hover_pos().is_some_and(|p| area.contains(p) && p.y > TOP + 30.0);
    let still = ui.input(|i| i.pointer.time_since_last_movement()) < 6.0;
    let kept = a.held.get(&page).filter(|_| over && still).cloned();
    if let Some(old) = kept {
        let mut keyed: Vec<(usize, T)> = std::mem::take(v).into_iter().enumerate().map(|(i, t)| (old.get(&key(&t)).copied().unwrap_or(1_000_000 + i), t)).collect();
        keyed.sort_by_key(|k| k.0);
        v.extend(keyed.into_iter().map(|k| k.1));
    }
    a.held.insert(page, v.iter().enumerate().map(|(i, t)| (key(t), i)).collect());
}
/// The ground of a row: chosen, or under the pointer.
fn ground(a: &App, ui: &Ui, r: Rect, hover: f32, on: bool) {
    if on {
        ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), 12.0, fade(a.theme().accent, 0.24));
    } else if hover > 0.01 {
        ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), 12.0, fade(a.ink(), 0.07 * hover.clamp(0.0, 1.0)));
    }
}
/// A number that glows with how much it is.
fn amount(a: &App, ui: &Ui, c: Rect, s: &str, k: f32, w: u16) {
    if k > 0.005 {
        let t = fade(a.theme().accent, (0.06 + 0.40 * k.clamp(0.0, 1.0).powf(0.7)).min(0.46));
        ui.painter().rect_filled(c.shrink2(vec2(3.0, 4.0)), 9.0, t);
    }
    text(ui.painter(), pos2(c.max.x - 12.0, c.center().y), Align2::RIGHT_CENTER, s, 13.5, w, if k > 0.005 { a.ink() } else { fade(a.ink(), 0.55) });
}
fn words(a: &App, ui: &Ui, c: Rect, s: &str, dim: bool) {
    line(ui.painter(), pos2(c.min.x + 14.0, c.center().y), Align2::LEFT_CENTER, s, 13.5, 500, fade(a.ink(), if dim { 0.65 } else { 1.0 }), c.width() - 20.0);
}

// ------------------------------------------------------------ home

/// Shares of the processor over the last ten readings.
fn average(a: &App) -> HashMap<String, f32> {
    let t = a.shared.trail.lock().unwrap();
    let ten = |v: &VecDeque<f32>| if v.len() < 10 { 0.0 } else { v.iter().rev().take(10).sum::<f32>() / 10.0 };
    t.lines.iter().filter_map(|(k, v)| k.strip_prefix("app:").map(|k| (k.to_string(), ten(v)))).collect()
}
pub fn tips(a: &App) -> Vec<Tip> {
    act::tips(&a.snap, &average(a), a.starters.iter().filter(|s| s.on).count())
}
fn state(a: &App) -> String {
    let s = &a.snap;
    if let Some(g) = s.groups.iter().find(|g| g.hung) {
        return format!("{} is not answering", g.name);
    }
    let t = a.shared.trail.lock().unwrap();
    let busy = |k: &str| t.lines.get(k).filter(|l| l.len() > 4).map_or(0.0, |l| l.iter().rev().take(5).sum::<f32>() / 5.0);
    let (c, m, d) = (busy("cpu"), s.mem_part(), busy("disk"));
    if s.n < 2 {
        "Having a look".into()
    } else if m > 90.0 {
        "Memory is nearly full".into()
    } else if c > 85.0 {
        "The processor is flat out".into()
    } else if d > 90.0 {
        "The disk is busy".into()
    } else if c > 45.0 {
        "Hard at work".into()
    } else {
        "All is well".into()
    }
}
fn home(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let out = egui::ScrollArea::vertical().scroll_bar_rect(bar(area)).id_salt("home").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let d = enter_page(a, ui);
        let ink = a.ink();
        let w = (area.width() - 44.0).min(1100.0);
        let x = area.min.x + (area.width() - w) / 2.0;
        let snap = a.snap.clone();
        ui.add_space(TOP + 8.0 + d);
        let (r, _) = ui.allocate_exact_size(vec2(area.width(), 58.0), Sense::hover());
        text(ui.painter(), pos2(x + 4.0, r.min.y + 26.0), Align2::LEFT_CENTER, &state(a), 30.0, 700, ink);
        let up = format!("On for {}", know::span(snap.up));
        text(ui.painter(), pos2(x + w - 4.0, r.min.y + 28.0), Align2::RIGHT_CENTER, &up, 13.5, 500, fade(ink, 0.6));

        // the five that matter
        let (r, _) = ui.allocate_exact_size(vec2(area.width(), 146.0), Sense::hover());
        let lines: Vec<Vec<f32>> = {
            let t = a.shared.trail.lock().unwrap();
            ["cpu", "mem", "gpu", "disk", "net"].iter().map(|k| t.line(k)).collect()
        };
        let peak = lines[4].iter().copied().fold(125_000.0, f32::max);
        let used = snap.mem.total.saturating_sub(snap.mem.free);
        let cards = [
            ("Processor", ic::CPU, know::percent(snap.cpu), "cpu".to_string(), 100.0, String::new()),
            ("Memory", ic::MEMORY, know::percent(snap.mem_part()), "mem".into(), 100.0, format!("{} of {}", know::bytes(used), know::bytes(snap.mem.total))),
            ("Graphics", ic::GRAPHICS_CARD, know::percent(snap.gpu_busy()), "gpu0".into(), 100.0, snap.gpus.first().filter(|g| g.temp > 0).map_or(String::new(), |g| format!("{} \u{b0}C", g.temp))),
            ("Disk", ic::HARD_DRIVE, know::percent(snap.disk_busy()), "disk0".into(), 100.0, String::new()),
            ("Network", ic::WIFI_HIGH, know::bits(snap.net_rate()), "net0".into(), peak, String::new()),
        ];
        let cw = (w - 4.0 * 10.0) / 5.0;
        for (i, (name, glyph, value, key, max, more)) in cards.iter().enumerate() {
            let q = Rect::from_min_size(pos2(x + (cw + 10.0) * i as f32, r.min.y), vec2(cw, 132.0));
            let t = touch(ui, q, ("card", i), name);
            let q = q.expand(1.5 * t.hover - 2.0 * t.press);
            ui.painter().rect_filled(q, 22.0, a.veil(0.16 + 0.07 * t.hover.clamp(0.0, 1.0)));
            let clip = ui.painter().with_clip_rect(q.shrink(1.0).intersect(ui.clip_rect()));
            spark(&clip, Rect::from_min_max(pos2(q.min.x + 12.0, q.max.y - 48.0), pos2(q.max.x - 12.0, q.max.y - 14.0)), &lines[i], *max, a.theme().accent);
            icon(ui.painter(), pos2(q.min.x + 24.0, q.min.y + 23.0), glyph, 18.0, ink, false);
            line(ui.painter(), pos2(q.min.x + 40.0, q.min.y + 23.0), Align2::LEFT_CENTER, name, 13.5, 600, fade(ink, 0.85), cw - 50.0);
            let v = line(ui.painter(), pos2(q.min.x + 15.0, q.min.y + 56.0), Align2::LEFT_CENTER, value, if value.len() > 7 { 21.0 } else { 26.0 }, 700, ink, cw - 24.0);
            if !more.is_empty() && v.max.x + 16.0 + width(ui.painter(), more, 11.5, 500) < q.max.x {
                text(ui.painter(), pos2(q.max.x - 13.0, q.min.y + 59.0), Align2::RIGHT_CENTER, more, 11.5, 500, fade(ink, 0.6));
            }
            if t.r.clicked() {
                a.go(&ctx, Page::Performance);
                a.view.0 = key.clone();
            }
        }

        // what is worth doing something about
        for (i, t) in tips(a).iter().enumerate() {
            let (glyph, s, b, act) = tip(a, t);
            let (r, _) = ui.allocate_exact_size(vec2(area.width(), 52.0), Sense::hover());
            let q = Rect::from_min_size(pos2(x, r.min.y), vec2(w, 46.0));
            ui.painter().rect_filled(q, 23.0, fade(a.theme().accent, 0.16));
            icon(ui.painter(), pos2(q.min.x + 25.0, q.center().y), glyph, 18.0, ink, true);
            let bw = if b.is_empty() { 0.0 } else { width(ui.painter(), b, 13.0, 600) + 30.0 };
            line(ui.painter(), pos2(q.min.x + 44.0, q.center().y), Align2::LEFT_CENTER, &s, 14.5, 500, ink, w - 70.0 - bw);
            if bw > 0.0 && solid(ui, Rect::from_min_size(pos2(q.max.x - bw - 7.0, q.min.y + 7.0), vec2(bw, 32.0)), &format!("tip{i}"), "", b, on_accent(a), a.theme().accent) {
                match act {
                    Act::End(s) => a.ask_end(&ctx, s),
                    act => a.perform(&ctx, act),
                }
            }
        }

        // the last hour
        let (r, _) = ui.allocate_exact_size(vec2(area.width(), 216.0), Sense::hover());
        heading(ui, pos2(x + 4.0, r.min.y + 22.0), "The last hour", ink);
        hour(a, ui, Rect::from_min_size(pos2(x, r.min.y + 42.0), vec2(w, 164.0)), x + w);

        // who uses the most, and what is being watched
        let wide = w > 700.0;
        let half = if wide { (w - 16.0) / 2.0 } else { w };
        let rows = 6;
        let pins = a.cfg.pins.clone();
        let h = 44.0 + 44.0 * rows as f32;
        let ph = 44.0 + 44.0 * pins.len().max(1) as f32;
        let (r, _) = ui.allocate_exact_size(vec2(area.width(), if wide { h.max(ph) } else { h + ph + 10.0 } + 30.0), Sense::hover());
        most(a, ui, Rect::from_min_size(pos2(x, r.min.y), vec2(half, h)), rows);
        let q = if wide { Rect::from_min_size(pos2(x + half + 16.0, r.min.y), vec2(half, ph)) } else { Rect::from_min_size(pos2(x, r.min.y + h + 10.0), vec2(half, ph)) };
        watching(a, ui, q, &pins);
    });
    a.scroll = out.state.unclamped_offset().y;
}
/// Everything the PC did, minute by minute; under the pointer, who was behind it.
fn hour(a: &App, ui: &Ui, r: Rect, right: f32) {
    let p = ui.painter();
    let ink = a.ink();
    let (accent, second) = (a.theme().accent, fade(ink, 0.5));
    let _ = right;
    p.rect_filled(r, 20.0, a.veil(0.10));
    let q = Rect::from_min_max(r.min + vec2(16.0, 12.0), r.max - vec2(16.0, 28.0));
    let t = a.shared.trail.lock().unwrap();
    let Some(last) = t.hour.back().map(|m| m.t) else { return };
    // it fills up from the right; the span grows with it until it is a full hour
    let span = (last - t.hour.front().map_or(last, |m| m.t)).clamp(300, 3600);
    let from = last - span;
    let x_of = |s: i64| q.min.x + (s - from) as f32 / span as f32 * q.width();
    for i in 0..=2 {
        p.hline(q.x_range(), q.min.y + q.height() * i as f32 / 2.0, Stroke::new(1.0, fade(ink, 0.07)));
    }
    let n = (q.width() / 3.0) as usize;
    let mut top: Vec<Option<(f32, f32, usize)>> = vec![None; n + 1];
    for (k, m) in t.hour.iter().enumerate() {
        let b = (((m.t - from) as f32 / span as f32) * n as f32).clamp(0.0, n as f32) as usize;
        let e = top[b].get_or_insert((m.cpu, m.mem, k));
        if m.cpu > e.0 {
            (e.0, e.2) = (m.cpu, k);
        }
        e.1 = e.1.max(m.mem);
    }
    // breaks in the line where nothing was read
    let mut runs: Vec<Vec<(Pos2, Pos2)>> = vec![vec![]];
    let mut gap = 0;
    for (i, b) in top.iter().enumerate() {
        match b {
            Some((c, m, _)) => {
                if gap > 5 {
                    runs.push(vec![]);
                }
                gap = 0;
                let x = q.min.x + q.width() * i as f32 / n as f32;
                runs.last_mut().unwrap().push((pos2(x, q.max.y - c / 100.0 * q.height()), pos2(x, q.max.y - m / 100.0 * q.height())));
            }
            None => gap += 1,
        }
    }
    for v in &runs {
        let c: Vec<Pos2> = v.iter().map(|v| v.0).collect();
        under(p, &c, q.max.y, accent, 0.34);
        p.line(c, Stroke::new(1.8, accent));
        p.line(v.iter().map(|v| v.1).collect(), Stroke::new(1.6, second));
    }
    // clock times along the bottom
    let step = if span > 2400 { 900 } else if span > 1000 { 300 } else { 60 };
    let mut s = (from / step + 1) * step;
    while s < last {
        let x = x_of(s);
        if x > q.min.x + 20.0 && x < q.max.x - 20.0 {
            text(p, pos2(x, r.max.y - 14.0), Align2::CENTER_CENTER, &trail::hour(s), 11.5, 500, fade(ink, 0.5));
        }
        s += step;
    }
    // the names of the two lines
    let mut x = r.max.x - 10.0;
    for (n, c) in [("Memory", second), ("Processor", accent)] {
        let b = text(p, pos2(x, r.min.y - 20.0), Align2::RIGHT_CENTER, n, 12.0, 500, fade(ink, 0.7));
        p.circle_filled(pos2(b.min.x - 9.0, r.min.y - 20.0), 4.0, c);
        x = b.min.x - 28.0;
    }
    if let Some(m) = trail::worst(&t.hour) {
        let x = x_of(m.t);
        p.circle_filled(pos2(x, q.max.y - m.cpu / 100.0 * q.height()), 4.5, Color32::from_rgb(232, 82, 92));
    }
    let h = ui.interact(r, Id::unique("hour"), Sense::hover());
    if let Some(m) = h.hover_pos() {
        let want = from + ((m.x - q.min.x) / q.width() * span as f32) as i64;
        let near = |m: &&Moment| (m.t - want).abs();
        if let Some(k) = t.hour.iter().min_by_key(near).filter(|m| (m.t - want).abs() < 30) {
            let x = x_of(k.t);
            p.vline(x, q.y_range(), Stroke::new(1.0, fade(ink, 0.4)));
            p.circle_filled(pos2(x, q.max.y - k.cpu / 100.0 * q.height()), 4.0, accent);
            let mut l = vec![format!("{}   Processor {}   Memory {}", trail::hour(k.t), know::percent(k.cpu), know::percent(k.mem))];
            l.extend(k.top_cpu.iter().filter(|t| t.1 >= 0.5).map(|t| format!("{}   {}", t.0, know::percent(t.1))));
            if k.gpu > 40.0 {
                l.push(format!("Graphics   {}", know::percent(k.gpu)));
            }
            if k.mem > 80.0 {
                l.extend(k.top_mem.first().map(|t| format!("{}   {} of memory", t.0, know::bytes(t.1))));
            }
            if k.disk > 60.0 {
                l.extend(k.top_disk.first().map(|t| format!("{}   {} on the disk", t.0, know::rate(t.1))));
            }
            bubble(ui, pos2(x, r.min.y + 10.0), &l, r);
        }
    }
}
fn most(a: &mut App, ui: &mut Ui, r: Rect, rows: usize) {
    let ctx = ui.ctx().clone();
    let ink = a.ink();
    heading(ui, pos2(r.min.x + 4.0, r.min.y + 20.0), "Using the most", ink);
    let by = ctx.data(|d| d.get_temp::<usize>(Id::unique("mostby"))).unwrap_or(0);
    let names = ["Processor", "Memory", "Graphics", "Disk"];
    let glyphs = [ic::CPU, ic::MEMORY, ic::GRAPHICS_CARD, ic::HARD_DRIVE];
    for (i, g) in glyphs.iter().enumerate() {
        let c = pos2(r.max.x - 20.0 - 34.0 * (3 - i) as f32, r.min.y + 20.0);
        if icon_button(ui, c, 16.5, g, room_ink(a), &format!("mostby{i}"), names[i], by == i).r.clicked() {
            ctx.data_mut(|d| d.insert_temp(Id::unique("mostby"), i));
        }
    }
    let s = a.snap.clone();
    let val = |g: &Group| match by {
        0 => g.cpu as f64,
        1 => g.mem as f64,
        2 => g.gpu as f64,
        _ => g.disk,
    };
    let mut v: Vec<&Group> = s.groups.iter().filter(|g| val(g) > 0.0).collect();
    v.sort_by(|x, y| val(y).total_cmp(&val(x)));
    v.truncate(rows);
    let top = v.first().map_or(1.0, |g| val(g)).max(if by == 0 || by == 2 { 5.0 } else { 1.0 });
    for (i, g) in v.into_iter().enumerate() {
        let q = Rect::from_min_size(pos2(r.min.x, r.min.y + 44.0 + 44.0 * i as f32), vec2(r.width(), 44.0));
        let sel = Sel::Group(g.key.clone());
        let t = touch(ui, q, ("most", &g.key), &g.name);
        ground(a, ui, q, t.hover, a.sel.as_ref() == Some(&sel));
        a.icons.paint(ui.painter(), pos2(q.min.x + 24.0, q.center().y), 24.0, &g.path, ink);
        let show = match by {
            0 | 2 => know::percent(val(g) as f32),
            1 => know::bytes(g.mem),
            _ => know::rate(g.disk),
        };
        line(ui.painter(), pos2(q.min.x + 46.0, q.center().y - 5.0), Align2::LEFT_CENTER, &g.name, 14.0, 600, ink, q.width() - 170.0);
        text(ui.painter(), pos2(q.max.x - 48.0, q.center().y), Align2::RIGHT_CENTER, &show, 14.0, 600, ink);
        let b = Rect::from_min_size(pos2(q.min.x + 46.0, q.center().y + 8.0), vec2(q.width() - 190.0, 4.0));
        let k = spring(&ctx, Id::unique(("mostbar", &g.key)), (val(g) / top) as f32, 90.0, 18.0).clamp(0.0, 1.0);
        ui.painter().rect_filled(b, 2.0, fade(ink, 0.10));
        ui.painter().rect_filled(Rect::from_min_size(b.min, vec2((b.width() * k).max(4.0), 4.0)), 2.0, a.theme().accent);
        let end = g.safe != Safe::Never && icon_button(ui, pos2(q.max.x - 22.0, q.center().y), 14.0, ic::X, room_ink(a), &format!("mostx{}", g.key), "End", false).r.clicked();
        if end {
            a.ask_end(&ctx, sel);
        } else if t.r.clicked() {
            a.sel = if a.sel.as_ref() == Some(&sel) { None } else { Some(sel) };
        } else if t.r.secondary_clicked() {
            open_menu(a, &ctx, t.r.interact_pointer_pos().unwrap_or(q.center()), sel);
        }
    }
}
fn watching(a: &mut App, ui: &mut Ui, r: Rect, pins: &[crate::system::Pin]) {
    let ctx = ui.ctx().clone();
    let ink = a.ink();
    heading(ui, pos2(r.min.x + 4.0, r.min.y + 20.0), "Watching", ink);
    if pins.is_empty() {
        let q = Rect::from_min_size(pos2(r.min.x, r.min.y + 46.0), vec2(r.width(), 44.0));
        if chip(ui, Rect::from_min_size(q.min, vec2(150.0, 34.0)), "addpin", "Choose an app", false, a) {
            a.go(&ctx, Page::Apps);
        }
        return;
    }
    let s = a.snap.clone();
    for (i, p) in pins.iter().enumerate() {
        let q = Rect::from_min_size(pos2(r.min.x, r.min.y + 44.0 + 44.0 * i as f32), vec2(r.width(), 44.0));
        let g = s.group(&p.key);
        let t = touch(ui, q, ("pin", &p.key), &p.name);
        let sel = Sel::Group(p.key.as_str().into());
        ground(a, ui, q, t.hover, g.is_some() && a.sel.as_ref() == Some(&sel));
        let k = if g.is_some() { 1.0 } else { 0.5 };
        a.icons.paint(ui.painter(), pos2(q.min.x + 24.0, q.center().y), 24.0, &p.path.as_str().into(), fade(ink, k));
        line(ui.painter(), pos2(q.min.x + 46.0, q.center().y), Align2::LEFT_CENTER, &p.name, 14.0, 600, fade(ink, k), q.width() - 290.0);
        match g {
            Some(g) => {
                let l = a.shared.trail.lock().unwrap().line(&format!("app:{}", g.key));
                let m = l.iter().copied().fold(5.0, f32::max);
                spark(ui.painter(), Rect::from_min_size(pos2(q.max.x - 236.0, q.min.y + 11.0), vec2(56.0, 22.0)), &l, m, a.theme().accent);
                text(ui.painter(), pos2(q.max.x - 124.0, q.center().y), Align2::RIGHT_CENTER, &know::percent(g.cpu), 13.5, 600, ink);
                text(ui.painter(), pos2(q.max.x - 46.0, q.center().y), Align2::RIGHT_CENTER, &know::bytes(g.mem), 13.5, 600, ink);
            }
            None => {
                if chip(ui, Rect::from_min_size(pos2(q.max.x - 116.0, q.center().y - 14.0), vec2(70.0, 28.0)), ("startpin", i), "Start", false, a) && !crate::testing() {
                    let l = format!("\"{}\"", p.path);
                    a.spawn(&ctx, move || crate::app::News::Did("Started".into(), act::run(&l, false)));
                }
            }
        }
        let set = p.cpu > 0.0 || p.mem > 0.0 || p.closes || p.keep;
        if icon_button(ui, pos2(q.max.x - 22.0, q.center().y), 15.0, if set { ic::BELL_RINGING } else { ic::BELL }, room_ink(a), &format!("bell{}", p.key), "Alerts", false).r.clicked() {
            a.sheet = crate::app::Sheet::Watch(p.key.clone());
        } else if t.r.clicked() && g.is_some() {
            a.sel = if a.sel.as_ref() == Some(&sel) { None } else { Some(sel) };
        } else if t.r.secondary_clicked() && g.is_some() {
            open_menu(a, &ctx, t.r.interact_pointer_pos().unwrap_or(q.center()), sel);
        }
    }
}

// ------------------------------------------------------------ apps

enum Row {
    Head(Kind, usize),
    Group(Arc<str>, usize),
    Proc(usize, bool),
}
fn matches(find: &str, g: &Group, a: &App) -> bool {
    find.is_empty() || has(find, &g.name) || has(find, &g.path) || g.procs.iter().any(|i| fits(find, &a.snap.procs[*i]))
}
fn fits(find: &str, p: &Proc) -> bool {
    find.is_empty() || has(find, &p.name) || has(find, p.title()) || p.pid.to_string() == find || p.services.iter().any(|s| has(find, s)) || p.windows.iter().any(|w| has(find, &w.1))
}
fn apps(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let find = a.find.trim().to_lowercase();
    let s = a.snap.clone();
    let cols = [Col("Name", 0.0, false), Col("Processor", 96.0, true), Col("Memory", 98.0, true), Col("Disk", 98.0, true), Col("Network", 98.0, true), Col("Graphics", 92.0, true)];
    let (by, up) = *a.sort.entry(Page::Apps).or_insert((2, false));
    let mut v: Vec<usize> = (0..s.groups.len()).filter(|i| matches(&find, &s.groups[*i], a)).collect();
    let val = |g: &Group| match by {
        1 => g.cpu as f64,
        2 => g.mem as f64,
        3 => g.disk,
        4 => g.net,
        _ => g.gpu as f64,
    };
    v.sort_by(|x, y| {
        let (x, y) = (&s.groups[*x], &s.groups[*y]);
        let o = if by == 0 { y.name.to_lowercase().cmp(&x.name.to_lowercase()) } else { val(x).total_cmp(&val(y)).then(x.mem.cmp(&y.mem)) };
        if up { o } else { o.reverse() }
    });
    if by == 0 {
        v.reverse();
    }
    hold(a, ui, area, &mut v, |i| s.groups[*i].key.to_string());
    let mut rows = vec![];
    let push = |rows: &mut Vec<Row>, i: usize, a: &App| {
        let g = &s.groups[i];
        rows.push(Row::Group(g.key.clone(), i));
        if a.open.contains(&g.key) || !find.is_empty() && !has(&find, &g.name) && !has(&find, &g.path) && g.procs.len() > 1 {
            let mut p = g.procs.clone();
            p.sort_by(|x, y| s.procs[*y].mem.cmp(&s.procs[*x].mem));
            let n = p.len();
            rows.extend(p.into_iter().enumerate().map(|(k, i)| Row::Proc(i, k + 1 == n)));
        }
    };
    if a.cfg.parts {
        for k in [Kind::App, Kind::Back, Kind::Windows] {
            let part: Vec<usize> = v.iter().copied().filter(|i| s.groups[*i].kind == k).collect();
            if !part.is_empty() {
                rows.push(Row::Head(k, part.len()));
                part.into_iter().for_each(|i| push(&mut rows, i, a));
            }
        }
    } else {
        v.into_iter().for_each(|i| push(&mut rows, i, a));
    }
    let total = s.mem.total.max(1) as f32;
    let peak = |f: fn(&Group) -> f64, least: f64| s.groups.iter().map(f).fold(least, f64::max) as f32;
    let (dmax, nmax) = (peak(|g| g.disk, 50e6), peak(|g| g.net, 5e6));
    let d = enter_page(a, ui);
    let n = rows.len();
    list(a, ui, area, TOP + d, &cols, n, 40.0, None, |a, ui, i, r, c| {
        let ink = a.ink();
        let nums = |a: &App, ui: &Ui, cpu: f32, mem: u64, disk: f64, net: f64, gpu: f32, w: u16| {
            let v = [
                (know::percent(cpu), cpu / 60.0),
                (know::bytes(mem), mem as f32 / total * 4.0),
                (know::rate(disk), if disk >= 1024.0 { disk as f32 / dmax } else { 0.0 }),
                (if s.net_each { know::rate(net) } else { "\u{2013}".into() }, if net >= 1024.0 { net as f32 / nmax } else { 0.0 }),
                (know::percent(gpu), gpu / 60.0),
            ];
            for (c, (t, k)) in c.iter().skip(1).zip(v) {
                amount(a, ui, *c, &t, if t.starts_with('0') { 0.0 } else { k.max(0.01) }, w);
            }
        };
        match &rows[i] {
            Row::Head(k, n) => {
                let t = match k {
                    Kind::App => "Open",
                    Kind::Back => "In the background",
                    Kind::Windows => "Windows",
                };
                let b = text(ui.painter(), pos2(r.min.x + 14.0, r.max.y - 13.0), Align2::LEFT_CENTER, t, 13.0, 700, fade(ink, 0.75));
                text(ui.painter(), pos2(b.max.x + 8.0, r.max.y - 13.0), Align2::LEFT_CENTER, &n.to_string(), 12.5, 500, fade(ink, 0.45));
            }
            Row::Group(key, gi) => {
                let g = &s.groups[*gi];
                let sel = Sel::Group(key.clone());
                let t = touch(ui, r, ("app", key), &g.name);
                ground(a, ui, r, t.hover, a.sel.as_ref() == Some(&sel));
                let many = g.procs.len() > 1;
                let mut fold = false;
                if many {
                    let k = Rect::from_center_size(pos2(r.min.x + 16.0, r.center().y), vec2(26.0, 34.0));
                    let f = touch(ui, k, ("fold", key), "More");
                    let turn = spring(ui.ctx(), Id::unique(("turn", key)), if a.open.contains(key) { 1.0 } else { 0.0 }, 420.0, 30.0);
                    icon(ui.painter(), k.center(), if turn > 0.5 { ic::CARET_DOWN } else { ic::CARET_RIGHT }, 12.0, fade(ink, 0.5 + 0.4 * f.hover.clamp(0.0, 1.0)), false);
                    fold = f.r.clicked() || t.r.double_clicked();
                }
                a.icons.paint(ui.painter(), pos2(r.min.x + 42.0, r.center().y), 22.0, &g.path, ink);
                let mut signs = vec![];
                if g.hung {
                    signs.push((ic::HOURGLASS_HIGH, "Not answering", Color32::from_rgb(232, 82, 92)));
                }
                if g.paused {
                    signs.push((ic::PAUSE, "Paused", ink));
                }
                if g.eco {
                    signs.push((ic::LEAF, "Efficiency mode", Color32::from_rgb(110, 196, 130)));
                }
                if a.boost.as_ref().is_some_and(|b| b.key == g.key) {
                    signs.push((ic::LIGHTNING, "First", a.theme().accent));
                }
                if a.cfg.pins.iter().any(|p| p.key == *g.key) {
                    signs.push((ic::EYE, "Watching", fade(ink, 0.6)));
                }
                let b = line(ui.painter(), pos2(r.min.x + 62.0, r.center().y), Align2::LEFT_CENTER, &g.name, 14.0, 600, ink, c[0].width() - 104.0 - 20.0 * signs.len() as f32);
                let mut x = b.max.x + 8.0;
                if many {
                    x = text(ui.painter(), pos2(x, r.center().y), Align2::LEFT_CENTER, &g.procs.len().to_string(), 12.5, 500, fade(ink, 0.45)).max.x + 8.0;
                }
                for (g, _, c) in signs {
                    icon(ui.painter(), pos2(x + 7.0, r.center().y), g, 14.0, c, true);
                    x += 20.0;
                }
                nums(a, ui, g.cpu, g.mem, g.disk, g.net, g.gpu, 600);
                if fold {
                    if !a.open.remove(key) {
                        a.open.insert(key.clone());
                    }
                } else if t.r.clicked() {
                    a.sel = Some(sel);
                } else if t.r.secondary_clicked() {
                    a.sel = Some(sel.clone());
                    open_menu(a, &ctx, t.r.interact_pointer_pos().unwrap_or(r.center()), sel);
                }
            }
            Row::Proc(pi, last) => {
                let p = &s.procs[*pi];
                let sel = Sel::Proc(p.key());
                let t = touch(ui, r, ("proc", p.key()), &p.name);
                ground(a, ui, r, t.hover, a.sel.as_ref() == Some(&sel));
                // a thread that ties them to their program
                let x = r.min.x + 42.0;
                ui.painter().vline(x, r.min.y..=if *last { r.center().y } else { r.max.y }, Stroke::new(1.0, fade(ink, 0.18)));
                ui.painter().hline(x..=x + 12.0, r.center().y, Stroke::new(1.0, fade(ink, 0.18)));
                let name = match (p.services.first(), p.windows.first()) {
                    (Some(_), _) => p.services.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(", "),
                    (_, Some(w)) => w.1.to_string(),
                    _ => p.title().to_string(),
                };
                line(ui.painter(), pos2(x + 20.0, r.center().y), Align2::LEFT_CENTER, &name, 13.5, 500, fade(ink, 0.85), c[0].width() - 74.0);
                nums(a, ui, p.cpu, p.mem, p.disk(), p.net, p.gpu, 500);
                if t.r.clicked() {
                    a.sel = Some(sel);
                } else if t.r.secondary_clicked() {
                    a.sel = Some(sel.clone());
                    open_menu(a, &ctx, t.r.interact_pointer_pos().unwrap_or(r.center()), sel);
                }
            }
        }
    });
}

// ------------------------------------------------------------ what is chosen, up close

pub fn side(a: &mut App, ui: &mut Ui, r: Rect) {
    let ctx = ui.ctx().clone();
    let Some(sel) = a.sel.clone() else { return };
    let v = a.procs(&sel);
    let (Some(p), Some(g)) = (v.first().cloned(), a.group_of(&sel).cloned()) else { return };
    shield(ui, r, "side");
    let ink = Glass::sheet(vec![Drop::new(r, 26.0)]).paint(ui.painter(), &a.fx, "side");
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(0.0, 8.0))).id_salt("sidebody"));
    c.set_clip_rect(r.shrink2(vec2(2.0, 6.0)));
    let whole = matches!(sel, Sel::Group(_));
    egui::ScrollArea::vertical().id_salt("sidescroll").auto_shrink([false, false]).show(&mut c, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let w = r.width() - 40.0;
        let x = r.min.x + 20.0;
        let (q, _) = ui.allocate_exact_size(vec2(r.width(), 78.0), Sense::hover());
        a.icons.paint(ui.painter(), pos2(x + 22.0, q.min.y + 38.0), 44.0, &p.path, ink.full());
        let name = a.name(&sel);
        line(ui.painter(), pos2(x + 56.0, q.min.y + 29.0), Align2::LEFT_CENTER, &name, 17.0, 700, ink.full(), w - 82.0);
        let safe = know::safe(&p.name, &p.path);
        let col = match safe {
            Safe::Yes => Color32::from_rgb(92, 184, 120),
            Safe::Work => fade(ink.full(), 0.5),
            Safe::Care => Color32::from_rgb(232, 164, 72),
            Safe::Never => Color32::from_rgb(226, 80, 90),
        };
        ui.painter().circle_filled(pos2(x + 60.0, q.min.y + 50.0), 4.0, col);
        line(ui.painter(), pos2(x + 70.0, q.min.y + 50.0), Align2::LEFT_CENTER, safe.text(), 12.5, 500, ink.a(0.85), w - 72.0);
        if icon_button(ui, pos2(r.max.x - 26.0, q.min.y + 22.0), 13.0, ic::X, ink, "sideshut", "Close", false).r.clicked() {
            a.sel = None;
        }
        if !g.what.is_empty() {
            let j = ui.painter().layout(g.what.to_string(), font(500, 13.5), ink.full(), w);
            let (q, _) = ui.allocate_exact_size(vec2(r.width(), j.size().y + 12.0), Sense::hover());
            ui.painter().galley(pos2(x, q.min.y), j, ink.full());
        }
        // two lines of what it has been doing
        let (lc, lm) = {
            let t = a.shared.trail.lock().unwrap();
            (t.line(&format!("app:{}", g.key)), t.line(&format!("appm:{}", g.key)))
        };
        let (q, _) = ui.allocate_exact_size(vec2(r.width(), 84.0), Sense::hover());
        let hw = (w - 10.0) / 2.0;
        let sum = |f: fn(&Proc) -> f32| v.iter().map(f).sum::<f32>();
        for (i, (n, val, l, m)) in [("Processor", know::percent(sum(|p| p.cpu)), &lc, 5.0), ("Memory", know::bytes(v.iter().map(|p| p.mem).sum()), &lm, 1.0)].into_iter().enumerate() {
            let b = Rect::from_min_size(pos2(x + (hw + 10.0) * i as f32, q.min.y + 4.0), vec2(hw, 74.0));
            ui.painter().rect_filled(b, 16.0, ink.a(0.08));
            let top = l.iter().copied().fold(m, f32::max) * 1.15;
            spark(&ui.painter().with_clip_rect(b.intersect(ui.clip_rect())), Rect::from_min_max(pos2(b.min.x + 8.0, b.min.y + 40.0), b.max - vec2(8.0, 8.0)), l, top, a.theme().accent);
            text(ui.painter(), pos2(b.min.x + 12.0, b.min.y + 14.0), Align2::LEFT_CENTER, n, 11.5, 500, ink.a(0.65));
            text(ui.painter(), pos2(b.min.x + 12.0, b.min.y + 31.0), Align2::LEFT_CENTER, &val, 15.5, 700, ink.full());
        }
        // what to do with it
        let paused = v.iter().all(|p| p.paused);
        let eco = v.iter().any(|p| p.eco);
        let shown = v.iter().any(|p| !p.windows.is_empty());
        let pinned = a.cfg.pins.iter().any(|q| q.key == *g.key);
        let first = a.boost.as_ref().is_some_and(|b| b.key == g.key);
        let mut acts: Vec<(&str, &str, bool, Act)> = vec![];
        if shown {
            acts.push((ic::X_CIRCLE, "Close", false, Act::Close(sel.clone())));
        }
        acts.push((ic::PROHIBIT, "End", false, Act::End(sel.clone())));
        acts.push((if paused { ic::PLAY } else { ic::PAUSE }, if paused { "Go on" } else { "Pause" }, paused, Act::Pause(sel.clone(), !paused)));
        if p.services.is_empty() && !p.path.is_empty() {
            acts.push((ic::ARROW_CLOCKWISE, "Start again", false, Act::Restart(sel.clone())));
        }
        acts.push((ic::LEAF, "Efficiency", eco, Act::Eco(sel.clone(), !eco)));
        if g.kind != Kind::Windows {
            acts.push((ic::LIGHTNING, "Put first", first, Act::Boost(g.key.clone())));
        }
        acts.push((ic::EYE, if pinned { "Watching" } else { "Watch" }, pinned, if pinned { Act::Unpin(g.key.to_string()) } else { Act::Pin(sel.clone()) }));
        if !p.path.is_empty() {
            acts.push((ic::FOLDER_OPEN, "Folder", false, Act::Reveal(p.path.to_string())));
        }
        let cols = 3;
        let bw = (w - 8.0 * (cols - 1) as f32) / cols as f32;
        let (q, _) = ui.allocate_exact_size(vec2(r.width(), acts.len().div_ceil(cols) as f32 * 60.0 + 10.0), Sense::hover());
        for (i, (glyph, label, on, act)) in acts.into_iter().enumerate() {
            let b = Rect::from_min_size(pos2(x + (bw + 8.0) * (i % cols) as f32, q.min.y + 4.0 + 60.0 * (i / cols) as f32), vec2(bw, 52.0));
            let t = touch(ui, b, ("sideact", i), label);
            let e = b.expand(1.0 * t.hover - 2.0 * t.press);
            let (fg, bg) = if on { (on_accent(a), a.theme().accent) } else { (ink.full(), ink.a(0.09 + 0.08 * t.hover.clamp(0.0, 1.0))) };
            ui.painter().rect_filled(e, 15.0, bg);
            icon(ui.painter(), pos2(b.center().x, b.min.y + 18.0), glyph, 18.0, fg, on);
            line(ui.painter(), pos2(b.center().x, b.max.y - 12.0), Align2::CENTER_CENTER, label, 11.5, 600, fg, bw - 6.0);
            if t.r.clicked() {
                if let Act::End(s) = act { a.ask_end(&ctx, s) } else { a.perform(&ctx, act) }
            }
        }
        // the facts
        let t0 = trail::now() - (p.born / 10_000_000 - 11_644_473_600);
        let mut facts: Vec<(&str, String)> = vec![];
        if whole && v.len() > 1 {
            facts.push(("Processes", v.len().to_string()));
        } else {
            facts.push(("Number", p.pid.to_string()));
        }
        if !p.info.company.is_empty() {
            facts.push(("Made by", p.info.company.clone()));
        }
        if !p.info.version.is_empty() {
            facts.push(("Version", p.info.version.clone()));
        }
        if p.born > 0 && t0 >= 0 {
            facts.push(("Running for", know::span(t0 as u64)));
        }
        facts.push(("Disk", know::rate(v.iter().map(|p| p.disk()).sum())));
        if a.snap.net_each {
            facts.push(("Network", know::rate(v.iter().map(|p| p.net).sum())));
        }
        facts.push(("Graphics", format!("{}  {}", know::percent(v.iter().map(|p| p.gpu).sum::<f32>().min(100.0)), know::bytes(v.iter().map(|p| p.vram).sum()))));
        facts.push(("Priority", act::priority_name(p.priority).into()));
        facts.push(("Threads", know::commas(v.iter().map(|p| p.threads as u64).sum())));
        facts.push(("Handles", know::commas(v.iter().map(|p| p.handles as u64).sum())));
        if !p.own.user.is_empty() {
            facts.push(("User", if p.own.admin { format!("{}, administrator", p.own.user) } else { p.own.user.clone() }));
        }
        if p.services.len() == 1 || !whole && !p.services.is_empty() {
            facts.push(("Services", p.services.join(", ")));
        }
        if !p.path.is_empty() {
            facts.push(("File", p.path.to_string()));
        }
        if !whole && !p.own.cmd.is_empty() {
            facts.push(("Command", p.own.cmd.clone()));
        }
        for (n, f) in facts {
            let j = {
                let mut j = egui::text::LayoutJob::simple(f.clone(), font(600, 12.5), ink.full(), w - 92.0);
                j.wrap.max_rows = 5;
                j.wrap.break_anywhere = true;
                ui.painter().layout_job(j)
            };
            let (q, _) = ui.allocate_exact_size(vec2(r.width(), j.size().y.max(16.0) + 9.0), Sense::hover());
            let t = touch(ui, q.shrink2(vec2(12.0, 0.0)), ("fact", n), n);
            ui.painter().rect_filled(q.shrink2(vec2(12.0, 0.0)), 9.0, ink.a(0.06 * t.hover.clamp(0.0, 1.0)));
            text(ui.painter(), pos2(x, q.min.y + 12.5), Align2::LEFT_CENTER, n, 12.5, 500, ink.a(0.6));
            ui.painter().galley(pos2(x + 92.0, q.min.y + 5.0), j, ink.full());
            if t.r.clicked() {
                a.perform(&ctx, Act::Copy(f));
            }
        }
    });
}

// ------------------------------------------------------------ performance

fn facts(a: &App, ui: &Ui, r: Rect, v: &[(&str, String)]) {
    let cols = ((r.width() / 170.0) as usize).clamp(2, 5);
    let w = r.width() / cols as f32;
    for (i, (n, s)) in v.iter().enumerate() {
        let p = pos2(r.min.x + w * (i % cols) as f32, r.min.y + 54.0 * (i / cols) as f32);
        text(ui.painter(), p + vec2(0.0, 10.0), Align2::LEFT_CENTER, n, 12.5, 500, fade(a.ink(), 0.6));
        line(ui.painter(), p + vec2(0.0, 30.0), Align2::LEFT_CENTER, s, 16.5, 600, a.ink(), w - 14.0);
    }
}
fn performance(a: &mut App, ui: &mut Ui, area: Rect) {
    let s = a.snap.clone();
    let ink = a.ink();
    let accent = a.theme().accent;
    let d = enter_page(a, ui);
    let t: HashMap<String, Vec<f32>> = {
        let t = a.shared.trail.lock().unwrap();
        t.lines.iter().filter(|(k, _)| !k.starts_with("app")).map(|(k, v)| (k.clone(), v.iter().copied().collect())).collect()
    };
    let get = |k: &str| t.get(k).cloned().unwrap_or_default();
    let disk_name = |n: &str| n.split_once(' ').map_or(format!("Disk {n}"), |x| x.1.to_string());
    // everything there is, down the left
    let mut tiles: Vec<(String, String, String, Vec<f32>, f32, &str)> = vec![
        ("cpu".into(), "Processor".into(), know::percent(s.cpu), get("cpu"), 100.0, ic::CPU),
        ("mem".into(), "Memory".into(), know::percent(s.mem_part()), get("mem"), 100.0, ic::MEMORY),
    ];
    for (i, g) in s.gpus.iter().enumerate() {
        tiles.push((format!("gpu{i}"), if s.gpus.len() > 1 { format!("Graphics {}", i + 1) } else { "Graphics".into() }, know::percent(g.busy), get(&format!("gpu{i}")), 100.0, ic::GRAPHICS_CARD));
    }
    for (i, d) in s.disks.iter().enumerate() {
        tiles.push((format!("disk{i}"), format!("Disk {}", disk_name(&d.name).trim_start_matches("Disk ")), know::percent(d.busy), get(&format!("disk:{}", d.name)), 100.0, ic::HARD_DRIVE));
    }
    for (i, n) in s.nets.iter().enumerate() {
        let l: Vec<f32> = get(&format!("netd:{}", n.name)).iter().zip(get(&format!("netu:{}", n.name))).map(|(a, b)| a + b).collect();
        let m = l.iter().copied().fold(125_000.0, f32::max);
        tiles.push((format!("net{i}"), if n.wifi { "Wi-Fi".into() } else { n.name.clone() }, know::bits(n.down + n.up), l, m, if n.wifi { ic::WIFI_HIGH } else { ic::PLUGS_CONNECTED }));
    }
    if !tiles.iter().any(|t| t.0 == a.view.0) {
        a.view.0 = "cpu".into();
    }
    let lw = if area.width() > 760.0 { 210.0 } else { 150.0 };
    let left = Rect::from_min_max(pos2(area.min.x + 12.0, TOP + 4.0 + d), pos2(area.min.x + 12.0 + lw, area.max.y));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(left).id_salt("tiles"));
    c.set_clip_rect(Rect::from_min_max(pos2(area.min.x, TOP), left.max));
    egui::ScrollArea::vertical().id_salt("perftiles").auto_shrink([false, false]).show(&mut c, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for (k, name, val, l, m, glyph) in &tiles {
            let (q, _) = ui.allocate_exact_size(vec2(lw, 74.0), Sense::hover());
            let q = Rect::from_min_size(q.min, vec2(lw, 66.0));
            let on = a.view.0 == *k;
            let h = touch(ui, q, ("perf", k), name);
            ui.painter().rect_filled(q.expand(-1.5 * h.press), 18.0, if on { fade(accent, 0.24) } else { a.veil(0.10 + 0.08 * h.hover.clamp(0.0, 1.0)) });
            icon(ui.painter(), pos2(q.min.x + 21.0, q.min.y + 21.0), glyph, 16.5, ink, on);
            line(ui.painter(), pos2(q.min.x + 36.0, q.min.y + 21.0), Align2::LEFT_CENTER, name, 13.5, 600, ink, lw - 46.0);
            text(ui.painter(), pos2(q.min.x + 14.0, q.min.y + 45.0), Align2::LEFT_CENTER, val, 16.0, 700, ink);
            if lw > 190.0 {
                spark(ui.painter(), Rect::from_min_max(pos2(q.max.x - lw * 0.42, q.min.y + 33.0), q.max - vec2(12.0, 10.0)), l, *m, accent);
            }
            if h.r.clicked() {
                a.view.0 = k.clone();
            }
        }
        ui.add_space(20.0);
    });

    let body = Rect::from_min_max(pos2(left.max.x + 18.0, TOP + d), pos2(area.max.x, area.max.y));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("perfbody"));
    c.set_clip_rect(body);
    let secs = a.cfg.every as f32 / 1000.0;
    let key = a.view.0.clone();
    egui::ScrollArea::vertical().id_salt(("perfscroll", &key)).auto_shrink([false, false]).show(&mut c, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let w = body.width() - 24.0;
        let gh = (body.height() - 330.0).clamp(170.0, 420.0);
        let hw = a.shared.hard.clone();
        let hard = if a.made_up { crate::demo::hard() } else { hw };
        let head = |ui: &mut Ui, big: &str, small: &str| -> Rect {
            let (q, _) = ui.allocate_exact_size(vec2(body.width(), 50.0), Sense::hover());
            let b = text(ui.painter(), pos2(q.min.x + 2.0, q.min.y + 21.0), Align2::LEFT_CENTER, big, 26.0, 700, ink);
            line(ui.painter(), pos2(q.min.x + w, q.min.y + 24.0), Align2::RIGHT_CENTER, small, 13.5, 500, fade(ink, 0.65), w - b.width() - 24.0);
            q
        };
        let num: usize = key.trim_start_matches(|c: char| c.is_alphabetic()).parse().unwrap_or(0);
        let pc = |v: f32| know::percent(v);
        if key == "cpu" {
            head(ui, &know::percent(s.cpu), &hard.cpu);
            let (q, _) = ui.allocate_exact_size(vec2(body.width(), gh + 52.0), Sense::hover());
            let g = Rect::from_min_size(q.min, vec2(w, gh));
            if a.view.1 {
                // every core on its own
                let n = s.cores.len().max(1);
                let cols = (1..=n).find(|c| (w / *c as f32) / (gh / n.div_ceil(*c) as f32) < 2.6).unwrap_or(n).max(2);
                let rows = n.div_ceil(cols);
                let (cw, ch) = ((w - 6.0 * (cols - 1) as f32) / cols as f32, (gh - 6.0 * (rows - 1) as f32) / rows as f32);
                for i in 0..n {
                    let b = Rect::from_min_size(g.min + vec2((cw + 6.0) * (i % cols) as f32, (ch + 6.0) * (i / cols) as f32), vec2(cw, ch));
                    ui.painter().rect_filled(b, 12.0, a.veil(0.10));
                    spark(&ui.painter().with_clip_rect(b.intersect(ui.clip_rect())), b.shrink(6.0), &get(&format!("core{i}")), 100.0, accent);
                    text(ui.painter(), b.min + vec2(10.0, 12.0), Align2::LEFT_CENTER, &i.to_string(), 11.0, 600, fade(ink, 0.5));
                    text(ui.painter(), pos2(b.max.x - 9.0, b.min.y + 12.0), Align2::RIGHT_CENTER, &know::percent(s.cores[i]), 11.0, 600, fade(ink, 0.8));
                }
            } else {
                graph(a, ui, g, "cpu", &[(&get("cpu"), accent)], 100.0, secs, pc);
            }
            if let Some(i) = chips(a, ui, pos2(q.min.x, g.max.y + 26.0), "cores", &["Together", "Each core"], a.view.1 as usize) {
                a.view.1 = i == 1;
            }
            let v = [
                ("Speed", format!("{:.2} GHz", s.mhz / 1000.0)),
                ("Processes", know::commas(s.procs.len() as u64)),
                ("Threads", know::commas(s.threads as u64)),
                ("Handles", know::commas(s.handles as u64)),
                ("On for", know::span(s.up)),
                ("Windows itself", know::percent(s.kernel)),
                ("Cores", format!("{} ({} threads)", hard.cores, hard.threads)),
                ("Base speed", format!("{:.2} GHz", hard.base_mhz as f32 / 1000.0)),
                ("L2 cache", know::bytes(hard.l2)),
                ("L3 cache", know::bytes(hard.l3)),
                ("Virtual machines", if hard.virt { "Ready".into() } else { "Off".into() }),
            ];
            let (q, _) = ui.allocate_exact_size(vec2(body.width(), 190.0), Sense::hover());
            facts(a, ui, Rect::from_min_size(q.min + vec2(2.0, 8.0), vec2(w, 180.0)), &v);
        } else if key == "mem" {
            let m = &s.mem;
            let used = m.total.saturating_sub(m.free);
            head(ui, &know::bytes(used), &format!("of {}", know::bytes(m.total)));
            let (q, _) = ui.allocate_exact_size(vec2(body.width(), gh + 14.0), Sense::hover());
            graph(a, ui, Rect::from_min_size(q.min, vec2(w, gh)), "mem", &[(&get("mem"), accent)], 100.0, secs, pc);
            // where it went: the biggest programs, side by side
            let mut top: Vec<&Group> = s.groups.iter().collect();
            top.sort_by(|a, b| b.mem.cmp(&a.mem));
            let (q, _) = ui.allocate_exact_size(vec2(body.width(), 62.0), Sense::hover());
            let b = Rect::from_min_size(q.min, vec2(w, 40.0));
            ui.painter().rect_filled(b, 14.0, a.veil(0.10));
            let mut x = b.min.x;
            for (i, g) in top.iter().take(9).enumerate() {
                let gw = g.mem as f32 / m.total.max(1) as f32 * w;
                if gw < 12.0 {
                    break;
                }
                let r = Rect::from_min_size(pos2(x, b.min.y), vec2(gw, 40.0)).shrink2(vec2(1.0, 0.0));
                x += gw;
                let sel = Sel::Group(g.key.clone());
                let h = touch(ui, r, ("part", i), &g.name);
                ui.painter().rect_filled(r, if i == 0 { 14.0 } else { 6.0 }, fade(accent, 0.62 - 0.05 * i as f32 + 0.2 * h.hover.clamp(0.0, 1.0)));
                if gw > 34.0 {
                    a.icons.paint(ui.painter(), pos2(r.min.x + 18.0, r.center().y), 20.0, &g.path, ink);
                }
                if gw > 110.0 {
                    line(ui.painter(), pos2(r.min.x + 34.0, r.center().y), Align2::LEFT_CENTER, &g.name, 12.5, 600, ink, gw - 44.0);
                }
                tooltip(ui, &h.r, &format!("{}  {}", g.name, know::bytes(g.mem)));
                if h.r.clicked() {
                    let c = ui.ctx().clone();
                    a.go(&c, Page::Apps);
                    a.sel = Some(sel);
                }
            }
            let v = [
                ("Free", know::bytes(m.free)),
                ("Set aside for files", know::bytes(m.cached)),
                ("Compressed", know::bytes(m.squeezed)),
                ("Promised", format!("{} of {}", know::bytes(m.commit), know::bytes(m.commit_limit))),
                ("Windows, can swap", know::bytes(m.paged)),
                ("Windows, cannot swap", know::bytes(m.nonpaged)),
                ("Kind", if hard.ram_mhz > 0 { format!("{} {} MT/s", hard.ram_kind, hard.ram_mhz) } else { "\u{2013}".into() }),
                ("Slots", if hard.ram_slots > 0 { format!("{} of {} used", hard.ram_used, hard.ram_slots) } else { "\u{2013}".into() }),
                ("Kept by hardware", know::bytes(hard.installed.saturating_sub(m.total))),
            ];
            let (q, _) = ui.allocate_exact_size(vec2(body.width(), 190.0), Sense::hover());
            facts(a, ui, Rect::from_min_size(q.min + vec2(2.0, 4.0), vec2(w, 180.0)), &v);
        } else if key.starts_with("gpu") {
            let Some(g) = s.gpus.get(num) else { return };
            head(ui, &know::percent(g.busy), &g.name);
            let (q, _) = ui.allocate_exact_size(vec2(body.width(), gh + 14.0), Sense::hover());
            graph(a, ui, Rect::from_min_size(q.min, vec2(w, gh)), "gpu", &[(&get(&key), accent), (&get(&format!("vram{num}")), fade(ink, 0.5))], 100.0, secs, pc);
            let mut v = vec![("Its memory", format!("{} of {}", know::bytes(g.vram), know::bytes(g.vram_total))), ("Borrowed memory", know::bytes(g.shared))];
            if g.temp > 0 {
                v.push(("Temperature", format!("{} \u{b0}C", g.temp)));
            }
            if g.watts > 0.0 {
                v.push(("Power", format!("{:.0} W", g.watts)));
            }
            if g.clock > 0 {
                v.push(("Speed", format!("{} MHz", g.clock)));
                v.push(("Fan", know::percent(g.fan as f32)));
            }
            if !g.driver.is_empty() {
                v.push(("Driver", g.driver.clone()));
            }
            for (n, k) in g.engines.iter().filter(|e| ["3D", "Copy", "VideoDecode", "VideoEncode", "VideoCodec", "Compute"].contains(&e.0.as_str())) {
                let n = match n.as_str() {
                    "VideoDecode" | "VideoCodec" => "Playing video",
                    "VideoEncode" => "Recording video",
                    "Copy" => "Copying",
                    "3D" => "Drawing",
                    _ => "Computing",
                };
                v.push((n, know::percent(*k)));
            }
            let (q, _) = ui.allocate_exact_size(vec2(body.width(), 220.0), Sense::hover());
            facts(a, ui, Rect::from_min_size(q.min + vec2(2.0, 4.0), vec2(w, 200.0)), &v);
        } else if key.starts_with("disk") {
            let Some(d) = s.disks.get(num) else { return };
            head(ui, &know::percent(d.busy), &format!("{}  {}", disk_name(&d.name), d.model));
            let (q, _) = ui.allocate_exact_size(vec2(body.width(), gh + 14.0), Sense::hover());
            graph(a, ui, Rect::from_min_size(q.min, vec2(w, gh * 0.55)), "diskbusy", &[(&get(&format!("disk:{}", d.name)), accent)], 100.0, secs, pc);
            let (rd, wr) = (get(&format!("diskr:{}", d.name)), get(&format!("diskw:{}", d.name)));
            let m = rd.iter().chain(&wr).copied().fold(1_048_576.0, f32::max) * 1.1;
            graph(a, ui, Rect::from_min_max(pos2(q.min.x, q.min.y + gh * 0.55 + 10.0), pos2(q.min.x + w, q.min.y + gh)), "diskrate", &[(&rd, accent), (&wr, fade(ink, 0.55))], m, secs, |v| know::rate(v as f64));
            let mut v = vec![("Reading", know::rate(d.read)), ("Writing", know::rate(d.write)), ("Answers in", format!("{:.1} ms", d.wait_ms))];
            if d.total > 0 {
                v.push(("Free", know::bytes(d.free)));
                v.push(("Size", know::bytes(d.total)));
            }
            let (q, _) = ui.allocate_exact_size(vec2(body.width(), 120.0), Sense::hover());
            facts(a, ui, Rect::from_min_size(q.min + vec2(2.0, 4.0), vec2(w, 110.0)), &v);
        } else {
            let Some(n) = s.nets.get(num) else { return };
            head(ui, &know::bits(n.down + n.up), &n.card);
            let (q, _) = ui.allocate_exact_size(vec2(body.width(), gh + 14.0), Sense::hover());
            let (dn, up) = (get(&format!("netd:{}", n.name)), get(&format!("netu:{}", n.name)));
            let m = dn.iter().chain(&up).copied().fold(125_000.0, f32::max) * 1.1;
            graph(a, ui, Rect::from_min_size(q.min, vec2(w, gh)), "net", &[(&dn, accent), (&up, fade(ink, 0.55))], m, secs, |v| know::bits(v as f64));
            let v = [("Receiving", know::bits(n.down)), ("Sending", know::bits(n.up)), ("Received", know::bytes(n.got)), ("Sent", know::bytes(n.sent)), ("Link", know::bits(n.speed as f64 / 8.0))];
            let (q, _) = ui.allocate_exact_size(vec2(body.width(), 120.0), Sense::hover());
            facts(a, ui, Rect::from_min_size(q.min + vec2(2.0, 4.0), vec2(w, 110.0)), &v);
        }
    });
    a.scroll = 0.0;
}

// ------------------------------------------------------------ history

fn history(a: &mut App, ui: &mut Ui, area: Rect) {
    let d = enter_page(a, ui);
    let find = a.find.trim().to_lowercase();
    let on = [1, 7, 30].iter().position(|x| *x == a.days).unwrap_or(0);
    if let Some(i) = chips(a, ui, pos2(area.min.x + 20.0, TOP + 22.0 + d), "days", &["Today", "7 days", "30 days"], on) {
        a.days = [1, 7, 30][i];
    }
    let mut v = a.shared.trail.lock().unwrap().total(a.days);
    v.retain(|(k, u)| has(&find, &u.name) || has(&find, k));
    let (by, up) = *a.sort.entry(Page::History).or_insert((1, false));
    let whole = |s: f64| if s < 60.0 { 0 } else { s as u64 / 60 };
    v.sort_by(|(_, x), (_, y)| {
        let o = match by {
            0 => y.name.to_lowercase().cmp(&x.name.to_lowercase()),
            // whole minutes: what reads the same counts as the same
            1 => whole(x.front).cmp(&whole(y.front)).then(whole(x.open).cmp(&whole(y.open))),
            2 => whole(x.open).cmp(&whole(y.open)),
            3 => x.cpu.total_cmp(&y.cpu),
            4 => x.disk.total_cmp(&y.disk),
            _ => x.net.total_cmp(&y.net),
        };
        let o = if up != (by == 0) { o } else { o.reverse() };
        o.then_with(|| x.name.to_lowercase().cmp(&y.name.to_lowercase()))
    });
    // below the column names, so that a click on those still sorts
    hold(a, ui, Rect::from_min_max(pos2(area.min.x, TOP + 78.0 + d), area.max), &mut v, |t| t.0.clone());
    let top = |f: fn(&trail::Use) -> f64| v.iter().map(|u| f(&u.1)).fold(1.0, f64::max);
    let m = [top(|u| u.front), top(|u| u.open), top(|u| u.cpu), top(|u| u.disk), top(|u| u.net)];
    let cols = [Col("Name", 0.0, false), Col("In front", 104.0, true), Col("Open", 104.0, true), Col("Processor time", 128.0, true), Col("Disk", 100.0, true), Col("Network", 100.0, true)];
    let net = a.snap.net_each;
    let n = v.len();
    list(a, ui, area, TOP + 46.0 + d, &cols, n, 40.0, None, |a, ui, i, r, c| {
        let u = &v[i].1;
        let ink = a.ink();
        let t = touch(ui, r, ("hist", &v[i].0), &u.name);
        ground(a, ui, r, t.hover, false);
        a.icons.paint(ui.painter(), pos2(r.min.x + 26.0, r.center().y), 22.0, &u.path.as_str().into(), ink);
        line(ui.painter(), pos2(r.min.x + 46.0, r.center().y), Align2::LEFT_CENTER, &u.name, 14.0, 600, ink, c[0].width() - 56.0);
        let s = |x: f64| if x < 1.0 { "0 min".to_string() } else { know::span(x as u64) };
        let vals = [(s(u.front), u.front), (s(u.open), u.open), (s(u.cpu), u.cpu), (know::bytes(u.disk as u64), u.disk), (if net || u.net > 0.0 { know::bytes(u.net as u64) } else { "\u{2013}".into() }, u.net)];
        for (k, (c, (t, x))) in c.iter().skip(1).zip(vals).enumerate() {
            amount(a, ui, *c, &t, if x < 1.0 { 0.0 } else { (x / m[k]) as f32 }, 600);
        }
    });
}

// ------------------------------------------------------------ startup

fn startup(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let d = enter_page(a, ui);
    let find = a.find.trim().to_lowercase();
    let v: Vec<(usize, Starter)> = a.starters.iter().cloned().enumerate().filter(|(_, s)| has(&find, &s.title) || has(&find, &s.cmd)).collect();
    let s = a.snap.clone();
    // how much it has cost since the start, if it runs
    let cost = |x: &Starter| {
        let p = x.path.to_lowercase();
        s.groups.iter().find(|g| !p.is_empty() && *g.key == *p).map(|g| (g.procs.iter().map(|i| s.procs[*i].cpu_time).sum::<i64>() as f64 / 1e7, g.mem))
    };
    let mut v: Vec<(usize, Starter, Option<(f64, u64)>)> = v.into_iter().map(|(i, x)| (i, cost(&x), x)).map(|(i, c, x)| (i, x, c)).collect();
    let (by, up) = *a.sort.entry(Page::Startup).or_insert((3, false));
    v.sort_by(|(_, x, cx), (_, y, cy)| {
        let o = match by {
            0 => y.title.to_lowercase().cmp(&x.title.to_lowercase()),
            1 => cx.map_or(0, |c| c.1).cmp(&cy.map_or(0, |c| c.1)),
            2 => cx.map_or(0.0, |c| c.0).total_cmp(&cy.map_or(0.0, |c| c.0)),
            _ => x.on.cmp(&y.on).then(y.title.to_lowercase().cmp(&x.title.to_lowercase())),
        };
        if up != (by == 0) { o } else { o.reverse() }
    });
    let cols = [Col("Name", 0.0, false), Col("Memory now", 120.0, true), Col("Processor time", 130.0, true), Col("Starts", 96.0, true)];
    let mut knobs = vec![];
    let accent = a.theme().accent;
    let n = v.len();
    let mut flip = None;
    list(a, ui, area, TOP + d, &cols, n, 54.0, None, |a, ui, i, r, c| {
        let (at, x, cost) = &v[i];
        let ink = fade(a.ink(), if x.on { 1.0 } else { 0.6 });
        let t = touch(ui, r, ("starter", &x.name, x.everybody()), &x.title);
        ground(a, ui, r, t.hover, false);
        a.icons.paint(ui.painter(), pos2(r.min.x + 28.0, r.center().y), 26.0, &x.path.as_str().into(), ink);
        let by = if x.missing { "Its file is gone" } else { &x.company };
        let dy = if by.is_empty() { 0.0 } else { 9.0 };
        line(ui.painter(), pos2(r.min.x + 52.0, r.center().y - dy), Align2::LEFT_CENTER, &x.title, 14.5, 600, ink, c[0].width() - 66.0);
        line(ui.painter(), pos2(r.min.x + 52.0, r.center().y + 10.0), Align2::LEFT_CENTER, by, 12.5, 500, fade(ink, 0.6), c[0].width() - 66.0);
        let (mem, cpu) = cost.map_or(("Not running".into(), "\u{2013}".to_string()), |c| (know::bytes(c.1), if c.0 < 1.0 { "0 s".into() } else { know::span(c.0 as u64) }));
        if let Some(q) = c.get(1) {
            amount(a, ui, *q, &mem, cost.map_or(0.0, |c| c.1 as f32 / 1.5e9), 600);
        }
        if let Some(q) = c.get(2) {
            amount(a, ui, *q, &cpu, cost.map_or(0.0, |c| c.0 as f32 / 600.0), 600);
        }
        let mut on = x.on;
        if toggle(ui, pos2(r.max.x - 38.0, r.center().y), &format!("start{at}"), &mut on, a.ink(), accent, &mut knobs) {
            flip = Some(*at);
        } else if t.r.secondary_clicked() {
            let mut m = vec![item(if x.on { ic::TOGGLE_LEFT } else { ic::TOGGLE_RIGHT }, if x.on { "Do not start" } else { "Start with Windows" }, "", Act::Starter(*at))];
            if !x.path.is_empty() {
                m.push(item(ic::FOLDER_OPEN, "Show in folder", "", Act::Reveal(x.path.clone())));
                m.push(item(ic::INFO, "Properties", "", Act::Properties(x.path.clone())));
            }
            m.push(item(ic::GLOBE, "Look it up", "", Act::Search(format!("{} {}", x.title, x.path.rsplit('\\').next().unwrap_or("")))));
            if !matches!(x.from, From::Store { .. }) {
                m.push(item(ic::COPY, "Copy command", "", Act::Copy(x.cmd.clone())));
            }
            a.menu = Some(crate::app::Menu { at: t.r.interact_pointer_pos().unwrap_or(r.center()), items: m, born: ctx.time() });
        }
    });
    paint_knobs(a, ui, knobs, "starterknobs", Rect::from_min_max(pos2(area.min.x, TOP + 31.0), area.max));
    if let Some(i) = flip {
        a.perform(&ctx, Act::Starter(i));
    }
}
/// Glass knobs, a few dozen at a time: one body of glass holds no more.
fn paint_knobs(a: &App, ui: &Ui, k: Vec<Drop>, id: &str, clip: Rect) {
    for (i, k) in k.chunks(20).enumerate() {
        let mut g = Glass::clear(k.to_vec()).merge(1.0);
        (g.bevel, g.thick, g.blur, g.calm, g.shadow) = (10.0, 8.0, 0.0, 0.0, 0.8);
        g.tint = [1.0, 1.0, 1.0, 0.45];
        g.paint(&ui.painter().with_clip_rect(clip), &a.fx, &format!("{id}{i}"));
    }
}

// ------------------------------------------------------------ cleaning up

fn cleanup(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let out = egui::ScrollArea::vertical().scroll_bar_rect(bar(area)).id_salt("clean").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let d = enter_page(a, ui);
        let ink = a.ink();
        let w = (area.width() - 56.0).min(820.0);
        let x = area.min.x + (area.width() - w) / 2.0;
        ui.add_space(TOP + 10.0 + d);
        let (r, _) = ui.allocate_exact_size(vec2(area.width(), 92.0), Sense::hover());
        let sum: u64 = a.piles.iter().filter(|p| p.on).map(|p| p.size).sum();
        text(ui.painter(), pos2(x + 4.0, r.min.y + 32.0), Align2::LEFT_CENTER, &know::bytes(sum), 36.0, 700, ink);
        text(ui.painter(), pos2(x + 5.0, r.min.y + 64.0), Align2::LEFT_CENTER, if a.weighing { "Looking\u{2026}" } else { "can go" }, 14.0, 500, fade(ink, 0.65));
        let b = Rect::from_min_size(pos2(x + w - 150.0, r.min.y + 18.0), vec2(150.0, 48.0));
        let on = sum > 0 && !a.cleaning;
        if solid(ui, b, "cleango", ic::BROOM, if a.cleaning { "Cleaning\u{2026}" } else { "Clean up" }, fade(on_accent(a), if on { 1.0 } else { 0.6 }), fade(a.theme().accent, if on { 1.0 } else { 0.35 })) && on {
            a.clean(&ctx);
        }
        let most = a.piles.iter().map(|p| p.size).max().unwrap_or(1).max(1);
        let mut knobs = vec![];
        for i in 0..a.piles.len() {
            let (r, _) = ui.allocate_exact_size(vec2(area.width(), 56.0), Sense::hover());
            let q = Rect::from_min_size(pos2(x, r.min.y), vec2(w, 50.0));
            let mut p = a.piles[i].clone();
            let t = touch(ui, q, ("pile", i), p.name);
            ui.painter().rect_filled(q, 18.0, a.veil(0.10 + 0.06 * t.hover.clamp(0.0, 1.0)));
            let k = spring(&ctx, Id::unique(("pilek", i)), p.size as f32 / most as f32, 80.0, 18.0).clamp(0.0, 1.0);
            if p.size > 0 {
                ui.painter().rect_filled(Rect::from_min_size(q.min, vec2((q.width() * k).max(36.0), q.height())), 18.0, fade(a.theme().accent, if p.on { 0.24 } else { 0.10 }));
            }
            let glyph = match p.name {
                "Recycle bin" => ic::TRASH,
                "Browser caches" => ic::GLOBE,
                "Graphics caches" => ic::GRAPHICS_CARD,
                "Thumbnails" => ic::IMAGE,
                "Downloaded updates" => ic::DOWNLOAD_SIMPLE,
                n if n.contains("rash") => ic::BUG,
                _ => ic::FILE_DASHED,
            };
            icon(ui.painter(), pos2(q.min.x + 26.0, q.center().y), glyph, 19.0, ink, false);
            let b = text(ui.painter(), pos2(q.min.x + 48.0, q.center().y), Align2::LEFT_CENTER, p.name, 14.5, 600, ink);
            if p.admin && !crate::system::elevated() {
                icon(ui.painter(), pos2(b.max.x + 14.0, q.center().y), ic::SHIELD, 14.0, fade(ink, 0.6), false);
            }
            let size = if a.weighing && p.size == 0 { "\u{2026}".into() } else { know::bytes(p.size) };
            text(ui.painter(), pos2(q.max.x - 80.0, q.center().y), Align2::RIGHT_CENTER, &size, 14.5, 700, ink);
            let hit = toggle(ui, pos2(q.max.x - 38.0, q.center().y), &format!("pilet{i}"), &mut p.on, ink, a.theme().accent, &mut knobs);
            if t.r.clicked() && !hit {
                p.on = !p.on;
            }
            a.piles[i].on = p.on;
            if t.r.secondary_clicked() && let Some(d) = p.dirs.iter().find(|d| d.is_dir()) {
                let m = vec![item(ic::FOLDER_OPEN, "Show in folder", "", Act::Reveal(d.to_string_lossy().into_owned()))];
                a.menu = Some(crate::app::Menu { at: t.r.interact_pointer_pos().unwrap_or(q.center()), items: m, born: ctx.time() });
            }
        }
        paint_knobs(a, ui, knobs, "pileknobs", ui.clip_rect());

        // programs that sit there, big and unused
        let s = a.snap.clone();
        let today: HashMap<String, f64> = a.shared.trail.lock().unwrap().total(1).into_iter().map(|(k, u)| (k, u.front)).collect();
        let mut idle: Vec<&Group> = s.groups.iter().filter(|g| g.kind != Kind::Windows && g.mem > 150 << 20 && g.cpu < 1.0 && today.get(&*g.key).copied().unwrap_or(0.0) < 60.0 && know::stem(&g.name) != "pulse").collect();
        idle.sort_by(|a, b| b.mem.cmp(&a.mem));
        idle.truncate(6);
        if !idle.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(area.width(), 48.0), Sense::hover());
            heading(ui, pos2(x + 4.0, r.min.y + 30.0), "Open, but not used today", ink);
            for g in idle {
                let (r, _) = ui.allocate_exact_size(vec2(area.width(), 46.0), Sense::hover());
                let q = Rect::from_min_size(pos2(x, r.min.y), vec2(w, 44.0));
                let t = touch(ui, q, ("idle", &g.key), &g.name);
                ground(a, ui, q, t.hover, false);
                a.icons.paint(ui.painter(), pos2(q.min.x + 26.0, q.center().y), 24.0, &g.path, ink);
                line(ui.painter(), pos2(q.min.x + 48.0, q.center().y), Align2::LEFT_CENTER, &g.name, 14.5, 600, ink, w - 260.0);
                text(ui.painter(), pos2(q.max.x - 96.0, q.center().y), Align2::RIGHT_CENTER, &know::bytes(g.mem), 14.0, 600, ink);
                let sel = Sel::Group(g.key.clone());
                let shown = g.kind == Kind::App;
                if chip(ui, Rect::from_min_size(pos2(q.max.x - 80.0, q.center().y - 15.0), vec2(72.0, 30.0)), ("idlex", &g.key), if shown { "Close" } else { "End" }, false, a) {
                    if shown { a.perform(&ctx, Act::Close(sel)) } else { a.ask_end(&ctx, sel) }
                } else if t.r.secondary_clicked() {
                    open_menu(a, &ctx, t.r.interact_pointer_pos().unwrap_or(q.center()), sel);
                }
            }
        }
        ui.add_space(70.0);
    });
    a.scroll = out.state.unclamped_offset().y;
}

// ------------------------------------------------------------ tools

fn tools(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let out = egui::ScrollArea::vertical().scroll_bar_rect(bar(area)).id_salt("tools").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let d = enter_page(a, ui);
        let ink = a.ink();
        let w = (area.width() - 56.0).min(820.0);
        let x = area.min.x + (area.width() - w) / 2.0;
        ui.add_space(TOP + 6.0 + d);
        // who has this file open
        let (r, _) = ui.allocate_exact_size(vec2(area.width(), 178.0), Sense::hover());
        heading(ui, pos2(x + 4.0, r.min.y + 20.0), "Who is using this file?", ink);
        let q = Rect::from_min_size(pos2(x, r.min.y + 42.0), vec2(w, 120.0));
        let over = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let t = touch(ui, q, "drop", "Choose a file");
        ui.painter().rect_filled(q, 24.0, if over { fade(a.theme().accent, 0.35) } else { a.veil(0.12 + 0.06 * t.hover.clamp(0.0, 1.0)) });
        icon(ui.painter(), pos2(q.center().x, q.min.y + 42.0), if over { ic::DOWNLOAD_SIMPLE } else { ic::FILE_MAGNIFYING_GLASS }, 30.0, ink, false);
        text(ui.painter(), pos2(q.center().x, q.min.y + 82.0), Align2::CENTER_CENTER, "Drop a file or folder here", 15.0, 600, ink);
        if t.r.clicked() && !crate::testing() {
            let c = ctx.clone();
            if let Some(p) = pick_file() {
                a.hold(&c, p);
            }
        }
        if let Some((p, res)) = a.holding.clone() {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let (r, _) = ui.allocate_exact_size(vec2(area.width(), 36.0), Sense::hover());
            let say = match &res {
                None => format!("Looking at {name}\u{2026}"),
                Some(Err(e)) => e.clone(),
                Some(Ok(v)) if v.is_empty() => format!("Nobody has {name} open"),
                Some(Ok(_)) => format!("{name} is open in"),
            };
            line(ui.painter(), pos2(x + 4.0, r.min.y + 16.0), Align2::LEFT_CENTER, &say, 15.0, 600, ink, w);
            if let Some(Ok(v)) = res {
                for (pid, n) in v {
                    let (r, _) = ui.allocate_exact_size(vec2(area.width(), 46.0), Sense::hover());
                    let q = Rect::from_min_size(pos2(x, r.min.y), vec2(w, 44.0));
                    let pr = a.snap.procs.iter().find(|p| p.pid == pid).cloned();
                    ui.painter().rect_filled(q, 16.0, a.veil(0.10));
                    a.icons.paint(ui.painter(), pos2(q.min.x + 26.0, q.center().y), 24.0, &pr.as_ref().map(|p| p.path.clone()).unwrap_or("".into()), ink);
                    let title = pr.as_ref().map_or(n.clone(), |p| p.title().to_string());
                    line(ui.painter(), pos2(q.min.x + 48.0, q.center().y), Align2::LEFT_CENTER, &title, 14.5, 600, ink, w - 180.0);
                    if let Some(p) = pr && chip(ui, Rect::from_min_size(pos2(q.max.x - 80.0, q.center().y - 15.0), vec2(72.0, 30.0)), ("holder", pid), "End", false, a) {
                        a.ask_end(&ctx, Sel::Proc(p.key()));
                    }
                }
            }
            ui.add_space(12.0);
        }
        let hung: Vec<Arc<str>> = a.snap.groups.iter().filter(|g| g.hung).map(|g| g.key.clone()).collect();
        let part = |a: &mut App, ui: &mut Ui, title: &str, v: &[(&'static str, &str, &str)]| -> Option<usize> {
            let cols = if w > 640.0 { 3 } else { 2 };
            let cw = (w - 10.0 * (cols - 1) as f32) / cols as f32;
            let rows = v.len().div_ceil(cols);
            let (r, _) = ui.allocate_exact_size(vec2(area.width(), 46.0 + 66.0 * rows as f32), Sense::hover());
            heading(ui, pos2(x + 4.0, r.min.y + 24.0), title, a.ink());
            let mut hit = None;
            for (i, (g, n, _)) in v.iter().enumerate() {
                let q = Rect::from_min_size(pos2(x + (cw + 10.0) * (i % cols) as f32, r.min.y + 44.0 + 66.0 * (i / cols) as f32), vec2(cw, 56.0));
                let t = touch(ui, q, ("tool", *n), n);
                ui.painter().rect_filled(q.expand(1.0 * t.hover - 2.0 * t.press), 18.0, a.veil(0.12 + 0.08 * t.hover.clamp(0.0, 1.0)));
                icon(ui.painter(), pos2(q.min.x + 27.0, q.center().y), g, 21.0, a.ink(), false);
                line(ui.painter(), pos2(q.min.x + 50.0, q.center().y), Align2::LEFT_CENTER, n, 14.5, 600, a.ink(), cw - 62.0);
                if t.r.clicked() {
                    hit = Some(i);
                }
            }
            hit
        };
        let quick = [
            (ic::PLAY_CIRCLE, "Run something", ""),
            (ic::ARROWS_CLOCKWISE, "Restart Explorer", ""),
            (ic::HOURGLASS_HIGH, "End what hangs", ""),
            (ic::MONITOR, "Restart graphics", ""),
            (ic::DROP_HALF_BOTTOM, "Free some memory", ""),
            (ic::LIST_CHECKS, "Windows Task Manager", ""),
        ];
        match part(a, ui, "Quick fixes", &quick) {
            Some(0) => a.sheet = crate::app::Sheet::Run,
            Some(1) => {
                a.sheet = crate::app::Sheet::Ask { title: "Restart Explorer?".into(), body: "The taskbar and open folders disappear for a moment.".into(), go: "Restart", act: Act::Explorer };
            }
            Some(2) if hung.is_empty() => a.say("Everything is answering"),
            Some(2) => hung.into_iter().for_each(|k| a.perform(&ctx, Act::End(Sel::Group(k)))),
            Some(3) => {
                a.say("Graphics restarted");
                if !crate::testing() {
                    crate::system::restart_graphics();
                }
            }
            Some(4) => a.free_memory(&ctx),
            Some(5) if !crate::testing() => a.spawn(&ctx, || crate::app::News::Did("Task Manager opened".into(), crate::system::task_manager())),
            _ => {}
        }
        let windows = [
            (ic::CPU, "Device Manager", "devmgmt.msc"),
            (ic::HARD_DRIVES, "Disk Management", "diskmgmt.msc"),
            (ic::NOTEBOOK, "Event Viewer", "eventvwr.msc"),
            (ic::CALENDAR_CHECK, "Task Scheduler", "taskschd.msc"),
            (ic::CHART_LINE_UP, "Resource Monitor", "resmon.exe"),
            (ic::HEARTBEAT, "Reliability history", "perfmon.exe /rel"),
            (ic::INFO, "System information", "msinfo32.exe"),
            (ic::PACKAGE, "Installed apps", "ms-settings:appsfeatures"),
            (ic::TREE_STRUCTURE, "Registry Editor", "regedit.exe"),
        ];
        if let Some(i) = part(a, ui, "More of Windows", &windows) && !crate::testing() {
            let l = windows[i].2;
            a.spawn(&ctx, move || crate::app::News::Did("Opened".into(), act::run(l, false)));
        }
        ui.add_space(70.0);
    });
    a.scroll = out.state.unclamped_offset().y;
}
/// Stow if it is there: it knows how to be asked for a file. Else the plain dialog of Windows.
fn pick_file() -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        d.Show(None).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(Into::into)
    }
}

// ------------------------------------------------------------ services

fn services(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let d = enter_page(a, ui);
    let find = a.find.trim().to_lowercase();
    let mut v: Vec<Service> = a.services.iter().filter(|s| has(&find, &s.title) || has(&find, &s.name) || has(&find, &s.about) || s.pid > 0 && s.pid.to_string() == find).cloned().collect();
    let (by, up) = *a.sort.entry(Page::Services).or_insert((0, true));
    v.sort_by(|x, y| {
        let o = match by {
            1 => y.running.cmp(&x.running).then(x.title.to_lowercase().cmp(&y.title.to_lowercase())),
            2 => x.start.cmp(&y.start).then(x.title.to_lowercase().cmp(&y.title.to_lowercase())),
            3 => x.pid.cmp(&y.pid),
            _ => x.title.to_lowercase().cmp(&y.title.to_lowercase()),
        };
        if up { o } else { o.reverse() }
    });
    let cols = [Col("Name", 0.0, false), Col("State", 104.0, false), Col("Starts", 134.0, false), Col("Number", 84.0, true)];
    let n = v.len();
    list(a, ui, area, TOP + d, &cols, n, 54.0, None, |a, ui, i, r, c| {
        let s = &v[i];
        let ink = a.ink();
        let on = a.service.as_deref() == Some(&s.name);
        let t = touch(ui, r, ("service", &s.name), &s.title);
        ground(a, ui, r, t.hover, on);
        ui.painter().circle_filled(pos2(r.min.x + 20.0, r.center().y), 4.5, if s.running { Color32::from_rgb(92, 184, 120) } else { fade(ink, 0.22) });
        let dy = if s.about.is_empty() { 0.0 } else { 9.0 };
        line(ui.painter(), pos2(r.min.x + 38.0, r.center().y - dy), Align2::LEFT_CENTER, &s.title, 14.0, 600, ink, c[0].width() - 48.0);
        line(ui.painter(), pos2(r.min.x + 38.0, r.center().y + 10.0), Align2::LEFT_CENTER, &s.about, 12.5, 500, fade(ink, 0.6), c[0].width() - 48.0);
        let how = match s.start {
            2 if s.late => "With Windows, late",
            2 => "With Windows",
            3 => "When needed",
            4 => "Off",
            _ => "\u{2013}",
        };
        words(a, ui, c[1], if s.busy { "Changing" } else if s.running { "Running" } else { "Stopped" }, !s.running);
        if let Some(q) = c.get(2) {
            words(a, ui, *q, how, true);
        }
        if let Some(q) = c.get(3) {
            amount(a, ui, *q, &if s.pid > 0 { s.pid.to_string() } else { "\u{2013}".into() }, 0.0, 500);
        }
        if t.r.clicked() {
            a.service = Some(s.name.clone());
        }
        if t.r.secondary_clicked() {
            a.service = Some(s.name.clone());
            let n = || s.name.clone();
            let mut m = vec![];
            if s.running {
                if s.stoppable {
                    m.push(item(ic::STOP, "Stop", "", Act::Service(n(), "stop")));
                    m.push(item(ic::ARROW_CLOCKWISE, "Start again", "", Act::Service(n(), "restart")));
                }
            } else if s.start != 4 {
                m.push(item(ic::PLAY, "Start", "", Act::Service(n(), "start")));
            }
            m.push(crate::chrome::rule());
            for (l, w, k) in [("With Windows", "auto", 2), ("When needed", "manual", 3), ("Off", "off", 4)] {
                m.push(crate::app::Item { on: s.start == k, ..item("", l, "", Act::Service(n(), w)) });
            }
            m.push(crate::chrome::rule());
            if let Some(p) = a.snap.procs.iter().find(|p| p.pid == s.pid && s.pid > 0) {
                m.push(item(ic::LIST_BULLETS, "Show in Details", "", Act::Details(p.key())));
            }
            m.push(item(ic::GLOBE, "Look it up", "", Act::Search(format!("Windows service {} {}", s.title, s.name))));
            m.push(item(ic::COPY, "Copy name", "", Act::Copy(n())));
            a.menu = Some(crate::app::Menu { at: t.r.interact_pointer_pos().unwrap_or(r.center()), items: m, born: ctx.time() });
        }
    });
}

// ------------------------------------------------------------ connections

fn connections(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let d = enter_page(a, ui);
    let find = a.find.trim().trim_start_matches(':').to_lowercase();
    let s = a.snap.clone();
    let by_pid: HashMap<u32, &Proc> = s.procs.iter().map(|p| (p.pid, p)).collect();
    let name = |l: &Link| by_pid.get(&l.pid).map_or("Windows".to_string(), |p| if p.services.len() == 1 { p.services[0].to_string() } else { p.title().to_string() });
    let mode = ctx.data(|d| d.get_temp::<usize>(Id::unique("linkmode"))).unwrap_or(0);
    if let Some(i) = chips(a, ui, pos2(area.min.x + 20.0, TOP + 22.0 + d), "linkmode", &["Connected", "Listening", "Everything"], mode) {
        ctx.data_mut(|d| d.insert_temp(Id::unique("linkmode"), i));
    }
    let num = find.parse::<u16>().ok();
    let mut v: Vec<(String, Link)> = a
        .links
        .iter()
        .filter(|l| match mode {
            0 => l.state != "Listening" && l.state != "Open" && l.pid != 0,
            1 => l.state == "Listening" || l.state == "Open",
            _ => true,
        })
        .map(|l| (name(l), l.clone()))
        .filter(|(n, l)| has(&find, n) || l.far.contains(&find) || num.is_some_and(|p| l.port == p || l.far_port == p))
        .collect();
    let (by, up) = *a.sort.entry(Page::Connections).or_insert((0, true));
    v.sort_by(|(nx, x), (ny, y)| {
        let o = match by {
            1 => x.port.cmp(&y.port),
            2 => x.far.cmp(&y.far),
            3 => x.state.cmp(y.state),
            _ => nx.to_lowercase().cmp(&ny.to_lowercase()),
        };
        let o = if up { o } else { o.reverse() };
        o.then(x.port.cmp(&y.port)).then(x.far_port.cmp(&y.far_port)).then(x.local.cmp(&y.local))
    });
    let cols = [Col("Name", 0.0, false), Col("Port", 116.0, true), Col("Talking to", 250.0, false), Col("State", 116.0, false)];
    let n = v.len();
    list(a, ui, area, TOP + 46.0 + d, &cols, n, 40.0, None, |a, ui, i, r, c| {
        let (name, l) = &v[i];
        let p = by_pid.get(&l.pid);
        let ink = a.ink();
        let t = touch(ui, r, ("link", i), name);
        ground(a, ui, r, t.hover, false);
        a.icons.paint(ui.painter(), pos2(r.min.x + 26.0, r.center().y), 22.0, &p.map(|p| p.path.clone()).unwrap_or("".into()), ink);
        line(ui.painter(), pos2(r.min.x + 46.0, r.center().y), Align2::LEFT_CENTER, name, 14.0, 600, ink, c[0].width() - 56.0);
        text(ui.painter(), pos2(c[1].max.x - 12.0, r.center().y), Align2::RIGHT_CENTER, &format!("{}  {}", if l.tcp { "TCP" } else { "UDP" }, l.port), 13.5, 600, ink);
        if let Some(q) = c.get(2) {
            let to = if !l.far.is_empty() { format!("{}  :{}", l.far, l.far_port) } else if l.local == "0.0.0.0" || l.local == "::" { "Anyone on the network".into() } else if l.local.starts_with("127.") || l.local == "::1" { "This PC only".into() } else { l.local.clone() };
            words(a, ui, *q, &to, l.far.is_empty());
        }
        if let Some(q) = c.get(3) {
            words(a, ui, *q, l.state, l.state != "Connected");
        }
        if t.r.secondary_clicked() || t.r.clicked() {
            let Some(p) = p else { return };
            let sel = Sel::Proc(p.key());
            if t.r.clicked() {
                a.sel = Some(sel);
            } else {
                let mut m = vec![item(ic::PROHIBIT, "End", "", Act::End(sel)), item(ic::LIST_BULLETS, "Show in Details", "", Act::Details(p.key()))];
                if !l.far.is_empty() {
                    m.push(item(ic::GLOBE, "Look up the address", "", Act::Search(format!("ip {}", l.far))));
                    m.push(item(ic::COPY, "Copy address", "", Act::Copy(format!("{}:{}", l.far, l.far_port))));
                } else {
                    m.push(item(ic::ARROW_SQUARE_OUT, "Open in the browser", "", Act::Web(format!("http://localhost:{}", l.port))));
                }
                a.menu = Some(crate::app::Menu { at: t.r.interact_pointer_pos().unwrap_or(r.center()), items: m, born: ctx.time() });
            }
        }
    });
}

// ------------------------------------------------------------ people

fn users(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let d = enter_page(a, ui);
    let s = a.snap.clone();
    let ink = a.ink();
    let w = (area.width() - 44.0).min(900.0);
    let x = area.min.x + (area.width() - w) / 2.0;
    let mut y = TOP + 12.0 + d;
    for p in a.people.clone() {
        let mine: Vec<&Proc> = s.procs.iter().filter(|q| q.session == p.session).collect();
        let q = Rect::from_min_size(pos2(x, y), vec2(w, 132.0));
        ui.painter().rect_filled(q, 24.0, a.veil(0.14));
        ui.painter().circle_filled(pos2(q.min.x + 50.0, q.min.y + 46.0), 26.0, a.theme().accent);
        let letter: String = p.name.chars().next().unwrap_or('?').to_uppercase().collect();
        text(ui.painter(), pos2(q.min.x + 50.0, q.min.y + 46.0), Align2::CENTER_CENTER, &letter, 24.0, 700, on_accent(a));
        line(ui.painter(), pos2(q.min.x + 92.0, q.min.y + 36.0), Align2::LEFT_CENTER, &p.name, 19.0, 700, ink, w - 380.0);
        text(ui.painter(), pos2(q.min.x + 92.0, q.min.y + 58.0), Align2::LEFT_CENTER, p.state, 13.0, 500, fade(ink, 0.65));
        for (i, (l, off)) in [("Sign out", true), ("Disconnect", false)].into_iter().enumerate() {
            let b = Rect::from_min_size(pos2(q.max.x - 124.0 - 122.0 * i as f32, q.min.y + 28.0), vec2(114.0, 36.0));
            if chip(ui, b, ("person", p.session, i), l, false, a) {
                a.sheet = crate::app::Sheet::Ask { title: format!("{l}{}?", if p.me { String::new() } else { format!(" {}", p.name) }), body: if off { "Everything open is closed. Unsaved work is lost.".into() } else { "Everything stays open.".into() }, go: l, act: Act::Person(p.session, off) };
            }
        }
        let v = [
            ("Processor", know::percent(mine.iter().map(|p| p.cpu).sum())),
            ("Memory", know::bytes(mine.iter().map(|p| p.mem).sum())),
            ("Disk", know::rate(mine.iter().map(|p| p.disk()).sum())),
            ("Graphics", know::percent(mine.iter().map(|p| p.gpu).sum::<f32>().min(100.0))),
            ("Processes", mine.len().to_string()),
        ];
        for (i, (n, t)) in v.iter().enumerate() {
            let c = pos2(q.min.x + 26.0 + (w - 40.0) / 5.0 * i as f32, q.min.y + 94.0);
            text(ui.painter(), c, Align2::LEFT_CENTER, n, 12.0, 500, fade(ink, 0.6));
            text(ui.painter(), c + vec2(0.0, 19.0), Align2::LEFT_CENTER, t, 15.0, 600, ink);
        }
        y += 144.0;
    }
    let _ = ctx;
    a.scroll = 0.0;
}

// ------------------------------------------------------------ details

fn details(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let d = enter_page(a, ui);
    let find = a.find.trim().to_lowercase();
    let s = a.snap.clone();
    let mut v: Vec<usize> = (0..s.procs.len()).filter(|i| fits(&find, &s.procs[*i]) || has(&find, &s.procs[*i].path)).collect();
    let (by, up) = *a.sort.entry(Page::Details).or_insert((0, true));
    v.sort_by(|x, y| {
        let (x, y) = (&s.procs[*x], &s.procs[*y]);
        let o = match by {
            1 => x.pid.cmp(&y.pid),
            2 => x.cpu.total_cmp(&y.cpu),
            3 => x.mem.cmp(&y.mem),
            4 => state_of(x).cmp(state_of(y)),
            5 => x.own.user.to_lowercase().cmp(&y.own.user.to_lowercase()),
            6 => x.priority.cmp(&y.priority),
            7 => x.threads.cmp(&y.threads),
            8 => x.handles.cmp(&y.handles),
            9 => x.commit.cmp(&y.commit),
            10 => x.working.cmp(&y.working),
            11 => x.cpu_time.cmp(&y.cpu_time),
            _ => x.name.to_lowercase().cmp(&y.name.to_lowercase()),
        };
        if up { o } else { o.reverse() }
    });
    hold(a, ui, area, &mut v, |i| format!("{:?}", s.procs[*i].key()));
    let cols = [
        Col("File", 0.0, false),
        Col("Number", 72.0, true),
        Col("Processor", 90.0, true),
        Col("Memory", 88.0, true),
        Col("State", 112.0, false),
        Col("User", 104.0, false),
        Col("Priority", 104.0, false),
        Col("Threads", 72.0, true),
        Col("Handles", 78.0, true),
        Col("Commit", 88.0, true),
        Col("Working set", 100.0, true),
        Col("CPU time", 88.0, true),
    ];
    let jump = ctx.data_mut(|d| d.remove_temp::<bool>(Id::unique("jump"))).and_then(|_| v.iter().position(|i| a.sel == Some(Sel::Proc(s.procs[*i].key()))));
    let total = s.mem.total.max(1) as f32;
    let n = v.len();
    list(a, ui, area, TOP + d, &cols, n, 32.0, jump, |a, ui, i, r, c| {
        let p = &s.procs[v[i]];
        let ink = a.ink();
        let sel = Sel::Proc(p.key());
        let t = touch(ui, r, ("detail", p.key()), &p.name);
        ground(a, ui, r, t.hover, a.sel.as_ref() == Some(&sel));
        a.icons.paint(ui.painter(), pos2(r.min.x + 22.0, r.center().y), 17.0, &p.path, ink);
        line(ui.painter(), pos2(r.min.x + 38.0, r.center().y), Align2::LEFT_CENTER, &p.name, 13.5, 600, ink, c[0].width() - 46.0);
        let ct = p.cpu_time / 10_000_000;
        let cells = [
            (p.pid.to_string(), 0.0),
            (know::percent(p.cpu), p.cpu / 40.0),
            (know::bytes(p.mem), p.mem as f32 / total * 5.0),
            (state_of(p).into(), 0.0),
            (p.own.user.clone(), 0.0),
            (act::priority_name(p.priority).into(), 0.0),
            (p.threads.to_string(), 0.0),
            (know::commas(p.handles as u64), 0.0),
            (know::bytes(p.commit), 0.0),
            (know::bytes(p.working), 0.0),
            (format!("{}:{:02}:{:02}", ct / 3600, ct / 60 % 60, ct % 60), 0.0),
        ];
        for (k, (q, (t, x))) in c.iter().skip(1).zip(cells).enumerate() {
            if cols[k + 1].2 { amount(a, ui, *q, &t, if t.starts_with("0%") { 0.0 } else { x }, 500) } else { words(a, ui, *q, &t, true) }
        }
        if t.r.clicked() {
            a.sel = Some(sel);
        } else if t.r.secondary_clicked() {
            a.sel = Some(sel.clone());
            open_menu(a, &ctx, t.r.interact_pointer_pos().unwrap_or(r.center()), sel);
        }
    });
}
fn state_of(p: &Proc) -> &'static str {
    if p.hung {
        "Not answering"
    } else if p.paused {
        "Paused"
    } else if p.eco {
        "Efficiency"
    } else {
        "Running"
    }
}
