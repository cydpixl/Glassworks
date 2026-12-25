//! Test driver. With GLASSWORKS_SCRIPT set, feeds pretend input to the window and saves pictures of it,
//! so the real interface can be exercised without touching the real mouse.
//! Steps, split by ';':  wait 0.5 | move x y | click x y | right x y | down x y | up x y | wheel dy | key Space | mods ctrl | type text | shot file.png | quit
use eframe::egui::{self, Context, Event, Key, Modifiers, PointerButton, Pos2, pos2};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub struct Dev {
    steps: VecDeque<String>,
    until: Instant,
    at: Pos2,
    shot: Option<String>,
    quit: bool,
    pub film: Option<crate::glass::Film>,
    mods: Modifiers,
    frames: (u64, Instant),
}
impl Dev {
    pub fn from_env() -> Option<Dev> {
        let s = std::env::var("GLASSWORKS_SCRIPT").ok()?;
        // programs we start must not replay the script
        unsafe { std::env::remove_var("GLASSWORKS_SCRIPT") };
        Some(Dev { steps: s.split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(), until: Instant::now(), at: pos2(-50.0, -50.0), shot: None, quit: false, film: None, mods: Modifiers::default(), frames: (0, Instant::now()) })
    }
    pub fn feed(&mut self, raw: &mut egui::RawInput) {
        // the real pointer must not interfere
        if std::env::var_os("GLASSWORKS_POINTER").is_none() {
            raw.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. } | Event::PointerGone | Event::MouseWheel { .. }));
        }
        self.frames.0 += 1;
        if Instant::now() < self.until || self.shot.is_some() {
            return;
        }
        let Some(s) = self.steps.pop_front() else { return };
        let (cmd, arg) = s.split_once(' ').unwrap_or((&s, ""));
        let n: Vec<f32> = arg.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        let modifiers = self.mods;
        raw.events.push(Event::ModifiersChanged(modifiers));
        let mut btn = |button, pressed, at| raw.events.push(Event::PointerButton { pos: at, button, pressed, modifiers });
        if n.len() == 2 {
            self.at = pos2(n[0], n[1]);
        }
        match cmd {
            "wait" => self.until = Instant::now() + Duration::from_secs_f32(n.first().copied().unwrap_or(0.5)),
            "move" => raw.events.push(Event::PointerMoved(self.at)),
            "down" => {
                btn(PointerButton::Primary, true, self.at);
            }
            "up" => btn(PointerButton::Primary, false, self.at),
            "click" | "right" => {
                raw.events.push(Event::PointerMoved(self.at));
                let b = if cmd == "right" { "rdown" } else { "down" };
                let u = if cmd == "right" { "rup" } else { "up" };
                for s in [u, "wait 0.05", b, "wait 0.12"] {
                    self.steps.push_front(s.into());
                }
            }
            "rdown" => btn(PointerButton::Secondary, true, self.at),
            "rup" => btn(PointerButton::Secondary, false, self.at),
            "wheel" => {
                raw.events.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, n.first().copied().unwrap_or(-100.0)), modifiers, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel });
            }
            // held until changed: "mods ctrl shift", "mods"
            "mods" => self.mods = Modifiers { ctrl: arg.contains("ctrl"), command: arg.contains("ctrl"), shift: arg.contains("shift"), alt: arg.contains("alt"), mac_cmd: false },
            "key" => {
                if let Some(key) = Key::from_name(arg) {
                    for pressed in [true, false] {
                        raw.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
                    }
                }
            }
            "type" => raw.events.push(Event::Text(arg.into())),
            "shot" => {
                self.shot = Some(arg.into());
                // the picture is taken a frame later: hold the next step until then
                self.until = Instant::now() + Duration::from_millis(250);
            }
            "fps" => {
                eprintln!("fps {:.0}", self.frames.0 as f32 / self.frames.1.elapsed().as_secs_f32());
                self.frames = (0, Instant::now());
            }
            // "film" starts recording, "film end" reports flicker
            "film" if arg == "end" => {
                if let Some(f) = self.film.take() {
                    eprintln!("{}", crate::glass::flicker(&f));
                }
            }
            "film" => self.film = Some(Default::default()),
            "quit" => self.quit = true,
            _ => eprintln!("unknown step {s}"),
        }
    }
    pub fn tick(&mut self, ctx: &Context) {
        ctx.request_repaint();
        if let Some(p) = self.shot.take() {
            ctx.request_screenshot(move |img| {
                let px: Vec<u8> = img.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
                let _ = image::RgbImage::from_raw(img.resolution()[0] as u32, img.resolution()[1] as u32, px).unwrap().save(&p);
                eprintln!("saved {p}");
            });
        }
        if self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
