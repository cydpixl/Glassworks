//! Windows, input and the small set of controls every screen shares.
use crate::gfx::*;
use crate::ic;
use crate::look::*;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

// ------------------------------------------------------------ colours

#[derive(Clone, Copy)]
pub struct Theme {
    pub name: &'static str,
    pub room: Room,
    /// page text
    pub ink: Col,
    pub accent: Col,
}
const fn c(h: u32) -> [f32; 3] {
    let c = rgb(h);
    [c.0, c.1, c.2]
}
/// The same rooms as in Stow and Reel.
pub const THEMES: [Theme; 6] = [
    Theme { name: "Orchid", room: Room { c0: c(0x9E7CA6), c1: c(0xCEB8D6), c2: c(0xBCA0C8), dark: 0.0 }, ink: rgb(0x22102E), accent: rgb(0x5C2A7A) },
    Theme { name: "Midnight", room: Room { c0: c(0x161028), c1: c(0x2C224E), c2: c(0x1E285C), dark: 1.0 }, ink: rgb(0xF3EEFF), accent: rgb(0xB2A0FF) },
    Theme { name: "Lagoon", room: Room { c0: c(0x76AAB2), c1: c(0xBEDCD6), c2: c(0x96C4D6), dark: 0.0 }, ink: rgb(0x08242C), accent: rgb(0x005C6C) },
    Theme { name: "Ember", room: Room { c0: c(0x3A121C), c1: c(0x802E2C), c2: c(0xA85430), dark: 1.0 }, ink: rgb(0xFFF2EA), accent: rgb(0xFFB080) },
    Theme { name: "Graphite", room: Room { c0: c(0x141519), c1: c(0x32353C), c2: c(0x262A34), dark: 1.0 }, ink: rgb(0xF4F5F8), accent: rgb(0xBECCE6) },
    Theme { name: "Black", room: Room { c0: c(0x000000), c1: c(0x000000), c2: c(0x020204), dark: 1.0 }, ink: rgb(0xF6F6FA), accent: rgb(0xCDD4E8) },
];
/// Colour, how liquid the glass is, and whether the ribbon drifts.
#[derive(Clone)]
pub struct Look {
    /// with the chosen accent and walls
    pub theme: Theme,
    pub plain: Theme,
    pub glass: f32,
    pub motion: bool,
    pub back: Back,
}
pub fn look() -> Look {
    let c = crate::store::cfg();
    let l = c.follow.then(crate::store::stow_look).flatten().unwrap_or(crate::store::StowLook { theme: c.theme, glass: c.glass, motion: c.motion, back: c.back });
    let plain = THEMES.iter().find(|t| t.name == l.theme).copied().unwrap_or(THEMES[5]);
    Look { theme: l.back.dress(plain), plain, glass: l.glass.clamp(0.0, 1.0), motion: l.motion, back: l.back }
}
impl Theme {
    pub fn on_accent(&self) -> Col {
        if self.accent.luma() > 0.5 { rgb(0x140E1A) } else { rgb(0xFFFFFF) }
    }
}
/// What to write with: near-black over light, near-white over dark.
#[derive(Clone, Copy)]
pub struct Ink(pub Col, pub f32);
impl Ink {
    pub fn a(self, a: f32) -> Col {
        self.0.a((a * self.1).clamp(0.0, 1.0))
    }
    pub fn full(self) -> Col {
        self.a(0.96)
    }
    pub fn dim(self) -> Col {
        self.a(0.72)
    }
}
const DARK: Col = Col(26.0 / 255.0, 14.0 / 255.0, 38.0 / 255.0, 1.0);
const LIGHT: Col = Col(1.0, 252.0 / 255.0, 1.0, 1.0);

// ------------------------------------------------------------ one frame

