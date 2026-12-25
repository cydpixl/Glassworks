//! What opens beside the picture: looks, frame, background, camera and scenes.
use crate::app::{App, PANELS, Panel, Picked, on};
use crate::engine::{LOOKS, TILE, View, WALLS, wall};
use crate::glass::{Drop, Glass, Ink, spring};
use crate::hub::Hub;
use crate::settings::Set;
use crate::system;
use crate::ui::*;
use crate::view::{M, SIDE, field, shield};
use eframe::egui::{self, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

const ALL: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };

pub fn show(a: &mut App, h: &mut Hub, ui: &mut Ui, full: Rect, open: f32) {
    let ctx = ui.ctx().clone();
    let last = Id::unique("lastpanel");
    // on its way out it still shows what it was
    let which = a.panel.or_else(|| ctx.data(|d| d.get_temp(last))).unwrap_or(Panel::Looks);
    ctx.data_mut(|d| d.insert_temp(last, which));
    let r = Rect::from_min_size(pos2(M + 64.0 - (1.0 - open) * 60.0, 60.0), vec2(SIDE, full.height() - 60.0 - M));
    shield(ui, r, "panel");
    let ink = Glass::sheet(vec![Drop::new(r, 30.0)]).alpha(open).paint(ui.painter(), &a.fx, "panel");
    let title = PANELS.iter().find(|p| p.0 == which).map_or("", |p| p.1);
    text(ui.painter(), pos2(r.min.x + 22.0, r.min.y + 30.0), Align2::LEFT_CENTER, title, 20.0, 700, ink.full());
    if icon_button(ui, pos2(r.max.x - 28.0, r.min.y + 30.0), 17.0, ic::X, ink, "shutpanel", "Close", false).r.clicked() {
        return a.open_panel(h, None);
    }
    let inner = Rect::from_min_max(pos2(r.min.x, r.min.y + 54.0), pos2(r.max.x, r.max.y - 10.0));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(("panel", title)));
    c.set_clip_rect(inner);
    let tall = Id::unique(("tall", title));
    egui::ScrollArea::vertical().id_salt(title).auto_shrink([false, false]).show(&mut c, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let was: f32 = ctx.data(|d| d.get_temp(tall)).unwrap_or(900.0);
        let (q, _) = ui.allocate_exact_size(vec2(SIDE, was), Sense::hover());
        let mut s = Set { r: q.shrink2(vec2(18.0, 0.0)), y: q.min.y, ink, accent: a.theme.accent, knobs: vec![], small: true };
        match which {
            Panel::Looks => looks(a, h, ui, &mut s),
            Panel::Frame => frame(h, ui, &mut s),
            Panel::Back => back(a, h, ui, &mut s),
            Panel::Camera => camera(a, h, ui, &mut s),
            Panel::Scenes => scenes(a, h, ui, &mut s),
        }
        s.finish(ui, &a.fx, title, open);
        let now = s.y - q.min.y + 12.0;
        if (now - was).abs() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(tall, now));
            ctx.request_repaint();
        }
    });
}
fn percent(v: f32) -> String {
    let n = (v * 100.0).round();
    if n == 0.0 { "0".into() } else { format!("{n:+.0}") }
}
/// A small picture with a name below it. Without a picture, a place for one.
fn tile(ui: &Ui, q: Rect, key: (&str, usize), name: &str, pic: Option<(&egui::TextureHandle, Rect)>, on: bool, ink: Ink) -> bool {
    let t = touch(ui, q, key, name);
    let e = q.expand(1.5 * t.hover - 2.0 * t.press);
    let p = ui.painter();
    match pic {
        Some((x, uv)) => _ = p.add(egui::epaint::RectShape::filled(e, 12.0, fade(Color32::WHITE, ink.1)).with_texture(x.id(), uv)),
        None => _ = p.rect_filled(e, 12.0, ink.a(0.12)),
    }
    let k = spring(ui.ctx(), Id::unique(("tileon", key)), on as u8 as f32, 420.0, 26.0).clamp(0.0, 1.1);
    if k > 0.01 {
        p.rect_stroke(e.expand(1.0 + 1.5 * k), 14.0, Stroke::new(2.0, fade(ink.full(), k)), StrokeKind::Outside);
    }
    text(p, pos2(q.center().x, q.max.y + 12.0), Align2::CENTER_CENTER, name, 12.0, if on { 700 } else { 500 }, if on { ink.full() } else { ink.dim() });
    t.r.clicked()
}
/// Three in a row; the place of the i-th.
fn place(s: &Set, i: usize) -> Rect {
    let w = (s.r.width() - 18.0) / 3.0;
    Rect::from_min_size(pos2(s.r.min.x + (w + 9.0) * (i % 3) as f32, s.y + 4.0 + (w * 0.625 + 27.0) * (i / 3) as f32), vec2(w, w * 0.625))
}
fn after(s: &mut Set, n: usize) {
    s.y = place(s, (n.div_ceil(3)) * 3).min.y;
}

