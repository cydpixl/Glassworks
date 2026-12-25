//! Pictures: taking them off the screen, and making them better.
use crate::gfx::{P, R};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR};

/// Pixels as blue, green, red, alpha.
#[derive(Clone, Default)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}
impl Img {
    pub fn rect(&self) -> R {
        R { l: 0.0, t: 0.0, r: self.w as f32, b: self.h as f32 }
    }
    pub fn at(&self, x: i32, y: i32) -> [u8; 4] {
        let x = x.clamp(0, self.w as i32 - 1) as usize;
        let y = y.clamp(0, self.h as i32 - 1) as usize;
        let i = (y * self.w + x) * 4;
        [self.px[i], self.px[i + 1], self.px[i + 2], self.px[i + 3]]
    }
    /// Whole-pixel bounds of `a` inside the picture: x, y, width, height.
    pub fn inside(&self, a: R) -> (usize, usize, usize, usize) {
        let x = (a.l.round().max(0.0) as usize).min(self.w.saturating_sub(1));
        let y = (a.t.round().max(0.0) as usize).min(self.h.saturating_sub(1));
        let w = (a.r.round().max(0.0) as usize).min(self.w).saturating_sub(x).max(1);
        let h = (a.b.round().max(0.0) as usize).min(self.h).saturating_sub(y).max(1);
        (x, y, w, h)
    }
    pub fn crop(&self, a: R) -> Img {
        let (x, y, w, h) = self.inside(a);
        let mut px = Vec::with_capacity(w * h * 4);
        for j in y..y + h {
            px.extend_from_slice(&self.px[(j * self.w + x) * 4..(j * self.w + x + w) * 4]);
        }
        Img { w, h, px }
    }
    /// Clears everything outside the outline.
    pub fn lasso(&mut self, pts: &[P]) {
        for y in 0..self.h {
            let fy = y as f32 + 0.5;
            let mut xs: Vec<f32> = (0..pts.len())
                .filter_map(|i| {
                    let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                    ((a.y <= fy) != (b.y <= fy)).then(|| a.x + (fy - a.y) / (b.y - a.y) * (b.x - a.x))
                })
                .collect();
            xs.sort_by(f32::total_cmp);
            for x in 0..self.w {
                if xs.partition_point(|v| *v <= x as f32 + 0.5) % 2 == 0 {
                    let i = (y * self.w + x) * 4;
                    self.px[i..i + 4].fill(0);
                }
            }
        }
    }
    pub fn png(&self) -> Vec<u8> {
        use image::ImageEncoder;
        let solid = self.px.chunks_exact(4).all(|c| c[3] == 255);
        let mut raw = Vec::with_capacity(self.w * self.h * 4);
        for c in self.px.chunks_exact(4) {
            raw.extend_from_slice(&[c[2], c[1], c[0]]);
            if !solid {
                raw.push(c[3]);
            }
        }
        let mut out = vec![];
        let e = image::codecs::png::PngEncoder::new_with_quality(&mut out, image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::Adaptive);
        let _ = e.write_image(&raw, self.w as u32, self.h as u32, if solid { image::ExtendedColorType::Rgb8 } else { image::ExtendedColorType::Rgba8 });
        out
    }
    pub fn load(path: &std::path::Path) -> Option<Img> {
        let i = image::load_from_memory(&std::fs::read(path).ok()?).ok()?.into_rgba8();
        let (w, h) = (i.width() as usize, i.height() as usize);
        let mut px = i.into_raw();
        for c in px.chunks_exact_mut(4) {
            c.swap(0, 2);
        }
        Some(Img { w, h, px })
    }
    /// Resample with a Lanczos filter, spread over the processor's cores.
    pub fn resize(&self, w: usize, h: usize) -> Img {
        let (w, h) = (w.max(1), h.max(1));
        if (w, h) == (self.w, self.h) {
            return self.clone();
        }
        fn taps(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
            let k = from as f32 / to as f32;
            let s = k.max(1.0);
            let sinc = |x: f32| if x.abs() < 1e-5 { 1.0 } else { (x * std::f32::consts::PI).sin() / (x * std::f32::consts::PI) };
            (0..to)
                .map(|i| {
                    let c = (i as f32 + 0.5) * k - 0.5;
                    let lo = ((c - 3.0 * s).ceil().max(0.0)) as usize;
                    let hi = ((c + 3.0 * s).floor() as usize).min(from - 1);
                    let mut v: Vec<f32> = (lo..=hi)
                        .map(|j| {
                            let x = (j as f32 - c) / s;
                            sinc(x) * sinc(x / 3.0)
                        })
                        .collect();
                    let t: f32 = v.iter().sum();
                    v.iter_mut().for_each(|x| *x /= t);
                    (lo, v)
                })
                .collect()
        }
        let (tx, ty) = (taps(self.w, w), taps(self.h, h));
        let mut mid = vec![0f32; w * self.h * 4];
        rows(&mut mid, w * 4, |y, row| {
            let src = &self.px[y * self.w * 4..(y + 1) * self.w * 4];
            for (x, (lo, v)) in tx.iter().enumerate() {
                let mut a = [0f32; 4];
                for (j, k) in v.iter().enumerate() {
                    let s = &src[(lo + j) * 4..(lo + j) * 4 + 4];
                    for c in 0..4 {
                        a[c] += s[c] as f32 * k;
                    }
                }
                row[x * 4..x * 4 + 4].copy_from_slice(&a);
            }
        });
        let mut px = vec![0u8; w * h * 4];
        rows(&mut px, w * 4, |y, row| {
            let (lo, v) = &ty[y];
            let mut acc = vec![0f32; w * 4];
            for (j, k) in v.iter().enumerate() {
                let s = &mid[(lo + j) * w * 4..(lo + j + 1) * w * 4];
                for (a, s) in acc.iter_mut().zip(s) {
                    *a += s * k;
                }
            }
            for (o, a) in row.iter_mut().zip(&acc) {
                *o = a.round().clamp(0.0, 255.0) as u8;
            }
        });
        Img { w, h, px }
    }
}
fn rows<T: Send>(data: &mut [T], stride: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let n = data.len() / stride;
    let per = n.div_ceil(std::thread::available_parallelism().map_or(4, |n| n.get().min(8))).max(1);
    std::thread::scope(|s| {
        for (i, chunk) in data.chunks_mut(per * stride).enumerate() {
            let f = &f;
            s.spawn(move || chunk.chunks_mut(stride).enumerate().for_each(|(j, r)| f(i * per + j, r)));
        }
    });
}