#[derive(Clone, Copy, Default, Debug)]
pub struct Input {
    pub at: P,
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    pub right: bool,
    pub double: bool,
    pub wheel: f32,
    pub ctrl: bool,
    pub shift: bool,
}
#[derive(Default)]
pub struct Memo {
    springs: HashMap<u64, (f32, f32)>,
    grab: Option<u64>,
    still: Option<(P, Instant)>,
    /// brightness behind each piece of glass, when it was measured, and whether that called for dark ink
    behind: HashMap<u64, (f32, f32, bool)>,
    /// things along the top that can be pressed, so the rest of it moves the window
    pub hits: Vec<R>,
    /// the ribbon's own clock: it drifts while Cut is used, and rests
    drift: f32,
    awake: f32,
    last_at: P,
    stir: Stir,
}
pub struct Ui<'a> {
    pub g: &'a Gfx,
    pub i: Input,
    pub w: f32,
    pub h: f32,
    pub t: Theme,
    pub look: Look,
    /// what controls are drawn with; set it to what `glass` returns
    pub ink: Ink,
    /// inside something that scrolls under the top
    pub under: bool,
    /// slider and switch knobs waiting to be painted as glass
    pub knobs: Vec<Drop>,
    pub max: bool,
    /// real pixels in one of ours
    pub px: f32,
    pub dt: f32,
    pub time: f32,
    /// draw again straight away
    pub busy: bool,
    /// draw again after this many milliseconds
    pub later: Option<u32>,
    pub hand: bool,
    pub cross: bool,
    pub memo: &'a mut Memo,
    tip: Option<(String, R)>,
}
pub fn id(x: impl Hash) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}
pub type Tab<'a> = (&'a str, String, &'a str);
impl<'a> Ui<'a> {
    pub fn new(g: &'a Gfx, memo: &'a mut Memo, i: Input, w: f32, h: f32, dt: f32, time: f32) -> Self {
        let look = look();
        memo.hits.clear();
        Ui { g, i, w, h, t: look.theme, ink: Ink(look.theme.ink, 1.0), look, under: false, knobs: vec![], max: false, px: 1.0, dt, time, busy: false, later: None, hand: false, cross: false, memo, tip: None }
    }
    /// The room, with its ribbon at strength `show`.
    pub fn room(&mut self, show: f32) {
        let m = &mut *self.memo;
        if m.last_at != self.i.at || self.i.pressed || self.i.wheel != 0.0 {
            (m.last_at, m.awake) = (self.i.at, 2.5);
        }
        if self.look.motion && m.awake > 0.0 {
            m.drift += self.dt.min(0.05) * m.awake.min(1.0) * self.look.back.speed;
            m.awake -= self.dt;
            if self.look.back.speed > 0.0 && self.look.back.number() != 8 {
                self.later = Some(self.later.unwrap_or(999).min(15));
            }
        }
        let (room, mut scene) = self.look.back.scene(&self.look.plain);
        if m.stir.tick(&self.look.back, self.i.at, self.i.pressed, (self.w, self.h), self.dt, &mut scene) {
            self.later = Some(self.later.unwrap_or(999).min(15));
        }
        self.g.room(&room, &scene, 40.0 + m.drift, show * self.look.back.strength);
        self.ink = Ink(self.t.ink, 1.0);
    }
    /// Glass over everything drawn so far; returns the ink to write on it with.
    pub fn glass(&mut self, mut g: Glass, key: impl Hash) -> Ink {
        let k = id(("glass", key));
        // in a light room glass stays light until what is behind it is truly dark
        let bias = if self.t.room.dark > 0.5 { 0.0 } else { 0.14 };
        let was = self.memo.behind.get(&k).copied();
        let dark = was.map_or(bias > 0.0, |w| w.2);
        let ink = self.spring((k, "ink"), if dark { 1.0 } else { 0.0 }).clamp(0.0, 1.0);
        let wet = self.look.glass;
        let q = 1.0 - wet;
        // a dark room keeps its glass dark: the calmer the glass, the more of its white sheen would show as grey
        let black = self.t.room.black();
        if !dark && self.t.room.dark > 0.5 && g.tint[3] < 0.09 {
            g.tint[3] *= if black { 0.15 } else { 1.0 - 0.7 * q };
        }
        if q > 0.0 && g.blur > 0.0 {
            // calmer glass: softer behind, thinner, and leaning towards a plain sheet
            g.calm += (0.98 - g.calm) * q;
            g.blur += 2.8 * q;
            g.bevel *= 1.0 - 0.5 * q;
            g.thick *= 1.0 - 0.8 * q;
            let c = if dark { 1.0 } else if black { 0.008 } else { 0.05 };
            let a = g.tint[3] + 0.34 * q;
            let old = g.tint[3] / a.max(0.001);
            for v in &mut g.tint[..3] {
                *v = *v * old + c * (1.0 - old);
            }
            g.tint[3] = a;
        } else if q > 0.0 {
            g.thick *= wet;
        }
        let ask = g.blur > 0.0 && was.is_none_or(|w| (self.time - w.1).abs() > 0.15);
        let alpha = g.alpha;
        if let Some(l) = self.g.glass(&g, wet, ink, self.time, self.i.at, ask) {
            let l = l * (1.0 - g.tint[3]) + g.tint[0] * g.tint[3] + bias;
            // in small steps: a light drifting past must not turn the writing dark and back
            let l = was.map_or(l, |w| w.0 + (l - w.0) * if (w.0 - l).abs() > 0.3 { 1.0 } else { 0.35 });
            let now = if l > 0.54 { true } else if l < 0.40 { false } else { was.map_or(l > 0.46, |w| w.2) };
            if was.is_none() {
                // the first look decides at once, without a fade
                self.memo.springs.insert(id((k, "ink")), (if now { 1.0 } else { 0.0 }, 0.0));
            }
            if now != dark {
                self.busy = true;
            }
            self.memo.behind.insert(k, (l, self.time, now));
        }
        Ink(LIGHT.mix(DARK, ink), alpha)
    }
    /// Paints the knobs of the sliders and switches drawn since the last call.
    pub fn melt(&mut self, key: &str) {
        let mut k = Glass::clear(std::mem::take(&mut self.knobs)).merge(1.0);
        (k.bevel, k.thick, k.blur, k.calm, k.shadow) = (10.0, 8.0, 0.0, 0.0, 0.8);
        k.tint = [1.0, 1.0, 1.0, 0.45];
        self.glass(k, ("knobs", key));
    }
    /// The small drop that sits on what is chosen, on top of another sheet.
    pub fn bead(&mut self, a: R, rad: f32, key: impl Hash) {
        let mut g = Glass::clear(vec![Drop::new(a, rad).lift(0.35)]);
        (g.shadow, g.thick, g.bevel) = (0.35, 16.0, 12.0);
        g.tint = [1.0, 1.0, 1.0, if self.ink.0.luma() < 0.5 { 0.34 } else { 0.10 }];
        self.glass(g, ("bead", key));
    }
    /// Springs towards `to`; starts there the first time it is asked.
    pub fn spring(&mut self, key: impl Hash, to: f32) -> f32 {
        self.spring_from(key, to, to)
    }
    pub fn spring_from(&mut self, key: impl Hash, from: f32, to: f32) -> f32 {
        let s = self.memo.springs.entry(id(key)).or_insert((from, 0.0));
        let mut left = self.dt.min(0.05);
        while left > 0.0 {
            let d = left.min(0.004);
            s.1 += ((to - s.0) * 520.0 - s.1 * 38.0) * d;
            s.0 += s.1 * d;
            left -= d;
        }
        if (s.0 - to).abs() < 0.002 * to.abs().max(1.0) && s.1.abs() < 0.05 * to.abs().max(1.0) {
            *s = (to, 0.0);
        } else {
            self.busy = true;
        }
        s.0
    }
    /// Puts a spring somewhere at once.
    pub fn set(&mut self, key: impl Hash, x: f32) {
        self.memo.springs.insert(id(key), (x, 0.0));
    }
    pub fn over(&self, a: R) -> bool {
        a.has(self.i.at) && self.memo.grab.is_none()
    }
    /// Keeps the window from being moved by its top edge here.
    pub fn claim(&mut self, a: R) {
        if !self.under {
            self.memo.hits.push(a);
        }
    }
    /// Pressed and let go on the same thing.
    pub fn click(&mut self, a: R, key: u64) -> bool {
        self.claim(a);
        let over = a.has(self.i.at);
        if self.i.pressed && over && self.memo.grab.is_none() {
            self.memo.grab = Some(key);
        }
        let mine = self.memo.grab == Some(key);
        if over && (mine || self.memo.grab.is_none()) {
            self.hand = true;
        }
        if self.i.released && mine {
            self.memo.grab = None;
            return over;
        }
        false
    }
    /// Held down since being pressed on this. Still true on the frame it is let go.
    pub fn drag(&mut self, a: R, key: u64) -> bool {
        self.claim(a);
        if self.i.pressed && a.has(self.i.at) && self.memo.grab.is_none() {
            self.memo.grab = Some(key);
        }
        let mine = self.memo.grab == Some(key);
        if mine && self.i.released {
            self.memo.grab = None;
        }
        mine
    }
    pub fn held(&self, key: u64) -> bool {
        self.memo.grab == Some(key)
    }
    pub fn free(&self) -> bool {
        self.memo.grab.is_none()
    }
    pub fn tooltip(&mut self, a: R, s: &str) {
        if self.over(a) && !s.is_empty() {
            self.tip = Some((s.to_string(), a));
        }
    }
    /// Call last: draws the name tag of whatever the pointer has rested on.
    pub fn finish(&mut self) {
        if self.i.released {
            self.memo.grab = None;
        }
        let at = self.i.at;
        if self.memo.still.is_none_or(|s| s.0 != at) {
            self.memo.still = Some((at, Instant::now()));
        }
        let Some((s, a)) = self.tip.take() else { return };
        let rest = self.memo.still.unwrap().1.elapsed().as_millis() as u32;
        if rest < 420 {
            self.later = Some(self.later.unwrap_or(999).min(430 - rest));
            return;
        }
        let w = core().width(&s, 12.0, 500) + 18.0;
        let y = if a.t - 32.0 > 4.0 && a.t > self.h * 0.5 { a.t - 32.0 } else { a.b + 8.0 };
        let b = r((a.c().x - w / 2.0).clamp(6.0, (self.w - w - 6.0).max(6.0)), y, w, 25.0);
        self.g.round(b, 12.5, rgb(0x180E22).a(0.88));
        self.g.text(&s, b.c(), Al::C, 12.0, 500, rgb(0xFFFFFF), 600.0);
    }

