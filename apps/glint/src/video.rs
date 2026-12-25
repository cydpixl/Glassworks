//! H.264 from the phone into pictures. The processor does it: some graphics cards take many times longer, and fall
//! further and further behind.
use std::mem::ManuallyDrop;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::core::Result;

pub fn device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut last = Err(E_FAIL.into());
    for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let (mut d, mut c) = (None, None);
        last = unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c)) };
        if let (Ok(()), Some(d), Some(c)) = (&last, d, c) {
            return Ok((d, c));
        }
    }
    Err(last.unwrap_err())
}

/// One decoded picture, still where the decoder put it.
pub struct Shot<'a> {
    pub nv12: &'a [u8],
    /// bytes in a line
    pub pitch: usize,
    /// without the lines the codec adds to come out even
    pub w: u32,
    pub h: u32,
    /// the whole surface
    pub full: (u32, u32),
    pub hd: bool,
    pub full_range: bool,
}
pub struct Decoder {
    t: IMFTransform,
    size: (u32, u32, u32, u32),
    hd: Option<bool>,
    full_range: bool,
    own: bool,
    need: u32,
    clock: i64,
}
impl Decoder {
    pub fn new() -> Result<Decoder> {
        unsafe {
            let t: IMFTransform = CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)?;
            let a = t.GetAttributes()?;
            // each picture as soon as it is there
            let _ = a.SetUINT32(&MF_LOW_LATENCY, 1);
            let i = MFCreateMediaType()?;
            i.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            i.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            i.SetUINT64(&MF_MT_FRAME_SIZE, 1920 << 32 | 1080)?;
            i.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_MixedInterlaceOrProgressive.0 as u32)?;
            t.SetInputType(0, &i, 0)?;
            let mut me = Decoder { t, size: (0, 0, 0, 0), hd: None, full_range: false, own: false, need: 0, clock: 0 };
            me.agree()?;
            me.t.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            me.t.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(me)
        }
    }
    unsafe fn agree(&mut self) -> Result<()> {
        unsafe {
            let o = (0..).map_while(|i| self.t.GetOutputAvailableType(0, i).ok()).find(|t| t.GetGUID(&MF_MT_SUBTYPE).is_ok_and(|g| g == MFVideoFormat_NV12)).ok_or(MF_E_INVALIDMEDIATYPE)?;
            self.t.SetOutputType(0, &o, 0)?;
            let s = o.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (fw, fh) = ((s >> 32) as u32, s as u32);
            let mut area = MFVideoArea::default();
            let b = std::slice::from_raw_parts_mut(&mut area as *mut _ as *mut u8, size_of::<MFVideoArea>());
            let (w, h) = match o.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, b, None) {
                Ok(()) if area.Area.cx > 0 && area.Area.cy > 0 => (area.Area.cx as u32, area.Area.cy as u32),
                _ => (fw, fh),
            };
            self.size = (w.min(fw), h.min(fh), fw, fh);
            self.hd = o.GetUINT32(&MF_MT_YUV_MATRIX).ok().map(|m| m != MFVideoTransferMatrix_BT601.0 as u32);
            self.full_range = o.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).is_ok_and(|r| r == MFNominalRange_0_255.0 as u32);
            let i = self.t.GetOutputStreamInfo(0)?;
            self.own = i.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32 != 0;
            self.need = i.cbSize;
            Ok(())
        }
    }
    /// Takes one coded picture; `show` gets what comes out, usually that same one.
    pub fn feed(&mut self, data: &[u8], mut show: impl FnMut(Shot)) -> Result<()> {
        unsafe {
            let b = MFCreateMemoryBuffer(data.len() as u32)?;
            let mut p = std::ptr::null_mut();
            b.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            b.Unlock()?;
            b.SetCurrentLength(data.len() as u32)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&b)?;
            self.clock += 166_667;
            s.SetSampleTime(self.clock)?;
            for _ in 0..4 {
                match self.t.ProcessInput(0, &s, 0) {
                    Err(e) if e.code() == MF_E_NOTACCEPTING => self.drain(&mut show)?,
                    r => {
                        r?;
                        break;
                    }
                }
            }
            self.drain(&mut show)
        }
    }
    unsafe fn drain(&mut self, show: &mut impl FnMut(Shot)) -> Result<()> {
        unsafe {
            loop {
                let mut o = MFT_OUTPUT_DATA_BUFFER::default();
                if !self.own {
                    let s = MFCreateSample()?;
                    s.AddBuffer(&MFCreateMemoryBuffer(self.need.max(self.size.2 * self.size.3 * 3 / 2))?)?;
                    o.pSample = ManuallyDrop::new(Some(s));
                }
                let mut status = 0;
                let mut os = [o];
                let r = self.t.ProcessOutput(0, &mut os, &mut status);
                let [o] = os;
                let sample = ManuallyDrop::into_inner(o.pSample);
                drop(ManuallyDrop::into_inner(o.pEvents));
                match r {
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        self.agree()?;
                        continue;
                    }
                    r => r?,
                }
                let Some(s) = sample else { continue };
                let (w, h, fw, fh) = self.size;
                let b = s.ConvertToContiguousBuffer()?;
                let (mut p, mut l) = (std::ptr::null_mut(), 0);
                b.Lock(&mut p, None, Some(&mut l))?;
                if l >= fw * fh * 3 / 2 {
                    show(Shot { nv12: std::slice::from_raw_parts(p, l as usize), pitch: fw as usize, w, h, full: (fw, fh), hd: self.hd.unwrap_or(w.min(h) >= 720), full_range: self.full_range });
                }
                b.Unlock()?;
            }
        }
    }
}

pub fn texture(d: &ID3D11Device, w: u32, h: u32, f: DXGI_FORMAT, bind: D3D11_BIND_FLAG, read: bool) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: f,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: if read { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT },
        BindFlags: bind.0 as u32,
        CPUAccessFlags: if read { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
        MiscFlags: 0,
    };
    let mut t = None;
    unsafe { d.CreateTexture2D(&desc, None, Some(&mut t))? };
    t.ok_or(E_FAIL.into())
}
