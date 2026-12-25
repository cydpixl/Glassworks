//! Records what the webcam shows to an MP4, with the PC's microphone if wanted.
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Instant;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::core::{HSTRING, Result};

enum Bit {
    Picture(Vec<u8>, i64),
    Sound(Vec<u8>, i64),
}
pub struct Tape {
    to: Option<SyncSender<Bit>>,
    size: (u32, u32),
    began: Instant,
    work: Option<std::thread::JoinHandle<Result<()>>>,
    ears: Option<std::thread::JoinHandle<()>>,
    over: Arc<AtomicBool>,
    path: PathBuf,
}
const RATE: u32 = 48000;

fn video_type(sub: &windows::core::GUID, (w, h): (u32, u32)) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, (w as u64) << 32 | h as u64)?;
        t.SetUINT64(&MF_MT_FRAME_RATE, 60 << 32 | 1)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(t)
    }
}
fn sound_type(sub: &windows::core::GUID, bytes: u32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes)?;
        if *sub == MFAudioFormat_PCM {
            t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        }
        Ok(t)
    }
}
fn writer(path: &std::path::Path, size: (u32, u32), sound: bool) -> Result<(IMFSinkWriter, u32, Option<u32>)> {
    unsafe {
        let mut a = None;
        MFCreateAttributes(&mut a, 2)?;
        if let Some(a) = &a {
            a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        }
        let w = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, a.as_ref())?;
        let o = video_type(&MFVideoFormat_H264, size)?;
        // about 16 Mbit a second for full HD
        o.SetUINT32(&MF_MT_AVG_BITRATE, (size.0 * size.1 * 8).clamp(4_000_000, 50_000_000))?;
        let _ = o.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32);
        let v = w.AddStream(&o)?;
        w.SetInputMediaType(v, &video_type(&MFVideoFormat_NV12, size)?, None)?;
        let s = if sound {
            let s = w.AddStream(&sound_type(&MFAudioFormat_AAC, 24000)?)?;
            w.SetInputMediaType(s, &sound_type(&MFAudioFormat_PCM, RATE * 4)?, None)?;
            Some(s)
        } else {
            None
        };
        w.BeginWriting()?;
        Ok((w, v, s))
    }
}
unsafe fn give(w: &IMFSinkWriter, i: u32, data: &[u8], at: i64, long: i64) -> Result<()> {
    unsafe {
        let b = MFCreateMemoryBuffer(data.len() as u32)?;
        let mut p = std::ptr::null_mut();
        b.Lock(&mut p, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        b.Unlock()?;
        b.SetCurrentLength(data.len() as u32)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&b)?;
        s.SetSampleTime(at)?;
        s.SetSampleDuration(long)?;
        w.WriteSample(i, &s)
    }
}
impl Tape {
    pub fn start(path: PathBuf, size: (u32, u32), sound: bool) -> std::result::Result<Tape, String> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let began = Instant::now();
        let over = Arc::new(AtomicBool::new(false));
        let mic = if sound { Mic::open().ok() } else { None };
        let has = mic.is_some();
        // a second's worth may wait, then pictures are left out rather than holding up the webcam
        let (to, from) = sync_channel::<Bit>(24);
        let (ready, is) = std::sync::mpsc::channel();
        let p = path.clone();
        let work = std::thread::spawn(move || -> Result<()> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let (w, v, s) = match writer(&p, size, has) {
                    Ok(w) => w,
                    Err(e) => {
                        let _ = ready.send(Err(e.message()));
                        return Err(e);
                    }
                };
                let _ = ready.send(Ok(()));
                for b in from {
                    match (b, s) {
                        (Bit::Picture(d, t), _) => give(&w, v, &d, t, 166_667)?,
                        (Bit::Sound(d, t), Some(s)) => give(&w, s, &d, t, d.len() as i64 * 10_000_000 / (RATE as i64 * 4))?,
                        _ => {}
                    }
                }
                w.Finalize()
            }
        });
        is.recv().map_err(|_| "The recorder did not start".to_string())??;
        let ears = mic.map(|m| {
            let (to, over) = (to.clone(), over.clone());
            std::thread::spawn(move || m.listen(began, &over, |d, t| to.send(Bit::Sound(d, t)).is_ok()))
        });
        Ok(Tape { to: Some(to), size, began, work: Some(work), ears, over, path })
    }
    pub fn picture(&mut self, nv12: &[u8], size: (u32, u32)) {
        // a film cannot change its size half-way
        if size == self.size
            && let Some(t) = &self.to
        {
            let _ = t.try_send(Bit::Picture(nv12.to_vec(), (self.began.elapsed().as_nanos() / 100) as i64));
        }
    }
    pub fn finish(mut self) -> std::result::Result<PathBuf, String> {
        self.over.store(true, Release);
        self.to = None;
        if let Some(e) = self.ears.take() {
            let _ = e.join();
        }
        match self.work.take().map(|w| w.join()) {
            Some(Ok(Ok(()))) => Ok(self.path),
            Some(Ok(Err(e))) => Err(e.message()),
            _ => Err("The recording could not be finished".into()),
        }
    }
}

/// The microphone Windows uses for calls.
struct Mic(IAudioClient, IAudioCaptureClient);
unsafe impl Send for Mic {}
impl Mic {
    fn open() -> Result<Mic> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let c: IAudioClient = e.GetDefaultAudioEndpoint(eCapture, eCommunications)?.Activate(CLSCTX_ALL, None)?;
            let f = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 2, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 4, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };
            c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 2_000_000, 0, &f, None)?;
            let g = c.GetService()?;
            c.Start()?;
            Ok(Mic(c, g))
        }
    }
    fn listen(self, began: Instant, over: &AtomicBool, mut give: impl FnMut(Vec<u8>, i64) -> bool) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut at: Option<i64> = None;
            while !over.load(Acquire) {
                std::thread::sleep(std::time::Duration::from_millis(15));
                while self.1.GetNextPacketSize().unwrap_or(0) > 0 {
                    let (mut p, mut n, mut f) = (std::ptr::null_mut(), 0, 0);
                    if self.1.GetBuffer(&mut p, &mut n, &mut f, None, None).is_err() {
                        return;
                    }
                    let mut d = vec![0u8; n as usize * 4];
                    if f & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 {
                        std::ptr::copy_nonoverlapping(p, d.as_mut_ptr(), d.len());
                    }
                    let _ = self.1.ReleaseBuffer(n);
                    let long = n as i64 * 10_000_000 / RATE as i64;
                    let now = (began.elapsed().as_nanos() / 100) as i64 - long;
                    // one unbroken line, unless the microphone paused
                    let t = at.filter(|a| (a - now).abs() < 1_500_000).unwrap_or(now.max(0));
                    at = Some(t + long);
                    if !give(d, t) {
                        return;
                    }
                }
            }
            let _ = self.0.Stop();
        }
    }
}
