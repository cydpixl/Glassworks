//! The player: picture, dock, timeline, panels. Everything floats, and gets out of the way.
use crate::app::{App, Pick};
use crate::glass::{Drop, Glass, Ink, Room, lerp_rect, spring, spring_reset};
use crate::player::{BANDS, PRESETS};
use crate::ui::*;
use eframe::egui::{self, Align2, Color32, Context, CursorIcon, Id, Key, Pos2, Rect, Sense, Ui, Vec2, ViewportCommand, pos2, vec2};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Panel {
    None,
    Tracks,
    Speed,
    Queue,
    More,
    Picture,
    Sound,
    Info,
}
pub struct Stage {
    pub panel: Panel,
    awake: Instant,
    flash: Option<(String, String, Instant)>,
    scrub: Option<f64>,
    last_seek: Instant,
    /// brightness, contrast, saturation, gamma, hue
    pub look: [f32; 5],
    pub zoom: f32,
    pub aspect: usize,
    pub rotate: i32,
    pub deinterlace: bool,
    click: Option<Instant>,
    info: Vec<(String, String)>,
    info_at: Instant,
    drawn: (u32, u32),
    sub_pos: f32,
    /// where the lyrics are, and how far they have been scrolled away from the song
    words: Option<Rect>,
    roam: (f32, Instant),
}
impl Default for Stage {
    fn default() -> Self {
        let old = Instant::now();
        Stage { panel: Panel::None, awake: old, flash: None, scrub: None, last_seek: old, look: [0.0; 5], zoom: 0.0, aspect: 0, rotate: 0, deinterlace: false, click: None, info: vec![], info_at: old, drawn: (0, 0), sub_pos: 100.0, words: None, roam: (0.0, old) }
    }
}
impl Stage {
    pub fn wake(&mut self, ctx: &Context) {
        self.awake = Instant::now();
        ctx.request_repaint();
    }
    pub fn flash(&mut self, glyph: &str, s: &str) {
        self.flash = Some((glyph.into(), s.into(), Instant::now()));
    }
}

const ASPECTS: [(&str, &str); 6] = [("Original", "no"), ("16:9", "16:9"), ("4:3", "4:3"), ("21:9", "2.35"), ("1:1", "1:1"), ("9:16", "9:16")];

fn draw_video(a: &mut App, ui: &Ui) {
    let ctx = ui.ctx();
    let s = ctx.pixels_per_point();
    let full = ctx.content_rect();
    let (w, h) = ((full.width() * s).round().max(1.0) as u32, (full.height() * s).round().max(1.0) as u32);
    let ready = a.player.mpv.frame_ready();
    if ready || a.stage.drawn != (w, h) {
        a.stage.drawn = (w, h);
        let fbo = a.fx.video_target(&a.gl, w as i32, h as i32);
        a.player.mpv.render_gl(fbo, w as i32, h as i32);
        a.fx.video_done(&a.gl);
    }
    let m = a.player.margins;
    let pic = Rect::from_min_max(pos2(full.min.x + m[0] / s, full.min.y + m[1] / s), pos2(full.max.x - m[2] / s, full.max.y - m[3] / s));
    a.fx.paint_video(ui.painter(), full, pic, if a.cfg.ambient { 1.0 } else { 0.0 }, 1.0);
}

/// The picture, still moving, in the library's pill.
pub fn pip(a: &mut App, ui: &Ui, r: Rect, radius: f32) {
    let s = ui.ctx().pixels_per_point();
    let (vw, vh) = a.player.size;
    if vw < 2.0 || vh < 2.0 {
        return;
    }
    let ratio = (vw / vh) as f32;
    let (rw, rh) = (r.width() * s, r.height() * s);
    // cover the space, at the picture's own shape
    let (w, h) = if ratio > rw / rh { (rh * ratio, rh) } else { (rw, rw / ratio) };
    let (w, h) = (w.round().max(2.0) as u32, h.round().max(2.0) as u32);
    if a.player.mpv.frame_ready() || a.stage.drawn != (w, h) {
        a.stage.drawn = (w, h);
        let fbo = a.fx.video_target(&a.gl, w as i32, h as i32);
        a.player.mpv.render_gl(fbo, w as i32, h as i32);
        a.fx.video_done(&a.gl);
    }
    a.fx.paint_pip(ui.painter(), ui.ctx().content_rect(), r, radius, ratio);
}

/// A room lit by the album cover.
fn cover_room(ui: &Ui, art: &str) -> Option<Room> {
    let id = Id::unique(("coverroom", art));
    if art.is_empty() {
        return None;
    }
    if let Some(r) = ui.data(|d| d.get_temp::<Option<Room>>(id)) {
        return r;
    }
    let Ok(t) = image::open(art) else {
        ui.data_mut(|d| d.insert_temp(id, None::<Room>));
        return None;
    };
    let t = t.thumbnail_exact(8, 8).into_rgb8();
    // average, weighted towards colourful pixels, and dark enough for white words
    let avg = |y0: u32, y1: u32| {
        let (mut c, mut n) = ([0.0f32; 3], 0.001);
        for (_, _, p) in t.enumerate_pixels().filter(|p| p.1 >= y0 && p.1 < y1) {
            let v = p.0.map(|v| v as f32 / 255.0);
            let w = 0.15 + v.iter().cloned().fold(0.0, f32::max) - v.iter().cloned().fold(1.0, f32::min);
            (0..3).for_each(|i| c[i] += v[i] * w);
            n += w;
        }
        let c = c.map(|v| v / n);
        let bright = c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
        c.map(|v| v * (0.30 / bright.max(0.30)) * 0.9 + 0.02)
    };
    let r = Room { c0: avg(0, 4), c1: avg(4, 8), c2: avg(2, 6), dark: 1.0 };
    ui.data_mut(|d| d.insert_temp(id, Some(r)));
    Some(r)
}

