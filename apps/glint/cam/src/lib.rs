//! Glint's webcam. Windows' camera service (Windows 11) loads this and asks it for pictures; they come from the app
//! through shared memory. Without the app, or without a phone, it shows a quiet card.
#![allow(non_snake_case, non_upper_case_globals, linker_messages)]
#[path = "../../shared/lane.rs"]
pub mod lane;
mod paint;

use lane::Lane;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering::*};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Media::KernelStreaming::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::WaitForSingleObject;
use windows_core::*;

pub const CLSID: GUID = GUID::from_u128(0x6b1f3a52_0c4e_4d0b_9a37_5c1d8e2f7a90);
const STREAM_ID: GUID = GUID::from_u128(0x11bd5120_d124_446b_88e6_17060257fff9);
const STREAM_CATEGORY: GUID = GUID::from_u128(0x2939e7b8_a62e_4579_b674_d4073dfabbba);
const SHARED: GUID = GUID::from_u128(0x1cb378e9_b279_41d4_af97_34a243e68320);
const SOURCE_TYPES: GUID = GUID::from_u128(0x17145fd1_1b2b_423c_8001_2b6833ed3588);
const PROFILES: GUID = GUID::from_u128(0x36ebdc44_b12c_441b_89f4_08b2f41a9cfc);
const LEGACY: GUID = GUID::from_u128(0xb4894d81_62b7_4eec_8740_80658c4a9d3e);
const HIGH_RATE: GUID = GUID::from_u128(0x566e6113_8c35_48e7_b89f_d23fdc1219dc);
/// who asks, as the camera service tells it
const CLIENT: GUID = GUID::from_u128(0x5f8d322e_0fe4_43e4_9e50_d83ecd9fc2b8);
const ANY: GUID = GUID::zeroed();

/// The first is what an app gets that does not choose.
const SIZES: [(u32, u32, u32); 12] =
    [(1920, 1080, 30), (1920, 1080, 60), (1280, 720, 30), (1280, 720, 60), (3840, 2160, 30), (2560, 1440, 30), (2560, 1440, 60), (1080, 1920, 30), (1080, 1920, 60), (720, 1280, 30), (960, 540, 30), (640, 360, 30)];

static ALIVE: AtomicI32 = AtomicI32::new(0);
struct Count;
impl Count {
    fn new() -> Count {
        ALIVE.fetch_add(1, Relaxed);
        Count
    }
}
impl Drop for Count {
    fn drop(&mut self) {
        ALIVE.fetch_sub(1, Relaxed);
    }
}

#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    if ALIVE.load(Relaxed) == 0 { S_OK } else { S_FALSE }
}
/// # Safety
/// Called by COM with pointers it owns.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(class: *const GUID, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    unsafe {
        if out.is_null() || class.is_null() || iid.is_null() {
            return E_POINTER;
        }
        *out = std::ptr::null_mut();
        if *class != CLSID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let f: IClassFactory = Factory(Count::new()).into();
        f.query(iid, out)
    }
}
#[implement(IClassFactory)]
struct Factory(#[allow(dead_code)] Count);
impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        if out.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            *out = std::ptr::null_mut();
            if !outer.is_null() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let a: IMFActivate = Activator::new()?.into();
            a.query(iid, out).ok()
        }
    }
    fn LockServer(&self, on: BOOL) -> Result<()> {
        ALIVE.fetch_add(if on.as_bool() { 1 } else { -1 }, Relaxed);
        Ok(())
    }
}

