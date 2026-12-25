//! GPU side: the glass shader, the ribbon backdrop and the video surface.
use crate::look::Scene;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Vec2, pos2};
use eframe::{egui_glow, glow};
use glow::HasContext as _;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type P = <glow::Context as glow::HasContext>::Program;
type T = <glow::Context as glow::HasContext>::Texture;
type F = <glow::Context as glow::HasContext>::Framebuffer;

pub const MAX_SHAPES: usize = 24;

struct Target {
    tex: T,
    fbo: F,
    w: i32,
    h: i32,
}
pub struct Gpu {
    glass: P,
    ribbon: P,
    video: P,
    pip: P,
    blit: P,
    vao: <glow::Context as glow::HasContext>::VertexArray,
    copy: Option<Target>,
    vid: Option<Target>,
    rib: Option<Target>,
    rib_at: std::time::Instant,
    rib_was: Option<(Room, Scene, f64, f32, f32)>,
    /// average brightness behind each piece of glass, so icons can choose dark or light ink
    lum: HashMap<egui::Id, (f32, f64)>,
    pbo: <glow::Context as glow::HasContext>::Buffer,
    asked: Option<Asked>,
    /// pieces of glass drawn so far
    frame: u64,
}
struct Asked {
    id: egui::Id,
    frame: u64,
    w: i32,
    h: i32,
}

unsafe fn program(gl: &glow::Context, frag: &str) -> P {
    unsafe {
        let p = gl.create_program().unwrap();
        for (k, s) in [(glow::VERTEX_SHADER, include_str!("shaders/quad.vert")), (glow::FRAGMENT_SHADER, frag)] {
            let sh = gl.create_shader(k).unwrap();
            gl.shader_source(sh, s);
            gl.compile_shader(sh);
            assert!(gl.get_shader_compile_status(sh), "shader: {}", gl.get_shader_info_log(sh));
            gl.attach_shader(p, sh);
        }
        gl.link_program(p);
        assert!(gl.get_program_link_status(p), "link: {}", gl.get_program_info_log(p));
        p
    }
}
unsafe fn target(gl: &glow::Context, slot: &mut Option<Target>, w: i32, h: i32) {
    if slot.as_ref().is_some_and(|t| t.w == w && t.h == h) {
        return;
    }
    unsafe {
        if let Some(t) = slot.take() {
            gl.delete_texture(t.tex);
            gl.delete_framebuffer(t.fbo);
        }
        let tex = gl.create_texture().unwrap();
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
        for (k, v) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
        }
        let fbo = gl.create_framebuffer().unwrap();
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
        gl.disable(glow::SCISSOR_TEST);
        gl.clear_color(0.0, 0.0, 0.0, 1.0);
        gl.clear(glow::COLOR_BUFFER_BIT);
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        *slot = Some(Target { tex, fbo, w, h });
    }
}

struct U<'a>(&'a glow::Context, P);
impl U<'_> {
    fn f(&self, n: &str, v: f32) {
        unsafe { self.0.uniform_1_f32(self.0.get_uniform_location(self.1, n).as_ref(), v) }
    }
    fn i(&self, n: &str, v: i32) {
        unsafe { self.0.uniform_1_i32(self.0.get_uniform_location(self.1, n).as_ref(), v) }
    }
    fn v2(&self, n: &str, a: f32, b: f32) {
        unsafe { self.0.uniform_2_f32(self.0.get_uniform_location(self.1, n).as_ref(), a, b) }
    }
    fn v3(&self, n: &str, v: [f32; 3]) {
        unsafe { self.0.uniform_3_f32(self.0.get_uniform_location(self.1, n).as_ref(), v[0], v[1], v[2]) }
    }
    fn v4(&self, n: &str, v: [f32; 4]) {
        unsafe { self.0.uniform_4_f32(self.0.get_uniform_location(self.1, n).as_ref(), v[0], v[1], v[2], v[3]) }
    }
    fn v4s(&self, n: &str, v: &[f32]) {
        unsafe { self.0.uniform_4_f32_slice(self.0.get_uniform_location(self.1, n).as_ref(), v) }
    }
}

