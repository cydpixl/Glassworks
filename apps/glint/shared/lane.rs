//! The memory the app and the webcam share: the app puts pictures in, Windows' camera service takes them out.
//! The webcam makes it while somebody watches, so its presence tells the app that the picture is wanted.
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::*};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Memory::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::core::{HSTRING, w};

pub const MAX: usize = 3840 * 2160 * 3 / 2;
const HEAD: usize = 4096;
const SLOTS: usize = 3;
const SIZE: usize = HEAD + SLOTS * MAX;
const MAGIC: u32 = 0x476C_6E31;

pub fn tick() -> u64 {
    unsafe { GetTickCount64() }
}
pub struct Lane {
    map: HANDLE,
    at: *mut u8,
    /// set whenever a new picture is in
    pub bell: HANDLE,
}
unsafe impl Send for Lane {}
unsafe impl Sync for Lane {}
impl Drop for Lane {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.at as _ });
            let _ = CloseHandle(self.map);
            let _ = CloseHandle(self.bell);
        }
    }
}
fn name(global: bool, what: &str) -> HSTRING {
    // tests must not meet the real one
    let own = std::env::var("GLINT_LANE").unwrap_or_default();
    format!("{}\\Glint{what}{own}", if global { "Global" } else { "Local" }).into()
}
#[allow(dead_code)]
impl Lane {
    /// The webcam's side. In the camera service the names are for the whole PC; anywhere else, for this session.
    pub fn make() -> Option<Lane> {
        [true, false].into_iter().find_map(|global| unsafe {
            // the service itself, and whoever sits at the PC
            let mut sd = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:P(A;;GA;;;SY)(A;;GA;;;LS)(A;;GA;;;OW)(A;;GA;;;IU)"), 1, &mut sd, None).ok()?;
            let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
            let map = CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&sa), PAGE_READWRITE, 0, SIZE as u32, &name(global, "Lane"));
            let bell = CreateEventW(Some(&sa), false, false, &name(global, "Bell"));
            let _ = LocalFree(Some(HLOCAL(sd.0)));
            let l = Self::view(map.ok()?, bell)?;
            l.u32(0).store(MAGIC, Release);
            Some(l)
        })
    }
    /// The app's side: there only while the webcam is being used.
    pub fn open() -> Option<Lane> {
        [true, false].into_iter().find_map(|global| unsafe {
            let map = OpenFileMappingW((FILE_MAP_READ | FILE_MAP_WRITE).0, false, &name(global, "Lane")).ok()?;
            let bell = OpenEventW(EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE, false, &name(global, "Bell"));
            Self::view(map, bell).filter(|l| l.u32(0).load(Acquire) == MAGIC)
        })
    }
    unsafe fn view(map: HANDLE, bell: windows::core::Result<HANDLE>) -> Option<Lane> {
        unsafe {
            let Ok(bell) = bell else {
                let _ = CloseHandle(map);
                return None;
            };
            let at = MapViewOfFile(map, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, SIZE).Value as *mut u8;
            if at.is_null() {
                let _ = CloseHandle(map);
                let _ = CloseHandle(bell);
                return None;
            }
            Some(Lane { map, at, bell })
        }
    }
    fn u32(&self, i: usize) -> &AtomicU32 {
        unsafe { &*(self.at.add(i) as *const AtomicU32) }
    }
    fn u64(&self, i: usize) -> &AtomicU64 {
        unsafe { &*(self.at.add(i) as *const AtomicU64) }
    }
    /// What the watching app asked for: width, height, pictures a second, and its process.
    pub fn want(&self, w: u32, h: u32, fps: u32, who: u32) {
        for (i, v) in [(32, w), (36, h), (40, fps), (44, who)] {
            self.u32(i).store(v, Relaxed);
        }
        self.alive();
    }
    pub fn wanted(&self) -> [u32; 4] {
        [32, 36, 40, 44].map(|i| self.u32(i).load(Relaxed))
    }
    /// The webcam says it still runs.
    pub fn alive(&self) {
        self.u64(24).store(tick(), Relaxed);
    }
    pub fn watched(&self) -> bool {
        tick().saturating_sub(self.u64(24).load(Relaxed)) < 3000
    }
    /// How long ago the last picture came, in milliseconds.
    pub fn age(&self) -> u64 {
        tick().saturating_sub(self.u64(16).load(Relaxed))
    }
    pub fn count(&self) -> u32 {
        self.u32(8).load(Acquire)
    }
    /// Puts one NV12 picture in.
    pub fn put(&self, w: usize, h: usize, fill: impl FnOnce(&mut [u8])) {
        let len = w * h * 3 / 2;
        if len > MAX {
            return;
        }
        let n = self.count().wrapping_add(1);
        let (i, s) = (n as usize % SLOTS, 64 + 32 * (n as usize % SLOTS));
        self.u32(s).fetch_or(1, AcqRel);
        std::sync::atomic::fence(SeqCst);
        fill(unsafe { std::slice::from_raw_parts_mut(self.at.add(HEAD + i * MAX), len) });
        self.u32(s + 4).store(w as u32, Relaxed);
        self.u32(s + 8).store(h as u32, Relaxed);
        self.u32(s).fetch_add(1, AcqRel);
        self.u64(16).store(tick(), Relaxed);
        self.u32(8).store(n, Release);
        let _ = unsafe { SetEvent(self.bell) };
    }
    /// Copies the newest picture out, if there is one.
    pub fn take(&self, to: &mut Vec<u8>) -> Option<(usize, usize)> {
        for _ in 0..4 {
            let n = self.count();
            if n == 0 {
                return None;
            }
            let (i, s) = (n as usize % SLOTS, 64 + 32 * (n as usize % SLOTS));
            let was = self.u32(s).load(Acquire);
            let (w, h) = (self.u32(s + 4).load(Relaxed) as usize, self.u32(s + 8).load(Relaxed) as usize);
            let len = w.saturating_mul(h) * 3 / 2;
            if was & 1 == 1 || len == 0 || len > MAX {
                continue;
            }
            to.clear();
            to.reserve(len);
            unsafe {
                std::ptr::copy_nonoverlapping(self.at.add(HEAD + i * MAX), to.as_mut_ptr(), len);
                to.set_len(len);
            }
            std::sync::atomic::fence(SeqCst);
            if self.u32(s).load(Acquire) == was {
                return Some((w, h));
            }
        }
        None
    }
}
