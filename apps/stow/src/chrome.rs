//! Everything made of glass that floats over the pages: rail, top bar, dock, menus, notices.
use crate::app::{Act, App, Item, Menu, Notice, Place, Sheet};
use crate::files::{self, Entry, Group, Kind, Layout, Sort};
use crate::glass::{Drop, Glass, Ink, lerp_rect, spring, spring_reset};
use crate::ui::*;
use eframe::egui::{self, Align2, Color32, Context, Id, Key, Pos2, Rect, Response, Sense, Ui, Vec2, ViewportCommand, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

const M: f32 = 12.0;
pub const TOP: f32 = 66.0;

pub fn show(a: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let full = ctx.content_rect();
    let home = matches!(a.t().place, Place::Home | Place::Settings);
    let ribbon = spring(&ctx, Id::unique("ribbon"), if home { 1.0 } else { 0.6 }, 40.0, 12.0);
    a.room(ui, ribbon);

    let slim = a.cfg.slim || full.width() < 760.0;
    let rail_w = spring(&ctx, Id::unique("railw"), if slim { 58.0 } else { 206.0 }, 300.0, 30.0);
    let rail = Rect::from_min_max(pos2(M, M), pos2(M + rail_w, full.max.y - M));
    let info = a.cfg.info && a.t().place.lists() && full.width() > 900.0;
    let iw = spring(&ctx, Id::unique("infow"), if info { 292.0 } else { 0.0 }, 300.0, 30.0);
    let area = Rect::from_min_max(pos2(rail.max.x + 6.0, 0.0), pos2(full.max.x - iw, full.max.y));

    // when something covers the page, the page does not react
    let mut page = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("page"));
    page.set_clip_rect(area);
    match a.t().place.clone() {
        Place::Home => crate::pages::home(a, &mut page, area),
        Place::Settings => crate::pages::settings(a, &mut page, area),
        Place::Space(_) => crate::pages::space(a, &mut page, area),
        _ => crate::browse::show(a, &mut page, area),
    }

    // what scrolls away dissolves before it reaches the glass at the top
    let s = (a.t().scroll / 60.0).clamp(0.0, 1.0);
    if s > 0.0 {
        let r = a.theme().room;
        let c = |k: f32| Color32::from_rgb((r.c0[0] * 255.0) as u8, (r.c0[1] * 255.0) as u8, (r.c0[2] * 255.0) as u8).gamma_multiply(k * s);
        let mut m = egui::Mesh::default();
        for (y, k) in [(0.0, 0.96), (40.0, 0.88), (62.0, 0.5), (84.0, 0.0)] {
            m.colored_vertex(pos2(area.min.x - 6.0, y), c(k));
            m.colored_vertex(pos2(full.max.x, y), c(k));
        }
        for i in [0, 2, 4] {
            m.add_triangle(i, i + 1, i + 2);
            m.add_triangle(i + 1, i + 3, i + 2);
        }
        ui.painter().add(m);
    }
    if iw > 40.0 && a.t().place.lists() {
        info_panel(a, ui, Rect::from_min_max(pos2(full.max.x - iw + 4.0, TOP), pos2(full.max.x - M, full.max.y - M)));
    }
    the_rail(a, ui, rail, slim);
    top(a, ui, Rect::from_min_max(pos2(rail.max.x + M, M), pos2(full.max.x - M, M + 42.0)));
    if a.pick.is_some() {
        pick_bar(a, ui, area);
    } else if a.t().place.lists() {
        dock(a, ui, area);
    }
    notices(a, ui, area);
    if a.look.is_some() {
        crate::browse::look(a, ui, full);
    }
    if !matches!(a.sheet, Sheet::None) {
        crate::pages::sheet(a, ui, full);
    }
    if a.menu.is_some() {
        menu(a, ui, full);
    }
}
/// The window as it is before anything else: only the room, the welcome and the window buttons.
pub fn first(a: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let full = ctx.content_rect();
    a.energy = 1.0;
    a.room(ui, 1.0);
    crate::pages::welcome(a, ui, full);
    let strip = ui.interact(Rect::from_min_max(full.min, pos2(full.max.x, 40.0)), Id::unique("strip"), Sense::click_and_drag());
    if strip.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    let ink = Glass::clear(vec![win_drop(full)]).paint(ui.painter(), &a.fx, "top");
    window_buttons(a, ui, full, ink);
}
fn window_buttons(a: &mut App, ui: &mut Ui, page: Rect, ink: Ink) {
    let ctx = ui.ctx().clone();
    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if win_button(ui, page, 0, ic::MINUS, "Minimise", ink, "stow") {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    if win_button(ui, page, 1, if max { ic::COPY_SIMPLE } else { ic::SQUARE }, if max { "Restore" } else { "Maximise" }, ink, "stow") {
        a.maximise(&ctx);
    }
    if win_button(ui, page, 2, ic::X, "Close", ink, "stow") {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}
/// Another program asked for a file: what it wants, never mind, and choose.
fn pick_bar(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let Some(p) = &a.pick else { return };
    let (title, folder) = (p.title(), p.folder());
    let mut v: Vec<PathBuf> = a.t().chosen().iter().filter(|e| p.takes(e)).map(|e| e.path.clone()).collect();
    if folder && v.is_empty() {
        v.extend(a.t().place.dir().cloned());
    }
    if p.ask.what != "media" {
        v.truncate(1);
    }
    let tw = width(ui.painter(), title, 15.0, 600);
    let go = if folder { "Use this folder" } else { "Choose" };
    let gw = width(ui.painter(), go, 14.5, 600) + 40.0;
    let r = Rect::from_center_size(pos2(area.center().x, area.max.y - 46.0), vec2(tw + gw + 158.0, 56.0));
    shield(ui, r, "pick");
    let ink = Glass::sheet(vec![Drop::pill(r)]).paint(ui.painter(), &a.fx, "pick");
    text(ui.painter(), pos2(r.min.x + 26.0, r.center().y), Align2::LEFT_CENTER, title, 15.0, 600, ink.full());
    let b = Rect::from_min_max(pos2(r.max.x - 8.0 - gw, r.min.y + 8.0), pos2(r.max.x - 8.0, r.max.y - 8.0));
    let no = Rect::from_min_max(pos2(b.min.x - 88.0, b.min.y), pos2(b.min.x - 8.0, b.max.y));
    let dark = a.dark();
    let on = !v.is_empty();
    let main = if dark { Color32::from_rgb(20, 18, 28) } else { Color32::WHITE };
    if solid(ui, no, "pickno", "", "Cancel", ink.full(), ink.a(0.12)) {
        return a.picked(&ctx, vec![]);
    }
    if solid(ui, b, "pickgo", "", go, fade(main, if on { 1.0 } else { 0.6 }), fade(a.theme().accent, if on { 1.0 } else { 0.35 })) && on {
        a.picked(&ctx, v);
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
/// Puts the cursor in a field with `from..to` picked.
pub fn enter(ctx: &Context, id: &str, from: usize, to: usize) {
    let id = Id::unique(id);
    ctx.memory_mut(|m| m.request_focus(id));
    let mut s = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(from), egui::text::CCursor::new(to))));
    s.store(ctx, id);
}

// ------------------------------------------------------------ rail

enum Row {
    Head(&'static str),
    Go(&'static str, String, Place),
}
fn the_rail(a: &mut App, ui: &mut Ui, r: Rect, slim: bool) {
    let ctx = ui.ctx().clone();
    shield(ui, r, "rail");
    let ink = Glass::sheet(vec![Drop::new(r, 26.0)]).paint(ui.painter(), &a.fx, "rail");
    let here = a.t().place.clone();

    // name and fold button
    let x0 = r.min.x + if slim { r.width() / 2.0 } else { 26.0 };
    if icon_button(ui, pos2(x0, r.min.y + 27.0), 19.0, ic::SIDEBAR_SIMPLE, ink, "fold", if slim { "Wider" } else { "Narrower" }, false).r.clicked() {
        a.cfg.slim = !a.cfg.slim;
    }
    if !slim {
        text(ui.painter(), pos2(r.min.x + 48.0, r.min.y + 27.0), Align2::LEFT_CENTER, "Stow", 18.0, 700, ink.full());
    }

    let mut rows = vec![Row::Go(ic::HOUSE, "Home".into(), Place::Home)];
    rows.extend(a.spots.iter().map(|s| Row::Go(s.glyph, s.name.into(), Place::Dir(s.path.clone()))));
    if !a.cfg.pins.is_empty() {
        rows.push(Row::Head("Pinned"));
        rows.extend(a.cfg.pins.iter().map(|p| Row::Go(ic::FOLDER_SIMPLE, Place::Dir(p.into()).title(), Place::Dir(p.into()))));
    }
    rows.push(Row::Head("Shelves"));
    for k in [Kind::Photo, Kind::Video, Kind::Music, Kind::Doc] {
        rows.push(Row::Go(k.glyph(), format!("All {}", k.plural().to_lowercase()), Place::Shelf(k)));
    }
    if !a.lib.projects.is_empty() {
        rows.push(Row::Go(ic::CODE, "Projects".into(), Place::Projects));
    }
    rows.push(Row::Head(""));
    rows.push(Row::Go(ic::CHART_PIE_SLICE, "Space".into(), Place::Space(None)));
    rows.push(Row::Go(ic::TRASH, "Bin".into(), Place::Bin));

    let foot = if slim { 50.0 } else { 50.0 + 50.0 * a.drives.len().min(3) as f32 };
    let list = Rect::from_min_max(pos2(r.min.x, r.min.y + 50.0), pos2(r.max.x, r.max.y - foot));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt("raillist"));
    c.set_clip_rect(list);
    let mut hit: Option<(Place, bool)> = None;
    let mut right: Option<(Pos2, Place)> = None;
    egui::ScrollArea::vertical().id_salt("railscroll").auto_shrink([false, false]).show(&mut c, |ui| {
        let h: f32 = rows.iter().map(|w| if let Row::Head(t) = w { if t.is_empty() { 12.0 } else { 30.0 } } else { 33.0 }).sum();
        let (all, _) = ui.allocate_exact_size(vec2(r.width(), h + 6.0), Sense::hover());
        // the drop of glass that sits on where you are, and flows to where you go
        let mut y = all.min.y;
        let mut spot = None;
        for w in &rows {
            match w {
                Row::Head(t) => y += if t.is_empty() { 12.0 } else { 30.0 },
                Row::Go(_, _, p) => {
                    let same = match (p, &here) {
                        (Place::Space(_), Place::Space(_)) => true,
                        (p, h) => p == h,
                    };
                    if same && spot.is_none() {
                        spot = Some(y - all.min.y);
                    }
                    y += 33.0;
                }
            }
        }
        if let Some(s) = spot {
            let y = spring(&ctx, Id::unique("raildrop"), s, 380.0, 27.0);
            let pull = ((y - s).abs() * 0.16).min(12.0);
            let d = Rect::from_min_size(pos2(r.min.x + 8.0 + pull * 0.4, all.min.y + y - pull * 0.5), vec2(r.width() - 16.0 - pull * 0.8, 33.0 + pull));
            if ui.clip_rect().expand(2.0).contains_rect(d) {
                let mut g = Glass::clear(vec![Drop::new(d, 14.0).lift(0.35)]);
                (g.shadow, g.thick, g.bevel) = (0.35, 16.0, 12.0);
                g.tint = if ink.0 > 0.5 { [1.0, 1.0, 1.0, 0.34] } else { [1.0, 1.0, 1.0, 0.10] };
                g.paint(ui.painter(), &a.fx, "raildrop");
            }
        }
        let mut y = all.min.y;
        for (i, w) in rows.iter().enumerate() {
            match w {
                Row::Head(t) => {
                    if slim || t.is_empty() {
                        ui.painter().hline(r.min.x + 18.0..=r.max.x - 18.0, y + if t.is_empty() { 6.0 } else { 15.0 }, egui::Stroke::new(1.0, ink.a(0.14)));
                    } else {
                        text(ui.painter(), pos2(r.min.x + 20.0, y + 18.0), Align2::LEFT_CENTER, t, 11.5, 600, ink.a(0.6));
                    }
                    y += if t.is_empty() { 12.0 } else { 30.0 };
                }
                Row::Go(g, l, p) => {
                    let q = Rect::from_min_size(pos2(r.min.x + 8.0, y), vec2(r.width() - 16.0, 33.0));
                    y += 33.0;
                    if !ui.is_rect_visible(q) {
                        continue;
                    }
                    let on = spot == Some(q.min.y - all.min.y);
                    let t = touch(ui, q, ("rail", i, l), l);
                    let lit = if let Place::Dir(d) = p { a.target(ui, q, d) } else { 0.0 };
                    if !on {
                        ui.painter().rect_filled(q, 14.0, ink.a(0.09 * t.hover.clamp(0.0, 1.0)));
                    }
                    if lit > 0.01 {
                        ui.painter().rect_filled(q, 14.0, fade(a.theme().accent, 0.45 * lit));
                    }
                    let gx = if slim { q.center().x } else { q.min.x + 19.0 + 2.5 * t.hover };
                    icon(ui.painter(), pos2(gx, q.center().y), g, 18.0 + 1.5 * t.hover - 1.5 * t.press, ink.full(), on);
                    if slim {
                        tooltip(ui, &t.r, l);
                    } else {
                        line(ui.painter(), pos2(q.min.x + 38.0 + 2.5 * t.hover, q.center().y), Align2::LEFT_CENTER, l, 14.0, if on { 600 } else { 500 }, ink.full(), q.width() - 46.0);
                    }
                    if t.r.clicked() {
                        hit = Some((p.clone(), ctx.input(|i| i.modifiers.command)));
                    }
                    if t.r.middle_clicked() {
                        hit = Some((p.clone(), true));
                    }
                    if t.r.secondary_clicked() {
                        right = Some((t.r.interact_pointer_pos().unwrap_or(q.center()), p.clone()));
                    }
                }
            }
        }
    });
    // drives, as tubes of liquid
    let mut y = r.max.y - foot + 4.0;
    if !slim {
        for d in a.drives.clone().into_iter().take(3) {
            let q = Rect::from_min_size(pos2(r.min.x + 8.0, y), vec2(r.width() - 16.0, 46.0));
            y += 50.0;
            let t = touch(ui, q, ("drive", &d.path), &d.name);
            let lit = a.target(ui, q, &d.path);
            ui.painter().rect_filled(q, 14.0, ink.a(0.08 * t.hover.clamp(0.0, 1.0) + 0.2 * lit));
            icon(ui.painter(), pos2(q.min.x + 19.0, q.min.y + 16.0), ic::HARD_DRIVE, 17.0, ink.full(), false);
            line(ui.painter(), pos2(q.min.x + 38.0, q.min.y + 16.0), Align2::LEFT_CENTER, &d.name, 13.0, 600, ink.full(), q.width() - 46.0);
            tube(ui, Rect::from_min_size(pos2(q.min.x + 12.0, q.min.y + 30.0), vec2(q.width() - 24.0, 7.0)), &d, ink, a.theme().accent);
            tooltip(ui, &t.r, &format!("{} free of {}", files::size(d.free), files::size(d.total)));
            if t.r.clicked() {
                hit = Some((Place::Dir(d.path.clone()), false));
            }
            if t.r.secondary_clicked() {
                right = Some((t.r.interact_pointer_pos().unwrap_or(q.center()), Place::Dir(d.path)));
            }
        }
    }
    let gear = Rect::from_min_size(pos2(r.min.x + 8.0, r.max.y - 42.0), vec2(r.width() - 16.0, 34.0));
    let t = touch(ui, gear, "gear", "Settings");
    let on = here == Place::Settings;
    ui.painter().rect_filled(gear, 14.0, ink.a(if on { 0.15 } else { 0.09 * t.hover.clamp(0.0, 1.0) }));
    icon(ui.painter(), pos2(if slim { gear.center().x } else { gear.min.x + 19.0 }, gear.center().y), ic::GEAR_SIX, 18.0 + 1.5 * t.hover, ink.full(), on);
    if slim {
        tooltip(ui, &t.r, "Settings");
    } else {
        text(ui.painter(), pos2(gear.min.x + 38.0, gear.center().y), Align2::LEFT_CENTER, "Settings", 14.0, 500, ink.full());
    }
    if t.r.clicked() {
        hit = Some((Place::Settings, false));
    }
    if let Some((p, tab)) = hit {
        if tab { a.new_tab(&ctx, p) } else { a.go(&ctx, p) }
    }
    if let Some((at, p)) = right {
        let mut items = vec![item(ic::ARROW_SQUARE_OUT, "Open in a new tab", "", Act::GoTab(p.clone()))];
        if let Place::Dir(d) = &p {
            let s = d.to_string_lossy().into_owned();
            if a.cfg.pins.contains(&s) {
                items.push(item(ic::PUSH_PIN_SLASH, "Unpin", "", Act::Unpin(s)));
            }
            items.push(item(ic::CHART_PIE_SLICE, "What takes up space", "", Act::Go(Place::Space(Some(d.clone())))));
        }
        if p == Place::Bin {
            items.push(item(ic::TRASH, "Empty the bin", "", Act::EmptyBin));
        }
        a.menu = Some(Menu { at, quick: vec![], items, born: ctx.time() });
    }
}
pub fn tube(ui: &Ui, r: Rect, d: &files::Drive, ink: Ink, accent: Color32) {
    let k = 1.0 - d.free as f32 / d.total.max(1) as f32;
    let k = spring(ui.ctx(), Id::unique(("tube", &d.path, r.height() as i32)), k, 60.0, 14.0);
    let p = ui.painter();
    p.rect_filled(r, r.height() / 2.0, ink.a(0.16));
    let c = if d.free < d.total / 20 { Color32::from_rgb(214, 62, 72) } else { accent };
    let f = Rect::from_min_size(r.min, vec2((r.width() * k).max(r.height()), r.height()));
    p.rect_filled(f, r.height() / 2.0, c);
    // light along the top of the liquid
    p.rect_filled(Rect::from_min_size(f.min + vec2(r.height() / 2.0, r.height() * 0.16), vec2((f.width() - r.height()).max(0.0), r.height() * 0.24)), 4.0, Color32::from_white_alpha(80));
}

// ------------------------------------------------------------ top

/// Steps from the nearest familiar place to where we are.
fn crumbs(a: &App) -> Vec<(String, PathBuf)> {
    let Some(d) = a.t().place.dir() else { return vec![] };
    let root = a.spots.iter().map(|s| s.path.clone()).filter(|s| d.starts_with(s)).max_by_key(|p| p.as_os_str().len()).unwrap_or_else(|| d.ancestors().last().unwrap().to_path_buf());
    let mut v = vec![(Place::Dir(root.clone()).title(), root.clone())];
    let mut p = root.clone();
    for c in d.strip_prefix(&root).into_iter().flat_map(|r| r.components()) {
        p = p.join(c);
        v.push((c.as_os_str().to_string_lossy().into_owned(), p.clone()));
    }
    v
}
fn top(a: &mut App, ui: &mut Ui, r: Rect) {
    let ctx = ui.ctx().clone();
    let strip = Rect::from_min_max(pos2(r.min.x, 0.0), pos2(ctx.content_rect().max.x, r.max.y + 2.0));
    let t = ui.interact(strip, Id::unique("strip"), Sense::click_and_drag());
    if t.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if t.double_clicked() {
        a.maximise(&ctx);
    }
    let searching = ctx.memory(|m| m.has_focus(Id::unique("search")));
    let nav = Rect::from_min_size(r.min, vec2(118.0, 42.0));
    let page = ctx.content_rect();
    let win = Rect::from_min_max(pos2(page.max.x - WIN.x - 2.0, r.min.y), r.max);
    let mut q = match &a.t().place {
        Place::Find { words, .. } => words.clone(),
        _ => a.t().find.clone(),
    };
    let room = win.min.x - nav.max.x - 24.0;
    let want = if searching || !q.is_empty() { 340.0 } else { 210.0f32 };
    let sw = spring(&ctx, Id::unique("searchw"), want.min(room * 0.55), 330.0, 25.0);
    let find = Rect::from_min_max(pos2(win.min.x - 12.0 - sw, r.min.y), pos2(win.min.x - 12.0, r.max.y));

    // breadcrumbs take the room they need
    let steps = crumbs(a);
    let title = a.t().place.title();
    let p = ui.painter().clone();
    let most = find.min.x - nav.max.x - 24.0;
    let widths: Vec<f32> = steps.iter().map(|s| width(&p, &s.0, 14.0, 600).min(190.0) + 14.0).collect();
    let mut first = 0;
    while widths[first.min(widths.len().saturating_sub(1))..].iter().sum::<f32>() + 14.0 * (widths.len() - first.min(widths.len())) as f32 + 60.0 > most && first + 1 < widths.len() {
        first += 1;
    }
    let need = if a.path_edit.is_some() {
        most
    } else if steps.is_empty() {
        width(&p, &title, 14.0, 600) + 34.0
    } else {
        widths[first..].iter().sum::<f32>() + 14.0 * (steps.len() - first - 1) as f32 + 22.0 + if first > 0 { 22.0 } else { 0.0 } + 30.0
    };
    let cw = spring(&ctx, Id::unique("crumbw"), need.min(most).max(60.0), 330.0, 25.0);
    let crumb = Rect::from_min_size(pos2(nav.max.x + 10.0, r.min.y), vec2(cw, 42.0));
    let ink = Glass::clear(vec![Drop::pill(nav), Drop::pill(crumb), Drop::pill(find).lift(if searching { 0.5 } else { 0.0 }), win_drop(page)]).merge(14.0).paint(&p, &a.fx, "top");

    let y = r.center().y;
    for (i, (g, tip, on)) in [(ic::CARET_LEFT, "Back", a.can(false)), (ic::CARET_RIGHT, "Forward", a.can(true)), (ic::ARROW_UP, "Up", a.t().place != Place::Home)].into_iter().enumerate() {
        let k = if on { ink } else { ink.fade_to(0.35) };
        if icon_button(ui, pos2(nav.min.x + 25.0 + 34.0 * i as f32, y), 17.0, g, k, tip, tip, false).r.clicked() && on {
            match i {
                0 => a.back(&ctx, false),
                1 => a.back(&ctx, true),
                _ => a.up(&ctx),
            }
        }
    }
    // where we are
    if let Some(mut s) = a.path_edit.take() {
        let f = Rect::from_min_max(crumb.min + vec2(20.0, 0.0), crumb.max - vec2(20.0, 0.0));
        if !ctx.memory(|m| m.has_focus(Id::unique("path"))) && !ctx.data(|d| d.get_temp::<bool>(Id::unique("pathon")).unwrap_or(false)) {
            enter(&ctx, "path", 0, s.chars().count());
            ctx.data_mut(|d| d.insert_temp(Id::unique("pathon"), true));
        }
        let e = field(ui, f, "path", &mut s, "Type or paste a path", ink, 14.0);
        let done = e.lost_focus();
        if done && ctx.input(|i| i.key_pressed(Key::Enter)) {
            go_path(a, &ctx, &s);
        }
        if done {
            ctx.data_mut(|d| d.remove::<bool>(Id::unique("pathon")));
        } else {
            a.path_edit = Some(s);
        }
    } else {
        ctx.data_mut(|d| d.remove::<bool>(Id::unique("pathon")));
        let c = ui.painter().with_clip_rect(crumb.shrink2(vec2(6.0, 0.0)));
        let mut x = crumb.min.x + 12.0;
        if steps.is_empty() {
            text(&c, pos2(crumb.center().x, y), Align2::CENTER_CENTER, &title, 14.0, 600, ink.full());
        }
        if first > 0 {
            text(&c, pos2(x + 8.0, y), Align2::LEFT_CENTER, "\u{2026}", 14.0, 600, ink.dim());
            x += 22.0;
        }
        for i in first..steps.len() {
            let q = Rect::from_min_size(pos2(x, r.min.y + 6.0), vec2(widths[i], 30.0));
            let t = touch(ui, q, ("crumb", i), &steps[i].0);
            let lit = a.target(ui, q, &steps[i].1);
            c.rect_filled(q, 15.0, ink.a(0.13 * t.hover.clamp(0.0, 1.0) + 0.25 * lit));
            let last = i + 1 == steps.len();
            line(&c, q.center(), Align2::CENTER_CENTER, &steps[i].0, 14.0, 600, if last { ink.full() } else { ink.dim() }, 190.0);
            if t.r.clicked() && !last {
                a.go(&ctx, Place::Dir(steps[i].1.clone()));
                return;
            }
            x = q.max.x;
            if !last {
                icon(&c, pos2(x + 7.0, y), ic::CARET_RIGHT, 11.0, ink.a(0.5), false);
                x += 14.0;
            }
        }
        // no room for the pencil in a narrow window; Ctrl L does the same
        if !steps.is_empty() && x < crumb.max.x - 30.0 && icon_button(ui, pos2(crumb.max.x - 20.0, y), 13.0, ic::PENCIL_SIMPLE, ink.fade_to(0.7), "editpath", "Type a path  Ctrl L", false).r.clicked() {
            a.path_edit = Some(steps.last().unwrap().1.display().to_string());
        }
    }

    // search
    icon(ui.painter(), pos2(find.min.x + 22.0, y), ic::MAGNIFYING_GLASS, 17.0, ink.full(), false);
    let hint = match &a.t().place {
        p @ Place::Dir(_) => format!("Find in {}", p.title()),
        Place::Shelf(k) => format!("Find in {}", k.plural().to_lowercase()),
        _ => "Find anything".into(),
    };
    let had = !q.is_empty();
    let f = Rect::from_min_max(pos2(find.min.x + 40.0, find.min.y), pos2(find.max.x - if had { 40.0 } else { 14.0 }, find.max.y));
    if std::mem::take(&mut a.focus_search) {
        let n = q.chars().count();
        // coming from the keyboard shortcut, the old words are ready to be typed over
        let fresh = ctx.input(|i| i.modifiers.command);
        enter(&ctx, "search", if fresh { 0 } else { n }, n);
    }
    let whole = Rect::from_min_max(find.min, pos2(find.min.x + 40.0, find.max.y));
    if ui.interact(whole, Id::unique("searchicon"), Sense::click()).clicked() {
        a.focus_search = true;
    }
    let e = field(ui, f, "search", &mut q, &hint, ink, 14.0);
    let mut go = None;
    if e.changed() {
        go = Some(q.clone());
    }
    let (ent, down) = ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::ArrowDown)));
    if e.lost_focus() && ent && had {
        if let Place::Dir(d) = a.t().place.clone() {
            let words = std::mem::take(&mut a.tm().find);
            a.go(&ctx, Place::Find { words: words.clone(), root: Some(d) });
            a.tm().find = words;
        } else {
            pick_first(a);
        }
    }
    if e.has_focus() && down {
        e.surrender_focus();
        pick_first(a);
    }
    if had && icon_button(ui, pos2(find.max.x - 21.0, y), 14.0, ic::X, ink, "clearfind", "Clear", false).r.clicked() {
        go = Some(String::new());
    }
    if let Some(s) = go {
        a.search_text(&ctx, s);
    }

    window_buttons(a, ui, page, ink);
    if a.tabs.len() > 1 {
        tabs(a, ui, Rect::from_min_size(pos2(r.min.x, r.max.y + 8.0), vec2(r.width(), 32.0)));
    }
}
fn pick_first(a: &mut App) {
    let t = a.tm();
    if let Some(p) = t.entry(0).map(|e| e.path.clone()) {
        t.sel = [p].into();
        (t.at, t.anchor, t.show_at) = (Some(0), Some(0), true);
    }
}
fn go_path(a: &mut App, ctx: &Context, s: &str) {
    let before = a.t().place.clone();
    let p = PathBuf::from(s.trim().trim_matches('"'));
    if p.is_file() {
        if let Some(d) = p.parent() {
            a.go(ctx, Place::Dir(d.to_path_buf()));
            a.tm().find.clear();
            a.notice = None;
        }
        return;
    }
    match crate::app::place_from(s) {
        Some(p) => a.go(ctx, p),
        None => a.moan(format!("There is no folder at {}", s.trim())),
    }
    let _ = before;
}
fn tabs(a: &mut App, ui: &mut Ui, r: Rect) {
    let ctx = ui.ctx().clone();
    let n = a.tabs.len();
    let w = ((r.width() - 40.0 - 8.0 * n as f32) / n as f32).clamp(60.0, 190.0);
    let rects: Vec<Rect> = (0..n).map(|i| Rect::from_min_size(pos2(r.min.x + (w + 8.0) * i as f32, r.min.y), vec2(w, 32.0))).collect();
    let plus = pos2(rects[n - 1].max.x + 24.0, r.center().y);
    // the lit tab slides to the one you choose
    let on = lerp_rect(rects[a.tab], rects[a.tab], 0.0);
    let x = spring(&ctx, Id::unique("tabx"), on.min.x, 420.0, 28.0);
    let mut drops: Vec<Drop> = rects.iter().map(|q| Drop::pill(q.shrink(1.0))).collect();
    drops.push(Drop::pill(Rect::from_min_size(pos2(x, on.min.y - 1.0), on.size() + vec2(0.0, 2.0))).lift(0.9));
    drops.push(Drop::orb(plus, 15.0));
    let ink = Glass::clear(drops).merge(12.0).paint(ui.painter(), &a.fx, "tabs");
    let (mut go, mut close) = (None, None);
    for (i, q) in rects.iter().enumerate() {
        let t = touch(ui, *q, ("tab", a.tabs[i].id), &a.tabs[i].place.title());
        if let Some(d) = a.tabs[i].place.dir().cloned() {
            let lit = a.target(ui, *q, &d);
            ui.painter().rect_filled(*q, 16.0, ink.a(0.25 * lit));
        }
        let me = i == a.tab;
        line(ui.painter(), pos2(q.min.x + 16.0, q.center().y), Align2::LEFT_CENTER, &a.tabs[i].place.title(), 13.0, if me { 600 } else { 500 }, if me { ink.full() } else { ink.dim() }, q.width() - 44.0);
        if t.r.clicked() {
            go = Some(i);
        }
        if t.r.middle_clicked() || icon_button(ui, pos2(q.max.x - 16.0, q.center().y), 11.0, ic::X, ink.fade_to(0.8), &format!("tabx{}", a.tabs[i].id), "", false).r.clicked() {
            close = Some(i);
        }
    }
    if icon_button(ui, plus, 15.0, ic::PLUS, ink, "tabplus", "New tab  Ctrl T", false).r.clicked() {
        a.new_tab(&ctx, Place::Home);
    }
    if let Some(i) = go {
        a.tab = i;
        a.rename = None;
    }
    if let Some(i) = close {
        a.close_tab(&ctx, i);
    }
}

