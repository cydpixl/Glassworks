//! Library pages: home, shelves, details, search, and the glass that floats over them.
use crate::app::{App, CORNER, Page, Pick, Sheet, corner_drop, page_ink};
use crate::db::Item;
use crate::glass::{Drop, Glass, Ink, spring};
use crate::ui::*;
use eframe::egui::{self, Align2, Color32, Id, Key, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};

const TABS: [(Page, &str, &str); 5] = [(Page::Home, "Home", ic::HOUSE), (Page::Movies, "Movies", ic::FILM_SLATE), (Page::Shows, "Shows", ic::TELEVISION), (Page::Music, "Music", ic::MUSIC_NOTES), (Page::Clips, "Clips", ic::FILM_STRIP)];
const SIDE: f32 = 36.0;

pub fn show(a: &mut App, ui: &mut Ui) {
    let full = ui.max_rect();
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique("cardsize"), a.cfg.cards));
    // full strength in an empty room, a murmur behind a page of titles
    let show = if a.items.is_empty() && a.page == Page::Home { 1.0 } else { 0.6 };
    a.room(ui, None, if a.player.paused || !a.player.active { 0.0 } else { 0.02 }, show);
    a.drag_strip(ui, Rect::from_min_size(full.min, vec2(full.width(), 78.0)), "strip");

    let key = if a.search.trim().is_empty() { format!("{:?}", a.page) } else { "search".into() };
    // pages slide up into place
    if ui.ctx().data(|d| d.get_temp::<String>(Id::unique("last")).as_deref() != Some(&key)) {
        ui.ctx().data_mut(|d| d.insert_temp(Id::unique("last"), key.clone()));
        // the very first page is simply there
        if ui.ctx().cumulative_frame_nr() > 3 {
            crate::glass::spring_reset(ui.ctx(), Id::unique(("enter", key.clone())), 1.0);
        }
    }
    let k = spring(ui.ctx(), Id::unique(("enter", key.clone())), 0.0, 240.0, 26.0);
    // the bar stays below the glass at the top, clear of the window buttons
    let bar = Rect::from_min_max(pos2(full.min.x, full.min.y + 84.0), pos2(full.max.x, full.max.y - 14.0));
    egui::ScrollArea::vertical().scroll_bar_rect(bar).id_salt(&key).auto_shrink([false, false]).show_viewport(ui, |ui, _| {
        ui.set_width(full.width());
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut hot = None;
        ui.add_space((k * 16.0).max(0.0));
        if !a.search.trim().is_empty() {
            page_search(a, ui, &mut hot);
        } else {
            match a.page.clone() {
                Page::Home => page_home(a, ui, &mut hot),
                Page::Movies => page_movies(a, ui, &mut hot),
                Page::Shows => page_shows(a, ui),
                Page::Music => page_music(a, ui, &mut hot),
                Page::Clips => page_clips(a, ui, &mut hot),
                Page::Show(s) => page_show(a, ui, &s),
                Page::Album(ar, al) => page_album(a, ui, &ar, &al),
                Page::Artist(n) => page_artist(a, ui, &n),
                Page::Detail(id) => page_detail(a, ui, id),
                Page::Settings => crate::settings::page(a, ui),
            }
        }
        ui.add_space(if a.player.active { 150.0 } else { 70.0 });
        hot_orb(a, ui, hot);
    });
    chrome(a, ui);
    if a.player.active {
        now_bar(a, ui);
    }
    keys(a, ui);
    sheet(a, ui);
    // a file held over the window
    if ui.input(|i| !i.raw.hovered_files.is_empty()) {
        let r = Rect::from_center_size(full.center(), vec2(360.0, 120.0));
        let ink = Glass::sheet(vec![Drop::new(r, 60.0)]).paint(ui.painter(), &a.fx, "dropzone");
        icon(ui.painter(), r.center() - vec2(0.0, 20.0), ic::ARROW_DOWN, 30.0, ink.full(), false);
        text(ui.painter(), r.center() + vec2(0.0, 20.0), Align2::CENTER_CENTER, "Let go to play it", 17.0, 600, ink.full());
    }
}

// ------------------------------------------------------------ floating glass

fn chrome(a: &mut App, ui: &mut Ui) {
    let full = ui.max_rect();
    let ctx = ui.ctx().clone();
    let y = 42.0;
    let wide = full.width() > 1150.0;
    // what the corner takes
    let ww = CORNER - 6.0;
    let tw = if wide { 96.0 } else { 56.0 };
    let h = 48.0;
    // back + wordmark
    let deep = !matches!(a.page, Page::Home | Page::Movies | Page::Shows | Page::Music | Page::Clips) && a.search.is_empty();
    if deep {
        let o = pos2(full.min.x + 46.0, y);
        let t = touch(ui, Rect::from_center_size(o, Vec2::splat(46.0)), "back", "Back");
        let ink = Glass::clear(vec![Drop::orb(o, 23.0 + 2.0 * t.hover - 2.0 * t.press).lift(t.hover)]).paint(ui.painter(), &a.fx, "back");
        icon(ui.painter(), o, ic::CARET_LEFT, 20.0, ink.full(), false);
        if t.r.clicked() {
            go_back(a);
        }
    } else if full.width() > 760.0 {
        let r = Rect::from_min_size(pos2(full.min.x + 22.0, y - 22.0), vec2(118.0, 44.0));
        let mut g = Glass::clear(vec![Drop::pill(r)]);
        (g.calm, g.blur) = (0.55, 1.4);
        let ink = g.paint(ui.painter(), &a.fx, "word");
        text(ui.painter(), r.center(), Align2::CENTER_CENTER, "Reel", 19.0, 700, ink.full());
    }

    // tabs, with a lens that slides over them
    let mid = if full.width() > 900.0 { full.center().x } else { (full.min.x + 100.0 + tw * 2.5 + 40.0).min(full.center().x) };
    let open = spring(&ctx, Id::unique("search"), if a.searching { 1.0 } else { 0.0 }, 280.0, 25.0);
    let bar = Rect::from_center_size(pos2(mid, y), vec2(tw * 5.0 + 10.0, h));
    // clear of the buttons on the right, search closed
    let bar = bar.translate(vec2(-(bar.max.x + 14.0 - (full.max.x - 20.0 - ww - 32.0 - 50.0 - 28.0 - 46.0)).max(0.0).min((bar.min.x - full.min.x - if full.width() > 760.0 { 154.0 } else { 84.0 }).max(0.0)), 0.0));
    // the tabs slide over to make room for the search field
    let need = 260.0 - (full.max.x - 20.0 - ww - 32.0 - 50.0 - 28.0 - bar.max.x - 14.0);
    let bar = bar.translate(vec2(-need.max(0.0).min((bar.min.x - full.min.x - 154.0).max(0.0)) * open.clamp(0.0, 1.0), 0.0));
    let slot = |i: usize| Rect::from_min_size(pos2(bar.min.x + 5.0 + tw * i as f32, bar.min.y), vec2(tw, h));
    let cur = TABS.iter().position(|t| t.0 == a.page).or(match a.page {
        Page::Detail(id) => a.item(id).and_then(|i| TABS.iter().position(|t| t.1 == i.shelf())),
        Page::Show(_) => Some(2),
        Page::Album(..) | Page::Artist(_) => Some(3),
        _ => None,
    });
    let cur = if a.search.trim().is_empty() { cur } else { None };
    let mut g = Glass::clear(vec![Drop::pill(bar)]);
    (g.calm, g.blur) = (0.66, 1.8);
    let ink = g.paint(ui.painter(), &a.fx, "nav");
    let drag = sense(ui, bar, "navdrag", "Sections", Sense::drag());
    let mut chosen = None;
    let mut words = vec![];
    for (i, (_, name, glyph)) in TABS.iter().enumerate() {
        let r = slot(i);
        let t = touch(ui, r, ("tab", i), name);
        words.push((r, *name, *glyph, cur == Some(i), t.hover));
        if !wide {
            tooltip(ui, &t.r, name);
        }
        if t.r.clicked() {
            chosen = Some(i);
        }
    }
    let held = drag.r.dragged();
    let to = match drag.r.interact_pointer_pos() {
        Some(m) if held => (m.x - bar.min.x - 5.0 - tw / 2.0).clamp(0.0, tw * 4.0),
        _ => cur.unwrap_or(0) as f32 * tw,
    };
    let x = spring(&ctx, Id::unique("lens"), to, 330.0, 24.0);
    let v = x - spring(&ctx, Id::unique("lens2"), to, 170.0, 24.0);
    let seen = spring(&ctx, Id::unique("lens-a"), if cur.is_some() || held { 1.0 } else { 0.0 }, 260.0, 26.0).clamp(0.0, 1.0);
    let grow = spring(&ctx, Id::unique("lens-g"), if held { 1.0 } else { 0.0 }, 400.0, 22.0);
    let st = (v.abs() * 0.22).min(26.0);
    let lens = Rect::from_center_size(pos2(bar.min.x + 5.0 + x + tw / 2.0, y), vec2(tw - 8.0 + st + grow * 16.0, h - 10.0 - st * 0.18 + grow * 18.0));
    let mut g = Glass::clear(vec![Drop::pill(lens).lift(0.35 + 0.4 * grow)]).alpha(seen);
    (g.bevel, g.thick, g.blur, g.calm, g.shadow) = (13.0, 13.0, 0.0, 0.0, 0.45);
    g.tint = [1.0, 1.0, 1.0, 0.10];
    g.paint(ui.painter(), &a.fx, "lens");
    // the names lie on the lens, not under it
    for (r, name, glyph, on, hover) in words {
        let c = if on { ink.full() } else { ink.a(0.84 + 0.12 * hover.clamp(0.0, 1.0)) };
        if wide {
            text(ui.painter(), r.center(), Align2::CENTER_CENTER, name, 14.5, 600, c);
        } else {
            icon(ui.painter(), r.center(), glyph, 20.0 + hover, c, on);
        }
    }
    if drag.r.drag_stopped()
        && let Some(m) = drag.r.interact_pointer_pos().or(ctx.pointer_latest_pos())
    {
        chosen = Some(((m.x - bar.min.x - 5.0 - tw / 2.0) / tw).round().clamp(0.0, 4.0) as usize);
    }
    if let Some(i) = chosen {
        a.go(TABS[i].0.clone());
    }

    // window buttons, settings, add, search: one body of glass
    let rx = full.max.x - 20.0;
    let gear = pos2(rx - ww - 32.0, y);
    let plus = pos2(gear.x - 50.0, y);
    let room = (plus.x - 28.0 - bar.max.x - 14.0).clamp(46.0, 260.0);
    let over = room < 150.0; // no space beside the tabs: open over them
    let sw = 46.0 + (if over { 230.0 } else { room } - 46.0) * open;
    let find = Rect::from_min_max(pos2(plus.x - 28.0 - sw, y - 22.0), pos2(plus.x - 28.0, y + 22.0));
    let mut knobs = vec![corner_drop(full), Drop::orb(gear, 22.0), Drop::orb(plus, 22.0), Drop::pill(find)];
    let tg = touch(ui, Rect::from_center_size(gear, Vec2::splat(44.0)), "gear", "Settings");
    let tp = touch(ui, Rect::from_center_size(plus, Vec2::splat(44.0)), "plus", "Open or add");
    let tf = if a.searching { None } else { Some(touch(ui, find, "find", "Search")) };
    knobs[1] = Drop::orb(gear, 22.0 + 2.5 * tg.hover - 2.0 * tg.press).lift(tg.hover);
    knobs[2] = Drop::orb(plus, 22.0 + 2.5 * tp.hover - 2.0 * tp.press).lift(tp.hover);
    if let Some(t) = &tf {
        knobs[3] = Drop::pill(find.expand(2.5 * t.hover - 2.0 * t.press)).lift(t.hover);
    }
    let ink = Glass::clear(knobs).merge(20.0).paint(ui.painter(), &a.fx, "tools");
    let p = ui.painter();
    icon(p, gear, ic::GEAR_SIX, 20.0, ink.full(), a.page == Page::Settings);
    icon(p, plus, ic::PLUS, 20.0, ink.full(), false);
    icon(p, pos2(find.min.x + 23.0, y), ic::MAGNIFYING_GLASS, 19.0, ink.full(), false);
    tooltip(ui, &tg.r, "Settings");
    tooltip(ui, &tp.r, "Open or add");
    if let Some(t) = &tf {
        tooltip(ui, &t.r, "Search");
        if t.r.clicked() {
            a.searching = true;
            ctx.memory_mut(|m| m.request_focus(Id::unique("searchbox")));
        }
    } else {
        let r = Rect::from_min_max(pos2(find.min.x + 42.0, y - 12.0), pos2(find.max.x - 14.0, y + 12.0));
        let e = field(ui, r, "searchbox", &mut a.search, "Search your library", ink);
        if e.lost_focus() && a.search.trim().is_empty() {
            a.searching = false;
        }
    }
    if tg.r.clicked() {
        a.go(Page::Settings);
    }
    if tp.r.clicked() {
        crate::glass::spring_reset(&ctx, Id::unique(("grow", "add")), 0.0);
        a.sheet = Sheet::Add;
    }
    a.window_buttons(ui, full, ink, "lib");
}

