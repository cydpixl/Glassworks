//! The one thread that makes the picture: decodes what the phone sends, dresses it, and hands it to the webcam, the
//! window, the recorder and whoever wants a photo.
use crate::lane::Lane;
use crate::mind::{Mind, Seen};
use crate::tape::Tape;
use crate::video::{Decoder, Shot, device, texture};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::Fxc::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{PCSTR, Result};

pub const LOOKS: [&str; 17] = ["None", "Mono", "Noir", "Film", "Gold", "Frost", "Vivid", "Fade", "Dream", "Cinema", "Night", "Heat", "Neon", "Blocks", "Tape", "Twin", "Split"];

/// How the picture is dressed. This is what a scene keeps.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct View {
    /// quarter turns
    pub turn: u8,
    /// and degrees on top
    pub tilt: f32,
    pub mirror: bool,
    pub upside: bool,
    pub zoom: f32,
    pub x: f32,
    pub y: f32,
    pub fill: bool,
    /// around a picture that does not fill: 0 black, 1 blurred, 2 a colour
    pub outside: u8,
    pub colour: [f32; 3],
    pub light: f32,
    pub contrast: f32,
    pub colours: f32,
    pub warmth: f32,
    pub tint: f32,
    pub sharp: f32,
    pub smooth: f32,
    pub edge: f32,
    pub grain: f32,
    pub look: String,
    pub amount: f32,
    /// behind the person: 0 as it is, 1 blurred, 2 a colour, 3 a picture
    pub person: u8,
    pub blur: f32,
    pub back: String,
    pub over: String,
    pub over_x: f32,
    pub over_y: f32,
    pub over_size: f32,
    pub over_alpha: f32,
    /// keeps the face in the middle
    pub follow: bool,
    pub follow_size: f32,
}
impl Default for View {
    fn default() -> Self {
        View {
            turn: 0,
            tilt: 0.0,
            mirror: false,
            upside: false,
            zoom: 1.0,
            x: 0.0,
            y: 0.0,
            fill: true,
            outside: 1,
            colour: [0.05, 0.62, 0.30],
            light: 0.0,
            contrast: 0.0,
            colours: 0.0,
            warmth: 0.0,
            tint: 0.0,
            sharp: 0.0,
            smooth: 0.0,
            edge: 0.0,
            grain: 0.0,
            look: "None".into(),
            amount: 1.0,
            person: 0,
            blur: 0.8,
            back: String::new(),
            over: String::new(),
            over_x: 0.96,
            over_y: 0.94,
            over_size: 0.18,
            over_alpha: 1.0,
            follow: false,
            follow_size: 0.5,
        }
    }
}

pub enum Do {
    Coded(Arc<[u8]>, bool),
    /// a ready picture, for tests and the welcome page
    #[allow(dead_code)]
    Plain(u32, u32, Vec<u8>),
    View(Box<View>),
    /// 0, 0: whatever the watching app asks for
    Size(u32, u32),
    /// longest side of the window's copy; 0 when nobody looks
    Preview(u32),
    /// a small copy in every look, for choosing one
    Tiles(bool),
    Hold(bool),
    /// nothing goes out
    Hide(bool),
    Photo(PathBuf),
    Record(Option<PathBuf>, bool),
    Gone,
}
pub enum Told {
    /// after a loss, or the first time
    NeedFresh,
    Photo(std::result::Result<PathBuf, String>),
    Recorded(std::result::Result<PathBuf, String>),
}
#[derive(Clone, Default)]
pub struct Info {
    pub src: (u32, u32),
    pub out: (u32, u32),
    pub fps: f32,
    /// milliseconds from the coded picture to the webcam
    pub took: f32,
    /// the app that uses the webcam: its process, and what it asked for
    pub used: Option<[u32; 4]>,
    pub recording: Option<Instant>,
    pub face: bool,
    pub trouble: Option<String>,
}
#[derive(Default)]
pub struct Shared {
    pub preview: Mutex<Option<(u32, u32, Vec<u8>)>>,
    pub info: Mutex<Info>,
    /// every look below the other, TILE large
    pub tiles: Mutex<Option<Vec<u8>>>,
}
pub const TILE: (u32, u32) = (160, 100);
/// Backgrounds that come with it, painted when needed: name, sky, ground, light.
pub const WALLS: [(&str, [u32; 3]); 6] = [("Studio", [0x3A3D46, 0x15161A, 0x8A93A8]), ("Dusk", [0x2B1B4D, 0xE2725B, 0xFFC27A]), ("Lagoon", [0x0C3B4A, 0x1F8A8C, 0x9BE8D8]), ("Orchid", [0x3A1C52, 0xA35BB8, 0xFFB7DC]), ("Forest", [0x0F2A1E, 0x2F6B45, 0xD8E89A]), ("Paper", [0xEDE6DA, 0xCFC3B0, 0xFFFFFF])];
pub fn wall(name: &str, w: u32, h: u32) -> Option<image::RgbaImage> {
    let c = WALLS.iter().find(|x| x.0 == name)?.1.map(|c| [16, 8, 0].map(|s| (c >> s & 255) as f32));
    Some(image::RgbaImage::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        let wave = (0.5 + 0.18 * (u * 3.1 + 0.6).sin() + 0.06 * (u * 7.3).sin() - v) * 3.0;
        let k = 1.0 / (1.0 + (wave * 2.2).exp());
        let far = ((u - 0.74) * 1.6).powi(2) + ((v - 0.26) * 1.2).powi(2);
        let glow = (-far * 5.0).exp() * 0.62;
        // a trace of noise, or the slopes show as steps
        let n = ((x.wrapping_mul(1973) ^ y.wrapping_mul(9277)).wrapping_mul(26699) >> 8 & 255) as f32 / 255.0 - 0.5;
        let p = [0, 1, 2].map(|i| { let b = c[0][i] + (c[1][i] - c[0][i]) * k; (b + (c[2][i] - b) * glow + n * 2.0).clamp(0.0, 255.0) as u8 });
        image::Rgba([p[0], p[1], p[2], 255])
    }))
}
pub struct Engine {
    pub ask: Sender<Do>,
    pub told: Receiver<Told>,
    pub shared: Arc<Shared>,
}
pub fn start(wake: impl Fn() + Clone + Send + 'static) -> Engine {
    let ((ask, asked), (tell, told)) = (channel(), channel());
    let shared = Arc::new(Shared::default());
    let s = shared.clone();
    std::thread::Builder::new()
        .name("picture".into())
        .spawn(move || {
            unsafe {
                use windows::Win32::Media::MediaFoundation::*;
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                let _ = MFStartup(MF_VERSION, MFSTARTUP_FULL);
            }
            // a graphics driver may be restarted under us
            loop {
                match Works::new(tell.clone(), s.clone()).and_then(|mut w| w.run(&asked, &wake)) {
                    Ok(()) => return,
                    Err(e) => {
                        s.info.lock().unwrap().trouble = Some(e.message());
                        std::thread::sleep(Duration::from_millis(800));
                        let _ = tell.send(Told::NeedFresh);
                    }
                }
            }
        })
        .expect("a thread");
    Engine { ask, told, shared }
}

