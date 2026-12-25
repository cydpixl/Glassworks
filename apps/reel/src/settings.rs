//! Settings page. Every switch here does something.
use crate::app::{App, Pick, page_ink};
use crate::glass::{Drop, Glass, Ink};
use crate::ui::*;
use eframe::egui::{self, Align2, Color32, Id, Key, Rect, Sense, Ui, Vec2, pos2, vec2};

const ROW: f32 = 50.0;

struct Group<'a> {
    ui: &'a Ui,
    r: Rect,
    y: f32,
    ink: Ink,
    accent: egui::Color32,
    knobs: Vec<Drop>,
}
impl Group<'_> {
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
        let r = Rect::from_min_size(pos2(self.r.max.x - 24.0 - w, self.y + ROW / 2.0 - 17.0), vec2(w, 34.0));
        let t = touch(self.ui, r, (l, b), b);
        self.ui.painter().rect_filled(r.expand(1.5 * t.hover - 2.0 * t.press), 19.0, self.ink.a(0.13 + 0.09 * t.hover.clamp(0.0, 1.0)));
        text(self.ui.painter(), r.center(), Align2::CENTER_CENTER, b, 14.0, 600, self.ink.full());
        self.y += ROW;
        t.r.clicked()
    }
}

/// One sheet of glass holding `rows` rows of settings.
fn group(a: &mut App, ui: &mut Ui, title: &str, rows: f32, f: impl FnOnce(&mut App, &mut Group)) {
    let full = ui.max_rect().width();
    let w = (full - 72.0).min(760.0);
    let x = ui.max_rect().min.x + (full - w) / 2.0;
    let (r, _) = ui.allocate_exact_size(vec2(full, rows * ROW + 24.0 + 58.0), Sense::hover());
    text(ui.painter(), pos2(x + 8.0, r.min.y + 28.0), Align2::LEFT_CENTER, title, 19.0, 700, page_ink(a));
    let g = Rect::from_min_size(pos2(x, r.min.y + 48.0), vec2(w, rows * ROW + 20.0));
    let ink = if ui.is_rect_visible(g.expand(40.0)) { Glass::sheet(vec![Drop::new(g, 34.0)]).paint(ui.painter(), &a.fx, title) } else { Ink(1.0, 1.0) };
    let accent = a.theme().accent;
    let mut c = Group { ui, r: g, y: g.min.y + 10.0, ink, accent, knobs: vec![] };
    let before = a.cfg.clone();
    f(a, &mut c);
    let mut k = Glass::clear(std::mem::take(&mut c.knobs)).merge(1.0);
    (k.bevel, k.thick, k.blur, k.calm, k.shadow) = (10.0, 8.0, 0.0, 0.0, 0.8);
    k.tint = [1.0, 1.0, 1.0, 0.45];
    if ui.is_rect_visible(g) {
        k.paint(ui.painter(), &a.fx, &format!("{title}-k"));
    }
    if before != a.cfg {
        a.save_cfg();
    }
}