#[implement(IMFActivate)]
struct Activator {
    a: IMFAttributes,
    source: Mutex<Option<IMFMediaSourceEx>>,
    _c: Count,
}
impl Activator {
    fn new() -> Result<Self> {
        let a = attributes(4)?;
        unsafe {
            a.SetUINT32(&MF_VIRTUALCAMERA_PROVIDE_ASSOCIATED_CAMERA_SOURCES, 1)?;
            a.SetGUID(&MFT_TRANSFORM_CLSID_Attribute, &CLSID)?;
        }
        Ok(Activator { a, source: Mutex::new(None), _c: Count::new() })
    }
}
fn attributes(n: u32) -> Result<IMFAttributes> {
    let mut a = None;
    unsafe { MFCreateAttributes(&mut a, n)? };
    a.ok_or(E_FAIL.into())
}
impl IMFActivate_Impl for Activator_Impl {
    fn ActivateObject(&self, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        if out.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        let mut s = self.source.lock().unwrap();
        if s.is_none() {
            *s = Some(Source::new(&self.a)?);
        }
        unsafe { s.as_ref().unwrap().query(iid, out).ok() }
    }
    fn ShutdownObject(&self) -> Result<()> {
        Ok(())
    }
    fn DetachObject(&self) -> Result<()> {
        self.source.lock().unwrap().take();
        Ok(())
    }
}
macro_rules! raw {
    ($s:ident, $f:ident $(, $a:expr)*) => {
        unsafe { (Interface::vtable(&$s.a).$f)(Interface::as_raw(&$s.a) $(, $a)*).ok() }
    };
}
/// An activator is also a set of attributes: all of it goes to a real one.
impl IMFAttributes_Impl for Activator_Impl {
    fn GetItem(&self, k: *const GUID, v: *mut PROPVARIANT) -> Result<()> {
        raw!(self, GetItem, k, v as _)
    }
    fn GetItemType(&self, k: *const GUID) -> Result<MF_ATTRIBUTE_TYPE> {
        unsafe { self.a.GetItemType(k) }
    }
    fn CompareItem(&self, k: *const GUID, v: *const PROPVARIANT) -> Result<BOOL> {
        unsafe { self.a.CompareItem(k, v) }
    }
    fn Compare(&self, o: Ref<IMFAttributes>, t: MF_ATTRIBUTES_MATCH_TYPE) -> Result<BOOL> {
        unsafe { self.a.Compare(o.as_ref(), t) }
    }
    fn GetUINT32(&self, k: *const GUID) -> Result<u32> {
        unsafe { self.a.GetUINT32(k) }
    }
    fn GetUINT64(&self, k: *const GUID) -> Result<u64> {
        unsafe { self.a.GetUINT64(k) }
    }
    fn GetDouble(&self, k: *const GUID) -> Result<f64> {
        unsafe { self.a.GetDouble(k) }
    }
    fn GetGUID(&self, k: *const GUID) -> Result<GUID> {
        unsafe { self.a.GetGUID(k) }
    }
    fn GetStringLength(&self, k: *const GUID) -> Result<u32> {
        unsafe { self.a.GetStringLength(k) }
    }
    fn GetString(&self, k: *const GUID, s: PWSTR, n: u32, l: *mut u32) -> Result<()> {
        raw!(self, GetString, k, s, n, l)
    }
    fn GetAllocatedString(&self, k: *const GUID, s: *mut PWSTR, n: *mut u32) -> Result<()> {
        raw!(self, GetAllocatedString, k, s, n)
    }
    fn GetBlobSize(&self, k: *const GUID) -> Result<u32> {
        unsafe { self.a.GetBlobSize(k) }
    }
    fn GetBlob(&self, k: *const GUID, b: *mut u8, n: u32, l: *mut u32) -> Result<()> {
        raw!(self, GetBlob, k, b, n, l)
    }
    fn GetAllocatedBlob(&self, k: *const GUID, b: *mut *mut u8, n: *mut u32) -> Result<()> {
        raw!(self, GetAllocatedBlob, k, b, n)
    }
    fn GetUnknown(&self, k: *const GUID, iid: *const GUID, o: *mut *mut c_void) -> Result<()> {
        raw!(self, GetUnknown, k, iid, o)
    }
    fn SetItem(&self, k: *const GUID, v: *const PROPVARIANT) -> Result<()> {
        unsafe { self.a.SetItem(k, v) }
    }
    fn DeleteItem(&self, k: *const GUID) -> Result<()> {
        unsafe { self.a.DeleteItem(k) }
    }
    fn DeleteAllItems(&self) -> Result<()> {
        unsafe { self.a.DeleteAllItems() }
    }
    fn SetUINT32(&self, k: *const GUID, v: u32) -> Result<()> {
        unsafe { self.a.SetUINT32(k, v) }
    }
    fn SetUINT64(&self, k: *const GUID, v: u64) -> Result<()> {
        unsafe { self.a.SetUINT64(k, v) }
    }
    fn SetDouble(&self, k: *const GUID, v: f64) -> Result<()> {
        unsafe { self.a.SetDouble(k, v) }
    }
    fn SetGUID(&self, k: *const GUID, v: *const GUID) -> Result<()> {
        unsafe { self.a.SetGUID(k, v) }
    }
    fn SetString(&self, k: *const GUID, v: &PCWSTR) -> Result<()> {
        unsafe { self.a.SetString(k, *v) }
    }
    fn SetBlob(&self, k: *const GUID, b: *const u8, n: u32) -> Result<()> {
        raw!(self, SetBlob, k, b, n)
    }
    fn SetUnknown(&self, k: *const GUID, v: Ref<IUnknown>) -> Result<()> {
        unsafe { self.a.SetUnknown(k, v.as_ref()) }
    }
    fn LockStore(&self) -> Result<()> {
        unsafe { self.a.LockStore() }
    }
    fn UnlockStore(&self) -> Result<()> {
        unsafe { self.a.UnlockStore() }
    }
    fn GetCount(&self) -> Result<u32> {
        unsafe { self.a.GetCount() }
    }
    fn GetItemByIndex(&self, i: u32, k: *mut GUID, v: *mut PROPVARIANT) -> Result<()> {
        raw!(self, GetItemByIndex, i, k, v as _)
    }
    fn CopyAllItems(&self, to: Ref<IMFAttributes>) -> Result<()> {
        unsafe { self.a.CopyAllItems(to.as_ref()) }
    }
}