struct Tex {
    t: ID3D11Texture2D,
    see: ID3D11ShaderResourceView,
    draw: Option<ID3D11RenderTargetView>,
    size: (u32, u32),
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Consts {
    canvas: [f32; 2],
    src: [f32; 2],
    pan: [f32; 2],
    zoom: f32,
    angle: f32,
    flip: [f32; 2],
    cover: f32,
    outside: f32,
    colour: [f32; 4],
    light: f32,
    contrast: f32,
    colours: f32,
    warmth: f32,
    tint: f32,
    sharp: f32,
    edge: f32,
    grain: f32,
    look: f32,
    amount: f32,
    time: f32,
    person: f32,
    yuv: [f32; 4],
    over: [f32; 4],
    extra: [f32; 4],
}
struct Works {
    d: ID3D11Device,
    c: ID3D11DeviceContext,
    dec: Option<Decoder>,
    vs: ID3D11VertexShader,
    ps: std::collections::HashMap<&'static str, ID3D11PixelShader>,
    cb: ID3D11Buffer,
    // the phone's picture, light and colour apart
    src: Option<(ID3D11Texture2D, ID3D11ShaderResourceView, ID3D11ShaderResourceView, (u32, u32))>,
    range: (bool, bool),
    canvas: Option<Tex>,
    soft: Option<[Tex; 2]>,
    out: Option<[Tex; 2]>,
    small: Option<Tex>,
    eye: Option<Tex>,
    mask: Option<Tex>,
    back: Option<(String, Tex)>,
    over: Option<(String, Tex)>,
    read: std::collections::HashMap<&'static str, (ID3D11Texture2D, (u32, u32))>,
    view: View,
    want: (u32, u32),
    preview: u32,
    tiles: bool,
    tiled: Instant,
    sheet: Option<Tex>,
    hold: bool,
    hide: bool,
    lane: Option<Lane>,
    looked: Instant,
    put: Instant,
    began: Instant,
    /// zoom, x, y as the face has them now
    aim: [f32; 3],
    mind: Option<Mind>,
    seen: Option<(Seen, Instant)>,
    asked_mind: Instant,
    tape: Option<Tape>,
    lost: bool,
    count: (u32, Instant),
    nv12: Vec<u8>,
    close: Vec<u8>,
    tell: Sender<Told>,
    shared: Arc<Shared>,
}
fn shader(entry: &'static str, kind: &str) -> Result<ID3DBlob> {
    let src = include_str!("picture.hlsl");
    let (e, k) = (format!("{entry}\0"), format!("{kind}\0"));
    let (mut b, mut err) = (None, None);
    let r = unsafe { D3DCompile(src.as_ptr() as _, src.len(), None, None, None, PCSTR(e.as_ptr()), PCSTR(k.as_ptr()), D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut b, Some(&mut err)) };
    if let (Err(_), Some(m)) = (&r, err) {
        let m = unsafe { std::slice::from_raw_parts(m.GetBufferPointer() as *const u8, m.GetBufferSize()) };
        return Err(windows::core::Error::new(E_FAIL, String::from_utf8_lossy(m).trim_end_matches('\0')));
    }
    r?;
    b.ok_or(E_FAIL.into())
}
fn bytes(b: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }
}
/// Which part of the source is seen: (pan, zoom), held so that no empty edge comes in where the picture is large enough.
pub fn hold_in(v: &View, src: (f32, f32), canvas: (f32, f32)) -> ([f32; 2], f32) {
    let a = angle(v);
    let (c, s) = (a.cos().abs(), a.sin().abs());
    let (bw, bh) = (src.0 * c + src.1 * s, src.0 * s + src.1 * c);
    let (kx, ky) = (canvas.0 / bw, canvas.1 / bh);
    let k = if v.fill { kx.max(ky) } else { kx.min(ky) } * v.zoom;
    let half = ((canvas.0 * c + canvas.1 * s) / 2.0 / k, (canvas.0 * s + canvas.1 * c) / 2.0 / k);
    let lim = |p: f32, half: f32, full: f32| p.clamp(-((full / 2.0 - half).max(0.0)) / full, (full / 2.0 - half).max(0.0) / full);
    ([lim(v.x, half.0, src.0), lim(v.y, half.1, src.1)], k)
}
pub fn angle(v: &View) -> f32 {
    (v.turn as f32 * 90.0 + v.tilt).to_radians()
}

