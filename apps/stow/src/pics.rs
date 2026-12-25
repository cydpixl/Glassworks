//! Thumbnails and program icons, made by Windows' own thumbnail engine (so every format it knows works), off the
//! window thread, newest request first, and forgotten when they have not been seen for a while.
use crate::files::{Entry, Kind, ext};
use eframe::egui::{self, Color32, Context, Painter, Rect, Vec2, pos2, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Shell::*;
use windows::core::HSTRING;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Key {
    path: PathBuf,
    px: u16,
    /// a new version of the file is a new picture
    at: i64,
}
#[derive(Clone)]
enum Ask {
    Pic(Key, bool, bool),
    Peek(PathBuf),
}
enum Got {
    Pic(Key, Option<egui::ColorImage>),
    Peek(PathBuf, (Vec<Entry>, usize)),
}
enum Pic {
    Loading,
    Ready(egui::TextureHandle, u64, f64),
    Bad,
}
type Queue = Arc<(Mutex<Vec<Ask>>, Condvar)>;
pub struct Pics {
    map: HashMap<Key, Pic>,
    peeks: HashMap<PathBuf, Option<(Vec<Entry>, usize)>>,
    ask: Queue,
    got: Receiver<Got>,
}

/// Turns a Windows bitmap into something egui can hold.
unsafe fn pixels(b: HBITMAP) -> Option<egui::ColorImage> {
    unsafe {
        let mut i = BITMAP::default();
        GetObjectW(b.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut i as *mut _ as _));
        let (w, h) = (i.bmWidth, i.bmHeight.abs());
        if w <= 0 || h <= 0 {
            return None;
        }
        let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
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
fn load(p: &Path, px: i32, icon: bool, cloud: bool) -> Option<egui::ColorImage> {
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None).ok()?;
        let mut flags = if icon { SIIGBF_ICONONLY } else { SIIGBF_THUMBNAILONLY };
        if cloud {
            // never make a cloud file download itself just to be looked at
            flags = SIIGBF(flags.0 | SIIGBF_INCACHEONLY.0);
        }
        let b = f.GetImage(SIZE { cx: px, cy: px }, flags).ok()?;
        let r = pixels(b);
        let _ = DeleteObject(b.into());
        r
    }
}
fn peek(dir: &Path) -> (Vec<Entry>, usize) {
    let mut n = 0;
    let mut v: Vec<Entry> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .take(20_000)
        .inspect(|f| n += !f.metadata().is_ok_and(|m| std::os::windows::fs::MetadataExt::file_attributes(&m) & 2 != 0) as usize)
        .enumerate()
        .filter(|(i, _)| *i < 600)
        .map(|(_, f)| f)
        .filter(|f| matches!(Kind::of(&ext(&f.file_name().to_string_lossy())), Kind::Photo | Kind::Video))
        .filter_map(|f| f.metadata().ok().map(|m| Entry::new(f.path(), &m, false)))
        .filter(|e| !e.dir && !e.cloud() && !e.hidden() && e.ext() != "ico")
        .collect();
    v.sort_by_key(|e| -e.arrived());
    v.truncate(3);
    (v, n)
}