// ------------------------------------------------ the source and its one stream

fn media_type(nv12: bool, (w, h, fps): (u32, u32, u32)) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, if nv12 { &MFVideoFormat_NV12 } else { &MFVideoFormat_YUY2 })?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, (w as u64) << 32 | h as u64)?;
        t.SetUINT64(&MF_MT_FRAME_RATE, (fps as u64) << 32 | 1)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1)?;
        let (stride, size) = if nv12 { (w, w * h * 3 / 2) } else { (w * 2, w * h * 2) };
        for (k, v) in [
            (&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32),
            (&MF_MT_ALL_SAMPLES_INDEPENDENT, 1),
            (&MF_MT_FIXED_SIZE_SAMPLES, 1),
            (&MF_MT_DEFAULT_STRIDE, stride),
            (&MF_MT_SAMPLE_SIZE, size),
            (&MF_MT_AVG_BITRATE, (size as u64 * 8 * fps as u64).min(u32::MAX as u64) as u32),
            // HD colours, in the range cameras use
            (&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32),
            (&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32),
            (&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32),
            (&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32),
        ] {
            t.SetUINT32(k, v)?;
        }
        Ok(t)
    }
}
/// Handed from one thread to another; everything in it may be used from any.
struct Carry<T>(T);
unsafe impl<T> Send for Carry<T> {}
impl<T> Carry<T> {
    fn open(self) -> T {
        self.0
    }
}
/// One picture asked for, with the mark that goes back on it.
type Token = Carry<Option<IUnknown>>;