impl Works {
    fn new(tell: Sender<Told>, shared: Arc<Shared>) -> Result<Works> {
        let (d, c) = device()?;
        unsafe {
            let mut vs = None;
            d.CreateVertexShader(bytes(&shader("vs", "vs_5_0")?), None, Some(&mut vs))?;
            let mut ps = std::collections::HashMap::new();
            for n in ["small", "blurX", "blurY", "main", "outY", "outC", "copy"] {
                let mut p = None;
                d.CreatePixelShader(bytes(&shader(n, "ps_5_0")?), None, Some(&mut p))?;
                ps.insert(n, p.ok_or(E_FAIL)?);
            }
            let mut cb = None;
            d.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: size_of::<Consts>() as u32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut cb))?;
            let mut s = None;
            d.CreateSamplerState(
                &D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP, AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ..Default::default() },
                Some(&mut s),
            )?;
            c.PSSetSamplers(0, Some(&[s]));
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            let now = Instant::now();
            shared.info.lock().unwrap().trouble = None;
            Ok(Works {
                d,
                c,
                dec: None,
                vs: vs.ok_or(E_FAIL)?,
                ps,
                cb: cb.ok_or(E_FAIL)?,
                src: None,
                range: (true, false),
                canvas: None,
                soft: None,
                out: None,
                small: None,
                eye: None,
                mask: None,
                back: None,
                over: None,
                read: Default::default(),
                view: View::default(),
                want: (0, 0),
                preview: 0,
                tiles: false,
                tiled: now,
                sheet: None,
                hold: false,
                hide: false,
                lane: None,
                looked: now - Duration::from_secs(9),
                put: now,
                began: now,
                aim: [1.0, 0.0, 0.0],
                mind: None,
                seen: None,
                asked_mind: now,
                tape: None,
                lost: true,
                count: (0, now),
                nv12: vec![],
                close: vec![],
                tell,
                shared,
            })
        }
    }
    fn tex(&self, w: u32, h: u32, f: DXGI_FORMAT, draw: bool) -> Result<Tex> {
        let t = texture(&self.d, w, h, f, if draw { D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET } else { D3D11_BIND_SHADER_RESOURCE }, false)?;
        unsafe {
            let (mut see, mut to) = (None, None);
            self.d.CreateShaderResourceView(&t, None, Some(&mut see))?;
            if draw {
                self.d.CreateRenderTargetView(&t, None, Some(&mut to))?;
            }
            Ok(Tex { t, see: see.ok_or(E_FAIL)?, draw: to, size: (w, h) })
        }
    }
    fn picture(&self, path: &str) -> Option<Tex> {
        let i = match path.strip_prefix("wall:") {
            Some(n) => image::DynamicImage::from(wall(n, 1920, 1080)?),
            None => image::open(path).ok()?,
        };
        let i = if i.width().max(i.height()) > 2560 { i.resize(2560, 2560, image::imageops::FilterType::Triangle) } else { i }.into_rgba8();
        let t = self.tex(i.width(), i.height(), DXGI_FORMAT_R8G8B8A8_UNORM, false).ok()?;
        unsafe { self.c.UpdateSubresource(&t.t, 0, None, i.as_ptr() as _, i.width() * 4, 0) };
        Some(t)
    }
    fn pass(&self, name: &str, to: &Tex, see: [Option<&ID3D11ShaderResourceView>; 6]) {
        self.pass_at(name, to, 0, to.size, see)
    }
    fn pass_at(&self, name: &str, to: &Tex, y: u32, size: (u32, u32), see: [Option<&ID3D11ShaderResourceView>; 6]) {
        unsafe {
            let c = &self.c;
            c.PSSetShaderResources(0, Some(&[const { None }; 6]));
            c.OMSetRenderTargets(Some(std::slice::from_ref(&to.draw)), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftY: y as f32, Width: size.0 as f32, Height: size.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            c.VSSetShader(&self.vs, None);
            c.PSSetShader(&self.ps[name], None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            c.PSSetShaderResources(0, Some(&see.map(|s| s.cloned())));
            c.Draw(3, 0);
        }
    }
    /// Copies a texture to where the processor can read it.
    fn fetch(&mut self, key: &'static str, t: &ID3D11Texture2D, size: (u32, u32), f: DXGI_FORMAT, read: impl FnOnce(*const u8, usize)) -> Result<()> {
        if self.read.get(key).is_none_or(|r| r.1 != size) {
            self.read.insert(key, (texture(&self.d, size.0, size.1, f, D3D11_BIND_FLAG(0), true)?, size));
        }
        let to = &self.read[key].0;
        unsafe {
            self.c.CopyResource(to, t);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.c.Map(to, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            read(m.pData as _, m.RowPitch as usize);
            self.c.Unmap(to, 0);
        }
        Ok(())
    }
    fn surface(&mut self, w: u32, h: u32) -> Result<ID3D11Texture2D> {
        if self.src.as_ref().is_none_or(|s| s.3 != (w, h)) {
            let t = texture(&self.d, w, h, DXGI_FORMAT_NV12, D3D11_BIND_SHADER_RESOURCE, false)?;
            let see = |f| {
                let desc = D3D11_SHADER_RESOURCE_VIEW_DESC { Format: f, ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D, Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1 } } };
                let mut v = None;
                unsafe { self.d.CreateShaderResourceView(&t, Some(&desc), Some(&mut v))? };
                v.ok_or(windows::core::Error::from(E_FAIL))
            };
            let (y, c) = (see(DXGI_FORMAT_R8_UNORM)?, see(DXGI_FORMAT_R8G8_UNORM)?);
            self.src = Some((t, y, c, (w, h)));
        }
        Ok(self.src.as_ref().unwrap().0.clone())
    }
    fn shown(&mut self, s: Shot) -> Result<()> {
        let (w, h) = (s.w & !1, s.h & !1);
        let t = self.surface(w, h)?;
        // light, then colour: closed up, as a texture of this kind wants them
        let (wu, hu, fh, pitch) = (w as usize, h as usize, s.full.1 as usize, s.pitch);
        let v = &mut self.close;
        v.clear();
        (0..hu).for_each(|y| v.extend_from_slice(&s.nv12[y * pitch..][..wu]));
        (0..hu / 2).for_each(|y| v.extend_from_slice(&s.nv12[(fh + y) * pitch..][..wu]));
        unsafe { self.c.UpdateSubresource(&t, 0, None, v.as_ptr() as _, w, 0) };
        self.range = (s.hd, s.full_range);
        Ok(())
    }
    fn plain(&mut self, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
        let (w, h) = (w & !1, h & !1);
        let t = self.surface(w, h)?;
        let (wu, hu) = (w as usize, h as usize);
        let mut v = vec![0u8; wu * hu * 3 / 2];
        for (i, p) in rgba.chunks_exact(4).enumerate().take(wu * hu) {
            let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
            let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            v[i] = (16.0 + y * 219.0 / 255.0) as u8;
            let (px, py) = (i % wu, i / wu);
            if px % 2 == 0 && py % 2 == 0 {
                let at = wu * hu + py / 2 * wu + px;
                v[at] = (128.0 + (b - y) / 1.8556 * 224.0 / 255.0) as u8;
                v[at + 1] = (128.0 + (r - y) / 1.5748 * 224.0 / 255.0) as u8;
            }
        }
        unsafe { self.c.UpdateSubresource(&t, 0, None, v.as_ptr() as _, w, 0) };
        self.range = (true, false);
        Ok(())
    }
    fn size(&self) -> (u32, u32) {
        let s = match (self.want, &self.lane) {
            ((0, 0), Some(l)) => {
                let w = l.wanted();
                (w[0], w[1])
            }
            ((0, 0), None) => (1920, 1080),
            (s, _) => s,
        };
        (s.0.clamp(160, 3840) & !1, s.1.clamp(160, 3840) & !1)
    }
    /// Draws the newest picture and gives it to everyone.
    fn render(&mut self) -> Result<()> {
        let Some((_, y, c, src)) = self.src.clone() else { return Ok(()) };
        let size = self.size();
        if self.canvas.as_ref().is_none_or(|t| t.size != size) {
            self.canvas = Some(self.tex(size.0, size.1, DXGI_FORMAT_R8G8B8A8_UNORM, true)?);
            self.out = Some([self.tex(size.0, size.1, DXGI_FORMAT_R8_UNORM, true)?, self.tex(size.0 / 2, size.1 / 2, DXGI_FORMAT_R8G8_UNORM, true)?]);
        }
        let v = self.view.clone();
        for (path, over) in [(&v.back, false), (&v.over, true)] {
            let slot = if over { &self.over } else { &self.back };
            if slot.as_ref().map_or("", |s| &s.0) != path {
                let t = if path.is_empty() { None } else { self.picture(path) };
                let made = match t {
                    Some(t) => Some((path.clone(), t)),
                    // remembered as empty, so that a missing file is not looked for sixty times a second
                    None if !path.is_empty() => Some((path.clone(), self.tex(1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, true)?)),
                    None => None,
                };
                if over { self.over = made } else { self.back = made }
            }
        }
        // the face pulls the view along, slowly
        let mut w = v.clone();
        let fresh = self.seen.as_ref().filter(|s| s.1.elapsed() < Duration::from_secs(2));
        if v.follow {
            let mut to = [v.zoom, v.x, v.y];
            if let Some([fx, fy, fw, _]) = fresh.and_then(|s| s.0.face) {
                // the head's width against the picture's shorter side says how close to go
                let near = (0.14 + 0.34 * v.follow_size) / (fw * src.0 as f32 / src.0.min(src.1) as f32).max(0.02);
                to = [near.clamp(1.0, 3.2), fx - 0.5, fy - 0.5 + 0.02];
            }
            let far = (to[1] - self.aim[1]).abs().max((to[2] - self.aim[2]).abs()) * self.aim[0];
            let k = if far > 0.06 || (to[0] / self.aim[0]).ln().abs() > 0.16 { 0.055 } else { 0.012 };
            for i in 0..3 {
                self.aim[i] += (to[i] - self.aim[i]) * k;
            }
            [w.zoom, w.x, w.y] = self.aim;
        } else {
            self.aim = [v.zoom, v.x, v.y];
        }
        let (pan, _) = hold_in(&w, (src.0 as f32, src.1 as f32), (size.0 as f32, size.1 as f32));
        let look = LOOKS.iter().position(|l| *l == v.look).unwrap_or(0);
        let masked = v.person > 0 && self.mask.is_some();
        let over = self.over.as_ref().filter(|_| v.over_alpha > 0.0).map(|(_, t)| {
            let w = v.over_size;
            let h = w * t.size.1 as f32 / t.size.0 as f32 * size.0 as f32 / size.1 as f32;
            [v.over_x * (1.0 - w), v.over_y * (1.0 - h), w, h]
        });
        let k = Consts {
            canvas: [size.0 as f32, size.1 as f32],
            src: [src.0 as f32, src.1 as f32],
            pan,
            zoom: w.zoom,
            angle: angle(&v),
            flip: [if v.mirror { -1.0 } else { 1.0 }, if v.upside { -1.0 } else { 1.0 }],
            cover: v.fill as u8 as f32,
            outside: v.outside as f32,
            colour: [v.colour[0], v.colour[1], v.colour[2], 1.0],
            light: v.light,
            contrast: v.contrast,
            colours: v.colours,
            warmth: v.warmth,
            tint: v.tint,
            sharp: v.sharp,
            edge: v.edge,
            grain: v.grain,
            look: look as f32,
            amount: v.amount,
            time: self.began.elapsed().as_secs_f32() % 1000.0,
            person: if masked && (v.person != 3 || self.back.is_some()) { v.person as f32 } else { 0.0 },
            yuv: [self.range.0 as u8 as f32, self.range.1 as u8 as f32, v.blur, 0.0],
            over: over.unwrap_or_default(),
            extra: [if over.is_some() { v.over_alpha } else { 0.0 }, self.back.as_ref().map_or(1.0, |b| b.1.size.0 as f32 / b.1.size.1 as f32), masked as u8 as f32, v.smooth],
        };
        unsafe { self.c.UpdateSubresource(&self.cb, 0, None, &k as *const _ as _, 0, 0) };

        let around = !v.fill || v.zoom < 1.0 || v.tilt != 0.0;
        if (around && v.outside == 1) || v.person == 1 || look == 8 || self.tiles {
            // a fixed number of lines, so the blur is as wide on every phone
            let h = 180;
            let q = ((src.0 * h / src.1).clamp(16, 1024), h);
            if self.soft.as_ref().is_none_or(|t| t[0].size != q) {
                self.soft = Some([self.tex(q.0, q.1, DXGI_FORMAT_R8G8B8A8_UNORM, true)?, self.tex(q.0, q.1, DXGI_FORMAT_R8G8B8A8_UNORM, true)?]);
            }
            let [a, b] = self.soft.as_ref().unwrap();
            self.pass("small", a, [Some(&y), Some(&c), None, None, None, None]);
            for _ in 0..2 {
                self.pass("blurX", b, [None, None, Some(&a.see), None, None, None]);
                self.pass("blurY", a, [None, None, Some(&b.see), None, None, None]);
            }
        }
        let canvas = self.canvas.as_ref().unwrap();
        let soft = self.soft.as_ref().map(|s| &s[0].see);
        self.pass("main", canvas, [Some(&y), Some(&c), soft, self.mask.as_ref().map(|m| &m.see), self.back.as_ref().map(|b| &b.1.see), self.over.as_ref().map(|b| &b.1.see)]);

        if self.tiles && self.tiled.elapsed() > Duration::from_millis(300) && self.shared.tiles.lock().unwrap().is_none() {
            self.tiled = Instant::now();
            self.looks(k, [Some(&y), Some(&c)])?;
        }
        self.think(&v, &y, &c, src)?;
        self.watch();
        if self.lane.is_some() || self.tape.is_some() {
            self.send(size)?;
        }
        self.show(size)
    }
    fn looks(&mut self, mut k: Consts, [y, c]: [Option<&ID3D11ShaderResourceView>; 2]) -> Result<()> {
        let all = (TILE.0, TILE.1 * LOOKS.len() as u32);
        if self.sheet.is_none() {
            self.sheet = Some(self.tex(all.0, all.1, DXGI_FORMAT_R8G8B8A8_UNORM, true)?);
        }
        let s = self.sheet.as_ref().unwrap();
        (k.canvas, k.cover, k.amount) = ([TILE.0 as f32, TILE.1 as f32], 1.0, 1.0);
        let soft = self.soft.as_ref().map(|s| &s[0].see);
        for i in 0..LOOKS.len() {
            k.look = i as f32;
            unsafe { self.c.UpdateSubresource(&self.cb, 0, None, &k as *const _ as _, 0, 0) };
            self.pass_at("main", s, i as u32 * TILE.1, TILE, [y, c, soft, self.mask.as_ref().map(|m| &m.see), self.back.as_ref().map(|b| &b.1.see), None]);
        }
        let t = s.t.clone();
        let mut b = vec![0u8; (all.0 * all.1 * 4) as usize];
        self.fetch("sheet", &t, all, DXGI_FORMAT_R8G8B8A8_UNORM, |p, pitch| rows(p, pitch, &mut b, all.0 as usize * 4))?;
        *self.shared.tiles.lock().unwrap() = Some(b);
        Ok(())
    }
    /// A small copy for the part that finds people.
    fn think(&mut self, v: &View, y: &ID3D11ShaderResourceView, c: &ID3D11ShaderResourceView, src: (u32, u32)) -> Result<()> {
        if v.person == 0 && !v.follow {
            self.mind = None;
            self.mask = None;
            self.seen = None;
            return Ok(());
        }
        let m = self.mind.get_or_insert_with(Mind::start);
        while let Ok(s) = m.told.try_recv() {
            if let Some((w, h, b)) = &s.mask {
                if self.mask.as_ref().is_none_or(|t| t.size != (*w, *h)) {
                    let t = texture(&self.d, *w, *h, DXGI_FORMAT_R8_UNORM, D3D11_BIND_SHADER_RESOURCE, false)?;
                    let mut see = None;
                    unsafe { self.d.CreateShaderResourceView(&t, None, Some(&mut see))? };
                    self.mask = Some(Tex { t, see: see.ok_or(E_FAIL)?, draw: None, size: (*w, *h) });
                }
                unsafe { self.c.UpdateSubresource(&self.mask.as_ref().unwrap().t, 0, None, b.as_ptr() as _, *w, 0) };
            }
            self.seen = Some((s, Instant::now()));
        }
        let every = if v.person > 0 { 0 } else { 120 };
        let m = self.mind.as_ref().unwrap();
        if m.busy() || self.asked_mind.elapsed() < Duration::from_millis(every) {
            return Ok(());
        }
        self.asked_mind = Instant::now();
        // upright or wide, as the phone's is
        let q = if src.0 >= src.1 { (256, (256 * src.1 / src.0) & !1) } else { ((256 * src.0 / src.1) & !1, 256) };
        if self.eye.as_ref().is_none_or(|t| t.size != q) {
            self.eye = Some(self.tex(q.0, q.1, DXGI_FORMAT_R8G8B8A8_UNORM, true)?);
        }
        let e = self.eye.as_ref().unwrap();
        self.pass("small", e, [Some(y), Some(c), None, None, None, None]);
        let t = e.t.clone();
        let mut b = vec![0u8; (q.0 * q.1 * 4) as usize];
        self.fetch("eye", &t, q, DXGI_FORMAT_R8G8B8A8_UNORM, |p, pitch| rows(p, pitch, &mut b, q.0 as usize * 4))?;
        let v = &self.view;
        self.mind.as_ref().unwrap().look(q.0, q.1, b, angle(v), v.person > 0, v.follow);
        Ok(())
    }
    /// Is an app using the webcam?
    fn watch(&mut self) {
        if self.lane.as_ref().is_some_and(|l| !l.watched()) {
            self.lane = None;
        }
        if self.lane.is_none() && self.looked.elapsed() > Duration::from_millis(250) {
            self.looked = Instant::now();
            self.lane = Lane::open().filter(Lane::watched);
        }
        self.shared.info.lock().unwrap().used = self.lane.as_ref().map(Lane::wanted);
    }
    fn send(&mut self, size: (u32, u32)) -> Result<()> {
        let (w, h) = (size.0 as usize, size.1 as usize);
        let mut b = std::mem::take(&mut self.nv12);
        b.resize(w * h * 3 / 2, 0);
        let (by, bc) = b.split_at_mut(w * h);
        if self.hide {
            by.fill(16);
            bc.fill(128);
        } else {
            let canvas = self.canvas.as_ref().unwrap();
            let [oy, oc] = self.out.as_ref().unwrap();
            self.pass("outY", oy, [None, None, Some(&canvas.see), None, None, None]);
            self.pass("outC", oc, [None, None, Some(&canvas.see), None, None, None]);
            let (ty, tc) = (oy.t.clone(), oc.t.clone());
            self.fetch("y", &ty, size, DXGI_FORMAT_R8_UNORM, |p, pitch| rows(p, pitch, by, w))?;
            self.fetch("c", &tc, (size.0 / 2, size.1 / 2), DXGI_FORMAT_R8G8_UNORM, |p, pitch| rows(p, pitch, bc, w))?;
        }
        if let Some(l) = &self.lane {
            l.put(w, h, |to| to.copy_from_slice(&b));
        }
        self.put = Instant::now();
        if let Some(t) = &mut self.tape {
            t.picture(&b, size);
        }
        self.nv12 = b;
        Ok(())
    }
    fn show(&mut self, size: (u32, u32)) -> Result<()> {
        if self.preview == 0 || self.shared.preview.lock().unwrap().is_some() {
            return Ok(());
        }
        let k = (self.preview as f32 / size.0.max(size.1) as f32).min(1.0);
        let q = (((size.0 as f32 * k) as u32).max(2), ((size.1 as f32 * k) as u32).max(2));
        if self.small.as_ref().is_none_or(|t| t.size != q) {
            self.small = Some(self.tex(q.0, q.1, DXGI_FORMAT_R8G8B8A8_UNORM, true)?);
        }
        let s = self.small.as_ref().unwrap();
        self.pass("copy", s, [None, None, Some(&self.canvas.as_ref().unwrap().see), None, None, None]);
        let t = s.t.clone();
        let mut b = vec![0u8; (q.0 * q.1 * 4) as usize];
        self.fetch("small", &t, q, DXGI_FORMAT_R8G8B8A8_UNORM, |p, pitch| rows(p, pitch, &mut b, q.0 as usize * 4))?;
        *self.shared.preview.lock().unwrap() = Some((q.0, q.1, b));
        Ok(())
    }
    fn photo(&mut self, to: PathBuf, wake: &(impl Fn() + Clone + Send + 'static)) -> std::result::Result<(), String> {
        let canvas = self.canvas.as_ref().ok_or("There is no picture yet")?;
        let (t, size) = (canvas.t.clone(), canvas.size);
        let mut b = vec![0u8; (size.0 * size.1 * 4) as usize];
        self.fetch("photo", &t, size, DXGI_FORMAT_R8G8B8A8_UNORM, |p, pitch| rows(p, pitch, &mut b, size.0 as usize * 4)).map_err(|e| e.message())?;
        self.read.remove("photo");
        let (tell, wake) = (self.tell.clone(), wake.clone());
        std::thread::spawn(move || {
            let save = || {
                let rgb: Vec<u8> = b.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
                let i = image::RgbImage::from_raw(size.0, size.1, rgb).ok_or("The picture is damaged")?;
                if let Some(d) = to.parent() {
                    std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
                }
                i.save(&to).map_err(|e| e.to_string())
            };
            let _ = tell.send(Told::Photo(save().map(|_| to.clone())));
            wake();
        });
        Ok(())
    }
    fn stop_tape(&mut self) {
        if let Some(t) = self.tape.take() {
            self.shared.info.lock().unwrap().recording = None;
            let tell = self.tell.clone();
            // writing the end of the file can take a moment
            std::thread::spawn(move || drop(tell.send(Told::Recorded(t.finish()))));
        }
    }
    fn run(&mut self, asked: &Receiver<Do>, wake: &(impl Fn() + Clone + Send + 'static)) -> Result<()> {
        loop {
            let first = match asked.recv_timeout(Duration::from_millis(if self.src.is_some() { 250 } else { 500 })) {
                Ok(a) => Some(a),
                Err(RecvTimeoutError::Timeout) => None,
                Err(_) => {
                    self.stop_tape();
                    return Ok(());
                }
            };
            let t = Instant::now();
            let (mut draw, mut new) = (false, false);
            for a in first.into_iter().chain(asked.try_iter().take(8)).collect::<Vec<_>>() {
                match a {
                    Do::Coded(data, whole) => {
                        // after a gap nothing makes sense until a whole picture comes
                        let key = is_key(&data);
                        if !whole && !key {
                            self.lost = true;
                        }
                        if self.lost {
                            if !key {
                                let _ = self.tell.send(Told::NeedFresh);
                                wake();
                                continue;
                            }
                            self.lost = false;
                        }
                        if self.dec.is_none() {
                            self.dec = Some(Decoder::new()?);
                        }
                        let mut dec = self.dec.take().unwrap();
                        let mut r = Ok(());
                        let hold = self.hold;
                        let fed = dec.feed(&data, |s| {
                            if !hold {
                                r = self.shown(s);
                                new = true;
                            }
                        });
                        r?;
                        match fed {
                            Ok(()) => self.dec = Some(dec),
                            // a broken picture: a new decoder and a whole picture put it right
                            Err(_) => {
                                self.lost = true;
                                unsafe { self.d.GetDeviceRemovedReason()? };
                                let _ = self.tell.send(Told::NeedFresh);
                            }
                        }
                    }
                    Do::Plain(w, h, b) => {
                        self.plain(w, h, &b)?;
                        new = true;
                    }
                    Do::View(v) => {
                        draw |= self.view != *v;
                        self.view = *v;
                    }
                    Do::Size(w, h) => {
                        draw |= self.want != (w, h);
                        self.want = (w, h);
                    }
                    Do::Preview(p) => {
                        draw |= p != 0 && p != self.preview;
                        self.preview = p;
                    }
                    Do::Tiles(t) => {
                        draw |= t && !self.tiles;
                        self.tiles = t;
                    }
                    Do::Hold(h) => self.hold = h,
                    Do::Hide(h) => {
                        self.hide = h;
                        draw = true;
                    }
                    Do::Photo(p) => {
                        if let Err(e) = self.photo(p, wake) {
                            let _ = self.tell.send(Told::Photo(Err(e)));
                            wake();
                        }
                    }
                    Do::Record(Some(p), sound) => {
                        if self.tape.is_none() && self.src.is_some() {
                            match Tape::start(p, self.size(), sound) {
                                Ok(t) => {
                                    self.tape = Some(t);
                                    self.shared.info.lock().unwrap().recording = Some(Instant::now());
                                }
                                Err(e) => drop(self.tell.send(Told::Recorded(Err(e)))),
                            }
                        }
                    }
                    Do::Record(None, _) => self.stop_tape(),
                    Do::Gone => {
                        self.dec = None;
                        self.src = None;
                        self.mind = None;
                        self.mask = None;
                        self.hold = false;
                        self.lost = true;
                        self.stop_tape();
                        *self.shared.preview.lock().unwrap() = None;
                        *self.shared.tiles.lock().unwrap() = None;
                        *self.shared.info.lock().unwrap() = Info { used: self.lane.as_ref().map(Lane::wanted), ..Default::default() };
                    }
                }
            }
            if self.src.is_none() {
                self.watch();
                continue;
            }
            // a held or hidden picture still has to be sent now and then
            if new || draw || self.put.elapsed() > Duration::from_millis(400) {
                self.render()?;
                wake();
            }
            if new {
                self.count.0 += 1;
            }
            let mut i = self.shared.info.lock().unwrap();
            if new {
                i.took += (t.elapsed().as_secs_f32() * 1000.0 - i.took) * 0.1;
            }
            i.src = self.src.as_ref().map_or((0, 0), |s| s.3);
            i.out = self.canvas.as_ref().map_or((0, 0), |c| c.size);
            i.face = self.seen.as_ref().is_some_and(|s| s.0.face.is_some());
            let s = self.count.1.elapsed().as_secs_f32();
            if s > 1.0 {
                i.fps = self.count.0 as f32 / s;
                self.count = (0, Instant::now());
            }
        }
    }
}
fn rows(p: *const u8, pitch: usize, to: &mut [u8], w: usize) {
    for (y, r) in to.chunks_exact_mut(w).enumerate() {
        unsafe { std::ptr::copy_nonoverlapping(p.add(y * pitch), r.as_mut_ptr(), w) };
    }
}
/// Does this coded picture stand on its own?
fn is_key(d: &[u8]) -> bool {
    d.windows(4).any(|w| w[..3] == [0, 0, 1] && matches!(w[3] & 31, 5 | 7))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys() {
        assert!(is_key(&[0, 0, 0, 1, 0x67, 1]) && is_key(&[9, 0, 0, 1, 0x65]) && !is_key(&[0, 0, 0, 1, 0x41, 7]));
    }
    #[test]
    fn no_empty_edges() {
        let v = View { zoom: 2.0, x: 5.0, y: -5.0, ..Default::default() };
        let (p, k) = hold_in(&v, (1920.0, 1080.0), (1920.0, 1080.0));
        assert!((p[0] - 0.25).abs() < 1e-4 && (p[1] + 0.25).abs() < 1e-4 && k == 2.0);
        // an upright phone fills a wide picture: room above and below only
        let v = View { x: 1.0, y: 1.0, ..Default::default() };
        let (p, _) = hold_in(&v, (1080.0, 1920.0), (1920.0, 1080.0));
        assert!(p[0].abs() < 1e-4 && p[1] > 0.3);
        // and turned on its side it fits as it is
        let (p, k) = hold_in(&View { turn: 1, ..v }, (1080.0, 1920.0), (1920.0, 1080.0));
        assert!(p[0].abs() < 1e-3 && p[1].abs() < 1e-3 && (k - 1.0).abs() < 1e-3);
    }
}