pub fn field(ui: &mut Ui, r: Rect, id: &str, s: &mut String, hint: &str, ink: Ink) -> egui::Response {
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(id));
    c.visuals_mut().override_text_color = None;
    c.visuals_mut().text_cursor.stroke.color = ink.full();
    if s.is_empty() {
        line(ui.painter(), pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, hint, 14.5, 500, ink.a(0.62), r.width());
    }
    c.put(r, egui::TextEdit::singleline(s).id(Id::unique(id)).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).font(font(500, 14.5)).text_color(ink.full()).desired_width(r.width()).align(Align2::LEFT_CENTER))
}

fn go_back(a: &mut App) {
    a.page = a.back.pop().unwrap_or(Page::Home);
}

fn keys(a: &mut App, ui: &Ui) {
    let ctx = ui.ctx().clone();
    let typing = ctx.text_edit_focused();
    let (esc, find, open, url, space, alt_left) = ctx.input(|i| {
        let c = i.modifiers.command;
        (i.key_pressed(Key::Escape), c && i.key_pressed(Key::F), c && i.key_pressed(Key::O), c && i.key_pressed(Key::U), i.key_pressed(Key::Space), i.modifiers.alt && i.key_pressed(Key::ArrowLeft) || i.pointer.button_pressed(egui::PointerButton::Extra1))
    });
    if esc {
        if !matches!(a.sheet, Sheet::None) {
            a.sheet = Sheet::None;
        } else if a.searching {
            a.searching = false;
            a.search.clear();
        } else if !a.back.is_empty() {
            go_back(a);
        } else if a.fullscreen {
            a.set_fullscreen(&ctx, false);
        }
    }
    if ctx.input(|i| i.key_pressed(Key::F11)) {
        let on = !a.fullscreen;
        a.set_fullscreen(&ctx, on);
    }
    if find {
        a.searching = true;
        ctx.memory_mut(|m| m.request_focus(Id::unique("searchbox")));
    }
    if open {
        a.pick(&ctx, Pick::Play);
    }
    if url {
        a.sheet = Sheet::Url(String::new());
        ctx.memory_mut(|m| m.request_focus(Id::unique("url")));
    }
    if alt_left && !typing {
        go_back(a);
    }
    if space && !typing && a.player.active && ctx.memory(|m| m.focused().is_none()) {
        a.player.toggle();
    }
}

/// What is playing, kept within reach while browsing.
fn now_bar(a: &mut App, ui: &Ui) {
    let full = ui.max_rect();
    let w = (full.width() - 48.0).min(640.0);
    let r = Rect::from_center_size(pos2(full.center().x, full.max.y - 58.0), vec2(w, 72.0));
    let t = touch(ui, r, "nowbar", "Back to the player");
    let mut g = Glass::clear(vec![Drop::pill(r.expand(1.5 * t.hover)).lift(0.3 * t.hover)]);
    (g.calm, g.blur) = (0.72, 2.2);
    let ink = g.paint(ui.painter(), &a.fx, "nowbar");
    let art = Rect::from_min_size(r.min + vec2(12.0, 12.0), vec2(if a.player.has_video { 85.0 } else { 48.0 }, 48.0));
    let (title, sub) = a.now_title();
    let pic = a.playing_item().map(|i| i.art().to_string()).unwrap_or_default();
    ui.painter().rect_filled(art, 24.0, ink.a(0.14));
    if a.player.has_video && a.player.loaded {
        crate::stage::pip(a, ui, art, 24.0);
    } else if !a.pics.cover(ui.painter(), art, 24.0, &pic, Color32::WHITE) {
        icon(ui.painter(), art.center(), if a.player.has_video { ic::FILM_STRIP } else { ic::MUSIC_NOTES }, 22.0, ink.full(), true);
    }
    let x = art.max.x + 14.0;
    line(ui.painter(), pos2(x, r.min.y + 26.0), Align2::LEFT_CENTER, &title, 14.5, 600, ink.full(), r.max.x - x - 190.0);
    let when = format!("{} / {}", clock(a.player.pos), clock(a.player.dur));
    line(ui.painter(), pos2(x, r.min.y + 45.0), Align2::LEFT_CENTER, &if sub.is_empty() { when } else { format!("{sub}  {when}") }, 12.5, 500, ink.dim(), r.max.x - x - 190.0);
    let bar = Rect::from_min_max(pos2(r.min.x + 36.0, r.max.y - 5.5), pos2(r.max.x - 36.0, r.max.y - 3.0));
    let k = (a.player.pos / a.player.dur.max(0.1)) as f32;
    ui.painter().rect_filled(bar, 1.2, ink.a(0.18));
    ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * k.clamp(0.0, 1.0), bar.height())), 1.2, ink.a(0.85));
    let c = |n: f32| pos2(r.max.x - 36.0 - 40.0 * n, r.center().y);
    let ctx = ui.ctx().clone();
    if icon_button(ui, c(3.0), 20.0, ic::SKIP_BACK, ink, "nb0", "Previous", false).r.clicked() {
        a.step(&ctx, -1);
        a.watching = false;
    } else if icon_button(ui, c(2.0), 22.0, if a.player.paused { ic::PLAY } else { ic::PAUSE }, ink, "nb1", "Play or pause", false).r.clicked() {
        a.player.toggle();
    } else if icon_button(ui, c(1.0), 20.0, ic::SKIP_FORWARD, ink, "nb2", "Next", false).r.clicked() {
        a.step(&ctx, 1);
        a.watching = false;
    } else if icon_button(ui, c(0.0), 18.0, ic::X, ink, "nb3", "Stop", false).r.clicked() {
        a.close_media(&ctx);
    } else if t.r.clicked() {
        a.watching = true;
        a.stage.wake(&ctx);
    }
}

// ------------------------------------------------------------ cards

