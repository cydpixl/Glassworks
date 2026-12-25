//! Drawing on a snip, and telling the agent what is wrong with it.
use crate::brain::Ready;
use crate::gfx::*;
use crate::shot::{self, Img};
use crate::store;
use crate::ui::*;
use crate::{Act, Do, Note, ic, post};
use std::sync::Arc;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub const COLORS: [Col; 6] = [rgb(0xFF4D57), rgb(0xFFB020), rgb(0x3DDC84), rgb(0x3D9BFF), rgb(0xF4F5F8), rgb(0x17181C)];
const SIZES: [f32; 3] = [3.0, 5.0, 9.0];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Move,
    Crop,
    Pen,
    Marker,
    Arrow,
    Box,
    Step,
    Text,
    Hide,
}
const TOOLS: [(Tool, &str, &str); 9] = [
    (Tool::Move, ic::CURSOR, "Move things  (V)"),
    (Tool::Crop, ic::CROP, "Crop  (C)"),
    (Tool::Pen, ic::PENCIL_SIMPLE, "Pen  (P)"),
    (Tool::Marker, ic::HIGHLIGHTER, "Highlighter  (H)"),
    (Tool::Arrow, ic::ARROW_UP_RIGHT, "Arrow  (A)"),
    (Tool::Box, ic::SQUARE, "Box  (R)"),
    (Tool::Step, ic::NUMBER_CIRCLE_ONE, "Numbered steps  (N)"),
    (Tool::Text, ic::TEXT_T, "Text  (T)"),
    (Tool::Hide, ic::EYE_SLASH, "Hide something private  (X)"),
];
/// Something drawn on the picture. Places and sizes are in `raw` pixels.
#[derive(Clone, Debug)]
enum Obj {
    Pen(Vec<P>, Col, f32),
    Marker(Vec<P>, Col, f32),
    Arrow(P, P, Col, f32),
    Box(R, Col, f32),
    Step(P, u32, Col, f32),
    Text(P, String, Col, f32),
    Hide(R),
}
fn text_size(w: f32) -> f32 {
    10.0 + w * 2.6
}
fn step_size(w: f32) -> f32 {
    8.0 + w * 1.5
}
impl Obj {
    fn bounds(&self) -> R {
        let round = |v: &[P], w: f32| v.iter().fold(R { l: 1e9, t: 1e9, r: -1e9, b: -1e9 }, |b, q| R { l: b.l.min(q.x), t: b.t.min(q.y), r: b.r.max(q.x), b: b.b.max(q.y) }).grow(w / 2.0);
        match self {
            Obj::Pen(v, _, w) => round(v, *w),
            Obj::Marker(v, _, w) => round(v, *w * 4.0),
            Obj::Arrow(a, b, _, w) => R::of(*a, *b).grow(*w * 1.5),
            Obj::Box(a, _, w) => a.grow(*w / 2.0),
            Obj::Step(c, _, _, w) => R::mid(*c, 0.0, 0.0).grow(step_size(*w)),
            Obj::Text(a, s, _, w) => {
                let (tw, th) = core().size(&core().layout(s, text_size(*w), 700, 1e6));
                r(a.x, a.y, tw.max(8.0), th)
            }
            Obj::Hide(a) => *a,
        }
    }
    fn shift(&mut self, x: f32, y: f32) {
        match self {
            Obj::Pen(v, ..) | Obj::Marker(v, ..) => v.iter_mut().for_each(|q| *q = q.add(x, y)),
            Obj::Arrow(a, b, ..) => (*a, *b) = (a.add(x, y), b.add(x, y)),
            Obj::Box(a, ..) | Obj::Hide(a) => *a = a.shift(x, y),
            Obj::Step(c, ..) => *c = c.add(x, y),
            Obj::Text(a, ..) => *a = a.add(x, y),
        }
    }
    fn draw(&self, g: &Gfx, raw: &Img, key: u64) {
        match self {
            Obj::Pen(v, c, w) => g.stroke(v, *w, *c),
            Obj::Marker(v, c, w) => g.stroke(v, *w * 4.0, c.a(0.38)),
            Obj::Arrow(a, b, c, w) => {
                let d = a.dist(*b).max(0.01);
                let (ux, uy) = ((b.x - a.x) / d, (b.y - a.y) / d);
                let n = (w * 3.4 + 5.0).min(d * 0.8);
                let neck = p(b.x - ux * n * 0.85, b.y - uy * n * 0.85);
                g.line(*a, neck, *w, *c);
                let back = p(b.x - ux * n, b.y - uy * n);
                let side = n * 0.55;
                let tri = [*b, p(back.x - uy * side, back.y + ux * side), p(back.x + uy * side, back.y - ux * side)];
                g.poly(&tri, *c);
                // a thin outline rounds the points of the head
                for i in 0..3 {
                    g.line(tri[i], tri[(i + 1) % 3], w * 0.4, *c);
                }
            }
            Obj::Box(a, c, w) => g.ring(*a, 4.0 + w * 0.6, *w, *c),
            Obj::Step(c, n, k, w) => {
                let s = step_size(*w);
                g.dot(*c, s, *k);
                g.circle(*c, s, 1.5, Col(1.0, 1.0, 1.0, 0.9));
                g.text(&n.to_string(), *c, Al::C, s * 1.15, 700, if k.luma() > 0.6 { rgb(0x17181C) } else { rgb(0xFFFFFF) }, 1e6);
            }
            Obj::Text(a, s, c, w) => {
                let l = core().layout(s, text_size(*w), 700, 1e6);
                // a soft edge in the opposite tone keeps it readable on anything
                let e = if c.luma() > 0.66 { rgb(0).a(0.4) } else { rgb(0xFFFFFF).a(0.85) };
                let o = 0.5 + w * 0.16;
                for (x, y) in [(-o, 0.0), (o, 0.0), (0.0, -o), (0.0, o), (-o, -o), (o, o), (-o, o), (o, -o)] {
                    g.lay(&l, a.add(x, y), e);
                }
                g.lay(&l, *a, *c);
            }
            Obj::Hide(a) => {
                let a = a.clip(raw.rect());
                if a.w() < 2.0 || a.h() < 2.0 {
                    return;
                }
                let (x, y, w, h) = raw.inside(a);
                let mut i = raw.crop(a);
                let all = i.rect();
                shot::hide(&mut i, all);
                g.forget(key);
                g.image(key, &i, r(x as f32, y as f32, w as f32, h as f32), None, true);
            }
        }
    }
}

