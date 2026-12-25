//! The frozen screen you draw on.
use crate::gfx::*;
use crate::shot::{self, Screen, Win};
use crate::store::{self, Dest};
use crate::ui::*;
use crate::{Act, ic, post};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Box,
    Free,
    Full,
}
pub struct Overlay {
    screen: Screen,
    wins: Vec<Win>,
    mons: Vec<(R, f32)>,
    /// what was in front when the shortcut was pressed
    from: Win,
    agent: String,
    mode: Mode,
    start: Option<P>,
    path: Vec<P>,
    at: P,
    done: bool,
}
impl Overlay {
    pub fn new(screen: Screen, from: Win, cursor: P) -> Overlay {
        let (x, y) = (screen.x as f32, screen.y as f32);
        let all = screen.img.rect();
        // everything here works in the picture's own coordinates
        let wins = shot::windows(false).into_iter().map(|w| Win { r: w.r.shift(-x, -y).clip(all), ..w }).filter(|w| w.r.w() > 20.0 && w.r.h() > 20.0).collect();
        let mons = shot::monitors().into_iter().map(|(a, k)| (a.shift(-x, -y), k)).collect();
        let agent = crate::agent::find().map(|t| t.name).unwrap_or_else(|| "Agent".into());
        Overlay { screen, wins, mons, from, agent, mode: Mode::Box, start: None, path: vec![], at: cursor.add(-x, -y), done: false }
    }
    pub fn area(&self) -> R {
        self.screen.img.rect().shift(self.screen.x as f32, self.screen.y as f32)
    }
    fn monitor(&self, at: P) -> (R, f32) {
        self.mons.iter().find(|m| m.0.has(at)).or(self.mons.first()).copied().unwrap_or((self.screen.img.rect(), 1.0))
    }
    fn take(&mut self, a: R, lasso: Option<Vec<P>>, win: Option<&Win>) {
        if std::mem::replace(&mut self.done, true) {
            return;
        }
        // name it after the window under its middle
        let w = win.or_else(|| self.wins.iter().find(|w| w.r.has(a.c()))).cloned().unwrap_or_default();
        let (x, y, ..) = self.screen.img.inside(a);
        let lasso = lasso.map(|v| v.iter().map(|q| q.add(-(x as f32), -(y as f32))).collect());
        post(Act::Taken { img: self.screen.img.crop(a), lasso, title: w.title, app: w.app, from: self.from.hwnd });
    }
    fn cancel(&mut self) {
        if !std::mem::replace(&mut self.done, true) {
            post(Act::Cancel(self.from.hwnd));
        }
    }
    fn full(&mut self) {
        let m = self.monitor(self.at).0;
        let from = self.from.clone();
        self.take(m, None, Some(&from));
    }
    fn dests(&self) -> [Tab<'static>; 3] {
        [(ic::COPY, "Copy".into(), "Copy  (C)"), (ic::BUG, "Bugs".into(), "Bugs  (B)"), (crate::agent::mark(&self.agent), self.agent.clone(), "Agent  (A)")]
    }
}
fn set(d: Dest) {
    store::change(|c| c.dest = d);
}
const DESTS: [Dest; 3] = [Dest::Copy, Dest::Bugs, Dest::Agent];