    // -------------------------------------------------------- controls

    /// Hover and press, 0 to 1 and springy, for something with this key.
    pub fn feel(&mut self, a: R, k: u64) -> (f32, f32) {
        let on = self.over(a) || self.held(k);
        let h = self.spring((k, "h"), if on { 1.0 } else { 0.0 });
        let d = self.spring((k, "d"), if self.held(k) { 1.0 } else { 0.0 });
        (h.max(0.0), d.max(0.0))
    }
    /// Swells as the pointer nears it, like something under the surface rising.
    pub fn icon(&mut self, key: &str, c: P, glyph: &str, size: f32, tip: &str, on: bool) -> bool {
        let a = R::mid(c, (size * 1.75).max(30.0), (size * 1.75).max(30.0));
        let k = id(("i", key));
        let hit = self.click(a, k);
        let (h, d) = self.feel(a, k);
        let near = if self.free() { (-self.i.at.dist(c).powi(2) / (46.0 * 46.0)).exp() } else { 0.0 };
        let near = self.spring((k, "n"), near);
        let ink = self.ink;
        if on {
            self.g.dot(c, size * 0.88, ink.a(0.17));
        } else if h > 0.01 {
            self.g.dot(c, size * (0.70 + 0.18 * h), ink.a(0.13 * h));
        }
        self.g.icon(glyph, c, size * (1.0 + 0.16 * near - 0.14 * d), ink.full(), on);
        self.tooltip(a, tip);
        hit
    }
    /// A labelled pill. `strong` is the one main action, in the accent colour.
    pub fn pill(&mut self, key: &str, a: R, glyph: &str, label: &str, strong: bool) -> bool {
        let k = id(("p", key));
        let hit = self.click(a, k);
        let (h, d) = self.feel(a, k);
        let b = a.grow(1.2 * h - 2.0 * d);
        let (bg, fg) = if strong { (self.t.accent, self.t.on_accent()) } else { (self.ink.a(0.13 + 0.09 * h), self.ink.full()) };
        self.g.round(b, b.h() / 2.0, bg);
        self.label(b, a.h(), glyph, label, fg, strong);
        hit
    }
    /// On or off, in the accent colour, so it never looks like part of a choice.
    pub fn switch(&mut self, key: &str, a: R, glyph: &str, label: &str, tip: &str, on: bool) -> bool {
        let k = id(("s", key));
        let hit = self.click(a, k);
        let (h, _) = self.feel(a, k);
        let o = self.spring((k, 1), if on { 1.0 } else { 0.0 }).clamp(0.0, 1.0);
        let ink = self.ink;
        self.g.round(a, a.h() / 2.0, ink.a(0.09 * h));
        self.label(a, a.h(), glyph, label, ink.a(0.55 + 0.41 * o), on);
        self.g.dot(p(a.c().x, a.b - 4.0), 2.0 * o, ink.full());
        self.tooltip(a, tip);
        hit
    }
    fn label(&self, a: R, h: f32, glyph: &str, label: &str, c: Col, fill: bool) {
        let size = (h * 0.38).clamp(12.0, 14.0);
        if label.is_empty() {
            return self.g.icon(glyph, a.c(), size + 5.0, c, fill);
        }
        let iw = if glyph.is_empty() { 0.0 } else { size + 9.0 };
        let x = a.c().x - (core().width(label, size, 600) + iw) / 2.0;
        if !glyph.is_empty() {
            self.g.icon(glyph, p(x + size / 2.0, a.c().y), size + 3.5, c, fill);
        }
        self.g.text(label, p(x + iw, a.c().y), Al::L, size, 600, c, 500.0);
    }
    pub fn pill_w(&self, glyph: &str, label: &str, h: f32) -> f32 {
        if label.is_empty() {
            return h * 1.15;
        }
        let size = (h * 0.38).clamp(12.0, 14.0);
        core().width(label, size, 600) + if glyph.is_empty() { 0.0 } else { size + 9.0 } + h * 0.8
    }
    /// Choices in a row, with one drop of glass that flows to the chosen one.
    pub fn tabs(&mut self, key: &str, left: P, h: f32, items: &[Tab], sel: usize) -> Option<usize> {
        let ws: Vec<f32> = items.iter().map(|(g, l, _)| self.pill_w(g, l, h)).collect();
        let to = ws[..sel.min(ws.len())].iter().sum::<f32>();
        // the drop moves with the bar and springs only between choices
        let x = self.spring((key, "x"), to);
        let sw = self.spring((key, "w"), ws.get(sel).copied().unwrap_or(0.0));
        if sel < items.len() {
            let pull = ((x - to).abs() * 0.12).min(8.0);
            let a = r(left.x + x - pull / 2.0, left.y - h / 2.0 + pull * 0.2, sw + pull, h - pull * 0.4);
            self.g.round(a, h / 2.0, self.ink.a(0.13));
            self.bead(a, h / 2.0, key);
        }
        let (mut out, mut x) = (None, left.x);
        for (n, (glyph, label, tip)) in items.iter().enumerate() {
            let a = r(x, left.y - h / 2.0, ws[n], h);
            let k = id((key, n));
            if self.click(a, k) {
                out = Some(n);
            }
            let (hv, _) = self.feel(a, k);
            if n != sel {
                self.g.round(a.grow(-1.0), h / 2.0, self.ink.a(0.09 * hv));
            }
            self.label(a, h, glyph, label, if n == sel { self.ink.full() } else { self.ink.a(0.72 + 0.2 * hv.min(1.0)) }, n == sel);
            self.tooltip(a, tip);
            x += ws[n];
        }
        out
    }
    pub fn tabs_w(&self, h: f32, items: &[Tab]) -> f32 {
        items.iter().map(|(g, l, _)| self.pill_w(g, l, h)).sum()
    }
    /// `right` is the middle of its right end. The knob waits for `melt`.
    pub fn toggle(&mut self, key: &str, right: P, on: bool) -> bool {
        let a = r(right.x - 50.0, right.y - 14.0, 50.0, 28.0);
        let i = id(key);
        let hit = self.click(a.grow(5.0), i);
        let k = self.spring((key, "k"), if on { 1.0 } else { 0.0 });
        let (_, d) = self.feel(a, i);
        let kc = k.clamp(0.0, 1.0);
        self.g.round(a, 14.0, self.ink.a(0.22));
        self.g.round(a, 14.0, self.t.accent.a(kc));
        let pull = (1.0 - (2.0 * kc - 1.0).abs()) * 9.0 + 5.0 * d;
        self.knobs.push(Drop::pill(R::mid(p(a.l + 15.0 + 20.0 * k, right.y), 24.0 + pull, 23.0 - pull * 0.2)).lift(1.0));
        hit
    }
    pub fn slider(&mut self, key: &str, a: R, v: f32) -> f32 {
        let k = id(("sl", key));
        let grab = R { l: a.l - 8.0, t: a.c().y - 14.0, r: a.r + 8.0, b: a.c().y + 14.0 };
        let v = if self.drag(grab, k) { ((self.i.at.x - a.l) / a.w()).clamp(0.0, 1.0) } else { v };
        let (h, d) = self.feel(grab, k);
        self.hand |= self.over(grab);
        let t = R::mid(a.c(), a.w(), 5.0 + 2.0 * h);
        let x = a.l + 9.0 + (a.w() - 18.0) * v;
        self.g.round(t, 4.0, self.ink.a(0.20));
        self.g.round(R { r: x, ..t }, 4.0, self.ink.a(0.85));
        let sx = self.spring((k, "x"), x);
        let pull = ((x - sx).abs() * 0.5).min(12.0);
        self.knobs.push(Drop::pill(R::mid(p(sx, a.c().y), 20.0 + 5.0 * h + pull, 16.0 + 3.0 * h - pull * 0.25)).lift(0.6 + d));
        v
    }
    pub fn spinner(&mut self, c: P, size: f32, k: Col) {
        self.g.turn(c, self.time * 400.0 % 360.0);
        self.g.icon(ic::CIRCLE_NOTCH, c, size, k, false);
        self.g.plain();
        self.busy = true;
    }
    /// A place to type, on glass that is already there.
    pub fn field(&mut self, f: &mut Field, key: &str, a: R, glyph: &str, hint: &str, focus: &mut bool) {
        if self.i.pressed {
            *focus = a.has(self.i.at);
        }
        self.click(a, id(key));
        let mut x = a.l + 16.0;
        if !glyph.is_empty() {
            self.g.icon(glyph, p(x + 6.0, a.c().y), 17.0, self.ink.full(), false);
            x += 25.0;
        }
        let max = a.r - 14.0 - x;
        if f.s.is_empty() {
            self.g.text(hint, p(x, a.c().y), Al::L, 14.0, 500, self.ink.a(0.55), max);
        }
        let head: String = f.s.chars().take(f.at).collect();
        let cx = core().width(&head, 14.0, 500);
        let off = (cx - max + 2.0).max(0.0);
        self.g.clip(R { l: x - 2.0, t: a.t, r: x + max + 2.0, b: a.b }, || {
            if f.all && *focus {
                self.g.round(r(x - 2.0, a.c().y - 10.0, core().width(&f.s, 14.0, 500).min(max) + 4.0, 20.0), 4.0, self.ink.a(0.25));
            }
            self.g.text(&f.s, p(x - off, a.c().y), Al::L, 14.0, 500, self.ink.full(), 1e6);
        });
        if *focus {
            if self.time % 1.0 < 0.55 && !f.all {
                self.g.rect(r(x - off + cx, a.c().y - 8.5, 1.5, 17.0), self.ink.full());
            }
            self.later = Some(self.later.unwrap_or(999).min(120));
        }
    }
    /// A line of news that floats in and out. True while it should stay.
    pub fn flash(&mut self, status: &mut Option<(String, f32)>, y: f32) {
        let Some((s, left)) = status else { return };
        *left -= self.dt.min(0.1);
        let k = self.spring_from("flash", 0.0, if *left > 0.25 { 1.0 } else { 0.0 });
        let w = (core().width(s, 14.0, 600) + 44.0).min(self.w - 40.0);
        let b = R::mid(p(self.w / 2.0, y + 26.0 * (1.0 - k)), w * (0.8 + 0.2 * k), 42.0);
        let ink = self.glass(Glass::sheet(vec![Drop::pill(b)]).alpha(k.clamp(0.0, 1.0)), "flash");
        self.g.text(s, b.c(), Al::C, 14.0, 600, ink.full(), w - 30.0);
        self.busy = true;
        if *left <= 0.0 {
            *status = None;
            self.memo.springs.remove(&id("flash"));
        }
    }
}

