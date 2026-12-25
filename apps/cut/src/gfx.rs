//! Drawing: Direct2D, DirectWrite and the glass, behind a handful of plain calls.
use crate::gpu::*;
use crate::look::Scene;
use crate::shot::Img;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{DXGI_PRESENT, DXGI_SWAP_CHAIN_FLAG, IDXGISwapChain1};
use windows::core::{PCWSTR, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct P {
    pub x: f32,
    pub y: f32,
}
pub fn p(x: f32, y: f32) -> P {
    P { x, y }
}
impl P {
    pub fn dist(self, o: P) -> f32 {
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2)).sqrt()
    }
    pub fn add(self, x: f32, y: f32) -> P {
        p(self.x + x, self.y + y)
    }
    fn v(self) -> Vector2 {
        Vector2 { X: self.x, Y: self.y }
    }
}
/// A rectangle by its edges.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct R {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}
pub fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { l: x, t: y, r: x + w, b: y + h }
}
impl R {
    pub fn of(a: P, b: P) -> R {
        R { l: a.x.min(b.x), t: a.y.min(b.y), r: a.x.max(b.x), b: a.y.max(b.y) }
    }
    pub fn mid(c: P, w: f32, h: f32) -> R {
        r(c.x - w / 2.0, c.y - h / 2.0, w, h)
    }
    pub fn w(&self) -> f32 {
        self.r - self.l
    }
    pub fn h(&self) -> f32 {
        self.b - self.t
    }
    pub fn c(&self) -> P {
        p((self.l + self.r) / 2.0, (self.t + self.b) / 2.0)
    }
    pub fn grow(&self, d: f32) -> R {
        R { l: self.l - d, t: self.t - d, r: self.r + d, b: self.b + d }
    }
    pub fn has(&self, a: P) -> bool {
        a.x >= self.l && a.x < self.r && a.y >= self.t && a.y < self.b
    }
    pub fn clip(&self, o: R) -> R {
        let l = self.l.max(o.l);
        let t = self.t.max(o.t);
        R { l, t, r: self.r.min(o.r).max(l), b: self.b.min(o.b).max(t) }
    }
    pub fn shift(&self, x: f32, y: f32) -> R {
        R { l: self.l + x, t: self.t + y, r: self.r + x, b: self.b + y }
    }
    pub fn scale(&self, k: f32) -> R {
        R { l: self.l * k, t: self.t * k, r: self.r * k, b: self.b * k }
    }
    /// The largest rectangle of size w:h inside this one, never enlarged past `max` times.
    pub fn fit(&self, w: f32, h: f32, max: f32) -> R {
        let k = (self.w() / w).min(self.h() / h).min(max);
        R::mid(self.c(), w * k, h * k)
    }
    fn d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.l, top: self.t, right: self.r, bottom: self.b }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Col(pub f32, pub f32, pub f32, pub f32);
pub const fn rgb(h: u32) -> Col {
    Col((h >> 16 & 255) as f32 / 255.0, (h >> 8 & 255) as f32 / 255.0, (h & 255) as f32 / 255.0, 1.0)
}
impl Col {
    pub const fn a(self, a: f32) -> Col {
        Col(self.0, self.1, self.2, self.3 * a)
    }
    pub fn mix(self, o: Col, k: f32) -> Col {
        let f = |a: f32, b: f32| a + (b - a) * k;
        Col(f(self.0, o.0), f(self.1, o.1), f(self.2, o.2), f(self.3, o.3))
    }
    pub fn luma(self) -> f32 {
        self.0 * 0.299 + self.1 * 0.587 + self.2 * 0.114
    }
    fn d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.0, g: self.1, b: self.2, a: self.3 }
    }
}