// ------------------------------------------------------------ dock

#[derive(Clone, PartialEq)]
enum Do {
    Act(Act),
    View,
    New,
    More,
    Clear,
}
fn dock(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let sel = a.t().chosen();
    let bin = a.t().place == Place::Bin;
    let dir = a.t().place.dir().is_some();
    let mut b: Vec<(&'static str, &'static str, Do)> = vec![];
    let act = Do::Act;
    if sel.is_empty() {
        b.push((ic::SQUARES_FOUR, "View and order", Do::View));
        if dir {
            b.push((ic::BROOM, "Tidy up", act(Act::Tidy)));
        }
        if dir && a.clip > 0 {
            b.push((ic::CLIPBOARD, "Paste  Ctrl V", act(Act::Paste)));
        }
        if a.can_undo() {
            b.push((ic::ARROW_BEND_UP_LEFT, "Undo  Ctrl Z", act(Act::Undo)));
        }
        if bin {
            b.push((ic::TRASH, "Empty the bin", act(Act::EmptyBin)));
        }
        b.push((ic::INFO, "Details  Alt P", act(Act::Info)));
    } else if bin {
        b.push((ic::ARROW_BEND_UP_LEFT, "Restore", act(Act::Restore)));
        b.push((ic::TRASH, "Erase for good", act(Act::Erase)));
    } else {
        b.push((ic::TRASH, "Move to the bin  Del", act(Act::Recycle)));
        b.push((ic::COPY, "Copy  Ctrl C", act(Act::Copy)));
        b.push((ic::SCISSORS, "Cut  Ctrl X", act(Act::Cut)));
        b.push((ic::PENCIL_SIMPLE, "Rename  F2", act(Act::Rename)));
        if sel.iter().all(|e| e.kind == Kind::Archive) {
            b.push((ic::PACKAGE, "Unpack", act(Act::Extract)));
        }
        b.push((ic::EYE, "Look  Space", act(Act::Look)));
        if a.can_undo() {
            b.push((ic::ARROW_BEND_UP_LEFT, "Undo  Ctrl Z", act(Act::Undo)));
        }
        b.push((ic::DOTS_THREE, "More", Do::More));
    }
    let label = if sel.is_empty() {
        String::new()
    } else {
        let s: u64 = sel.iter().map(|e| e.size).sum();
        if s > 0 { format!("{} \u{b7} {}", sel.len(), files::size(s)) } else { files::count(sel.len(), "folder") }
    };
    let lw = if label.is_empty() { 0.0 } else { width(ui.painter(), &label, 13.5, 600) + 22.0 };
    let w = spring(&ctx, Id::unique("dockw"), b.len() as f32 * 44.0 + 16.0 + lw, 360.0, 24.0);
    let orb = if sel.is_empty() { dir.then_some((ic::PLUS, "New", Do::New)) } else { Some((ic::X, "Let go  Esc", Do::Clear)) };
    let gap = spring(&ctx, Id::unique("dockgap"), if orb.is_some() { 14.0 } else { -40.0 }, 260.0, 18.0);
    let whole = w + gap + 52.0;
    let y = area.max.y - 44.0;
    let x0 = area.center().x - whole / 2.0;
    let pill = Rect::from_min_size(pos2(x0, y - 26.0), vec2(w, 52.0));
    let o = pos2(pill.max.x + gap + 26.0, y);
    let mut drops = vec![Drop::pill(pill)];
    if gap > -34.0 {
        drops.push(Drop::orb(o, 26.0));
    }
    shield(ui, pill.union(Rect::from_center_size(o, Vec2::splat(52.0))), "dock");
    let ink = Glass::clear(drops).merge(30.0).paint(ui.painter(), &a.fx, "dock");
    let c = ui.painter().with_clip_rect(pill);
    if !label.is_empty() {
        text(&c, pos2(pill.min.x + 20.0, y), Align2::LEFT_CENTER, &label, 13.5, 600, ink.full());
    }
    let mut hit: Option<(Do, Pos2)> = None;
    for (i, (g, tip, d)) in b.iter().enumerate() {
        let at = pos2(pill.min.x + lw + 30.0 + 44.0 * i as f32, y);
        if at.x + 14.0 > pill.max.x {
            continue;
        }
        let on = matches!(d, Do::Act(Act::Info)) && a.cfg.info;
        if icon_button(ui, at, 22.0, g, ink, &format!("dock{tip}"), tip, on).r.clicked() {
            hit = Some((d.clone(), at));
        }
    }
    if let Some((g, tip, d)) = orb
        && gap > 0.0
        && icon_button(ui, o, 22.0, g, ink, "orb", tip, false).r.clicked()
    {
        hit = Some((d, o));
    }
    if let Some((d, at)) = hit {
        let up = at - vec2(20.0, 34.0);
        match d {
            Do::Act(x) => a.perform(&ctx, x),
            Do::View => a.menu = Some(Menu { at: up, quick: vec![], items: view_items(a), born: ctx.time() }),
            Do::New => {
                let items = vec![item(ic::FOLDER_PLUS, "New folder", "Ctrl Shift N", Act::NewFolder), item(ic::FILE_PLUS, "New note", "", Act::NewText)];
                a.menu = Some(Menu { at: up, quick: vec![], items, born: ctx.time() });
            }
            Do::More => open_menu(a, &ctx, up),
            Do::Clear => a.tm().sel.clear(),
        }
    }
}