#[derive(Clone)]
struct State {
    objs: Vec<Obj>,
    crop: R,
    improved: bool,
}
pub struct Editor {
    r: Arc<Ready>,
    s: State,
    undo: Vec<State>,
    redo: Vec<State>,
    tool: Tool,
    color: usize,
    size: usize,
    draft: Option<Obj>,
    from: P,
    picked: Option<usize>,
    /// the text object being typed, by place in `objs`
    typing: Option<(usize, Field)>,
    crop: Option<R>,
    note: Field,
    noting: bool,
    zoom: f32,
    pan: P,
    agent: String,
    changed: bool,
    status: Option<(String, f32)>,
}
impl Editor {
    pub fn new(ready: Arc<Ready>) -> Editor {
        let c = store::cfg();
        let improved = !Arc::ptr_eq(&ready.raw, &ready.base);
        Editor {
            s: State { objs: ready.hides.iter().map(|a| Obj::Hide(*a)).collect(), crop: ready.raw.rect(), improved },
            r: ready,
            undo: vec![],
            redo: vec![],
            tool: Tool::Arrow,
            color: c.color.min(5),
            size: c.size.min(2),
            draft: None,
            from: p(0.0, 0.0),
            picked: None,
            typing: None,
            crop: None,
            note: Field::default(),
            noting: false,
            zoom: 1.0,
            pan: p(0.0, 0.0),
            agent: crate::agent::find().map(|t| t.name).unwrap_or_else(|| "agent".into()),
            changed: false,
            status: None,
        }
    }
    fn mark(&mut self) {
        self.undo.push(self.s.clone());
        self.redo.clear();
        self.changed = true;
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
    }
    fn step(&mut self, back: bool) {
        self.typing = None;
        self.picked = None;
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(s) = from.pop() {
            to.push(std::mem::replace(&mut self.s, s));
            self.changed = true;
        }
    }
    fn stop_typing(&mut self) {
        if let Some((n, f)) = self.typing.take()
            && f.s.trim().is_empty()
            && n < self.s.objs.len()
        {
            self.s.objs.remove(n);
        }
    }
    fn pick_tool(&mut self, t: Tool) {
        self.stop_typing();
        self.tool = t;
        self.picked = None;
        self.crop = (t == Tool::Crop).then_some(self.s.crop);
    }
    fn apply_crop(&mut self) {
        if let Some(c) = self.crop.take() {
            let c = c.clip(self.r.raw.rect());
            if c != self.s.crop && c.w() >= 4.0 && c.h() >= 4.0 {
                self.mark();
                self.s.crop = c;
                (self.zoom, self.pan) = (1.0, p(0.0, 0.0));
            }
        }
        self.tool = Tool::Move;
    }
    fn delete_picked(&mut self) {
        if let Some(n) = self.picked.take()
            && n < self.s.objs.len()
        {
            self.mark();
            self.s.objs.remove(n);
        }
    }
    fn base(&self) -> (&Arc<Img>, f32) {
        if self.s.improved { (&self.r.base, self.r.k()) } else { (&self.r.raw, 1.0) }
    }
    /// The finished picture, at the full size of what it is drawn on.
    pub fn export(&self) -> Option<Img> {
        let (b, k) = self.base();
        let c = self.s.crop;
        let (w, h) = ((c.w() * k).round().max(1.0), (c.h() * k).round().max(1.0));
        core()
            .paint(w as usize, h as usize, false, |g| {
                g.image(1, b, r(0.0, 0.0, w, h), Some(c.scale(k)), true);
                g.at(k, -c.l * k, -c.t * k);
                for (i, o) in self.s.objs.iter().enumerate() {
                    o.draw(g, &self.r.raw, 100 + i as u64);
                }
                g.plain();
            })
            .ok()
    }
    /// Renders, saves over the snip, and passes it on.
    fn finish(&mut self, what: Do) {
        self.stop_typing();
        if self.crop.is_some() {
            self.apply_crop();
        }
        let Some(img) = self.export() else {
            self.status = Some(("That did not work. Try again".into(), 4.0));
            return;
        };
        let out = Arc::new(img);
        let ready = Arc::new(Ready { snip: self.r.snip.clone(), raw: out.clone(), base: out.clone(), out, hides: vec![] });
        self.changed = false;
        post(Act::Edited { what, ready, note: self.note.s.trim().to_string() });
    }
}
impl View for Editor {
    fn picture(&self) -> Option<Img> {
        self.export()
    }
    fn note(&mut self, n: &Note) {
        match n {
            Note::Status { id, head, sub, .. } if *id == self.r.snip.id => self.status = Some((if sub.is_empty() { head.clone() } else { format!("{head}. {sub}") }, 4.0)),
            // closing keeps what was drawn
            Note::Closing if self.changed => self.finish(Do::Save),
            _ => {}
        }
    }
    fn char(&mut self, c: char) {
        if let Some((n, f)) = &mut self.typing {
            f.put(&c.to_string());
            if let Some(Obj::Text(_, s, ..)) = self.s.objs.get_mut(*n) {
                *s = f.s.clone();
            }
        } else if self.noting {
            self.note.put(&c.to_string());
        }
    }
    fn key(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        if let Some((n, f)) = &mut self.typing {
            match k {
                VK_RETURN | VK_ESCAPE => self.stop_typing(),
                _ => {
                    f.key(k, ctrl);
                    if let Some(Obj::Text(_, s, ..)) = self.s.objs.get_mut(*n) {
                        *s = f.s.clone();
                    }
                }
            }
            return;
        }
        if self.noting {
            match k {
                VK_RETURN => self.finish(Do::Agent),
                VK_ESCAPE => self.noting = false,
                _ => drop(self.note.key(k, ctrl)),
            }
            return;
        }
        match k {
            VK_Z if ctrl => self.step(!shift),
            VK_Y if ctrl => self.step(false),
            VK_C if ctrl => self.finish(Do::Copy),
            VK_S if ctrl => self.finish(Do::Save),
            VK_RETURN if self.crop.is_some() => self.apply_crop(),
            VK_ESCAPE if self.crop.is_some() => self.pick_tool(Tool::Move),
            VK_ESCAPE if self.picked.is_some() => self.picked = None,
            VK_ESCAPE => post(Act::CloseTop),
            VK_DELETE | VK_BACK => self.delete_picked(),
            _ if ctrl => {}
            VK_V => self.pick_tool(Tool::Move),
            VK_C => self.pick_tool(Tool::Crop),
            VK_P => self.pick_tool(Tool::Pen),
            VK_H => self.pick_tool(Tool::Marker),
            VK_A => self.pick_tool(Tool::Arrow),
            VK_R => self.pick_tool(Tool::Box),
            VK_N => self.pick_tool(Tool::Step),
            VK_T => self.pick_tool(Tool::Text),
            VK_X => self.pick_tool(Tool::Hide),
            _ => {}
        }
    }
    fn frame(&mut self, ui: &mut Ui) {
        let (g, t) = (ui.g, ui.t);
        ui.room(0.6);
        let light = rgb(0xFFFFFF);
        let room = R { l: 92.0, t: 72.0, r: ui.w - 32.0, b: ui.h - 92.0 };
        // cropping shows the whole picture, everything else shows the cropped one
        let view = if self.crop.is_some() { self.r.raw.rect() } else { self.s.crop };
        let fit = room.fit(view.w(), view.h(), 2.0);
        let z0 = fit.w() / view.w();
        if ui.i.wheel != 0.0 && room.has(ui.i.at) && self.crop.is_none() {
            let z = (self.zoom * 1.2f32.powf(ui.i.wheel)).clamp(1.0, 12.0);
            // the point under the pointer stays where it is
            let c = fit.c().add(self.pan.x, self.pan.y);
            let q = z / self.zoom;
            self.pan = p(ui.i.at.x - (ui.i.at.x - c.x) * q - fit.c().x, ui.i.at.y - (ui.i.at.y - c.y) * q - fit.c().y);
            self.zoom = z;
        }
        if self.zoom <= 1.001 {
            self.pan = p(0.0, 0.0);
        }
        let z = z0 * self.zoom;
        let c = fit.c().add(self.pan.x, self.pan.y);
        let shown = R::mid(c, view.w() * z, view.h() * z);
        let to_pic = |q: P| p((q.x - shown.l) / z + view.l, (q.y - shown.t) / z + view.t);

        // controls claim the pointer first
        let tools: Vec<Tab> = TOOLS.iter().map(|(_, g, tip)| (*g, String::new(), *tip)).collect();
        const H: f32 = 36.0;
        let tw = ui.tabs_w(H, &tools);
        let name = r(12.0, 12.0, 44.0, 44.0);
        // in the middle, unless the window buttons need the room
        let bx = (ui.w / 2.0 - tw / 2.0 - 5.0).min(ui.w - WIN - 26.0 - tw).max(name.r + 10.0);
        let bar = r(bx, 12.0, tw + 10.0, 44.0);
        let side = r(16.0, 74.0, 52.0, 398.0f32.min(ui.h - 166.0));
        let foot = r(16.0, ui.h - 70.0, ui.w - 32.0, 54.0);
        let on_ui = bar.has(ui.i.at) || side.has(ui.i.at) || foot.has(ui.i.at) || ui.i.at.y < 62.0;

        // drawing
        let at = to_pic(ui.i.at);
        let (col, wd) = (COLORS[self.color], SIZES[self.size] * (self.r.raw.w.max(self.r.raw.h) as f32 / 900.0).clamp(0.8, 2.4));
        let on_pic = !on_ui && room.grow(12.0).has(ui.i.at);
        if on_pic && ui.i.pressed {
            self.noting = false;
            let was_typing = self.typing.is_some();
            self.stop_typing();
            self.from = at;
            match self.tool {
                Tool::Crop => {}
                Tool::Move => {
                    self.picked = self.s.objs.iter().rposition(|o| o.bounds().grow(5.0 / z).has(at));
                    if let Some(n) = self.picked {
                        if ui.i.double
                            && let Obj::Text(_, s, ..) = &self.s.objs[n]
                        {
                            self.typing = Some((n, Field::of(s)));
                        } else {
                            self.mark();
                        }
                    }
                }
                Tool::Text if was_typing => {}
                Tool::Text => {
                    self.mark();
                    self.s.objs.push(Obj::Text(at.add(0.0, -text_size(wd) * 0.6), String::new(), col, wd));
                    self.typing = Some((self.s.objs.len() - 1, Field::default()));
                }
                Tool::Step => {
                    self.mark();
                    let n = self.s.objs.iter().filter_map(|o| if let Obj::Step(_, n, ..) = o { Some(*n) } else { None }).max().unwrap_or(0) + 1;
                    self.s.objs.push(Obj::Step(at, n, col, wd));
                }
                Tool::Pen => self.draft = Some(Obj::Pen(vec![at], col, wd)),
                Tool::Marker => self.draft = Some(Obj::Marker(vec![at], col, wd)),
                Tool::Arrow => self.draft = Some(Obj::Arrow(at, at, col, wd)),
                Tool::Box => self.draft = Some(Obj::Box(R::of(at, at), col, wd)),
                Tool::Hide => self.draft = Some(Obj::Hide(R::of(at, at))),
            }
        }
        let from = self.from;
        let straight = ui.i.shift;
        match &mut self.draft {
            Some(Obj::Pen(v, ..) | Obj::Marker(v, ..)) => {
                if straight {
                    v.truncate(1);
                    v.push(at);
                } else if v.last().is_some_and(|q| q.dist(at) > 1.5 / z) {
                    v.push(at);
                }
            }
            Some(Obj::Arrow(_, b, ..)) => {
                *b = at;
                if straight {
                    // held to the nearest eighth of a turn
                    let (d, a) = (from.dist(at), (at.y - from.y).atan2(at.x - from.x));
                    let q = std::f32::consts::FRAC_PI_4;
                    let a = (a / q).round() * q;
                    *b = p(from.x + d * a.cos(), from.y + d * a.sin());
                }
            }
            Some(Obj::Box(a, ..) | Obj::Hide(a)) => *a = R::of(from, at),
            _ => {}
        }
        if ui.i.released
            && let Some(o) = self.draft.take()
        {
            let b = o.bounds();
            // a plain click draws nothing
            let big = match &o {
                Obj::Pen(..) | Obj::Marker(..) => true,
                Obj::Arrow(a, b, ..) => a.dist(*b) > 6.0 / z,
                _ => b.w() > 5.0 / z && b.h() > 5.0 / z,
            };
            if big {
                self.mark();
                self.s.objs.push(o);
            }
        }
        if self.tool == Tool::Move && ui.i.down && !on_ui && self.typing.is_none() {
            let (dx, dy) = (at.x - self.from.x, at.y - self.from.y);
            if let Some(n) = self.picked {
                if n < self.s.objs.len() {
                    self.s.objs[n].shift(dx, dy);
                }
                self.from = at;
            } else if self.zoom > 1.0 {
                self.pan = self.pan.add(dx * z, dy * z);
            }
        }

        // the picture
        g.shadow(shown.clip(room.grow(20.0)), 4.0, 22.0, 0.34);
        g.clip(room.grow(20.0), || {
            let (b, k) = self.base();
            let key = if self.s.improved { 2 } else { 1 };
            g.image(key, b, shown, Some(view.scale(k)), false);
            g.clip(shown, || {
                g.at(z, shown.l - view.l * z, shown.t - view.t * z);
                for (i, o) in self.s.objs.iter().chain(&self.draft).enumerate() {
                    o.draw(g, &self.r.raw, 100 + i as u64);
                }
                g.plain();
            });
        });
        let to_win = |a: R| R { l: (a.l - view.l) * z + shown.l, t: (a.t - view.t) * z + shown.t, r: (a.r - view.l) * z + shown.l, b: (a.b - view.t) * z + shown.t };
        if let Some(n) = self.picked
            && let Some(o) = self.s.objs.get(n)
        {
            g.ring(to_win(o.bounds()).grow(4.0), 5.0, 1.5, t.accent);
        }
        if let Some((n, f)) = &self.typing
            && let Some(o @ Obj::Text(a, _, _, w)) = self.s.objs.get(*n)
        {
            let b = to_win(o.bounds());
            g.ring(b.grow(5.0), 5.0, 1.5, t.accent);
            let head: String = f.s.chars().take(f.at).collect();
            let x = b.l + core().width(&head, text_size(*w), 700) * z;
            if ui.time % 1.0 < 0.55 {
                g.rect(r(x, (a.y - view.t) * z + shown.t, 2.0, b.h()), t.accent);
            }
            ui.later = Some(120);
        }

        // cropping
        if let Some(mut a) = self.crop {
            let w = to_win(a);
            let shade = Col(0.0, 0.0, 0.0, 0.55);
            g.rect(R { b: w.t, ..shown }, shade);
            g.rect(R { t: w.b, ..shown }, shade);
            g.rect(R { r: w.l, t: w.t, b: w.b, ..shown }, shade);
            g.rect(R { l: w.r, t: w.t, b: w.b, ..shown }, shade);
            g.ring(w, 0.0, 1.5, light);
            let (cx, cy) = (w.c().x, w.c().y);
            // which edges each handle moves: left, top, right, bottom
            for (i, (q, e)) in [
                (p(w.l, w.t), [1, 1, 0, 0]),
                (p(w.r, w.t), [0, 1, 1, 0]),
                (p(w.r, w.b), [0, 0, 1, 1]),
                (p(w.l, w.b), [1, 0, 0, 1]),
                (p(cx, w.t), [0, 1, 0, 0]),
                (p(w.r, cy), [0, 0, 1, 0]),
                (p(cx, w.b), [0, 0, 0, 1]),
                (p(w.l, cy), [1, 0, 0, 0]),
            ]
            .into_iter()
            .enumerate()
            {
                let k = id(("crop", i));
                let hit = R::mid(q, 26.0, 26.0);
                if ui.drag(hit, k) {
                    let all = self.r.raw.rect();
                    if e[0] == 1 {
                        a.l = at.x.clamp(all.l, a.r - 8.0);
                    }
                    if e[1] == 1 {
                        a.t = at.y.clamp(all.t, a.b - 8.0);
                    }
                    if e[2] == 1 {
                        a.r = at.x.clamp(a.l + 8.0, all.r);
                    }
                    if e[3] == 1 {
                        a.b = at.y.clamp(a.t + 8.0, all.b);
                    }
                }
                g.dot(q, if ui.over(hit) || ui.held(k) { 7.5 } else { 6.0 }, light);
                g.circle(q, 6.0, 1.0, rgb(0).a(0.4));
                ui.hand |= hit.has(ui.i.at);
            }
            self.crop = Some(a);
        } else if on_pic && self.tool != Tool::Move {
            ui.cross = true;
        }

        // the glass: name and tools along the top, colours down the side, the note below
        let ink = top(ui, vec![Drop::pill(name), Drop::pill(bar)]);
        logo(g, name.c(), 30.0, 1.0);
        ui.ink = ink;
        let sel = TOOLS.iter().position(|x| x.0 == self.tool).unwrap();
        if let Some(n) = ui.tabs("tools", p(bar.l + 5.0, bar.c().y), H, &tools, sel) {
            self.pick_tool(TOOLS[n].0);
        }

        // colours, sizes, undo down the side
        let ink = ui.glass(Glass::sheet(vec![Drop::pill(side)]), "side");
        ui.ink = ink;
        let mut y = side.t + 26.0;
        let x = side.c().x;
        for (n, c) in COLORS.iter().enumerate() {
            let a = R::mid(p(x, y), 30.0, 26.0);
            if ui.click(a, id(("col", n))) {
                self.color = n;
                store::change(|c| c.color = n);
                let v = SIZES[self.size];
                self.recolor(*c, v);
            }
            let s = ui.spring(("cs", n), if n == self.color { 1.0 } else { 0.0 });
            g.dot(p(x, y), 7.5 + 1.5 * s, *c);
            g.circle(p(x, y), 7.5 + 1.5 * s, 1.0, ink.a(0.25));
            if s > 0.05 {
                g.circle(p(x, y), 12.0, 1.8, ink.a(s.clamp(0.0, 1.0)));
            }
            y += 28.0;
        }
        y += 8.0;
        for (n, s) in SIZES.iter().enumerate() {
            let a = R::mid(p(x, y), 32.0, 24.0);
            if ui.click(a, id(("size", n))) {
                self.size = n;
                store::change(|c| c.size = n);
            }
            if n == self.size {
                g.round(a, 12.0, ink.a(0.17));
            }
            g.line(p(x - 8.0, y), p(x + 8.0, y), s * 0.8, ink.a(if n == self.size { 1.0 } else { 0.55 }));
            y += 26.0;
        }
        y += 14.0;
        if ui.icon("undo", p(x, y), ic::ARROW_COUNTER_CLOCKWISE, 16.0, "Undo  (Ctrl Z)", false) {
            self.step(true);
        }
        y += 32.0;
        if ui.icon("redo", p(x, y), ic::ARROW_CLOCKWISE, 16.0, "Redo  (Ctrl Y)", false) {
            self.step(false);
        }
        y += 36.0;
        if !Arc::ptr_eq(&self.r.raw, &self.r.base) && ui.icon("improve", p(x, y), ic::SPARKLE, 16.0, "Improve", self.s.improved) {
            self.mark();
            self.s.improved = !self.s.improved;
        }

        // the note and where it goes
        ui.ink = ui.glass(Glass::sheet(vec![Drop::pill(foot)]), "foot");
        let send = format!("Send to {}", self.agent);
        let y = foot.c().y - 18.0;
        let mut x = foot.r - 8.0;
        let mut place = |ui: &Ui, glyph: &str, s: &str| {
            let w = ui.pill_w(glyph, s, 36.0) + 4.0;
            x -= w;
            let a = r(x, y, w, 36.0);
            x -= 8.0;
            a
        };
        let mark = crate::agent::mark(&self.agent);
        let a = place(ui, mark, &send);
        if ui.pill("send", a, mark, &send, true) {
            self.finish(Do::Agent);
        }
        let a = place(ui, ic::BUG, "Add to Bugs");
        if ui.pill("bug", a, ic::BUG, "Add to Bugs", false) {
            self.finish(Do::Bug);
        }
        let a = place(ui, ic::COPY, "Copy");
        if ui.pill("copy", a, ic::COPY, "Copy", false) {
            self.finish(Do::Copy);
        }
        let f = R { l: foot.l + 8.0, t: y, r: x, b: y + 36.0 };
        let mut on = self.noting;
        ui.field(&mut self.note, "note", f, "", "Add a note", &mut on);
        if on && !self.noting {
            self.stop_typing();
        }
        self.noting = on;

        ui.flash(&mut self.status, foot.t - 32.0);
    }
}
impl Editor {
    fn recolor(&mut self, c: Col, _w: f32) {
        if let Some(n) = self.picked
            && n < self.s.objs.len()
        {
            self.mark();
            match &mut self.s.objs[n] {
                Obj::Pen(_, k, _) | Obj::Marker(_, k, _) | Obj::Arrow(_, _, k, _) | Obj::Box(_, k, _) | Obj::Step(_, _, k, _) | Obj::Text(_, _, k, _) => *k = c,
                Obj::Hide(_) => {}
            }
        }
    }
}