pub fn show(a: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let full = ctx.content_rect();
    keys(a, ui);
    if !a.watching {
        return;
    }
    let music = !a.player.has_video;
    if music {
        let art = a.playing_item().map(|i| i.art().to_string()).unwrap_or_default();
        let room = cover_room(ui, &art);
        let lvl = spring(&ctx, Id::unique("lvl"), if a.player.paused { 0.0 } else { a.player.level }, 90.0, 14.0);
        // quieter behind the words
        let words = a.cc_on() && a.mini.is_none();
        a.room(ui, room, lvl.clamp(0.0, 1.2), if words { 0.32 } else { 1.0 });
        if a.mini.is_none() {
            now_playing(a, ui, &art);
        } else {
            a.pics.cover(ui.painter(), full, 0.0, &art, Color32::WHITE);
        }
    } else {
        ui.painter().rect_filled(full, 0.0, Color32::BLACK);
        draw_video(a, ui);
        // until the first frame is there, its own picture is
        let k = spring(&ctx, Id::unique("veil"), if a.player.loaded { 0.0 } else { 1.0 }, 120.0, 22.0).clamp(0.0, 1.0);
        if k > 0.01 {
            let art = a.playing_item().map(|i| i.wide_art().to_string()).unwrap_or_default();
            a.pics.cover(ui.painter(), full, 0.0, &art, Color32::from_gray((105.0 * k) as u8).gamma_multiply(k));
        }
    }

    // anywhere on the picture: click to pause, twice for full screen. Only the top strip moves the window
    let pic = ui.interact(full, Id::unique("picture"), Sense::click());
    a.drag_strip(ui, Rect::from_min_size(full.min, vec2(full.width(), if a.mini.is_some() { 44.0 } else { 66.0 })), "stagestrip");
    if ctx.input(|i| i.pointer.delta() != Vec2::ZERO || i.events.iter().any(|e| matches!(e, egui::Event::PointerMoved(_))) || i.pointer.any_down() || i.smooth_scroll_delta() != Vec2::ZERO) && ctx.input(|i| i.pointer.has_pointer()) {
        a.stage.awake = Instant::now();
    }
    if pic.double_clicked() {
        a.stage.click = None;
        let on = !a.fullscreen;
        a.leave_mini(&ctx);
        a.set_fullscreen(&ctx, on);
    } else if pic.clicked() {
        if a.stage.panel != Panel::None {
            a.stage.panel = Panel::None;
        } else {
            a.stage.click = Some(Instant::now());
        }
    }
    // wait a moment, so a double click does not also blink the pause
    if let Some(t) = a.stage.click {
        if t.elapsed() > Duration::from_millis(210) {
            a.stage.click = None;
            a.player.toggle();
        } else {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }
    if pic.secondary_clicked() {
        open_panel(a, &ctx, Panel::More);
    }
    let words = a.stage.words.filter(|_| music).is_some_and(|r| ctx.pointer_hover_pos().is_some_and(|m| r.contains(m)));
    if pic.hovered() && !words {
        let d = ctx.input(|i| i.smooth_scroll_delta().y);
        if d.abs() > 0.1 {
            let v = a.player.volume + d as f64 * 0.10;
            a.player.set_volume(if a.player.volume <= 100.0 { v.min(100.0) } else { v });
            a.stage.flash(vol_icon(a), &format!("{:.0}%", a.player.volume));
        }
    }

    let idle = a.stage.awake.elapsed();
    // resting on the controls keeps them there
    let over = ctx.pointer_hover_pos().is_some_and(|m| m.y > full.max.y - if a.mini.is_some() { 70.0 } else { 140.0 } && (m.x - full.center().x).abs() < 415.0 || m.y < full.min.y + 66.0 && a.mini.is_none());
    let on_dock = over && ctx.data(|d| d.get_temp::<bool>(Id::unique("dock-up")).unwrap_or(false));
    let hold = on_dock || a.player.paused || music && a.mini.is_none() || a.stage.panel != Panel::None || a.stage.scrub.is_some() || !a.player.loaded;
    let show = hold || idle < Duration::from_millis(2300);
    ctx.data_mut(|d| d.insert_temp(Id::unique("dock-up"), show));
    if show && !hold {
        ctx.request_repaint_after(Duration::from_millis(2350).saturating_sub(idle));
    }
    let k = spring(&ctx, Id::unique("dock"), if show { 1.0 } else { 0.0 }, if show { 300.0 } else { 160.0 }, if show { 25.0 } else { 24.0 });
    if !show && pic.hovered() {
        ctx.set_cursor_icon(CursorIcon::None);
    }
    // subtitles step up out of the dock's way
    let dockspace = if a.mini.is_some() { 0.0 } else { (136.0 / full.height() * 100.0).min(30.0) };
    let want = 100.0 - dockspace * k.clamp(0.0, 1.0);
    if (want - a.stage.sub_pos).abs() > 0.4 && !music {
        a.stage.sub_pos = want;
        a.player.mpv.set("sub-pos", &format!("{want:.1}"));
    }

    if a.player.waiting || !a.player.loaded {
        let t = ctx.time() as f32;
        let c = full.center();
        // three drops chasing each other, melting as they meet
        let ds = (0..3).map(|i| { let an = t * (2.2 + 0.35 * i as f32) + i as f32 * 2.1; Drop::orb(c + vec2(an.cos(), an.sin()) * 17.0, 10.0) }).collect();
        let mut g = Glass::clear(ds).merge(22.0);
        (g.bevel, g.thick) = (12.0, 16.0);
        g.paint(ui.painter(), &a.fx, "wait");
        ctx.request_repaint();
    }
    hud(a, ui);
    if k > 0.004 {
        set_moving(&ctx, k < 0.93);
        if a.mini.is_some() || full.width() < 560.0 {
            small_dock(a, ui, k);
        } else {
            dock(a, ui, k);
        }
        top(a, ui, k);
        set_moving(&ctx, false);
    }
}

fn now_playing(a: &mut App, ui: &Ui, art: &str) {
    let ctx = ui.ctx().clone();
    let full = ctx.content_rect();
    let (title, sub) = a.now_title();
    let free = full.height() - 190.0;
    // with the words up, the cover steps to the left
    let on = a.cc_on() && full.width() > 700.0;
    let k = spring(&ctx, Id::unique("np-side"), if on { 1.0 } else { 0.0 }, 150.0, 23.0);
    let side = (free - 92.0).min(full.width() * (0.62 - 0.26 * k)).clamp(110.0, 560.0);
    // it settles back a little while paused
    let rest = spring(&ctx, Id::unique("np-rest"), if a.player.paused { 0.86 } else { 1.0 }, 190.0, 17.0);
    let x = full.center().x + (full.min.x + (full.width() * 0.07).max(36.0) + side / 2.0 - full.center().x) * k;
    let c = pos2(x, full.min.y + 44.0 + (free - 72.0) / 2.0);
    let r = Rect::from_center_size(c, Vec2::splat(side * rest));
    let rad = 14.0;
    if art.is_empty() {
        // no cover: a slab of glass stands in for it
        let ink = Glass::sheet(vec![Drop::new(r, 28.0)]).paint(ui.painter(), &a.fx, "noart");
        icon(ui.painter(), r.center(), ic::MUSIC_NOTES, side * 0.34, ink.a(0.7), true);
    } else {
        shadow(ui.painter(), r, rad, 1.4 * rest);
        a.pics.cover(ui.painter(), r, rad, art, Color32::WHITE);
    }
    let ink = if a.dark() || !art.is_empty() { Color32::WHITE } else { a.theme().ink };
    let w = (side + 60.0 * (1.0 - k)).max(220.0);
    let y = c.y + side / 2.0 + 30.0;
    line(ui.painter(), pos2(x, y), Align2::CENTER_CENTER, &title, 23.0, 700, ink, w);
    line(ui.painter(), pos2(x, y + 29.0), Align2::CENTER_CENTER, &sub, 16.0, 500, fade(ink, 0.72), w);
    a.stage.words = None;
    if a.cc_on() && full.width() > 700.0 && k > 0.5 {
        let l = full.min.x + (full.width() * 0.07).max(36.0) + side + (full.width() * 0.07).max(40.0);
        let view = Rect::from_min_max(pos2(l, full.min.y + 40.0), pos2(full.max.x - 48.0, full.max.y - 136.0));
        a.stage.words = Some(view);
        lyrics(a, ui, view, ink, ((k - 0.5) * 2.0).clamp(0.0, 1.0));
    }
}

/// The words, rolling past as they are sung. Click a line to go there; scroll to read ahead.
fn lyrics(a: &mut App, ui: &Ui, view: Rect, ink: Color32, show: f32) {
    let ctx = ui.ctx().clone();
    let p = ui.painter().with_clip_rect(view.expand2(vec2(12.0, 0.0)));
    let size = a.cfg.lyric_size.clamp(18.0, 64.0);
    let w = view.width();
    let pos = a.player.pos + 0.18;
    let now = a.cc.lyrics.iter().rposition(|c| c.from <= pos);
    let gap = size * 0.72;
    let mut y = 0.0;
    let rows: Vec<_> = a.cc.lyrics.iter().map(|c| {
        let g = p.layout(if c.text.is_empty() { " ".into() } else { c.text.clone() }, font(700, size), Color32::WHITE, w);
        let at = y;
        y += g.size().y + gap;
        (at, g, c.from, c.text.is_empty())
    }).collect();
    // reading ahead: the wheel moves the words, and they come back to the song after a while
    let over = ctx.pointer_hover_pos().is_some_and(|m| view.contains(m));
    let d = ctx.input(|i| i.smooth_scroll_delta().y);
    if over && d.abs() > 0.1 {
        let at = rows.get(now.unwrap_or(0)).map(|r| r.0).unwrap_or(0.0);
        a.stage.roam = ((a.stage.roam.0 + d).clamp(at - y, at + 10.0), Instant::now());
    } else if a.stage.roam.0 != 0.0 {
        if a.stage.roam.1.elapsed() > Duration::from_millis(3500) {
            a.stage.roam.0 = 0.0;
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }
    let roam = a.stage.roam.0;
    let anchor = view.min.y + view.height() * 0.34;
    let cur = now.unwrap_or(0);
    let base = rows.get(cur).map(|r| r.0).unwrap_or(0.0);
    let song = a.player.path.clone();
    let mut go = None;
    for (i, (y, g, from, empty)) in rows.into_iter().enumerate() {
        // each line follows the one before it, a moment later
        let late = (i as f32 - cur as f32).clamp(0.0, 9.0);
        let stiff = if roam != 0.0 { 420.0 } else { 120.0 - late * 8.5 };
        let top = spring(&ctx, Id::unique(("ly-y", &song, i)), anchor + y - base, stiff, 2.0 * stiff.sqrt() * 0.94) + roam;
        let r = Rect::from_min_size(pos2(view.min.x, top), vec2(w, g.size().y));
        if !r.expand(8.0).intersects(view) {
            continue;
        }
        let edge = ((r.center().y - view.min.y) / 90.0).min((view.max.y - r.center().y) / 110.0).clamp(0.0, 1.0);
        let lit = spring(&ctx, Id::unique(("lyl", i)), if now == Some(i) { 1.0 } else { 0.0 }, 170.0, 25.0).clamp(0.0, 1.0);
        if empty {
            // nobody is singing: three dots fill up until somebody does
            let next = a.cc.lyrics.get(i + 1).map(|c| c.from).unwrap_or(a.player.dur);
            let t = ((pos - from) / (next - from).max(0.5)).clamp(0.0, 1.0) as f32;
            for n in 0..3 {
                let on = (t * 3.0 - n as f32).clamp(0.0, 1.0);
                let rr = size * (0.15 + 0.02 * (ctx.time() as f32 * 2.4).sin());
                p.circle_filled(pos2(view.min.x + size * (0.25 + 0.5 * n as f32), r.center().y), rr, fade(ink, (0.25 + 0.75 * on) * lit * edge * show));
            }
            continue;
        }
        let t = touch(ui, r.intersect(view), ("ly", i), "Go to this line");
        if t.hover > 0.01 {
            p.rect_filled(r.expand2(vec2(12.0, gap * 0.36)), 12.0, fade(ink, 0.09 * t.hover.clamp(0.0, 1.0) * edge * show));
        }
        let far = (i as f32 - cur as f32).abs().min(6.0) / 6.0;
        let al = if roam != 0.0 { 0.62 } else { 0.40 - 0.20 * far };
        p.galley_with_override_text_color(r.min, g, fade(ink, (al + (1.0 - al) * lit) * edge * show));
        if t.r.clicked() {
            go = Some(from);
        }
    }
    if let Some(s) = go {
        a.stage.roam.0 = 0.0;
        a.player.seek(s, true);
    }
}

fn vol_icon(a: &App) -> &'static str {
    match a.player.volume {
        _ if a.player.muted => ic::SPEAKER_X,
        v if v < 1.0 => ic::SPEAKER_NONE,
        v if v < 50.0 => ic::SPEAKER_LOW,
        _ => ic::SPEAKER_HIGH,
    }
}

fn hud(a: &mut App, ui: &Ui) {
    let live = a.stage.flash.as_ref().is_some_and(|f| f.2.elapsed() < Duration::from_millis(1300));
    let k = spring(ui.ctx(), Id::unique("hud"), if live { 1.0 } else { 0.0 }, 420.0, 27.0);
    let Some((g, s, _)) = a.stage.flash.clone() else { return };
    if k < 0.01 {
        if !live {
            a.stage.flash = None;
        }
        return;
    }
    ui.ctx().request_repaint_after(Duration::from_millis(100));
    let full = ui.ctx().content_rect();
    let w = width(ui.painter(), &s, 16.0, 600) + 78.0;
    let r = Rect::from_center_size(pos2(full.center().x, full.min.y + 40.0 + 54.0 * k), vec2(w * (0.7 + 0.3 * k), 48.0));
    let mut gl = Glass::clear(vec![Drop::pill(r)]).alpha(k.clamp(0.0, 1.0));
    gl.calm = 0.5;
    let ink = gl.paint(ui.painter(), &a.fx, "hud");
    icon(ui.painter(), pos2(r.min.x + 28.0, r.center().y), &g, 21.0, ink.full(), true);
    text(ui.painter(), pos2(r.min.x + 48.0, r.center().y), Align2::LEFT_CENTER, &s, 16.0, 600, ink.full());
}

fn top(a: &mut App, ui: &Ui, k: f32) {
    let ctx = ui.ctx().clone();
    let full = ctx.content_rect();
    let mini = a.mini.is_some() || full.width() < 560.0;
    let y = full.min.y + if mini { 28.0 } else { 40.0 } - (1.0 - k) * 80.0;
    let al = k.clamp(0.0, 1.0);
    let back = pos2(full.min.x + if mini { 30.0 } else { 44.0 }, y);
    let (t, s) = a.now_title();
    let label = if s.is_empty() || a.player.has_video == false { t } else { format!("{t}   {s}") };
    // the corner comes and goes with the rest
    let edge = Rect::from_min_max(pos2(full.min.x, full.min.y - (1.0 - k) * 80.0), full.max);
    let wx = full.max.x - if mini { 46.0 } else { crate::app::CORNER };
    let tb = touch(ui, Rect::from_center_size(back, Vec2::splat(42.0)), "stageback", "Library");
    let mut ds = vec![Drop::orb(back, 21.0 + 2.5 * tb.hover - 2.0 * tb.press).lift(tb.hover)];
    let tw = width(ui.painter(), &label, 14.5, 600).min(wx - back.x - 100.0);
    let pill = Rect::from_min_max(pos2(back.x + 30.0, y - 20.0), pos2(back.x + 30.0 + tw + 36.0, y + 20.0));
    let named = !mini && a.player.has_video && tw > 8.0;
    if named {
        ds.push(Drop::pill(pill));
    }
    ds.push(if mini { Drop::new(Rect::from_min_max(pos2(wx - 2.0, edge.min.y - 60.0), pos2(full.max.x + 60.0, edge.min.y + WIN.y)), 18.0) } else { crate::app::corner_drop(edge) });
    let ink = Glass::clear(ds).merge(16.0).alpha(al).paint(ui.painter(), &a.fx, "top");
    icon(ui.painter(), back, ic::CARET_LEFT, 20.0, ink.full(), false);
    if named {
        line(ui.painter(), pos2(pill.min.x + 18.0, y), Align2::LEFT_CENTER, &label, 14.5, 600, ink.full(), tw + 2.0);
    }
    tooltip(ui, &tb.r, "Back to the library");
    if mini {
        if win_button(ui, edge, 2, ic::X, "Close", ink, "mini") {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    } else {
        a.window_buttons(ui, edge, ink, "stage");
    }
    if tb.r.clicked() {
        leave(a, &ctx);
    }
}
/// Back to the library. It plays on in the pill down there.
fn leave(a: &mut App, ctx: &Context) {
    a.stage.panel = Panel::None;
    a.keep_place(false);
    if a.player.has_video && !a.cfg.keep_playing {
        a.player.mpv.set("pause", "yes");
    }
    a.leave_mini(ctx);
    a.watching = false;
}

fn open_panel(a: &mut App, ctx: &Context, p: Panel) {
    if a.stage.panel == p {
        a.stage.panel = Panel::None;
    } else {
        if a.stage.panel == Panel::None {
            spring_reset(ctx, Id::unique(("grow", "panel")), 0.0);
        }
        a.stage.panel = p;
    }
    a.stage.wake(ctx);
}

/// The timeline. Returns the glass bead to draw on it.
fn timeline(a: &mut App, ui: &Ui, r: Rect, ink: Ink) -> Option<Drop> {
    let ctx = ui.ctx().clone();
    let t = ui.interact(r.expand2(vec2(6.0, 13.0)), Id::unique("timeline"), if still_moving(&ctx) { Sense::hover() } else { Sense::click_and_drag() });
    let dur = a.player.dur;
    let hot = t.hovered() || t.dragged() || t.is_pointer_button_down_on();
    let h = spring(&ctx, Id::unique("tl-h"), if hot { 1.0 } else { 0.0 }, 420.0, 26.0);
    let at = |s: f64| r.min.x + r.width() * if dur > 0.0 { (s / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let under = |x: f32| ((x - r.min.x) / r.width()).clamp(0.0, 1.0) as f64 * dur;
    if t.is_pointer_button_down_on()
        && let Some(m) = t.interact_pointer_pos()
        && dur > 0.0
    {
        let s = under(m.x);
        if a.stage.scrub != Some(s) {
            a.stage.scrub = Some(s);
            // follow the finger with fast seeks, then land exactly on release
            if a.stage.last_seek.elapsed() > Duration::from_millis(90) {
                a.stage.last_seek = Instant::now();
                a.player.seek(s, false);
            }
        }
    } else if let Some(s) = a.stage.scrub.take() {
        a.player.seek(s, true);
    }
    let pos = a.stage.scrub.unwrap_or(a.player.pos);
    let p = ui.painter();
    let th = 6.0 + 5.0 * h;
    let bar = Rect::from_center_size(r.center(), vec2(r.width(), th));
    let seg = |x0: f32, x1: f32, c: Color32| {
        if x1 > x0 + 0.5 {
            p.rect_filled(Rect::from_min_max(pos2(x0, bar.min.y), pos2(x1, bar.max.y)), th / 2.0, c);
        }
    };
    // chapters split the bar into beads
    let mut cuts: Vec<f32> = a.player.chapters.iter().map(|c| at(c.0)).filter(|x| *x > r.min.x + 4.0 && *x < r.max.x - 4.0).collect();
    cuts.push(r.max.x + 1.5);
    let (px, bx) = (at(pos), at(a.player.buffered));
    let mut x0 = r.min.x;
    for c in cuts {
        let x1 = c - 1.5;
        seg(x0, x1, ink.a(0.22));
        seg(x0, x1.min(bx), ink.a(0.16));
        seg(x0, x1.min(px), ink.a(0.92));
        x0 = c + 1.5;
    }
    for m in [a.player.ab.0, a.player.ab.1].into_iter().flatten() {
        p.circle_filled(pos2(at(m), bar.min.y - 5.0), 3.5, ink.full());
    }
    if hot {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    let lag = spring(&ctx, Id::unique("tl-x"), px, 1100.0, 46.0);
    let x = if a.stage.scrub.is_some() || (lag - px).abs() > 2.0 { lag } else { px };
    let st = ((x - px).abs() * 0.7).min(22.0);
    (dur > 0.0).then(|| Drop::pill(Rect::from_center_size(pos2(x, r.center().y), vec2(17.0 + 13.0 * h + st, 17.0 + 7.0 * h - st * 0.25))).lift(0.5 + 0.5 * h))
}

/// Picture of the moment under the pointer, in a drop that rises from the dock.
fn bubble(a: &mut App, ui: &Ui, r: Rect, roof: f32) -> Option<(Drop, Rect, f64, Option<egui::TextureHandle>, String, f32)> {
    let ctx = ui.ctx().clone();
    let dur = a.player.dur;
    let t = ctx.read_response(Id::unique("timeline"));
    let hot = dur > 0.0 && t.is_some_and(|t| t.hovered() || t.is_pointer_button_down_on());
    let k = spring(&ctx, Id::unique("bubble"), if hot { 1.0 } else { 0.0 }, 330.0, 23.0);
    if k < 0.02 {
        return None;
    }
    let mx = ctx.pointer_latest_pos().map(|p| p.x).unwrap_or(r.center().x).clamp(r.min.x, r.max.x);
    let sec = ((mx - r.min.x) / r.width()) as f64 * dur;
    let pic = a.player.preview(&ctx, sec);
    let name = a.player.chapters.iter().rev().find(|c| c.0 <= sec).map(|c| c.1.clone()).unwrap_or_default();
    let sz = pic.as_ref().map(|t| t.resolution_vec2()).map(|s| { let k = (184.0 / s.x).min(150.0 / s.y); s * k });
    let tw = width(ui.painter(), &format!("{}  {name}", clock(sec)), 13.0, 600).min(210.0) + 30.0;
    let size = match sz {
        Some(s) => vec2(s.x.max(tw - 14.0) + 16.0, s.y + 40.0),
        None => vec2(tw.max(66.0), 34.0),
    };
    let x = spring(&ctx, Id::unique("bubble-x"), mx, 700.0, 40.0).clamp(r.min.x + size.x / 2.0 - 14.0, (r.max.x - size.x / 2.0 + 14.0).max(r.min.x + size.x / 2.0 - 13.0));
    let c = pos2(x, roof - 12.0 - size.y / 2.0);
    let rect = lerp_rect(Rect::from_center_size(pos2(x, roof + 14.0), vec2(30.0, 16.0)), Rect::from_center_size(c, size), k);
    Some((Drop::new(rect, 20.0), Rect::from_center_size(c, size), sec, pic, name, k))
}

fn dock(a: &mut App, ui: &mut Ui, k: f32) {
    let ctx = ui.ctx().clone();
    let full = ctx.content_rect();
    let w = (full.width() - 40.0).min(820.0);
    let h = 106.0;
    let base = Rect::from_center_size(pos2(full.center().x, full.max.y - 26.0 - h / 2.0 + (1.0 - k) * 170.0), vec2(w, h));
    // nothing under the dock should react to clicks on it
    ui.interact(base, Id::unique("dockblock"), Sense::click_and_drag());
    let tl = Rect::from_min_max(pos2(base.min.x + 84.0, base.min.y + 25.0), pos2(base.max.x - 84.0, base.min.y + 33.0));
    let cy = base.min.y + 71.0;
    let play = pos2(base.center().x, cy + 1.0);
    let tp = touch(ui, Rect::from_center_size(play, Vec2::splat(62.0)), "play", "Play or pause");

    // panel geometry
    let sz = panel_size(a, ui, full, base);
    let open = a.stage.panel != Panel::None;
    let pk = spring(&ctx, Id::unique(("grow", "panel")), if open { 1.0 } else { 0.0 }, if open { 290.0 } else { 380.0 }, if open { 24.0 } else { 32.0 });
    let pw = spring(&ctx, Id::unique("pw"), if open { sz.x } else { 320.0 }, 300.0, 26.0);
    let ph = spring(&ctx, Id::unique("ph"), if open { sz.y } else { 200.0 }, 300.0, 26.0);
    let prect = Rect::from_min_max(pos2(base.max.x - pw, base.min.y - 12.0 - ph), pos2(base.max.x, base.min.y - 12.0));
    let seed = Rect::from_center_size(pos2(base.max.x - 90.0, base.min.y + 30.0), vec2(60.0, 24.0));
    let pr = lerp_rect(seed, prect, pk);
    if open {
        ui.interact(pr, Id::unique("panelblock"), Sense::click_and_drag());
    }
    let mut ds = vec![Drop::new(base, 38.0)];
    if pk > 0.02 {
        ds.push(Drop::new(pr, 30.0));
    }
    let bub = if a.stage.panel == Panel::None { bubble(a, ui, tl, base.min.y) } else { None };
    if let Some(b) = &bub {
        ds.push(b.0);
    }
    let mut g = Glass::clear(ds).merge(30.0).alpha(k.clamp(0.0, 1.0));
    let calm = 1.0 - a.cfg.clarity;
    (g.calm, g.blur, g.bevel, g.thick) = (0.20 + 0.62 * calm, 0.7 + 2.0 * calm, 24.0, 30.0);
    if open {
        (g.calm, g.blur) = (g.calm.max(0.66), g.blur.max(2.2));
    }
    let ink = g.paint(ui.painter(), &a.fx, "dock");

    // times and timeline
    let shown = a.stage.scrub.unwrap_or(a.player.pos);
    text(ui.painter(), pos2(tl.min.x - 16.0, tl.center().y), Align2::RIGHT_CENTER, &clock(shown), 13.0, 600, ink.full());
    let left = if a.player.dur > 0.0 { format!("-{}", clock((a.player.dur - shown) / a.player.speed.max(0.1))) } else { "Live".into() };
    text(ui.painter(), pos2(tl.max.x + 16.0, tl.center().y), Align2::LEFT_CENTER, &left, 13.0, 600, ink.full());
    let bead = timeline(a, ui, tl, ink);
    let mut beads: Vec<Drop> = bead.into_iter().collect();

    // transport; the play button is a lens of its own, resting on the dock
    let mut g = Glass::clear(vec![Drop::orb(play, 29.0 + 3.0 * tp.hover - 4.0 * tp.press).lift(0.25 + 0.6 * tp.hover)]).alpha(k.clamp(0.0, 1.0));
    (g.bevel, g.thick, g.blur, g.calm, g.shadow) = (17.0, 26.0, 0.8, 0.3, 0.5);
    g.paint(ui.painter(), &a.fx, "playorb");
    icon(ui.painter(), play + vec2(if a.player.paused { 2.0 } else { 0.0 }, 0.0), if a.player.paused { ic::PLAY } else { ic::PAUSE }, 26.0 + 2.0 * tp.hover - 4.0 * tp.press, ink.full(), true);
    if tp.r.clicked() {
        a.player.toggle();
    }
    let skip = a.cfg.skip;
    let c = |x: f32| pos2(base.center().x + x, cy);
    if icon_button(ui, c(-66.0), 23.0, ic::ARROW_COUNTER_CLOCKWISE, ink, "b10", &format!("Back {skip:.0} seconds"), false).r.clicked() {
        a.player.skip(-skip);
    }
    if icon_button(ui, c(66.0), 23.0, ic::ARROW_CLOCKWISE, ink, "f10", &format!("Forward {skip:.0} seconds"), false).r.clicked() {
        a.player.skip(skip);
    }
    if icon_button(ui, c(-112.0), 21.0, ic::SKIP_BACK, ink, "prev", "Previous", false).r.clicked() {
        a.step(&ctx, -1);
    }
    if icon_button(ui, c(112.0), 21.0, ic::SKIP_FORWARD, ink, "next", "Next", false).r.clicked() {
        a.step(&ctx, 1);
    }
    // volume
    let vx = base.min.x + 38.0;
    if icon_button(ui, pos2(vx, cy), 21.0, vol_icon(a), ink, "vol", "Mute", false).r.clicked() {
        a.player.mpv.send(&["cycle", "mute"]);
    }
    let vw = (w * 0.5 - 112.0 - 24.0 - 66.0 - 10.0).clamp(40.0, 118.0);
    let vr = Rect::from_min_max(pos2(vx + 26.0, cy - 8.0), pos2(vx + 26.0 + vw, cy + 8.0));
    let top = if a.player.volume > 100.5 { 200.0 } else { 100.0 };
    let mut v = if a.player.muted { 0.0 } else { a.player.volume as f32 };
    if slider(ui, vr, "volume", &mut v, 0.0, top, ink, &mut beads) {
        a.player.set_volume(v as f64);
    }
    // right side
    let mut x = base.max.x - 38.0;
    let speedy = (a.player.speed - 1.0).abs() > 0.01;
    for (g, tip, p) in [
        (if a.fullscreen { ic::CORNERS_IN } else { ic::CORNERS_OUT }, "Full screen", None),
        (ic::DOTS_THREE, "More", Some(Panel::More)),
        (ic::QUEUE, "Up next", Some(Panel::Queue)),
        (ic::GAUGE, "Speed", Some(Panel::Speed)),
        (ic::TRANSLATE, "Audio and captions", Some(Panel::Tracks)),
    ] {
        if x < base.center().x + 140.0 {
            break;
        }
        let on = p.is_some_and(|p| p == a.stage.panel || p == Panel::More && matches!(a.stage.panel, Panel::Picture | Panel::Sound | Panel::Info));
        let lit = on || p == Some(Panel::Speed) && speedy;
        if icon_button(ui, pos2(x, cy), 22.0, g, ink, tip, if open { "" } else { tip }, lit).r.clicked() {
            match p {
                Some(p) => open_panel(a, &ctx, if on && p == Panel::More { a.stage.panel } else { p }),
                None => {
                    let f = !a.fullscreen;
                    a.set_fullscreen(&ctx, f);
                }
            }
        }
        x -= 40.0;
    }

    // captions: one press finds the best and shows it
    if x >= base.center().x + 140.0 {
        let on = a.cc_on();
        let tip = match (on, a.cc.finder.is_some(), a.player.has_video) {
            (_, true, _) => a.cc.note.clone(),
            (true, _, _) => "Hide".into(),
            (_, _, true) => "Captions".into(),
            _ => "Lyrics".into(),
        };
        let c = pos2(x, cy);
        if icon_button(ui, c, 22.0, ic::CLOSED_CAPTIONING, ink, "cc", if open { "" } else { &tip }, on).r.clicked() {
            a.cc_button(&ctx);
        }
        if a.cc.finder.is_some() {
            // a bead runs around the button while it works
            let t = ctx.time() as f32 * 4.2;
            for i in 0..10 {
                let an = t - i as f32 * 0.17;
                ui.painter().circle_filled(c + vec2(an.cos(), an.sin()) * 18.5, 2.4 - 0.18 * i as f32, ink.a(0.9 - 0.085 * i as f32));
            }
            ctx.request_repaint();
        }
    }

    // preview bubble contents
    if let Some((_, r, sec, pic, name, bk)) = bub {
        let f = ink.fade_to(((bk - 0.5) * 2.2).clamp(0.0, 1.0));
        let label = if name.is_empty() { clock(sec) } else { format!("{}  {name}", clock(sec)) };
        if let Some(t) = pic {
            let s = t.resolution_vec2();
            let s = s * (184.0 / s.x).min(150.0 / s.y);
            let pr = Rect::from_min_size(pos2(r.center().x - s.x / 2.0, r.min.y + 8.0), s);
            ui.painter().add(egui::epaint::RectShape::filled(pr, 13.0, Color32::WHITE.gamma_multiply(f.1)).with_texture(t.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
            line(ui.painter(), pos2(r.center().x, r.max.y - 17.0), Align2::CENTER_CENTER, &label, 13.0, 600, f.full(), r.width() - 16.0);
        } else {
            line(ui.painter(), r.center(), Align2::CENTER_CENTER, &label, 13.0, 600, f.full(), r.width() - 16.0);
        }
    }
    // panel contents
    if open && pk > 0.35 {
        let f = ink.fade_to(((pk - 0.55) * 2.4).clamp(0.0, 1.0));
        let inner = prect.shrink(12.0);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(("panel", a.stage.panel as u8)));
        c.set_clip_rect(pr.shrink(4.0).intersect(full));
        c.spacing_mut().item_spacing = Vec2::ZERO;
        panel(a, &mut c, f, &mut beads, inner);
    }
    // all the little beads are one last body of glass, bending the tracks beneath them
    let mut g = Glass::clear(beads).merge(1.0).alpha(k.clamp(0.0, 1.0));
    (g.bevel, g.thick, g.blur, g.calm, g.shadow) = (9.0, 7.0, 0.0, 0.0, 0.7);
    g.tint = [1.0, 1.0, 1.0, 0.30];
    g.paint(ui.painter(), &a.fx, "beads");
}

fn small_dock(a: &mut App, ui: &mut Ui, k: f32) {
    let ctx = ui.ctx().clone();
    let full = ctx.content_rect();
    let base = Rect::from_center_size(pos2(full.center().x, full.max.y - 14.0 - 26.0 + (1.0 - k) * 90.0), vec2(full.width() - 24.0, 52.0));
    ui.interact(base, Id::unique("dockblock"), Sense::click_and_drag());
    let mut g = Glass::clear(vec![Drop::pill(base)]).alpha(k.clamp(0.0, 1.0));
    (g.calm, g.blur) = (0.55, 1.6);
    let ink = g.paint(ui.painter(), &a.fx, "dock");
    let y = base.center().y;
    if icon_button(ui, pos2(base.min.x + 30.0, y), 23.0, if a.player.paused { ic::PLAY } else { ic::PAUSE }, ink, "play", "", false).r.clicked() {
        a.player.toggle();
    }
    let tl = Rect::from_min_max(pos2(base.min.x + 62.0, y - 4.0), pos2(base.max.x - 62.0, y + 4.0));
    let beads: Vec<Drop> = timeline(a, ui, tl, ink).into_iter().collect();
    if icon_button(ui, pos2(base.max.x - 30.0, y), 21.0, if a.mini.is_some() { ic::ARROWS_OUT_SIMPLE } else { ic::CORNERS_OUT }, ink, "unmini", "", false).r.clicked() {
        if a.mini.is_some() { a.leave_mini(&ctx) } else { let f = !a.fullscreen; a.set_fullscreen(&ctx, f) }
    }
    let mut g = Glass::clear(beads).merge(1.0).alpha(k.clamp(0.0, 1.0));
    (g.bevel, g.thick, g.blur, g.calm, g.shadow) = (9.0, 7.0, 0.0, 0.0, 0.7);
    g.paint(ui.painter(), &a.fx, "beads");
}

// ------------------------------------------------------------ panels

fn panel_size(a: &App, ui: &Ui, full: Rect, base: Rect) -> Vec2 {
    let _ = ui;
    let tall = (base.min.y - full.min.y - 90.0).max(160.0);
    let n = |k: &str| a.player.tracks.iter().filter(|t| t.kind == k).count() as f32;
    let (w, h): (f32, f32) = match a.stage.panel {
        Panel::None => (300.0, 200.0),
        Panel::Tracks => (330.0, 24.0 + 34.0 * 2.0 + 40.0 * n("audio").max(1.0) + if a.player.has_video { 40.0 * (n("sub") + 4.0 + if a.cc.match_id.is_empty() { 0.0 } else { 1.0 }) + if n("sub") > 0.0 { 96.0 } else { 0.0 } } else { 40.0 }),
        Panel::Speed => (330.0, 172.0),
        Panel::Queue => (380.0, 24.0 + 48.0 + 46.0 * a.player.queue.len() as f32),
        Panel::More => (290.0, 24.0 + 40.0 * 9.0),
        Panel::Picture => (350.0, 24.0 + 40.0 + 38.0 * 6.0 + 88.0),
        Panel::Sound => (440.0, 372.0),
        Panel::Info => (400.0, 24.0 + 42.0 + 25.0 * a.stage.info.len().max(6) as f32),
    };
    vec2(w.min(base.width()), h.min(tall))
}
fn head(ui: &Ui, r: Rect, ink: Ink, s: &str) {
    text(ui.painter(), r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, s, 12.5, 600, ink.dim());
}
fn back_row(a: &mut App, ui: &Ui, r: Rect, ink: Ink, s: &str) {
    if row(ui, Rect::from_min_size(r.min, vec2(r.width(), 36.0)), ink, "pback", s, "", false, ic::CARET_LEFT) {
        a.stage.panel = Panel::More;
    }
}

fn panel(a: &mut App, ui: &mut Ui, ink: Ink, beads: &mut Vec<Drop>, r: Rect) {
    let ctx = ui.ctx().clone();
    let w = r.width();
    match a.stage.panel {
        Panel::None => {}
        Panel::Tracks => {
            egui::ScrollArea::vertical().id_salt("tr").auto_shrink([false; 2]).show(ui, |ui| {
                let next = |ui: &mut Ui, h: f32| ui.allocate_exact_size(vec2(w, h), Sense::hover()).0.shrink2(vec2(0.0, 1.0));
                let tracks = a.player.tracks.clone();
                let r = next(ui, 34.0);
                head(ui, r, ink, "Audio");
                for t in tracks.iter().filter(|t| t.kind == "audio") {
                    let rr = next(ui, 40.0);
                    if row(ui, rr, ink, ("aud", t.id), &t.name, &t.detail, t.on, "") {
                        a.player.mpv.set("aid", &t.id.to_string());
                    }
                }
                let r = next(ui, 34.0);
                head(ui, r, ink, if a.player.has_video { "Captions" } else { "Lyrics" });
                let rr = next(ui, 40.0);
                if a.cc.finder.is_some() {
                    if row(ui, rr, ink, "ccstop", &a.cc.note.clone(), "Stop", true, ic::CLOSED_CAPTIONING) {
                        a.cc.finder = None;
                    }
                } else if row(ui, rr, ink, "ccfind", if a.player.has_video { "Find the best captions" } else { "Find the lyrics" }, "", false, ic::MAGNIFYING_GLASS) {
                    a.cc_search(&ctx, false);
                }
                if !a.player.has_video {
                    return;
                }
                if !a.cc.match_id.is_empty() {
                    let rr = next(ui, 40.0);
                    if row(ui, rr, ink, "ccnext", "Try a different match", "", false, ic::ARROWS_CLOCKWISE) {
                        a.cc_search(&ctx, true);
                    }
                }
                let rr = next(ui, 40.0);
                let size = if crate::captions::ear_ready() { "" } else { "200 MB" };
                if row(ui, rr, ink, "ccwrite", "Listen and write them", size, a.cc.ask, ic::EAR) && a.cc.finder.is_none() {
                    a.cc_write(&ctx);
                }
                let any = tracks.iter().any(|t| t.kind == "sub" && t.on);
                let rr = next(ui, 40.0);
                if row(ui, rr, ink, "suboff", "Off", "", !any, "") {
                    a.player.mpv.set("sid", "no");
                }
                for t in tracks.iter().filter(|t| t.kind == "sub") {
                    let rr = next(ui, 40.0);
                    if row(ui, rr, ink, ("sub", t.id), &t.name, &t.detail, t.on, "") {
                        a.player.mpv.set("sid", &t.id.to_string());
                    }
                }
                let rr = next(ui, 40.0);
                if row(ui, rr, ink, "subadd", "Add a caption file", "", false, ic::PLUS) {
                    a.pick(&ctx, Pick::Subs);
                }
                if tracks.iter().any(|t| t.kind == "sub") {
                    let r = next(ui, 46.0);
                    stepper(ui, r, ink, "Caption timing", &format!("{:+.1} s", a.player.sub_delay), |d| {
                        let v = a.player.sub_delay + d * 0.1;
                        a.player.mpv.set("sub-delay", &format!("{v:.2}"));
                    });
                    let r = next(ui, 46.0);
                    let sz = a.cfg.sub_size;
                    let mut nv = None;
                    stepper(ui, r, ink, "Caption size", &format!("{sz:.0}"), |d| nv = Some((sz + d * 3.0).clamp(18.0, 96.0)));
                    if let Some(v) = nv {
                        a.cfg.sub_size = v;
                        a.player.mpv.set("sub-font-size", &v.to_string());
                        a.save_cfg();
                    }
                }
            });
        }
        Panel::Speed => {
            let s = a.player.speed as f32;
            text(ui.painter(), pos2(r.center().x, r.min.y + 26.0), Align2::CENTER_CENTER, &format!("{s:.2}×"), 26.0, 700, ink.full());
            // the slider is even in feel: each step multiplies
            let mut v = s.log2();
            if slider(ui, Rect::from_min_size(r.min + vec2(14.0, 60.0), vec2(w - 28.0, 16.0)), "speed", &mut v, -2.0, 2.0, ink, beads) {
                let n = v.exp2();
                let n = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0].into_iter().find(|x: &f32| (x - n).abs() < 0.035 * x).unwrap_or(n);
                a.player.set_speed(n as f64);
            }
            let all = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
            let bw = w / all.len() as f32;
            for (i, x) in all.into_iter().enumerate() {
                let b = Rect::from_min_size(r.min + vec2(bw * i as f32 + 2.0, 100.0), vec2(bw - 4.0, 40.0));
                let on = (s - x).abs() < 0.01;
                let t = touch(ui, b, ("sp", i), "Speed");
                ui.painter().rect_filled(b, 20.0, ink.a(if on { 0.2 } else { 0.08 + 0.08 * t.hover.clamp(0.0, 1.0) }));
                text(ui.painter(), b.center(), Align2::CENTER_CENTER, &format!("{x}×"), 14.0, 600, ink.full());
                if t.r.clicked() {
                    a.player.set_speed(x as f64);
                }
            }
        }
        Panel::Queue => {
            let top = Rect::from_min_size(r.min, vec2(w, 40.0));
            head(ui, top, ink, &format!("{} of {}", a.player.at + 1, a.player.queue.len()));
            if icon_button(ui, pos2(r.max.x - 60.0, top.center().y), 19.0, ic::SHUFFLE, ink, "shuf", "Shuffle", a.cfg.shuffle).r.clicked() {
                a.cfg.shuffle = !a.cfg.shuffle;
                a.save_cfg();
            }
            let rep = a.cfg.repeat;
            if icon_button(ui, pos2(r.max.x - 20.0, top.center().y), 19.0, if rep == 2 { ic::REPEAT_ONCE } else { ic::REPEAT }, ink, "rep", ["Repeat", "Repeating all", "Repeating this"][rep as usize], rep > 0).r.clicked() {
                a.cfg.repeat = (rep + 1) % 3;
                a.save_cfg();
            }
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(r.min + vec2(0.0, 46.0), r.max)));
            c.spacing_mut().item_spacing = Vec2::ZERO;
            let (q, at) = (a.player.queue.clone(), a.player.at);
            let first = !ctx.data(|d| d.get_temp::<bool>(Id::unique("qopen")).unwrap_or(false));
            let mut sa = egui::ScrollArea::vertical().id_salt("queue").auto_shrink([false; 2]);
            if first {
                sa = sa.vertical_scroll_offset((at as f32 - 2.0).max(0.0) * 46.0);
                ctx.data_mut(|d| d.insert_temp(Id::unique("qopen"), true));
            }
            sa.show_rows(&mut c, 46.0, q.len(), |ui, range| {
                for i in range {
                    let rr = ui.allocate_exact_size(vec2(w, 46.0), Sense::hover()).0.shrink2(vec2(0.0, 1.0));
                    let known = a.items.iter().find(|x| x.path == q[i]);
                    let name = known.map(|x| x.headline()).unwrap_or_else(|| crate::player::name_of(&q[i]));
                    let len = known.map(|x| clock(x.duration)).unwrap_or_default();
                    if row(ui, rr, ink, ("q", i), &name, &len, i == at, if i == at { ic::PLAY } else { "" }) && i != at {
                        a.keep_place(false);
                        a.player.at = i;
                        a.start(&ctx);
                    }
                }
            });
        }
        Panel::More => {
            let ab = match a.player.ab {
                (None, _) => "Set start",
                (_, None) => "Set end",
                _ => "Clear",
            };
            let shot = a.player.has_video;
            let list = [
                (ic::SLIDERS_HORIZONTAL, "Picture", "", shot),
                (ic::WAVEFORM, "Sound and equaliser", if a.cfg.eq_on { "On" } else { "" }, true),
                (ic::REPEAT, "Loop a section", ab, true),
                (ic::CAMERA, "Save this frame", "S", shot),
                (ic::PICTURE_IN_PICTURE, "Mini player", "I", true),
                (ic::PUSH_PIN, "Always on top", if a.pinned { "On" } else { "T" }, true),
                (ic::FOLDER, "Show in folder", "", !a.player.path.contains("://")),
                (ic::INFO, "Details", "Tab", true),
                (ic::FILM_SLATE, "Open another file", "O", true),
            ];
            for (i, (g, l, s, ok)) in list.into_iter().enumerate() {
                let rr = Rect::from_min_size(r.min + vec2(0.0, 40.0 * i as f32), vec2(w, 38.0));
                let mut f = ink;
                if !ok {
                    f.1 *= 0.4;
                }
                if row(ui, rr, f, ("more", i), l, s, false, g) && ok {
                    match i {
                        0 => a.stage.panel = Panel::Picture,
                        1 => a.stage.panel = Panel::Sound,
                        2 => ab_loop(a),
                        3 => screenshot(a),
                        4 => {
                            a.stage.panel = Panel::None;
                            a.toggle_mini(&ctx);
                        }
                        5 => a.toggle_pin(&ctx),
                        6 => crate::system::reveal(&a.player.path),
                        7 => a.stage.panel = Panel::Info,
                        _ => a.pick(&ctx, Pick::Play),
                    }
                }
            }
        }
        Panel::Picture => {
            back_row(a, ui, r, ink, "Picture");
            let mut y = r.min.y + 46.0;
            for (i, (l, prop)) in [("Brightness", "brightness"), ("Contrast", "contrast"), ("Colour", "saturation"), ("Shadows", "gamma"), ("Hue", "hue")].into_iter().enumerate() {
                text(ui.painter(), pos2(r.min.x + 12.0, y + 14.0), Align2::LEFT_CENTER, l, 13.5, 500, ink.full());
                let mut v = a.stage.look[i];
                if slider(ui, Rect::from_min_max(pos2(r.min.x + 104.0, y + 6.0), pos2(r.max.x - 14.0, y + 22.0)), prop, &mut v, -60.0, 60.0, ink, beads) {
                    a.stage.look[i] = if v.abs() < 2.5 { 0.0 } else { v };
                    a.player.mpv.set(prop, &format!("{:.0}", a.stage.look[i]));
                }
                y += 38.0;
            }
            text(ui.painter(), pos2(r.min.x + 12.0, y + 14.0), Align2::LEFT_CENTER, "Zoom", 13.5, 500, ink.full());
            let mut z = a.stage.zoom;
            if slider(ui, Rect::from_min_max(pos2(r.min.x + 104.0, y + 6.0), pos2(r.max.x - 14.0, y + 22.0)), "zoom", &mut z, -1.0, 1.0, ink, beads) {
                a.stage.zoom = if z.abs() < 0.04 { 0.0 } else { z };
                a.player.mpv.set("video-zoom", &a.stage.zoom.to_string());
            }
            y += 44.0;
            let bw = w / 4.0;
            let chips = [ASPECTS[a.stage.aspect].0.to_string(), format!("Turn {}°", a.stage.rotate), if a.stage.deinterlace { "Deinterlaced".into() } else { "Deinterlace".into() }, "Reset".into()];
            for (i, l) in chips.into_iter().enumerate() {
                let b = Rect::from_min_size(pos2(r.min.x + bw * i as f32 + 2.0, y), vec2(bw - 4.0, 36.0));
                let t = touch(ui, b, ("pc", i), &l);
                let on = [a.stage.aspect > 0, a.stage.rotate > 0, a.stage.deinterlace, false][i];
                ui.painter().rect_filled(b, 18.0, ink.a(if on { 0.22 } else { 0.09 + 0.08 * t.hover.clamp(0.0, 1.0) }));
                line(ui.painter(), b.center(), Align2::CENTER_CENTER, &l, 12.5, 600, ink.full(), bw - 8.0);
                if t.r.clicked() {
                    match i {
                        0 => aspect(a),
                        1 => {
                            a.stage.rotate = (a.stage.rotate + 90) % 360;
                            a.player.mpv.set("video-rotate", &a.stage.rotate.to_string());
                        }
                        2 => {
                            a.stage.deinterlace = !a.stage.deinterlace;
                            a.player.mpv.set("deinterlace", if a.stage.deinterlace { "yes" } else { "no" });
                        }
                        _ => {
                            (a.stage.look, a.stage.zoom, a.stage.aspect, a.stage.rotate, a.stage.deinterlace) = ([0.0; 5], 0.0, 0, 0, false);
                            for (k, v) in [("brightness", "0"), ("contrast", "0"), ("saturation", "0"), ("gamma", "0"), ("hue", "0"), ("video-zoom", "0"), ("video-aspect-override", "no"), ("video-rotate", "0"), ("deinterlace", "no")] {
                                a.player.mpv.set(k, v);
                            }
                        }
                    }
                }
            }
        }
        Panel::Sound => {
            back_row(a, ui, Rect::from_min_size(r.min, vec2(w - 80.0, 36.0)), ink, "Equaliser");
            let mut on = a.cfg.eq_on;
            let mut changed = toggle(ui, pos2(r.max.x - 32.0, r.min.y + 18.0), "eqon", &mut on, ink.full(), ink.a(0.6), beads);
            a.cfg.eq_on = on;
            let pw = w / PRESETS.len() as f32;
            for (i, (n, g)) in PRESETS.iter().enumerate() {
                let b = Rect::from_min_size(r.min + vec2(pw * i as f32 + 1.5, 46.0), vec2(pw - 3.0, 32.0));
                let sel = a.cfg.eq == *g;
                let t = touch(ui, b, ("pre", i), n);
                ui.painter().rect_filled(b, 16.0, ink.a(if sel { 0.22 } else { 0.08 + 0.08 * t.hover.clamp(0.0, 1.0) }));
                text(ui.painter(), b.center(), Align2::CENTER_CENTER, n, 12.5, 600, ink.full());
                if t.r.clicked() {
                    a.cfg.eq = *g;
                    a.cfg.eq_on = i > 0;
                    changed = true;
                }
            }
            // ten bands, and the curve they make
            let area = Rect::from_min_max(r.min + vec2(10.0, 94.0), pos2(r.max.x - 10.0, r.min.y + 252.0));
            let bw = area.width() / 10.0;
            ui.painter().line_segment([area.left_center(), area.right_center()], egui::Stroke::new(1.0, ink.a(0.18)));
            let mut pts = vec![];
            for i in 0..10 {
                let x = area.min.x + bw * (i as f32 + 0.5);
                let t = sense(ui, Rect::from_center_size(pos2(x, area.center().y), vec2(bw, area.height() + 10.0)), ("eq", i), &format!("{} hertz", BANDS[i]), Sense::click_and_drag());
                if t.r.is_pointer_button_down_on()
                    && let Some(m) = t.r.interact_pointer_pos()
                {
                    let g = ((area.center().y - m.y) / (area.height() / 2.0 - 8.0) * 12.0).clamp(-12.0, 12.0);
                    a.cfg.eq[i] = if g.abs() < 0.4 { 0.0 } else { g };
                    a.cfg.eq_on = true;
                }
                if t.r.double_clicked() {
                    a.cfg.eq[i] = 0.0;
                }
                changed |= t.r.drag_stopped() || t.r.clicked();
                let g = spring(&ctx, Id::unique(("eqs", i)), a.cfg.eq[i], 420.0, 25.0);
                let y = area.center().y - g / 12.0 * (area.height() / 2.0 - 8.0);
                ui.painter().line_segment([pos2(x, area.min.y), pos2(x, area.max.y)], egui::Stroke::new(3.0, ink.a(0.13)));
                pts.push(pos2(x, y));
                beads.push(Drop::orb(pos2(x, y), 9.0 + 2.0 * t.hover).lift(0.5 + t.press));
                let f = BANDS[i];
                text(ui.painter(), pos2(x, area.max.y + 14.0), Align2::CENTER_CENTER, &if f >= 1000 { format!("{}k", f / 1000) } else { f.to_string() }, 11.5, 500, ink.dim());
            }
            let curve: Vec<Pos2> = (0..=90).map(|n| smooth(&pts, n as f32 / 10.0)).collect();
            ui.painter().line(curve, egui::Stroke::new(3.0, ink.a(if a.cfg.eq_on { 0.9 } else { 0.35 })));
            let y = area.max.y + 42.0;
            text(ui.painter(), pos2(r.min.x + 12.0, y), Align2::LEFT_CENTER, "Even out loud and quiet parts", 13.5, 500, ink.full());
            let mut n = a.cfg.normalize;
            changed |= toggle(ui, pos2(r.max.x - 32.0, y), "norm", &mut n, ink.full(), ink.a(0.6), beads);
            a.cfg.normalize = n;
            stepper(ui, Rect::from_min_size(pos2(r.min.x, y + 18.0), vec2(w, 40.0)), ink, "Sound timing", &format!("{:+.2} s", a.player.audio_delay), |d| {
                let v = a.player.audio_delay + d * 0.05;
                a.player.mpv.set("audio-delay", &format!("{v:.3}"));
            });
            if changed {
                a.player.sound(&a.cfg);
                a.save_cfg();
            }
        }
        Panel::Info => {
            back_row(a, ui, r, ink, "Details");
            if a.stage.info.is_empty() || a.stage.info_at.elapsed() > Duration::from_millis(800) {
                a.stage.info_at = Instant::now();
                a.stage.info = facts(a);
            }
            ctx.request_repaint_after(Duration::from_millis(850));
            for (i, (k, v)) in a.stage.info.iter().enumerate() {
                let y = r.min.y + 54.0 + 25.0 * i as f32;
                text(ui.painter(), pos2(r.min.x + 12.0, y), Align2::LEFT_CENTER, k, 13.0, 500, ink.dim());
                line(ui.painter(), pos2(r.min.x + 118.0, y), Align2::LEFT_CENTER, v, 13.0, 600, ink.full(), w - 130.0);
            }
        }
    }
    if a.stage.panel != Panel::Queue {
        ctx.data_mut(|d| d.insert_temp(Id::unique("qopen"), false));
    }
}
/// Catmull-Rom through the band points, t in 0..9
fn smooth(p: &[Pos2], t: f32) -> Pos2 {
    let i = (t.floor() as usize).min(p.len() - 2);
    let f = t - i as f32;
    let g = |k: isize| p[(i as isize + k).clamp(0, p.len() as isize - 1) as usize];
    let (a, b, c, d) = (g(-1), g(0), g(1), g(2));
    let h = |a: f32, b: f32, c: f32, d: f32| 0.5 * (2.0 * b + (c - a) * f + (2.0 * a - 5.0 * b + 4.0 * c - d) * f * f + (3.0 * b - a - 3.0 * c + d) * f * f * f);
    pos2(b.x + (c.x - b.x) * f, h(a.y, b.y, c.y, d.y))
}
fn stepper(ui: &Ui, r: Rect, ink: Ink, label: &str, val: &str, mut f: impl FnMut(f64)) {
    text(ui.painter(), r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, label, 13.5, 500, ink.full());
    let x = r.max.x;
    if icon_button(ui, pos2(x - 22.0, r.center().y), 16.0, ic::PLUS, ink, &format!("{label}+"), "Later or larger", false).r.clicked() {
        f(1.0);
    }
    text(ui.painter(), pos2(x - 70.0, r.center().y), Align2::CENTER_CENTER, val, 13.5, 600, ink.full());
    if icon_button(ui, pos2(x - 118.0, r.center().y), 16.0, ic::MINUS, ink, &format!("{label}-"), "Earlier or smaller", false).r.clicked() {
        f(-1.0);
    }
}
fn facts(a: &App) -> Vec<(String, String)> {
    let m = &a.player.mpv;
    let g = |k: &str| m.get(k).unwrap_or_default();
    let n = |k: &str| m.num(k).unwrap_or(0.0);
    let mut v: Vec<(&str, String)> = vec![("File", a.player.path.rsplit(['\\', '/']).next().unwrap_or_default().into())];
    let bytes = n("file-size");
    v.push(("Container", format!("{}   {}", g("file-format"), if bytes > 0.0 { format!("{:.1} MB", bytes / 1048576.0) } else { String::new() })));
    if a.player.has_video {
        v.push(("Video", format!("{}   {:.0}×{:.0}   {:.3} fps", crate::player::codec(&g("video-format")), n("width"), n("height"), n("container-fps"))));
        v.push(("Video rate", format!("{:.1} Mb/s", n("video-bitrate") / 1e6)));
        v.push(("Colour", format!("{}   {}   {}", g("video-params/colormatrix"), g("video-params/gamma"), g("video-params/pixelformat"))));
        v.push(("Decoding", if a.player.hwdec.is_empty() || a.player.hwdec == "no" { "Processor".into() } else { format!("Graphics card ({})", a.player.hwdec) }));
        v.push(("Dropped", format!("{:.0} frames", n("frame-drop-count") + n("decoder-frame-drop-count"))));
    }
    v.push(("Audio", format!("{}   {:.0} Hz   {}", crate::player::codec(&g("audio-codec-name")), n("audio-params/samplerate"), g("audio-params/hr-channels"))));
    v.push(("Audio rate", format!("{:.0} kb/s", n("audio-bitrate") / 1e3)));
    v.push(("Output", g("audio-device")));
    v.into_iter().map(|(k, v)| (k.to_string(), v.trim().to_string())).collect()
}
fn ab_loop(a: &mut App) {
    a.player.mpv.send(&["ab-loop"]);
    let s = match a.player.ab {
        (None, _) => format!("Loop starts at {}", clock(a.player.pos)),
        (_, None) => "Looping this section".into(),
        _ => "Loop cleared".into(),
    };
    a.stage.flash(ic::REPEAT, &s);
}
fn screenshot(a: &mut App) {
    let _ = std::fs::create_dir_all(std::env::var("USERPROFILE").unwrap_or_default() + "\\Pictures\\Reel");
    a.player.mpv.send(&["screenshot", "video"]);
    a.stage.flash(ic::CAMERA, "Saved to Pictures, Reel");
}
fn aspect(a: &mut App) {
    a.stage.aspect = (a.stage.aspect + 1) % ASPECTS.len();
    a.player.mpv.set("video-aspect-override", ASPECTS[a.stage.aspect].1);
}

fn keys(a: &mut App, ui: &Ui) {
    let ctx = ui.ctx().clone();
    if ctx.text_edit_focused() {
        return;
    }
    // arrow keys belong to a focused slider; otherwise the player gets them
    let focused = ctx.memory(|m| m.focused().is_some());
    let ev: Vec<(Key, egui::Modifiers)> = ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Key { key, pressed: true, modifiers, .. } = e { Some((*key, *modifiers)) } else { None }).collect());
    let mut quit = false;
    for (k, m) in ev {
        let skip = if m.shift { 60.0 } else { 5.0 };
        match k {
            Key::Space if focused => {}
            Key::Space | Key::K => {
                a.player.toggle();
                a.stage.flash(if a.player.paused { ic::PLAY } else { ic::PAUSE }, if a.player.paused { "Play" } else { "Pause" });
            }
            Key::ArrowLeft if !focused => a.player.skip(-skip),
            Key::ArrowRight if !focused => a.player.skip(skip),
            Key::J => a.player.skip(-a.cfg.skip),
            Key::L => a.player.skip(a.cfg.skip),
            Key::ArrowUp | Key::ArrowDown if !focused => {
                let v = a.player.volume + if k == Key::ArrowUp { 5.0 } else { -5.0 };
                a.player.set_volume(if m.shift { v } else { v.min(a.player.volume.max(100.0)) });
                a.stage.flash(vol_icon(a), &format!("{:.0}%", a.player.volume));
            }
            Key::M => {
                a.player.mpv.send(&["cycle", "mute"]);
                a.stage.flash(ic::SPEAKER_X, if a.player.muted { "Sound on" } else { "Muted" });
            }
            Key::F | Key::Enter if !(focused && k == Key::Enter) => {
                let f = !a.fullscreen;
                a.leave_mini(&ctx);
                a.set_fullscreen(&ctx, f);
            }
            Key::F11 => {
                let f = !a.fullscreen;
                a.set_fullscreen(&ctx, f);
            }
            Key::Escape => {
                if a.stage.panel != Panel::None {
                    a.stage.panel = Panel::None;
                } else if a.fullscreen {
                    a.set_fullscreen(&ctx, false);
                } else if a.mini.is_some() {
                    a.leave_mini(&ctx);
                } else {
                    quit = true;
                }
            }
            Key::OpenBracket | Key::CloseBracket | Key::Backspace => {
                let s = match k {
                    Key::OpenBracket => a.player.speed - 0.1,
                    Key::CloseBracket => a.player.speed + 0.1,
                    _ => 1.0,
                };
                a.player.set_speed(s);
                a.stage.flash(ic::GAUGE, &format!("{:.2}×", s.clamp(0.1, 8.0)));
            }
            Key::Period => a.player.mpv.send(&["frame-step"]),
            Key::Comma => a.player.mpv.send(&["frame-back-step"]),
            Key::N => a.step(&ctx, 1),
            Key::P => a.step(&ctx, -1),
            Key::S => screenshot(a),
            Key::R => ab_loop(a),
            Key::I => a.toggle_mini(&ctx),
            Key::T => a.toggle_pin(&ctx),
            Key::A => {
                aspect(a);
                a.stage.flash(ic::FRAME_CORNERS, ASPECTS[a.stage.aspect].0);
            }
            Key::C if !m.command => a.cc_button(&ctx),
            Key::V if !m.command => {
                let subs: Vec<_> = a.player.tracks.iter().filter(|t| t.kind == "sub").cloned().collect();
                let next = match subs.iter().position(|t| t.on) {
                    None => subs.first(),
                    Some(i) => subs.get(i + 1),
                };
                a.player.mpv.set("sid", &next.map(|t| t.id.to_string()).unwrap_or("no".into()));
                a.stage.flash(ic::SUBTITLES, &next.map(|t| t.name.clone()).unwrap_or(if subs.is_empty() { "No subtitles in this file".into() } else { "Subtitles off".into() }));
            }
            Key::G | Key::H => {
                let v = a.player.sub_delay + if k == Key::H { 0.1 } else { -0.1 };
                a.player.mpv.set("sub-delay", &format!("{v:.2}"));
                a.stage.flash(ic::SUBTITLES, &format!("Subtitles {v:+.1} s"));
            }
            Key::O => a.pick(&ctx, Pick::Play),
            Key::Tab => open_panel(a, &ctx, Panel::Info),
            Key::Home => a.player.seek(0.0, true),
            Key::Num0 | Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 | Key::Num5 | Key::Num6 | Key::Num7 | Key::Num8 | Key::Num9 => {
                let n = k.name().parse::<f64>().unwrap_or(0.0);
                let d = a.player.dur;
                a.player.seek(d * n / 10.0, false);
            }
            _ => continue,
        }
        a.stage.wake(&ctx);
    }
    if quit {
        leave(a, &ctx);
    }
}
