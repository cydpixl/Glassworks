//! Everything made of glass that floats over the pages: rail, top bar, menus, notices, questions, the small view.
use crate::act::{self, Tip};
use crate::app::{Act, App, Item, Menu, News, Notice, PAGES, Page, Sel, Sheet, room_ink};
use crate::glass::{Drop, Glass, Ink, lerp_rect, spring, spring_reset};
use crate::know;
use crate::ui::*;
use eframe::egui::{self, Align2, Color32, Id, Key, Pos2, Rect, Response, Sense, Ui, ViewportCommand, pos2, vec2};
use std::sync::Arc;
use std::time::Duration;

const M: f32 = 12.0;
pub const TOP: f32 = 66.0;

pub fn on_accent(a: &App) -> Color32 {
    let c = a.theme().accent;
    if c.r() as u32 + c.g() as u32 + c.b() as u32 > 420 { Color32::from_rgb(16, 14, 22) } else { Color32::WHITE }
}
pub fn show(a: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let full = ctx.content_rect();
    let calm = matches!(a.page, Page::Home | Page::Settings);
    let show = spring(&ctx, Id::unique("ribbon"), if calm { 1.0 } else { 0.55 }, 40.0, 12.0);
    a.room(ui, show);

    let slim = a.cfg.slim || full.width() < 820.0;
    let rail_w = spring(&ctx, Id::unique("railw"), if slim { 58.0 } else { 190.0 }, 300.0, 30.0);
    let rail = Rect::from_min_max(pos2(M, M), pos2(M + rail_w, full.max.y - M));
    let side = a.sel.is_some() && matches!(a.page, Page::Apps | Page::Details | Page::Home) && full.width() > 900.0 && a.sel.as_ref().is_some_and(|s| a.group_of(s).is_some());
    let sw = spring(&ctx, Id::unique("sidew"), if side { 304.0 } else { 0.0 }, 300.0, 30.0);
    let area = Rect::from_min_max(pos2(rail.max.x + 6.0, 0.0), pos2(full.max.x - sw, full.max.y));

    let mut page = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("page"));
    page.set_clip_rect(area);
    crate::pages::show(a, &mut page, area);

    // what scrolls away dissolves before it reaches the glass at the top
    let s = (a.scroll / 60.0).clamp(0.0, 1.0);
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
    if sw > 1.0 {
        // always as wide as it will be, so nothing inside is laid out twice
        crate::pages::side(a, ui, Rect::from_min_max(pos2(full.max.x - sw + 4.0, TOP), pos2(full.max.x - sw + 304.0 - M, full.max.y - M)));
    }
    the_rail(a, ui, rail, slim);
    top(a, ui, Rect::from_min_max(pos2(rail.max.x + M, M), pos2(full.max.x - M, M + 42.0)));
    notices(a, ui, area);
    if !matches!(a.sheet, Sheet::None) {
        sheet(a, ui, full);
    }
    if a.menu.is_some() {
        menu(a, ui, full);
    }
}
/// The window as it is before anything else: only the room, the welcome and the window buttons.
pub fn first(a: &mut App, ui: &mut Ui) {
    let full = ui.ctx().content_rect();
    a.energy = 1.0;
    a.room(ui, 1.0);
    crate::settings::welcome(a, ui, full);
    let strip = ui.interact(Rect::from_min_max(full.min, pos2(full.max.x, 40.0)), Id::unique("strip"), Sense::click_and_drag());
    if strip.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    let ink = Glass::clear(vec![win_drop(full)]).paint(ui.painter(), &a.fx, "top");
    window_buttons(a, ui, full, ink);
}
fn window_buttons(a: &mut App, ui: &mut Ui, page: Rect, ink: Ink) {
    let ctx = ui.ctx().clone();
    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if win_button(ui, page, 0, ic::MINUS, "Minimise", ink, "pulse") {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    if win_button(ui, page, 1, if max { ic::COPY_SIMPLE } else { ic::SQUARE }, if max { "Restore" } else { "Maximise" }, ink, "pulse") {
        a.maximise(&ctx);
    }
    if win_button(ui, page, 2, ic::X, "Close", ink, "pulse") {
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

// ------------------------------------------------------------ rail

fn the_rail(a: &mut App, ui: &mut Ui, r: Rect, slim: bool) {
    let ctx = ui.ctx().clone();
    shield(ui, r, "rail");
    let ink = Glass::sheet(vec![Drop::new(r, 26.0)]).paint(ui.painter(), &a.fx, "rail");
    let x0 = r.min.x + if slim { r.width() / 2.0 } else { 26.0 };
    if icon_button(ui, pos2(x0, r.min.y + 27.0), 19.0, ic::SIDEBAR_SIMPLE, ink, "fold", if slim { "Wider" } else { "Narrower" }, false).r.clicked() {
        a.cfg.slim = !a.cfg.slim;
    }
    if !slim {
        text(ui.painter(), pos2(r.min.x + 48.0, r.min.y + 27.0), Align2::LEFT_CENTER, "Pulse", 18.0, 700, ink.full());
    }
    // breaks come before these
    let gap = |p: Page| if matches!(p, Page::Startup | Page::Services) { 13.0 } else { 0.0 };
    let all: f32 = PAGES.iter().map(|p| gap(p.0) + 34.0).sum();
    let h = ((r.height() - 104.0) / all * 34.0).clamp(24.0, 34.0);
    let place = |p: Page| {
        let mut y = r.min.y + 52.0;
        for (q, ..) in PAGES {
            y += gap(q);
            if q == p {
                return y;
            }
            y += h;
        }
        r.max.y - 42.0
    };
    // the drop of glass that sits on where you are, and flows to where you go
    let want = place(a.page) - r.min.y;
    let y = spring(&ctx, Id::unique("raildrop"), want, 380.0, 27.0);
    let pull = ((y - want).abs() * 0.16).min(12.0);
    let d = Rect::from_min_size(pos2(r.min.x + 8.0 + pull * 0.4, r.min.y + y - pull * 0.5), vec2(r.width() - 16.0 - pull * 0.8, h + pull));
    let mut g = Glass::clear(vec![Drop::new(d, 14.0).lift(0.35)]);
    (g.shadow, g.thick, g.bevel) = (0.35, 16.0, 12.0);
    g.tint = if ink.0 > 0.5 { [1.0, 1.0, 1.0, 0.34] } else { [1.0, 1.0, 1.0, 0.10] };
    g.paint(ui.painter(), &a.fx, "raildrop");
    let tips = if a.starters.is_empty() { 0 } else { crate::pages::tips(a).len() };
    for (p, name, glyph) in PAGES.into_iter().chain([(Page::Settings, "Settings", ic::GEAR_SIX)]) {
        let y = place(p);
        if gap(p) > 0.0 {
            ui.painter().hline(r.min.x + 18.0..=r.max.x - 18.0, y - 7.0, egui::Stroke::new(1.0, ink.a(0.14)));
        }
        let q = Rect::from_min_size(pos2(r.min.x + 8.0, y), vec2(r.width() - 16.0, h));
        let on = a.page == p;
        let t = touch(ui, q, ("rail", name), name);
        if !on {
            ui.painter().rect_filled(q, 14.0, ink.a(0.09 * t.hover.clamp(0.0, 1.0)));
        }
        let gx = if slim { q.center().x } else { q.min.x + 19.0 + 2.5 * t.hover };
        icon(ui.painter(), pos2(gx, q.center().y), glyph, 18.0 + 1.5 * t.hover - 1.5 * t.press, ink.full(), on);
        if slim {
            tooltip(ui, &t.r, name);
        } else {
            line(ui.painter(), pos2(q.min.x + 38.0 + 2.5 * t.hover, q.center().y), Align2::LEFT_CENTER, name, 14.0, if on { 600 } else { 500 }, ink.full(), q.width() - 46.0);
        }
        // something there is worth a look
        if p == Page::Home && tips > 0 && !on {
            ui.painter().circle_filled(pos2(q.max.x - 14.0, q.center().y), 3.5, a.theme().accent);
        }
        if t.r.clicked() {
            a.go(&ctx, p);
        }
    }
}

// ------------------------------------------------------------ top

fn top(a: &mut App, ui: &mut Ui, r: Rect) {
    let ctx = ui.ctx().clone();
    let page = ctx.content_rect();
    let strip = Rect::from_min_max(pos2(r.min.x, 0.0), pos2(page.max.x, r.max.y + 2.0));
    let t = ui.interact(strip, Id::unique("strip"), Sense::click_and_drag());
    if t.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if t.double_clicked() {
        a.maximise(&ctx);
    }
    let win = page.max.x - WIN.x - 2.0;
    let tools = Rect::from_min_max(pos2(win - 12.0 - 148.0, r.min.y), pos2(win - 12.0, r.max.y));
    let finds = matches!(a.page, Page::Home | Page::Apps | Page::Details | Page::Services | Page::Connections | Page::Startup | Page::History);
    let on = ctx.memory(|m| m.has_focus(Id::unique("search"))) || !a.find.is_empty();
    let room = tools.min.x - r.min.x - 170.0;
    let sw = spring(&ctx, Id::unique("searchw"), if !finds { 0.0 } else if on { 320.0f32.min(room) } else { 200.0f32.min(room) }, 330.0, 25.0);
    let find = Rect::from_min_max(pos2(tools.min.x - 10.0 - sw, r.min.y), pos2(tools.min.x - 10.0, r.max.y));
    let mut drops = vec![Drop::pill(tools), win_drop(page)];
    if sw > 44.0 {
        drops.push(Drop::pill(find).lift(if on { 0.5 } else { 0.0 }));
    }
    let ink = Glass::clear(drops).merge(14.0).paint(ui.painter(), &a.fx, "top");
    line(ui.painter(), pos2(r.min.x + 16.0, r.center().y), Align2::LEFT_CENTER, a.page.title(), 24.0, 700, a.ink(), (find.min.x - r.min.x - 30.0).max(60.0));

    let y = r.center().y;
    let paused = a.paused();
    for (i, (g, tip, key)) in [(ic::PLAY_CIRCLE, "Run something", "run"), (if paused { ic::PLAY } else { ic::PAUSE }, if paused { "Go on" } else { "Hold still" }, "hold"), (ic::PICTURE_IN_PICTURE, "Small view", "mini"), (ic::PUSH_PIN, "Stay on top", "ontop")].into_iter().enumerate() {
        let lit = i == 1 && paused || i == 3 && a.cfg.on_top;
        if icon_button(ui, pos2(tools.min.x + 25.0 + 33.0 * i as f32, y), 17.5, g, ink, key, tip, lit).r.clicked() {
            match i {
                0 => a.sheet = Sheet::Run,
                1 => a.toggle_pause(),
                2 => a.set_mini(&ctx, true),
                _ => {
                    a.cfg.on_top = !a.cfg.on_top;
                    a.on_top(&ctx);
                }
            }
        }
    }
    if sw > 60.0 {
        icon(ui.painter(), pos2(find.min.x + 21.0, y), ic::MAGNIFYING_GLASS, 16.0, ink.full(), false);
        let f = Rect::from_min_max(pos2(find.min.x + 38.0, r.min.y), pos2(find.max.x - 34.0, r.max.y));
        let mut s = std::mem::take(&mut a.find);
        if std::mem::take(&mut a.focus_find) {
            ctx.memory_mut(|m| m.request_focus(Id::unique("search")));
            let mut st = egui::text_edit::TextEditState::load(&ctx, Id::unique("search")).unwrap_or_default();
            let n = egui::text::CCursor::new(s.chars().count());
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(n)));
            st.store(&ctx, Id::unique("search"));
        }
        let e = field(ui, f, "search", &mut s, "Find", ink, 14.0);
        if e.changed() && a.page == Page::Home && !s.is_empty() {
            a.page = Page::Apps;
        }
        a.find = s;
        if !a.find.is_empty() && icon_button(ui, pos2(find.max.x - 20.0, y), 12.5, ic::X, ink, "unfind", "Clear", false).r.clicked() {
            a.find.clear();
        }
    }
    window_buttons(a, ui, page, ink);
}

// ------------------------------------------------------------ menus

pub fn item(glyph: &'static str, label: &str, right: &str, act: Act) -> Item {
    Item { glyph, label: label.into(), right: right.into(), on: false, act: Some(act) }
}
pub fn rule() -> Item {
    Item { glyph: "", label: String::new(), right: String::new(), on: false, act: None }
}
/// Everything that can be done with a program or a process.
pub fn open_menu(a: &mut App, ctx: &egui::Context, at: Pos2, s: Sel) {
    let v = a.procs(&s);
    let (Some(p), Some(g)) = (v.first(), a.group_of(&s)) else { return };
    let whole = matches!(s, Sel::Group(_));
    let mut m = vec![];
    if v.iter().any(|p| !p.windows.is_empty()) {
        m.push(item(ic::ARROW_SQUARE_OUT, "Bring to the front", "", Act::Show(s.clone())));
        m.push(item(ic::X_CIRCLE, "Close", "", Act::Close(s.clone())));
    }
    m.push(item(ic::PROHIBIT, "End", "Del", Act::End(s.clone())));
    if !whole && a.tree(p.key()).len() > 1 {
        m.push(item(ic::TREE_STRUCTURE, "End with all it started", "", Act::EndTree(p.key())));
    }
    if !p.path.is_empty() && p.services.is_empty() {
        m.push(item(ic::ARROW_CLOCKWISE, "Start again", "", Act::Restart(s.clone())));
    }
    let paused = v.iter().all(|p| p.paused);
    m.push(item(if paused { ic::PLAY } else { ic::PAUSE }, if paused { "Go on" } else { "Pause" }, "", Act::Pause(s.clone(), !paused)));
    m.push(rule());
    let eco = v.iter().any(|p| p.eco);
    m.push(Item { on: eco, ..item(ic::LEAF, "Efficiency mode", "", Act::Eco(s.clone(), !eco)) });
    if g.kind != crate::probe::Kind::Windows {
        let on = a.boost.as_ref().is_some_and(|b| b.key == g.key);
        m.push(Item { on, ..item(ic::LIGHTNING, "Put first", "", Act::Boost(g.key.clone())) });
    }
    m.push(item(ic::GAUGE, "Priority", act::priority_name(p.priority), Act::Priorities(s.clone())));
    m.push(item(ic::CPU, "Processor cores", "", Act::Cores(s.clone())));
    if a.cfg.rules.contains_key(&*g.key) {
        m.push(Item { on: true, ..item(ic::BOOKMARK_SIMPLE, "Always like this", "", Act::Never(g.key.to_string())) });
    } else {
        m.push(item(ic::BOOKMARK_SIMPLE, "Always like this", "", Act::Always(s.clone())));
    }
    m.push(item(ic::DROP_HALF_BOTTOM, "Give back unused memory", "", Act::Trim(s.clone())));
    m.push(rule());
    if a.cfg.pins.iter().any(|p| p.key == *g.key) {
        m.push(item(ic::EYE_SLASH, "Stop watching", "", Act::Unpin(g.key.to_string())));
        m.push(item(ic::BELL, "Alerts", "", Act::Watch(g.key.to_string())));
    } else {
        m.push(item(ic::EYE, "Watch", "", Act::Pin(s.clone())));
    }
    if !p.path.is_empty() {
        m.push(item(ic::FOLDER_OPEN, "Show in folder", "", Act::Reveal(p.path.to_string())));
        m.push(item(ic::INFO, "Properties", "", Act::Properties(p.path.to_string())));
        m.push(item(ic::GLOBE, "Look it up", "", Act::Search(format!("{} {}", p.name, p.title()))));
        m.push(item(ic::COPY, "Copy path", "", Act::Copy(p.path.to_string())));
    }
    if a.page != Page::Details {
        m.push(item(ic::LIST_BULLETS, "Show in Details", "", Act::Details(p.key())));
    } else {
        m.push(item(ic::FILE_ARROW_DOWN, "Save its memory to a file", "", Act::Dump(p.key())));
    }
    a.menu = Some(Menu { at, items: m, born: ctx.time() });
}
fn menu(a: &mut App, ui: &mut Ui, full: Rect) {
    let ctx = ui.ctx().clone();
    let away = shield(ui, full, "menu");
    let Some(m) = &a.menu else { return };
    let rh = |i: &Item| if i.act.is_some() { 32.0 } else { 11.0 };
    let h = m.items.iter().map(rh).sum::<f32>() + 16.0;
    let size = vec2(258.0, h.min(full.height() - 16.0));
    let squeeze = ((size.y - 16.0) / (h - 16.0)).min(1.0);
    // opens towards wherever there is room
    let mut at = m.at + vec2(2.0, 2.0);
    let below = at.y + size.y < full.max.y - 8.0;
    if !below {
        at.y = (full.max.y - 8.0 - size.y).max(full.min.y + 8.0).min(at.y);
    }
    at.x = if at.x + size.x > full.max.x - 8.0 { (m.at.x - size.x).max(8.0) } else { at.x };
    let id = Id::unique("menuk");
    if ctx.data(|d| d.get_temp::<f64>(id) != Some(m.born)) {
        ctx.data_mut(|d| d.insert_temp(id, m.born));
        spring_reset(&ctx, id.with("s"), 0.0);
    }
    let k = spring(&ctx, id.with("s"), 1.0, 520.0, 32.0);
    let r = Rect::from_min_size(at, size);
    let from = Rect::from_center_size(pos2(m.at.x.clamp(r.min.x + 20.0, r.max.x - 20.0), m.at.y.clamp(r.min.y + 16.0, r.max.y - 16.0)), vec2(40.0, 32.0));
    let g = lerp_rect(from, r, k);
    let ink = Glass::sheet(vec![Drop::new(g, 24.0)]).alpha(k.clamp(0.0, 1.0)).paint(ui.painter(), &a.fx, "menu").fade_to(((k - 0.45) / 0.5).clamp(0.0, 1.0));
    shield(ui, r, "menubody");
    let mut hit = None;
    let mut y = r.min.y + 8.0;
    for (i, it) in m.items.iter().enumerate() {
        let q = Rect::from_min_size(pos2(r.min.x + 8.0, y), vec2(r.width() - 16.0, rh(it) * squeeze));
        y += q.height();
        match &it.act {
            Some(act) => {
                let right = if it.on && it.right.is_empty() { "On" } else { &it.right };
                if row(ui, q, ink, ("menu", i), &it.label, right, it.on, it.glyph) {
                    hit = Some(act.clone());
                }
            }
            None => _ = ui.painter().hline(q.min.x + 10.0..=q.max.x - 10.0, q.center().y, egui::Stroke::new(1.0, ink.a(0.14))),
        }
    }
    if let Some(act) = hit {
        a.menu = None;
        // ending asks first where it matters
        if let Act::End(s) = act { a.ask_end(&ctx, s) } else { a.perform(&ctx, act) }
    } else if away.clicked() || away.secondary_clicked() || away.drag_started() {
        a.menu = None;
    }
}

fn notices(a: &mut App, ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let Some(Notice { text: t, at, bad }) = &a.notice else { return };
    let (t, bad, age) = (t.clone(), *bad, at.elapsed().as_secs_f32());
    let life = if bad { 6.0 } else { 2.8 };
    if age > life {
        a.notice = None;
        return;
    }
    let k = (age / 0.18).min((life - age) / 0.3).clamp(0.0, 1.0);
    ctx.request_repaint_after(Duration::from_millis(if k < 1.0 { 16 } else { 100 }));
    let tw = width(ui.painter(), &t, 14.0, 500).min(area.width() - 160.0);
    let r = Rect::from_center_size(pos2(area.center().x, area.max.y - 40.0 + 14.0 * (1.0 - k)), vec2(tw + 44.0 + if bad { 26.0 } else { 0.0 }, 42.0));
    let ink = Glass::sheet(vec![Drop::pill(r)]).alpha(k).paint(ui.painter(), &a.fx, "notice");
    let mut x = r.min.x + 22.0;
    if bad {
        icon(ui.painter(), pos2(x + 6.0, r.center().y), ic::WARNING_CIRCLE, 18.0, ink.full(), true);
        x += 26.0;
    }
    line(ui.painter(), pos2(x, r.center().y), Align2::LEFT_CENTER, &t, 14.0, 500, ink.full(), tw + 2.0);
}

// ------------------------------------------------------------ questions

struct Ask<'a> {
    title: String,
    body: String,
    buttons: Vec<(&'a str, bool)>,
}
/// A question on glass. Returns which button was pressed.
fn ask(a: &App, ui: &mut Ui, full: Rect, q: Ask, w: f32, extra: f32, mut draw: impl FnMut(&mut Ui, Rect, Ink)) -> Option<usize> {
    let ctx = ui.ctx().clone();
    let k = spring(&ctx, Id::unique("sheetk"), 1.0, 420.0, 28.0);
    ui.painter().rect_filled(full, 0.0, Color32::from_rgba_unmultiplied(8, 4, 14, (120.0 * k.clamp(0.0, 1.0)) as u8));
    let w = w.min(full.width() - 40.0);
    let g = ui.painter().layout(q.body.clone(), font(500, 14.5), Color32::WHITE, w - 60.0);
    let gh = if q.body.is_empty() { 0.0 } else { g.size().y };
    let h = 76.0 + gh + extra + 74.0;
    let r = Rect::from_center_size(full.center(), vec2(w, h) * (0.92 + 0.08 * k));
    let ink = Glass::sheet(vec![Drop::new(r, 32.0)]).paint(ui.painter(), &a.fx, "sheet");
    shield(ui, r, "sheetbody");
    line(ui.painter(), pos2(r.min.x + 30.0, r.min.y + 38.0), Align2::LEFT_CENTER, &q.title, 21.0, 700, ink.full(), w - 60.0);
    ui.painter().galley_with_override_text_color(pos2(r.min.x + 30.0, r.min.y + 62.0), g, ink.a(0.85));
    if extra > 0.0 {
        draw(ui, Rect::from_min_size(pos2(r.min.x + 30.0, r.min.y + 70.0 + gh), vec2(w - 60.0, extra)), ink);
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
    if ctx.input(|i| i.key_pressed(Key::Enter)) {
        hit = q.buttons.iter().position(|b| b.1).or(hit);
    }
    hit
}
fn knobs(a: &App, ui: &Ui, k: Vec<Drop>, id: &str) {
    if k.is_empty() {
        return;
    }
    let mut g = Glass::clear(k).merge(1.0);
    (g.bevel, g.thick, g.blur, g.calm, g.shadow) = (10.0, 8.0, 0.0, 0.0, 0.8);
    g.tint = [1.0, 1.0, 1.0, 0.45];
    g.paint(ui.painter(), &a.fx, id);
}
fn sheet(a: &mut App, ui: &mut Ui, full: Rect) {
    let ctx = ui.ctx().clone();
    let away = shield(ui, full, "sheet").clicked();
    let accent = a.theme().accent;
    let mut now = std::mem::replace(&mut a.sheet, Sheet::None);
    let mut done = away;
    match &mut now {
        Sheet::None => {}
        Sheet::Ask { title, body, go, act } => {
            let q = Ask { title: title.clone(), body: body.clone(), buttons: vec![(go, true), ("Cancel", false)] };
            if let Some(i) = ask(a, ui, full, q, 420.0, 0.0, |_, _, _| {}) {
                done = true;
                if i == 0 {
                    let x = act.clone();
                    a.perform(&ctx, x);
                }
            }
        }
        Sheet::Leave => {
            let q = Ask { title: "Quit Pulse?".into(), body: String::new(), buttons: vec![("Quit", true), ("Cancel", false)] };
            if let Some(i) = ask(a, ui, full, q, 360.0, 0.0, |_, _, _| {}) {
                done = true;
                if i == 0 {
                    a.leaving = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
        Sheet::Run => {
            let (mut s, mut admin) = (std::mem::take(&mut a.run_line), a.run_admin);
            let mut k = vec![];
            let q = Ask { title: "Run".into(), body: String::new(), buttons: vec![("Run", true), ("Cancel", false)] };
            let hit = ask(a, ui, full, q, 520.0, 108.0, |ui, r, ink| {
                let b = Rect::from_min_size(r.min, vec2(r.width(), 46.0));
                ui.painter().rect_filled(b, 16.0, ink.a(0.10));
                let e = field(ui, b.shrink2(vec2(18.0, 0.0)), "runline", &mut s, "A program, a file, a folder or an address", ink, 15.5);
                if !e.has_focus() && !e.lost_focus() {
                    e.request_focus();
                }
                text(ui.painter(), pos2(r.min.x + 4.0, r.min.y + 78.0), Align2::LEFT_CENTER, "As administrator", 14.5, 500, ink.full());
                toggle(ui, pos2(r.max.x - 28.0, r.min.y + 78.0), "runadmin", &mut admin, ink.full(), accent, &mut k);
            });
            knobs(a, ui, k, "runknob");
            (a.run_line, a.run_admin) = (s, admin);
            if let Some(i) = hit {
                done = true;
                if i == 0 && !a.run_line.trim().is_empty() {
                    let l = std::mem::take(&mut a.run_line);
                    let test = crate::testing();
                    a.spawn(&ctx, move || News::Did("Started".into(), if test { Ok(()) } else { act::run(&l, admin) }));
                }
            }
        }
        Sheet::Cores { who, name, mask, all } => {
            let n = (0..64).filter(|i| *all >> i & 1 == 1).count();
            let cols = 8usize;
            let rows = n.div_ceil(cols);
            let q = Ask { title: format!("Cores for {name}"), body: String::new(), buttons: vec![("Done", true), ("All", false), ("Cancel", false)] };
            let on_a = on_accent(a);
            let hit = ask(a, ui, full, q, 500.0, rows as f32 * 50.0 + 6.0, |ui, r, ink| {
                let w = r.width() / cols as f32;
                for i in 0..n {
                    let q = Rect::from_min_size(pos2(r.min.x + w * (i % cols) as f32, r.min.y + 50.0 * (i / cols) as f32), vec2(w, 50.0)).shrink(4.0);
                    let t = touch(ui, q, ("core", i), &format!("Core {i}"));
                    if t.r.clicked() && (*mask ^ (1 << i)) != 0 {
                        *mask ^= 1 << i;
                    }
                    let on = *mask >> i & 1 == 1;
                    ui.painter().rect_filled(q.expand(1.5 * t.hover - 2.0 * t.press), 13.0, if on { accent } else { ink.a(0.12) });
                    text(ui.painter(), q.center(), Align2::CENTER_CENTER, &i.to_string(), 14.5, 600, if on { on_a } else { ink.full() });
                }
            });
            match hit {
                Some(0) => {
                    done = true;
                    let (m, v) = (*mask, a.procs(who));
                    let line = vec![crate::app::for_admin("affinity", Some(m.to_string()), &v)];
                    a.task(&ctx, format!("{name} uses {} cores", m.count_ones()), move || v.iter().map(|p| act::set_affinity(p, m)).fold(Ok(()), |a, b| a.and(b)), line);
                }
                Some(1) => *mask = *all,
                Some(_) => done = true,
                None => {}
            }
        }
        Sheet::Watch(key) => {
            let Some(i) = a.cfg.pins.iter().position(|p| p.key == *key) else { return };
            let mut p = a.cfg.pins[i].clone();
            let most = (a.snap.mem.total / 1_048_576) as f32;
            let q = Ask { title: p.name.clone(), body: String::new(), buttons: vec![("Done", true), ("Stop watching", false)] };
            let mut k = vec![];
            let hit = ask(a, ui, full, q, 500.0, 4.0 * 48.0, |ui, r, ink| {
                let mut y = r.min.y + 24.0;
                for (n, v, max, step, unit) in [("Tell me above", &mut p.cpu, 100.0, 5.0, 0), ("Tell me above", &mut p.mem, most, 256.0, 1)] {
                    icon(ui.painter(), pos2(r.min.x + 10.0, y), if unit == 0 { ic::CPU } else { ic::MEMORY }, 19.0, ink.full(), false);
                    text(ui.painter(), pos2(r.min.x + 32.0, y), Align2::LEFT_CENTER, n, 14.5, 500, ink.full());
                    let s = Rect::from_min_max(pos2(r.min.x + 160.0, y - 8.0), pos2(r.max.x - 82.0, y + 8.0));
                    if slider(ui, s, &format!("limit{unit}"), v, 0.0, max, ink, &mut k) {
                        *v = (*v / step).round() * step;
                    }
                    let t = if *v <= 0.0 { "Never".into() } else if unit == 0 { format!("{v:.0}%") } else { know::bytes((*v as u64) << 20) };
                    text(ui.painter(), pos2(r.max.x, y), Align2::RIGHT_CENTER, &t, 13.5, 600, ink.full());
                    y += 48.0;
                }
                for (n, g, v) in [("Tell me when it closes", ic::BELL, &mut p.closes), ("Start it again when it stops", ic::ARROW_CLOCKWISE, &mut p.keep)] {
                    icon(ui.painter(), pos2(r.min.x + 10.0, y), g, 19.0, ink.full(), false);
                    text(ui.painter(), pos2(r.min.x + 32.0, y), Align2::LEFT_CENTER, n, 14.5, 500, ink.full());
                    toggle(ui, pos2(r.max.x - 26.0, y), n, v, ink.full(), accent, &mut k);
                    y += 48.0;
                }
            });
            knobs(a, ui, k, "watchknob");
            a.cfg.pins[i] = p;
            if let Some(h) = hit {
                done = true;
                if h == 1 {
                    a.cfg.pins.remove(i);
                }
            }
        }
    }
    if done {
        spring_reset(&ctx, Id::unique("sheetk"), 0.0);
    } else if matches!(a.sheet, Sheet::None) {
        a.sheet = now;
    }
}

// ------------------------------------------------------------ the small view

pub fn mini(a: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let full = ctx.content_rect();
    a.room(ui, 0.8);
    let ink = room_ink(a);
    let grab = ui.interact(full, Id::unique("minigrab"), Sense::click_and_drag());
    if grab.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    let big = grab.double_clicked();
    let near = ctx.pointer_hover_pos().is_some();
    let k = spring(&ctx, Id::unique("minik"), if near { 1.0 } else { 0.0 }, 300.0, 30.0).clamp(0.0, 1.0);
    let s = a.snap.clone();
    let tr = a.shared.trail.lock().unwrap();
    let mut rows = vec![("Processor", "cpu", know::percent(s.cpu), 100.0), ("Memory", "mem", know::percent(s.mem_part()), 100.0)];
    if !s.gpus.is_empty() {
        rows.push(("Graphics", "gpu", know::percent(s.gpu_busy()), 100.0));
    }
    rows.push(("Disk", "disk", know::percent(s.disk_busy()), 100.0));
    rows.push(("Network", "net", know::bits(s.net_rate()), 0.0));
    let lines: Vec<Vec<f32>> = rows.iter().map(|r| tr.line(r.1)).collect();
    drop(tr);
    let accent = a.theme().accent;
    let mut y = full.min.y + 24.0;
    for ((n, _, v, max), l) in rows.iter().zip(&lines) {
        text(ui.painter(), pos2(full.min.x + 18.0, y), Align2::LEFT_CENTER, n, 13.5, 500, ink.a(0.8));
        let g = Rect::from_min_max(pos2(full.min.x + 100.0, y - 10.0), pos2(full.max.x - 96.0, y + 10.0));
        let m = if *max > 0.0 { *max } else { l.iter().copied().fold(125_000.0, f32::max) };
        crate::pages::spark(ui.painter(), g, l, m, accent);
        // the buttons need the corner while the pointer is here
        let alpha = if y < full.min.y + 40.0 { 1.0 - k } else { 1.0 };
        text(ui.painter(), pos2(full.max.x - 18.0, y), Align2::RIGHT_CENTER, v, 14.0, 600, fade(ink.full(), alpha));
        y += 32.0;
    }
    if !a.cfg.pins.is_empty() {
        ui.painter().hline(full.min.x + 18.0..=full.max.x - 18.0, y - 8.0, egui::Stroke::new(1.0, ink.a(0.14)));
        y += 10.0;
        for p in a.cfg.pins.clone().iter().take(8) {
            let g = s.group(&p.key);
            let path: Arc<str> = p.path.as_str().into();
            a.icons.paint(ui.painter(), pos2(full.min.x + 28.0, y), 20.0, &path, ink.full());
            line(ui.painter(), pos2(full.min.x + 46.0, y), Align2::LEFT_CENTER, &p.name, 13.5, 500, ink.full(), full.width() - 184.0);
            let r = g.map_or("Closed".into(), |g| format!("{}   {}", know::percent(g.cpu), know::bytes(g.mem)));
            text(ui.painter(), pos2(full.max.x - 18.0, y), Align2::RIGHT_CENTER, &r, 13.0, 600, ink.a(if g.is_some() { 1.0 } else { 0.5 }));
            y += 34.0;
        }
    }
    let mut out = big;
    if k > 0.02 {
        let i = Ink(ink.0, k);
        out |= icon_button(ui, pos2(full.max.x - 54.0, full.min.y + 22.0), 15.0, ic::ARROWS_OUT_SIMPLE, i, "minibig", "Whole window", false).r.clicked();
        if icon_button(ui, pos2(full.max.x - 24.0, full.min.y + 22.0), 15.0, ic::X, i, "minishut", "Close", false).r.clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
    if out {
        a.cfg.mini = Some(crate::system::place(a.hwnd));
        a.set_mini(&ctx, false);
    }
}

/// What a tip says and what its button does.
pub fn tip(a: &App, t: &Tip) -> (&'static str, String, &'static str, Act) {
    let name = |k: &str| a.snap.group(k).map_or(k.to_string(), |g| g.name.to_string());
    let sel = |k: &str| Sel::Group(k.into());
    match t {
        Tip::Hung(k) => (ic::HOURGLASS_HIGH, format!("{} is not answering", name(k)), "End", Act::End(sel(k))),
        Tip::Memory(k, n) => (ic::MEMORY, format!("Memory is nearly full. {} uses {}", name(k), know::bytes(*n)), "Close", Act::Close(sel(k))),
        Tip::Busy(k, c) => (ic::CPU, format!("{} keeps {} of the processor busy", name(k), know::percent(*c)), "Slow it", Act::Eco(sel(k), true)),
        Tip::DiskFull(d, n) => (ic::HARD_DRIVE, format!("{d} has {} left", know::bytes(*n)), "Clean up", Act::Go(Page::Cleanup)),
        Tip::Uptime(s) => (ic::CLOCK, format!("On for {} without a restart", know::span(*s)), "", Act::Go(Page::Home)),
        Tip::Starters(n) => (ic::ROCKET_LAUNCH, format!("{n} programs start with Windows"), "Choose", Act::Go(Page::Startup)),
    }
}