fn looks(a: &mut App, h: &mut Hub, ui: &mut Ui, s: &mut Set) {
    let n = LOOKS.len();
    let px = 0.5 / (TILE.1 as f32 * n as f32);
    for (i, name) in LOOKS.into_iter().enumerate() {
        let uv = Rect::from_min_max(pos2(0.003, i as f32 / n as f32 + px), pos2(0.997, (i + 1) as f32 / n as f32 - px));
        if tile(ui, place(s, i), ("look", i), name, a.looks.as_ref().map(|t| (t, uv)), h.cfg.view.look == name, s.ink) {
            h.cfg.view.look = name.into();
        }
    }
    after(s, n);
    let v = &mut h.cfg.view;
    if v.look != "None" {
        let t = format!("{:.0}", v.amount * 100.0);
        s.slide(ui, "Strength", &mut v.amount, 0.0, 1.0, &t);
    }
    for (n, x, lo) in [
        ("Light", &mut v.light, -1.0),
        ("Contrast", &mut v.contrast, -1.0),
        ("Colour", &mut v.colours, -1.0),
        ("Warmth", &mut v.warmth, -1.0),
        ("Tint", &mut v.tint, -1.0),
        ("Sharpness", &mut v.sharp, 0.0),
        ("Smooth skin", &mut v.smooth, 0.0),
        ("Dark edges", &mut v.edge, 0.0),
        ("Grain", &mut v.grain, 0.0),
    ] {
        let t = percent(*x);
        s.slide(ui, n, x, lo, 1.0, &t);
        // the middle is easy to find again
        if x.abs() < 0.025 {
            *x = 0.0;
        }
    }
    if s.button(ui, "", "Reset") {
        let d = View::default();
        (v.light, v.contrast, v.colours, v.warmth, v.tint, v.sharp, v.smooth, v.edge, v.grain, v.look, v.amount) = (d.light, d.contrast, d.colours, d.warmth, d.tint, d.sharp, d.smooth, d.edge, d.grain, d.look, d.amount);
    }
}