/// What these files call themselves; the weights are inside.
pub const FIGTREE: PCWSTR = w!("Figtree Light");
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Face {
    Text(u16),
    Icon,
    IconFill,
}
pub struct Core {
    d2d: ID2D1Factory1,
    gpu: Gpu,
    dw: IDWriteFactory5,
    fonts: IDWriteFontCollection1,
    formats: RefCell<HashMap<(Face, u32), IDWriteTextFormat>>,
    round: ID2D1StrokeStyle,
    // the fonts live in memory for as long as this loader does
    _loader: IDWriteInMemoryFontFileLoader,
}
thread_local! { static CORE: RefCell<Option<std::rc::Rc<Core>>> = const { RefCell::new(None) }; }
pub fn core() -> std::rc::Rc<Core> {
    CORE.with(|c| c.borrow_mut().get_or_insert_with(|| std::rc::Rc::new(Core::new().expect("Direct2D"))).clone())
}
/// At the very end, while Direct3D is still there to say goodbye to.
pub fn finish() {
    if let Some(c) = CORE.with(|c| c.borrow_mut().take()) {
        c.gpu.rest();
    }
}
/// After a driver update or a crash of the graphics card: everything on it has to be made again.
pub fn renew_core() {
    CORE.with(|c| {
        let mut c = c.borrow_mut();
        if c.as_ref().is_some_and(|c| !c.gpu.alive()) {
            *c = None;
        }
    });
}
impl Core {
    fn new() -> Result<Core> {
        unsafe {
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let loader = dw.CreateInMemoryFontFileLoader()?;
            dw.RegisterFontFileLoader(&loader)?;
            let set = dw.CreateFontSetBuilder()?;
            for b in [
                &include_bytes!("../assets/fonts/Figtree-400.ttf")[..],
                include_bytes!("../assets/fonts/Figtree-500.ttf"),
                include_bytes!("../assets/fonts/Figtree-600.ttf"),
                include_bytes!("../assets/fonts/Figtree-700.ttf"),
                include_bytes!("../assets/fonts/Phosphor.ttf"),
                include_bytes!("../assets/fonts/Phosphor-Fill.ttf"),
            ] {
                let f = loader.CreateInMemoryFontFileReference(&dw, b.as_ptr() as _, b.len() as u32, None)?;
                set.AddFontFile(&f)?;
            }
            let fonts = dw.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?;
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 4.0, ..Default::default() },
                None,
            )?;
            Ok(Core { gpu: Gpu::new(&d2d)?, d2d, dw, fonts, formats: Default::default(), round: round.into(), _loader: loader })
        }
    }
    pub fn families(&self) -> Vec<String> {
        unsafe {
            (0..self.fonts.GetFontFamilyCount())
                .filter_map(|i| {
                    let n = self.fonts.GetFontFamily(i).ok()?.GetFamilyNames().ok()?;
                    let mut b = [0u16; 64];
                    n.GetString(0, &mut b).ok()?;
                    Some(String::from_utf16_lossy(&b).trim_end_matches('\0').to_string())
                })
                .collect()
        }
    }
    fn format(&self, f: Face, size: f32) -> IDWriteTextFormat {
        self.formats
            .borrow_mut()
            .entry((f, (size * 10.0) as u32))
            .or_insert_with(|| unsafe {
                let (n, wt) = match f {
                    Face::Text(w) => (FIGTREE, w),
                    Face::Icon => (w!("Phosphor"), 400),
                    Face::IconFill => (w!("Phosphor-Fill"), 400),
                };
                self.dw.CreateTextFormat(n, &self.fonts, DWRITE_FONT_WEIGHT(wt as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us")).expect("font")
            })
            .clone()
    }
    pub fn layout(&self, s: &str, size: f32, wt: u16, max: f32) -> IDWriteTextLayout {
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.dw.CreateTextLayout(&u, &self.format(Face::Text(wt), size), max.max(1.0), 100000.0).expect("text") }
    }
    pub fn size(&self, l: &IDWriteTextLayout) -> (f32, f32) {
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { l.GetMetrics(&mut m).ok() };
        (m.widthIncludingTrailingWhitespace, m.height)
    }
    pub fn width(&self, s: &str, size: f32, wt: u16) -> f32 {
        self.size(&self.layout(s, size, wt, 1e6)).0
    }
    pub fn window(&self, hwnd: HWND, w: u32, h: u32) -> Result<Gfx> {
        let (w, h) = (w.max(1), h.max(1));
        let g = Gfx::new(Some(self.gpu.swap(hwnd, w, h)?))?;
        g.size(w, h)?;
        Ok(g)
    }
    /// Draw into a picture instead of a window. `solid` for screens, which have no see-through parts.
    pub fn paint(&self, w: usize, h: usize, solid: bool, f: impl FnOnce(&Gfx)) -> Result<Img> {
        let g = Gfx::new(None)?;
        g.size(w as u32, h as u32)?;
        g.begin(1.0);
        g.clear(if solid { rgb(0) } else { Col(0.0, 0.0, 0.0, 0.0) });
        f(&g);
        g.end()?;
        g.pixels()
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Al {
    L,
    C,
}
/// One shape of glass. Shapes in the same body melt together.
#[derive(Clone, Copy)]
pub struct Drop {
    pub r: R,
    pub rad: f32,
    pub lift: f32,
}
impl Drop {
    pub fn new(r: R, rad: f32) -> Drop {
        Drop { r, rad: rad.min(r.w().min(r.h()) / 2.0), lift: 0.0 }
    }
    pub fn pill(r: R) -> Drop {
        Drop::new(r, 1e4)
    }
    pub fn orb(c: P, rad: f32) -> Drop {
        Drop::new(R::mid(c, rad * 2.0, rad * 2.0), rad)
    }
    pub fn lift(mut self, l: f32) -> Drop {
        self.lift = l;
        self
    }
}
/// One body of glass; the numbers are Stow's and Reel's.
#[derive(Clone)]
pub struct Glass {
    pub drops: Vec<Drop>,
    pub merge: f32,
    pub bevel: f32,
    pub thick: f32,
    pub blur: f32,
    pub calm: f32,
    pub alpha: f32,
    pub shadow: f32,
    pub tint: [f32; 4],
}
impl Glass {
    /// Clear: buttons, docks, lenses.
    pub fn clear(drops: Vec<Drop>) -> Glass {
        Glass { drops, merge: 18.0, bevel: 22.0, thick: 40.0, blur: 0.8, calm: 0.22, alpha: 1.0, shadow: 1.0, tint: [1.0, 1.0, 1.0, 0.04] }
    }
    /// Still liquid, but calm enough to read a list on.
    pub fn sheet(drops: Vec<Drop>) -> Glass {
        Glass { drops, merge: 26.0, bevel: 28.0, thick: 48.0, blur: 2.6, calm: 0.72, alpha: 1.0, shadow: 1.0, tint: [1.0, 1.0, 1.0, 0.08] }
    }
    pub fn alpha(mut self, a: f32) -> Glass {
        self.alpha = a;
        self
    }
    pub fn merge(mut self, k: f32) -> Glass {
        self.merge = k;
        self
    }
}
/// The light behind everything.
#[derive(Clone, Copy, PartialEq)]
pub struct Room {
    pub c0: [f32; 3],
    pub c1: [f32; 3],
    pub c2: [f32; 3],
    pub dark: f32,
}
impl Room {
    pub fn black(&self) -> bool {
        self.dark > 0.5 && self.c1.iter().sum::<f32>() < 0.04
    }
}
fn data(room: &Room, s: &Scene, res: [f32; 2], time: f32, show: f32) -> RoomData {
    RoomData { clip: [-1.0, -1.0, 1.0, 1.0], res, time, level: 0.0, c0: room.c0, dark: room.dark, c1: room.c1, show, c2: room.c2, kind: s.kind, glow: s.glow, react: s.react, glow2: s.glow2, round: 0.0, light: s.light, pad: 0.0, at: s.at, off: [0.0; 2], rings: s.rings }
}
struct Surface {
    front: Target,
    /// what is behind the glass
    copy: Option<Target>,
    ribbon: Option<(Target, RoomData)>,
}
pub struct Gfx {
    rt: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    tex: RefCell<HashMap<u64, ID2D1Bitmap>>,
    core: std::rc::Rc<Core>,
    swap: Option<IDXGISwapChain1>,
    on: RefCell<Option<Surface>>,
    /// real pixels in one of ours
    dpi: Cell<f32>,
    moved: Cell<(f32, f32, f32)>,
    clips: RefCell<Vec<R>>,
}
impl Gfx {
    fn new(swap: Option<IDXGISwapChain1>) -> Result<Gfx> {
        unsafe {
            let core = core();
            let rt = core.gpu.d2.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = rt.CreateSolidColorBrush(&Col(1.0, 1.0, 1.0, 1.0).d(), None)?;
            Ok(Gfx { rt, brush, tex: Default::default(), core, swap, on: RefCell::new(None), dpi: Cell::new(1.0), moved: Cell::new((1.0, 0.0, 0.0)), clips: Default::default() })
        }
    }
    /// Makes the surface `w` by `h` real pixels, if it is not already.
    pub fn size(&self, w: u32, h: u32) -> Result<()> {
        if self.on.borrow().as_ref().is_some_and(|s| (s.front.w, s.front.h) == (w, h)) {
            return Ok(());
        }
        let gpu = &self.core.gpu;
        unsafe { self.rt.SetTarget(None) };
        let had = self.on.borrow_mut().take().is_some();
        let front = match &self.swap {
            Some(s) => {
                if had {
                    unsafe { s.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))? };
                }
                gpu.front(s, w, h)?
            }
            None => gpu.target(w, h, false)?,
        };
        let bmp = gpu.bitmap(&self.rt, &front, self.swap.is_some())?;
        unsafe { self.rt.SetTarget(&bmp) };
        *self.on.borrow_mut() = Some(Surface { front, copy: None, ribbon: None });
        Ok(())
    }
    pub fn begin(&self, dpi: f32) {
        self.dpi.set(dpi);
        self.clips.borrow_mut().clear();
        unsafe {
            self.rt.SetDpi(96.0 * dpi, 96.0 * dpi);
            self.rt.BeginDraw();
        }
        self.plain();
    }
    /// Fails when the graphics card went away.
    pub fn end(&self) -> Result<()> {
        unsafe {
            self.rt.EndDraw(None, None)?;
            if let Some(s) = &self.swap {
                s.Present(1, DXGI_PRESENT(0)).ok()?;
            }
        }
        Ok(())
    }
    /// Call after dropping one that had a window.
    pub fn rest() {
        CORE.with(|c| {
            if let Some(c) = &*c.borrow() {
                c.gpu.rest();
            }
        });
    }
    /// True while this still belongs to the graphics card in use.
    pub fn fresh(&self) -> bool {
        std::rc::Rc::ptr_eq(&self.core, &core())
    }
    fn pixels(&self) -> Result<Img> {
        let s = self.on.borrow();
        let t = &s.as_ref().ok_or(E_FAIL)?.front;
        let (w, h, mut px) = self.core.gpu.read(t, 0, R { l: 0.0, t: 0.0, r: t.w as f32, b: t.h as f32 })?;
        for c in px.chunks_exact_mut(4) {
            let a = c[3] as u32;
            if a != 0 && a != 255 {
                for v in &mut c[..3] {
                    *v = (*v as u32 * 255 / a).min(255) as u8;
                }
            }
        }
        Ok(Img { w, h, px })
    }
    fn px(&self, a: R) -> R {
        let ((k, x, y), d) = (self.moved.get(), self.dpi.get());
        a.scale(k).shift(x, y).scale(d)
    }
    /// Fills everything with the room and its ribbon.
    pub fn room(&self, room: &Room, scene: &Scene, time: f32, show: f32) {
        let mut on = self.on.borrow_mut();
        let Some(s) = on.as_mut() else { return };
        let (w, h) = (s.front.w, s.front.h);
        let d = data(room, scene, [w as f32, h as f32], time, show);
        let gpu = &self.core.gpu;
        if s.ribbon.is_none() {
            let Ok(t) = gpu.target(w, h, false) else { return };
            s.ribbon = Some((t, RoomData { pad: 1.0, ..d }));
        }
        let Some((t, was)) = &mut s.ribbon else { return };
        if *was != d {
            gpu.room(t, &d);
            *was = d;
        }
        let _ = unsafe { self.rt.Flush(None, None) };
        gpu.copy(t, &s.front);
    }
    /// The same room in a small rounded window, for choosing one.
    pub fn tile(&self, a: R, rad: f32, room: &Room, scene: &Scene, time: f32) {
        let on = self.on.borrow();
        let Some(s) = on.as_ref() else { return };
        let (w, h) = (s.front.w as f32, s.front.h as f32);
        let q = self.px(a);
        let mut see = q.clip(R { l: 0.0, t: 0.0, r: w, b: h });
        for c in self.clips.borrow().iter() {
            see = see.clip(*c);
        }
        if see.w() < 1.0 || see.h() < 1.0 || unsafe { self.rt.Flush(None, None) }.is_err() {
            return;
        }
        let d = RoomData { clip: [q.l / w * 2.0 - 1.0, 1.0 - q.b / h * 2.0, q.r / w * 2.0 - 1.0, 1.0 - q.t / h * 2.0], off: [q.l, q.t], round: rad * q.w() / a.w().max(1.0), ..data(room, scene, [q.w(), q.h()], time, 1.0) };
        self.core.gpu.tile(&s.front, &d, see);
    }
    /// Paints glass over everything drawn so far. `wet` 0..1, `ink` 1 for dark writing on it.
    /// Returns how bright it is behind, if asked.
    pub fn glass(&self, g: &Glass, wet: f32, ink: f32, time: f32, mouse: P, ask: bool) -> Option<f32> {
        let mut drops: Vec<Drop> = g.drops.iter().filter(|d| d.r.w() > 1.0 && d.r.h() > 1.0).copied().collect();
        drops.truncate(MAX_DROPS);
        if drops.is_empty() || g.alpha < 0.004 {
            return None;
        }
        let s = self.moved.get().0 * self.dpi.get();
        let mut on = self.on.borrow_mut();
        let on = on.as_mut()?;
        let gpu = &self.core.gpu;
        let (w, h) = (on.front.w as f32, on.front.h as f32);
        let mut scissor = R { l: 0.0, t: 0.0, r: w, b: h };
        for c in self.clips.borrow().iter() {
            scissor = scissor.clip(*c);
        }
        let b = drops.iter().map(|d| self.px(d.r)).reduce(|a, b| R { l: a.l.min(b.l), t: a.t.min(b.t), r: a.r.max(b.r), b: a.b.max(b.b) })?;
        let q = b.grow(90.0 * s);
        let seen = q.clip(scissor);
        if seen.w() < 1.0 || seen.h() < 1.0 {
            return None;
        }
        if on.copy.is_none() {
            on.copy = gpu.target(on.front.w, on.front.h, true).ok();
        }
        let copy = on.copy.as_ref()?;
        unsafe { self.rt.Flush(None, None).ok()? };
        gpu.behind(&on.front, copy);
        let bright = ask
            .then(|| {
                let (_, _, px) = gpu.read(copy, 5, b.clip(scissor).scale(1.0 / 32.0)).ok()?;
                let n = px.len().max(4) as f32 / 4.0;
                Some(px.chunks_exact(4).map(|c| 0.114 * c[0] as f32 + 0.587 * c[1] as f32 + 0.299 * c[2] as f32).sum::<f32>() / 255.0 / n)
            })
            .flatten();
        let m = self.px(R { l: mouse.x, t: mouse.y, r: mouse.x, b: mouse.y });
        let mut d = GlassData {
            clip: [q.l / w * 2.0 - 1.0, 1.0 - q.b / h * 2.0, q.r / w * 2.0 - 1.0, 1.0 - q.t / h * 2.0],
            res: [w, h],
            n: drops.len() as f32,
            k: (g.merge * s).max(0.01),
            bevel: g.bevel * s,
            thick: g.thick * s,
            blur: if g.blur > 0.0 { (g.blur + s.log2()).max(0.0) } else { 0.0 },
            calm: g.calm,
            alpha: g.alpha,
            time,
            ppp: s,
            ink,
            shadow: g.shadow,
            wet,
            mouse: [m.l, m.t],
            tint: g.tint,
            s: [[0.0; 4]; MAX_DROPS],
            p: [[0.0; 4]; MAX_DROPS],
        };
        for (i, x) in drops.iter().enumerate() {
            let a = self.px(x.r);
            d.s[i] = [a.c().x, a.c().y, a.w() / 2.0, a.h() / 2.0];
            d.p[i] = [x.rad * s, x.lift, 0.0, 0.0];
        }
        gpu.glass(&on.front, copy, &d, scissor);
        bright
    }
    /// The plainer face of the same thing; some calls differ between the two.
    fn old(&self) -> &ID2D1RenderTarget {
        &self.rt
    }
    fn b(&self, c: Col) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&c.d()) };
        &self.brush
    }
    pub fn clear(&self, c: Col) {
        unsafe { self.rt.Clear(Some(&c.d())) }
    }
    pub fn at(&self, k: f32, dx: f32, dy: f32) {
        self.moved.set((k, dx, dy));
        unsafe { self.rt.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: dx, M32: dy }) }
    }
    pub fn turn(&self, c: P, deg: f32) {
        let (s, k) = deg.to_radians().sin_cos();
        unsafe { self.rt.SetTransform(&Matrix3x2 { M11: k, M12: s, M21: -s, M22: k, M31: c.x - k * c.x + s * c.y, M32: c.y - s * c.x - k * c.y }) }
    }
    pub fn plain(&self) {
        self.at(1.0, 0.0, 0.0)
    }
    pub fn clip(&self, a: R, f: impl FnOnce()) {
        self.clips.borrow_mut().push(self.px(a));
        unsafe {
            self.rt.PushAxisAlignedClip(&a.d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            f();
            self.rt.PopAxisAlignedClip();
        }
        self.clips.borrow_mut().pop();
    }
    pub fn rect(&self, a: R, c: Col) {
        unsafe { self.rt.FillRectangle(&a.d(), self.b(c)) }
    }
    pub fn round(&self, a: R, rad: f32, c: Col) {
        let rad = rad.min(a.w() / 2.0).min(a.h() / 2.0);
        unsafe { self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d(), radiusX: rad, radiusY: rad }, self.b(c)) }
    }
    pub fn ring(&self, a: R, rad: f32, wd: f32, c: Col) {
        let rad = rad.min(a.w() / 2.0).min(a.h() / 2.0);
        unsafe { self.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d(), radiusX: rad, radiusY: rad }, self.b(c), wd, None) }
    }
    pub fn dot(&self, c: P, rad: f32, k: Col) {
        unsafe { self.rt.FillEllipse(&D2D1_ELLIPSE { point: c.v(), radiusX: rad, radiusY: rad }, self.b(k)) }
    }
    pub fn circle(&self, c: P, rad: f32, wd: f32, k: Col) {
        unsafe { self.rt.DrawEllipse(&D2D1_ELLIPSE { point: c.v(), radiusX: rad, radiusY: rad }, self.b(k), wd, None) }
    }
    pub fn line(&self, a: P, b: P, wd: f32, c: Col) {
        unsafe { self.rt.DrawLine(a.v(), b.v(), self.b(c), wd, &self.core.round) }
    }
    fn path(&self, pts: &[P], closed: bool) -> Option<ID2D1PathGeometry1> {
        if pts.len() < 2 {
            return None;
        }
        unsafe {
            let g = self.core.d2d.CreatePathGeometry().ok()?;
            let s = g.Open().ok()?;
            s.BeginFigure(pts[0].v(), if closed { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            if closed {
                s.AddLines(&pts[1..].iter().map(|q| q.v()).collect::<Vec<_>>());
            } else {
                // through the middles, so freehand lines come out smooth
                for i in 1..pts.len() - 1 {
                    let m = p((pts[i].x + pts[i + 1].x) / 2.0, (pts[i].y + pts[i + 1].y) / 2.0);
                    s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pts[i].v(), point2: m.v() });
                }
                s.AddLine(pts[pts.len() - 1].v());
            }
            s.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            s.Close().ok()?;
            Some(g)
        }
    }
    pub fn stroke(&self, pts: &[P], wd: f32, c: Col) {
        match self.path(pts, false) {
            Some(g) => unsafe { self.rt.DrawGeometry(&g, self.b(c), wd, &self.core.round) },
            None if pts.len() == 1 => self.dot(pts[0], wd / 2.0, c),
            _ => {}
        }
    }
    pub fn poly(&self, pts: &[P], c: Col) {
        if let Some(g) = self.path(pts, true) {
            unsafe { self.rt.FillGeometry(&g, self.b(c), None) }
        }
    }
    pub fn shadow(&self, a: R, rad: f32, size: f32, strength: f32) {
        // thin at the outside and denser towards the shape, so no edge shows
        let n = 14;
        for i in 0..n {
            let d = size * (1.0 - i as f32 / n as f32);
            self.round(a.grow(d).shift(0.0, size * 0.25), rad + d, Col(0.0, 0.0, 0.0, strength * (i + 1) as f32 / (n * (n + 1) / 2) as f32));
        }
    }
    /// One line of text; anything past `max` becomes an ellipsis. `y` is the middle of the line.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, s: &str, at: P, al: Al, size: f32, wt: u16, c: Col, max: f32) -> f32 {
        let l = self.core.layout(s, size, wt, 1e6);
        let (mut w, h) = self.core.size(&l);
        if w > max {
            unsafe {
                l.SetMaxWidth(max.max(1.0)).ok();
                l.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok();
                if let Ok(e) = self.core.dw.CreateEllipsisTrimmingSign(&self.core.format(Face::Text(wt), size)) {
                    l.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &e).ok();
                }
            }
            w = max;
        }
        let x = match al {
            Al::L => at.x,
            Al::C => at.x - w / 2.0,
        };
        self.lay(&l, p(x, at.y - h / 2.0), c);
        w
    }
    pub fn lay(&self, l: &IDWriteTextLayout, at: P, c: Col) {
        unsafe { self.rt.DrawTextLayout(at.v(), l, self.b(c), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) }
    }
    /// Wrapped text from the top left; returns its height.
    pub fn para(&self, s: &str, at: P, size: f32, wt: u16, c: Col, max: f32) -> f32 {
        let l = self.core.layout(s, size, wt, max);
        self.lay(&l, at, c);
        self.core.size(&l).1
    }
    pub fn icon(&self, s: &str, c: P, size: f32, k: Col, fill: bool) {
        let u: Vec<u16> = s.encode_utf16().collect();
        let f = self.core.format(if fill { Face::IconFill } else { Face::Icon }, size);
        unsafe {
            if let Ok(l) = self.core.dw.CreateTextLayout(&u, &f, 1000.0, 1000.0) {
                let (w, h) = self.core.size(&l);
                // without snapping to pixels: an icon that swells must not tremble
                self.rt.DrawTextLayout(p(c.x - w / 2.0, c.y - h / 2.0).v(), &l, self.b(k), D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);
            }
        }
    }
    pub fn forget(&self, key: u64) {
        self.tex.borrow_mut().remove(&key);
    }
    /// Pictures are kept on the graphics card under `key` until forgotten.
    pub fn tex(&self, key: u64, img: &Img) -> Option<ID2D1Bitmap> {
        if let Some(b) = self.tex.borrow().get(&key) {
            return Some(b.clone());
        }
        let mut pre;
        let mut px = &img.px;
        if img.px.chunks_exact(4).any(|c| c[3] != 255) {
            pre = img.px.clone();
            for c in pre.chunks_exact_mut(4) {
                for i in 0..3 {
                    c[i] = (c[i] as u32 * c[3] as u32 / 255) as u8;
                }
            }
            px = &pre;
        }
        let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
        let b = unsafe { self.old().CreateBitmap(D2D_SIZE_U { width: img.w as u32, height: img.h as u32 }, Some(px.as_ptr() as _), img.w as u32 * 4, &props).ok()? };
        self.tex.borrow_mut().insert(key, b.clone());
        Some(b)
    }
    pub fn image(&self, key: u64, img: &Img, to: R, from: Option<R>, sharp: bool) {
        let Some(b) = self.tex(key, img) else { return };
        let (d, s) = (to.d(), from.map(|f| f.d()));
        let s = s.as_ref().map(|s| s as *const _);
        let how = if sharp { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
        unsafe { self.rt.DrawBitmap(&b, Some(&d), 1.0, how, s, None) }
    }
    /// Fills a rounded frame with the picture, cropping what does not fit.
    pub fn cover(&self, key: u64, img: &Img, to: R, rad: f32, alpha: f32) {
        self.cover_from(key, img, to, rad, alpha, 0.5)
    }
    /// `side` is which part of a wide picture stays: 0 its left, 0.5 its middle.
    pub fn cover_from(&self, key: u64, img: &Img, to: R, rad: f32, alpha: f32, side: f32) {
        let Some(b) = self.tex(key, img) else { return };
        let k = (to.w() / img.w as f32).max(to.h() / img.h as f32);
        let x = to.l + (to.w() - img.w as f32 * k) * side;
        // tall pictures show their top
        let y = to.t + ((to.h() - img.h as f32 * k) / 2.0).max(-(img.h as f32) * k * 0.06);
        let bp = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
        let pr = D2D1_BRUSH_PROPERTIES { opacity: alpha, transform: Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x, M32: y } };
        unsafe {
            if let Ok(br) = self.old().CreateBitmapBrush(&b, Some(&bp), Some(&pr)) {
                self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: to.d(), radiusX: rad, radiusY: rad }, &br);
            }
        }
    }
}
