//! What is behind everything: which background, its colour, and how it answers the pointer. Stow's look.rs, for Direct2D.
use crate::gfx::{Col, P, Room, p, rgb};
use crate::ui::Theme;
use serde::{Deserialize, Serialize};

pub const BACKS: [&str; 9] = ["Ribbon", "Aurora", "Silk", "Stars", "Water", "Lava", "Glow", "Dots", "None"];
pub const COLOURS: [(&str, u32); 9] =
    [("Rose", 0xFF5C8A), ("Red", 0xFF5246), ("Orange", 0xFF9340), ("Gold", 0xF5C542), ("Green", 0x4CD68A), ("Teal", 0x35D0D0), ("Blue", 0x4C9BFF), ("Violet", 0x9B7BFF), ("White", 0xE8ECF6)];

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Back {
    pub kind: String,
    /// "" for the theme's, or one of COLOURS
    pub colour: String,
    pub accent: String,
    pub speed: f32,
    pub strength: f32,
    /// answers the pointer
    pub react: bool,
}
impl Default for Back {
    fn default() -> Self {
        Back { kind: "Ribbon".into(), colour: String::new(), accent: String::new(), speed: 1.0, strength: 0.8, react: true }
    }
}
/// One frame's worth of all that, for the shader.
#[derive(Clone, Copy, PartialEq)]
pub struct Scene {
    pub kind: f32,
    pub at: [f32; 2],
    pub react: f32,
    pub rings: [[f32; 4]; 10],
    pub glow: [f32; 3],
    pub glow2: [f32; 3],
    pub light: [f32; 3],
}
fn hex(name: &str) -> Option<[f32; 3]> {
    COLOURS.iter().find(|c| c.0 == name).map(|c| {
        let c = rgb(c.1);
        [c.0, c.1, c.2]
    })
}
fn blend(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}
/// The same colour a little way around the wheel.
fn turn([r, g, b]: [f32; 3], by: f32) -> [f32; 3] {
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = (hi - lo).max(1e-5);
    let h = if hi == r { (g - b) / d } else if hi == g { 2.0 + (b - r) / d } else { 4.0 + (r - g) / d };
    let h = h + by * 6.0;
    [5.0, 3.0, 1.0].map(|n: f32| {
        let k = (n + h).rem_euclid(6.0);
        hi - (hi - lo) * k.min(4.0 - k).clamp(0.0, 1.0)
    })
}
impl Back {
    pub fn number(&self) -> usize {
        BACKS.iter().position(|b| *b == self.kind).unwrap_or(0)
    }
    /// The theme with this accent and these walls.
    pub fn dress(&self, mut t: Theme) -> Theme {
        if let Some(c) = hex(&self.accent) {
            let c = if t.room.dark > 0.5 { blend(c, [1.0; 3], 0.12) } else { blend(c, [0.0; 3], 0.45) };
            t.accent = Col(c[0], c[1], c[2], 1.0);
        }
        t.room = self.scene(&t).0;
        t
    }
    pub fn scene(&self, theme: &Theme) -> (Room, Scene) {
        let mut room = theme.room;
        let dark = room.dark > 0.5;
        let own = hex(&self.colour);
        let base = own.unwrap_or(match theme.name {
            "Orchid" => [0.74, 0.40, 0.86],
            "Lagoon" => [0.10, 0.66, 0.74],
            "Ember" => [1.0, 0.50, 0.24],
            "Midnight" => [0.50, 0.40, 1.0],
            "Graphite" => [0.56, 0.64, 0.80],
            _ => [0.42, 0.52, 0.86],
        });
        let by = if own.is_some() { 0.045 } else { 0.10 };
        let glow = if dark { base } else { blend(base, room.c1, 0.25) };
        let glow2 = if dark { turn(base, by) } else { blend(turn(base, by), [1.0; 3], 0.35) };
        let mut light = [1.0; 3];
        if let Some(c) = own {
            light = blend([1.0; 3], c, 0.62);
            if room.black() {
                room.c2 = blend(room.c2, c, 0.03);
            } else {
                for v in [&mut room.c0, &mut room.c1, &mut room.c2] {
                    *v = if dark { blend(*v, blend([0.0; 3], c, 0.5), 0.22) } else { blend(*v, c, 0.42) };
                }
            }
        }
        (room, Scene { kind: self.number() as f32, at: [0.0; 2], react: 0.0, rings: [[0.0; 4]; 10], glow, glow2, light })
    }
}
/// The pointer, as the background sees it: trailing a little, leaving rings.
#[derive(Default)]
pub struct Stir {
    at: P,
    react: f32,
    rings: Vec<[f32; 4]>,
    last: P,
}
impl Stir {
    /// Moves on by one frame and fills in `s`. True while something still moves.
    pub fn tick(&mut self, back: &Back, at: P, pressed: bool, (w, h): (f32, f32), dt: f32, s: &mut Scene) -> bool {
        let dt = dt.min(0.05);
        let here = back.react && at.x > -900.0 && s.kind < 8.0;
        let to = p((at.x - w / 2.0) / h.max(1.0), (h / 2.0 - at.y) / h.max(1.0));
        let mut moving = false;
        if here {
            if self.react < 0.01 {
                (self.at, self.last) = (to, to);
            }
            let k = (dt * 9.0).min(1.0);
            self.at = self.at.add((to.x - self.at.x) * k, (to.y - self.at.y) * k);
            let wet = s.kind == 4.0;
            if (wet || s.kind == 7.0) && pressed {
                self.ring(to, 1.0);
            } else if wet && to.dist(self.last) > 0.075 {
                self.ring(to, 0.30);
            }
            moving |= to.dist(self.at) > 0.0015;
        }
        let want = here as u8 as f32;
        self.react += (want - self.react) * (dt * 5.0).min(1.0);
        moving |= (want - self.react).abs() > 0.01;
        self.rings.iter_mut().for_each(|r| r[2] += dt);
        self.rings.retain(|r| r[2] < 4.0);
        moving |= !self.rings.is_empty();
        (s.at, s.react) = ([self.at.x, self.at.y], self.react);
        for (to, r) in s.rings.iter_mut().zip(&self.rings) {
            *to = *r;
        }
        moving
    }
    fn ring(&mut self, at: P, strength: f32) {
        self.last = at;
        if self.rings.len() >= 10 {
            self.rings.remove(0);
        }
        self.rings.push([at.x, at.y, 0.0, strength]);
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn around_the_wheel() {
        let c = super::turn([1.0, 0.0, 0.0], 1.0 / 3.0);
        assert!(c[1] > 0.99 && c[0] < 0.01 && c[2] < 0.01, "{c:?}");
        let c = super::turn([0.2, 0.5, 0.9], 0.0);
        assert!((c[0] - 0.2).abs() + (c[1] - 0.5).abs() + (c[2] - 0.9).abs() < 0.01, "{c:?}");
    }
}
