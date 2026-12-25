//! Looking at pictures: what opens when a picture is double-clicked. Runs as its own program, without administrator rights.
use crate::brain::Ready;
use crate::gfx::*;
use crate::pics::{self, Pic};
use crate::store::Snip;
use crate::ui::*;
use crate::{Act, Do, Note, ic, post, sys};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

enum Got {
    Wait,
    Bad(String),
    Yes(Arc<Pic>),
}
pub struct Viewer {
    all: Vec<PathBuf>,
    at: usize,
    pics: HashMap<PathBuf, Got>,
    thumbs: HashMap<PathBuf, Option<Arc<crate::shot::Img>>>,
    ask: Sender<PathBuf>,
    /// quarter turns to the right
    turn: u8,
    /// 1 fits the window
    zoom: f32,
    pan: P,
    clock: f32,
    full: bool,
    info: bool,
    /// time since the pointer last moved
    rest: f32,
    last: P,
    /// time left in which a second press deletes
    sure: f32,
    press: P,
    status: Option<(String, f32)>,
    id: u64,
    /// which side the picture slides in from
    side: f32,
}
const ZERO: P = P { x: 0.0, y: 0.0 };
fn key_of(p: &Path, n: usize) -> u64 {
    id((p, n))
}
fn name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
impl Viewer {
    pub fn new(p: PathBuf) -> Viewer {
        let all = pics::beside(&p);
        let at = all.iter().position(|x| *x == p).unwrap_or(0);
        // small pictures are read by a few helpers
        let (ask, wishes) = channel::<PathBuf>();
        let wishes = Arc::new(Mutex::new(wishes));
        for _ in 0..3 {
            let w = wishes.clone();
            std::thread::spawn(move || {
                crate::brain::threads_ready();
                loop {
                    let Ok(p) = w.lock().unwrap().recv() else { break };
                    let i = pics::small(&p, 160).map(Arc::new);
                    post(Act::Tell(Note::Thumb(p, i)));
                }
            });
        }
        let mut v = Viewer {
            all,
            at,
            pics: HashMap::new(),
            thumbs: HashMap::new(),
            ask,
            turn: 0,
            zoom: 1.0,
            pan: ZERO,
            clock: 0.0,
            full: false,
            info: false,
            rest: 0.0,
            last: ZERO,
            sure: 0.0,
            press: ZERO,
            status: None,
            id: 1,
            side: 0.0,
        };
        v.fetch(at);
        v
    }
    fn here(&self) -> &Path {
        &self.all[self.at]
    }
    fn fetch(&mut self, n: usize) {
        let Some(p) = self.all.get(n).cloned() else { return };
        if self.pics.contains_key(&p) {
            return;
        }
        self.pics.insert(p.clone(), Got::Wait);
        std::thread::spawn(move || {
            crate::brain::threads_ready();
            let r = pics::open(&p).map(Arc::new);
            post(Act::Tell(Note::Pic(p, r)));
        });
    }
    fn go(&mut self, by: i32) {
        let n = self.all.len() as i32;
        if n > 1 {
            self.side = by.signum() as f32;
            self.show((self.at as i32 + by).rem_euclid(n) as usize);
        }
    }
    fn show(&mut self, n: usize) {
        self.at = n;
        (self.turn, self.zoom, self.pan, self.clock, self.sure) = (0, 1.0, ZERO, 0.0, 0.0);
        self.fetch(n);
    }
    fn pic(&self) -> Option<Arc<Pic>> {
        match self.pics.get(self.here()) {
            Some(Got::Yes(p)) => Some(p.clone()),
            _ => None,
        }
    }
    fn frame_now(&self, p: &Pic) -> usize {
        let all: f32 = p.frames.iter().map(|f| f.1).sum();
        if p.frames.len() < 2 || all <= 0.0 {
            return 0;
        }
        let mut t = self.clock % all;
        for (i, f) in p.frames.iter().enumerate() {
            if t < f.1 {
                return i;
            }
            t -= f.1;
        }
        0
    }
    fn say(&mut self, s: impl Into<String>) {
        self.status = Some((s.into(), 2.6));
    }
    /// The picture as it is shown, for copying, drawing on and sending.
    fn ready(&mut self) -> Option<Arc<Ready>> {
        let Some(p) = self.pic() else {
            self.say("Still opening");
            return None;
        };
        let i = &p.frames[self.frame_now(&p)].0;
        let i = if self.turn == 0 { i.clone() } else { Arc::new((**i).clone().turned([1, 6, 3, 8][self.turn as usize])) };
        self.id += 1;
        let f = self.here();
        let snip = Snip { id: self.id, file: f.to_string_lossy().into(), w: i.w, h: i.h, title: name(f), when: sys::now(), ..Default::default() };
        Some(Arc::new(Ready { snip, raw: i.clone(), base: i.clone(), out: i, hides: vec![] }))
    }
    fn hand(&mut self, what: Do) {
        if let Some(r) = self.ready() {
            post(Act::Do(what, r));
        }
    }
    fn words(&mut self) {
        let Some(r) = self.ready() else { return };
        self.say("Reading");
        let n = r.snip.id;
        std::thread::spawn(move || {
            crate::brain::threads_ready();
            let s = crate::brain::text(&crate::brain::read(&r.out));
            let k = s.split_whitespace().count();
            let head = if k == 0 {
                "No words found".into()
            } else if sys::copy_text(&s) {
                format!("{k} words copied")
            } else {
                "Another program is using the clipboard".into()
            };
            post(Act::Tell(Note::Status { id: n, head, sub: String::new(), bad: k == 0 }));
        });
    }
    /// The first press asks, the second does it. It goes to the Recycle Bin.
    fn delete(&mut self) {
        if self.sure <= 0.0 {
            self.sure = 3.0;
            return self.say("Press Delete again to move it to the bin");
        }
        self.sure = 0.0;
        let f = self.here().to_path_buf();
        sys::recycle(&f.to_string_lossy());
        if f.exists() {
            return self.say("Windows would not delete it");
        }
        self.all.remove(self.at);
        self.pics.remove(&f);
        if self.all.is_empty() {
            return post(Act::CloseTop);
        }
        self.show(self.at.min(self.all.len() - 1));
        self.say("Moved to the bin");
    }
    fn fullscreen(&mut self) {
        self.full = !self.full;
        self.rest = 0.0;
        post(Act::Full(self.full));
    }
    fn quarter(&mut self, by: u8) {
        (self.turn, self.pan) = ((self.turn + by) % 4, ZERO);
    }
    /// Zooms so that the point under `at` stays there.
    fn zoom_at(&mut self, z: f32, at: P, mid: P) {
        let q = z / self.zoom;
        let c = mid.add(self.pan.x, self.pan.y);
        self.pan = p(at.x - (at.x - c.x) * q - mid.x, at.y - (at.y - c.y) * q - mid.y);
        self.zoom = z;
    }
}
impl View for Viewer {
    fn grip(&self) -> f32 {
        if self.full { 0.0 } else { 62.0 }
    }
    fn note(&mut self, n: &Note) {
        match n {
            Note::Pic(f, r) if self.pics.contains_key(f) => {
                let g = match r {
                    Ok(p) => Got::Yes(p.clone()),
                    Err(e) => Got::Bad(e.clone()),
                };
                self.pics.insert(f.clone(), g);
                if f == self.here() {
                    self.clock = 0.0;
                    // the neighbours, so the next one is there at once
                    let n = self.all.len();
                    self.fetch((self.at + 1) % n);
                    self.fetch((self.at + n - 1) % n);
                }
            }
            Note::Thumb(f, i) => drop(self.thumbs.insert(f.clone(), i.clone())),
            Note::Status { id, head, sub, .. } if *id == self.id => {
                self.say(if sub.is_empty() { head.clone() } else { format!("{head}. {sub}") });
                // an edited copy may have appeared beside it
                let f = self.here().to_path_buf();
                self.all = pics::beside(&f);
                self.at = self.all.iter().position(|x| *x == f).unwrap_or(0);
            }
            _ => {}
        }
    }
    fn key(&mut self, k: VIRTUAL_KEY, ctrl: bool, _: bool) {
        self.rest = 0.0;
        match k {
            VK_ESCAPE if self.full => self.fullscreen(),
            VK_ESCAPE => post(Act::CloseTop),
            VK_C if ctrl => self.hand(Do::Copy),
            VK_E if ctrl => self.hand(Do::Edit),
            VK_T if ctrl => self.words(),
            _ if ctrl => {}
            VK_RIGHT | VK_NEXT | VK_SPACE => self.go(1),
            VK_LEFT | VK_PRIOR | VK_BACK => self.go(-1),
            VK_HOME => self.show(0),
            VK_END => self.show(self.all.len() - 1),
            VK_F11 | VK_F | VK_RETURN => self.fullscreen(),
            VK_R => self.quarter(1),
            VK_L => self.quarter(3),
            VK_E => self.hand(Do::Edit),
            VK_I => self.info = !self.info,
            VK_DELETE => self.delete(),
            VK_OEM_PLUS | VK_ADD => self.zoom *= 1.3,
            VK_OEM_MINUS | VK_SUBTRACT => self.zoom = (self.zoom / 1.3).max(1.0),
            VK_0 | VK_NUMPAD0 => (self.zoom, self.pan) = (1.0, ZERO),
            _ => {}
        }
    }
    fn frame(&mut self, ui: &mut Ui) {
        let g = ui.g;
        if self.full {
            g.clear(rgb(0));
            ui.ink = Ink(rgb(0xFFFFFF), 1.0);
        } else {
            ui.room(0.6);
        }
        let page = ui.ink;
        self.clock += ui.dt.min(0.2);
        self.sure -= ui.dt.min(0.2);
        // what is not near any more is let go
        let n = self.all.len();
        let gone: Vec<PathBuf> = self
            .pics
            .keys()
            .filter(|f| {
                let far = self.all.iter().position(|x| x == *f).map_or(n, |i| i.abs_diff(self.at));
                far.min(n.saturating_sub(far)) > 1 || far == n
            })
            .cloned()
            .collect();
        for f in gone {
            if let Some(Got::Yes(x)) = self.pics.remove(&f) {
                (0..x.frames.len()).for_each(|i| g.forget(key_of(&f, i)));
            }
        }

        // in full screen the controls leave when the pointer rests
        if ui.i.at != self.last || ui.i.down {
            (self.last, self.rest) = (ui.i.at, 0.0);
        }
        self.rest += ui.dt.min(0.2);
        let away = self.full && self.rest > 2.2;
        let k = ui.spring("controls", if away { 0.0 } else { 1.0 }).clamp(0.0, 1.0);
        if self.full && !away {
            ui.later = Some(ui.later.unwrap_or(999).min(200));
        }

        let strip = n > 1 && ui.h > 460.0;
        let low = if strip { 152.0 } else { 88.0 };
        let room = if self.full { r(0.0, 0.0, ui.w, ui.h) } else { R { l: 20.0, t: 66.0, r: ui.w - 20.0, b: ui.h - low } };
        let dock = R::mid(p(ui.w / 2.0, ui.h - 40.0 + 90.0 * (1.0 - k)), 580.0f32.min(ui.w - 24.0), 50.0);
        let sheet = R::mid(p(ui.w / 2.0, dock.t - 38.0), (n as f32 * 54.0 + 16.0).min(ui.w - 40.0).min(740.0), 54.0);
        let over = k > 0.5 && (dock.has(ui.i.at) || (strip && sheet.has(ui.i.at)) || ui.i.at.y < 62.0);

        let mut percent = 0.0;
        if let Some(pic) = self.pic() {
            let f = self.frame_now(&pic);
            let img = pic.frames[f].0.clone();
            let lying = self.turn % 2 == 1;
            let (w, h) = if lying { (pic.h as f32, pic.w as f32) } else { (pic.w as f32, pic.h as f32) };
            // never larger than life until asked
            let fit = (room.w() / w).min(room.h() / h).min(1.0 / ui.px);
            let real = 1.0 / ui.px / fit;
            let most = (real * 16.0).max(4.0);
            let mid = room.c();
            if ui.i.wheel != 0.0 && !over {
                let z = (self.zoom * 1.25f32.powf(ui.i.wheel)).clamp(1.0, most);
                self.zoom_at(z, ui.i.at, mid);
            }
            if ui.i.double && !over {
                let z = if self.zoom > 1.01 {
                    1.0
                } else if real > 1.01 {
                    real
                } else {
                    2.0
                };
                self.zoom_at(z, ui.i.at, mid);
            }
            if ui.i.pressed {
                self.press = if over { p(-1e6, 0.0) } else { ui.i.at };
            }
            let held = ui.i.down && self.press.x > -1e5 && self.zoom > 1.0;
            if held {
                self.pan = self.pan.add(ui.i.at.x - self.press.x, ui.i.at.y - self.press.y);
                self.press = ui.i.at;
            }
            self.zoom = self.zoom.min(most);
            let z = ui.spring("zoom", self.zoom).max(0.2);
            // it can be moved until its edge meets the edge of the room
            let lim = |size: f32, room: f32| ((size - room) / 2.0).max(0.0);
            let (lx, ly) = (lim(w * fit * self.zoom, room.w()), lim(h * fit * self.zoom, room.h()));
            self.pan = p(self.pan.x.clamp(-lx, lx), self.pan.y.clamp(-ly, ly));
            if held {
                // the springs follow the hand, so letting go does not jump
                ui.set("px", self.pan.x);
                ui.set("py", self.pan.y);
            }
            let (px, py) = (ui.spring("px", self.pan.x), ui.spring("py", self.pan.y));
            let come = ui.spring_from(("come", self.at), self.side * 40.0, 0.0);
            let c = mid.add(px + come, py);
            percent = fit * z * ui.px * 100.0;
            let a = R::mid(c, w * fit * z, h * fit * z);
            if !self.full && z < 1.02 {
                g.shadow(a, 6.0, 24.0, 0.34);
            }
            let key = key_of(self.here(), f);
            // very close up, pixels are shown as they are
            let sharp = percent > 390.0;
            if self.turn == 0 {
                g.image(key, &img, a, None, sharp);
            } else {
                g.turn(c, self.turn as f32 * 90.0);
                g.image(key, &img, if lying { R::mid(c, a.h(), a.w()) } else { a }, None, sharp);
                g.plain();
            }
            if pic.frames.len() > 1 {
                ui.later = Some(ui.later.unwrap_or(999).min(((pic.frames[f].1 * 500.0) as u32).clamp(10, 100)));
            }
        } else if let Some(Got::Bad(e)) = self.pics.get(self.here()) {
            empty(ui, room.c(), ic::IMAGE_BROKEN, "This one will not open", e);
        } else if let Some(Some(t)) = self.thumbs.get(self.here()) {
            // the small one stands in while the real one opens
            g.image(id((self.here(), "t")), t, room.fit(t.w as f32, t.h as f32, 1e6), None, false);
        } else {
            ui.spinner(room.c(), 26.0, page.dim());
        }

        if k > 0.01 {
            self.controls(ui, k, dock, strip.then_some(sheet), percent);
        }
        ui.ink = page;
        ui.flash(&mut self.status, if strip { sheet.t } else { dock.t } - 32.0);
    }
}
impl Viewer {
    fn controls(&mut self, ui: &mut Ui, k: f32, dock: R, strip: Option<R>, percent: f32) {
        let g = ui.g;
        let n = self.all.len();
        if k > 0.5 {
            let title = name(self.here());
            let count = if n > 1 { format!("{} of {n}", self.at + 1) } else { String::new() };
            let cw = if count.is_empty() { 0.0 } else { core().width(&count, 13.0, 500) + 12.0 };
            let tw = core().width(&title, 14.5, 600).min((ui.w - WIN - 130.0 - cw).max(60.0));
            let pill = r(12.0, 12.0, tw + cw + 62.0, 42.0);
            let ink = top(ui, vec![Drop::pill(pill)]);
            g.icon(ic::IMAGE, p(pill.l + 24.0, pill.c().y), 18.0, ink.full(), true);
            g.text(&title, p(pill.l + 42.0, pill.c().y), Al::L, 14.5, 600, ink.full(), tw + 1.0);
            g.text(&count, p(pill.l + 42.0 + tw + 12.0, pill.c().y), Al::L, 13.0, 500, ink.dim(), cw + 4.0);
        }

        if self.info
            && let Some(pic) = self.pic()
        {
            let m = std::fs::metadata(self.here()).ok();
            let bytes = m.as_ref().map(|m| m.len() as f64).unwrap_or(0.0);
            let size = if bytes > 1048576.0 { format!("{:.1} MB", bytes / 1048576.0) } else { format!("{:.0} KB", (bytes / 1024.0).max(1.0)) };
            let when = m.and_then(|m| m.modified().ok()).map(sys::when).unwrap_or_default();
            let folder = self.here().parent().map(|d| d.display().to_string()).unwrap_or_default();
            let rows = [("Size", format!("{} \u{d7} {}", pic.w, pic.h)), ("File", size), ("Changed", when), ("Folder", folder)];
            let a = r(12.0, 66.0, 300.0, 22.0 + 46.0 * rows.len() as f32);
            let ink = ui.glass(Glass::sheet(vec![Drop::new(a, 24.0)]), "info");
            for (i, (l, v)) in rows.iter().enumerate() {
                let y = a.t + 25.0 + 46.0 * i as f32;
                g.text(l, p(a.l + 22.0, y), Al::L, 12.0, 600, ink.dim(), 240.0);
                g.text(v, p(a.l + 22.0, y + 19.0), Al::L, 14.0, 500, ink.full(), 256.0);
            }
        }

        let mut drops = vec![Drop::pill(dock)];
        drops.extend(strip.map(|s| Drop::new(s, 18.0)));
        ui.ink = ui.glass(Glass::sheet(drops).merge(10.0).alpha(k), "dock");
        if let Some(s) = strip {
            self.strip(ui, s);
        }
        let ink = ui.ink;
        let step = (dock.w() - 34.0) / 13.0;
        let at = |i: f32| p(dock.l + 17.0 + step * (i + 0.5), dock.c().y);
        let fit = self.zoom <= 1.001;
        if ui.icon("prev", at(0.0), ic::CARET_LEFT, 18.0, "Previous", false) {
            self.go(-1);
        }
        if ui.icon("next", at(1.0), ic::CARET_RIGHT, 18.0, "Next", false) {
            self.go(1);
        }
        if ui.icon("out", at(2.0), ic::MAGNIFYING_GLASS_MINUS, 18.0, "Smaller", false) {
            self.zoom = (self.zoom / 1.3).max(1.0);
        }
        let z = R::mid(at(3.0), step + 4.0, 32.0);
        if ui.click(z, id("percent")) {
            if fit && percent > 0.0 {
                self.zoom = (100.0 / percent).max(1.0);
            } else {
                (self.zoom, self.pan) = (1.0, ZERO);
            }
        }
        let (h, _) = ui.feel(z, id("percent"));
        g.round(z, 15.0, ink.a(0.1 * h));
        g.text(&format!("{percent:.0}%"), z.c(), Al::C, 13.0, 600, ink.full(), 60.0);
        ui.tooltip(z, if fit { "Real size" } else { "Fit the window  (0)" });
        if ui.icon("in", at(4.0), ic::MAGNIFYING_GLASS_PLUS, 18.0, "Bigger", false) {
            self.zoom *= 1.3;
        }
        if ui.icon("turn", at(5.0), ic::ARROW_CLOCKWISE, 18.0, "Turn  (R)", false) {
            self.quarter(1);
        }
        if ui.icon("edit", at(6.0), ic::PENCIL_SIMPLE, 18.0, "Draw, crop, cover  (E)", false) {
            self.hand(Do::Edit);
        }
        if ui.icon("copy", at(7.0), ic::COPY, 18.0, "Copy  (Ctrl C)", false) {
            self.hand(Do::Copy);
        }
        if ui.icon("words", at(8.0), ic::TEXT_AA, 18.0, "Copy the words in it  (Ctrl T)", false) {
            self.words();
        }
        if ui.icon("agent", at(9.0), ic::ROBOT, 18.0, "Send to agent", false) {
            self.hand(Do::Agent);
        }
        if ui.icon("info", at(10.0), ic::INFO, 18.0, "About this picture  (I)", self.info) {
            self.info = !self.info;
        }
        if ui.icon("del", at(11.0), ic::TRASH, 18.0, "Move to the bin  (Del)", self.sure > 0.0) {
            self.delete();
        }
        if ui.icon("full", at(12.0), if self.full { ic::CORNERS_IN } else { ic::CORNERS_OUT }, 18.0, "Full screen  (F)", false) {
            self.fullscreen();
        }
    }
    /// The pictures beside this one, small, sliding so this one is in the middle.
    fn strip(&mut self, ui: &mut Ui, a: R) {
        let g = ui.g;
        let n = self.all.len();
        let step = 54.0;
        let all = n as f32 * step;
        let inner = a.w() - 16.0;
        let to = (self.at as f32 * step + step / 2.0 - inner / 2.0).clamp(0.0, (all - inner).max(0.0));
        let off = ui.spring("strip", to);
        let first = (off / step).floor().max(0.0) as usize;
        let last = (((off + inner) / step).ceil() as usize).min(n);
        let mut go = None;
        let view = R { l: a.l + 6.0, r: a.r - 6.0, ..a };
        g.clip(view, || {
            for i in first..last {
                let f = self.all[i].clone();
                if !self.thumbs.contains_key(&f) {
                    self.thumbs.insert(f.clone(), None);
                    let _ = self.ask.send(f.clone());
                }
                let on = ui.spring(("on", i), if i == self.at { 1.0 } else { 0.0 }).clamp(0.0, 1.0);
                let q = R::mid(p(a.l + 8.0 + i as f32 * step + step / 2.0 - off, a.c().y), 46.0, 38.0);
                let k = id(("th", i));
                let hit = view.has(ui.i.at) && ui.click(q, k);
                let (h, _) = ui.feel(q, k);
                let b = q.grow(1.5 * h);
                g.round(b, 9.0, ui.ink.a(0.14));
                if let Some(Some(t)) = self.thumbs.get(&f) {
                    g.cover(id((&f, "t")), t, b, 9.0, 0.62 + 0.38 * on.max(h.min(1.0)));
                }
                if on > 0.02 {
                    g.ring(b.grow(1.5), 10.5, 2.0, ui.ink.a(on));
                }
                if hit {
                    go = Some(i);
                }
            }
        });
        if let Some(i) = go.filter(|i| *i != self.at) {
            self.side = (i as f32 - self.at as f32).signum();
            self.show(i);
        }
    }
}