struct Inner {
    state: MF_STREAM_STATE,
    ask: Option<Sender<Token>>,
    work: Option<std::thread::JoinHandle<()>>,
    allocator: Option<IMFVideoSampleAllocator>,
    over: bool,
}
impl Inner {
    fn end(&mut self) -> Option<std::thread::JoinHandle<()>> {
        self.state = MF_STREAM_STATE_STOPPED;
        self.ask = None;
        self.work.take()
    }
}
fn join(t: Option<std::thread::JoinHandle<()>>) {
    if let Some(t) = t {
        let _ = t.join();
    }
}
#[implement(IMFMediaStream2, IKsControl)]
struct Stream {
    a: IMFAttributes,
    q: IMFMediaEventQueue,
    desc: IMFStreamDescriptor,
    source: Mutex<Option<Weak<IMFMediaSourceEx>>>,
    m: Mutex<Inner>,
    client: IMFAttributes,
    _c: Count,
}
#[implement(IMFMediaSourceEx, IMFGetService, IKsControl, IMFSampleAllocatorControl)]
struct Source {
    a: IMFAttributes,
    q: IMFMediaEventQueue,
    stream: ComObject<Stream>,
    desc: IMFPresentationDescriptor,
    /// running, and shut down
    m: Mutex<(bool, bool)>,
    _c: Count,
}
impl Source {
    fn new(from: &IMFAttributes) -> Result<IMFMediaSourceEx> {
        unsafe {
            let a = attributes(8)?;
            from.CopyAllItems(&a)?;
            let all = MFCreateSensorProfileCollection()?;
            for (kind, rule) in [(LEGACY, w!("((RES==;FRT<=30,1;SUT==))")), (HIGH_RATE, w!("((RES==;FRT>=60,1;SUT==))"))] {
                let p = MFCreateSensorProfile(&kind, 0, None)?;
                p.AddProfileFilter(0, rule)?;
                all.AddProfile(&p)?;
            }
            a.SetUnknown(&PROFILES, &all)?;

            let sa = attributes(4)?;
            sa.SetGUID(&STREAM_CATEGORY, &PINNAME_VIDEO_CAPTURE)?;
            sa.SetUINT32(&STREAM_ID, 0)?;
            sa.SetUINT32(&SHARED, 1)?;
            sa.SetUINT32(&SOURCE_TYPES, MFFrameSourceTypes_Color.0 as u32)?;
            let types = [true, false].iter().flat_map(|n| SIZES.map(|s| media_type(*n, s).map(Some))).collect::<Result<Vec<_>>>()?;
            let desc = MFCreateStreamDescriptor(0, &types)?;
            desc.GetMediaTypeHandler()?.SetCurrentMediaType(types[0].as_ref())?;
            let idle = Inner { state: MF_STREAM_STATE_STOPPED, ask: None, work: None, allocator: None, over: false };
            let stream = ComObject::new(Stream { a: sa, q: MFCreateEventQueue()?, desc: desc.clone(), source: Mutex::new(None), m: Mutex::new(idle), client: from.clone(), _c: Count::new() });
            let desc = MFCreatePresentationDescriptor(Some(&[Some(desc)]))?;
            let me = ComObject::new(Source { a, q: MFCreateEventQueue()?, stream, desc, m: Mutex::new((false, false)), _c: Count::new() });
            let s: IMFMediaSourceEx = me.to_interface();
            *me.stream.source.lock().unwrap() = Some(s.downgrade()?);
            Ok(s)
        }
    }
    fn open(&self) -> Result<()> {
        if self.m.lock().unwrap().1 { Err(MF_E_SHUTDOWN.into()) } else { Ok(()) }
    }
}
fn now() -> PROPVARIANT {
    unsafe { MFGetSystemTime() }.into()
}
macro_rules! events {
    ($t:ty) => {
        impl IMFMediaEventGenerator_Impl for $t {
            fn GetEvent(&self, f: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS) -> Result<IMFMediaEvent> {
                unsafe { self.q.GetEvent(f.0) }
            }
            fn BeginGetEvent(&self, c: Ref<IMFAsyncCallback>, s: Ref<IUnknown>) -> Result<()> {
                unsafe { self.q.BeginGetEvent(c.as_ref(), s.as_ref()) }
            }
            fn EndGetEvent(&self, r: Ref<IMFAsyncResult>) -> Result<IMFMediaEvent> {
                unsafe { self.q.EndGetEvent(r.as_ref()) }
            }
            fn QueueEvent(&self, t: u32, k: *const GUID, s: HRESULT, v: *const PROPVARIANT) -> Result<()> {
                unsafe { self.q.QueueEventParamVar(t, k, s, v) }
            }
        }
        /// no knobs of its own: the app has them
        impl IKsControl_Impl for $t {
            fn KsProperty(&self, _: *const KSIDENTIFIER, _: u32, _: *mut c_void, _: u32, _: *mut u32) -> Result<()> {
                Err(ERROR_SET_NOT_FOUND.to_hresult().into())
            }
            fn KsMethod(&self, _: *const KSIDENTIFIER, _: u32, _: *mut c_void, _: u32, _: *mut u32) -> Result<()> {
                Err(ERROR_SET_NOT_FOUND.to_hresult().into())
            }
            fn KsEvent(&self, _: *const KSIDENTIFIER, _: u32, _: *mut c_void, _: u32, _: *mut u32) -> Result<()> {
                Err(ERROR_SET_NOT_FOUND.to_hresult().into())
            }
        }
    };
}
events!(Source_Impl);
events!(Stream_Impl);