// ------------------------------------------------------------ menus

pub fn item(glyph: &'static str, label: &str, right: &'static str, act: Act) -> Item {
    Item { glyph, label: label.into(), right, on: false, act: Some(act) }
}
fn head(label: &str) -> Item {
    Item { glyph: "", label: label.into(), right: "", on: false, act: None }
}
fn view_items(a: &App) -> Vec<Item> {
    let (v, s) = (a.view(), a.t().shown);
    let on = |mut i: Item, on: bool| {
        i.on = on;
        i
    };
    let auto = match s.layout {
        Layout::Grid => "Grid now",
        Layout::List => "List now",
        _ => "Gallery now",
    };
    let way = if s.up { "\u{2191}" } else { "\u{2193}" };
    let mut l = vec![head("Show as")];
    for (g, n, x) in [(ic::MAGIC_WAND, "Automatic", Layout::Auto), (ic::SQUARES_FOUR, "Grid", Layout::Grid), (ic::LIST, "List", Layout::List), (ic::IMAGES, "Gallery", Layout::Gallery)] {
        l.push(on(item(g, n, if x == Layout::Auto { auto } else { "" }, Act::Layout(x)), v.layout == x));
    }
    l.push(head("Order by"));
    for (g, n, x) in [(ic::TEXT_AA, "Name", Sort::Name), (ic::CLOCK, "Newest", Sort::Date), (ic::HARD_DRIVE, "Size", Sort::Size), (ic::TAG, "Kind", Sort::Kind)] {
        l.push(on(item(g, n, if s.sort == x { way } else { "" }, Act::Sort(x)), s.sort == x));
    }
    l.push(head("Sections"));
    for (g, n, x) in [(ic::MAGIC_WAND, "Automatic", Group::Auto), (ic::CLOCK, "By date", Group::Date), (ic::STACK, "By kind", Group::Kind), (ic::MINUS, "None", Group::None)] {
        l.push(on(item(g, n, "", Act::Group(x)), v.group == x));
    }
    l.push(head(""));
    l.push(on(item(ic::EYE, "Hidden files", "Ctrl H", Act::Hidden), a.cfg.hidden));
    l
}
/// The menu for what is picked, or for the folder itself when nothing is.
pub fn open_menu(a: &mut App, ctx: &Context, at: Pos2) {
    let sel = a.t().chosen();
    let dir = a.t().place.dir().is_some();
    let mut quick = vec![];
    let mut v = vec![];
    if a.t().place == Place::Bin {
        if sel.is_empty() {
            v.push(item(ic::TRASH, "Empty the bin", "", Act::EmptyBin));
        } else {
            v.push(item(ic::ARROW_BEND_UP_LEFT, "Restore", "", Act::Restore));
            v.push(item(ic::TRASH, "Erase for good", "Del", Act::Erase));
        }
    } else if let Some(e) = sel.first() {
        quick = vec![(ic::SCISSORS, "Cut", Act::Cut), (ic::COPY, "Copy", Act::Copy), (ic::PENCIL_SIMPLE, "Rename", Act::Rename), (ic::EYE, "Look", Act::Look), (ic::TRASH, "Move to the bin", Act::Recycle)];
        v.push(item(ic::ARROW_SQUARE_OUT, "Open", "Enter", Act::Open));
        if sel.len() == 1 && !e.dir {
            v.push(item(ic::APP_WINDOW, "Open with\u{2026}", "", Act::OpenWith));
            if matches!(e.ext().as_str(), "exe" | "msi" | "bat" | "cmd" | "lnk") {
                v.push(item(ic::STAR, "Run as administrator", "", Act::Admin));
            }
        }
        if sel.iter().any(|e| e.dir) {
            v.push(item(ic::PLUS_SQUARE, "Open in a new tab", "Ctrl Enter", Act::OpenTab));
            v.push(item(ic::PUSH_PIN, "Pin to the side", "", Act::Pin));
            if sel.len() == 1 {
                v.push(item(ic::TERMINAL_WINDOW, "Open terminal here", "", Act::Terminal));
                v.push(item(ic::CHART_PIE_SLICE, "What takes up space", "", Act::Go(Place::Space(Some(e.path.clone())))));
            }
        }
        if !dir {
            v.push(item(ic::FOLDER_OPEN, "Show in its folder", "", Act::Reveal));
        }
        v.push(head(""));
        if dir {
            v.push(item(ic::COPY_SIMPLE, "Duplicate", "Ctrl D", Act::Duplicate));
        }
        if sel.iter().all(|e| e.kind == Kind::Archive) {
            v.push(item(ic::PACKAGE, "Unpack here", "", Act::Extract));
        } else {
            v.push(item(ic::FILE_ZIP, "Pack into a zip", "", Act::Zip));
        }
        v.push(item(ic::LINK_SIMPLE, "Copy path", "Ctrl Shift C", Act::CopyPath));
        v.push(head(""));
        if sel.len() == 1 {
            v.push(item(ic::INFO, "Properties", "Alt Enter", Act::Properties));
        }
        v.push(item(ic::WINDOWS_LOGO, "More from Windows\u{2026}", "", Act::More));
    } else {
        if dir {
            v.push(item(ic::FOLDER_PLUS, "New folder", "Ctrl Shift N", Act::NewFolder));
            v.push(item(ic::FILE_PLUS, "New note", "", Act::NewText));
            if a.clip > 0 {
                v.push(item(ic::CLIPBOARD, &format!("Paste {}", files::count(a.clip, "item")), "Ctrl V", Act::Paste));
            }
            v.push(head(""));
            v.push(item(ic::BROOM, "Tidy up\u{2026}", "", Act::Tidy));
            v.push(item(ic::PUSH_PIN, "Pin to the side", "", Act::Pin));
            v.push(item(ic::TERMINAL_WINDOW, "Open terminal here", "", Act::Terminal));
            v.push(item(ic::LINK_SIMPLE, "Copy path", "", Act::CopyPath));
            v.push(head(""));
        }
        v.push(item(ic::SELECTION_ALL, "Select all", "Ctrl A", Act::SelectAll));
        v.push(item(ic::ARROW_CLOCKWISE, "Refresh", "F5", Act::Refresh));
        if dir {
            v.push(item(ic::INFO, "Properties", "", Act::Properties));
            v.push(item(ic::WINDOWS_LOGO, "Open in File Explorer", "", Act::Explorer));
        }
    }
    a.menu = Some(Menu { at, quick, items: v, born: ctx.time() });
}
fn menu(a: &mut App, ui: &mut Ui, full: Rect) {
    let ctx = ui.ctx().clone();
    let away = shield(ui, full, "menu");
    let Some(m) = &a.menu else { return };
    let rh = |i: &Item| if i.act.is_some() { 33.0 } else if i.label.is_empty() { 11.0 } else { 28.0 };
    let qh = if m.quick.is_empty() { 0.0 } else { 48.0 };
    let h = m.items.iter().map(rh).sum::<f32>() + 16.0 + qh;
    let size = vec2(262.0, h.min(full.height() - 16.0));
    // opens towards wherever there is room
    let mut at = m.at + vec2(2.0, 2.0);
    let below = at.y + size.y < full.max.y - 8.0;
    if !below {
        at.y = (m.at.y - size.y).max(full.min.y + 8.0);
    }
    at.x = at.x.min(full.max.x - size.x - 8.0).max(8.0);
    let id = Id::unique("menuk");
    if ctx.time() == m.born || ctx.data(|d| d.get_temp::<f64>(id) != Some(m.born)) {
        ctx.data_mut(|d| d.insert_temp(id, m.born));
        spring_reset(&ctx, id.with("s"), 0.0);
    }
    let k = spring(&ctx, id.with("s"), 1.0, 520.0, 32.0);
    let r = Rect::from_min_size(at, size);
    let from = Rect::from_center_size(pos2(m.at.x.clamp(r.min.x + 20.0, r.max.x - 20.0), if below { r.min.y + 16.0 } else { r.max.y - 16.0 }), vec2(40.0, 32.0));
    let g = lerp_rect(from, r, k);
    let ink = Glass::sheet(vec![Drop::new(g, 24.0)]).alpha(k.clamp(0.0, 1.0)).paint(ui.painter(), &a.fx, "menu").fade_to(((k - 0.45) / 0.5).clamp(0.0, 1.0));
    shield(ui, r, "menubody");
    let mut hit = None;
    let mut y = r.min.y + 8.0;
    let n = m.quick.len() as f32;
    for (i, (gl, tip, act)) in m.quick.iter().enumerate() {
        let w = (r.width() - 24.0) / n;
        if icon_button(ui, pos2(r.min.x + 12.0 + w * (i as f32 + 0.5), y + 20.0), 19.0, gl, ink, &format!("quick{i}"), tip, false).r.clicked() {
            hit = Some(act.clone());
        }
    }
    y += qh;
    if qh > 0.0 {
        ui.painter().hline(r.min.x + 18.0..=r.max.x - 18.0, y - 4.0, egui::Stroke::new(1.0, ink.a(0.14)));
    }
    for (i, it) in m.items.iter().enumerate() {
        let q = Rect::from_min_size(pos2(r.min.x + 8.0, y), vec2(r.width() - 16.0, rh(it)));
        y += q.height();
        match &it.act {
            Some(act) => {
                if row(ui, q, ink, ("menu", i), &it.label, it.right, it.on, it.glyph) {
                    hit = Some(act.clone());
                }
            }
            None if it.label.is_empty() => drop(ui.painter().hline(q.min.x + 10.0..=q.max.x - 10.0, q.center().y, egui::Stroke::new(1.0, ink.a(0.14)))),
            None => drop(text(ui.painter(), pos2(q.min.x + 12.0, q.center().y + 3.0), Align2::LEFT_CENTER, &it.label, 11.5, 600, ink.a(0.6))),
        }
    }
    if let Some(act) = hit {
        let stay = matches!(act, Act::Layout(_) | Act::Sort(_) | Act::Group(_) | Act::Hidden);
        let keep = a.menu.as_ref().map(|m| (m.at, m.born));
        a.perform(&ctx, act);
        if stay && let Some((at, born)) = keep {
            a.menu = Some(Menu { at, quick: vec![], items: view_items(a), born });
        }
    } else if away.clicked() || away.secondary_clicked() || away.drag_started() {
        a.menu = None;
    }
}