impl Gpu {
    /// `a` is where it goes, in pixels from the bottom left; `round` its corners.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_room(&self, gl: &glow::Context, room: Room, s: Scene, time: f64, level: f32, show: f32, a: [f32; 4], round: f32, clip: [f32; 4]) {
        unsafe {
            self.begin(gl, self.ribbon);
            let u = U(gl, self.ribbon);
            u.v4("u_clip", clip);
            u.v2("u_off", a[0], a[1]);
            u.v2("u_res", a[2], a[3]);
            u.f("u_round", round);
            u.f("u_time", (time % 100000.0) as f32);
            u.f("u_level", level);
            u.f("u_show", show);
            u.f("u_dark", room.dark);
            u.v3("u_c0", room.c0);
            u.v3("u_c1", room.c1);
            u.v3("u_c2", room.c2);
            u.i("u_kind", s.kind);
            u.v2("u_at", s.at[0], s.at[1]);
            u.f("u_react", s.react);
            u.v4s("u_rip", s.rings.as_flattened());
            u.v3("u_glow", s.glow);
            u.v3("u_glow2", s.glow2);
            u.v3("u_light", s.light);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }
    unsafe fn begin(&self, gl: &glow::Context, p: P) {
        unsafe {
            gl.use_program(Some(p));
            gl.bind_vertex_array(Some(self.vao));
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::FRAMEBUFFER_SRGB);
        }
    }
}

/// 0 light, 1 dark, 2 black
static ROOM_KIND: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
#[derive(Clone, Copy, PartialEq)]
pub struct Room {
    pub c0: [f32; 3],
    pub c1: [f32; 3],
    pub c2: [f32; 3],
    pub dark: f32,
}
impl Room {
    fn kind(&self) -> u8 {
        if self.dark < 0.5 { 0 } else if self.c1.iter().sum::<f32>() < 0.04 { 2 } else { 1 }
    }
}

