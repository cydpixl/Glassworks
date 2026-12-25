//! "That just arrived": identifies new downloads, then shows a drop of glass in the corner.
//! The glass is real here too: it bends a live picture of the desktop behind it.
use crate::db::{Db, Item, Settings};
use crate::glass::{Drop, Fx, Glass, spring, spring_reset};
use crate::ui::*;
use eframe::egui::{self, Align2, Color32, Context, Id, Rect, Sense, Ui, ViewportCommand, pos2, vec2};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const W: f32 = 470.0;
const H: f32 = 176.0;

/// `--detected file...`: read, identify, shelve, then tell the user.
pub fn run(files: Vec<PathBuf>) {
    let Ok(db) = Db::open() else { return };
    let cfg = db.settings();
    let mut got: Vec<Item> = vec![];
    if let Ok(p) = crate::probe::Prober::new() {
        for f in &files {
            // already on a shelf: leave it, and any edits made to it, alone
            if std::path::absolute(f).is_ok_and(|p| db.by_path(&p.to_string_lossy()).is_some()) {
                continue;
            }
            if let Some(i) = crate::identify::ingest(&db, &p, f, &cfg, true, None) {
                got.push(i);
            }
        }
    }
    if got.is_empty() || !cfg.popup || crate::system::busy_fullscreen() {
        return;
    }
    popup(got, cfg);
}
pub fn popup(got: Vec<Item>, cfg: Settings) {
    let mut wa: RECT = unsafe { std::mem::zeroed() };
    unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut _ as _, 0) };
    let opt = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Reel")
            .with_inner_size([W, H])
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_visible(false)
            .with_always_on_top(),
        centered: false,
        ..crate::options()
    };
    let _ = eframe::run_native(
        "Reel arrival",
        opt,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            let hwnd = match cc.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
                _ => 0,
            };
            let ppp = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd as _) } as f32 / 96.0;
            let (w, h) = ((W * ppp) as i32, (H * ppp) as i32);
            let at = (wa.right - w - 2, if crate::testing() { 9000 } else { wa.bottom - h - 2 });
            unsafe {
                let st = GetWindowLongPtrW(hwnd as _, GWL_EXSTYLE);
                // never takes the keyboard away from what you are doing
                SetWindowLongPtrW(hwnd as _, GWL_EXSTYLE, st | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as isize);
                // keep ourselves out of the picture we take of the desktop
                SetWindowDisplayAffinity(hwnd as _, WDA_EXCLUDEFROMCAPTURE);
                SetWindowPos(hwnd as _, HWND_TOPMOST, at.0, at.1, w, h, SWP_NOACTIVATE);
                // no border, no shadow, square: the window must be invisible around the glass
                use windows_sys::Win32::Graphics::Dwm::*;
                for (k, v) in [(33u32, 1u32), (34, 0xFFFFFFFE), (2, 1)] {
                    DwmSetWindowAttribute(hwnd as _, k as _, &v as *const u32 as _, 4);
                }
            }
            let ctx = cc.egui_ctx.clone();
            spring_reset(&ctx, Id::unique("in"), 0.0);
            Ok(Box::new(Toast {
                db: Db::open()?,
                fx: Fx::new(cc.gl.as_ref().ok_or("no gl")?),
                pics: Pictures::new(&ctx),
                got,
                hwnd,
                at: (at.0, at.1, w, h),
                desk: None,
                born: Instant::now(),
                left: cfg.popup_secs,
                leaving: None,
                done: None,
                slide: 0.0,
                shown: false,
                dev: crate::dev::Dev::from_env(),
            }))
        }),
    );
}

struct Toast {
    db: Db,
    fx: Fx,
    pics: Pictures,
    got: Vec<Item>,
    hwnd: isize,
    at: (i32, i32, i32, i32),
    desk: Option<egui::TextureHandle>,
    born: Instant,
    left: f32,
    leaving: Option<Instant>,
    done: Option<String>,
    slide: f32,
    shown: bool,
    dev: Option<crate::dev::Dev>,
}

/// What the desktop looks like where we are standing.
fn desktop(x: i32, y: i32, w: i32, h: i32) -> Option<egui::ColorImage> {
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        (bi.bmiHeader.biWidth, bi.bmiHeader.biHeight, bi.bmiHeader.biPlanes, bi.bmiHeader.biBitCount) = (w, -h, 1, 32);
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let mut out = None;
        if !bmp.is_null() {
            let old = SelectObject(dc, bmp as _);
            if BitBlt(dc, 0, 0, w, h, screen, x, y, SRCCOPY) != 0 {
                let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
                let rgb: Vec<u8> = px.chunks_exact(4).flat_map(|c| [c[2], c[1], c[0]]).collect();
                out = Some(egui::ColorImage::from_rgb([w as usize, h as usize], &rgb));
            }
            SelectObject(dc, old);
            DeleteObject(bmp as _);
        }
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
        out
    }
}