const SIZES: [(&str, [u32; 2]); 7] = [("Automatic", [0, 0]), ("Wide 1080p", [1920, 1080]), ("Wide 720p", [1280, 720]), ("Wide 1440p", [2560, 1440]), ("Wide 4K", [3840, 2160]), ("Upright", [1080, 1920]), ("Square", [1080, 1080])];
fn frame(h: &mut Hub, ui: &mut Ui, s: &mut Set) {
    let v = &mut h.cfg.view;
    s.switch(ui, "Follow my face", &mut v.follow);
    if v.follow {
        let t = format!("{:.0}", v.follow_size * 100.0);
        s.slide(ui, "How close", &mut v.follow_size, 0.0, 1.0, &t);
    } else {
        let t = format!("{:.1}×", v.zoom);
        s.slide(ui, "Zoom", &mut v.zoom, 1.0, 8.0, &t);
    }
    let t = format!("{:.0}°", v.tilt);
    s.slide(ui, "Tilt", &mut v.tilt, -45.0, 45.0, &t);
    if v.tilt.abs() < 0.8 {
        v.tilt = 0.0;
    }
    s.y += 6.0;
    let w = s.r.width() / 4.0;
    for (i, (g, n, on)) in [(ic::ARROW_COUNTER_CLOCKWISE, "Turn left", false), (ic::ARROW_CLOCKWISE, "Turn right", false), (ic::FLIP_HORIZONTAL, "Mirror", v.mirror), (ic::FLIP_VERTICAL, "Upside down", v.upside)].into_iter().enumerate() {
        let c = pos2(s.r.min.x + w * (i as f32 + 0.5), s.y + 24.0);
        let q = Rect::from_center_size(c, vec2(w - 8.0, 46.0));
        let t = touch(ui, q, n, n);
        ui.painter().rect_filled(q.expand(-2.0 * t.press), 16.0, s.ink.a(if on { 0.28 } else { 0.10 + 0.08 * t.hover.clamp(0.0, 1.0) }));
        icon(ui.painter(), c, g, 21.0 + t.hover, s.ink.full(), on);
        tooltip(ui, &t.r, n);
        if t.r.clicked() {
            match i {
                0 => v.turn = (v.turn + 3) % 4,
                1 => v.turn = (v.turn + 1) % 4,
                2 => v.mirror = !v.mirror,
                _ => v.upside = !v.upside,
            }
        }
    }
    s.y += 58.0;
    s.switch(ui, "Fill the frame", &mut v.fill);
    if !v.fill || v.tilt != 0.0 {
        if let Some(i) = s.choose(ui, "Around it", &["Black", "Blur", "Colour"], v.outside as usize) {
            v.outside = i as u8;
        }
        if v.outside == 2 {
            swatches(ui, s, &mut v.colour, "around");
        }
    }
    s.head(ui, "Webcam size");
    for (n, z) in SIZES {
        let q = Rect::from_min_size(pos2(s.r.min.x - 6.0, s.y), vec2(s.r.width() + 12.0, 36.0));
        let right = if z[0] > 0 { format!("{} × {}", z[0], z[1]) } else { String::new() };
        if row(ui, q, s.ink, ("size", n), n, &right, h.cfg.out == z, "") {
            h.cfg.out = z;
        }
        s.y += 38.0;
    }
    s.y += 6.0;
    if s.button(ui, "", "Reset") {
        let d = View::default();
        let v = &mut h.cfg.view;
        (v.turn, v.tilt, v.mirror, v.upside, v.zoom, v.x, v.y, v.fill, v.outside, v.follow) = (d.turn, d.tilt, d.mirror, d.upside, d.zoom, d.x, d.y, d.fill, d.outside, d.follow);
    }
}
fn swatches(ui: &Ui, s: &mut Set, now: &mut [f32; 3], id: &str) {
    const C: [u32; 9] = [0x0C9E4D, 0x1D4ED8, 0x0B0B0F, 0xF4F4F6, 0x6B7280, 0xC2410C, 0xBE185D, 0x6D28D9, 0x0E7490];
    let w = s.r.width() / C.len() as f32;
    for (i, c) in C.into_iter().enumerate() {
        let f = [16, 8, 0].map(|k| (c >> k & 255) as f32 / 255.0);
        let at = pos2(s.r.min.x + w * (i as f32 + 0.5), s.y + 20.0);
        let t = touch(ui, Rect::from_center_size(at, Vec2::splat(w)), (id, i), "Colour");
        let r = 11.0 + 1.5 * t.hover - t.press;
        ui.painter().circle_filled(at, r, fade(Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8), s.ink.1));
        ui.painter().circle_stroke(at, r, Stroke::new(1.0, Color32::from_white_alpha((70.0 * s.ink.1) as u8)));
        if (0..3).all(|k| (now[k] - f[k]).abs() < 0.01) {
            ui.painter().circle_stroke(at, r + 3.5, Stroke::new(2.0, s.ink.full()));
        }
        if t.r.clicked() {
            *now = f;
        }
    }
    s.y += 44.0;
}
fn small(ctx: &egui::Context, i: &image::RgbaImage) -> egui::TextureHandle {
    ctx.load_texture("small", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i), egui::TextureOptions::LINEAR)
}
/// A small copy of a picture on disk, made once.
fn thumb(a: &mut App, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
    if let Some(t) = a.thumbs.get(path) {
        return t.clone();
    }
    let t = image::open(path).ok().map(|i| small(ctx, &i.resize_to_fill(200, 125, image::imageops::FilterType::Triangle).into_rgba8()));
    a.thumbs.insert(path.into(), t.clone());
    t
}
fn back(a: &mut App, h: &mut Hub, ui: &mut Ui, s: &mut Set) {
    let ctx = ui.ctx().clone();
    if let Some(i) = s.choose(ui, "", &["As it is", "Blur", "Colour", "Picture"], h.cfg.view.person as usize) {
        h.cfg.view.person = i as u8;
        if i == 3 && h.cfg.view.back.is_empty() {
            h.cfg.view.back = "wall:Studio".into();
        }
    }
    let v = &mut h.cfg.view;
    let hwnd = a.hwnd;
    match v.person {
        1 => {
            let t = format!("{:.0}", v.blur * 100.0);
            s.slide(ui, "Strength", &mut v.blur, 0.0, 1.0, &t);
        }
        2 => swatches(ui, s, &mut v.colour, "behind"),
        3 => {
            if a.walls.is_none() {
                a.walls = Some(WALLS.iter().filter_map(|w| Some(small(&ctx, &wall(w.0, 200, 125)?))).collect());
            }
            s.y += 6.0;
            let own = (!v.back.is_empty() && !v.back.starts_with("wall:")).then(|| v.back.clone());
            let own_tex = own.as_ref().and_then(|p| thumb(a, &ctx, p));
            for (i, x) in WALLS.iter().enumerate() {
                let key = format!("wall:{}", x.0);
                if tile(ui, place(s, i), ("wall", i), x.0, a.walls.as_ref().and_then(|w| w.get(i)).map(|t| (t, ALL)), v.back == key, s.ink) {
                    v.back = key;
                }
            }
            let q = place(s, WALLS.len());
            if tile(ui, q, ("wall", 99), "Your own", own_tex.as_ref().map(|t| (t, ALL)), own.is_some(), s.ink) {
                a.later(&ctx, move || system::pick(hwnd, false).map(Picked::Back));
            }
            if own_tex.is_none() {
                icon(ui.painter(), q.center(), ic::PLUS, 20.0, s.ink.full(), false);
            }
            after(s, WALLS.len() + 1);
        }
        _ => {}
    }
    s.head(ui, "On top");
    if v.over.is_empty() {
        if s.button(ui, "Logo or frame", "Choose") {
            a.later(&ctx, move || system::pick(hwnd, false).map(Picked::Over));
        }
    } else {
        let name = std::path::Path::new(&v.over).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if s.button(ui, &name, "Remove") {
            v.over.clear();
        }
        let t = format!("{:.0}", v.over_size * 100.0);
        s.slide(ui, "Size", &mut v.over_size, 0.04, 1.0, &t);
        let t = format!("{:.0}", v.over_alpha * 100.0);
        s.slide(ui, "Opacity", &mut v.over_alpha, 0.0, 1.0, &t);
    }
}