/// What "Improve" does: small snips are enlarged so text is easy to read, washed-out ones get some
/// contrast back, and edges are sharpened a little. Colours and layout stay as they were.
pub fn improve(src: &Img) -> Img {
    let long = src.w.max(src.h) as f32;
    let k = if long < 1000.0 { (1600.0 / long).clamp(1.0, 2.0) } else { 1.0 };
    let mut out = src.resize((src.w as f32 * k).round() as usize, (src.h as f32 * k).round() as usize);
    let mut hist = [0u32; 256];
    for c in src.px.chunks_exact(4) {
        hist[(c[2] as usize * 77 + c[1] as usize * 151 + c[0] as usize * 28) >> 8] += 1;
    }
    let cut = (src.w * src.h / 400).max(1) as u32;
    let find = |up: bool| -> f32 {
        let mut n = 0;
        let hit = (0..256usize).map(|i| if up { i } else { 255 - i }).find(|i| {
            n += hist[*i];
            n > cut
        });
        hit.unwrap_or(0) as f32
    };
    let (lo, hi) = (find(true), find(false));
    // only a picture that is really flat gets stretched, and only part of the way
    let flat = hi - lo > 24.0 && hi - lo < 150.0;
    let (gain, base) = if flat { ((190.0f32 / (hi - lo)).min(1.45), (lo + hi) / 2.0) } else { (1.0, 0.0) };
    let to = base + (127.5 - base) * 0.35;
    let soft = blur(&out);
    let amt = if k > 1.0 { 0.55 } else { 0.25 };
    let stride = out.w * 4;
    rows(&mut out.px, stride, |y, row| {
        let s = &soft[y * stride..(y + 1) * stride];
        for (i, v) in row.iter_mut().enumerate() {
            if i % 4 != 3 {
                let o = *v as f32;
                let mut n = o + (o - s[i] as f32) * amt;
                if flat {
                    n = (n - base) * gain + to;
                }
                *v = n.round().clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}
/// 3x3 binomial blur.
fn blur(a: &Img) -> Vec<u8> {
    let st = a.w * 4;
    let mut out = vec![0u8; a.px.len()];
    rows(&mut out, st, |y, row| {
        let up = &a.px[y.saturating_sub(1) * st..][..st];
        let me = &a.px[y * st..][..st];
        let dn = &a.px[(y + 1).min(a.h - 1) * st..][..st];
        for i in 0..st {
            let l = if i >= 4 { i - 4 } else { i };
            let r = if i + 4 < st { i + 4 } else { i };
            let f = |s: &[u8]| s[l] as u32 + 2 * s[i] as u32 + s[r] as u32;
            row[i] = ((f(up) + 2 * f(me) + f(dn) + 8) / 16) as u8;
        }
    });
    out
}

/// Nudges each side of a hand-drawn box onto a straight edge, if there is a clear one within reach.
pub fn snap(img: &Img, a: R) -> R {
    const REACH: i32 = 9;
    let (x, y, w, h) = img.inside(a);
    if w < 40 || h < 24 {
        return a;
    }
    let diff = |p: [u8; 4], q: [u8; 4]| (0..3).map(|i| (p[i] as i32 - q[i] as i32).abs()).max().unwrap();
    // share of the side along which neighbouring pixels differ, for a cut just before `at`
    let score = |vert: bool, at: i32| {
        let (from, len) = if vert { (y as i32, h as i32) } else { (x as i32, w as i32) };
        let n = 90.min(len);
        let hits = (0..n).filter(|i| {
            let o = from + (i * (len - 1)) / n.max(1);
            let (p, q) = if vert { (img.at(at - 1, o), img.at(at, o)) } else { (img.at(o, at - 1), img.at(o, at)) };
            diff(p, q) >= 7
        });
        hits.count() as f32 / n as f32
    };
    let side = |vert: bool, v: f32, max: usize, out: i32| {
        let v = v.round() as i32;
        let best = (-REACH..=REACH).filter(|d| v + d > 0 && v + d < max as i32).map(|d| (score(vert, v + d) - d.abs() as f32 * 0.012, v + d)).max_by(|a, b| a.0.total_cmp(&b.0));
        match best {
            // a thin border has two edges: take the outer one, so the border is kept whole
            Some((s, at)) if s > 0.72 => [2, 1, 0].into_iter().map(|d| at + d * out).find(|a| *a > 0 && *a < max as i32 && score(vert, *a) > 0.72).unwrap_or(at) as f32,
            _ => v as f32,
        }
    };
    R { l: side(true, a.l, img.w, -1), t: side(false, a.t, img.h, -1), r: side(true, a.r, img.w, 1), b: side(false, a.b, img.h, 1) }
}

/// Covers an area with blocks made only from its average colour, so nothing of the text is left to recover.
pub fn hide(img: &mut Img, a: R) {
    let (x, y, w, h) = img.inside(a);
    let n = (h / 2).clamp(10, 28).max(w / 60);
    let mut sum = [0u64; 3];
    for c in img.crop(a).px.chunks_exact(4) {
        (0..3).for_each(|i| sum[i] += c[i] as u64);
    }
    let avg = sum.map(|s| (s / (w * h) as u64) as i32);
    for j in 0..h {
        for i in 0..w {
            let (bx, by) = ((i / n) as u32, (j / n) as u32);
            let v = (bx.wrapping_mul(73) ^ by.wrapping_mul(151) ^ (bx * by).wrapping_mul(37)) % 29;
            let o = ((y + j) * img.w + x + i) * 4;
            for c in 0..3 {
                img.px[o + c] = (avg[c] + v as i32 - 14).clamp(0, 255) as u8;
            }
        }
    }
}

// ------------------------------------------------------------ the screen

pub struct Screen {
    pub img: Img,
    pub x: i32,
    pub y: i32,
}
pub fn grab() -> Option<Screen> {
    unsafe {
        let m = |i| GetSystemMetrics(i);
        let (x, y, w, h) = (m(SM_XVIRTUALSCREEN), m(SM_YVIRTUALSCREEN), m(SM_CXVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN));
        let dc = GetDC(None);
        let mem = CreateCompatibleDC(Some(dc));
        let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let mut out = None;
        if let Ok(bmp) = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(mem, bmp.into());
            if BitBlt(mem, 0, 0, w, h, Some(dc), x, y, SRCCOPY).is_ok() {
                let _ = GdiFlush();
                let mut px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
                px.chunks_exact_mut(4).for_each(|c| c[3] = 255);
                out = Some(Screen { img: Img { w: w as usize, h: h as usize, px }, x, y });
            }
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
        }
        let _ = DeleteDC(mem);
        ReleaseDC(None, dc);
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    /// program file name, without .exe
    pub app: String,
    pub r: R,
}
pub fn describe(h: HWND) -> Win {
    unsafe {
        let mut b = [0u16; 300];
        let n = GetWindowTextW(h, &mut b) as usize;
        let title = String::from_utf16_lossy(&b[..n]);
        let mut a = RECT::default();
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut a as *mut _ as _, 16).is_err() {
            let _ = GetWindowRect(h, &mut a);
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let mut app = String::new();
        if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut b = [0u16; 600];
            let mut n = 600;
            if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok() {
                let s = String::from_utf16_lossy(&b[..n as usize]);
                app = std::path::Path::new(&s).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            }
            let _ = CloseHandle(p);
        }
        Win { hwnd: h.0 as isize, title, app, r: R { l: a.left as f32, t: a.top as f32, r: a.right as f32, b: a.bottom as f32 } }
    }
}
/// Every ordinary window, front to back; minimised ones too if asked.
pub fn windows(minimised: bool) -> Vec<Win> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let (v, min) = &mut *(l.0 as *mut (Vec<Win>, bool));
            let mut cloak = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloak as *mut _ as _, 4);
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            if IsWindowVisible(h).as_bool() && (*min || !IsIconic(h).as_bool()) && cloak == 0 && ex & WS_EX_TRANSPARENT.0 == 0 {
                let mut n = [0u16; 32];
                let c = GetClassNameW(h, &mut n) as usize;
                let class = String::from_utf16_lossy(&n[..c]);
                if class != "Progman" && class != "WorkerW" {
                    let w = describe(h);
                    if (*min || w.r.w() > 40.0 && w.r.h() > 30.0) && (!w.title.is_empty() || class == "Shell_TrayWnd") {
                        v.push(w);
                    }
                }
            }
            true.into()
        }
    }
    let mut v: (Vec<Win>, bool) = (vec![], minimised);
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    v.0
}
/// Screens as (whole area, scale), in the same coordinates as the windows.
pub fn monitors() -> Vec<(R, f32)> {
    use windows::Win32::UI::HiDpi::*;
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, a: *mut RECT, l: LPARAM) -> BOOL {
        unsafe {
            let (a, mut x, mut y) = (*a, 96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            (*(l.0 as *mut Vec<(R, f32)>)).push((R { l: a.left as f32, t: a.top as f32, r: a.right as f32, b: a.bottom as f32 }, x as f32 / 96.0));
            true.into()
        }
    }
    let mut v = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    v
}