impl eframe::App for Toast {
    fn raw_input_hook(&mut self, _: &Context, raw: &mut egui::RawInput) {
        if let Some(d) = &mut self.dev {
            d.feed(raw);
        }
    }
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let full = ctx.content_rect();
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(full));
        ui.set_clip_rect(full);
        let ui = &mut ui;
        self.pics.tick(&ctx);
        ctx.request_repaint_after(Duration::from_millis(33));
        if let Some(img) = desktop(self.at.0, self.at.1, self.at.2, self.at.3) {
            match &mut self.desk {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => self.desk = Some(ctx.load_texture("desk", img, egui::TextureOptions::LINEAR)),
            }
        }
        if let Some(t) = &self.desk {
            ui.painter().image(t.id(), full, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        if !self.shown {
            // first frame is ready, so there is no flash of an empty window
            self.shown = true;
            self.born = Instant::now();
            unsafe { ShowWindow(self.hwnd as _, SW_SHOWNOACTIVATE) };
        }

        let over = ctx.pointer_hover_pos().is_some_and(|p| full.contains(p));
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        if !over && self.leaving.is_none() {
            self.left -= dt;
            if self.left < 0.0 {
                self.leaving = Some(Instant::now());
            }
        }
        if self.leaving.is_some_and(|t| t.elapsed() > Duration::from_millis(420)) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        let k = spring(&ctx, Id::unique("in"), if self.leaving.is_some() { 0.0 } else { 1.0 }, 210.0, 21.0);
        let base = Rect::from_min_max(pos2(18.0, 18.0), pos2(W - 20.0, H - 24.0));
        let r = base.translate(vec2((1.0 - k) * (W * 0.9) + self.slide.max(0.0), 0.0));
        // fling it away to the right
        let body = ui.interact(r, Id::unique("body"), Sense::click_and_drag());
        if body.dragged() {
            self.slide += body.drag_delta().x;
        } else {
            if self.slide > 110.0 {
                self.leaving.get_or_insert(Instant::now());
            }
            self.slide *= 0.8;
        }

        let i = self.got[0].clone();
        let n = self.got.len();
        let by = r.max.y - 26.0;
        let art = Rect::from_min_size(r.min + vec2(14.0, 14.0), vec2(74.0, r.height() - 28.0));
        // action drops hang off the bottom edge and melt into the card
        let names = [("Undo", ic::ARROW_COUNTER_CLOCKWISE), ("Settings", ic::GEAR_SIX)];
        let mut g = Glass::sheet(vec![Drop::new(r, 32.0)]).alpha(k.clamp(0.0, 1.0));
        (g.calm, g.blur, g.shadow) = (0.62, 2.4, 0.55);
        g.tint = [1.0, 1.0, 1.0, 0.12];
        let ink = g.paint(ui.painter(), &self.fx, "toast");
        let p = ui.painter();
        p.rect_filled(art, 20.0, ink.a(0.12));
        if !self.pics.cover(p, art, 20.0, i.art(), Color32::WHITE) {
            icon(p, art.center(), if i.kind == "song" { ic::MUSIC_NOTES } else { ic::FILM_STRIP }, 28.0, ink.full(), true);
        }
        let x = art.max.x + 16.0;
        let w = r.max.x - x - 40.0;
        let head = match &self.done {
            Some(s) => s.clone(),
            None if n > 1 => format!("{n} new downloads added"),
            None => match i.kind.as_str() {
                "movie" => "Added to Movies".into(),
                "episode" => format!("Added to {}", i.show),
                "song" => "Added to Music".into(),
                _ if !i.platform.is_empty() => format!("{} clip added", i.platform),
                _ => "Added to Clips".into(),
            },
        };
        line(p, pos2(x, r.min.y + 26.0), Align2::LEFT_CENTER, &head, 12.5, 600, ink.dim(), w);
        let (t, s) = match i.kind.as_str() {
            _ if n > 1 => (self.got.iter().map(|i| i.title.as_str()).take(4).collect::<Vec<_>>().join(", "), String::new()),
            "episode" => (if i.title.is_empty() { i.show.clone() } else { i.title.clone() }, format!("Season {}, episode {}", i.season, i.episode)),
            "movie" => (i.title.clone(), i.subline()),
            "song" => (i.title.clone(), [i.artist.clone(), i.album.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ")),
            _ => (i.title.clone(), i.subline()),
        };
        line(p, pos2(x, r.min.y + 49.0), Align2::LEFT_CENTER, &t, 17.5, 700, ink.full(), w + 22.0);
        line(p, pos2(x, r.min.y + 71.0), Align2::LEFT_CENTER, &s, 13.0, 500, ink.dim(), w + 22.0);

        let close = icon_button(ui, pos2(r.max.x - 25.0, r.min.y + 25.0), 14.0, ic::X, ink, "x", "", false).r.clicked();
        if self.done.is_none() {
            let play = Rect::from_min_size(pos2(x, by - 18.0), vec2(82.0, 34.0));
            let bg = ink.full();
            let fg = crate::glass::Ink(1.0 - ink.0, ink.1).full();
            if solid(ui, play, "tplay", ic::PLAY, "Play", fg, bg) {
                let list: Vec<String> = self.got.iter().map(|i| i.path.clone()).collect();
                let _ = std::process::Command::new(crate::system::exe()).args(list).spawn();
                self.leaving = Some(Instant::now());
            }
            let mut bx = play.max.x + 6.0;
            for (k, (name, g)) in names.into_iter().enumerate() {
                let w = width(ui.painter(), name, 14.0, 500) + 58.0;
                let b = Rect::from_min_size(pos2(bx, by - 18.0), vec2(w, 34.0));
                bx += w + 2.0;
                if row(ui, b, ink, ("ta", k), name, "", false, g) {
                    if k == 0 {
                        let bad = self.got.iter().filter_map(|i| crate::db::undo(&self.db, i.id).err()).next();
                        self.done = Some(bad.unwrap_or(if n > 1 { "All taken back out".into() } else { "Taken back out".into() }));
                        self.left = 1.8;
                    } else {
                        let _ = std::process::Command::new(crate::system::exe()).args(["--page", "settings"]).spawn();
                        self.leaving = Some(Instant::now());
                    }
                }
            }
        }
        if close {
            self.leaving.get_or_insert(Instant::now());
        } else if body.clicked() && self.done.is_none() {
            let _ = std::process::Command::new(crate::system::exe()).args(["--page", &format!("item:{}", i.id)]).spawn();
            self.leaving = Some(Instant::now());
        }
        if let Some(d) = &mut self.dev {
            d.tick(&ctx);
        }
    }
}
