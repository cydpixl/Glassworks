//! The main window: every snip, the bug list, and settings.
use crate::gfx::*;
use crate::shot::Img;
use crate::store::{self, Bug, Snip};
use crate::ui::*;
use crate::{Act, Do, Note, ic, post, sys};
use std::collections::HashMap;
use std::path::PathBuf;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub struct Library {
    page: usize,
    snips: Vec<Snip>,
    bugs: Vec<Bug>,
    find: Field,
    finding: bool,
    scroll: [f32; 3],
    tall: f32,
    pics: HashMap<u64, Option<Img>>,
    status: Option<(String, f32)>,
}
impl Library {
    pub fn new(page: usize) -> Library {
        Library { page, snips: store::snips(), bugs: store::bugs(), find: Field::default(), finding: false, scroll: [0.0; 3], tall: 0.0, pics: HashMap::new(), status: None }
    }
    /// A small picture, read from disk the first time it is seen. At most a few each frame.
    fn pic(&mut self, key: u64, file: impl FnOnce() -> PathBuf, budget: &mut u32) -> Option<&Img> {
        if !self.pics.contains_key(&key) && *budget > 0 {
            *budget -= 1;
            let i = Img::load(&file()).map(|i| {
                let k = (520.0 / i.w.max(1) as f32).min(1.0);
                if k < 1.0 { i.resize((i.w as f32 * k) as usize, (i.h as f32 * k) as usize) } else { i }
            });
            self.pics.insert(key, i);
        }
        self.pics.get(&key)?.as_ref()
    }
    fn shown(&self) -> Vec<Snip> {
        let q = self.find.s.to_lowercase();
        let q: Vec<&str> = q.split_whitespace().collect();
        self.snips
            .iter()
            .filter(|s| {
                let all = format!("{} {} {} {}", s.title, s.app, s.when, s.text).to_lowercase();
                q.iter().all(|w| all.contains(w))
            })
            .cloned()
            .collect()
    }
}
/// "2026-12-25 01:20:09" becomes "Today, 1:20 AM".
fn friendly(when: &str) -> String {
    let now = sys::now();
    let (Some(day), Some(time)) = (when.get(..10), when.get(11..16)) else { return when.into() };
    let h: u32 = time[..2].parse().unwrap_or(0);
    let t = format!("{}:{} {}", if h % 12 == 0 { 12 } else { h % 12 }, &time[3..], if h < 12 { "AM" } else { "PM" });
    if now.starts_with(day) {
        return format!("Today, {t}");
    }
    let m = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let n = |a: usize, b: usize| day.get(a..b).and_then(|s| s.parse::<usize>().ok()).unwrap_or(1);
    let y = if now.get(..4) == day.get(..4) { String::new() } else { format!(" {}", &day[..4]) };
    format!("{} {}{y}, {t}", m[(n(5, 7).max(1) - 1).min(11)], n(8, 10))
}
const M: f32 = 12.0;
const RAIL: f32 = 208.0;
/// Where a page starts, below the glass along the top.
const TOP: f32 = 66.0;