type Hot = Option<(Pos2, f32, Item)>;
/// The play drop that surfaces on whichever card is under the pointer.
fn hot_orb(a: &mut App, ui: &Ui, hot: Hot) {
    let Some((c, k, i)) = hot else { return };
    let t = touch(ui, Rect::from_center_size(c, Vec2::splat(52.0)), ("orb", i.id), "Play");
    let ink = Glass::clear(vec![Drop::orb(c, (25.0 * k + 3.0 * t.hover - 2.0 * t.press).max(1.0)).lift(t.hover)]).alpha(k.clamp(0.0, 1.0)).paint(ui.painter(), &a.fx, "orb");
    icon(ui.painter(), c + vec2(1.5, 0.0), ic::PLAY, 21.0 * k.clamp(0.0, 1.0) + 0.1, ink.full(), true);
    if t.r.clicked() {
        let ctx = ui.ctx().clone();
        a.play_item(&ctx, &i);
    }
}
#[allow(clippy::too_many_arguments)]
fn card(a: &mut App, ui: &Ui, r: Rect, i: &Item, art: &str, title: &str, sub: &str, hot: &mut Hot) -> egui::Response {
    let t = touch(ui, Rect::from_min_max(r.min, pos2(r.max.x, r.max.y + 44.0)), ("card", i.id, art), title);
    if !ui.is_rect_visible(r.expand(60.0)) {
        return t.r;
    }
    let ink = page_ink(a);
    let rr = r.expand(4.0 * t.hover - 3.0 * t.press);
    let p = ui.painter();
    shadow(p, rr, 16.0, t.hover.clamp(0.0, 1.0));
    p.rect_filled(rr, 16.0, tile(&i.title, a.theme().room.dark > 0.5));
    if !a.pics.cover(p, rr, 16.0, art, Color32::WHITE) {
        icon(p, rr.center(), kind_icon(&i.kind), 34.0, Color32::from_white_alpha(170), true);
    }
    if !i.platform.is_empty() {
        let g = p.layout_no_wrap(i.platform.clone(), font(600, 11.5), Color32::WHITE);
        let b = Rect::from_min_size(rr.min + vec2(9.0, 9.0), g.size() + vec2(16.0, 8.0));
        p.rect_filled(b, 11.0, Color32::from_black_alpha(150));
        p.galley(b.min + vec2(8.0, 4.0), g, Color32::WHITE);
    }
    if i.progress() > 0.01 && !i.finished && i.kind != "song" {
        let b = Rect::from_min_max(pos2(rr.min.x + 12.0, rr.max.y - 14.0), pos2(rr.max.x - 12.0, rr.max.y - 10.0));
        p.rect_filled(b, 2.0, Color32::from_black_alpha(110));
        p.rect_filled(Rect::from_min_size(b.min, vec2(b.width() * i.progress(), 4.0)), 2.0, Color32::WHITE);
    }
    line(p, pos2(r.min.x + 2.0, r.max.y + 18.0), Align2::LEFT_CENTER, title, 14.0, 600, ink, r.width() - 4.0);
    line(p, pos2(r.min.x + 2.0, r.max.y + 36.0), Align2::LEFT_CENTER, sub, 12.5, 500, fade(ink, 0.78), r.width() - 4.0);
    if t.hover > 0.05 && (t.r.hovered() || hot.is_none()) {
        *hot = Some((pos2(rr.max.x - 36.0, rr.max.y - 38.0), t.hover, i.clone()));
    }
    menu_on(a, ui, &t.r, i.id);
    t.r
}
fn menu_on(a: &mut App, ui: &Ui, r: &egui::Response, id: i64) {
    if r.secondary_clicked()
        && let Some(m) = r.interact_pointer_pos().or(ui.ctx().pointer_latest_pos())
    {
        crate::glass::spring_reset(ui.ctx(), Id::unique(("grow", "menu")), 0.0);
        a.sheet = Sheet::Menu(m, id);
    }
}
fn kind_icon(k: &str) -> &'static str {
    match k {
        "movie" => ic::FILM_SLATE,
        "episode" => ic::TELEVISION,
        "song" => ic::MUSIC_NOTES,
        _ => ic::FILM_STRIP,
    }
}
/// A quiet colour for things without a picture, steady per title.
fn tile(s: &str, dark: bool) -> Color32 {
    let h = s.bytes().fold(17u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    egui::ecolor::Hsva::new(h as f32 / 360.0, 0.28, if dark { 0.34 } else { 0.52 }, 1.0).into()
}
/// Lays out cards in columns; `f(index, rect)`.
fn grid(ui: &mut Ui, n: usize, min_w: f32, ratio: f32, mut f: impl FnMut(&mut Ui, usize, Rect)) {
    let min_w = min_w * card_size(ui);
    let w = ui.max_rect().width() - SIDE * 2.0;
    let gap = 22.0;
    let cols = (((w + gap) / (min_w + gap)).floor() as usize).max(1);
    let cw = ((w + gap) / cols as f32 - gap).min(min_w * 1.45);
    let rowh = cw * ratio + 66.0;
    let (r, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), rowh * n.div_ceil(cols) as f32), Sense::hover());
    for i in 0..n {
        let at = r.min + vec2(SIDE + (i % cols) as f32 * (cw + gap), (i / cols) as f32 * rowh);
        f(ui, i, Rect::from_min_size(at, vec2(cw, cw * ratio)));
    }
}
fn card_size(ui: &Ui) -> f32 {
    ui.data(|d| d.get_temp::<f32>(Id::unique("cardsize"))).unwrap_or(1.0).clamp(0.6, 1.8)
}
fn cols_that_fit(ui: &Ui, min_w: f32) -> usize {
    let min_w = min_w * card_size(ui);
    (((ui.max_rect().width() - SIDE * 2.0 + 22.0) / (min_w + 22.0)).floor() as usize).max(1)
}
fn heading(a: &App, ui: &mut Ui, s: &str, side: &str, size: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), size * 1.9), Sense::hover());
    let t = text(ui.painter(), pos2(r.min.x + SIDE, r.center().y), Align2::LEFT_CENTER, s, size, 700, page_ink(a));
    text(ui.painter(), pos2(t.max.x + 12.0, t.max.y - size * 0.22), Align2::LEFT_BOTTOM, side, 13.5, 500, fade(page_ink(a), 0.75));
    r
}

// ------------------------------------------------------------ pages

