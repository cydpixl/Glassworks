//! The picture, and the glass that floats on it.
use crate::app::{App, PANELS, Panel, demo, stirred};
use crate::engine::{View, hold_in};
use crate::glass::{Drop, Glass, Ink, spring};
use crate::hub::{Hub, Phone};
use crate::system;
use crate::ui::*;
use eframe::egui::{self, Align2, Color32, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, ViewportCommand, pos2, vec2};
use std::time::Duration;

pub const M: f32 = 12.0;
pub const SIDE: f32 = 336.0;
const RED: Color32 = Color32::from_rgb(236, 66, 72);

pub fn show(a: &mut App, h: &mut Hub, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let full = ctx.content_rect();
    let on = h.phone.is_some() || demo();
    let show = spring(&ctx, Id::unique("ribbon"), if on && !a.settings { 0.35 } else { 1.0 }, 40.0, 12.0);
    a.room(h, ui, show);
    // the top of the window moves it
    let bar = ui.interact(Rect::from_min_max(full.min, pos2(full.max.x - WIN.x, full.min.y + 46.0)), Id::unique("bar"), Sense::click_and_drag());
    if bar.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if bar.double_clicked() {
        a.maximise(h, &ctx);
    }
    if a.settings {
        a.wants(h, 0.0, false);
        crate::settings::show(a, h, ui, full);
        head(a, h, ui, full, 1.0);
    } else if on {
        let calm = spring(&ctx, Id::unique("calm"), if a.panel.is_some() || stirred(a, &ctx) || a.pic.is_none() { 1.0 } else { 0.0 }, 160.0, 24.0).clamp(0.0, 1.0);
        let open = spring(&ctx, Id::unique("panelw"), if a.panel.is_some() { 1.0 } else { 0.0 }, 300.0, 32.0).clamp(0.0, 1.05);
        // a small window has no room beside the panel: it lies on the picture
        let narrow = full.width() < 860.0;
        let left = if narrow { 0.0 } else { open } * (M + 54.0 + SIDE + 16.0);
        let area = Rect::from_min_max(pos2(left, full.min.y), full.max);
        stage(a, h, ui, area, full);
        if calm > 0.02 {
            rail(a, h, ui, full, calm);
            let k = if narrow { calm * (1.0 - open.min(1.0)) } else { calm };
            if k > 0.02 {
                dock(a, h, ui, area, k);
            }
        }
        head(a, h, ui, full, calm);
        if open > 0.05 {
            crate::panels::show(a, h, ui, full, open.min(1.0));
        }
    } else {
        a.wants(h, 0.0, false);
        meet(a, h, ui, full);
        head(a, h, ui, full, 1.0);
        let c = pos2(M + 24.0, full.max.y - M - 24.0);
        let ink = Glass::clear(vec![Drop::orb(c, 23.0)]).paint(ui.painter(), &a.fx, "gear");
        if icon_button(ui, c, 20.0, ic::GEAR_SIX, ink, "gear", "Settings", false).r.clicked() {
            a.settings = true;
        }
    }
    notices(a, h, ui, full);
    if a.ask_leave {
        leave(a, h, ui, full);
    }
}
fn head(a: &mut App, h: &mut Hub, ui: &mut Ui, full: Rect, calm: f32) {
    let ctx = ui.ctx().clone();
    let y = full.min.y + 28.0;
    let info = h.shared.info.lock().unwrap().clone();
    // while a film is made, that stays to be seen
    let calm = if info.recording.is_some() { 1.0 } else { calm };
    if calm < 0.02 {
        return;
    }
    // who is on the line, who looks, and what is being kept: small pieces of glass in a row
    let mut pills: Vec<(u8, String, f32)> = vec![];
    if a.settings {
        pills.push((9, "Settings".into(), 0.0));
    } else if let Some(p) = &h.phone {
        let name = if p.name.is_empty() { "Connecting".to_string() } else { p.name.clone() };
        pills.push((0, name, if p.state.battery.is_some() { 58.0 } else { 0.0 }));
    }
    if let Some((_, n)) = &h.used {
        pills.push((1, n.clone(), 0.0));
    }
    if let Some(t) = info.recording {
        let s = t.elapsed().as_secs();
        pills.push((2, format!("{}:{:02}", s / 60, s % 60), 0.0));
    }
    let mut x = full.min.x + M;
    let mut drops = vec![win_drop(full)];
    let at: Vec<Rect> = pills
        .iter()
        .map(|(_, s, more)| {
            let r = Rect::from_min_size(pos2(x, y - 17.0), vec2(width(ui.painter(), s, 13.5, 600) + 46.0 + more, 34.0));
            x = r.max.x + 8.0;
            drops.push(Drop::pill(r));
            r
        })
        .collect();
    let ink = Glass::clear(drops).merge(6.0).alpha(calm).paint(ui.painter(), &a.fx, "head");
    for ((kind, s, _), r) in pills.iter().zip(at) {
        let p = ui.painter();
        let c = pos2(r.min.x + 19.0, y);
        match kind {
            0 => icon(p, c, ic::DEVICE_MOBILE_CAMERA, 17.0, ink.full(), false),
            1 => _ = p.circle_filled(c, 4.5, fade(Color32::from_rgb(70, 214, 120), calm)),
            2 => _ = p.circle_filled(c, 5.5, fade(RED, calm * (0.6 + 0.4 * (ctx.time() as f32 * 3.4).sin().abs()))),
            _ => icon(p, c, ic::ARROW_LEFT, 17.0, ink.full(), false),
        }
        text(p, pos2(r.min.x + 32.0, y), Align2::LEFT_CENTER, s, 13.5, 600, ink.full());
        if *kind == 0
            && let Some(b) = h.phone.as_ref().and_then(|p| p.state.battery)
        {
            let q = Rect::from_center_size(pos2(r.max.x - 48.0, y), vec2(20.0, 10.0));
            p.rect_stroke(q, 3.0, Stroke::new(1.2, ink.a(0.8)), StrokeKind::Inside);
            p.rect_filled(Rect::from_min_size(q.min + vec2(2.0, 2.0), vec2(16.0 * b.clamp(0.0, 1.0), 6.0)), 1.5, if b < 0.2 { fade(RED, calm) } else { ink.full() });
            text(p, pos2(r.max.x - 12.0, y), Align2::RIGHT_CENTER, &format!("{:.0}", b * 100.0), 12.5, 500, ink.dim());
        }
        if *kind == 9 && touch(ui, r, "backto", "Back").r.clicked() {
            a.settings = false;
        }
        if *kind == 0 && touch(ui, r, "phonepill", "Camera").r.clicked() {
            a.open_panel(h, Some(Panel::Camera));
        }
    }
    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if win_button(ui, full, 0, ic::MINUS, "Minimise", ink, "glint") {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    if win_button(ui, full, 1, if max { ic::COPY_SIMPLE } else { ic::SQUARE }, if max { "Restore" } else { "Maximise" }, ink, "glint") {
        a.maximise(h, &ctx);
    }
    if win_button(ui, full, 2, ic::X, "Close", ink, "glint") {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}
/// Swallows clicks and the wheel meant for what lies below.
pub fn shield(ui: &Ui, r: Rect, id: &str) -> Response {
    ui.interact(r, Id::unique(("shield", id)), Sense::click_and_drag())
}
pub fn field(ui: &mut Ui, r: Rect, id: &str, s: &mut String, hint: &str, ink: Ink, size: f32) -> Response {
    if s.is_empty() {
        line(ui.painter(), pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, hint, size, 500, ink.a(0.55), r.width());
    }
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(id));
    c.put(r, egui::TextEdit::singleline(s).id(Id::unique(id)).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).font(font(500, size)).text_color(ink.full()).desired_width(r.width()).align(Align2::LEFT_CENTER))
}

