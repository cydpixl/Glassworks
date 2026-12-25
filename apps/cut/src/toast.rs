//! The small card after a snip, and pictures pinned on top of everything.
use crate::brain::Ready;
use crate::gfx::*;
use crate::shot::Img;
use crate::ui::*;
use crate::{Act, Do, Note, ic, post};
use std::sync::Arc;

pub const W: f32 = 396.0;
pub const H: f32 = 124.0;
const STAY: f32 = 7.0;

pub struct Toast {
    pub id: u64,
    pub small: Img,
    pub ready: Option<Arc<Ready>>,
    pub head: String,
    pub sub: String,
    pub bad: bool,
    pub left: f32,
}
fn shrink(img: &Img) -> Img {
    let k = (400.0 / img.w.max(img.h) as f32).min(1.0);
    img.resize((img.w as f32 * k) as usize, (img.h as f32 * k) as usize)
}
impl Toast {
    pub fn new(id: u64, img: &Img) -> Toast {
        Toast { id, small: shrink(img), ready: None, head: String::new(), sub: String::new(), bad: false, left: STAY }
    }
}
impl View for Toast {
    fn note(&mut self, n: &Note) {
        match n {
            Note::Ready(r) if r.snip.id == self.id => {
                self.small = shrink(&r.out);
                self.ready = Some(r.clone());
                self.left = STAY;
            }
            Note::Status { id, head, sub, bad } if *id == self.id => {
                (self.head, self.sub, self.bad) = (head.clone(), sub.clone(), *bad);
                self.left = if *bad { STAY * 2.0 } else { STAY };
            }
            _ => {}
        }
    }
    fn frame(&mut self, ui: &mut Ui) {
        let g = ui.g;
        let all = r(0.0, 0.0, ui.w, ui.h);
        ui.room(1.0);
        let ink = ui.ink;
        g.round(all.grow(-6.0), 14.0, ink.a(0.05));
        g.ring(all.grow(-0.5), 8.0, 1.0, ink.a(0.16));
        let come = ui.spring_from("come", 14.0, 0.0);
        let pic = r(12.0 + come, 12.0, 148.0, H - 24.0);
        g.round(pic, 12.0, ink.a(0.08));
        g.cover_from(if self.ready.is_some() { 2 } else { 1 }, &self.small, pic, 12.0, 1.0, 0.0);
        let x = pic.r + 16.0;
        let Some(ready) = self.ready.clone() else {
            if self.bad {
                g.text(&self.head, p(x, 34.0), Al::L, 15.0, 600, ink.full(), ui.w - x - 36.0);
                g.para(&self.sub, p(x, 50.0), 12.5, 500, ink.dim(), ui.w - x - 16.0);
                self.count(ui, all);
            } else {
                ui.spinner(p(x + 9.0, all.c().y), 18.0, ink.a(0.7));
                g.text(if crate::store::cfg().improve { "Improving" } else { "Saving" }, p(x + 28.0, all.c().y), Al::L, 14.5, 600, ink.full(), 200.0);
            }
            return;
        };
        if ui.click(pic, id("pic")) {
            post(Act::Do(Do::Edit, ready.clone()));
        }
        let h = ui.spring("ph", if ui.over(pic) { 1.0 } else { 0.0 });
        if h > 0.02 {
            g.round(pic, 12.0, Col(0.0, 0.0, 0.0, (0.45 * h).max(0.0)));
            g.icon(ic::PENCIL_SIMPLE, pic.c(), 22.0, Col(1.0, 1.0, 1.0, h.clamp(0.0, 1.0)), false);
        }
        g.text(&self.head, p(x, 27.0), Al::L, 15.0, 600, ink.full(), ui.w - x - 38.0);
        g.text(&self.sub, p(x, 47.0), Al::L, 12.5, 500, ink.dim(), ui.w - x - 16.0);
        let bs = [
            (ic::PENCIL_SIMPLE, "Edit", Do::Edit),
            (ic::TEXT_AA, "Copy the words in it", Do::Words),
            (ic::BUG, "Add to Bugs", Do::Bug),
            (ic::ROBOT, "Send to agent", Do::Agent),
            (ic::PUSH_PIN, "Pin on top", Do::Pin),
            (ic::TRASH, "Delete", Do::Delete),
        ];
        let step = (ui.w - x - 12.0) / bs.len() as f32;
        for (n, (glyph, tip, what)) in bs.into_iter().enumerate() {
            if ui.icon(tip, p(x + step * n as f32 + step / 2.0 - 5.0, 86.0), glyph, 17.0, tip, false) {
                post(Act::Do(what, ready.clone()));
            }
        }
        if ui.icon("x", p(ui.w - 20.0, 20.0), ic::X, 12.0, "", false) {
            post(Act::CloseToast);
        }
        self.count(ui, all);
    }
}
impl Toast {
    /// A thin line runs down; resting the pointer on the card holds it.
    fn count(&mut self, ui: &mut Ui, all: R) {
        if all.has(ui.i.at) {
            self.left = self.left.max(3.0);
        } else {
            self.left -= ui.dt.min(0.2);
        }
        if self.left <= 0.0 {
            post(Act::CloseToast);
        }
        let k = (self.left / STAY).clamp(0.0, 1.0);
        ui.g.round(r(12.0, all.b - 5.0, (all.w() - 24.0) * k, 2.0), 1.0, ui.t.accent.a(0.7));
        ui.later = Some(ui.later.unwrap_or(999).min(33));
    }
}

/// A picture kept on top of everything. Drag to move, wheel to resize, double-click or X to close.
pub struct Pin(pub Arc<Img>);
impl View for Pin {
    fn grip(&self) -> f32 {
        1e6
    }
    fn frame(&mut self, ui: &mut Ui) {
        ui.g.clear(rgb(0x101114));
        ui.g.image(1, &self.0, r(0.0, 0.0, ui.w, ui.h), None, false);
        if ui.i.wheel != 0.0 {
            post(Act::PinZoom(ui.i.wheel));
        }
        // the close button is there when the pointer is, right in the corner
        let h = ui.spring("near", if ui.i.at.x > 0.0 { 1.0 } else { 0.0 }).clamp(0.0, 1.0);
        ui.ink = ui.glass(Glass::clear(vec![Drop::new(R { l: ui.w - 38.0, t: -30.0, r: ui.w + 30.0, b: 34.0 }, 16.0)]).alpha(h), "x");
        let a = r(ui.w - 38.0, 0.0, 38.0, 34.0);
        ui.g.icon(ic::X, p(a.c().x + 1.0, 16.0), 14.0, ui.ink.full(), false);
        if ui.click(a, id("x")) {
            post(Act::CloseTop);
        }
    }
    fn key(&mut self, k: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY, _: bool, _: bool) {
        if k == windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE {
            post(Act::CloseTop);
        }
    }
}