fn camera(a: &mut App, h: &mut Hub, ui: &mut Ui, s: &mut Set) {
    let Some(p) = h.phone.clone() else { return };
    for (i, c) in p.cams.iter().enumerate() {
        let q = Rect::from_min_size(pos2(s.r.min.x - 6.0, s.y), vec2(s.r.width() + 12.0, 40.0));
        s.y += 43.0;
        if a.naming.as_ref().is_some_and(|n| n.0 == c.label) {
            if let Some(n) = name_it(a, ui, s, q) {
                h.rename(&c.label, &n);
            }
            continue;
        }
        let name = h.cam_name(c);
        let glyph = match c.kind.as_str() {
            "front" => ic::USER,
            "ultra" => ic::ARROWS_OUT,
            "tele" => ic::BINOCULARS,
            "auto" => ic::APERTURE,
            _ => ic::CAMERA,
        };
        if icon_button(ui, pos2(q.max.x - 22.0, q.center().y), 15.0, ic::PENCIL_SIMPLE, s.ink, &format!("name{i}"), "Rename", false).r.clicked() {
            a.naming = Some((c.label.clone(), name.clone()));
        }
        if row(ui, Rect::from_min_max(q.min, pos2(q.max.x - 42.0, q.max.y)), s.ink, ("cam", i), &name, "", c.id == p.state.cam, glyph) {
            h.use_cam(&c.id);
        }
    }
    s.y += 4.0;
    let mut st = h.phone.as_ref().map(|p| p.state.clone()).unwrap_or_default();
    if let Some([lo, hi, _]) = st.zooms.filter(|z| z[1] > z[0]) {
        // even steps to the eye, not to the number
        let (l, r) = (lo.max(0.1).ln(), hi.max(0.2).ln());
        let mut k = st.zoom.max(lo.max(0.1)).ln();
        if s.slide(ui, "Phone zoom", &mut k, l, r, &format!("{:.1}×", st.zoom)) {
            st.zoom = k.exp();
            h.set("zoom", st.zoom);
        }
    }
    if let Some([lo, hi, _]) = st.exposures.filter(|z| z[1] > z[0]) {
        let t = format!("{:+.1}", st.exposure);
        if s.slide(ui, "Exposure", &mut st.exposure, lo, hi, &t) {
            h.set("exposure", st.exposure);
        }
    }
    if st.light && s.switch(ui, "Light", &mut st.torch) {
        h.set("torch", st.torch);
    }
    if let Some(p) = &mut h.phone {
        p.state = st;
    }
    let lines = [720, 1080, 2160];
    let was = (h.cfg.lines, h.cfg.fps, h.cfg.bits, h.cfg.dark_phone);
    if let Some(i) = s.choose(ui, "Quality", &["720p", "1080p", "4K"], lines.iter().position(|l| *l == h.cfg.lines).unwrap_or(1)) {
        h.cfg.lines = lines[i];
        h.cfg.bits = [6.0, 12.0, 30.0][i];
    }
    let fps = [24, 30, 60];
    if let Some(i) = s.choose(ui, "Per second", &["24", "30", "60"], fps.iter().position(|l| *l == h.cfg.fps).unwrap_or(1)) {
        h.cfg.fps = fps[i];
    }
    let t = format!("{:.0} Mbit", h.cfg.bits);
    s.slide(ui, "Detail", &mut h.cfg.bits, 2.0, 40.0, &t);
    s.switch(ui, "Dark phone screen", &mut h.cfg.dark_phone);
    if was != (h.cfg.lines, h.cfg.fps, h.cfg.bits, h.cfg.dark_phone) {
        h.quality();
    }
    let i = h.shared.info.lock().unwrap().clone();
    if i.src.0 > 0 {
        s.head(ui, "Now");
        for (n, v) in [("From the phone", format!("{} × {}   {:.0} fps", i.src.0, i.src.1, i.fps)), ("To Windows", format!("{} × {}", i.out.0, i.out.1)), ("Time on this PC", format!("{:.0} ms", i.took))] {
            text(ui.painter(), pos2(s.r.min.x + 4.0, s.y + 14.0), Align2::LEFT_CENTER, n, 13.5, 500, s.ink.dim());
            text(ui.painter(), pos2(s.r.max.x - 4.0, s.y + 14.0), Align2::RIGHT_CENTER, &v, 13.5, 600, s.ink.full());
            s.y += 28.0;
        }
        s.y += 6.0;
    }
    if s.button(ui, "", "Disconnect") {
        h.hang_up();
    }
}
/// A name being typed; given back when it is done.
fn name_it(a: &mut App, ui: &mut Ui, s: &Set, q: Rect) -> Option<String> {
    let (key, mut t) = a.naming.clone()?;
    ui.painter().rect_filled(q, 14.0, s.ink.a(0.14));
    let r = field(ui, Rect::from_min_max(pos2(q.min.x + 14.0, q.min.y), pos2(q.max.x - 44.0, q.max.y)), "naming", &mut t, "Name", s.ink, 14.0);
    let first = Id::unique("namingfocus");
    let was: String = ui.ctx().data(|d| d.get_temp(first)).unwrap_or_default();
    if was != key {
        r.request_focus();
        ui.ctx().data_mut(|d| d.insert_temp(first, key.clone()));
    }
    let ok = icon_button(ui, pos2(q.max.x - 22.0, q.center().y), 16.0, ic::CHECK, s.ink, "named", "Done", false).r.clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter));
    a.naming = (!ok).then(|| (key, t.clone()));
    if ok {
        ui.ctx().data_mut(|d| d.remove::<String>(first));
        ui.ctx().memory_mut(|m| m.stop_text_input());
    }
    ok.then_some(t)
}
fn scenes(a: &mut App, h: &mut Hub, ui: &mut Ui, s: &mut Set) {
    for i in 0..h.cfg.scenes.len() {
        let c = h.cfg.scenes[i].clone();
        let q = Rect::from_min_size(pos2(s.r.min.x - 6.0, s.y), vec2(s.r.width() + 12.0, 42.0));
        s.y += 45.0;
        let key = format!("scene{i}");
        if a.naming.as_ref().is_some_and(|n| n.0 == key) {
            if let Some(n) = name_it(a, ui, s, q).filter(|n| !n.trim().is_empty()) {
                h.cfg.scenes[i].name = n.trim().chars().take(40).collect();
            }
            continue;
        }
        let open = a.scene_open == Some(i);
        if icon_button(ui, pos2(q.max.x - 22.0, q.center().y), 16.0, if open { ic::CARET_UP } else { ic::DOTS_THREE }, s.ink, &key, "More", false).r.clicked() {
            a.scene_open = (!open).then_some(i);
        }
        let app = system::program_name(&c.app);
        if row(ui, Rect::from_min_max(q.min, pos2(q.max.x - 42.0, q.max.y)), s.ink, ("scene", i), &c.name, &app, h.scene == Some(i) && c.view == h.cfg.view, ic::STACK) {
            h.wear(i);
        }
        if !open {
            continue;
        }
        if s.button(ui, "The picture as it is now", "Update") {
            h.cfg.scenes[i] = h.snapshot(c.name.clone(), c.app.clone());
            h.scene = Some(i);
        }
        if !c.app.is_empty() {
            if s.button(ui, &format!("Comes with {app}"), "Stop") {
                h.cfg.scenes[i].app.clear();
            }
        } else if let Some((file, nice)) = h.used.clone().filter(|u| !u.0.is_empty())
            && s.button(ui, &format!("Whenever {nice} is on"), "Use")
        {
            h.cfg.scenes.iter_mut().filter(|x| x.app == file).for_each(|x| x.app.clear());
            h.cfg.scenes[i].app = file;
        }
        if s.button(ui, "Name", "Rename") {
            a.naming = Some((key, c.name.clone()));
        }
        if s.button(ui, "Scene", "Delete") {
            h.cfg.scenes.remove(i);
            (h.scene, a.scene_open) = (None, None);
            break;
        }
        s.y += 6.0;
    }
    s.y += 6.0;
    let b = Rect::from_min_size(pos2(s.r.min.x, s.y), vec2(s.r.width(), 44.0));
    s.y += 56.0;
    if solid(ui, b, "newscene", ic::STACK_PLUS, "Save as a scene", fade(on(s.accent), s.ink.1), fade(s.accent, s.ink.1)) {
        let n = (1..).map(|n| format!("Scene {n}")).find(|n| !h.cfg.scenes.iter().any(|c| c.name == *n)).unwrap_or_default();
        let c = h.snapshot(n.clone(), String::new());
        h.cfg.scenes.push(c);
        let i = h.cfg.scenes.len() - 1;
        h.scene = Some(i);
        a.naming = Some((format!("scene{i}"), n));
    }
}