/// One line of typing.
#[derive(Default, Clone)]
pub struct Field {
    pub s: String,
    pub at: usize,
    pub all: bool,
}
impl Field {
    pub fn of(s: &str) -> Field {
        Field { s: s.into(), at: s.chars().count(), all: false }
    }
    fn byte(&self, n: usize) -> usize {
        self.s.char_indices().nth(n).map_or(self.s.len(), |c| c.0)
    }
    pub fn put(&mut self, t: &str) {
        if self.all {
            *self = Field::default();
        }
        let t: String = t.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        if self.s.len() + t.len() > 4000 {
            return;
        }
        let i = self.byte(self.at);
        self.s.insert_str(i, &t);
        self.at += t.chars().count();
    }
    pub fn key(&mut self, k: VIRTUAL_KEY, ctrl: bool) -> bool {
        let n = self.s.chars().count();
        match k {
            VK_BACK | VK_DELETE if self.all => *self = Field::default(),
            VK_BACK => {
                let mut to = self.at.saturating_sub(1);
                if ctrl {
                    let c: Vec<char> = self.s.chars().collect();
                    while to > 0 && c[to] == ' ' {
                        to -= 1;
                    }
                    while to > 0 && c[to - 1] != ' ' {
                        to -= 1;
                    }
                }
                if self.at > 0 {
                    let (a, b) = (self.byte(to), self.byte(self.at));
                    self.s.replace_range(a..b, "");
                    self.at = to;
                }
            }
            VK_DELETE if self.at < n => {
                let (a, b) = (self.byte(self.at), self.byte(self.at + 1));
                self.s.replace_range(a..b, "");
            }
            VK_LEFT => self.at = self.at.saturating_sub(1),
            VK_RIGHT => self.at = (self.at + 1).min(n),
            VK_HOME => self.at = 0,
            VK_END => self.at = n,
            VK_A if ctrl => {
                self.all = n > 0;
                return true;
            }
            VK_C if ctrl => {
                if !self.s.is_empty() {
                    crate::sys::copy_text(&self.s);
                }
                return true;
            }
            VK_V if ctrl => {
                if let Some(t) = crate::sys::clipboard_text() {
                    self.put(&t);
                }
            }
            _ => return false,
        }
        self.all = false;
        true
    }
}