fn page_home(a: &mut App, ui: &mut Ui, hot: &mut Hot) {
    let ctx = ui.ctx().clone();
    let items = a.items.clone();
    if items.is_empty() {
        return welcome(a, ui);
    }
    let mut going: Vec<&Item> = items.iter().filter(|i| i.progress() > 0.01 && !i.finished && i.kind != "song" && i.duration > 180.0).collect();
    going.sort_by_key(|i| -i.played_at);
    // the feature: what you were watching, else the newest film or episode with a proper picture
    hero(a, ui, &items, &going);
    if !going.is_empty() {
        heading(a, ui, "Keep watching", "", 21.0);
        let n = going.len().min(cols_that_fit(ui, 250.0));
        grid(ui, n, 250.0, 9.0 / 16.0, |ui, k, r| {
            let i = going[k];
            let t = if i.kind == "episode" { &i.show } else { &i.title };
            let s = format!("{} left", long_time((i.duration - i.position).max(60.0)));
            if card(a, ui, r, i, i.still(), t, &s, hot).clicked() {
                a.play_item(&ctx, i);
            }
        });
    }
    for (name, page, test) in [
        ("New movies", Page::Movies, "movie"),
        ("New episodes", Page::Shows, "episode"),
        ("New music", Page::Music, "song"),
        ("New clips", Page::Clips, "clip"),
    ] {
        let list: Vec<&Item> = items.iter().filter(|i| (i.kind == test || test == "clip" && i.kind == "video") && !going.iter().any(|g| g.id == i.id)).take(12).collect();
        if list.is_empty() {
            continue;
        }
        let h = heading(a, ui, name, "", 21.0);
        let all = Rect::from_min_max(pos2(h.max.x - SIDE - 76.0, h.center().y - 16.0), pos2(h.max.x - SIDE, h.center().y + 16.0));
        if row(ui, all, Ink(1.0 - a.theme().room.dark, 1.0), ("all", name), "See all", "", false, "") {
            a.go(page);
        }
        let (w, ratio) = match test {
            "movie" => (168.0, 1.5),
            "episode" => (250.0, 9.0 / 16.0),
            "song" => (168.0, 1.0),
            _ => (190.0, 1.25),
        };
        let n = list.len().min(cols_that_fit(ui, w));
        grid(ui, n, w, ratio, |ui, k, r| {
            let i = list[k];
            let (art, t) = if i.kind == "episode" { (i.still(), &i.show) } else { (i.art(), &i.title) };
            if card(a, ui, r, i, art, t, &i.subline(), hot).clicked() {
                open_item(a, &ctx, i);
            }
        });
    }
}
fn open_item(a: &mut App, ctx: &egui::Context, i: &Item) {
    match i.kind.as_str() {
        "movie" => a.go(Page::Detail(i.id)),
        "episode" => a.go(Page::Show(i.show.clone())),
        _ => a.play_item(ctx, i),
    }
}
fn ink_flip(i: Ink) -> Color32 {
    Ink(1.0 - i.0, i.1).full()
}
/// The big moving front page: what you were watching, then what is new, one after another.
fn hero(a: &mut App, ui: &mut Ui, items: &[Item], going: &[&Item]) {
    let ctx = ui.ctx().clone();
    let mut list: Vec<&Item> = vec![];
    let all = going.iter().copied().chain(items.iter().filter(|i| matches!(i.kind.as_str(), "movie" | "episode"))).filter(|i| !i.backdrop.is_empty());
    for i in all.chain(items.iter().filter(|i| i.kind != "song" && i.width > i.height && !i.thumb.is_empty() && i.backdrop.is_empty()).take(1)) {
        if list.len() < 6 && !list.iter().any(|l| l.id == i.id || i.kind == "episode" && l.show.eq_ignore_ascii_case(&i.show)) {
            list.push(i);
        }
    }
    if list.is_empty() {
        ui.add_space(96.0);
        return;
    }
    let n = list.len();
    let h = (ctx.content_rect().height() * 0.76).clamp(400.0, 900.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), h), Sense::hover());
    // which one is up, and since when
    let id = Id::unique("hero");
    let (mut at, mut since): (usize, f64) = ctx.data(|d| d.get_temp(id)).unwrap_or((0, ctx.time()));
    at = at.min(n - 1);
    let seen = ui.is_rect_visible(r);
    let over = ui.rect_contains_pointer(r);
    if over || !ctx.input(|i| i.focused) && a.dev.is_none() {
        since = since.max(ctx.time() - 5.0);
    }
    if n > 1 && seen && ctx.time() - since > 9.0 {
        (at, since) = ((at + 1) % n, ctx.time());
    }
    ctx.request_repaint_after_secs(1.0);
    if seen {
        for (k, i) in list.iter().enumerate() {
            let al = spring(&ctx, Id::unique(("hero-a", i.id)), if k == at { 1.0 } else { 0.0 }, 26.0, 10.0).clamp(0.0, 1.0);
            if al > 0.004 {
                // a slow push in keeps it alive
                let t = if a.cfg.motion { ((ctx.time() - since) / 14.0).clamp(0.0, 1.0) as f32 } else { 0.0 };
                paint_back(a, ui, r, i.wide_art(), al, 1.0 + 0.045 * if k == at { t } else { 0.7 });
            }
        }
    }
    let i = list[at].clone();
    let (name, sub) = if i.kind == "episode" { (i.show.clone(), i.subline()) } else { (i.title.clone(), [i.subline(), i.genres.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("   ")) };
    let w = (r.width() - SIDE * 2.0).min(560.0);
    let about = !i.overview.is_empty() && h > 460.0;
    let ch = if about { 226.0 } else { 172.0 };
    let c = Rect::from_min_size(pos2(r.min.x + SIDE, r.max.y - ch - 26.0), vec2(w, ch));
    let ink = Glass::sheet(vec![Drop::new(c, 38.0)]).paint(ui.painter(), &a.fx, "star");
    line(ui.painter(), c.min + vec2(28.0, 44.0), Align2::LEFT_CENTER, &name, (36.0 * (w - 56.0) / width(ui.painter(), &name, 36.0, 700).max(1.0)).clamp(23.0, 36.0), 700, ink.full(), w - 56.0);
    line(ui.painter(), c.min + vec2(29.0, 78.0), Align2::LEFT_CENTER, &sub, 14.5, 500, ink.dim(), w - 56.0);
    if about {
        para(ui.painter(), c.min + vec2(29.0, 98.0), Align2::LEFT_TOP, &i.overview, 14.0, 500, ink.a(0.86), w - 58.0, 2);
    }
    let left = i.duration - i.position;
    let label = if i.position > 8.0 { format!("Resume, {} left", long_time(left.max(60.0))) } else { "Play".into() };
    let bw = width(ui.painter(), &label, 15.0, 600) + 66.0;
    let y = c.max.y - 64.0;
    if solid(ui, Rect::from_min_size(pos2(c.min.x + 26.0, y), vec2(bw, 44.0)), "starplay", ic::PLAY, &label, ink_flip(ink), ink.full()) {
        a.play_item(&ctx, &i);
    }
    if row(ui, Rect::from_min_size(pos2(c.min.x + 36.0 + bw, y), vec2(92.0, 44.0)), ink, "starmore", "Details", "", false, "") {
        a.go(if i.kind == "episode" { Page::Show(i.show.clone()) } else { Page::Detail(i.id) });
    }
    // beads to step through them
    if n > 1 {
        let bw = n as f32 * 22.0 + 18.0;
        let b = Rect::from_min_size(pos2(r.max.x - SIDE - bw, c.max.y - 34.0), vec2(bw, 34.0));
        let ink = Glass::clear(vec![Drop::pill(b)]).paint(ui.painter(), &a.fx, "herodots");
        for k in 0..n {
            let p = pos2(b.min.x + 20.0 + 22.0 * k as f32, b.center().y);
            let t = touch(ui, Rect::from_center_size(p, vec2(22.0, 34.0)), ("dot", k), "Show this one");
            let on = spring(&ctx, Id::unique(("dot-on", k)), if k == at { 1.0 } else { 0.0 }, 300.0, 22.0);
            ui.painter().rect_filled(Rect::from_center_size(p, vec2(7.0 + 9.0 * on, 7.0 + 1.5 * t.hover)), 4.0, ink.a(0.45 + 0.5 * on.clamp(0.0, 1.0)));
            if t.r.clicked() {
                (at, since) = (k, ctx.time());
            }
        }
    }
    ctx.data_mut(|d| d.insert_temp(id, (at, since)));
    ui.add_space(6.0);
}
/// Wide picture that dissolves into the room.
fn backdrop(a: &mut App, ui: &mut Ui, art: &str, h: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), h), Sense::hover());
    paint_back(a, ui, r, art, 1.0, 1.0);
    r
}
fn paint_back(a: &mut App, ui: &Ui, r: Rect, art: &str, alpha: f32, zoom: f32) {
    let Some((tex, sz)) = a.pics.get(ui.ctx(), art) else { return };
    let al = alpha * ui.opacity();
    let (ra, ia) = (r.width() / r.height(), sz.x / sz.y);
    let uv = if ia > ra { vec2(ra / ia, 1.0) } else { vec2(1.0, ia / ra) } / zoom;
    // faces sit high in a picture, so crop from the bottom first
    let uv = Rect::from_center_size(pos2(0.5, 0.40f32.max(uv.y / 2.0).min(1.0 - uv.y / 2.0)), uv);
    let mut m = egui::Mesh::with_texture(tex);
    for (y, o) in [(0.0, 1.0), (0.60, 1.0), (0.78, 0.74), (0.91, 0.27), (1.0, 0.0)] {
        let c = Color32::WHITE.gamma_multiply(o * al);
        for x in [0.0, 1.0] {
            m.vertices.push(egui::epaint::Vertex { pos: pos2(r.min.x + r.width() * x, r.min.y + r.height() * y), uv: pos2(uv.min.x + uv.width() * x, uv.min.y + uv.height() * y), color: c });
        }
    }
    for k in 0..4u32 {
        m.add_triangle(k * 2, k * 2 + 1, k * 2 + 2);
        m.add_triangle(k * 2 + 1, k * 2 + 2, k * 2 + 3);
    }
    ui.painter().add(m);
}

fn welcome(a: &mut App, ui: &mut Ui) {
    let full = a_rect(ui);
    let ctx = ui.ctx().clone();
    ui.allocate_exact_size(vec2(full.width(), full.height() - 90.0), Sense::hover());
    let ink = page_ink(a);
    let x = full.min.x + SIDE + (full.width() * 0.05).min(70.0);
    let w = (full.width() * 0.5).clamp(300.0, 520.0);
    let y = full.center().y - 130.0;
    let r = para(ui.painter(), pos2(x, y), Align2::LEFT_TOP, "Drop anything in.\nIt plays.", 50.0, 700, ink, w, 3);
    let y = r.max.y + 28.0;
    if solid(ui, Rect::from_min_size(pos2(x, y), vec2(156.0, 46.0)), "w-open", ic::PLAY, "Play a file", if a.theme().room.dark > 0.5 { Color32::BLACK } else { Color32::WHITE }, ink) {
        a.pick(&ctx, Pick::Play);
    }
    let r2 = Rect::from_min_size(pos2(x + 170.0, y), vec2(170.0, 46.0));
    let t = touch(ui, r2, "w-folder", "Add a folder");
    let gi = Glass::clear(vec![Drop::pill(r2.expand(2.0 * t.hover - 2.0 * t.press)).lift(t.hover)]).paint(ui.painter(), &a.fx, "w-folder");
    icon(ui.painter(), pos2(r2.min.x + 30.0, r2.center().y), ic::FOLDER, 19.0, gi.full(), false);
    text(ui.painter(), pos2(r2.min.x + 48.0, r2.center().y), Align2::LEFT_CENTER, "Add a folder", 14.5, 600, gi.full());
    if t.r.clicked() {
        a.pick(&ctx, Pick::Library);
    }
}
fn a_rect(ui: &Ui) -> Rect {
    ui.ctx().content_rect()
}
fn nothing(a: &App, ui: &mut Ui, title: &str) {
    ui.add_space(40.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), 100.0), Sense::hover());
    text(ui.painter(), r.min + vec2(SIDE, 20.0), Align2::LEFT_CENTER, title, 19.0, 600, page_ink(a));
}