impl View for Overlay {
    fn key(&mut self, k: VIRTUAL_KEY, ctrl: bool, _: bool) {
        match k {
            VK_ESCAPE => self.cancel(),
            VK_RETURN | VK_F => self.full(),
            VK_C if ctrl => {
                let [b, g, r, _] = self.screen.img.at(self.at.x as i32, self.at.y as i32);
                crate::sys::copy_text(&format!("#{r:02X}{g:02X}{b:02X}"));
                self.cancel();
            }
            VK_C => set(Dest::Copy),
            VK_B => set(Dest::Bugs),
            VK_A => set(Dest::Agent),
            VK_I => store::change(|c| c.improve = !c.improve),
            VK_1 => self.mode = Mode::Box,
            VK_2 => self.mode = Mode::Free,
            _ => {}
        }
    }
    fn frame(&mut self, ui: &mut Ui) {
        let c = store::cfg();
        let g = ui.g;
        let light = rgb(0xFFFFFF);
        if ui.i.at.x > -9000.0 {
            self.at = ui.i.at;
        }
        let at = self.at;
        let all = self.screen.img.rect();
        let (mon, k) = self.monitor(at);
        ui.cross = true;

        // the bar's place, in its own (scaled) coordinates
        let modes: [Tab; 3] = [(ic::RECTANGLE_DASHED, String::new(), "Box or window  (1)"), (ic::LASSO, String::new(), "Any shape  (2)"), (ic::MONITOR, String::new(), "Whole screen  (F)")];
        let dests = self.dests();
        const H: f32 = 36.0;
        let (mw, dw) = (ui.tabs_w(H, &modes), ui.tabs_w(H, &dests));
        let iw = ui.pill_w(ic::SPARKLE, "Improve", H);
        let bw = 6.0 + mw + 18.0 + iw + 18.0 + dw + 8.0 + H + 6.0;
        let busy = self.start.is_some();
        let slide = ui.spring_from("slide", -90.0, if busy { -90.0 } else { 18.0 });
        let bar = r(mon.c().x / k - bw / 2.0, mon.t / k + slide, bw, H + 12.0);
        let on_bar = !busy && bar.scale(k).grow(4.0).has(at);

        // choosing
        if ui.i.right {
            self.cancel();
        }
        if ui.i.pressed && !on_bar {
            self.start = Some(at);
            self.path = vec![at];
        }
        if ui.i.down && self.start.is_some() && self.path.last().is_some_and(|q| q.dist(at) > 2.0) {
            self.path.push(at);
        }
        let hover = (self.start.is_none() && !on_bar && self.mode == Mode::Box).then(|| self.wins.iter().find(|w| w.r.has(at)).cloned()).flatten();
        let mut sel = None;
        if let Some(s) = self.start
            && self.mode == Mode::Box
            && s.dist(at) > 6.0
        {
            // far edges are inclusive, so a drag to the corner of the screen takes the last pixel too
            let a = R::of(s, at);
            let a = R { r: a.r + 1.0, b: a.b + 1.0, ..a }.clip(all);
            sel = Some(if c.improve { shot::snap(&self.screen.img, a) } else { a });
        }
        if ui.i.released && self.start.take().is_some() {
            match (self.mode, sel) {
                (Mode::Free, _) if self.path.len() > 5 => {
                    let p0 = self.path[0];
                    let b = self.path.iter().fold(R { l: p0.x, t: p0.y, r: p0.x, b: p0.y }, |b, q| R { l: b.l.min(q.x), t: b.t.min(q.y), r: b.r.max(q.x), b: b.b.max(q.y) });
                    let pts = std::mem::take(&mut self.path);
                    self.take(b.clip(all), Some(pts), None);
                }
                (Mode::Free, _) => self.path.clear(),
                (_, Some(a)) => self.take(a, None, None),
                (_, None) => match self.wins.iter().find(|w| w.r.has(at)).cloned() {
                    Some(w) => self.take(w.r, None, Some(&w)),
                    None => self.full(),
                },
            }
        }

        // the screen, dimmed except for what will be taken
        g.image(1, &self.screen.img, all, None, true);
        let dim = ui.spring_from("dim", 0.0, 0.46).clamp(0.0, 1.0);
        let shade = Col(0.03, 0.03, 0.05, dim);
        let lit = sel.or(hover.as_ref().map(|w| w.r));
        match lit {
            Some(a) => {
                g.rect(R { b: a.t, ..all }, shade);
                g.rect(R { t: a.b, ..all }, shade);
                g.rect(R { r: a.l, t: a.t, b: a.b, ..all }, shade);
                g.rect(R { l: a.r, t: a.t, b: a.b, ..all }, shade);
                g.ring(a.grow(0.5), 0.0, if sel.is_some() { 1.5 } else { 2.0 }, light);
            }
            None => g.rect(all, shade),
        }
        if self.mode == Mode::Free && self.path.len() > 1 && (busy || self.done) {
            g.poly(&self.path, light.a(0.16));
            g.stroke(&self.path, 2.5, light);
        }
        if let Some(a) = sel {
            // short bright corners, so the ends of the box are easy to see
            let n = 14.0f32.min(a.w() / 3.0).min(a.h() / 3.0);
            for (x, y, dx, dy) in [(a.l, a.t, 1.0, 1.0), (a.r, a.t, -1.0, 1.0), (a.l, a.b, 1.0, -1.0), (a.r, a.b, -1.0, -1.0)] {
                g.line(p(x, y), p(x + n * dx, y), 3.5, light);
                g.line(p(x, y), p(x, y + n * dy), 3.5, light);
            }
        }

        // from here on, sizes follow the screen's scaling
        g.at(k, 0.0, 0.0);
        ui.i.at = p(at.x / k, at.y / k);
        (ui.w, ui.h) = (ui.w / k, ui.h / k);
        let tag = |ui: &mut Ui, s: &str, x: f32, y: f32| {
            let w = core().width(s, 13.0, 600) + 26.0;
            let b = r(x.clamp(mon.l / k + 4.0, mon.r / k - w - 4.0), y, w, 28.0);
            let ink = ui.glass(Glass::sheet(vec![Drop::pill(b)]), "tag");
            g.text(s, b.c(), Al::C, 13.0, 600, ink.full(), 420.0);
        };
        if let Some(a) = sel {
            let (_, _, w, h) = self.screen.img.inside(a);
            let y = if a.t / k - 36.0 > mon.t / k { a.t / k - 36.0 } else { a.t / k + 8.0 };
            tag(ui, &format!("{w} × {h}"), a.l / k, y);
        } else if let Some(w) = &hover {
            let s: String = w.title.chars().take(48).collect();
            let y = if w.r.b / k + 34.0 < mon.b / k { w.r.b / k + 8.0 } else { w.r.b / k - 36.0 };
            if !s.is_empty() {
                tag(ui, &s, w.r.l / k + 8.0, y);
            }
        }
        if c.loupe && !on_bar && self.mode == Mode::Box && !self.done {
            let q = ui.i.at;
            let (w, h) = (126.0, 90.0);
            let x = if q.x + w + 28.0 < mon.r / k { q.x + 22.0 } else { q.x - w - 22.0 };
            let y = if q.y + h + 60.0 < mon.b / k { q.y + 22.0 } else { q.y - h - 48.0 };
            let b = r(x, y, w, h + 26.0);
            let ink = ui.glass(Glass::sheet(vec![Drop::new(b, 16.0)]), "loupe");
            let lens = r(x + 7.0, y + 7.0, w - 14.0, h - 9.0);
            let (px, py) = (at.x.floor() + 0.5, at.y.floor() + 0.5);
            let src = R::mid(p(px, py), lens.w() / 6.0, lens.h() / 6.0);
            // near the edge of the screen part of the lens has nothing to show
            let vis = src.clip(all);
            let to = R { l: lens.l + (vis.l - src.l) * 6.0, t: lens.t + (vis.t - src.t) * 6.0, r: lens.r - (src.r - vis.r) * 6.0, b: lens.b - (src.b - vis.b) * 6.0 };
            g.image(1, &self.screen.img, to, Some(vis), true);
            let m = R::mid(lens.c(), 7.0, 7.0);
            g.ring(m, 0.0, 1.0, rgb(0));
            g.ring(m.grow(1.0), 0.0, 1.0, light);
            let [bl, gr, re, _] = self.screen.img.at(at.x as i32, at.y as i32);
            g.round(r(x + 12.0, y + h + 6.0, 12.0, 12.0), 3.0, Col(re as f32 / 255.0, gr as f32 / 255.0, bl as f32 / 255.0, 1.0));
            g.ring(r(x + 12.0, y + h + 6.0, 12.0, 12.0), 3.0, 1.0, ink.a(0.4));
            g.text(&format!("#{re:02X}{gr:02X}{bl:02X}"), p(x + 31.0, y + h + 12.0), Al::L, 12.5, 600, ink.full(), 90.0);
        }

        // the bar
        let ink = ui.glass(Glass::clear(vec![Drop::pill(bar)]), "bar");
        ui.ink = ink;
        let y = bar.c().y;
        let mut x = bar.l + 6.0;
        let m = [Mode::Box, Mode::Free, Mode::Full].iter().position(|m| *m == self.mode).unwrap();
        match ui.tabs("mode", p(x, y), H, &modes, m) {
            Some(0) => self.mode = Mode::Box,
            Some(1) => self.mode = Mode::Free,
            Some(_) => self.full(),
            None => {}
        }
        x += mw + 9.0;
        g.line(p(x, y - 9.0), p(x, y + 9.0), 1.0, ink.a(0.2));
        x += 9.0;
        if ui.switch("improve", r(x, y - H / 2.0, iw, H), ic::SPARKLE, "Improve", "Improve  (I)", c.improve) {
            store::change(|c| c.improve = !c.improve);
        }
        x += iw + 9.0;
        g.line(p(x, y - 9.0), p(x, y + 9.0), 1.0, ink.a(0.2));
        x += 9.0;
        let d = DESTS.iter().position(|d| *d == c.dest).unwrap();
        if let Some(n) = ui.tabs("dest", p(x, y), H, &dests, d) {
            set(DESTS[n]);
            ui.busy = true;
        }
        x += dw + 8.0;
        if ui.icon("x", p(x + H / 2.0, y), ic::X, 15.0, "Cancel  (Esc)", false) {
            self.cancel();
        }
        if on_bar {
            ui.cross = false;
        }
    }
}
