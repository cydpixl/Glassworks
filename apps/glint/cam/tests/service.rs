//! Uses the webcam the way Windows' camera service does, but inside this test, so nothing has to be registered.
use glintcam::{CLSID, DllGetClassObject, lane::Lane};
use std::time::{Duration, Instant};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows_core::*;

fn read(nv12: bool, size: (u32, u32), fps: u32, feed: Option<(usize, usize, u32)>) -> (f64, Vec<u8>) {
    unsafe {
        let mut f = std::ptr::null_mut();
        DllGetClassObject(&CLSID, &IClassFactory::IID, &mut f).unwrap();
        let f = IClassFactory::from_raw(f);
        let a: IMFActivate = f.CreateInstance(None).unwrap();
        let s: IMFMediaSource = a.ActivateObject().unwrap();
        let r = MFCreateSourceReaderFromMediaSource(&s, None).unwrap();
        let t = (0..)
            .map(|i| r.GetNativeMediaType(0, i).expect("this format is offered"))
            .find(|t| {
                t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap() == (size.0 as u64) << 32 | size.1 as u64 && t.GetUINT64(&MF_MT_FRAME_RATE).unwrap() >> 32 == fps as u64 && (t.GetGUID(&MF_MT_SUBTYPE).unwrap() == MFVideoFormat_NV12) == nv12
            })
            .unwrap();
        r.SetStreamSelection(0, true).unwrap();
        r.SetCurrentMediaType(0, None, &t).unwrap();
        assert!(Lane::open().is_none(), "nobody watches yet");
        let feeder = feed.map(|(w, h, fps)| {
            std::thread::spawn(move || {
                let (t, mut n) = (Instant::now(), 0u32);
                while t.elapsed() < Duration::from_millis(1700) {
                    if let Some(l) = Lane::open() {
                        assert!(l.watched());
                        l.put(w, h, |b| b.fill(100 + (n % 50) as u8));
                    }
                    n += 1;
                    std::thread::sleep((Duration::from_secs(1) * n / fps).saturating_sub(t.elapsed()));
                }
            })
        });
        let (t, mut n, mut last) = (Instant::now(), 0, vec![]);
        while t.elapsed() < Duration::from_millis(1500) {
            let (mut flags, mut s) = (0, None);
            r.ReadSample(0, 0, None, Some(&mut flags), None, Some(&mut s)).unwrap();
            if let Some(s) = s {
                n += 1;
                let b = s.ConvertToContiguousBuffer().unwrap();
                let (mut p, mut l) = (std::ptr::null_mut(), 0);
                b.Lock(&mut p, None, Some(&mut l)).unwrap();
                last = std::slice::from_raw_parts(p, l as usize).to_vec();
                b.Unlock().unwrap();
            }
        }
        let rate = n as f64 / t.elapsed().as_secs_f64();
        drop(r);
        // the reader has shut it down already, or does not
        let _ = s.Shutdown();
        assert!(s.Shutdown().is_err());
        if let Some(f) = feeder {
            f.join().unwrap();
        }
        assert!(Lane::open().is_none(), "nobody watches any more");
        a.DetachObject().unwrap();
        (rate, last)
    }
}
#[test]
fn as_the_service_does() {
    unsafe {
        std::env::set_var("GLINT_LANE", std::process::id().to_string());
        CoInitializeEx(None, COINIT_MULTITHREADED).unwrap();
        MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
    }
    // nothing to show: the card, at the pace that was asked for
    let (rate, last) = read(true, (1280, 720), 30, None);
    eprintln!("card: {rate:.1}");
    assert_eq!(last.len(), 1280 * 720 * 3 / 2);
    assert!((25.0..34.0).contains(&rate), "{rate}");
    assert!(last[0] < 40 && last[1280 * 720] == 128);
    // pictures of the right size, at both rates
    for fps in [30, 60] {
        let (rate, last) = read(true, (1920, 1080), fps, Some((1920, 1080, 60)));
        eprintln!("1080p{fps}: {rate:.1}");
        assert!(rate > fps as f64 * 0.8 && rate < fps as f64 * 1.15, "{fps}: {rate}");
        assert!(last[5] >= 100 && last[5] < 150);
    }
    // another size and another format
    let (rate, last) = read(false, (1280, 720), 30, Some((1080, 1920, 30)));
    eprintln!("upright into yuy2: {rate:.1}");
    assert_eq!(last.len(), 1280 * 720 * 2);
    assert!(last[0] == 16 && last[1280 * 2 * 360 + 1280] >= 100);
}