impl IMFMediaSource_Impl for Source_Impl {
    fn GetCharacteristics(&self) -> Result<u32> {
        self.open()?;
        Ok(MFMEDIASOURCE_IS_LIVE.0 as u32)
    }
    fn CreatePresentationDescriptor(&self) -> Result<IMFPresentationDescriptor> {
        self.open()?;
        unsafe { self.desc.Clone() }
    }
    fn Start(&self, d: Ref<IMFPresentationDescriptor>, format: *const GUID, _: *const PROPVARIANT) -> Result<()> {
        let d = d.ok()?;
        self.open()?;
        unsafe {
            if !format.is_null() && *format != ANY {
                return Err(MF_E_UNSUPPORTED_TIME_FORMAT.into());
            }
            let (mut on, mut sd) = (BOOL(0), None);
            d.GetStreamDescriptorByIndex(0, &mut on, &mut sd)?;
            let sd: IMFStreamDescriptor = sd.ok_or(E_INVALIDARG)?;
            let was = std::mem::replace(&mut self.m.lock().unwrap().0, on.as_bool());
            if on.as_bool() {
                self.desc.SelectStream(0)?;
                let s: IMFMediaStream2 = self.stream.to_interface();
                self.q.QueueEventParamUnk(if was { MEUpdatedStream } else { MENewStream }.0 as u32, &ANY, S_OK, &s)?;
                self.stream.begin(Some(sd.GetMediaTypeHandler()?.GetCurrentMediaType()?))?;
            } else {
                self.desc.DeselectStream(0)?;
                self.stream.halt()?;
            }
            self.q.QueueEventParamVar(MESourceStarted.0 as u32, &ANY, S_OK, &now())
        }
    }
    fn Stop(&self) -> Result<()> {
        self.open()?;
        self.m.lock().unwrap().0 = false;
        self.stream.halt()?;
        unsafe {
            let _ = self.desc.DeselectStream(0);
            self.q.QueueEventParamVar(MESourceStopped.0 as u32, &ANY, S_OK, &now())
        }
    }
    fn Pause(&self) -> Result<()> {
        Err(MF_E_INVALID_STATE_TRANSITION.into())
    }
    fn Shutdown(&self) -> Result<()> {
        if std::mem::replace(&mut self.m.lock().unwrap().1, true) {
            return Err(MF_E_SHUTDOWN.into());
        }
        self.stream.close();
        unsafe { self.q.Shutdown() }
    }
}
impl IMFMediaSourceEx_Impl for Source_Impl {
    fn GetSourceAttributes(&self) -> Result<IMFAttributes> {
        Ok(self.a.clone())
    }
    fn GetStreamAttributes(&self, id: u32) -> Result<IMFAttributes> {
        if id == 0 { Ok(self.stream.a.clone()) } else { Err(MF_E_INVALIDSTREAMNUMBER.into()) }
    }
    fn SetD3DManager(&self, _: Ref<IUnknown>) -> Result<()> {
        // the pictures are written by the processor
        Ok(())
    }
}
impl IMFGetService_Impl for Source_Impl {
    fn GetService(&self, _: *const GUID, _: *const GUID, _: *mut *mut c_void) -> Result<()> {
        Err(MF_E_UNSUPPORTED_SERVICE.into())
    }
}
impl IMFSampleAllocatorControl_Impl for Source_Impl {
    fn SetDefaultAllocator(&self, _: u32, a: Ref<IUnknown>) -> Result<()> {
        self.stream.m.lock().unwrap().allocator = Some(a.ok()?.cast()?);
        Ok(())
    }
    fn GetAllocatorUsage(&self, id: u32, i: *mut u32, u: *mut MFSampleAllocatorUsage) -> Result<()> {
        if i.is_null() || u.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            *i = id;
            *u = MFSampleAllocatorUsage_UsesProvidedAllocator;
        }
        Ok(())
    }
}