impl View for Library {
    fn note(&mut self, n: &Note) {
        match n {
            Note::Page(n) => self.page = *n,
            Note::Closing if sys::listening() => return sys::listen(false),
            Note::Status { head, sub, .. } => self.status = Some((if sub.is_empty() { head.clone() } else { format!("{head}. {sub}") }, 4.0)),
            Note::Closing | Note::Pic(..) | Note::Thumb(..) => return,
            Note::Ready(r) => drop(self.pics.remove(&r.snip.id)),
        }
        self.snips = store::snips();
        self.bugs = store::bugs();
    }
    fn char(&mut self, c: char) {
        if self.page == 0 {
            // typing anywhere searches
            self.finding = true;
            self.find.put(&c.to_string());
            self.scroll[0] = 0.0;
        }
    }
    fn key(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        // usually the hook hears it first; this is for when a game keeps the hook out
        if sys::listening() {
            return sys::heard(ctrl as u8 * sys::CTRL | shift as u8 * sys::SHIFT, k.0);
        }
        if !store::cfg().welcomed {
            if k == VK_RETURN {
                store::change(|c| c.welcomed = true);
            }
            return;
        }
        match k {
            VK_ESCAPE if self.page == 0 && !self.find.s.is_empty() => self.find = Field::default(),
            VK_ESCAPE => post(Act::CloseTop),
            VK_NEXT => self.scroll[self.page] += 400.0,
            VK_PRIOR => self.scroll[self.page] -= 400.0,
            VK_F if ctrl => (self.page, self.finding) = (0, true),
            VK_1 | VK_2 | VK_3 if ctrl => self.page = (k.0 - VK_1.0) as usize,
            _ if self.finding && self.page == 0 => drop(self.find.key(k, ctrl)),
            _ => {}
        }
    }
    fn frame(&mut self, ui: &mut Ui) {
        if !store::cfg().welcomed {
            ui.room(1.0);
            return welcome(ui);
        }
        let want = if self.page == 0 { 1.0 } else { 0.6 };
        let show = ui.spring("show", want);
        ui.room(show);
        self.scroll[self.page] -= ui.i.wheel * 110.0;
        self.scroll[self.page] = self.scroll[self.page].clamp(0.0, (self.tall - ui.h).max(0.0));
        let off = ui.spring(("scroll", self.page), self.scroll[self.page]);
        let real = ui.i;
        let body = R { l: M + RAIL + 24.0, t: 0.0, r: ui.w - 28.0, b: ui.h };
        // what has scrolled under the top cannot be clicked
        if ui.free() && (ui.i.at.y < TOP - 8.0 || ui.i.at.x < body.l - 10.0) {
            ui.i.at = p(-999.0, -999.0);
        }
        ui.under = true;
        let mut budget = 3;
        // a new page rises into place
        let rise = ui.spring_from(("rise", self.page), 18.0, 0.0);
        let y0 = TOP + rise - off;
        self.tall = match self.page {
            0 => self.snips_page(ui, body, y0, &mut budget),
            1 => self.bugs_page(ui, body, y0, &mut budget),
            _ => self.settings_page(ui, body, y0),
        } + TOP + 40.0;
        if budget == 0 {
            ui.busy = true;
        }
        ui.under = false;
        ui.i.at = real.at;
        self.rail(ui);
        self.bar(ui);
        ui.flash(&mut self.status, ui.h - 44.0);
    }
}
impl Library {
    fn rail(&mut self, ui: &mut Ui) {
        let a = r(M, M, RAIL, ui.h - M * 2.0);
        let g = ui.g;
        ui.ink = ui.glass(Glass::sheet(vec![Drop::new(a, 26.0)]), "rail");
        let ink = ui.ink;
        logo(g, p(a.l + 28.0, a.t + 28.0), 34.0, 1.0);
        let open = self.bugs.iter().filter(|b| !b.done).count();
        let rows = [(ic::IMAGES, "Snips", self.snips.len()), (ic::BUG, "Bugs", open), (ic::GEAR_SIX, "Settings", 0)];
        let place = |n: usize| if n == 2 { a.b - 42.0 } else { a.t + 50.0 + 34.0 * n as f32 };
        let to = place(self.page);
        let y = ui.spring("raildrop", to);
        let pull = ((y - to).abs() * 0.16).min(12.0);
        ui.bead(r(a.l + 8.0 + pull * 0.4, y - pull * 0.5, RAIL - 16.0 - pull * 0.8, 33.0 + pull), 14.0, "rail");
        for (n, (glyph, name, count)) in rows.into_iter().enumerate() {
            let q = r(a.l + 8.0, place(n), RAIL - 16.0, 33.0);
            if self.row(ui, q, glyph, name, n == self.page) {
                self.page = n;
                self.finding = false;
                self.scroll[n] = 0.0;
                self.bugs = store::bugs();
                ui.busy = true;
            }
            if count > 0 {
                let s = count.to_string();
                g.text(&s, p(q.r - 12.0 - core().width(&s, 12.5, 500), q.c().y), Al::L, 12.5, 500, ink.dim(), 60.0);
            }
        }
        let y = a.t + 50.0 + 68.0;
        g.line(p(a.l + 20.0, y + 7.0), p(a.r - 20.0, y + 7.0), 1.0, ink.a(0.14));
        for (n, (glyph, name)) in [(ic::SCISSORS, "New snip"), (ic::IMAGE, "Open a picture"), (ic::FOLDER_OPEN, "Snips folder"), (ic::FOLDER, "Bugs folder")].into_iter().enumerate() {
            if self.row(ui, r(a.l + 8.0, y + 14.0 + 34.0 * n as f32, RAIL - 16.0, 33.0), glyph, name, false) {
                match n {
                    0 => post(Act::SnipSoon),
                    1 => post(Act::PickPicture),
                    2 => sys::open_folder(&PathBuf::from(store::cfg().snip_dir)),
                    _ => sys::open_folder(&store::bug_dir()),
                }
            }
        }
    }
    fn row(&self, ui: &mut Ui, q: R, glyph: &str, name: &str, on: bool) -> bool {
        let k = id(("row", name));
        let hit = ui.click(q, k);
        let (h, d) = ui.feel(q, k);
        if !on {
            ui.g.round(q, 14.0, ui.ink.a(0.09 * h));
        }
        ui.g.icon(glyph, p(q.l + 19.0 + 2.5 * h, q.c().y), 18.0 + 1.5 * h - 1.5 * d, ui.ink.full(), on);
        ui.g.text(name, p(q.l + 38.0 + 2.5 * h, q.c().y), Al::L, 14.0, if on { 600 } else { 500 }, ui.ink.full(), q.w() - 60.0);
        hit
    }
    /// The glass along the top: what this page can do, and the window buttons.
    fn bar(&mut self, ui: &mut Ui) {
        let right = ui.w - WIN - 16.0;
        let mut drops = vec![];
        let want = if self.finding || !self.find.s.is_empty() { 340.0 } else { 230.0 };
        let w = ui.spring("findw", want);
        let find = r(right - w, M, w, 40.0);
        let hand = "Hand to agent";
        let hw = ui.pill_w(ic::PAPER_PLANE_TILT, hand, 32.0) + 8.0;
        let go = r(right - hw, M, hw, 40.0);
        let open = self.bugs.iter().any(|b| !b.done);
        match self.page {
            0 => drops.push(Drop::pill(find).lift(if self.finding { 0.5 } else { 0.0 })),
            1 if open => drops.push(Drop::pill(go)),
            _ => {}
        }
        top(ui, drops);
        if self.page == 0 {
            let mut on = self.finding;
            ui.field(&mut self.find, "find", find, ic::MAGNIFYING_GLASS, "Find a word in a snip", &mut on);
            self.finding = on;
            if !self.find.s.is_empty() && ui.icon("clearfind", p(find.r - 20.0, find.c().y), ic::X, 13.0, "Clear", false) {
                self.find = Field::default();
            }
        } else if self.page == 1 && open && ui.pill("hand", go.grow(-4.0), ic::PAPER_PLANE_TILT, hand, true) {
            post(Act::HandBugs);
        }
    }
    fn head(ui: &Ui, body: R, y: f32, title: &str, sub: &str) {
        ui.g.text(title, p(body.l + 2.0, y + 32.0), Al::L, 33.0, 700, ui.ink.full(), body.w());
        ui.g.text(sub, p(body.l + 4.0, y + 66.0), Al::L, 14.5, 500, ui.ink.a(0.75), body.w());
    }
    fn snips_page(&mut self, ui: &mut Ui, body: R, y0: f32, budget: &mut u32) -> f32 {
        let g = ui.g;
        let ink = ui.ink;
        let mid = p(body.c().x, ui.h / 2.0);
        if self.snips.is_empty() {
            empty(ui, mid, ic::SCISSORS, "Nothing here yet", "");
            return 0.0;
        }
        let list = self.shown();
        let today = sys::now()[..10].to_string();
        let n = self.snips.iter().filter(|s| s.when.starts_with(&today)).count();
        let all = if self.snips.len() == 1 { "1 snip".into() } else { format!("{} snips", self.snips.len()) };
        Self::head(ui, body, y0, "Snips", &if n > 0 { format!("{n} today \u{b7} {all}") } else { all });
        if list.is_empty() {
            empty(ui, mid, ic::MAGNIFYING_GLASS, "No snips have those words", "");
            return 0.0;
        }
        let gap = 14.0;
        let cols = ((body.w() + gap) / (236.0 + gap)).floor().max(2.0);
        let cw = (body.w() - gap * (cols - 1.0)) / cols;
        let (ph, ch) = ((cw - 16.0) * 0.6, (cw - 16.0) * 0.6 + 70.0);
        for (n, s) in list.iter().enumerate() {
            let (cx, cy) = (n % cols as usize, n / cols as usize);
            let card = r(body.l + cx as f32 * (cw + gap), y0 + 96.0 + cy as f32 * (ch + gap), cw, ch);
            if card.b < -20.0 || card.t > ui.h {
                continue;
            }
            // the small buttons on top claim the pointer before the card does
            let k = id(("snip", s.id));
            let hot = ui.i.at.x > 0.0 && card.has(ui.i.at) && (ui.free() || ui.held(k));
            let h = ui.spring(("sh", s.id), if hot { 1.0 } else { 0.0 }).clamp(0.0, 1.0);
            let a = card.grow(2.0 * h);
            g.round(a, 20.0, ink.a(0.085 + 0.05 * h));
            let pic = r(a.l + 8.0, a.t + 8.0, a.w() - 16.0, ph + 4.0 * h);
            g.round(pic, 14.0, ink.a(0.07));
            if self.pic(s.id, || s.thumb(), budget).is_some()
                && let Some(Some(i)) = self.pics.get(&s.id)
            {
                g.cover_from(s.id, i, pic, 14.0, 1.0, 0.0);
            }
            if h > 0.02 {
                let bs = [(ic::COPY, "Copy", Do::Copy), (ic::BUG, "Add to Bugs", Do::Bug), (ic::ROBOT, "Send to agent", Do::Agent), (ic::PUSH_PIN, "Pin on top", Do::Pin), (ic::TRASH, "Delete", Do::Delete)];
                let bw = bs.len() as f32 * 33.0 + 10.0;
                let b = r(pic.c().x - bw / 2.0, pic.b - 48.0 + 10.0 * (1.0 - h), bw, 40.0);
                ui.ink = ui.glass(Glass::clear(vec![Drop::pill(b)]).alpha(h), ("cardbar", s.id));
                if h > 0.6 {
                    for (i, (glyph, tip, what)) in bs.into_iter().enumerate() {
                        if ui.icon(&format!("{}{i}", s.id), p(b.l + 21.5 + 33.0 * i as f32, b.c().y), glyph, 16.0, tip, false) {
                            post(Act::DoSaved(what, s.clone()));
                        }
                    }
                }
                ui.ink = ink;
            }
            if ui.click(card, k) {
                post(Act::DoSaved(Do::Edit, s.clone()));
            }
            g.text(&s.name(), p(a.l + 16.0, pic.b + 20.0), Al::L, 14.0, 600, ink.full(), a.w() - 32.0);
            g.text(&friendly(&s.when), p(a.l + 16.0, pic.b + 40.0), Al::L, 12.5, 500, ink.dim(), a.w() - 32.0);
        }
        96.0 + (list.len() as f32 / cols).ceil() * (ch + gap)
    }
    fn bugs_page(&mut self, ui: &mut Ui, body: R, y0: f32, budget: &mut u32) -> f32 {
        let g = ui.g;
        let ink = ui.ink;
        if self.bugs.is_empty() {
            empty(ui, p(body.c().x, ui.h / 2.0), ic::BUG, "No bugs yet", "");
            return 0.0;
        }
        let open = self.bugs.iter().filter(|b| !b.done).count();
        let head = match open {
            0 => "All fixed".to_string(),
            1 => "1 to fix".into(),
            n => format!("{n} to fix"),
        };
        Self::head(ui, body, y0, "Bugs", &head);
        let mut y = y0 + 96.0;
        for b in self.bugs.clone() {
            let a = r(body.l, y, body.w(), 112.0);
            y += 124.0;
            if a.b < 0.0 || a.t > ui.h {
                continue;
            }
            g.round(a, 20.0, ink.a(0.085));
            let pic = r(a.l + 10.0, a.t + 10.0, 162.0, 92.0);
            let key = 1 << 60 | b.n as u64;
            let f = b.pic.clone();
            g.round(pic, 13.0, ink.a(0.07));
            let dim = if b.done { 0.5 } else { 1.0 };
            if self.pic(key, || f, budget).is_some()
                && let Some(Some(i)) = self.pics.get(&key)
            {
                g.cover_from(key, i, pic, 13.0, dim, 0.0);
            }
            if ui.click(pic, id(("bugpic", b.n))) {
                sys::reveal(&b.pic.to_string_lossy());
            }
            ui.tooltip(pic, "Show the file");
            let tx = pic.r + 20.0;
            let noted = b.note != store::NO_NOTE && !b.note.is_empty();
            let title = if noted { b.note.clone() } else { format!("Bug {}", b.n) };
            g.text(&title, p(tx, a.t + 34.0), Al::L, 16.0, 600, ink.a(0.96 * dim), a.r - tx - 80.0);
            let sub = if noted { format!("Bug {} \u{b7} {}", b.n, b.place) } else { b.place.clone() };
            g.text(&sub, p(tx, a.t + 58.0), Al::L, 13.5, 500, ink.a(0.72 * dim), a.r - tx - 80.0);
            g.text(&friendly(&b.when), p(tx, a.t + 79.0), Al::L, 12.5, 500, ink.a(0.6 * dim), 300.0);
            let c = p(a.r - 42.0, a.c().y);
            let k = ui.spring(("fixed", b.n), if b.done { 1.0 } else { 0.0 }).clamp(0.0, 1.0);
            g.dot(c, 17.0, ui.t.accent.a(k));
            g.circle(c, 17.0, 1.5, ink.a(0.35 * (1.0 - k)));
            if b.done {
                ui.ink = Ink(ui.t.on_accent(), 1.0);
            }
            if ui.icon(&format!("done{}", b.n), c, ic::CHECK, 18.0, if b.done { "Reopen" } else { "Mark as fixed" }, false) {
                store::set_done(b.n, !b.done);
                self.bugs = store::bugs();
                ui.busy = true;
            }
            ui.ink = ink;
        }
        y - y0
    }
    fn settings_page(&mut self, ui: &mut Ui, body: R, y0: f32) -> f32 {
        let c = store::cfg();
        let wide = body.w().min(760.0);
        let mut s = Set { a: r(body.c().x - wide / 2.0, 0.0, wide, 0.0), y: y0, page: ui.ink, key: "" };
        let inner = wide - 52.0;

        let tall = 166.0 + ROW + themes_h(inner) + 18.0;
        s.group(ui, "Look", if c.follow { 1.0 } else { 1.0 + tall / ROW });
        if s.switch(ui, "Match Stow", c.follow) {
            // start from what is on screen now
            let l = ui.look.clone();
            store::change(|c| (c.follow, c.theme, c.glass, c.motion, c.back) = (!c.follow, l.plain.name.into(), l.glass, l.motion, l.back));
        }
        if !c.follow {
            s.try_glass(ui);
            let v = s.slide(ui, "Liquid glass", c.glass, 1.0);
            if v != c.glass {
                store::change(|c| c.glass = v);
            }
            if let Some(n) = theme_row(ui, r(s.a.l + 26.0, s.y + 8.0, inner, themes_h(inner))) {
                store::change(|c| c.theme = n.into());
                ui.busy = true;
            }
            s.y += themes_h(inner) + 18.0;
        }
        s.end(ui);

        if !c.follow {
            s.group(ui, "Background", (backs_h(inner) + 22.0) / ROW + 6.0);
            if let Some(n) = back_tiles(ui, r(s.a.l + 26.0, s.y + 10.0, inner, backs_h(inner))) {
                store::change(|c| c.back.kind = n.into());
                ui.busy = true;
            }
            s.y += backs_h(inner) + 22.0;
            let own = crate::look::Back { colour: String::new(), ..c.back.clone() }.scene(&ui.look.plain).1.glow;
            let at = s.label(ui, "Background colour", 330.0);
            if let Some(n) = colour_row(ui, at, "backcolour", &c.back.colour, Col(own[0], own[1], own[2], 1.0)) {
                store::change(|c| c.back.colour = n.into());
            }
            let at = s.label(ui, "Accent colour", 330.0);
            let own = ui.look.plain.accent;
            if let Some(n) = colour_row(ui, at, "accent", &c.back.accent, own) {
                store::change(|c| c.back.accent = n.into());
            }
            let v = s.slide(ui, "Background strength", c.back.strength, 1.0);
            if v != c.back.strength {
                store::change(|c| c.back.strength = v);
            }
            let v = s.slide(ui, "Background speed", c.back.speed, 3.0);
            if v != c.back.speed {
                store::change(|c| c.back.speed = v);
            }
            if s.switch(ui, "Background moves", c.motion) {
                store::change(|c| c.motion = !c.motion);
            }
            if s.switch(ui, "Background follows the pointer", c.back.react) {
                store::change(|c| c.back.react = !c.back.react);
            }
            s.end(ui);
        }

        s.group(ui, "Shortcuts", 3.0);
        if s.switch(ui, "Win + Shift + S", c.win_shift_s) {
            store::change(|c| c.win_shift_s = !c.win_shift_s);
            sys::renew_keys();
        }
        if s.switch(ui, "Print Screen", c.print_screen) {
            store::change(|c| c.print_screen = !c.print_screen);
            sys::windows_print_screen(c.print_screen);
            sys::renew_keys();
        }
        let ear = sys::listening();
        let says = if ear { "Press the keys\u{2026}".into() } else { c.key.map_or("Choose".into(), sys::key_name) };
        let w = ui.pill_w(ic::KEYBOARD, &says, 36.0) + 6.0;
        let at = s.label(ui, "Your own shortcut", w + 40.0);
        let b = r(at.x - w, at.y - 18.0, w, 36.0);
        if ui.pill("ownkey", b, ic::KEYBOARD, &says, ear) {
            sys::listen(!ear);
        } else if ear && ui.i.pressed && !b.has(ui.i.at) {
            sys::listen(false);
        }
        if ear {
            ui.later = Some(ui.later.unwrap_or(999).min(200));
        } else if c.key.is_some() && ui.icon("nokey", p(b.l - 20.0, at.y), ic::X, 14.0, "Remove", false) {
            store::change(|c| c.key = None);
            sys::renew_keys();
        }
        s.end(ui);

        s.group(ui, "Pictures", 5.0);
        if s.button(ui, "Open pictures in Cut", "", "Set") {
            sys::default_apps();
        }
        if s.switch(ui, "Improve automatically", c.improve) {
            store::change(|c| c.improve = !c.improve);
        }
        if s.switch(ui, "Cover keys, passwords and card numbers", c.hide_keys) {
            store::change(|c| c.hide_keys = !c.hide_keys);
        }
        if s.switch(ui, "Cover email addresses", c.hide_emails) {
            store::change(|c| c.hide_emails = !c.hide_emails);
        }
        if s.switch(ui, "Magnifier", c.loupe) {
            store::change(|c| c.loupe = !c.loupe);
        }
        s.end(ui);

        s.group(ui, "Agent", 2.0);
        let names: Vec<Tab> = crate::agent::NAMES.iter().map(|n| (crate::agent::mark(n), n.to_string(), "")).collect();
        let nw = ui.tabs_w(34.0, &names);
        let at = s.label(ui, "Send snips to", nw);
        let sel = crate::agent::NAMES.iter().position(|n| *n == c.agent).unwrap_or(0);
        if let Some(n) = ui.tabs("agent", p(at.x - nw, at.y), 34.0, &names, sel) {
            store::change(|c| c.agent = crate::agent::NAMES[n].into());
            ui.busy = true;
        }
        if s.switch(ui, "Press Enter after pasting", c.agent_enter) {
            store::change(|c| c.agent_enter = !c.agent_enter);
        }
        s.end(ui);

        s.group(ui, "Folders", 2.0);
        for (n, (name, dir)) in [("Snips", &c.snip_dir), ("Bugs", &c.bug_dir)].into_iter().enumerate() {
            if s.button(ui, name, dir, "Change") {
                post(Act::PickFolder(n == 1));
            }
        }
        s.end(ui);
        ui.ink = s.page;
        ui.g.text(&format!("Cut {}", env!("CARGO_PKG_VERSION")), p(body.c().x, s.y + 16.0), Al::C, 12.5, 500, ui.ink.dim(), wide);
        s.y - y0 + 30.0
    }
}
/// The first start: the mark, and how it should all look.
fn welcome(ui: &mut Ui) {
    let ink = ui.ink;
    let w = (ui.w - 80.0).min(860.0);
    let (th, bh) = (themes_h(w), backs_h(w));
    let room = ui.h > 620.0 + bh;
    let h = 96.0 + 74.0 + 40.0 + th + 40.0 + if room { bh + 34.0 } else { 0.0 } + 46.0 + 32.0 + 48.0;
    let x = ui.w / 2.0;
    let mut y = ui.h / 2.0 - h / 2.0;
    let k = ui.spring_from("hello", 0.0, 1.0).clamp(0.0, 1.0);
    logo(ui.g, p(x, y + 48.0), 104.0 * (0.8 + 0.2 * k), k);
    y += 96.0;
    ui.g.text("Cut", p(x, y + 40.0), Al::C, 46.0, 700, ink.a(k), 400.0);
    y += 74.0;
    ui.g.text("Choose your look", p(x, y + 14.0), Al::C, 16.0, 500, ink.a(0.75 * k), 400.0);
    y += 40.0;
    let mine = |ui: &Ui| {
        let l = ui.look.clone();
        store::change(|c| (c.follow, c.theme, c.glass, c.motion, c.back) = (false, l.plain.name.into(), l.glass, l.motion, l.back));
    };
    if let Some(n) = theme_row(ui, r(x - w / 2.0, y, w, th)) {
        mine(ui);
        store::change(|c| c.theme = n.into());
    }
    y += th + 34.0;
    if room {
        if let Some(n) = back_tiles(ui, r(x - w / 2.0, y, w, bh)) {
            mine(ui);
            store::change(|c| c.back.kind = n.into());
        }
        y += bh + 34.0;
    }
    y += 6.0;
    let b = R::mid(p(x, y + 23.0), 420.0, 46.0);
    ui.ink = ui.glass(Glass::sheet(vec![Drop::pill(b)]), "hello");
    ui.g.text("Glass", p(b.l + 24.0, b.c().y), Al::L, 14.5, 600, ui.ink.full(), 80.0);
    let was = ui.look.glass;
    let v = ui.slider("helloglass", r(b.l + 90.0, b.c().y - 8.0, b.w() - 118.0, 16.0), was);
    if v != was {
        mine(ui);
        store::change(|c| c.glass = v);
    }
    ui.melt("hello");
    y += 46.0 + 32.0;
    if ui.pill("start", R::mid(p(x, y + 24.0), 170.0, 48.0), "", "Start", true) {
        store::change(|c| c.welcomed = true);
        ui.busy = true;
    }
    ui.ink = ink;
    top(ui, vec![]);
}
/// Settings in groups, each on its own sheet of glass.
struct Set {
    a: R,
    y: f32,
    page: Ink,
    key: &'static str,
}
const ROW: f32 = 50.0;
impl Set {
    fn group(&mut self, ui: &mut Ui, title: &'static str, rows: f32) {
        self.key = title;
        ui.g.text(title, p(self.a.l + 8.0, self.y + 22.0), Al::L, 19.0, 700, self.page.full(), 400.0);
        let a = r(self.a.l, self.y + 42.0, self.a.w(), rows * ROW + 20.0);
        ui.ink = if a.b > -40.0 && a.t < ui.h + 40.0 { ui.glass(Glass::sheet(vec![Drop::new(a, 34.0)]), title) } else { self.page };
        self.y = a.t + 10.0;
    }
    fn end(&mut self, ui: &mut Ui) {
        ui.melt(self.key);
        self.y += 10.0 + 22.0;
    }
    /// Returns the middle of the right end of the row, where its control goes.
    fn label(&mut self, ui: &Ui, l: &str, room: f32) -> P {
        let mid = self.y + ROW / 2.0;
        ui.g.text(l, p(self.a.l + 26.0, mid), Al::L, 15.0, 500, ui.ink.full(), self.a.w() - 64.0 - room);
        self.y += ROW;
        p(self.a.r - 25.0, mid)
    }
    fn switch(&mut self, ui: &mut Ui, l: &str, on: bool) -> bool {
        let at = self.label(ui, l, 60.0);
        ui.toggle(l, at, on)
    }
    /// `now` is what it is set to, if that is worth seeing.
    fn button(&mut self, ui: &mut Ui, l: &str, now: &str, b: &str) -> bool {
        let w = ui.pill_w("", b, 36.0) + 6.0;
        let at = self.label(ui, l, w);
        if !now.is_empty() {
            let max = self.a.w() - 220.0 - w;
            let nw = core().width(now, 13.0, 500).min(max);
            ui.g.text(now, p(at.x - w - 14.0 - nw, at.y), Al::L, 13.0, 500, ui.ink.dim(), max);
        }
        ui.pill(l, r(at.x - w, at.y - 18.0, w, 36.0), "", b, false)
    }
    /// From nothing to `hi`.
    fn slide(&mut self, ui: &mut Ui, l: &str, v: f32, hi: f32) -> f32 {
        let at = self.label(ui, l, 240.0);
        let v = ui.slider(l, r(at.x - 226.0, at.y - 8.0, 166.0, 16.0), v / hi) * hi;
        let s = format!("{:.0}%", v * 100.0);
        ui.g.text(&s, p(at.x - core().width(&s, 13.5, 600), at.y), Al::L, 13.5, 600, ui.ink.full(), 60.0);
        v
    }
    /// A piece of glass to try the slider on.
    fn try_glass(&mut self, ui: &mut Ui) {
        let a = r(self.a.l + 16.0, self.y + 8.0, self.a.w() - 32.0, 150.0);
        // something colourful to look through
        let (room, scene) = crate::look::Back { kind: "Lava".into(), ..Default::default() }.scene(&THEMES[3]);
        ui.g.tile(a, 24.0, &room, &scene, 40.0 + ui.time);
        let (c, t) = (a.c(), ui.time);
        let pill = R::mid(c.add(-40.0, 0.0), 190.0, 60.0);
        let orb = c.add(116.0 + 34.0 * (t * 0.8).sin(), 6.0 * (t * 1.3).cos());
        let ink = ui.glass(Glass::clear(vec![Drop::pill(pill), Drop::orb(orb, 30.0)]).merge(30.0), "try");
        for (i, g) in [ic::PENCIL_SIMPLE, ic::BUG, ic::ROBOT].into_iter().enumerate() {
            ui.g.icon(g, p(pill.l + 42.0 + 53.0 * i as f32, c.y), 25.0, ink.full(), false);
        }
        ui.g.icon(ic::PLUS, orb, 24.0, ink.full(), false);
        ui.busy = true;
        self.y += 166.0;
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn friendly_dates() {
        assert_eq!(super::friendly("2001-03-09 00:05:00"), "Mar 9 2001, 12:05 AM");
        assert_eq!(super::friendly("bad"), "bad");
    }
}