// ------------------------------------------------------------ windows

pub trait View {
    fn frame(&mut self, ui: &mut Ui);
    fn key(&mut self, _k: VIRTUAL_KEY, _ctrl: bool, _shift: bool) {}
    fn char(&mut self, _c: char) {}
    /// How far down a borderless window can be moved by. Things that can be pressed are left out.
    fn grip(&self) -> f32 {
        62.0
    }
    /// What would be saved right now; for the test bench.
    fn picture(&self) -> Option<crate::shot::Img> {
        None
    }
    /// Something finished in the background.
    fn note(&mut self, _n: &crate::Note) {}
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// covers every screen
    Overlay,
    /// small, on top, never takes the keyboard
    Popup,
    /// on top and can be moved
    Pin,
    /// an ordinary window with our own title bar
    Normal,
}
struct Host {
    kind: Kind,
    view: Box<dyn View>,
    rt: Option<Gfx>,
    memo: Memo,
    i: Input,
    last: Instant,
    born: Instant,
    high: u16,
    cursor: PCWSTR,
}
type Slot = RefCell<Host>;
thread_local! { static ALL: RefCell<Vec<HWND>> = const { RefCell::new(vec![]) }; }

pub fn scale(h: HWND) -> f32 {
    unsafe { GetDpiForWindow(h).max(96) as f32 / 96.0 }
}
/// Opens a window at `a`, given in real pixels.
pub fn open(kind: Kind, title: &str, a: R, view: Box<dyn View>) -> Option<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let class = w!("Cut.Window");
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let icon = LoadIconW(Some(inst), PCWSTR(1 as _)).unwrap_or_default();
            RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class, hIcon: icon, hIconSm: icon, ..Default::default() });
        });
        let (ex, st) = match kind {
            Kind::Overlay | Kind::Pin => (WS_EX_TOPMOST | WS_EX_TOOLWINDOW, WS_POPUP),
            Kind::Popup => (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, WS_POPUP),
            Kind::Normal => (WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW),
        };
        let t = crate::sys::wide(title);
        let hwnd = CreateWindowExW(ex, class, PCWSTR(t.as_ptr()), st, a.l as i32, a.t as i32, a.w() as i32, a.h() as i32, None, None, Some(inst), None).ok()?;
        let host = Box::new(RefCell::new(Host { kind, view, rt: None, memo: Memo::default(), i: Input { at: p(-9999.0, -9999.0), ..Default::default() }, last: Instant::now(), born: Instant::now(), high: 0, cursor: IDC_ARROW }));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(host) as isize);
        ALL.with(|v| v.borrow_mut().push(hwnd));
        let set = |k: DWMWINDOWATTRIBUTE, v: u32| drop(DwmSetWindowAttribute(hwnd, k, &v as *const u32 as _, 4));
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
        set(DWMWA_BORDER_COLOR, 0xFFFFFFFE);
        if kind == Kind::Overlay {
            set(DWMWA_TRANSITIONS_FORCEDISABLED, 1);
        } else {
            set(DWMWA_WINDOW_CORNER_PREFERENCE, 2);
            let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 1, cyBottomHeight: 0 });
        }
        if kind == Kind::Popup {
            // so the last pop-up is never in the next snip
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        }
        if kind == Kind::Normal {
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE);
        }
        paint(hwnd);
        if kind == Kind::Popup {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
            crate::sys::front(hwnd);
        }
        redraw(hwnd);
        Some(hwnd)
    }
}
/// How many windows are open.
pub fn count() -> usize {
    ALL.with(|v| v.borrow().len())
}
pub fn is_ours(h: HWND) -> bool {
    ALL.with(|v| v.borrow().contains(&h))
}
/// The window last clicked or typed in: what its buttons and keys act on.
pub static USED: AtomicIsize = AtomicIsize::new(0);
/// Lets the window finish up first: the editor keeps what was drawn.
pub fn close_kindly(h: HWND) {
    if let Some(s) = is_ours(h).then(|| slot(h)).flatten()
        && let Ok(mut s) = s.try_borrow_mut()
    {
        s.view.note(&crate::Note::Closing);
    }
    if is_ours(h) {
        close(h);
    }
}
pub fn close(h: HWND) {
    unsafe {
        let _ = DestroyWindow(h);
    }
}
pub fn close_all() {
    ALL.with(|v| v.borrow().clone()).into_iter().for_each(close_kindly);
}
pub fn redraw(h: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(h), None, false);
    }
}
pub fn tell(n: &crate::Note) {
    for h in ALL.with(|v| v.borrow().clone()) {
        if let Some(s) = slot(h)
            && let Ok(mut s) = s.try_borrow_mut()
        {
            s.view.note(n);
        }
        redraw(h);
    }
}
fn slot(h: HWND) -> Option<&'static Slot> {
    unsafe { (GetWindowLongPtrW(h, GWLP_USERDATA) as *const Slot).as_ref() }
}
fn paint(h: HWND) {
    let Some(s) = slot(h) else { return };
    let Ok(mut s) = s.try_borrow_mut() else { return };
    let s = &mut *s;
    unsafe {
        let mut a = RECT::default();
        let _ = GetClientRect(h, &mut a);
        let (w, ht) = (a.right as u32, a.bottom as u32);
        if w == 0 || ht == 0 {
            return;
        }
        let k = if s.kind == Kind::Overlay { 1.0 } else { scale(h) };
        if s.rt.as_ref().is_some_and(|g| !g.fresh()) {
            s.rt = None;
        }
        if s.rt.is_none() {
            s.rt = core().window(h, w, ht).ok();
        }
        let Some(g) = &s.rt else { return };
        if g.size(w, ht).is_err() {
            return gone(&mut s.rt, h);
        }
        let dt = s.last.elapsed().as_secs_f32();
        s.last = Instant::now();
        let mut ui = Ui::new(g, &mut s.memo, s.i, w as f32 / k, ht as f32 / k, dt, s.born.elapsed().as_secs_f32());
        g.begin(k);
        (ui.max, ui.px) = (IsZoomed(h).as_bool(), k);
        s.view.frame(&mut ui);
        ui.finish();
        let (busy, later, hand, cross) = (ui.busy, ui.later, ui.hand, ui.cross);
        s.i = Input { pressed: false, released: false, right: false, double: false, wheel: 0.0, ..s.i };
        let c = if hand {
            IDC_HAND
        } else if cross {
            IDC_CROSS
        } else {
            IDC_ARROW
        };
        if c != s.cursor {
            s.cursor = c;
            if s.i.at.x > -9000.0
                && let Ok(c) = LoadCursorW(None, c)
            {
                SetCursor(Some(c));
            }
        }
        if g.end().is_err() {
            gone(&mut s.rt, h);
        } else if busy {
            redraw(h);
        } else if let Some(ms) = later {
            SetTimer(Some(h), 1, ms.max(10), None);
        }
    }
}
/// The graphics card went away: start over with a new surface, a moment later.
fn gone(rt: &mut Option<Gfx>, h: HWND) {
    *rt = None;
    renew_core();
    unsafe { SetTimer(Some(h), 1, 200, None) };
}
/// Whether this point, in our own units, is empty and moves the window.
fn grips(s: &Slot, at: P) -> bool {
    s.try_borrow().is_ok_and(|s| at.y < s.view.grip() && !s.memo.hits.iter().any(|a| a.has(at)))
}
unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Some(s) = slot(h) else { return DefWindowProcW(h, m, wp, lp) };
        // None while a frame is being drawn and Windows calls back into us
        let kind = s.try_borrow().ok().map(|s| s.kind);
        let xy = || ((lp.0 & 0xFFFF) as i16 as f32, (lp.0 >> 16 & 0xFFFF) as i16 as f32);
        let mouse = |f: &dyn Fn(&mut Input)| {
            let (x, y) = xy();
            let k = if kind == Some(Kind::Overlay) { 1.0 } else { scale(h) };
            if let Ok(mut s) = s.try_borrow_mut() {
                s.i.at = p(x / k, y / k);
                s.i.ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                s.i.shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                f(&mut s.i);
            }
        };
        match m {
            WM_PAINT => {
                let _ = ValidateRect(Some(h), None);
                paint(h);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_TIMER => {
                let _ = KillTimer(Some(h), wp.0);
                redraw(h);
            }
            WM_MOUSEMOVE => {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                mouse(&|_| {});
                redraw(h);
            }
            WM_MOUSELEAVE => {
                if let Ok(mut s) = s.try_borrow_mut()
                    && !s.i.down
                {
                    s.i.at = p(-9999.0, -9999.0);
                }
                redraw(h);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                USED.store(h.0 as isize, Relaxed);
                SetCapture(h);
                mouse(&|i| {
                    i.down = true;
                    i.pressed = true;
                    i.double = m == WM_LBUTTONDBLCLK;
                });
                paint(h);
            }
            WM_LBUTTONUP => {
                mouse(&|i| {
                    i.down = false;
                    i.released = true;
                });
                let _ = ReleaseCapture();
                paint(h);
                redraw(h);
            }
            WM_RBUTTONUP => {
                mouse(&|i| i.right = true);
                paint(h);
            }
            WM_MOUSEWHEEL => {
                if let Ok(mut s) = s.try_borrow_mut() {
                    s.i.wheel += (wp.0 >> 16) as i16 as f32 / 120.0;
                    s.i.ctrl = wp.0 & 8 != 0;
                }
                redraw(h);
            }
            WM_KEYDOWN => {
                USED.store(h.0 as isize, Relaxed);
                if let Ok(mut s) = s.try_borrow_mut() {
                    s.view.key(VIRTUAL_KEY(wp.0 as u16), GetKeyState(VK_CONTROL.0 as i32) < 0, GetKeyState(VK_SHIFT.0 as i32) < 0);
                }
                redraw(h);
            }
            WM_CHAR => {
                if let Ok(mut s) = s.try_borrow_mut() {
                    let u = wp.0 as u16;
                    let c = match u {
                        0xD800..=0xDBFF => {
                            s.high = u;
                            None
                        }
                        0xDC00..=0xDFFF => char::decode_utf16([s.high, u]).next().and_then(|c| c.ok()),
                        _ => char::from_u32(u as u32),
                    };
                    if let Some(c) = c.filter(|c| !c.is_control()) {
                        s.view.char(c);
                    }
                }
                redraw(h);
            }
            WM_SETCURSOR if lp.0 as u32 & 0xFFFF == HTCLIENT => {
                let c = s.try_borrow().map(|s| s.cursor).unwrap_or(IDC_ARROW);
                if let Ok(c) = LoadCursorW(None, c) {
                    SetCursor(Some(c));
                }
                return LRESULT(1);
            }
            WM_MOUSEACTIVATE if kind == Some(Kind::Popup) => return LRESULT(MA_NOACTIVATE as isize),
            WM_NCCALCSIZE if wp.0 != 0 && kind == Some(Kind::Normal) => {
                // no system title bar; when maximised, keep inside the screen
                if IsZoomed(h).as_bool() {
                    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                    let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
                    (*(lp.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0] = mi.rcWork;
                }
                return LRESULT(0);
            }
            WM_NCHITTEST if kind == Some(Kind::Normal) => {
                let (mut a, (x, y)) = (RECT::default(), xy());
                let _ = GetWindowRect(h, &mut a);
                let (x, y, e) = (x as i32, y as i32, (6.0 * scale(h)) as i32);
                let k = scale(h);
                // the corner belongs to the close button, right up to the last pixel
                let corner = s.try_borrow().is_ok_and(|s| s.view.grip() > 0.0) && x >= a.right - (WIN * k) as i32 && y < a.top + (BAR * k) as i32;
                if !IsZoomed(h).as_bool() && !corner && s.try_borrow().is_ok_and(|s| s.view.grip() > 0.0) {
                    let hit = match (x < a.left + e, x >= a.right - e, y < a.top + e, y >= a.bottom - e) {
                        (true, _, true, _) => HTTOPLEFT,
                        (_, true, true, _) => HTTOPRIGHT,
                        (true, _, _, true) => HTBOTTOMLEFT,
                        (_, true, _, true) => HTBOTTOMRIGHT,
                        (true, ..) => HTLEFT,
                        (_, true, ..) => HTRIGHT,
                        (_, _, true, _) => HTTOP,
                        (_, _, _, true) => HTBOTTOM,
                        _ => 0,
                    };
                    if hit != 0 {
                        return LRESULT(hit as isize);
                    }
                }
                // from the client area: a maximised window hangs over the screen's edges
                let mut c = POINT { x, y };
                let _ = ScreenToClient(h, &mut c);
                let at = p(c.x as f32 / k, c.y as f32 / k);
                return LRESULT(if grips(s, at) { HTCAPTION } else { HTCLIENT } as isize);
            }
            WM_NCHITTEST if kind == Some(Kind::Pin) => {
                let (mut a, (x, y)) = (RECT::default(), xy());
                let _ = GetWindowRect(h, &mut a);
                let k = scale(h);
                let at = p((x - a.left as f32) / k, (y - a.top as f32) / k);
                return LRESULT(if grips(s, at) { HTCAPTION } else { HTCLIENT } as isize);
            }
            WM_NCLBUTTONDBLCLK if kind == Some(Kind::Pin) => crate::post(crate::Act::Close(h.0 as isize)),
            WM_GETMINMAXINFO if kind == Some(Kind::Normal) => {
                let k = scale(h);
                (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (900.0 * k) as i32, y: (520.0 * k) as i32 };
            }
            WM_SIZE => redraw(h),
            WM_DPICHANGED => {
                let a = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(h, None, a.left, a.top, a.right - a.left, a.bottom - a.top, SWP_NOZORDER | SWP_NOACTIVATE);
                redraw(h);
            }
            WM_DESTROY => {
                // the surface has to go before the window it belongs to
                let had = s.try_borrow_mut().ok().and_then(|mut s| s.rt.take()).is_some();
                if had {
                    Gfx::rest();
                }
            }
            WM_CLOSE => crate::post(crate::Act::Close(h.0 as isize)),
            WM_NCDESTROY => {
                let ptr = SetWindowLongPtrW(h, GWLP_USERDATA, 0) as *mut Slot;
                ALL.with(|v| v.borrow_mut().retain(|x| *x != h));
                drop(Box::from_raw(ptr));
            }
            _ => return DefWindowProcW(h, m, wp, lp),
        }
        LRESULT(0)
    }
}
/// A theme as a little window of itself: the background as it would be, a panel and the accent.
fn theme_tile(ui: &mut Ui, a: R, t: &Theme, on: bool) -> bool {
    let k = id(("themetile", t.name));
    let hit = ui.click(a, k);
    let (h, d) = ui.feel(a, k);
    let q = R { b: a.b - 24.0, ..a }.grow(1.5 * h - 2.0 * d);
    let rad = (q.h() * 0.2).clamp(10.0, 20.0);
    let dark = t.room.dark > 0.5;
    let (room, scene) = ui.look.back.scene(t);
    let g = ui.g;
    g.tile(q, rad, &room, &scene, 41.0);
    let white = rgb(0xFFFFFF);
    let b = R { l: q.l + q.w() * 0.08, t: q.t + q.h() * 0.14, r: q.l + q.w() * 0.36, b: q.b - q.h() * 0.14 };
    g.round(b, rad * 0.5, white.a(if dark { 0.07 } else { 0.35 }));
    g.ring(b, rad * 0.5, 1.0, white.a(if dark { 0.22 } else { 0.7 }));
    for (i, w) in [0.82, 0.62, 0.74].into_iter().enumerate() {
        let y = b.t + b.h() * (0.24 + 0.25 * i as f32);
        g.round(R { l: b.l + b.w() * 0.18, t: y, r: b.l + b.w() * w, b: y + (q.h() * 0.045).max(2.0) }, 2.0, if i == 0 { t.accent } else { t.ink.a(0.45) });
    }
    g.ring(q, rad, 1.0, white.a(if dark { 0.16 } else { 0.4 }));
    chosen(ui, q, rad, on, k);
    if on {
        let o = p(q.r - 14.0, q.b - 14.0);
        ui.g.dot(o, 9.5, t.accent);
        ui.g.icon(ic::CHECK, o, 11.0, t.on_accent(), false);
    }
    ui.g.text(t.name, p(a.c().x, a.b - 7.0), Al::C, 12.5, if on { 700 } else { 500 }, ui.ink.a(if on { 0.96 } else { 0.78 }), 200.0);
    hit
}
fn chosen(ui: &mut Ui, q: R, rad: f32, on: bool, k: u64) {
    let s = ui.spring((k, "on"), if on { 1.0 } else { 0.0 }).clamp(0.0, 1.1);
    if s > 0.01 {
        ui.g.ring(q.grow(2.0 + 2.5 * s), rad + 4.0, 2.0, ui.ink.a(s));
    }
}
pub fn themes_h(w: f32) -> f32 {
    (w - 60.0) / 6.0 * 0.86 + 24.0
}
/// All the themes in a row, black first. Returns the one that was picked.
pub fn theme_row(ui: &mut Ui, a: R) -> Option<&'static str> {
    let w = (a.w() - 60.0) / 6.0;
    let now = ui.look.plain.name;
    let mut hit = None;
    for (i, t) in THEMES.iter().rev().enumerate() {
        if theme_tile(ui, r(a.l + (w + 12.0) * i as f32, a.t, w, a.h()), t, t.name == now) {
            hit = Some(t.name);
        }
    }
    hit
}
fn back_cols(w: f32) -> usize {
    if w < 800.0 { 5 } else { 9 }
}
pub fn backs_h(w: f32) -> f32 {
    BACKS.len().div_ceil(back_cols(w)) as f32 * 104.0 - 12.0
}
/// The backgrounds, each one alive in a little window of its own.
pub fn back_tiles(ui: &mut Ui, a: R) -> Option<&'static str> {
    let n = back_cols(a.w());
    let w = (a.w() - 12.0 * (n - 1) as f32) / n as f32;
    let now = ui.look.back.number();
    let time = 40.0 + ui.memo.drift;
    let mut hit = None;
    for (i, name) in BACKS.into_iter().enumerate() {
        let q = r(a.l + (w + 12.0) * (i % n) as f32, a.t + 104.0 * (i / n) as f32, w, 92.0);
        let k = id(("back", i));
        if ui.click(q, k) {
            hit = Some(name);
        }
        let (h, d) = ui.feel(q, k);
        let pic = R { b: q.b - 24.0, ..q }.grow(1.5 * h - 2.0 * d);
        let (room, mut s) = Back { kind: name.into(), ..ui.look.back.clone() }.scene(&ui.look.plain);
        if ui.look.back.react && pic.has(ui.i.at) {
            s.at = [(ui.i.at.x - pic.c().x) / pic.h(), (pic.c().y - ui.i.at.y) / pic.h()];
            s.react = 1.0;
        }
        ui.g.tile(pic, 14.0, &room, &s, time);
        ui.g.ring(pic, 14.0, 1.0, rgb(0xFFFFFF).a(if room.dark > 0.5 { 0.16 } else { 0.4 }));
        let on = i == now;
        chosen(ui, pic, 14.0, on, k);
        ui.g.text(name, p(q.c().x, q.b - 7.0), Al::C, 12.5, if on { 700 } else { 500 }, ui.ink.a(if on { 0.96 } else { 0.78 }), 200.0);
    }
    hit
}
/// The theme's own colour, then the others. `right` is where the row ends.
pub fn colour_row(ui: &mut Ui, right: P, key: &str, now: &str, own: Col) -> Option<&'static str> {
    let mut hit = None;
    for i in 0..=COLOURS.len() {
        let (name, set, c) = if i == 0 { ("The theme's", "", own) } else { (COLOURS[i - 1].0, COLOURS[i - 1].0, rgb(COLOURS[i - 1].1)) };
        let at = p(right.x - 12.0 - 31.0 * (COLOURS.len() - i) as f32, right.y);
        let a = R::mid(at, 31.0, 31.0);
        let k = id((key, i));
        if ui.click(a, k) {
            hit = Some(set);
        }
        let (h, d) = ui.feel(a, k);
        let rad = 9.5 + 1.5 * h - d;
        ui.g.dot(at, rad, c);
        if i == 0 {
            ui.g.circle(at, rad - 3.0, 1.6, rgb(0xFFFFFF).a(0.66));
        }
        ui.g.circle(at, rad, 1.0, rgb(0xFFFFFF).a(0.24));
        if now == set {
            ui.g.circle(at, rad + 3.5, 2.0, ui.ink.full());
        }
        ui.tooltip(a, name);
    }
    hit
}
/// Cut's own mark.
pub fn logo(g: &Gfx, c: P, size: f32, alpha: f32) {
    thread_local! { static PIC: Option<crate::shot::Img> = image::load_from_memory(include_bytes!("../assets/icon.png")).ok().map(|i| {
        let i = i.into_rgba8();
        let (w, h) = (i.width() as usize, i.height() as usize);
        let mut px = i.into_raw();
        px.chunks_exact_mut(4).for_each(|c| c.swap(0, 2));
        crate::shot::Img { w, h, px }
    }) }
    PIC.with(|i| {
        if let Some(i) = i {
            g.cover_from(id("logo"), i, R::mid(c, size, size), 0.0, alpha, 0.5);
        }
    });
}
pub const WIN: f32 = 138.0;
pub const BAR: f32 = 38.0;
/// The glass along the top: whatever `drops` are, and the window buttons in the very corner.
pub fn top(ui: &mut Ui, mut drops: Vec<Drop>) -> Ink {
    use crate::{Act, post};
    drops.push(Drop::new(R { l: ui.w - WIN - 4.0, t: -60.0, r: ui.w + 60.0, b: BAR }, 20.0));
    let ink = ui.glass(Glass::clear(drops).merge(14.0), "top");
    ui.ink = ink;
    for (n, (glyph, tip)) in [(ic::MINUS, "Minimise"), (if ui.max { ic::COPY_SIMPLE } else { ic::SQUARE }, if ui.max { "Restore" } else { "Maximise" }), (ic::X, "Close")].into_iter().enumerate() {
        let a = r(ui.w - WIN + 46.0 * n as f32, 0.0, 46.0, BAR);
        let k = id(("win", n));
        if ui.click(a, k) {
            post(match n {
                0 => Act::Minimise,
                1 => Act::Maximise,
                _ => Act::CloseTop,
            });
        }
        let (h, d) = ui.feel(a, k);
        let lit = R { l: a.l + if n == 0 { 0.0 } else { 2.0 }, t: -20.0, r: if n == 2 { ui.w + 20.0 } else { a.r - 2.0 }, b: BAR - 3.0 };
        ui.g.round(lit, 14.0, if n == 2 { rgb(0xD63E48).a(h.min(1.0)) } else { ink.a(0.13 * h) });
        let c = if n == 2 { ink.full().mix(rgb(0xFFFFFF), h.min(1.0)) } else { ink.full() };
        ui.g.icon(glyph, p(a.c().x, 18.0), 15.0 - 1.5 * d, c, false);
        ui.tooltip(a, tip);
    }
    ink
}
/// Text across the page in the middle, when there is nothing to show.
pub fn empty(ui: &Ui, c: P, glyph: &str, head: &str, sub: &str) {
    ui.g.icon(glyph, c.add(0.0, -52.0), 46.0, ui.ink.a(0.45), false);
    ui.g.text(head, c, Al::C, 20.0, 700, ui.ink.full(), ui.w);
    if sub.is_empty() {
        return;
    }
    ui.g.text(sub, c.add(0.0, 28.0), Al::C, 14.0, 500, ui.ink.dim(), ui.w - 60.0);
}