// ------------------------------------------------------------ notices and progress

fn notices(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let mut y = area.max.y - if a.t().place.lists() { 96.0 } else { 40.0 };
    // work under way
    for (i, p) in a.running.clone().into_iter().enumerate() {
        let age = p.since.map_or(9.0, |s| s.elapsed().as_secs_f32());
        ctx.request_repaint_after(Duration::from_millis(60));
        if age < 0.35 {
            continue;
        }
        let r = Rect::from_center_size(pos2(area.center().x, y), vec2(340.0, 50.0));
        shield(ui, r, &format!("job{i}"));
        let ink = Glass::sheet(vec![Drop::pill(r)]).paint(ui.painter(), &a.fx, &format!("job{i}"));
        let k = p.part.load(Relaxed) as f32 / 1000.0;
        let right = if k > 0.0 { format!("{:.0}%", k * 100.0) } else { String::new() };
        line(ui.painter(), pos2(r.min.x + 24.0, r.center().y - 7.0), Align2::LEFT_CENTER, &p.text, 13.5, 600, ink.full(), 200.0);
        text(ui.painter(), pos2(r.max.x - 48.0, r.center().y - 7.0), Align2::RIGHT_CENTER, &right, 13.0, 600, ink.dim());
        let bar = Rect::from_min_size(pos2(r.min.x + 24.0, r.center().y + 8.0), vec2(r.width() - 72.0, 5.0));
        ui.painter().rect_filled(bar, 3.0, ink.a(0.18));
        let fill = if k > 0.0 {
            Rect::from_min_size(bar.min, vec2(bar.width() * k, 5.0))
        } else {
            // no way to tell how long: a drop running back and forth
            let s = (ctx.time() as f32 * 1.7).sin() * 0.5 + 0.5;
            Rect::from_min_size(pos2(bar.min.x + s * (bar.width() - 60.0), bar.min.y), vec2(60.0, 5.0))
        };
        ui.painter().rect_filled(fill, 3.0, a.theme().accent);
        if icon_button(ui, pos2(r.max.x - 26.0, r.center().y), 14.0, ic::X, ink, &format!("stop{i}"), "Stop", false).r.clicked() {
            p.stop.store(true, Relaxed);
        }
        y -= 60.0;
    }
    let Some(Notice { text: t, at, undo, bad }) = &a.notice else { return };
    let (t, undo, bad, age) = (t.clone(), *undo, *bad, at.elapsed().as_secs_f32());
    let life = if bad { 7.0 } else if undo { 6.0 } else { 2.6 };
    if age > life {
        a.notice = None;
        return;
    }
    let k = (age / 0.18).min((life - age) / 0.3).clamp(0.0, 1.0);
    ctx.request_repaint_after(Duration::from_millis(if k < 1.0 { 16 } else { 100 }));
    let tw = width(ui.painter(), &t, 14.0, 500).min(area.width() - 200.0);
    let w = tw + 44.0 + if undo { 70.0 } else { 0.0 } + if bad { 26.0 } else { 0.0 };
    let r = Rect::from_center_size(pos2(area.center().x, y + 14.0 * (1.0 - k)), vec2(w, 42.0));
    let ink = Glass::sheet(vec![Drop::pill(r)]).alpha(k).paint(ui.painter(), &a.fx, "notice");
    let mut x = r.min.x + 22.0;
    if bad {
        icon(ui.painter(), pos2(x + 6.0, r.center().y), ic::WARNING_CIRCLE, 18.0, ink.full(), true);
        x += 26.0;
    }
    line(ui.painter(), pos2(x, r.center().y), Align2::LEFT_CENTER, &t, 14.0, 500, ink.full(), tw + 2.0);
    if undo {
        let b = Rect::from_min_max(pos2(r.max.x - 76.0, r.min.y + 6.0), pos2(r.max.x - 7.0, r.max.y - 6.0));
        let h = touch(ui, b, "undobutton", "Undo");
        ui.painter().rect_filled(b, 15.0, ink.a(0.14 + 0.1 * h.hover.clamp(0.0, 1.0)));
        text(ui.painter(), b.center(), Align2::CENTER_CENTER, "Undo", 13.5, 600, ink.full());
        if h.r.clicked() {
            a.perform(&ctx, Act::Undo);
        }
    }
}