pub fn page(a: &mut App, ui: &mut Ui) {
    ui.add_space(96.0);
    let ctx = ui.ctx().clone();

    let wide = (ui.max_rect().width() - 72.0).min(760.0);
    let tiles = if wide - 52.0 < 460.0 { 218.0 } else { 102.0 };
    group(a, ui, "Look", (tiles + 22.0) / ROW + 4.0, |a, g| {
        let r = Rect::from_min_size(pos2(g.r.min.x + 26.0, g.y + 10.0), vec2(g.r.width() - 52.0, tiles));
        if let Some(n) = theme_row(g.ui, &a.fx, &a.cfg.back, r, &a.cfg.theme, g.ink.full(), "look") {
            a.wear(&ctx, n);
        }
        g.y += tiles + 22.0;
        let v = format!("{:.0}%", a.cfg.glass * 100.0);
        if g.slide("Glass", &mut a.cfg.glass, 0.0, 1.0, &v) {
            crate::glass::set_liquid(a.cfg.glass);
        }
        let v = format!("{:.0}%", a.cfg.clarity * 100.0);
        g.slide("Clear controls over video", &mut a.cfg.clarity, 0.0, 1.0, &v);
        let v = format!("{:.0}%", a.cfg.cards * 100.0);
        g.slide("Poster size", &mut a.cfg.cards, 0.6, 1.8, &v);
        g.switch("Fill the black bars with light", &mut a.cfg.ambient);
    });
    group(a, ui, "Background", crate::look::height(wide, ROW) / ROW, |a, g| {
        let plain = theme(&a.cfg.theme);
        let mut back = a.cfg.back.clone();
        let mut moving = a.cfg.motion;
        if crate::look::settings(g.ui, &a.fx, g.r, &mut g.y, ROW, &mut back, &mut moving, &plain, g.ink, g.accent, &mut g.knobs, a.room_time) {
            (a.cfg.back, a.cfg.motion) = (back, moving);
            crate::app::style(&ctx, &a.cfg);
        }
    });

    group(a, ui, "Playback", 7.0, |a, g| {
        g.switch("Pick up where I left off", &mut a.cfg.resume);
        g.switch("Keep playing in the library", &mut a.cfg.keep_playing);
        g.switch("Play the next one automatically", &mut a.cfg.autoplay);
        let mut s = a.cfg.skip as f32;
        if g.slide("Skip buttons jump", &mut s, 5.0, 60.0, &format!("{:.0} s", a.cfg.skip)) {
            a.cfg.skip = (s / 5.0).round() as f64 * 5.0;
        }
        if g.switch("Decode on the graphics card", &mut a.cfg.hwdec) {
            a.player.mpv.set("hwdec", if a.cfg.hwdec { "auto-safe" } else { "no" });
        }
        if g.switch("Even out loud and quiet parts", &mut a.cfg.normalize) {
            a.player.sound(&a.cfg);
        }
        let list = ["", "en", "es", "fr", "de", "it", "pt", "ja", "ko", "zh", "ar", "hi"];
        let show = if a.cfg.audio_lang.is_empty() { "Any".to_string() } else { crate::player::language(&a.cfg.audio_lang) };
        if g.button("Audio language", &show) {
            a.cfg.audio_lang = list[(list.iter().position(|l| *l == a.cfg.audio_lang).unwrap_or(0) + 1) % list.len()].into();
            a.player.mpv.set("alang", &a.cfg.audio_lang);
        }
    });

    let ear = crate::captions::ear_ready();
    group(a, ui, "Captions and lyrics", if ear { 8.0 } else { 7.0 }, |a, g| {
        let list = ["en", "es", "fr", "de", "it", "pt", "ja", "ko", "zh", "ar", "hi"];
        if g.button("Caption language", &crate::player::language(if a.cfg.sub_lang.is_empty() { "en" } else { &a.cfg.sub_lang })) {
            a.cfg.sub_lang = list[(list.iter().position(|l| *l == a.cfg.sub_lang).unwrap_or(0) + 1) % list.len()].into();
            a.player.mpv.set("slang", &a.cfg.sub_lang);
        }
        if g.button("Show captions", ["Never", "For other languages", "Always"][a.cfg.cc_auto.min(2) as usize]) {
            a.cfg.cc_auto = (a.cfg.cc_auto + 1) % 3;
        }
        let mut z = a.cfg.sub_size as f32;
        if g.slide("Caption size", &mut z, 18.0, 96.0, &format!("{:.0}", a.cfg.sub_size)) {
            a.cfg.sub_size = z.round() as f64;
            a.player.mpv.set("sub-font-size", &a.cfg.sub_size.to_string());
        }
        g.switch("Show lyrics", &mut a.cfg.lyrics);
        let v = format!("{:.0}", a.cfg.lyric_size);
        g.slide("Lyrics size", &mut a.cfg.lyric_size, 18.0, 64.0, &v);
        g.switch("Find captions and lyrics online", &mut a.cfg.cc_online);
        g.switch("Write captions by listening", &mut a.cfg.cc_listen);
        if ear && g.button("Listening engine, 250 MB", "Remove") {
            crate::captions::remove_ear();
        }
    });

    let n = 2.0 + a.cfg.folders.len() as f32;
    group(a, ui, "Library", n, |a, g| {
        for d in a.cfg.folders.clone() {
            if g.button(&d, "Remove") {
                a.cfg.folders.retain(|w| *w != d);
            }
        }
        if g.button("Add a folder", "Choose") {
            a.pick(&ctx, Pick::Library);
        }
        if g.button("Clear out missing files", "Clean up") {
            // a drive that is unplugged is not the same as a deleted file
            let lost: Vec<i64> = a.items.iter().filter(|i| crate::import::is_lost(&i.path)).map(|i| i.id).collect();
            lost.iter().for_each(|i| a.db.remove(*i));
            a.reload();
            a.say(if lost.is_empty() { "Nothing was missing".into() } else { format!("{} cleared out", lost.len()) });
        }
    });

    let n = 9.0 + a.cfg.watch.len() as f32;
    group(a, ui, "New downloads", n, |a, g| {
        let s = &mut a.cfg;
        g.switch("Notice new downloads", &mut s.detect);
        g.switch("Show a pop-up", &mut s.popup);
        let v = format!("{:.0} s", s.popup_secs);
        g.slide("Keep the pop-up for", &mut s.popup_secs, 4.0, 30.0, &v);
        g.switch("Look titles up online", &mut s.online);
        g.switch("Films and shows", &mut s.want_movies);
        s.want_shows = s.want_movies;
        g.switch("Songs", &mut s.want_music);
        g.switch("Clips", &mut s.want_clips);
        g.switch("Move and rename files into folders", &mut s.tidy_files);
        for d in s.watch.clone() {
            if g.button(&d, "Stop watching") {
                s.watch.retain(|w| *w != d);
            }
        }
        if g.button("Watch another folder", "Choose") {
            a.pick(&ctx, Pick::Watch);
        }
    });

    group(a, ui, "Windows", 4.0, |a, g| {
        // ask Windows now and then, not every frame
        let id = Id::unique("ours");
        let t = ctx.time();
        let (at, ours): (f64, Vec<&'static str>) = ctx.data(|d| d.get_temp(id)).unwrap_or((-9.0, vec![]));
        let ours = if t - at > 2.0 {
            let o = crate::system::ours();
            ctx.data_mut(|d| d.insert_temp(id, (t, o.clone())));
            o
        } else {
            ours
        };
        let all = ours.len() == crate::system::COMMON.len();
        if g.button(if all { "Reel is your default player" } else { "Default player" }, if all { "Change" } else { "Make it Reel" }) {
            if !a.registered {
                let _ = crate::system::register(&crate::system::exe());
                a.registered = crate::system::is_registered();
            }
            crate::system::default_apps();
        }
        g.label("Opens in Reel", 440.0);
        for (i, e) in crate::system::COMMON.iter().rev().enumerate() {
            let r = Rect::from_min_size(pos2(g.r.max.x - 24.0 - 52.0 * (i + 1) as f32, g.y + ROW / 2.0 - 16.0), vec2(48.0, 32.0));
            let on = ours.contains(e);
            let have = a.items.iter().find(|i| i.path.to_lowercase().ends_with(&format!(".{e}"))).map(|i| i.path.clone());
            let t = touch(g.ui, r, ("type", i), e);
            g.ui.painter().rect_filled(r.expand(1.5 * t.hover - 2.0 * t.press), 16.0, g.ink.a(if on { 0.30 } else { 0.08 + 0.09 * t.hover.clamp(0.0, 1.0) }));
            text(g.ui.painter(), r.center(), Align2::CENTER_CENTER, &e.to_uppercase(), 12.0, 700, g.ink.a(if on { 1.0 } else { 0.7 }));
            if t.r.clicked() {
                match have {
                    Some(p) => crate::system::choose_for(&p),
                    None => crate::system::default_apps(),
                }
            }
        }
        g.y += ROW;
        if g.button("\u{201c}Open with\u{201d} menu", if a.registered { "Repair" } else { "Add Reel" }) {
            let r = crate::system::register(&crate::system::exe());
            a.registered = crate::system::is_registered();
            a.say(match r {
                Ok(_) => "Reel is in \u{201c}Open with\u{201d}".to_string(),
                Err(e) => format!("Windows refused: {e}"),
            });
        }
        if g.switch("Start with Windows", &mut a.cfg.autostart) {
            crate::system::autostart(a.cfg.autostart);
            if a.cfg.autostart {
                crate::system::start_agent();
            }
        }
    });

    let list = [
        ("Space or K", "Play and pause"),
        ("\u{2190} \u{2192}", "5 seconds, with Shift a minute"),
        ("J L", "Skip back and forward"),
        ("\u{2191} \u{2193}", "Volume"),
        ("F", "Full screen"),
        ("[ ] Backspace", "Slower, faster, normal"),
        (", .", "Frame by frame"),
        ("C", "Captions or lyrics"),
        ("V", "Next captions"),
        ("G H", "Captions earlier or later"),
        ("R", "Loop a section"),
        ("S", "Save this frame"),
        ("I", "Mini player"),
        ("T", "Always on top"),
        ("A", "Shape of the picture"),
        ("N P", "Next and previous"),
        ("0 to 9", "Jump to a tenth"),
        ("Tab", "Details"),
        ("Ctrl F", "Search"),
    ];
    group(a, ui, "Keys", (list.len() as f32 / 2.0).ceil() * 34.0 / ROW + 0.2, |_, g| {
        let half = g.r.width() / 2.0;
        for (i, (k, d)) in list.iter().enumerate() {
            let p = pos2(g.r.min.x + 26.0 + half * (i % 2) as f32, g.y + 22.0 + 34.0 * (i / 2) as f32);
            line(g.ui.painter(), p, Align2::LEFT_CENTER, k, 13.5, 700, g.ink.full(), 116.0);
            line(g.ui.painter(), p + vec2(122.0, 0.0), Align2::LEFT_CENTER, d, 13.5, 500, g.ink.dim(), half - 150.0);
        }
    });

    ui.add_space(20.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), 50.0), Sense::hover());
    let ink = page_ink(a);
    text(ui.painter(), r.center() - vec2(44.0, 0.0), Align2::CENTER_CENTER, &format!("Reel {}", env!("CARGO_PKG_VERSION")), 13.0, 500, fade(ink, 0.7));
    let b = Rect::from_center_size(r.center() + vec2(44.0, 0.0), vec2(94.0, 30.0));
    if row(ui, b, Ink(1.0 - a.theme().room.dark, 0.85), "licences", "Licences", "", false, "")
        && let Some(f) = crate::system::exe().parent().map(|d| d.join("LICENSES.txt")).filter(|f| f.exists())
    {
        crate::system::shell_open(&f.to_string_lossy());
    }
}