impl Stream {
    fn begin(&self, t: Option<IMFMediaType>) -> Result<()> {
        let mut m = self.m.lock().unwrap();
        if m.over {
            return Err(MF_E_SHUTDOWN.into());
        }
        join(m.end());
        let t = match t {
            Some(t) => t,
            None => unsafe { self.desc.GetMediaTypeHandler()?.GetCurrentMediaType()? },
        };
        let (size, rate, nv12) = unsafe { (t.GetUINT64(&MF_MT_FRAME_SIZE)?, t.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(30 << 32 | 1), t.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12) };
        let (w, h) = ((size >> 32) as u32, size as u32);
        let fps = ((rate >> 32) as u32 / (rate as u32).max(1)).clamp(1, 240);
        if let Some(a) = &m.allocator {
            unsafe {
                let _ = a.UninitializeSampleAllocator();
                a.InitializeSampleAllocator(10, &t)?;
            }
        }
        let who = unsafe { self.client.GetUINT32(&CLIENT) }.unwrap_or(0);
        let (ask, asked) = channel();
        let carry = Carry((self.q.clone(), m.allocator.clone()));
        let lane = Lane::make();
        if let Some(l) = &lane {
            l.want(w, h, fps, who);
        }
        m.work = std::thread::Builder::new().name("glint".into()).spawn(move || serve(carry, asked, lane, nv12, w as usize, h as usize, fps)).ok();
        m.ask = Some(ask);
        m.state = MF_STREAM_STATE_RUNNING;
        unsafe { self.q.QueueEventParamVar(MEStreamStarted.0 as u32, &ANY, S_OK, &now()) }
    }
    fn halt(&self) -> Result<()> {
        let mut m = self.m.lock().unwrap();
        if m.over {
            return Err(MF_E_SHUTDOWN.into());
        }
        join(m.end());
        unsafe {
            if let Some(a) = &m.allocator {
                let _ = a.UninitializeSampleAllocator();
            }
            self.q.QueueEventParamVar(MEStreamStopped.0 as u32, &ANY, S_OK, &now())
        }
    }
    fn close(&self) {
        let mut m = self.m.lock().unwrap();
        join(m.end());
        m.over = true;
        m.allocator = None;
        let _ = unsafe { self.q.Shutdown() };
    }
}
/// Hands a picture to each who asks, no faster than agreed, and waits for a new one rather than sending the last twice.
fn serve(c: Carry<(IMFMediaEventQueue, Option<IMFVideoSampleAllocator>)>, asked: Receiver<Token>, lane: Option<Lane>, nv12: bool, w: usize, h: usize, fps: u32) {
    let (q, allocator) = c.open();
    let step = Duration::from_secs_f64(1.0 / fps as f64);
    let (mut raw, mut nice) = (vec![], paint::card(w, h));
    let (mut real, mut count) = (false, 0);
    let mut last = Instant::now() - step;
    // a picture may come a little early or late: this keeps the average
    let mut due = Instant::now();
    loop {
        let token = match asked.recv_timeout(Duration::from_millis(500)) {
            Ok(t) => t.open(),
            Err(RecvTimeoutError::Timeout) => {
                lane.iter().for_each(Lane::alive);
                continue;
            }
            Err(_) => return,
        };
        // while pictures flow, one may be up to a third of a step ahead
        let slack = if real { step.mul_f32(0.34) } else { Duration::ZERO };
        std::thread::sleep(due.saturating_duration_since(Instant::now() + slack));
        if let Some(l) = &lane {
            l.alive();
            let till = last + step.mul_f32(1.5);
            while real && l.count() == count && Instant::now() < till && l.age() < 1000 {
                unsafe { WaitForSingleObject(l.bell, till.saturating_duration_since(Instant::now()).as_millis() as u32 + 1) };
            }
            if l.count() != count {
                count = l.count();
                if let Some((pw, ph)) = l.take(&mut raw) {
                    if (pw, ph) == (w, h) {
                        std::mem::swap(&mut raw, &mut nice);
                    } else {
                        paint::fit(&raw, pw, ph, &mut nice, w, h);
                    }
                    real = true;
                }
            } else if real && l.age() > 2500 {
                // the app has gone
                nice = paint::card(w, h);
                real = false;
            }
        }
        last = Instant::now();
        due = (due + step).max(last);
        let e = sample(allocator.as_ref(), &nice, nv12, w, h, step).and_then(|s| unsafe {
            if let Some(t) = &token {
                s.SetUnknown(&MFSampleExtension_Token, t)?;
            }
            q.QueueEventParamUnk(MEMediaSample.0 as u32, &ANY, S_OK, &s)
        });
        match e {
            Err(e) if e.code() == MF_E_SHUTDOWN => return,
            Err(e) => drop(unsafe { q.QueueEventParamVar(MEError.0 as u32, &ANY, e.code(), std::ptr::null()) }),
            Ok(()) => {}
        }
    }
}
fn sample(a: Option<&IMFVideoSampleAllocator>, from: &[u8], nv12: bool, w: usize, h: usize, step: Duration) -> Result<IMFSample> {
    unsafe {
        let (s, b) = match a {
            Some(a) => {
                let mut tries = 0;
                let s = loop {
                    match a.AllocateSample() {
                        // whoever watches still holds all of them
                        Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY && tries < 50 => {
                            tries += 1;
                            std::thread::sleep(Duration::from_millis(4));
                        }
                        r => break r?,
                    }
                };
                let b = s.GetBufferByIndex(0)?;
                (s, b)
            }
            None => {
                let s = MFCreateSample()?;
                let f = if nv12 { &MFVideoFormat_NV12 } else { &MFVideoFormat_YUY2 };
                let b = MFCreate2DMediaBuffer(w as u32, h as u32, f.data1, false)?;
                s.AddBuffer(&b)?;
                (s, b)
            }
        };
        let two: IMF2DBuffer = b.cast()?;
        let (mut at, mut pitch) = (std::ptr::null_mut(), 0);
        two.Lock2D(&mut at, &mut pitch)?;
        paint::write(from, w, h, nv12, at, pitch as isize);
        two.Unlock2D()?;
        b.SetCurrentLength(two.GetContiguousLength()?)?;
        s.SetSampleTime(MFGetSystemTime())?;
        s.SetSampleDuration((step.as_nanos() / 100) as i64)?;
        Ok(s)
    }
}
impl IMFMediaStream_Impl for Stream_Impl {
    fn GetMediaSource(&self) -> Result<IMFMediaSource> {
        self.source.lock().unwrap().as_ref().and_then(|w| w.upgrade()).ok_or(MF_E_SHUTDOWN)?.cast()
    }
    fn GetStreamDescriptor(&self) -> Result<IMFStreamDescriptor> {
        Ok(self.desc.clone())
    }
    fn RequestSample(&self, t: Ref<IUnknown>) -> Result<()> {
        let m = self.m.lock().unwrap();
        if m.over {
            return Err(MF_E_SHUTDOWN.into());
        }
        let ask = m.ask.as_ref().ok_or(MF_E_MEDIA_SOURCE_WRONGSTATE)?;
        ask.send(Carry(t.as_ref().cloned())).map_err(|_| MF_E_MEDIA_SOURCE_WRONGSTATE.into())
    }
}
impl IMFMediaStream2_Impl for Stream_Impl {
    fn SetStreamState(&self, to: MF_STREAM_STATE) -> Result<()> {
        let is = self.m.lock().unwrap().state;
        match to {
            _ if to == is => Ok(()),
            MF_STREAM_STATE_RUNNING => self.begin(None),
            MF_STREAM_STATE_STOPPED => self.halt(),
            _ => Err(MF_E_INVALID_STATE_TRANSITION.into()),
        }
    }
    fn GetStreamState(&self) -> Result<MF_STREAM_STATE> {
        Ok(self.m.lock().unwrap().state)
    }
}
