//! The icons of programs, as Windows' own thumbnail engine draws them, off the window thread.
use eframe::egui::{self, Color32, Context, Painter, Pos2, Rect, Vec2, pos2};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Shell::*;
use windows::core::HSTRING;

pub struct Icons {
    map: HashMap<Arc<str>, Option<egui::TextureHandle>>,
    ask: Sender<Arc<str>>,
    got: Receiver<(Arc<str>, Option<egui::ColorImage>)>,
}
unsafe fn pixels(b: HBITMAP) -> Option<egui::ColorImage> {
    unsafe {
        let mut i = BITMAP::default();
        GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut i as *mut _ as _));
        let (w, h) = (i.bmWidth, i.bmHeight.abs());
        if w <= 0 || h <= 0 {
            return None;
        }
        let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let n = GetDIBits(dc, b, 0, h as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if n == 0 {
            return None;
        }
        // some makers leave the alpha channel empty and mean "solid"
        let solid = px.chunks_exact(4).all(|c| c[3] == 0);
        let v = px.chunks_exact(4).map(|c| if solid { Color32::from_rgb(c[2], c[1], c[0]) } else { Color32::from_rgba_premultiplied(c[2].min(c[3]), c[1].min(c[3]), c[0].min(c[3]), c[3]) }).collect();
        Some(egui::ColorImage::new([w as usize, h as usize], v))
    }
}
fn load(p: &str) -> Option<egui::ColorImage> {
    // the made-up PC brings its own
    if let Some(d) = std::env::var_os("PULSE_DEMO_ICONS") {
        let name = std::path::Path::new(&p.to_lowercase()).file_stem()?.to_owned();
        if let Ok(i) = image::open(std::path::Path::new(&d).join(name).with_extension("png")) {
            let i = i.into_rgba8();
            return Some(egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i));
        }
    }
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(p), None).ok()?;
        let b = f.GetImage(SIZE { cx: 48, cy: 48 }, SIIGBF_ICONONLY).ok()?;
        let r = pixels(b);
        let _ = DeleteObject(b.into());
        r
    }
}
impl Icons {
    pub fn new(ctx: &Context) -> Self {
        let (ask, jobs) = channel::<Arc<str>>();
        let (tx, got) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _com = crate::system::Com::new();
            while let Ok(p) = jobs.recv() {
                let i = load(&p);
                if tx.send((p, i)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Icons { map: HashMap::new(), ask, got }
    }
    pub fn tick(&mut self, ctx: &Context) {
        for (p, i) in self.got.try_iter() {
            let t = i.map(|i| ctx.load_texture("icon", i, egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR }));
            self.map.insert(p, t);
        }
    }
    /// Draws it, or a plain sign in its place.
    pub fn paint(&mut self, p: &Painter, c: Pos2, size: f32, path: &Arc<str>, ink: Color32) {
        if !path.is_empty() {
            match self.map.get(path) {
                Some(Some(t)) => {
                    let k = ink.a() as f32 / 255.0;
                    p.image(t.id(), Rect::from_center_size(c, Vec2::splat(size)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(k));
                    return;
                }
                Some(None) => {}
                None => {
                    self.map.insert(path.clone(), None);
                    let _ = self.ask.send(path.clone());
                }
            }
        }
        crate::ui::icon(p, c, crate::ui::ic::APP_WINDOW, size * 0.85, ink.gamma_multiply(0.6), false);
    }
}