#[derive(Clone)]
pub struct Fx {
    pub gpu: Arc<Mutex<Gpu>>,
}
impl Fx {
    pub fn new(gl: &glow::Context) -> Self {
        unsafe {
            let gpu = Gpu {
                glass: program(gl, include_str!("shaders/glass.frag")),
                ribbon: program(gl, &include_str!("shaders/ribbon.frag").replace("//#backs", include_str!("shaders/backs.inc"))),
                video: program(gl, include_str!("shaders/video.frag")),
                pip: program(gl, include_str!("shaders/pip.frag")),
                blit: program(gl, include_str!("shaders/blit.frag")),
                vao: gl.create_vertex_array().unwrap(),
                copy: None,
                vid: None,
                rib: None,
                rib_at: std::time::Instant::now(),
                rib_was: None,
                lum: HashMap::new(),
                pbo: gl.create_buffer().unwrap(),
                asked: None,
                frame: 0,
            };
            Fx { gpu: Arc::new(Mutex::new(gpu)) }
        }
    }
    /// Framebuffer the video engine should draw into (created on demand).
    pub fn video_target(&self, gl: &glow::Context, w: i32, h: i32) -> u32 {
        let mut g = self.gpu.lock().unwrap();
        unsafe { target(gl, &mut g.vid, w, h) };
        g.vid.as_ref().unwrap().fbo.0.get()
    }
    pub fn video_done(&self, gl: &glow::Context) {
        let g = self.gpu.lock().unwrap();
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, g.vid.as_ref().map(|v| v.tex));
            gl.generate_mipmap(glow::TEXTURE_2D);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }
    pub fn paint_video(&self, painter: &Painter, screen: Rect, pic: Rect, ambient: f32, alpha: f32) {
        let gpu = self.gpu.clone();
        self.callback(painter, screen, move |info, p| unsafe {
            let gl = p.gl();
            let g = gpu.lock().unwrap();
            let Some(v) = &g.vid else { return };
            g.begin(gl, g.video);
            let u = U(gl, g.video);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(v.tex));
            u.i("u_tex", 0);
            u.v4("u_clip", [-1.0, -1.0, 1.0, 1.0]);
            u.v2("u_res", info.screen_size_px[0] as f32, info.screen_size_px[1] as f32);
            let s = info.pixels_per_point;
            u.v4("u_rect", [pic.min.x * s, pic.min.y * s, pic.max.x * s, pic.max.y * s]);
            u.f("u_ambient", ambient);
            u.f("u_alpha", alpha);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        });
    }
    pub fn paint_pip(&self, painter: &Painter, screen: Rect, r: Rect, radius: f32, ratio: f32) {
        let gpu = self.gpu.clone();
        self.callback(painter, screen, move |info, p| unsafe {
            let gl = p.gl();
            let g = gpu.lock().unwrap();
            let Some(v) = &g.vid else { return };
            g.begin(gl, g.pip);
            let u = U(gl, g.pip);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(v.tex));
            let (s, w, h) = (info.pixels_per_point, info.screen_size_px[0] as f32, info.screen_size_px[1] as f32);
            u.i("u_tex", 0);
            let q = r.expand(1.0);
            u.v4("u_clip", [q.min.x * s / w * 2.0 - 1.0, 1.0 - q.max.y * s / h * 2.0, q.max.x * s / w * 2.0 - 1.0, 1.0 - q.min.y * s / h * 2.0]);
            u.v2("u_res", w, h);
            u.v4("u_rect", [r.min.x * s, r.min.y * s, r.max.x * s, r.max.y * s]);
            u.f("u_radius", radius * s);
            u.f("u_ratio", ratio);
            u.f("u_alpha", 1.0);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        });
    }
    pub fn paint_room(&self, painter: &Painter, screen: Rect, room: Room, scene: Scene, time: f64, level: f32, show: f32) {
        ROOM_KIND.store(room.kind(), std::sync::atomic::Ordering::Relaxed);
        let gpu = self.gpu.clone();
        self.callback(painter, screen, move |info, p| unsafe {
            let gl = p.gl();
            let mut g = gpu.lock().unwrap();
            let [w, h] = info.screen_size_px;
            let (rw, rh) = (w as i32, h as i32);
            let stale = g.rib.as_ref().is_none_or(|r| r.w != rw || r.h != rh);
            // sixty times a second is plenty for something this slow, whatever the screen can do; and nothing at all
            // while nothing about it changed
            let now = (room, scene, time, level, show);
            if stale || g.rib_was != Some(now) && g.rib_at.elapsed().as_micros() > 15_000 {
                g.rib_at = std::time::Instant::now();
                g.rib_was = Some(now);
                target(gl, &mut g.rib, rw, rh);
                let r = g.rib.as_ref().unwrap();
                gl.disable(glow::SCISSOR_TEST);
                gl.disable(glow::BLEND);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(r.fbo));
                gl.viewport(0, 0, rw, rh);
                g.draw_room(gl, room, scene, time, level, show, [0.0, 0.0, rw as f32, rh as f32], 0.0, [-1.0, -1.0, 1.0, 1.0]);
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                gl.viewport(0, 0, w as i32, h as i32);
                gl.enable(glow::BLEND);
                gl.enable(glow::SCISSOR_TEST);
            }
            let r = g.rib.as_ref().unwrap();
            g.begin(gl, g.blit);
            let u = U(gl, g.blit);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(r.tex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            u.i("u_tex", 0);
            u.v4("u_clip", [-1.0, -1.0, 1.0, 1.0]);
            u.v2("u_res", w as f32, h as f32);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        });
    }
    /// The same room in a small rounded window, for choosing one.
    pub fn paint_tile(&self, painter: &Painter, r: Rect, radius: f32, room: Room, scene: Scene, time: f64) {
        let gpu = self.gpu.clone();
        self.callback(painter, r, move |info, p| unsafe {
            let gl = p.gl();
            let g = gpu.lock().unwrap();
            let s = info.pixels_per_point;
            let [w, h] = info.screen_size_px;
            let (w, h) = (w as f32, h as f32);
            gl.viewport(0, 0, w as i32, h as i32);
            let a = [r.min.x * s, h - r.max.y * s, r.width() * s, r.height() * s];
            g.draw_room(gl, room, scene, time, 0.0, 1.0, a, radius * s, [a[0] / w * 2.0 - 1.0, a[1] / h * 2.0 - 1.0, (a[0] + a[2]) / w * 2.0 - 1.0, (a[1] + a[3]) / h * 2.0 - 1.0]);
        });
    }
    fn callback(&self, painter: &Painter, rect: Rect, f: impl Fn(egui::PaintCallbackInfo, &egui_glow::Painter) + Send + Sync + 'static) {
        painter.add(egui::PaintCallback { rect, callback: Arc::new(egui_glow::CallbackFn::new(f)) });
    }
}

