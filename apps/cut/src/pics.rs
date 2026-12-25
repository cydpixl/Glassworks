//! Opening picture files of every kind Windows knows, the right way up and in the right colours.
use crate::shot::Img;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::StrCmpLogicalW;
use windows::core::{Interface, PCWSTR, w};

pub const KINDS: [&str; 17] = ["png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "dib", "tif", "tiff", "ico", "heic", "heif", "avif", "jxr", "wdp", "dds"];
/// The largest side the graphics card takes.
const MOST: u32 = 16384;

pub struct Pic {
    /// one, or several for a moving picture, each with how long it stays, in seconds
    pub frames: Vec<(Arc<Img>, f32)>,
    /// size in the file; larger than the frames only for enormous pictures
    pub w: u32,
    pub h: u32,
}
pub fn is_picture(p: &Path) -> bool {
    p.extension().is_some_and(|e| KINDS.contains(&e.to_string_lossy().to_lowercase().as_str()))
}
/// The pictures beside this one, in the order File Explorer shows names.
pub fn beside(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = p.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| is_picture(p)).collect();
    if !v.iter().any(|x| x == p) {
        v.push(p.to_path_buf());
    }
    let mut k: Vec<(Vec<u16>, PathBuf)> = v.into_iter().map(|p| (crate::sys::wide(&p.file_name().unwrap_or_default().to_string_lossy()), p)).collect();
    k.sort_by(|a, b| unsafe { StrCmpLogicalW(PCWSTR(a.0.as_ptr()), PCWSTR(b.0.as_ptr())) }.cmp(&0));
    k.into_iter().map(|x| x.1).collect()
}
fn wic() -> Result<IWICImagingFactory, String> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message()) }
}
fn frame(f: &IWICImagingFactory, p: &Path) -> Result<(IWICBitmapFrameDecode, u8), String> {
    unsafe {
        let e = |e: windows::core::Error| match e.code().0 as u32 {
            0x88982F50 | 0x88982F8B => "Windows has no reader for this kind of picture".to_string(),
            0x80070002 | 0x80070003 => "This picture was moved or deleted".into(),
            0x80070005 => "Windows does not let Cut read this file".into(),
            _ => "This picture is damaged, or not a picture".into(),
        };
        let name = crate::sys::wide(&p.to_string_lossy());
        let d = f.CreateDecoderFromFilename(PCWSTR(name.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).map_err(e)?;
        // an icon holds several sizes: take the largest
        let mut best = (0, 0);
        if d.GetContainerFormat().is_ok_and(|g| g == GUID_ContainerFormatIco) {
            for i in 0..d.GetFrameCount().unwrap_or(1) {
                let (mut w, mut h) = (0, 0);
                if d.GetFrame(i).is_ok_and(|x| x.GetSize(&mut w, &mut h).is_ok()) && w * h > best.1 {
                    best = (i, w * h);
                }
            }
        }
        let x = d.GetFrame(best.0).map_err(e)?;
        let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        // phones store "turn me" beside the pixels; the HEIF reader has already done it
        let turn = if matches!(ext.as_str(), "heic" | "heif" | "avif") {
            1
        } else {
            x.GetMetadataQueryReader()
                .ok()
                .and_then(|m| {
                    let mut v = PROPVARIANT::default();
                    m.GetMetadataByName(w!("System.Photo.Orientation"), &mut v).ok()?;
                    u16::try_from(&v).ok()
                })
                .unwrap_or(1) as u8
        };
        Ok((x, turn))
    }
}
/// Width and height as shown, without reading the whole file.
pub fn size(p: &Path) -> Option<(u32, u32)> {
    let (f, turn) = frame(&wic().ok()?, p).ok()?;
    let (mut w, mut h) = (0, 0);
    unsafe { f.GetSize(&mut w, &mut h).ok()? };
    Some(if turn >= 5 { (h, w) } else { (w, h) })
}
/// Reads a picture, no larger than `most` on its longer side.
fn still(p: &Path, most: u32) -> Result<(Img, u32, u32), String> {
    let f = wic()?;
    let (x, turn) = frame(&f, p)?;
    unsafe {
        let bad = |_| "This picture is damaged".to_string();
        let (mut w, mut h) = (0, 0);
        x.GetSize(&mut w, &mut h).map_err(bad)?;
        if w == 0 || h == 0 {
            return Err("This picture is empty".into());
        }
        let mut s: IWICBitmapSource = x.cast().map_err(bad)?;
        let k = (most as f64 / w.max(h) as f64).min(1.0);
        let (tw, th) = (((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1));
        if k < 1.0 {
            let c = f.CreateBitmapScaler().map_err(bad)?;
            c.Initialize(&s, tw, th, WICBitmapInterpolationModeFant).map_err(bad)?;
            s = c.cast().map_err(bad)?;
        }
        if let Some(c) = in_srgb(&f, &x, &s) {
            s = c;
        }
        let c = f.CreateFormatConverter().map_err(bad)?;
        c.Initialize(&s, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(bad)?;
        let mut px = vec![0u8; tw as usize * th as usize * 4];
        c.CopyPixels(std::ptr::null(), tw * 4, &mut px).map_err(bad)?;
        let i = Img { w: tw as usize, h: th as usize, px }.turned(turn);
        Ok((i, if turn >= 5 { h } else { w }, if turn >= 5 { w } else { h }))
    }
}
/// Phones save in wider colours than most programs expect; without this they look washed out.
unsafe fn in_srgb(f: &IWICImagingFactory, x: &IWICBitmapFrameDecode, s: &IWICBitmapSource) -> Option<IWICBitmapSource> {
    unsafe {
        let from = f.CreateColorContext().ok()?;
        let mut n = 0;
        x.GetColorContexts(&mut [Some(from.clone())], &mut n).ok()?;
        if n == 0 || from.GetType().ok()? != WICColorContextProfile {
            return None;
        }
        let to = f.CreateColorContext().ok()?;
        to.InitializeFromExifColorSpace(1).ok()?;
        let t = f.CreateColorTransformer().ok()?;
        t.Initialize(s, &from, &to, &GUID_WICPixelFormat32bppBGRA).ok()?;
        t.cast().ok()
    }
}
pub fn small(p: &Path, most: u32) -> Option<Img> {
    still(p, most).ok().map(|x| x.0)
}
/// The frames of a GIF or WebP that moves, as long as they fit in a sensible amount of memory.
fn moving(p: &Path) -> Option<Pic> {
    use image::AnimationDecoder;
    let ext = p.extension()?.to_string_lossy().to_lowercase();
    if ext != "gif" && ext != "webp" {
        return None;
    }
    let r = std::io::BufReader::new(std::fs::File::open(p).ok()?);
    let all = if ext == "gif" {
        image::codecs::gif::GifDecoder::new(r).ok()?.into_frames()
    } else {
        let d = image::codecs::webp::WebPDecoder::new(r).ok()?;
        if !d.has_animation() {
            return None;
        }
        d.into_frames()
    };
    let (mut v, mut bytes) = (vec![], 0);
    for f in all {
        let Ok(f) = f else { break };
        let (a, b) = f.delay().numer_denom_ms();
        let s = a as f32 / b.max(1) as f32 / 1000.0;
        let i = f.into_buffer();
        let (w, h) = (i.width() as usize, i.height() as usize);
        let mut px = i.into_raw();
        px.chunks_exact_mut(4).for_each(|c| c.swap(0, 2));
        bytes += px.len();
        // browsers treat "no delay" as a tenth of a second
        v.push((Arc::new(Img { w, h, px }), if s < 0.015 { 0.1 } else { s }));
        if bytes > 700 << 20 {
            break;
        }
    }
    let (w, h) = (v.first()?.0.w as u32, v.first()?.0.h as u32);
    (v.len() > 1).then_some(Pic { frames: v, w, h })
}
pub fn open(p: &Path) -> Result<Pic, String> {
    if let Some(m) = moving(p) {
        return Ok(m);
    }
    let (i, w, h) = still(p, MOST)?;
    Ok(Pic { frames: vec![(Arc::new(i), 0.0)], w, h })
}
impl Img {
    /// Turned and mirrored by the number cameras write: 1 as it is, 6 a quarter to the right, and so on.
    pub fn turned(self, how: u8) -> Img {
        if !(2..=8).contains(&how) {
            return self;
        }
        let (w, h) = (self.w, self.h);
        let (nw, nh) = if how >= 5 { (h, w) } else { (w, h) };
        let mut px = vec![0u8; w * h * 4];
        for (y, row) in px.chunks_exact_mut(nw * 4).enumerate() {
            for (x, to) in row.chunks_exact_mut(4).enumerate() {
                let (sx, sy) = match how {
                    2 => (w - 1 - x, y),
                    3 => (w - 1 - x, h - 1 - y),
                    4 => (x, h - 1 - y),
                    5 => (y, x),
                    6 => (y, h - 1 - x),
                    7 => (w - 1 - y, h - 1 - x),
                    _ => (w - 1 - y, x),
                };
                let i = (sy * w + sx) * 4;
                to.copy_from_slice(&self.px[i..i + 4]);
            }
        }
        Img { w: nw, h: nh, px }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn tiny() -> Img {
        // a b
        // c d
        // e f
        Img { w: 2, h: 3, px: b"abcdef".iter().flat_map(|c| [*c; 4]).collect() }
    }
    fn seen(i: &Img) -> (usize, String) {
        (i.w, i.px.chunks_exact(4).map(|c| c[0] as char).collect())
    }
    #[test]
    fn turns() {
        assert_eq!(seen(&tiny().turned(1)), (2, "abcdef".into()));
        assert_eq!(seen(&tiny().turned(3)), (2, "fedcba".into()));
        assert_eq!(seen(&tiny().turned(6)), (3, "ecafdb".into()));
        assert_eq!(seen(&tiny().turned(8)), (3, "bdface".into()));
        assert_eq!(seen(&tiny().turned(5)), (3, "acebdf".into()));
        assert_eq!(seen(&tiny().turned(7)), (3, "fdbeca".into()));
    }
}