fn page_movies(a: &mut App, ui: &mut Ui, hot: &mut Hot) {
    ui.add_space(92.0);
    let items = a.items.clone();
    let list: Vec<&Item> = items.iter().filter(|i| i.kind == "movie").collect();
    heading(a, ui, "Movies", &count(list.len()), 32.0);
    if list.is_empty() {
        return nothing(a, ui, "No movies yet");
    }
    grid(ui, list.len(), 168.0, 1.5, |ui, k, r| {
        if card(a, ui, r, list[k], list[k].art(), &list[k].title, &list[k].subline(), hot).clicked() {
            a.go(Page::Detail(list[k].id));
        }
    });
}
fn count(n: usize) -> String {
    if n == 0 { String::new() } else { n.to_string() }
}
fn page_shows(a: &mut App, ui: &mut Ui) {
    ui.add_space(92.0);
    let items = a.items.clone();
    let mut shows: Vec<(&str, Vec<&Item>)> = vec![];
    for i in items.iter().filter(|i| i.kind == "episode") {
        match shows.iter_mut().find(|s| s.0.eq_ignore_ascii_case(&i.show)) {
            Some(s) => s.1.push(i),
            None => shows.push((&i.show, vec![i])),
        }
    }
    heading(a, ui, "Shows", &count(shows.len()), 32.0);
    if shows.is_empty() {
        return nothing(a, ui, "No shows yet");
    }
    grid(ui, shows.len(), 168.0, 1.5, |ui, k, r| {
        let (name, eps) = &shows[k];
        let best = eps.iter().find(|e| !e.poster.is_empty()).unwrap_or(&eps[0]);
        let sub = format!("{} episode{}", eps.len(), if eps.len() == 1 { "" } else { "s" });
        if card(a, ui, r, best, best.art(), name, &sub, &mut None).clicked() {
            a.go(Page::Show(name.to_string()));
        }
    });
}
fn page_show(a: &mut App, ui: &mut Ui, show: &str) {
    let items = a.items.clone();
    let ctx = ui.ctx().clone();
    let mut eps: Vec<&Item> = items.iter().filter(|i| i.kind == "episode" && i.show.eq_ignore_ascii_case(show)).collect();
    eps.sort_by_key(|e| (e.season, e.episode));
    let Some(first) = eps.first() else {
        a.page = Page::Shows;
        return;
    };
    let art = eps.iter().find(|e| !e.backdrop.is_empty()).map(|e| e.backdrop.clone()).unwrap_or(first.wide_art().into());
    let r = backdrop(a, ui, &art, (a_rect(ui).height() * 0.66).max(400.0));
    let next = eps.iter().find(|e| !e.finished).unwrap_or(first);
    let w = (r.width() - SIDE * 2.0).min(440.0);
    let c = Rect::from_min_size(pos2(r.min.x + SIDE, r.max.y - 150.0), vec2(w, 140.0));
    let ink = Glass::sheet(vec![Drop::new(c, 34.0)]).paint(ui.painter(), &a.fx, "showcard");
    line(ui.painter(), c.min + vec2(26.0, 38.0), Align2::LEFT_CENTER, show, 27.0, 700, ink.full(), w - 52.0);
    line(ui.painter(), c.min + vec2(26.0, 64.0), Align2::LEFT_CENTER, &first.genres, 13.5, 500, ink.dim(), w - 52.0);
    let label = format!("{} S{:02}E{:02}", if next.position > 8.0 { "Resume" } else { "Play" }, next.season, next.episode);
    if solid(ui, Rect::from_min_size(pos2(c.min.x + 24.0, c.max.y - 56.0), vec2(176.0, 38.0)), "showplay", ic::PLAY, &label, ink_flip(ink), ink.full()) {
        a.play_item(&ctx, next);
    }
    let ink = page_ink(a);
    let mut season = -1;
    for e in &eps {
        if e.season != season {
            season = e.season;
            heading(a, ui, &format!("Season {season}"), "", 20.0);
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), 104.0), Sense::hover());
        if !ui.is_rect_visible(r) {
            continue;
        }
        let r = r.shrink2(vec2(SIDE - 12.0, 3.0));
        let t = touch(ui, r, ("ep", e.id), &e.title);
        ui.painter().rect_filled(r, 20.0, fade(ink, 0.09 * t.hover.clamp(0.0, 1.0)));
        let th = Rect::from_min_size(r.min + vec2(12.0, 8.0), vec2(146.0, 82.0));
        ui.painter().rect_filled(th, 12.0, tile(&e.show, a.theme().room.dark > 0.5));
        a.pics.cover(ui.painter(), th, 12.0, e.still(), Color32::WHITE);
        if e.progress() > 0.01 && !e.finished {
            ui.painter().rect_filled(Rect::from_min_size(pos2(th.min.x + 8.0, th.max.y - 9.0), vec2((th.width() - 16.0) * e.progress(), 3.0)), 1.5, Color32::WHITE);
        }
        let x = th.max.x + 18.0;
        let tw = r.max.x - x - 110.0;
        line(ui.painter(), pos2(x, r.min.y + 22.0), Align2::LEFT_CENTER, &format!("{}. {}", e.episode, if e.title.is_empty() { "Episode" } else { &e.title }), 15.5, 600, ink, tw);
        para(ui.painter(), pos2(x, r.min.y + 38.0), Align2::LEFT_TOP, &e.overview, 13.0, 500, fade(ink, 0.8), tw.min(720.0), 3);
        text(ui.painter(), pos2(r.max.x - 20.0, r.min.y + 22.0), Align2::RIGHT_CENTER, &long_time(e.duration), 13.0, 500, fade(ink, 0.8));
        if e.finished {
            icon(ui.painter(), pos2(r.max.x - 28.0, r.min.y + 48.0), ic::CHECK_CIRCLE, 18.0, fade(ink, 0.8), true);
        }
        if t.r.clicked() {
            a.play_item(&ctx, e);
        }
        menu_on(a, ui, &t.r, e.id);
    }
}
/// Albums, the ones with the newest songs first.
fn albums<'a>(songs: &[&'a Item]) -> Vec<(&'a Item, usize)> {
    let mut all: Vec<(&Item, usize)> = vec![];
    let mut at: std::collections::HashMap<String, usize> = Default::default();
    for s in songs.iter().filter(|s| !s.album.is_empty()) {
        match at.get(&s.album_key()) {
            Some(i) => {
                all[*i].1 += 1;
                if all[*i].0.art().is_empty() {
                    all[*i].0 = s;
                }
            }
            None => {
                at.insert(s.album_key(), all.len());
                all.push((s, 1));
            }
        }
    }
    all
}
fn album_cards(a: &mut App, ui: &mut Ui, list: &[(&Item, usize)]) {
    grid(ui, list.len(), 168.0, 1.0, |ui, k, r| {
        let s = list[k].0;
        if card(a, ui, r, s, s.art(), &s.album, lead(&s.artist), &mut None).clicked() {
            a.go(Page::Album(lead(&s.artist).into(), s.album.clone()));
        }
    });
}
fn page_music(a: &mut App, ui: &mut Ui, hot: &mut Hot) {
    let _ = hot;
    ui.add_space(92.0);
    let items = a.items.clone();
    let mut songs: Vec<&Item> = items.iter().filter(|i| i.kind == "song").collect();
    let h = heading(a, ui, "Music", "", 32.0);
    if songs.is_empty() {
        return nothing(a, ui, "No music yet");
    }
    let ctx = ui.ctx().clone();
    let ink = Ink(1.0 - a.theme().room.dark, 1.0);
    // which way to look at it, and shuffle, at the right of the title
    let mut x = h.max.x - SIDE;
    let c = pos2(x - 20.0, h.center().y);
    if icon_button(ui, c, 20.0, ic::SHUFFLE, ink, "shuffleall", "Shuffle", false).r.clicked() {
        shuffle(a, &ctx, &songs);
    }
    x -= 50.0;
    let views = ["Songs", "Albums", "Artists"];
    let now = views.iter().position(|v| *v == a.cfg.music_view).unwrap_or(0);
    for (i, v) in views.iter().enumerate().rev() {
        let w = width(ui.painter(), v, 14.0, 600) + 34.0;
        x -= w;
        if row(ui, Rect::from_min_size(pos2(x, h.center().y - 17.0), vec2(w - 4.0, 34.0)), ink, ("mview", i), v, "", now == i, "") {
            a.cfg.music_view = v.to_string();
            a.save_cfg();
        }
    }
    let mut all = albums(&songs);
    match now {
        1 => {
            all.sort_by_key(|b| b.0.album.to_lowercase());
            album_cards(a, ui, &all);
        }
        2 => {
            let mut who: Vec<(&str, &Item)> = vec![];
            for s in songs.iter().filter(|s| !s.artist.is_empty()) {
                match who.iter_mut().find(|w| w.0.eq_ignore_ascii_case(lead(&s.artist))) {
                    Some(w) if w.1.art().is_empty() => w.1 = s,
                    Some(_) => {}
                    None => who.push((lead(&s.artist), s)),
                }
            }
            who.sort_by_key(|w| w.0.to_lowercase());
            grid(ui, who.len(), 150.0, 1.0, |ui, k, r| {
                let (name, s) = who[k];
                let t = touch(ui, r, ("artist", name), name);
                if !ui.is_rect_visible(r.expand(50.0)) {
                    return;
                }
                let r2 = r.expand(3.0 * t.hover - 3.0 * t.press);
                shadow(ui.painter(), r2, r2.width() / 2.0, t.hover.clamp(0.0, 1.0));
                ui.painter().rect_filled(r2, r2.width() / 2.0, tile(name, a.dark()));
                if !a.pics.cover(ui.painter(), r2, r2.width() / 2.0, s.art(), Color32::WHITE) {
                    icon(ui.painter(), r2.center(), ic::USER, r.width() * 0.3, Color32::from_white_alpha(180), true);
                }
                line(ui.painter(), pos2(r.center().x, r.max.y + 20.0), Align2::CENTER_CENTER, name, 14.0, 600, page_ink(a), r.width());
                if t.r.clicked() {
                    a.go(Page::Artist(name.into()));
                }
            });
        }
        _ => {
            if all.len() > 2 {
                heading(a, ui, "Recently added", "", 21.0);
                let n = all.len().min(cols_that_fit(ui, 168.0));
                album_cards(a, ui, &all[..n]);
                heading(a, ui, "Songs", "", 21.0);
            }
            songs.sort_by_key(|s| -s.added_at);
            songs_grid(a, ui, &songs);
        }
    }
}
fn shuffle(a: &mut App, ctx: &egui::Context, list: &[&Item]) {
    let mut v: Vec<String> = list.iter().map(|i| i.path.clone()).collect();
    let mut s = crate::db::now() as u64 ^ 0x9E37_79B9_7F4A_7C15 ^ (ctx.time() * 1e6) as u64;
    for i in (1..v.len()).rev() {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        v.swap(i, (s % (i as u64 + 1)) as usize);
    }
    a.play_list(ctx, v, 0);
}
fn lead(artist: &str) -> &str {
    artist.split([',', '&']).next().unwrap_or(artist).trim()
}
/// Play and shuffle, side by side.
fn play_two(a: &mut App, ui: &Ui, at: Pos2, list: &[&Item]) {
    let ctx = ui.ctx().clone();
    let (fg, bg) = (if a.dark() { Color32::from_rgb(18, 16, 24) } else { Color32::WHITE }, a.theme().accent);
    if solid(ui, Rect::from_min_size(at, vec2(124.0, 42.0)), "listplay", ic::PLAY, "Play", fg, bg) {
        a.play_list(&ctx, list.iter().map(|i| i.path.clone()).collect(), 0);
    }
    if solid(ui, Rect::from_min_size(at + vec2(136.0, 0.0), vec2(136.0, 42.0)), "listshuffle", ic::SHUFFLE, "Shuffle", fg, bg) {
        shuffle(a, &ctx, list);
    }
}
fn page_artist(a: &mut App, ui: &mut Ui, name: &str) {
    let items = a.items.clone();
    let songs: Vec<&Item> = items.iter().filter(|i| i.kind == "song" && lead(&i.artist).eq_ignore_ascii_case(name)).collect();
    if songs.is_empty() {
        a.page = Page::Music;
        return;
    }
    ui.add_space(100.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), 150.0), Sense::hover());
    let pic = Rect::from_min_size(r.min + vec2(SIDE, 0.0), Vec2::splat(130.0));
    ui.painter().rect_filled(pic, 65.0, tile(name, a.dark()));
    if let Some(s) = songs.iter().find(|s| !s.art().is_empty()) {
        a.pics.cover(ui.painter(), pic, 65.0, s.art(), Color32::WHITE);
    }
    line(ui.painter(), pos2(pic.max.x + 28.0, pic.min.y + 36.0), Align2::LEFT_CENTER, name, 40.0, 700, page_ink(a), r.max.x - pic.max.x - 28.0 - SIDE);
    play_two(a, ui, pos2(pic.max.x + 28.0, pic.min.y + 74.0), &songs);
    let mut all = albums(&songs);
    all.sort_by_key(|b| -b.0.year);
    if !all.is_empty() {
        heading(a, ui, "Albums", "", 21.0);
        album_cards(a, ui, &all);
    }
    heading(a, ui, "Songs", "", 21.0);
    songs_grid(a, ui, &songs);
}
fn page_album(a: &mut App, ui: &mut Ui, artist: &str, album: &str) {
    let key = Item { artist: artist.into(), album: album.into(), ..Default::default() }.album_key();
    let items = a.items.clone();
    let mut list: Vec<&Item> = items.iter().filter(|i| i.kind == "song" && i.album_key() == key).collect();
    list.sort_by(|x, y| crate::player::natural(&x.path, &y.path));
    let Some(f) = list.first() else {
        a.page = Page::Music;
        return;
    };
    ui.add_space(100.0);
    let side = (ui.max_rect().width() * 0.27).clamp(170.0, 280.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), side + 34.0), Sense::hover());
    let art = Rect::from_min_size(r.min + vec2(SIDE, 0.0), Vec2::splat(side));
    shadow(ui.painter(), art, 12.0, 1.0);
    ui.painter().rect_filled(art, 12.0, tile(album, true));
    if !a.pics.cover(ui.painter(), art, 12.0, f.art(), Color32::WHITE) {
        icon(ui.painter(), art.center(), ic::MUSIC_NOTES, side * 0.3, Color32::from_white_alpha(170), true);
    }
    let ink = page_ink(a);
    let x = art.max.x + 34.0;
    let w = r.max.x - x - SIDE;
    let y = art.max.y - 42.0;
    play_two(a, ui, pos2(x, y), &list);
    let about: Vec<String> = [f.genres.clone(), if f.year > 0 { f.year.to_string() } else { String::new() }].into_iter().filter(|s| !s.is_empty()).collect();
    let mut y = y - 24.0;
    if !about.is_empty() {
        line(ui.painter(), pos2(x, y), Align2::LEFT_CENTER, &about.join("  "), 13.5, 500, fade(ink, 0.7), w);
        y -= 26.0;
    }
    let who = Rect::from_min_size(pos2(x, y - 14.0), vec2(width(ui.painter(), artist, 20.0, 500).min(w), 28.0));
    let t = touch(ui, who, "albumartist", artist);
    line(ui.painter(), pos2(x, y), Align2::LEFT_CENTER, artist, 20.0, 500, mix(a.theme().accent, ink, 0.4 * t.hover), w);
    if t.r.clicked() {
        a.go(Page::Artist(artist.into()));
    }
    let mut job = ui.painter().layout(album.into(), font(700, 34.0), ink, w);
    if job.rows.len() > 2 {
        job = ui.painter().layout(album.into(), font(700, 24.0), ink, w);
    }
    ui.painter().galley(pos2(x, y - 20.0 - job.size().y), job, ink);
    // the track list
    let ctx = ui.ctx().clone();
    for (n, i) in list.iter().enumerate() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), 48.0), Sense::hover());
        if !ui.is_rect_visible(r) {
            continue;
        }
        let r = r.shrink2(vec2(SIDE, 0.0));
        let t = touch(ui, r, ("track", i.id), &i.title);
        let on = playing(a, i);
        let c = pos2(r.min.x + 16.0, r.center().y);
        let accent = a.theme().accent;
        if t.hover > 0.4 {
            icon(ui.painter(), c, if on && !a.player.paused { ic::PAUSE } else { ic::PLAY }, 15.0, accent, true);
        } else if on {
            bars(a, ui, c, accent);
        } else {
            text(ui.painter(), c, Align2::CENTER_CENTER, &(n + 1).to_string(), 14.0, 500, fade(ink, 0.6));
        }
        let guest = !i.artist.eq_ignore_ascii_case(artist);
        let tw = r.width() - 130.0;
        let g = line(ui.painter(), pos2(r.min.x + 44.0, r.center().y), Align2::LEFT_CENTER, &i.title, 15.0, if on { 700 } else { 500 }, if on { accent } else { ink }, if guest { tw * 0.6 } else { tw });
        if guest {
            line(ui.painter(), pos2(g.max.x + 14.0, r.center().y), Align2::LEFT_CENTER, &i.artist, 13.0, 500, fade(ink, 0.6), (r.max.x - 70.0 - g.max.x - 14.0).max(20.0));
        }
        text(ui.painter(), pos2(r.max.x - 6.0, r.center().y), Align2::RIGHT_CENTER, &clock(i.duration), 13.5, 500, fade(ink, 0.65));
        ui.painter().hline(r.min.x + 44.0..=r.max.x, r.max.y - 0.5, egui::Stroke::new(1.0, fade(ink, 0.10)));
        if t.r.clicked() {
            if on { a.player.toggle() } else { a.play_list(&ctx, list.iter().map(|i| i.path.clone()).collect(), n) }
        }
        menu_on(a, ui, &t.r, i.id);
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), 60.0), Sense::hover());
    let len: f64 = list.iter().map(|i| i.duration).sum();
    text(ui.painter(), pos2(r.min.x + SIDE, r.center().y), Align2::LEFT_CENTER, &format!("{} song{}, {}", list.len(), if list.len() == 1 { "" } else { "s" }, long_time(len.max(60.0))), 13.0, 500, fade(ink, 0.6));
}
fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
    a.lerp_to_gamma(b, k.clamp(0.0, 1.0))
}
fn playing(a: &App, i: &Item) -> bool {
    a.player.active && a.player.path.eq_ignore_ascii_case(&i.path)
}
/// Three little bars that dance while it plays.
fn bars(a: &App, ui: &Ui, c: Pos2, ink: Color32) {
    let go = !a.player.paused && a.player.loaded;
    let t = ui.ctx().time() as f32;
    for i in 0..3 {
        let h = if go { 5.0 + 8.0 * (0.5 + 0.5 * (t * (6.0 + 1.7 * i as f32) + i as f32 * 1.9).sin()) } else { 4.0 };
        ui.painter().rect_filled(Rect::from_min_max(pos2(c.x - 7.0 + 5.0 * i as f32, c.y + 7.0 - h), pos2(c.x - 4.0 + 5.0 * i as f32, c.y + 7.0)), 1.5, ink);
    }
    if go {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
}
/// Songs side by side in columns: cover, name, artist, and a hairline between them.
fn songs_grid(a: &mut App, ui: &mut Ui, list: &[&Item]) {
    let ink = page_ink(a);
    let accent = a.theme().accent;
    let ctx = ui.ctx().clone();
    let full = ui.max_rect().width() - SIDE * 2.0;
    let gap = 28.0;
    let cols = (((full + gap) / (290.0 + gap)) as usize).clamp(1, 6);
    let cw = (full + gap) / cols as f32 - gap;
    let rh = 60.0;
    let (r, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), rh * list.len().div_ceil(cols) as f32), Sense::hover());
    let seen = ui.clip_rect();
    let first = (((seen.min.y - r.min.y) / rh).floor().max(0.0) as usize) * cols;
    let last = ((((seen.max.y - r.min.y) / rh).ceil().max(0.0) as usize) * cols).min(list.len());
    for (n, i) in list.iter().enumerate().take(last).skip(first) {
        let q = Rect::from_min_size(r.min + vec2(SIDE + (n % cols) as f32 * (cw + gap), (n / cols) as f32 * rh), vec2(cw, rh));
        let t = touch(ui, q, ("song", i.id), &i.title);
        let h = t.hover.clamp(0.0, 1.0);
        let on = playing(a, i);
        let art = Rect::from_center_size(pos2(q.min.x + 24.0, q.center().y), Vec2::splat(46.0));
        let p = ui.painter();
        p.rect_filled(art, 7.0, tile(&i.album, true));
        if !a.pics.cover(p, art, 7.0, i.art(), Color32::WHITE) {
            icon(p, art.center(), ic::MUSIC_NOTES, 19.0, Color32::from_white_alpha(190), true);
        }
        if h > 0.02 || on {
            p.rect_filled(art, 7.0, Color32::from_black_alpha((130.0 * if on { 1.0 } else { h }) as u8));
        }
        if h > 0.4 {
            icon(p, art.center(), if on && !a.player.paused { ic::PAUSE } else { ic::PLAY }, 18.0, Color32::WHITE, true);
        } else if on {
            bars(a, ui, art.center(), Color32::WHITE);
        }
        let x = art.max.x + 13.0;
        let w = q.max.x - x - 46.0;
        line(p, pos2(x, q.center().y - 9.0), Align2::LEFT_CENTER, &i.title, 14.5, 600, if on { accent } else { ink }, w);
        line(p, pos2(x, q.center().y + 10.0), Align2::LEFT_CENTER, &i.artist, 12.5, 500, fade(ink, 0.66), w);
        text(p, pos2(q.max.x, q.center().y), Align2::RIGHT_CENTER, &clock(i.duration), 12.5, 500, fade(ink, 0.55));
        p.hline(x..=q.max.x, q.max.y - 0.5, egui::Stroke::new(1.0, fade(ink, 0.10)));
        if t.r.clicked() {
            if on { a.player.toggle() } else { a.play_list(&ctx, list.iter().map(|i| i.path.clone()).collect(), n) }
        }
        menu_on(a, ui, &t.r, i.id);
    }
}
fn page_clips(a: &mut App, ui: &mut Ui, hot: &mut Hot) {
    ui.add_space(92.0);
    let items = a.items.clone();
    let ctx = ui.ctx().clone();
    let all: Vec<&Item> = items.iter().filter(|i| i.kind == "clip" || i.kind == "video").collect();
    heading(a, ui, "Clips", &count(all.len()), 32.0);
    if all.is_empty() {
        return nothing(a, ui, "No clips yet");
    }
    let mut from: Vec<&str> = vec![];
    for i in &all {
        let p = if i.platform.is_empty() { "Other" } else { i.platform.as_str() };
        if !from.contains(&p) {
            from.push(p);
        }
    }
    if from.len() > 1 {
        let (r, _) = ui.allocate_exact_size(vec2(ui.max_rect().width(), 52.0), Sense::hover());
        let mut x = r.min.x + SIDE - 4.0;
        let ink = Ink(1.0 - a.theme().room.dark, 1.0);
        for f in std::iter::once("All").chain(from) {
            let w = width(ui.painter(), f, 14.0, 600) + 28.0;
            let on = if f == "All" { a.clip_filter.is_empty() } else { a.clip_filter == f };
            if row(ui, Rect::from_min_size(pos2(x, r.min.y + 4.0), vec2(w, 34.0)), ink, ("plat", f), f, "", on, "") {
                a.clip_filter = if f == "All" { String::new() } else { f.into() };
            }
            x += w + 6.0;
        }
    }
    let list: Vec<&Item> = all.into_iter().filter(|i| a.clip_filter.is_empty() || i.platform == a.clip_filter || (a.clip_filter == "Other" && i.platform.is_empty())).collect();
    grid(ui, list.len(), 190.0, 1.25, |ui, k, r| {
        if card(a, ui, r, list[k], list[k].art(), &list[k].title, &list[k].subline(), hot).clicked() {
            a.play_list(&ctx, list.iter().map(|i| i.path.clone()).collect(), k);
            a.player.explicit_queue = false;
        }
    });
}
fn page_search(a: &mut App, ui: &mut Ui, hot: &mut Hot) {
    ui.add_space(92.0);
    let q = a.search.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let items = a.items.clone();
    let ctx = ui.ctx().clone();
    let list: Vec<&Item> = items
        .iter()
        .filter(|i| {
            let hay = format!("{} {} {} {} {} {} {}", i.title, i.show, i.artist, i.album, i.platform, i.handle, i.genres).to_lowercase();
            words.iter().all(|w| hay.contains(w))
        })
        .take(200)
        .collect();
    heading(a, ui, &format!("\u{201c}{}\u{201d}", a.search.trim()), &count(list.len()), 28.0);
    if list.is_empty() {
        return nothing(a, ui, "Nothing by that name");
    }
    grid(ui, list.len(), 168.0, 1.25, |ui, k, r| {
        let i = list[k];
        let t = if i.kind == "episode" { &i.show } else { &i.title };
        if card(a, ui, r, i, i.art(), t, &i.subline(), hot).clicked() {
            open_item(a, &ctx, i);
        }
    });
}
fn page_detail(a: &mut App, ui: &mut Ui, id: i64) {
    let Some(i) = a.item(id) else {
        go_back(a);
        return;
    };
    let ctx = ui.ctx().clone();
    let full = a_rect(ui);
    let r = backdrop(a, ui, i.wide_art(), (full.height() * 0.70).max(420.0));
    let poster = !i.poster.is_empty() && r.width() > 820.0;
    let w = (r.width() - SIDE * 2.0 - if poster { 236.0 } else { 0.0 }).min(640.0);
    let x = r.min.x + SIDE + if poster { 236.0 } else { 0.0 };
    let y = r.max.y - 190.0;
    let gal = ui.painter().layout(i.overview.clone(), font(500, 14.5), Color32::WHITE, w - 56.0);
    let h = 168.0 + if i.overview.is_empty() { 0.0 } else { gal.size().y + 18.0 };
    let c = Rect::from_min_size(pos2(x, y), vec2(w, h));
    ui.allocate_exact_size(vec2(1.0, (h - 160.0).max(if poster { 150.0 } else { 0.0 })), Sense::hover());
    if poster {
        let ph = Rect::from_min_size(pos2(r.min.x + SIDE, y), vec2(212.0, 318.0));
        shadow(ui.painter(), ph, 20.0, 0.8);
        a.pics.cover(ui.painter(), ph, 20.0, &i.poster, Color32::WHITE);
    }
    let ink = Glass::sheet(vec![Drop::new(c, 36.0)]).paint(ui.painter(), &a.fx, "detail");
    let p = ui.painter();
    line(p, c.min + vec2(28.0, 42.0), Align2::LEFT_CENTER, &i.title, 31.0, 700, ink.full(), w - 56.0);
    let res = match i.height.max(i.width * 9 / 16) {
        0 => "",
        ..=500 => "SD",
        501..=800 => "720p",
        801..=1200 => "1080p",
        1201..=1600 => "1440p",
        _ => "4K",
    };
    let bits: Vec<String> = [i.subline(), i.genres.clone(), res.into(), crate::player::codec(&i.codec), size(i.size)].into_iter().filter(|s| !s.trim().is_empty()).collect();
    line(p, c.min + vec2(28.0, 72.0), Align2::LEFT_CENTER, &bits.join("   "), 13.5, 500, ink.dim(), w - 56.0);
    let by = c.min.y + 100.0;
    let label = if i.position > 8.0 { format!("Resume at {}", clock(i.position)) } else { "Play".into() };
    let bw = width(p, &label, 14.5, 600) + 62.0;
    if solid(ui, Rect::from_min_size(pos2(c.min.x + 26.0, by), vec2(bw, 42.0)), "dplay", ic::PLAY, &label, ink_flip(ink), ink.full()) {
        a.play_item(&ctx, &i);
    }
    let mut bx = c.min.x + 36.0 + bw + 22.0;
    for (n, (g, tip)) in [(ic::PENCIL_SIMPLE, "Edit details"), (ic::FOLDER, "Show in folder"), (ic::TRASH, "Remove from library")].into_iter().enumerate() {
        if icon_button(ui, pos2(bx, by + 21.0), 20.0, g, ink, &format!("d{n}"), tip, false).r.clicked() {
            match n {
                0 => a.sheet = Sheet::Edit(Box::new(i.clone())),
                1 => crate::system::reveal(&i.path),
                _ => a.remove(i.id),
            }
        }
        bx += 46.0;
    }
    if !i.overview.is_empty() {
        ui.painter().galley_with_override_text_color(pos2(c.min.x + 28.0, by + 62.0), gal, ink.full());
    }
}
fn size(b: i64) -> String {
    match b {
        0 => String::new(),
        b if b > 1 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b => format!("{} MB", (b >> 20).max(1)),
    }
}