/// The first start: the name, and which look to wear. Everything behind it changes as you choose.
pub fn first(a: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let full = ctx.content_rect();
    a.room(ui, None, 0.02, 1.0);
    a.drag_strip(ui, Rect::from_min_size(full.min, vec2(full.width(), 44.0)), "strip");
    let now = ctx.time();
    let born = ctx.data_mut(|d| *d.get_temp_mut_or(Id::unique("welcomeborn"), now));
    let age = (now - born) as f32;
    let part = |from: f32| {
        let k = ((age - from) / 0.55).clamp(0.0, 1.0);
        1.0 - (1.0 - k).powi(3)
    };
    if age < 1.8 {
        ctx.request_repaint();
    }
    let ink = a.theme().ink;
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
    ui.painter().image(logo, Rect::from_center_size(pos2(x, y + 48.0 + 40.0 * (1.0 - part(0.35))), Vec2::splat(96.0 * (0.8 + 0.2 * k))), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), fade(Color32::WHITE, k));
    y += 96.0;
    let k = part(0.35);
    text(ui.painter(), pos2(x, y + 40.0 + 12.0 * (1.0 - k)), Align2::CENTER_CENTER, "Reel", 46.0, 700, fade(ink, k));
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
        let fg = if a.dark() { Color32::from_rgb(20, 18, 28) } else { Color32::WHITE };
        if solid(&c, b, "welcomego", "", "Start", fg, a.theme().accent) || ctx.input(|i| i.key_pressed(Key::Enter)) && age > 0.8 {
            a.cfg.dressed = true;
            a.save_cfg();
        }
    }
    let ink = Glass::clear(vec![crate::app::corner_drop(full)]).paint(ui.painter(), &a.fx, "top");
    a.window_buttons(ui, full, ink, "first");
}
fn logo(ctx: &egui::Context) -> egui::TextureHandle {
    let i = image::load_from_memory(include_bytes!("../assets/icon-512.png")).map(|i| i.into_rgba8()).unwrap_or_default();
    let i = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i);
    ctx.load_texture("logo", i, egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR })
}