#[derive(Clone, Copy)]
pub struct Drop {
    pub rect: Rect,
    pub radius: f32,
    pub lift: f32,
    pub tint: f32,
}
impl Drop {
    pub fn new(rect: Rect, radius: f32) -> Self {
        Drop { rect, radius: radius.min(rect.width().min(rect.height()) / 2.0), lift: 0.0, tint: 0.0 }
    }
    pub fn pill(rect: Rect) -> Self {
        Self::new(rect, 1e4)
    }
    pub fn orb(c: Pos2, r: f32) -> Self {
        Self::new(Rect::from_center_size(c, Vec2::splat(r * 2.0)), r)
    }
    pub fn lift(mut self, l: f32) -> Self {
        self.lift = l;
        self
    }
}

/// How liquid the glass is everywhere, 0 to 1, as chosen in settings.
static LIQUID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1000);
pub fn set_liquid(v: f32) {
    LIQUID.store((v.clamp(0.0, 1.0) * 1000.0) as u32, std::sync::atomic::Ordering::Relaxed);
}
pub fn liquid() -> f32 {
    LIQUID.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0
}

/// One body of glass. Shapes in the same body melt together.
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
    pub fn clear(drops: Vec<Drop>) -> Self {
        Glass { drops, merge: 18.0, bevel: 22.0, thick: 40.0, blur: 0.8, calm: 0.22, alpha: 1.0, shadow: 1.0, tint: [1.0, 1.0, 1.0, 0.04] }
    }
    /// Still liquid, but calm enough to read a list on.
    pub fn sheet(drops: Vec<Drop>) -> Self {
        Glass { drops, merge: 26.0, bevel: 28.0, thick: 48.0, blur: 2.6, calm: 0.72, alpha: 1.0, shadow: 1.0, tint: [1.0, 1.0, 1.0, 0.08] }
    }
    pub fn alpha(mut self, a: f32) -> Self {
        self.alpha = a;
        self
    }
    pub fn merge(mut self, k: f32) -> Self {
        self.merge = k;
        self
    }
    /// Paints the glass over everything drawn so far; returns the ink to write on it with.
    pub fn paint(self, painter: &Painter, fx: &Fx, key: &str) -> Ink {
        let ctx = painter.ctx().clone();
        let id = egui::Id::unique(("glass", key));
        let mut drops = self.drops.clone();
        drops.retain(|d| d.rect.width() > 1.0 && d.rect.height() > 1.0);
        drops.truncate(MAX_SHAPES);
        let seen = fx.gpu.lock().unwrap().lum.get(&id).map(|l| l.0);
        // hysteresis, so ink does not flicker on mid greys
        let was: Option<bool> = ctx.data(|d| d.get_temp(id));
        let dark_ink = match seen {
            Some(l) if l > 0.54 => true,
            Some(l) if l < 0.40 => false,
            Some(l) => was.unwrap_or(l > 0.46),
            None => was.unwrap_or(false),
        };
        if seen.is_some() {
            ctx.data_mut(|d| d.insert_temp(id, dark_ink));
        }
        let ink = ctx.animate_value_with_time(id.with("ink"), if dark_ink { 1.0 } else { 0.0 }, 0.22);
        if drops.is_empty() || self.alpha < 0.004 {
            return Ink(ink, self.alpha);
        }
        let screen = ctx.content_rect();
        let mouse = ctx.pointer_latest_pos().unwrap_or(pos2(-999.0, -999.0));
        let time = ctx.time();
        let gpu = fx.gpu.clone();
        let mut me = self;
        let wet = liquid();
        let q = 1.0 - wet;
        // a dark room keeps its glass dark: the calmer the glass, the more of its white sheen would show as grey
        let kind = ROOM_KIND.load(std::sync::atomic::Ordering::Relaxed);
        if !dark_ink && me.tint[3] < 0.09 {
            me.tint[3] *= match kind {
                0 => 1.0,
                1 => 1.0 - 0.7 * q,
                _ => 0.15,
            };
        }
        if q > 0.0 && me.blur > 0.0 {
            // calmer glass: softer behind, thinner, and leaning towards a plain sheet
            me.calm += (0.98 - me.calm) * q;
            me.blur += 2.8 * q;
            me.bevel *= 1.0 - 0.5 * q;
            me.thick *= 1.0 - 0.8 * q;
            let c = if dark_ink { 1.0 } else if kind == 2 { 0.008 } else { 0.05 };
            let a = me.tint[3] + 0.34 * q;
            let old = me.tint[3] / a.max(0.001);
            me.tint = [me.tint[0] * old + c * (1.0 - old), me.tint[1] * old + c * (1.0 - old), me.tint[2] * old + c * (1.0 - old), a];
        } else if q > 0.0 {
            me.thick *= wet;
        }
        let alpha = me.alpha;
        let mut b = drops[0].rect;
        drops.iter().for_each(|d| b = b.union(d.rect));
        fx.callback(painter, screen, move |info, p| unsafe {
            let gl = p.gl();
            let mut g = gpu.lock().unwrap();
            let s = info.pixels_per_point;
            let [w, h] = info.screen_size_px;
            let (w, h) = (w as i32, h as i32);
            target(gl, &mut g.copy, w, h);
            gl.enable(glow::SCISSOR_TEST);
            let tex = g.copy.as_ref().unwrap().tex;
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            // All of it, every time. The soft levels reach far beyond the glass; copying only the part around it left
            // scraps of other panels there, and every panel changed brightness when one of them came or went.
            gl.disable(glow::SCISSOR_TEST);
            gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, 0, 0, w, h);
            gl.enable(glow::SCISSOR_TEST);
            gl.generate_mipmap(glow::TEXTURE_2D);

            // Brightness behind the glass, a few times a second, from a tiny mip level. The card is asked now and read
            // a few frames later, so nothing ever waits for it.
            let lvl = 5;
            let (lw, lh) = ((w >> lvl).max(1), (h >> lvl).max(1));
            g.frame += 1;
            let nr = g.frame;
            if let Some(a) = g.asked.take_if(|a| a.id == id && nr > a.frame + 24 || a.w != lw || a.h != lh) {
                if a.w == lw && a.h == lh {
                    let mut buf = vec![0u8; (lw * lh * 4) as usize];
                    gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(g.pbo));
                    gl.get_buffer_sub_data(glow::PIXEL_PACK_BUFFER, 0, &mut buf);
                    gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
                    let (mut sum, mut n) = (0.0f32, 0.0f32);
                    let k = s / (1 << lvl) as f32;
                    for x in ((b.min.x * k) as i32).clamp(0, lw - 1)..=((b.max.x * k) as i32).clamp(0, lw - 1) {
                        for y in ((b.min.y * k) as i32).clamp(0, lh - 1)..=((b.max.y * k) as i32).clamp(0, lh - 1) {
                            let i = (((lh - 1 - y) * lw + x) * 4) as usize;
                            sum += 0.299 * buf[i] as f32 + 0.587 * buf[i + 1] as f32 + 0.114 * buf[i + 2] as f32;
                            n += 255.0;
                        }
                    }
                    let l = sum / n.max(1.0);
                    let l = l * (1.0 - me.tint[3]) + me.tint[0] * me.tint[3];
                    // in small steps: a light drifting past must not turn the writing dark and back
                    let l = g.lum.get(&id).map_or(l, |w| w.0 + (l - w.0) * if (w.0 - l).abs() > 0.3 { 1.0 } else { 0.35 });
                    let was = g.lum.insert(id, (l, time));
                    if was.is_none_or(|w| (w.0 - l).abs() > 0.05) {
                        ctx.request_repaint();
                    }
                }
            }
            // a question whose glass has gone would block the others
            if g.asked.as_ref().is_some_and(|a| g.frame > a.frame + 400) {
                g.asked = None;
            }
            let age = g.lum.get(&id).map_or(f64::MAX, |l| (time - l.1).abs());
            if g.asked.is_none() && age > 0.12 {
                gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(g.pbo));
                gl.buffer_data_size(glow::PIXEL_PACK_BUFFER, lw * lh * 4, glow::STREAM_READ);
                gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
                gl.get_tex_image(glow::TEXTURE_2D, lvl, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::BufferOffset(0));
                gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
                g.asked = Some(Asked { id, frame: g.frame, w: lw, h: lh });
                if age == f64::MAX {
                    ctx.request_repaint();
                }
            }

            g.begin(gl, g.glass);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            let u = U(gl, g.glass);
            let q = b.expand(90.0);
            let nx = |x: f32| x * s / w as f32 * 2.0 - 1.0;
            let ny = |y: f32| 1.0 - y * s / h as f32 * 2.0;
            u.v4("u_clip", [nx(q.min.x), ny(q.max.y), nx(q.max.x), ny(q.min.y)]);
            u.i("u_bg", 0);
            u.v2("u_res", w as f32, h as f32);
            u.i("u_n", drops.len() as i32);
            let sv: Vec<f32> = drops.iter().flat_map(|d| [d.rect.center().x * s, d.rect.center().y * s, d.rect.width() * s / 2.0, d.rect.height() * s / 2.0]).collect();
            let pv: Vec<f32> = drops.iter().flat_map(|d| [d.radius * s, d.lift, d.tint, 0.0]).collect();
            u.v4s("u_s", &sv);
            u.v4s("u_p", &pv);
            u.f("u_k", (me.merge * s).max(0.01));
            u.f("u_bevel", me.bevel * s);
            u.f("u_thick", me.thick * s);
            u.f("u_blur", if me.blur > 0.0 { (me.blur + s.log2()).max(0.0) } else { 0.0 });
            u.f("u_calm", me.calm);
            u.f("u_wet", wet);
            u.f("u_alpha", me.alpha);
            u.f("u_shadow", me.shadow);
            u.f("u_time", (time % 10000.0) as f32);
            u.f("u_ppp", s);
            u.f("u_ink", ink);
            u.v2("u_mouse", mouse.x * s, mouse.y * s);
            u.v4("u_tint", me.tint);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            // hand egui its blend mode back
            gl.blend_func_separate(glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ONE_MINUS_DST_ALPHA, glow::ONE);
        });
        Ink(ink, alpha)
    }
}

