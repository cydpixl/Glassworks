//! The graphics card: surfaces to draw on, the glass shader and the ribbon behind everything.
use crate::gfx::R;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, Result};

const FMT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
pub const MAX_DROPS: usize = 24;

#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct GlassData {
    pub clip: [f32; 4],
    pub res: [f32; 2],
    pub n: f32,
    pub k: f32,
    pub bevel: f32,
    pub thick: f32,
    pub blur: f32,
    pub calm: f32,
    pub alpha: f32,
    pub time: f32,
    pub ppp: f32,
    pub ink: f32,
    pub shadow: f32,
    pub wet: f32,
    pub mouse: [f32; 2],
    pub tint: [f32; 4],
    pub s: [[f32; 4]; MAX_DROPS],
    pub p: [[f32; 4]; MAX_DROPS],
}
#[repr(C, align(16))]
#[derive(Clone, Copy, PartialEq)]
pub struct RoomData {
    pub clip: [f32; 4],
    pub res: [f32; 2],
    pub time: f32,
    pub level: f32,
    pub c0: [f32; 3],
    pub dark: f32,
    pub c1: [f32; 3],
    pub show: f32,
    pub c2: [f32; 3],
    pub kind: f32,
    pub glow: [f32; 3],
    pub react: f32,
    pub glow2: [f32; 3],
    pub round: f32,
    pub light: [f32; 3],
    pub pad: f32,
    pub at: [f32; 2],
    pub off: [f32; 2],
    pub rings: [[f32; 4]; 10],
}
pub struct Gpu {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    pub d2: ID2D1Device,
    vs: ID3D11VertexShader,
    glass: ID3D11PixelShader,
    ribbon: ID3D11PixelShader,
    over: ID3D11BlendState,
    clip: ID3D11RasterizerState,
    smp: ID3D11SamplerState,
    cb: ID3D11Buffer,
    cb_room: ID3D11Buffer,
}
/// A picture on the card that can be drawn into.
pub struct Target {
    pub tex: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    srv: Option<ID3D11ShaderResourceView>,
    pub w: u32,
    pub h: u32,
}
fn made<T>(o: Option<T>) -> Result<T> {
    o.ok_or_else(|| E_FAIL.into())
}
impl Gpu {
    pub fn new(factory: &ID2D1Factory1) -> Result<Gpu> {
        unsafe {
            let mut got = None;
            // the graphics card, or Windows' own software one if there is none
            for t in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                let (mut dev, mut ctx) = (None, None);
                if D3D11CreateDevice(None, t, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx)).is_ok() {
                    got = dev.zip(ctx);
                    break;
                }
            }
            let (dev, ctx) = made(got)?;
            let dx: IDXGIDevice1 = dev.cast()?;
            let _ = dx.SetMaximumFrameLatency(1);
            let d2 = factory.CreateDevice(&dx)?;
            let (mut vs, mut glass, mut ribbon) = (None, None, None);
            dev.CreateVertexShader(include_bytes!(concat!(env!("OUT_DIR"), "/quad.cso")), None, Some(&mut vs))?;
            dev.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/glass.cso")), None, Some(&mut glass))?;
            dev.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/ribbon.cso")), None, Some(&mut ribbon))?;
            let mut b = D3D11_BLEND_DESC::default();
            b.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: 15,
            };
            let (mut over, mut clip, mut smp, mut cb, mut cb_room) = (None, None, None, None, None);
            dev.CreateBlendState(&b, Some(&mut over))?;
            dev.CreateRasterizerState(&D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, ScissorEnable: true.into(), DepthClipEnable: true.into(), ..Default::default() }, Some(&mut clip))?;
            dev.CreateSamplerState(
                &D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP, AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ..Default::default() },
                Some(&mut smp),
            )?;
            let buf = |n: usize, to: &mut Option<ID3D11Buffer>| dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: n as u32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(to));
            buf(size_of::<GlassData>(), &mut cb)?;
            buf(size_of::<RoomData>(), &mut cb_room)?;
            Ok(Gpu { d2, vs: made(vs)?, glass: made(glass)?, ribbon: made(ribbon)?, over: made(over)?, clip: made(clip)?, smp: made(smp)?, cb: made(cb)?, cb_room: made(cb_room)?, dev, ctx })
        }
    }
    /// Lets go of everything still bound or waiting, so a window can close cleanly.
    pub fn rest(&self) {
        unsafe {
            self.ctx.ClearState();
            self.ctx.Flush();
        }
    }
    pub fn alive(&self) -> bool {
        unsafe { self.dev.GetDeviceRemovedReason().is_ok() }
    }
    pub fn swap(&self, hwnd: HWND, w: u32, h: u32) -> Result<IDXGISwapChain1> {
        unsafe {
            let f: IDXGIFactory2 = self.dev.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let d = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: FMT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_NONE,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                ..Default::default()
            };
            let s = f.CreateSwapChainForHwnd(&self.dev, hwnd, &d, None, None)?;
            let _ = f.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
            Ok(s)
        }
    }
    fn view(&self, tex: ID3D11Texture2D, w: u32, h: u32, read: bool) -> Result<Target> {
        unsafe {
            let (mut rtv, mut srv) = (None, None);
            self.dev.CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
            if read {
                self.dev.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
            }
            Ok(Target { rtv: made(rtv)?, srv, tex, w, h })
        }
    }
    pub fn front(&self, s: &IDXGISwapChain1, w: u32, h: u32) -> Result<Target> {
        self.view(unsafe { s.GetBuffer(0)? }, w, h, false)
    }
    /// `mips` keeps ever softer copies too: that is what the glass looks through.
    pub fn target(&self, w: u32, h: u32, mips: bool) -> Result<Target> {
        unsafe {
            let mut t = None;
            let d = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: if mips { 0 } else { 1 },
                ArraySize: 1,
                Format: FMT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                MiscFlags: if mips { D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32 } else { 0 },
                ..Default::default()
            };
            self.dev.CreateTexture2D(&d, None, Some(&mut t))?;
            self.view(made(t)?, w, h, mips)
        }
    }
    pub fn bitmap(&self, dc: &ID2D1DeviceContext, t: &Target, solid: bool) -> Result<ID2D1Bitmap1> {
        unsafe {
            let p = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: FMT, alphaMode: if solid { D2D1_ALPHA_MODE_IGNORE } else { D2D1_ALPHA_MODE_PREMULTIPLIED } },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            dc.CreateBitmapFromDxgiSurface(&t.tex.cast::<IDXGISurface>()?, Some(&p))
        }
    }
    unsafe fn draw<T>(&self, to: &Target, ps: &ID3D11PixelShader, cb: &ID3D11Buffer, data: &T, scissor: RECT, blend: bool, from: Option<&Target>) {
        unsafe {
            let c = &self.ctx;
            c.UpdateSubresource(cb, 0, None, data as *const T as _, 0, 0);
            c.OMSetRenderTargets(Some(&[Some(to.rtv.clone())]), None);
            c.OMSetBlendState(if blend { Some(&self.over) } else { None }, None, u32::MAX);
            c.OMSetDepthStencilState(None, 0);
            c.RSSetState(&self.clip);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: to.w as f32, Height: to.h as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
            c.RSSetScissorRects(Some(&[scissor]));
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.VSSetShader(&self.vs, None);
            c.GSSetShader(None, None);
            c.PSSetShader(ps, None);
            c.VSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            c.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.smp.clone())]));
            c.PSSetShaderResources(0, Some(&[from.and_then(|f| f.srv.clone())]));
            c.Draw(4, 0);
            c.PSSetShaderResources(0, Some(&[None]));
            c.OMSetRenderTargets(None, None);
        }
    }
    pub fn room(&self, to: &Target, d: &RoomData) {
        unsafe { self.draw(to, &self.ribbon, &self.cb_room, d, RECT { left: 0, top: 0, right: to.w as i32, bottom: to.h as i32 }, false, None) }
    }
    /// The same in a small rounded window over what is there.
    pub fn tile(&self, to: &Target, d: &RoomData, s: R) {
        unsafe { self.draw(to, &self.ribbon, &self.cb_room, d, RECT { left: s.l as i32, top: s.t as i32, right: s.r.ceil() as i32, bottom: s.b.ceil() as i32 }, true, None) }
    }
    pub fn copy(&self, from: &Target, to: &Target) {
        unsafe { self.ctx.CopyResource(&to.tex, &from.tex) }
    }
    /// Copies what is behind the glass and softens it. All of it, every time: the soft copies reach far beyond the glass,
    /// and copying only the part around it left scraps of other panels there, which flickered.
    pub fn behind(&self, from: &Target, to: &Target) {
        unsafe {
            self.ctx.CopySubresourceRegion(&to.tex, 0, 0, 0, 0, &from.tex, 0, None);
            if let Some(s) = &to.srv {
                self.ctx.GenerateMips(s);
            }
        }
    }
    pub fn glass(&self, to: &Target, copy: &Target, d: &GlassData, scissor: R) {
        let s = scissor.clip(R { l: 0.0, t: 0.0, r: to.w as f32, b: to.h as f32 });
        unsafe { self.draw(to, &self.glass, &self.cb, d, RECT { left: s.l as i32, top: s.t as i32, right: s.r.ceil() as i32, bottom: s.b.ceil() as i32 }, true, Some(copy)) }
    }
    /// Copies pixels back from the card. `lvl` picks one of the softer copies.
    pub fn read(&self, t: &Target, lvl: u32, a: R) -> Result<(usize, usize, Vec<u8>)> {
        unsafe {
            let (lw, lh) = ((t.w >> lvl).max(1), (t.h >> lvl).max(1));
            let x0 = (a.l.max(0.0) as u32).min(lw - 1);
            let y0 = (a.t.max(0.0) as u32).min(lh - 1);
            let x1 = (a.r.max(0.0).ceil() as u32).clamp(x0 + 1, lw);
            let y1 = (a.b.max(0.0).ceil() as u32).clamp(y0 + 1, lh);
            let (w, h) = (x1 - x0, y1 - y0);
            let mut s = None;
            let d = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: FMT, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_STAGING, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..Default::default() };
            self.dev.CreateTexture2D(&d, None, Some(&mut s))?;
            let s = made(s)?;
            self.ctx.CopySubresourceRegion(&s, 0, 0, 0, 0, &t.tex, lvl, Some(&D3D11_BOX { left: x0, top: y0, front: 0, right: x1, bottom: y1, back: 1 }));
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&s, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let mut px = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as usize {
                px.extend_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w as usize * 4));
            }
            self.ctx.Unmap(&s, 0);
            Ok((w as usize, h as usize, px))
        }
    }
}
