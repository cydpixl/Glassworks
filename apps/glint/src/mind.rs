//! Finds the person (to change what is behind them) and the face (to keep it in the middle). Both run on this PC, with
//! what Windows brings: its face finder, and its engine for models, here MediaPipe's selfie segmentation.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::AI::MachineLearning::*;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::FaceAnalysis::FaceDetector;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
use windows::core::{HSTRING, Interface, Result};

pub struct Seen {
    /// middle, width and height, as parts of the picture
    pub face: Option<[f32; 4]>,
    pub mask: Option<(u32, u32, Vec<u8>)>,
}
struct Job {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
    angle: f32,
    person: bool,
    face: bool,
}
pub struct Mind {
    ask: Sender<Job>,
    pub told: Receiver<Seen>,
    busy: Arc<AtomicBool>,
}
impl Mind {
    pub fn start() -> Mind {
        let ((ask, asked), (tell, told)) = (channel::<Job>(), channel());
        let busy = Arc::new(AtomicBool::new(false));
        let b = busy.clone();
        let _ = std::thread::Builder::new().name("mind".into()).spawn(move || {
            let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
            let (mut net, mut faces) = (None, None);
            let mut last: Vec<f32> = vec![];
            for j in asked {
                let mask = if j.person { net.get_or_insert_with(|| Net::new().ok()).as_ref().and_then(|n| n.mask(&j, &mut last).ok()) } else { None };
                let face = if j.face { faces.get_or_insert_with(|| FaceDetector::CreateAsync().and_then(|a| a.join()).ok()).as_ref().and_then(|f| find(f, &j).ok().flatten()) } else { None };
                b.store(false, Release);
                if tell.send(Seen { face, mask }).is_err() {
                    return;
                }
            }
        });
        Mind { ask, told, busy }
    }
    pub fn busy(&self) -> bool {
        self.busy.load(Acquire)
    }
    /// `angle`: how far the picture will be turned; faces are looked for upright.
    pub fn look(&self, w: u32, h: u32, rgba: Vec<u8>, angle: f32, person: bool, face: bool) {
        self.busy.store(true, Release);
        if self.ask.send(Job { w, h, rgba, angle, person, face }).is_err() {
            self.busy.store(false, Release);
        }
    }
}