// ------------------------------------------------------------ before there is a phone

fn meet(a: &mut App, h: &mut Hub, ui: &mut Ui, full: Rect) {
    let ctx = ui.ctx().clone();
    if a.qr.as_ref().map_or("", |q| &q.0) != h.link && !h.link.is_empty() {
        a.qr = qrcodegen::QrCode::encode_text(&h.link, qrcodegen::QrCodeEcc::Medium).ok().map(|q| {
            let n = q.size();
            // whole runs instead of single squares: no hairlines between them, and fewer things to draw
            let mut v = vec![];
            for y in 0..n {
                let mut x = 0;
                while x < n {
                    let from = x;
                    while x < n && q.get_module(x, y) {
                        x += 1;
                    }
                    if x > from {
                        v.push(Rect::from_min_max(pos2(from as f32, y as f32), pos2(x as f32, y as f32 + 1.0)));
                    }
                    x += 1;
                }
            }
            (h.link.clone(), v, n as usize)
        });
    }
    let ready = a.webcam_ready || crate::testing();
    let extra = if ready { 0.0 } else { 62.0 };
    let side = (full.height() - 236.0 - extra).clamp(170.0, 330.0);
    let card = Rect::from_center_size(full.center() + vec2(0.0, 6.0 - extra / 2.0), vec2(side + 48.0, side + 118.0));
    let ink = Glass::sheet(vec![Drop::new(card, 38.0)]).paint(ui.painter(), &a.fx, "meet");
    let paper = Rect::from_min_size(card.min + vec2(24.0, 24.0), Vec2::splat(side));
    let p = ui.painter();
    p.rect_filled(paper, 22.0, Color32::WHITE);
    if let Some((_, v, n)) = &a.qr {
        // whole pixels, or a phone has to guess
        let ppp = ctx.pixels_per_point();
        let one = ((side - 32.0) * ppp / *n as f32).floor().max(1.0) / ppp;
        let at = paper.center() - Vec2::splat(one * *n as f32 / 2.0);
        let at = pos2((at.x * ppp).round() / ppp, (at.y * ppp).round() / ppp);
        let mut m = egui::Mesh::default();
        for r in v {
            m.add_colored_rect(Rect::from_min_max(at + r.min.to_vec2() * one, at + r.max.to_vec2() * one), Color32::from_rgb(10, 10, 14));
        }
        p.add(m);
    }
    text(p, pos2(card.center().x, paper.max.y + 30.0), Align2::CENTER_CENTER, "Scan with your phone", 19.0, 700, ink.full());
    let c = Rect::from_center_size(pos2(card.center().x, paper.max.y + 65.0), vec2(118.0, 32.0));
    let t = touch(ui, c, "copylink", "Copy link");
    ui.painter().rect_filled(c.expand(1.5 * t.hover - 2.0 * t.press), 17.0, ink.a(0.10 + 0.10 * t.hover.clamp(0.0, 1.0)));
    icon(ui.painter(), pos2(c.min.x + 21.0, c.center().y), ic::LINK_SIMPLE, 15.0, ink.full(), false);
    text(ui.painter(), pos2(c.min.x + 35.0, c.center().y), Align2::LEFT_CENTER, "Copy link", 13.0, 600, ink.full());
    if t.r.clicked() {
        if !crate::testing() {
            ctx.copy_text(h.link.clone());
        }
        h.tell("Copied", false);
    }
    if !ready {
        let b = Rect::from_center_size(pos2(full.center().x, card.max.y + 44.0), vec2(250.0, 46.0));
        if solid(ui, b, "getready", ic::WEBCAM, if a.installing { "One moment" } else { "Add the webcam to Windows" }, a.on_accent(), a.theme.accent) && !a.installing {
            a.install(h, &ctx);
        }
    }
}