// ------------------------------------------------------------ details

fn info_panel(a: &mut App, ui: &mut Ui, r: Rect) {
    if r.width() < 60.0 {
        return;
    }
    let ctx = ui.ctx().clone();
    shield(ui, r, "info");
    let ink = Glass::sheet(vec![Drop::new(r, 26.0)]).paint(ui.painter(), &a.fx, "info");
    let old = ui.clip_rect();
    ui.set_clip_rect(r.intersect(old));
    let sel = a.t().chosen();
    let place = a.t().place.clone();
    let (paths, one): (Vec<PathBuf>, Option<Entry>) = match (&sel[..], place.dir()) {
        ([], Some(d)) => (vec![d.clone()], Entry::at(d, false)),
        ([], None) => (vec![], None),
        ([e], _) => (vec![e.path.clone()], Some(e.clone())),
        (v, _) => (v.iter().map(|e| e.path.clone()).collect(), None),
    };
    let w = 272.0;
    let x = r.min.x + 20.0;
    let pic = Rect::from_min_size(pos2(r.min.x + 16.0, r.min.y + 18.0), vec2(w - 28.0, 176.0));
    if let Some(e) = &one {
        crate::browse::art(a, ui, pic.shrink2(vec2(20.0, 4.0)), e, 0.0, 1.0, 256);
    } else {
        for (i, e) in sel.iter().take(3).enumerate().rev() {
            let q = Rect::from_center_size(pic.center() + vec2(i as f32 * 22.0 - 22.0, i as f32 * -8.0 + 6.0), vec2(120.0, 120.0));
            crate::browse::art(a, ui, q, e, 0.0, 1.0, 256);
        }
    }
    let mut y = pic.max.y + 18.0;
    let title = match &one {
        Some(e) => e.nice.clone(),
        None if sel.is_empty() => place.title(),
        None => files::count(sel.len(), "item"),
    };
    let t = para(ui.painter(), pos2(x, y), Align2::LEFT_TOP, &title, 17.0, 700, ink.full(), w - 40.0, 3);
    y = t.max.y + 8.0;
    let mut facts: Vec<(&str, String)> = vec![];
    if let Some(e) = &one {
        if e.nice != e.name {
            facts.push(("File name", e.name.clone()));
        }
        let x = e.ext();
        facts.push(("Kind", if x.is_empty() { e.kind.one().into() } else { format!("{}, {}", e.kind.one(), x.to_uppercase()) }));
    }
    if sel.is_empty() && place.dir().is_none() {
        let s: u64 = a.t().items.iter().map(|e| e.size).sum();
        facts.push(("Inside", files::count(a.t().items.len(), "item")));
        facts.push(("Size", files::size(s)));
    } else if one.as_ref().is_some_and(|e| !e.dir) {
        facts.push(("Size", files::size(one.as_ref().unwrap().size)));
    } else if place != Place::Bin && one.as_ref().is_none_or(|e| e.path.parent().is_some()) {
        match a.measure(&ctx, paths.clone()) {
            Some(m) => {
                facts.push(("Size", files::size(m.0)));
                facts.push(("Inside", crate::walk::describe(m.1, m.2)));
            }
            None => facts.push(("Size", "Adding up\u{2026}".into())),
        }
    }
    if let Some(e) = &one {
        facts.push((if place == Place::Bin { "Deleted" } else { "Changed" }, files::date_time(e.modified)));
        if place != Place::Bin {
            facts.push(("Added", files::date_time(e.created)));
        }
        if e.cloud() {
            facts.push(("Stored", "In the cloud, not on this PC".into()));
        }
        let at = if e.note.is_empty() { e.path.parent().unwrap_or(Path::new("")).display().to_string() } else { e.note.clone() };
        facts.push(("Where", at));
    }
    for (k, v) in facts {
        text(ui.painter(), pos2(x, y), Align2::LEFT_TOP, k, 11.5, 600, ink.a(0.6));
        let q = para(ui.painter(), pos2(x, y + 15.0), Align2::LEFT_TOP, &v, 13.5, 500, ink.full(), w - 40.0, 4);
        y = q.max.y + 10.0;
        if y > r.max.y - 60.0 {
            break;
        }
    }
    if icon_button(ui, pos2(r.max.x - 24.0, r.min.y + 24.0), 14.0, ic::X, ink, "infox", "Close", false).r.clicked() {
        a.cfg.info = false;
    }
    ui.set_clip_rect(old);
}