// ------------------------------------------------------------ sheets

fn sheet(a: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let full = a_rect(ui);
    if matches!(a.sheet, Sheet::None) {
        return;
    }
    // a click anywhere else puts it away
    let away = ui.interact(full, Id::unique("away"), Sense::click_and_drag());
    let mut close = away.clicked() || away.secondary_clicked();
    match a.sheet.clone() {
        Sheet::None => {}
        Sheet::Add => {
            let r = Rect::from_min_size(pos2(full.max.x - 20.0 - 280.0 - 60.0, 78.0), vec2(280.0, 4.0 * 44.0 + 20.0));
            let from = Rect::from_center_size(pos2(full.max.x - 214.0, 42.0), Vec2::splat(30.0));
            let (g, k) = a.grow(&ctx, "add", from, r);
            let ink = Glass::sheet(vec![Drop::new(g, 28.0)]).paint(ui.painter(), &a.fx, "sheet").fade_to(k);
            for (n, (gl, l, key)) in [(ic::PLAY, "Play a file", "Ctrl O"), (ic::LINK, "Play an address", "Ctrl U"), (ic::FOLDER, "Add a folder", ""), (ic::DOWNLOAD_SIMPLE, "Look for new files", "")].into_iter().enumerate() {
                if row(ui, Rect::from_min_size(r.min + vec2(10.0, 10.0 + 44.0 * n as f32), vec2(r.width() - 20.0, 42.0)), ink, ("add", n), l, key, false, gl) {
                    close = true;
                    match n {
                        0 => a.pick(&ctx, Pick::Play),
                        1 => {
                            a.sheet = Sheet::Url(String::new());
                            ctx.memory_mut(|m| m.request_focus(Id::unique("url")));
                            return;
                        }
                        2 => a.pick(&ctx, Pick::Library),
                        _ => {
                            a.scan(a.cfg.folders.iter().chain(&a.cfg.watch).map(std::path::PathBuf::from).collect());
                            a.say("Looking through your folders");
                        }
                    }
                }
            }
        }
        Sheet::Menu(at, id) => {
            let Some(i) = a.item(id) else {
                a.sheet = Sheet::None;
                return;
            };
            let list = [(ic::PLAY, "Play"), (ic::QUEUE, "Play next"), (ic::PENCIL_SIMPLE, "Edit details"), (ic::ARROW_COUNTER_CLOCKWISE, if i.finished { "Mark as unwatched" } else { "Mark as watched" }), (ic::FOLDER, "Show in folder"), (ic::TRASH, "Remove from library")];
            let sz = vec2(236.0, list.len() as f32 * 40.0 + 20.0);
            let min = pos2(at.x.min(full.max.x - sz.x - 12.0), at.y.min(full.max.y - sz.y - 12.0));
            let r = Rect::from_min_size(min, sz);
            let (g, k) = a.grow(&ctx, "menu", Rect::from_center_size(at, Vec2::splat(16.0)), r);
            let ink = Glass::sheet(vec![Drop::new(g, 26.0)]).paint(ui.painter(), &a.fx, "sheet").fade_to(k);
            for (n, (gl, l)) in list.into_iter().enumerate() {
                if row(ui, Rect::from_min_size(r.min + vec2(10.0, 10.0 + 40.0 * n as f32), vec2(sz.x - 20.0, 38.0)), ink, ("menu", n), l, "", false, gl) {
                    close = true;
                    match n {
                        0 => a.play_item(&ctx, &i),
                        1 if a.player.active => {
                            let at = (a.player.at + 1).min(a.player.queue.len());
                            a.player.queue.insert(at, i.path.clone());
                            a.player.explicit_queue = true;
                            a.say(format!("{} plays next", i.title));
                        }
                        1 => a.play_item(&ctx, &i),
                        2 => {
                            a.sheet = Sheet::Edit(Box::new(i.clone()));
                            return;
                        }
                        3 => {
                            a.db.progress(&i.path, 0.0, !i.finished);
                            a.reload();
                        }
                        4 => crate::system::reveal(&i.path),
                        _ => a.remove(id),
                    }
                }
            }
        }
        Sheet::Url(mut s) => {
            let r = Rect::from_center_size(full.center() - vec2(0.0, 40.0), vec2((full.width() - 60.0).min(560.0), 128.0));
            let block = ui.interact(r, Id::unique("urlblock"), Sense::click());
            close &= !block.clicked();
            let ink = Glass::sheet(vec![Drop::new(r, 34.0)]).paint(ui.painter(), &a.fx, "sheet");
            let f = Rect::from_min_size(r.min + vec2(20.0, 20.0), vec2(r.width() - 40.0, 42.0));
            ui.painter().rect_filled(f, 21.0, ink.a(0.12));
            field(ui, f.shrink2(vec2(18.0, 9.0)), "url", &mut s, "Paste a link", ink);
            let go = solid(ui, Rect::from_min_size(pos2(r.max.x - 110.0, r.max.y - 54.0), vec2(90.0, 36.0)), "urlgo", ic::PLAY, "Play", ink_flip(ink), ink.full()) || ui.input(|i| i.key_pressed(Key::Enter));
            let ok = ["http://", "https://", "rtsp://", "rtmp://", "ftp://", "udp://", "rtp://", "mms://"].iter().any(|p| s.trim().to_lowercase().starts_with(p));
            if go && ok {
                a.play(&ctx, &[s.trim().to_string()]);
                return;
            } else if go && !s.trim().is_empty() {
                a.say("That does not look like a link");
            }
            a.sheet = Sheet::Url(s);
        }
        Sheet::Edit(mut i) => {
            let ks = [("movie", "Movie"), ("episode", "Episode"), ("song", "Song"), ("clip", "Clip"), ("video", "Other")];
            let mut fields: Vec<(&str, String, u8)> = vec![("Title", i.title.clone(), 0)];
            match i.kind.as_str() {
                "movie" => fields.push(("Year", zero(i.year), 1)),
                "episode" => fields.extend([("Show", i.show.clone(), 2), ("Season", zero(i.season), 3), ("Episode", zero(i.episode), 4)]),
                "song" => fields.extend([("Artist", i.artist.clone(), 5), ("Album", i.album.clone(), 6)]),
                _ => fields.extend([("From", i.platform.clone(), 7), ("Account", i.handle.clone(), 8)]),
            }
            let w = (full.width() - 40.0).min(480.0);
            let r = Rect::from_center_size(full.center(), vec2(w, 178.0 + 52.0 * fields.len() as f32));
            let block = ui.interact(r, Id::unique("editblock"), Sense::click());
            close &= !block.clicked();
            let ink = Glass::sheet(vec![Drop::new(r, 36.0)]).paint(ui.painter(), &a.fx, "sheet");
            text(ui.painter(), r.min + vec2(28.0, 34.0), Align2::LEFT_CENTER, "Edit details", 20.0, 700, ink.full());
            let cw = (w - 40.0) / 5.0;
            for (n, (k, l)) in ks.iter().enumerate() {
                let b = Rect::from_min_size(r.min + vec2(20.0 + cw * n as f32, 60.0), vec2(cw - 4.0, 36.0));
                let on = i.kind == *k;
                let t = touch(ui, b, ("kind", n), l);
                ui.painter().rect_filled(b, 18.0, ink.a(if on { 0.18 } else { 0.08 * t.hover.clamp(0.0, 1.0) }));
                text(ui.painter(), b.center(), Align2::CENTER_CENTER, l, 13.5, if on { 700 } else { 500 }, ink.full());
                if t.r.clicked() {
                    i.kind = k.to_string();
                }
            }
            for (n, (l, v, id)) in fields.iter_mut().enumerate() {
                let y = r.min.y + 110.0 + 52.0 * n as f32;
                text(ui.painter(), pos2(r.min.x + 28.0, y + 21.0), Align2::LEFT_CENTER, l, 13.5, 500, ink.dim());
                let f = Rect::from_min_max(pos2(r.min.x + 104.0, y), pos2(r.max.x - 20.0, y + 42.0));
                ui.painter().rect_filled(f, 21.0, ink.a(0.11));
                field(ui, f.shrink2(vec2(18.0, 9.0)), &format!("edit{id}"), v, "", ink);
                match id {
                    0 => i.title = v.clone(),
                    1 => i.year = v.trim().parse().unwrap_or(0),
                    2 => i.show = v.clone(),
                    3 => i.season = v.trim().parse().unwrap_or(0),
                    4 => i.episode = v.trim().parse().unwrap_or(0),
                    5 => i.artist = v.clone(),
                    6 => i.album = v.clone(),
                    7 => i.platform = v.clone(),
                    _ => i.handle = v.trim_start_matches('@').into(),
                }
            }
            let y = r.max.y - 58.0;
            if solid(ui, Rect::from_min_size(pos2(r.max.x - 110.0, y), vec2(90.0, 40.0)), "esave", "", "Save", ink_flip(ink), ink.full()) {
                let _ = a.db.put(&i);
                a.reload();
                a.sheet = Sheet::None;
                return;
            }
            let lookup = matches!(i.kind.as_str(), "movie" | "episode" | "song") && a.cfg.online;
            if lookup && row(ui, Rect::from_min_size(pos2(r.min.x + 18.0, y), vec2(190.0, 40.0)), ink, "eagain", "Save and look up", "", false, ic::MAGNIFYING_GLASS) {
                a.again(*i);
                a.sheet = Sheet::None;
                return;
            }
            a.sheet = Sheet::Edit(i);
        }
    }
    if close {
        a.sheet = Sheet::None;
    }
}
fn zero(n: i64) -> String {
    if n == 0 { String::new() } else { n.to_string() }
}