// ------------------------------------------------------------ the picture

fn stage(a: &mut App, h: &mut Hub, ui: &mut Ui, area: Rect, full: Rect) {
    let ctx = ui.ctx().clone();
    let tiles = a.panel == Some(Panel::Looks);
    let Some((tex, size)) = a.pic.as_ref().map(|(t, s)| (t.id(), vec2(s[0] as f32, s[1] as f32))) else {
        a.wants(h, area.size().max_elem() * ctx.pixels_per_point(), tiles);
        let c = area.center();
        let k = (ctx.time() as f32 * 1.6).sin() * 0.5 + 0.5;
        icon(ui.painter(), c - vec2(0.0, 20.0), ic::APERTURE, 58.0, fade(a.ink(), 0.35 + 0.5 * k), false);
        let away = h.phone.as_ref().is_some_and(|p| p.state.away);
        text(ui.painter(), c + vec2(0.0, 40.0), Align2::CENTER_CENTER, if away { "Open Glint on your phone" } else { "Connecting" }, 17.0, 600, fade(a.ink(), 0.85));
        ctx.request_repaint_after(Duration::from_millis(33));
        return;
    };
    let fit = |r: Rect| {
        let k = (r.width() / size.x).min(r.height() / size.y);
        Rect::from_center_size(r.center(), size * k)
    };
    let mut r = fit(area);
    if a.panel.is_some() && area.min.x > 1.0 {
        r = fit(area.shrink(M));
    }
    let whole = (r.width() - full.width()).abs() < 1.5 || (r.height() - full.height()).abs() < 1.5;
    a.wants(h, r.size().max_elem() * ctx.pixels_per_point(), tiles);
    let round = if whole { 0.0 } else { 20.0 };
    let p = ui.painter();
    if !whole {
        shadow(p, r, round, 0.6);
    }
    p.add(egui::epaint::RectShape::filled(r, round, Color32::WHITE).with_texture(tex, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
    let dim = spring(&ctx, Id::unique("hidden"), if h.hide { 1.0 } else { 0.0 }, 300.0, 30.0).clamp(0.0, 1.0);
    if dim > 0.01 {
        p.rect_filled(r, round, Color32::from_black_alpha((215.0 * dim) as u8));
        icon(p, r.center(), ic::EYE_SLASH, 54.0, Color32::from_white_alpha((220.0 * dim) as u8), false);
    }
    let away = h.phone.as_ref().is_some_and(|p| p.state.away);
    if h.hold || away {
        let c = pos2(r.center().x, (r.min.y + 32.0).max(74.0));
        let s = if away { "Open Glint on your phone" } else { "Frozen" };
        let q = Rect::from_center_size(c, vec2(width(p, s, 14.0, 600) + 62.0, 36.0));
        let ink = Glass::sheet(vec![Drop::pill(q)]).paint(p, &a.fx, "held");
        icon(p, pos2(q.min.x + 22.0, c.y), if away { ic::DEVICE_MOBILE } else { ic::SNOWFLAKE }, 17.0, ink.full(), false);
        text(p, pos2(q.min.x + 38.0, c.y), Align2::LEFT_CENTER, s, 14.0, 600, ink.full());
    }
    if let Some(t) = h.count {
        let left = 3.0 - t.elapsed().as_secs_f32();
        if left > 0.0 {
            let k = left.fract();
            text(p, r.center(), Align2::CENTER_CENTER, &format!("{}", left.ceil() as i32), 150.0, 700, Color32::from_white_alpha((230.0 * k.sqrt()) as u8));
        }
        ctx.request_repaint();
    }
    // the shutter closes for a moment
    let flash = h.notice.as_ref().filter(|n| n.file.as_ref().is_some_and(|f| f.extension().is_some_and(|e| e == "jpg"))).map_or(1.0, |n| n.at.elapsed().as_secs_f32() / 0.3);
    if flash < 1.0 {
        p.rect_filled(r, round, Color32::from_white_alpha((170.0 * (1.0 - flash)) as u8));
        ctx.request_repaint();
    }
    reach(h, ui, r, size);
}
/// Moving the picture by hand: drag it, or the picture on it; the wheel comes closer; twice for all of it.
fn reach(h: &mut Hub, ui: &Ui, r: Rect, size: Vec2) {
    let ctx = ui.ctx();
    let t = ui.interact(Rect::from_min_max(pos2(r.min.x, r.min.y.max(46.0)), r.max), Id::unique("stage"), Sense::click_and_drag());
    let i = h.shared.info.lock().unwrap().clone();
    let (src, out) = if i.src.0 > 0 && i.out.0 > 0 { ((i.src.0 as f32, i.src.1 as f32), (i.out.0 as f32, i.out.1 as f32)) } else { ((size.x, size.y), (size.x, size.y)) };
    let id = Id::unique("grab");
    let v = &mut h.cfg.view;
    if t.drag_started()
        && let Some(m) = ctx.input(|i| i.pointer.press_origin())
    {
        let at = (m - r.min) / r.size();
        let w = v.over_size;
        let x = v.over_x * (1.0 - w);
        let onit = !v.over.is_empty() && v.over_alpha > 0.0 && at.x > x - 0.02 && at.x < x + w + 0.02 && (at.y - v.over_y).abs() < 0.3;
        ctx.data_mut(|d| d.insert_temp(id, onit));
    }
    if t.dragged() {
        let d = t.drag_delta() / r.size();
        if ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
            v.over_x = (v.over_x + d.x / (1.0 - v.over_size).max(0.05)).clamp(0.0, 1.0);
            v.over_y = (v.over_y + d.y / 0.8).clamp(0.0, 1.0);
        } else if !v.follow {
            pan(v, src, out, d);
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let wheel = ctx.input(|i| i.smooth_scroll_delta().y);
    if t.hovered() && wheel != 0.0 && !v.follow {
        let was = v.zoom;
        v.zoom = (v.zoom * (wheel * 0.0022).exp()).clamp(1.0, 8.0);
        // towards the pointer
        let d = ctx.pointer_latest_pos().filter(|_| v.zoom > was).map_or(Vec2::ZERO, |m| (m - r.center()) / r.size() * (1.0 - v.zoom / was));
        pan(v, src, out, d);
    }
    if t.double_clicked() {
        (v.zoom, v.x, v.y, v.follow) = (1.0, 0.0, 0.0, false);
    }
}
/// Shifts the view by a part of the webcam's picture, whichever way round the phone's is.
pub fn pan(v: &mut View, src: (f32, f32), out: (f32, f32), d: Vec2) {
    let (_, k) = hold_in(v, src, out);
    let (dx, dy) = (d.x * out.0 / k * if v.mirror { -1.0 } else { 1.0 }, d.y * out.1 / k * if v.upside { -1.0 } else { 1.0 });
    let (s, c) = crate::engine::angle(v).sin_cos();
    v.x -= (c * dx + s * dy) / src.0;
    v.y -= (-s * dx + c * dy) / src.1;
    [v.x, v.y] = hold_in(v, src, out).0;
}

// ------------------------------------------------------------ glass on it

fn rail(a: &mut App, h: &mut Hub, ui: &mut Ui, full: Rect, calm: f32) {
    let step = 44.0f32.min((full.height() - 130.0) / 6.0);
    let r = Rect::from_center_size(pos2(M + 27.0, full.center().y + 10.0), vec2(54.0, step * 6.0 + 22.0));
    shield(ui, r, "rail");
    let ink = Glass::clear(vec![Drop::new(r, 27.0)]).alpha(calm).paint(ui.painter(), &a.fx, "rail");
    let mut y = r.min.y + 11.0 + step / 2.0;
    for (p, name, glyph) in PANELS {
        let t = icon_button(ui, pos2(r.center().x, y), 20.0, glyph, ink, name, "", a.panel == Some(p));
        if a.panel.is_none() {
            beside(ui, &t, name, r.max.x);
        }
        if t.r.clicked() {
            let p = (a.panel != Some(p)).then_some(p);
            a.open_panel(h, p);
        }
        y += step;
    }
    let t = icon_button(ui, pos2(r.center().x, y), 20.0, ic::GEAR_SIX, ink, "gear", "", false);
    if a.panel.is_none() {
        beside(ui, &t, "Settings", r.max.x);
    }
    if t.r.clicked() {
        a.settings = true;
    }
}
/// A name tag to the right, where it covers no other button.
fn beside(ui: &Ui, t: &Touch, name: &str, x: f32) {
    let k = t.hover.clamp(0.0, 1.0);
    if k > 0.01 && t.r.hovered() {
        let p = ui.painter();
        let q = Rect::from_min_size(pos2(x + 4.0 + 4.0 * k, t.r.rect.center().y - 14.0), vec2(width(p, name, 13.0, 600) + 24.0, 28.0));
        p.rect_filled(q, 14.0, Color32::from_rgba_unmultiplied(18, 16, 26, (225.0 * k) as u8));
        text(p, q.center(), Align2::CENTER_CENTER, name, 13.0, 600, Color32::from_white_alpha((255.0 * k) as u8));
    }
}
/// The few letters, or the icon, that stand for a camera.
fn mark(h: &Hub, p: &Phone, c: &crate::hub::Cam) -> (String, bool) {
    if let Some(n) = h.own_name(c) {
        return (n.chars().take(10).collect(), false);
    }
    let twin = p.cams.iter().filter(|o| o.kind == c.kind).position(|o| o.id == c.id).unwrap_or(0);
    match c.kind.as_str() {
        "ultra" => ("0.5×".into(), false),
        "main" if twin == 0 => ("1×".into(), false),
        "tele" => ("Tele".into(), false),
        "front" if twin == 0 => (ic::USER.into(), true),
        "auto" => (ic::APERTURE.into(), true),
        _ => ((p.cams.iter().position(|o| o.id == c.id).unwrap_or(0) + 1).to_string(), false),
    }
}
fn dock(a: &mut App, h: &mut Hub, ui: &mut Ui, area: Rect, calm: f32) {
    let ctx = ui.ctx().clone();
    let phone = h.phone.clone().unwrap_or_default();
    let mut cams: Vec<_> = phone.cams.iter().filter(|c| c.kind != "auto").cloned().collect();
    if cams.is_empty() {
        cams = phone.cams.clone();
    }
    let marks: Vec<(String, bool)> = cams.iter().map(|c| mark(h, &phone, c)).collect();
    let ws: Vec<f32> = marks.iter().map(|(s, i)| if *i { 40.0 } else { (width(ui.painter(), s, 13.5, 700) + 20.0).max(40.0) }).collect();
    let lens = if cams.len() > 1 { ws.iter().sum::<f32>() + 14.0 } else { 0.0 };
    let mut tools: Vec<(&str, &str, &str, bool)> = vec![];
    if phone.state.light {
        tools.push(("torch", ic::FLASHLIGHT, "Light", phone.state.torch));
    }
    tools.extend([("mirror", ic::FLIP_HORIZONTAL, "Mirror", h.cfg.view.mirror), ("hold", ic::SNOWFLAKE, "Freeze", h.hold), ("hide", ic::EYE_SLASH, "Hide", h.hide)]);
    if lens + tools.len() as f32 * 38.0 + 180.0 > area.width() {
        tools.retain(|t| !matches!(t.0, "mirror" | "hold"));
    }
    let tw = tools.len() as f32 * 38.0 + 14.0;
    let (gap, orb) = (14.0, 62.0);
    let all = lens + if lens > 0.0 { gap } else { 0.0 } + orb + 10.0 + 46.0 + gap + tw;
    let y = area.max.y - 52.0;
    let from = area.center().x - all / 2.0;
    let mut x = from;
    let mut drops = vec![];
    let lr = Rect::from_min_size(pos2(x, y - 22.0), vec2(lens, 44.0));
    if lens > 0.0 {
        drops.push(Drop::pill(lr));
        x += lens + gap;
    }
    let shot = pos2(x + orb / 2.0, y);
    x += orb + 10.0;
    let reel = pos2(x + 23.0, y);
    x += 46.0 + gap;
    let tr = Rect::from_min_size(pos2(x, y - 22.0), vec2(tw, 44.0));
    drops.extend([Drop::orb(shot, orb / 2.0).lift(0.4), Drop::orb(reel, 23.0), Drop::pill(tr)]);
    shield(ui, Rect::from_min_max(pos2(from, y - 32.0), pos2(x + tw, y + 32.0)), "dock");
    let ink = Glass::clear(drops).merge(8.0).alpha(calm).paint(ui.painter(), &a.fx, "dock");

    if lens > 0.0 {
        let on = cams.iter().position(|c| c.id == phone.state.cam);
        let mut cx = lr.min.x + 7.0;
        let mut spots = vec![];
        for w in &ws {
            spots.push(Rect::from_min_size(pos2(cx, y - 17.0), vec2(*w, 34.0)));
            cx += w;
        }
        // what sits on the lens in use, and slides to the next one
        if let Some(r) = on.map(|i| spots[i]) {
            let k = spring(&ctx, Id::unique("lensx"), r.center().x - lr.min.x, 420.0, 28.0) + lr.min.x;
            let w = spring(&ctx, Id::unique("lensw"), r.width(), 420.0, 30.0);
            ui.painter().rect_filled(Rect::from_center_size(pos2(k, y), vec2(w, 34.0)), 17.0, ink.a(0.92));
        }
        for (i, c) in cams.iter().enumerate() {
            let t = touch(ui, spots[i], ("lens", i), &h.cam_name(c));
            let col = if on == Some(i) { Ink(1.0 - ink.0, ink.1).full() } else { ink.full() };
            let (s, glyph) = &marks[i];
            if *glyph {
                icon(ui.painter(), spots[i].center(), s, 18.0 + 1.5 * t.hover, col, on == Some(i));
            } else {
                text(ui.painter(), spots[i].center(), Align2::CENTER_CENTER, s, 13.5, 700, col);
            }
            tooltip(ui, &t.r, &h.cam_name(c));
            if t.r.clicked() {
                h.use_cam(&c.id);
            }
        }
    }
    let t = touch(ui, Rect::from_center_size(shot, Vec2::splat(orb)), "photo", "Photo");
    ui.painter().circle_filled(shot, 22.0 + 1.5 * t.hover - 3.0 * t.press, ink.a(0.95));
    ui.painter().circle_stroke(shot, 26.5, Stroke::new(1.8, ink.a(0.9)));
    tooltip(ui, &t.r, "Photo");
    if t.r.clicked() {
        h.photo();
    }
    let rec = h.shared.info.lock().unwrap().recording.is_some();
    let t = touch(ui, Rect::from_center_size(reel, Vec2::splat(46.0)), "record", "Record");
    let k = spring(&ctx, Id::unique("reck"), if rec { 1.0 } else { 0.0 }, 500.0, 28.0).clamp(0.0, 1.0);
    let half = 9.5 - 2.5 * k + t.hover;
    ui.painter().rect_filled(Rect::from_center_size(reel, Vec2::splat(half * 2.0)), half * (1.0 - 0.65 * k), fade(RED, calm));
    tooltip(ui, &t.r, if rec { "Stop" } else { "Record" });
    if t.r.clicked() {
        h.record();
    }
    for (i, (id, glyph, tip, lit)) in tools.into_iter().enumerate() {
        if icon_button(ui, pos2(tr.min.x + 26.0 + 38.0 * i as f32, y), 19.0, glyph, ink, id, tip, lit).r.clicked() {
            match id {
                "torch" => h.set("torch", !lit),
                "mirror" => h.cfg.view.mirror = !lit,
                "hold" => h.set_hold(!lit),
                _ => h.set_hide(!lit),
            }
        }
    }
}

// ------------------------------------------------------------ notices

fn notices(a: &mut App, h: &mut Hub, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let Some(n) = &h.notice else { return };
    let (t, bad, file, age) = (n.text.clone(), n.bad, n.file.clone(), n.at.elapsed().as_secs_f32());
    let life = if bad { 7.0 } else if file.is_some() { 4.5 } else { 2.6 };
    if age > life {
        h.notice = None;
        return;
    }
    let k = (age / 0.18).min((life - age) / 0.3).clamp(0.0, 1.0);
    ctx.request_repaint_after(Duration::from_millis(if k < 1.0 { 16 } else { 100 }));
    let more = if file.is_some() { 74.0 } else { 0.0 };
    let tw = width(ui.painter(), &t, 14.0, 500).min(area.width() - 160.0 - more);
    let r = Rect::from_center_size(pos2(area.center().x, 76.0 - 14.0 * (1.0 - k)), vec2(tw + 44.0 + more + if bad { 26.0 } else { 0.0 }, 42.0));
    let ink = Glass::sheet(vec![Drop::pill(r)]).alpha(k).paint(ui.painter(), &a.fx, "notice");
    let mut x = r.min.x + 22.0;
    if bad {
        icon(ui.painter(), pos2(x + 6.0, r.center().y), ic::WARNING_CIRCLE, 18.0, ink.full(), true);
        x += 26.0;
    }
    line(ui.painter(), pos2(x, r.center().y), Align2::LEFT_CENTER, &t, 14.0, 500, ink.full(), tw + 2.0);
    if let Some(f) = file {
        let b = Rect::from_min_size(pos2(r.max.x - 78.0, r.min.y + 6.0), vec2(70.0, 30.0));
        let hit = touch(ui, b, "showfile", "Show");
        ui.painter().rect_filled(b, 15.0, ink.a(0.14 + 0.1 * hit.hover.clamp(0.0, 1.0)));
        text(ui.painter(), b.center(), Align2::CENTER_CENTER, "Show", 13.0, 600, ink.full());
        if hit.r.clicked() && !crate::testing() {
            system::reveal(&f);
        }
    }
}
fn leave(a: &mut App, h: &mut Hub, ui: &mut Ui, full: Rect) {
    let ctx = ui.ctx().clone();
    ui.painter().rect_filled(full, 0.0, Color32::from_rgba_unmultiplied(8, 4, 14, 130));
    if shield(ui, full, "leave").clicked() {
        a.ask_leave = false;
    }
    let r = Rect::from_center_size(full.center(), vec2(330.0, 150.0));
    let ink = Glass::sheet(vec![Drop::new(r, 32.0)]).paint(ui.painter(), &a.fx, "leave");
    text(ui.painter(), pos2(r.center().x, r.min.y + 46.0), Align2::CENTER_CENTER, "Quit Glint?", 21.0, 700, ink.full());
    let b = |i: f32| Rect::from_min_size(pos2(r.min.x + 24.0 + 145.0 * i, r.max.y - 64.0), vec2(137.0, 42.0));
    if solid(ui, b(0.0), "stay", "", "Stay", ink.full(), ink.a(0.13)) {
        a.ask_leave = false;
    }
    if solid(ui, b(1.0), "quit", "", "Quit", a.on_accent(), a.theme.accent) {
        a.leaving = true;
        h.save();
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dragging_follows_the_hand() {
        let (src, out) = ((1920.0, 1080.0), (1920.0, 1080.0));
        for (turn, mirror) in [(0, false), (0, true), (2, false)] {
            let mut v = View { zoom: 2.0, turn, mirror, ..Default::default() };
            pan(&mut v, src, out, vec2(0.1, 0.0));
            // to the right on the screen shows what was further left there
            let want = if mirror || turn == 2 { 0.05 } else { -0.05 };
            assert!((v.x - want).abs() < 1e-4 && v.y.abs() < 1e-4, "{turn} {mirror} {} {}", v.x, v.y);
        }
        let mut v = View::default();
        pan(&mut v, src, out, vec2(0.4, 0.4));
        assert_eq!((v.x.abs(), v.y.abs()), (0.0, 0.0));
    }
}