impl Pics {
    pub fn new(ctx: &Context) -> Self {
        let ask: Queue = Default::default();
        let (tx, got) = channel();
        for _ in 0..4 {
            let (ask, tx, ctx): (Queue, Sender<Got>, Context) = (ask.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _com = crate::ops::Com::new();
                loop {
                    let job = {
                        let mut q = ask.0.lock().unwrap();
                        loop {
                            match q.pop() {
                                Some(j) => break j,
                                None => q = ask.1.wait(q).unwrap(),
                            }
                        }
                    };
                    let g = match job {
                        Ask::Pic(k, icon, cloud) => {
                            let i = load(&k.path, k.px as i32, icon, cloud);
                            Got::Pic(k, i)
                        }
                        Ask::Peek(d) => {
                            let v = peek(&d);
                            Got::Peek(d, v)
                        }
                    };
                    if tx.send(g).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Pics { map: HashMap::new(), peeks: HashMap::new(), ask, got }
    }
    pub fn tick(&mut self, ctx: &Context) {
        let now = ctx.cumulative_frame_nr();
        for g in self.got.try_iter().take(24) {
            match g {
                Got::Pic(k, img) => {
                    let v = match img {
                        Some(i) => Pic::Ready(ctx.load_texture("pic", i, egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR }), now, ctx.time()),
                        None => Pic::Bad,
                    };
                    self.map.insert(k, v);
                }
                Got::Peek(d, v) => {
                    self.peeks.insert(d, Some(v));
                }
            }
        }
        if self.map.len() > 700 {
            let mut ages: Vec<u64> = self.map.values().filter_map(|p| if let Pic::Ready(_, f, _) = p { Some(*f) } else { None }).collect();
            ages.sort_unstable();
            let cut = ages.get(ages.len().saturating_sub(350)).copied().unwrap_or(0);
            self.map.retain(|_, p| !matches!(p, Pic::Ready(_, f, _) if *f < cut && *f + 4 < now) && !matches!(p, Pic::Bad));
        }
        if self.peeks.len() > 2000 {
            self.peeks.clear();
        }
    }
    pub fn clear(&mut self) {
        self.ask.0.lock().unwrap().clear();
        self.map.clear();
        self.peeks.clear();
    }
    pub fn forget_peek(&mut self, dir: &Path) {
        self.peeks.remove(dir);
    }
    fn push(&self, a: Ask) -> Option<Ask> {
        let mut q = self.ask.0.lock().unwrap();
        q.push(a);
        // scrolled past long ago
        let old = (q.len() > 260).then(|| q.remove(0));
        drop(q);
        self.ask.1.notify_one();
        old
    }
    /// Texture, its size, and how far it has faded in.
    pub fn get(&mut self, ctx: &Context, e: &Entry, px: u16, icon: bool) -> Option<(egui::TextureId, Vec2, f32)> {
        let k = Key { path: e.path.clone(), px, at: e.modified };
        match self.map.get_mut(&k) {
            Some(Pic::Ready(t, f, at)) => {
                *f = ctx.cumulative_frame_nr();
                let a = ((ctx.time() - *at) / 0.22).clamp(0.0, 1.0) as f32;
                if a < 1.0 {
                    ctx.request_repaint();
                }
                Some((t.id(), t.resolution_vec2(), a))
            }
            Some(_) => None,
            None => {
                self.map.insert(k.clone(), Pic::Loading);
                match self.push(Ask::Pic(k, icon, e.cloud())) {
                    Some(Ask::Pic(old, ..)) => drop(self.map.remove(&old)),
                    Some(Ask::Peek(d)) => drop(self.peeks.remove(&d)),
                    None => {}
                }
                None
            }
        }
    }
    pub fn failed(&self, e: &Entry, px: u16) -> bool {
        matches!(self.map.get(&Key { path: e.path.clone(), px, at: e.modified }), Some(Pic::Bad))
    }
    /// The newest few pictures inside a folder.
    pub fn peek(&mut self, dir: &Path) -> Vec<Entry> {
        if let Some(p) = self.peeks.get(dir) {
            return p.clone().unwrap_or_default().0;
        }
        self.peeks.insert(dir.to_path_buf(), None);
        if let Some(Ask::Pic(old, ..)) = self.push(Ask::Peek(dir.to_path_buf())) {
            self.map.remove(&old);
        }
        vec![]
    }
    /// How many things a folder holds, once it has been looked into.
    pub fn inside(&self, dir: &Path) -> Option<usize> {
        self.peeks.get(dir)?.as_ref().map(|p| p.1)
    }
    /// Fills `r`, cropped. Returns false while there is nothing to show.
    pub fn cover(&mut self, p: &Painter, r: Rect, radius: f32, e: &Entry, px: u16, alpha: f32) -> bool {
        let Some((tex, sz, a)) = self.get(p.ctx(), e, px, false) else { return false };
        let (ra, ia) = (r.width() / r.height(), sz.x / sz.y);
        let uv = if ia > ra { Rect::from_center_size(pos2(0.5, 0.5), vec2(ra / ia, 1.0)) } else { Rect::from_center_size(pos2(0.5, 0.42f32.max(ia / ra / 2.0)), vec2(1.0, ia / ra)) };
        p.add(egui::epaint::RectShape::filled(r, radius, Color32::WHITE.gamma_multiply(a * alpha)).with_texture(tex, uv));
        true
    }
    /// The whole picture, as large as fits. Returns where it went.
    pub fn contain(&mut self, p: &Painter, r: Rect, radius: f32, e: &Entry, px: u16, icon: bool, alpha: f32) -> Option<Rect> {
        let (tex, sz, a) = self.get(p.ctx(), e, px, icon)?;
        let k = (r.width() / sz.x).min(r.height() / sz.y).min(if icon { 1.0 } else { 4.0 });
        let q = Rect::from_center_size(r.center(), sz * k);
        p.add(egui::epaint::RectShape::filled(q, radius, Color32::WHITE.gamma_multiply(a * alpha)).with_texture(tex, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
        Some(q)
    }
}