/// Text colour for something written on glass: near-black over light, near-white over dark.
#[derive(Clone, Copy)]
pub struct Ink(pub f32, pub f32);
impl Ink {
    pub fn a(self, alpha: f32) -> Color32 {
        let l = |d: f32, w: f32| (w + (d - w) * self.0) as u8;
        Color32::from_rgba_unmultiplied(l(26.0, 255.0), l(14.0, 252.0), l(38.0, 255.0), (alpha * self.1 * 255.0).clamp(0.0, 255.0) as u8)
    }
    pub fn fade_to(self, k: f32) -> Ink {
        Ink(self.0, self.1 * k)
    }
    pub fn full(self) -> Color32 {
        self.a(0.96)
    }
    pub fn dim(self) -> Color32 {
        self.a(0.72)
    }
}

/// Spring kept in egui memory. Everything that moves uses this.
pub fn spring(ctx: &egui::Context, id: egui::Id, to: f32, stiff: f32, damp: f32) -> f32 {
    let now = ctx.time();
    let (mut x, mut v, at): (f32, f32, f64) = ctx.data(|d| d.get_temp(id)).unwrap_or((to, 0.0, now));
    let mut dt = ((now - at) as f32).clamp(0.0, 0.05);
    while dt > 0.0 {
        let h = dt.min(1.0 / 240.0);
        v += (stiff * (to - x) - damp * v) * h;
        x += v * h;
        dt -= h;
    }
    let scale = to.abs().max(1.0);
    if (x - to).abs() < 0.0008 * scale && v.abs() < 0.01 * scale {
        (x, v) = (to, 0.0);
    } else {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, (x, v, now)));
    x
}
pub fn spring_reset(ctx: &egui::Context, id: egui::Id, x: f32) {
    let now = ctx.time();
    ctx.data_mut(|d| d.insert_temp(id, (x, 0.0f32, now)));
}
pub fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    let l = |x: f32, y: f32| x + (y - x) * t;
    let min = pos2(l(a.min.x, b.min.x), l(a.min.y, b.min.y));
    Rect::from_min_max(min, pos2(l(a.max.x, b.max.x).max(min.x + 1.0), l(a.max.y, b.max.y).max(min.y + 1.0)))
}