const SIDE: usize = 256;
struct Net {
    s: LearningModelSession,
    input: HSTRING,
    output: HSTRING,
    /// colours last
    last: bool,
}
impl Net {
    fn new() -> Result<Net> {
        let s = InMemoryRandomAccessStream::new()?;
        let w = DataWriter::CreateDataWriter(&s)?;
        w.WriteBytes(include_bytes!("../assets/person.onnx"))?;
        w.StoreAsync()?.join()?;
        w.DetachStream()?;
        s.Seek(0)?;
        let m = LearningModel::LoadFromStream(&RandomAccessStreamReference::CreateFromStream(&s)?)?;
        let i = m.InputFeatures()?.GetAt(0)?;
        let last = i.cast::<TensorFeatureDescriptor>()?.Shape()?.GetAt(3)? == 3;
        let (input, output) = (i.Name()?, m.OutputFeatures()?.GetAt(0)?.Name()?);
        // the graphics card if it can, else the processor
        let s = [LearningModelDeviceKind::DirectXHighPerformance, LearningModelDeviceKind::Cpu]
            .into_iter()
            .find_map(|k| {
                let n = Net { s: LearningModelSession::CreateFromModelOnDevice(&m, &LearningModelDevice::Create(k).ok()?).ok()?, input: input.clone(), output: output.clone(), last };
                n.run(&vec![0.5; SIDE * SIDE * 3]).ok().map(|_| n)
            })
            .ok_or(windows::Win32::Foundation::E_FAIL)?;
        Ok(s)
    }
    fn run(&self, x: &[f32]) -> Result<Vec<f32>> {
        let n = SIDE as i64;
        let shape = if self.last { [1, n, n, 3] } else { [1, 3, n, n] };
        let b = LearningModelBinding::CreateFromSession(&self.s)?;
        b.Bind(&self.input, &TensorFloat::CreateFromShapeArrayAndDataArray(&shape, x)?)?;
        let r = self.s.Evaluate(&b, &HSTRING::new())?;
        let v = r.Outputs()?.Lookup(&self.output)?.cast::<TensorFloat>()?.GetAsVectorView()?;
        let mut o = vec![0f32; v.Size()? as usize];
        v.GetMany(0, &mut o)?;
        Ok(o)
    }
    fn mask(&self, j: &Job, before: &mut Vec<f32>) -> Result<(u32, u32, Vec<u8>)> {
        // the model wants people upright
        let q = quarter(j.angle);
        let (w, h) = (j.w as usize, j.h as usize);
        let at = |x: usize, y: usize| {
            let (u, v) = ((x as f32 + 0.5) / SIDE as f32, (y as f32 + 0.5) / SIDE as f32);
            let (u, v) = back(q, u, v);
            ((v * h as f32) as usize).min(h - 1) * w + ((u * w as f32) as usize).min(w - 1)
        };
        let mut x = vec![0f32; SIDE * SIDE * 3];
        for i in 0..SIDE * SIDE {
            let p = &j.rgba[at(i % SIDE, i / SIDE) * 4..][..3];
            for c in 0..3 {
                x[if self.last { i * 3 + c } else { c * SIDE * SIDE + i }] = p[c] as f32 / 255.0;
            }
        }
        let o = self.run(&x)?;
        if o.len() < SIDE * SIDE {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        // two in a row are mixed where they agree: edges tremble less, and moves are still followed
        if before.len() == SIDE * SIDE {
            before.iter_mut().zip(&o).for_each(|(b, o)| *b += (o - *b) * (0.45 + 2.0 * (o - *b).abs()).min(1.0));
        } else {
            *before = o[..SIDE * SIDE].to_vec();
        }
        // back the way the phone holds it
        let mut m = vec![0u8; SIDE * SIDE];
        for (i, m) in m.iter_mut().enumerate() {
            let (u, v) = forth(q, ((i % SIDE) as f32 + 0.5) / SIDE as f32, ((i / SIDE) as f32 + 0.5) / SIDE as f32);
            let k = ((v * SIDE as f32) as usize).min(SIDE - 1) * SIDE + ((u * SIDE as f32) as usize).min(SIDE - 1);
            *m = (before[k].clamp(0.0, 1.0) * 255.0) as u8;
        }
        Ok((SIDE as u32, SIDE as u32, m))
    }
}
fn quarter(angle: f32) -> i32 {
    (angle.to_degrees() / 90.0).round().rem_euclid(4.0) as i32
}
/// From a place in the upright picture to the same one in the phone's.
fn back(q: i32, u: f32, v: f32) -> (f32, f32) {
    match q {
        0 => (u, v),
        1 => (v, 1.0 - u),
        2 => (1.0 - u, 1.0 - v),
        _ => (1.0 - v, u),
    }
}
fn forth(q: i32, u: f32, v: f32) -> (f32, f32) {
    back((4 - q) % 4, u, v)
}
fn find(f: &FaceDetector, j: &Job) -> Result<Option<[f32; 4]>> {
    let q = quarter(j.angle);
    let (w, h) = (j.w as usize, j.h as usize);
    let (uw, uh) = if q % 2 == 0 { (w, h) } else { (h, w) };
    let mut g = vec![0u8; uw * uh];
    for (i, g) in g.iter_mut().enumerate() {
        let (u, v) = back(q, ((i % uw) as f32 + 0.5) / uw as f32, ((i / uw) as f32 + 0.5) / uh as f32);
        let p = &j.rgba[(((v * h as f32) as usize).min(h - 1) * w + ((u * w as f32) as usize).min(w - 1)) * 4..][..3];
        *g = ((p[0] as u32 * 54 + p[1] as u32 * 183 + p[2] as u32 * 19) >> 8) as u8;
    }
    let d = DataWriter::new()?;
    d.WriteBytes(&g)?;
    let b = SoftwareBitmap::CreateCopyFromBuffer(&d.DetachBuffer()?, BitmapPixelFormat::Gray8, uw as i32, uh as i32)?;
    let all = f.DetectFacesAsync(&b)?.join()?;
    let mut best: Option<[f32; 4]> = None;
    for i in 0..all.Size()? {
        let r = all.GetAt(i)?.FaceBox()?;
        let (fw, fh) = (r.Width as f32 / uw as f32, r.Height as f32 / uh as f32);
        // the nearest one is meant
        if best.is_none_or(|b| fw * fh > b[2] * b[3]) {
            let (x, y) = back(q, (r.X as f32 / uw as f32) + fw / 2.0, (r.Y as f32 / uh as f32) + fh / 2.0);
            best = Some(if q % 2 == 0 { [x, y, fw, fh] } else { [x, y, fh, fw] });
        }
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn there_and_back() {
        for q in 0..4 {
            let (u, v) = back(q, 0.2, 0.7);
            let (u, v) = forth(q, u, v);
            assert!((u - 0.2).abs() < 1e-6 && (v - 0.7).abs() < 1e-6);
        }
    }
    #[test]
    fn the_model_runs() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let n = Net::new().expect("Windows can load the model");
        let t = std::time::Instant::now();
        let j = Job { w: 256, h: 144, rgba: vec![128; 256 * 144 * 4], angle: 0.0, person: true, face: false };
        let mut v = vec![];
        for _ in 0..20 {
            n.mask(&j, &mut v).unwrap();
        }
        eprintln!("a mask in {:?}", t.elapsed() / 20);
        // a grey wall is nobody
        assert!(v.iter().sum::<f32>() / (v.len() as f32) < 0.2);
    }
}