/// Frames as a coarse grid of brightness, for finding flicker in scripted runs.
pub type Film = Arc<Mutex<Vec<Vec<u8>>>>;
impl Fx {
    pub fn record(&self, painter: &Painter, screen: Rect, film: Film) {
        self.callback(painter, screen, move |info, p| unsafe {
            let [w, h] = info.screen_size_px;
            let mut px = vec![0u8; (w * h * 4) as usize];
            p.gl().read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut px)));
            let (gw, gh) = (64u32, 40u32);
            let mut g = vec![0u8; (gw * gh) as usize];
            for y in 0..gh {
                for x in 0..gw {
                    let (mut s, mut n) = (0u32, 0u32);
                    for j in (y * h / gh..(y + 1) * h / gh).step_by(3) {
                        for i in (x * w / gw..(x + 1) * w / gw).step_by(3) {
                            let o = ((j * w + i) * 4) as usize;
                            s += px[o] as u32 + px[o + 1] as u32 + px[o + 2] as u32;
                            n += 1;
                        }
                    }
                    g[((gh - 1 - y) * gw + x) as usize] = (s * 2 / (n * 3).max(1) / 2) as u8;
                }
            }
            let mut f = film.lock().unwrap();
            // FILM=folder,x,y,w,h keeps that part of every frame as a picture
            if let Ok(v) = std::env::var("FILM") {
                let v: Vec<&str> = v.split(',').collect();
                let n = |i: usize| v[i].parse::<u32>().unwrap_or(0);
                let img = image::RgbaImage::from_fn(n(3), n(4), |x, y| {
                    let o = (((h - 1 - (y + n(2))) * w + x + n(1)) * 4) as usize;
                    image::Rgba([px[o], px[o + 1], px[o + 2], 255])
                });
                let _ = img.save(format!("{}/{:04}.png", v[0], f.len()));
            }
            f.push(g);
        });
    }
}
/// Says where the picture jumped one way and straight back.
pub fn flicker(film: &Film) -> String {
    let f = film.lock().unwrap();
    let (mut out, mut worst) = (vec![], 0i32);
    for t in 1..f.len().saturating_sub(1) {
        let mut hits = 0;
        let (mut at, mut most) = (0, 0i32);
        for c in 0..f[t].len() {
            let (a, b, d) = (f[t - 1][c] as i32, f[t][c] as i32, f[t + 1][c] as i32);
            let (up, down) = (b - a, d - b);
            if up.signum() * down.signum() < 0 && up.abs().min(down.abs()) >= 2 {
                hits += 1;
                if up.abs().min(down.abs()) > most {
                    (at, most) = (c, up.abs().min(down.abs()));
                }
            }
        }
        if hits > 0 {
            worst = worst.max(most);
            out.push(format!("  frame {t}: {hits} cells, worst {most} at {},{} ({} {} {})", at % 64, at / 64, f[t - 1][at], f[t][at], f[t + 1][at]));
        }
    }
    let jump = (1..f.len()).map(|t| (0..f[t].len()).map(|c| (f[t][c] as i32 - f[t - 1][c] as i32).abs()).max().unwrap_or(0)).max().unwrap_or(0);
    format!("film: {} frames, {} flicker, worst {worst}, largest step {jump}\n{}", f.len(), out.len(), out.into_iter().take(14).collect::<Vec<_>>().join("\n"))
}
