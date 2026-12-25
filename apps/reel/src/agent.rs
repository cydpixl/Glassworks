//! The part that runs quietly in the background: watches for new downloads and sits in the tray.
//! It never opens media itself. Each find is handed to a short-lived `--detected` process, so the
//! watcher stays tiny and a broken file can never take it down.
use crate::db::{Db, now};
use crate::probe::{is_audio, looks_like_media};
use notify::{EventKind, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Seen {
    size: u64,
    since: Instant,
}

/// Nobody is still writing to it.
fn settled(p: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).share_mode(1).open(p).is_ok()
}
/// Files deep inside project folders are usually not downloads. In a subfolder we want a reason:
/// it came from the web, it is big, or it is named like a film, an episode or a clip.
fn worth_it(p: &Path, root: &Path) -> bool {
    let from = crate::identify::origin(p);
    if from.contains("://127.0.0.1") || from.contains("://localhost") {
        return false;
    }
    let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    if size < 20_000 {
        return false;
    }
    if p.parent() == Some(root) || !from.is_empty() || size > 150_000_000 {
        return true;
    }
    let i = crate::identify::offline(p, &from, &Default::default(), if size > 60_000_000 { 6000.0 } else { 60.0 }, !is_audio(p));
    i.kind == "episode" || i.kind == "movie" || (i.kind == "clip" && i.platform != "Capture") || (i.kind == "song" && !i.artist.is_empty())
}

fn watch_loop(stop: Arc<AtomicBool>) {
    let Ok(db) = Db::open() else { return };
    let (tx, rx) = mpsc::channel::<PathBuf>();
    let mut version = -1;
    let mut cfg = db.settings();
    let mut watchers: Vec<notify::RecommendedWatcher> = vec![];
    let mut watched: Vec<String> = vec![];
    let mut pending: HashMap<PathBuf, Seen> = HashMap::new();
    let mut ready: Vec<PathBuf> = vec![];
    let mut child: Option<std::process::Child> = None;
    let started = now();
    while !stop.load(Ordering::Relaxed) {
        let v = db.version();
        if v != version {
            version = v;
            cfg = db.settings();
            let want: Vec<String> = if cfg.detect { cfg.watch.clone() } else { vec![] };
            if want != watched {
                watchers = want
                    .iter()
                    .filter_map(|d| {
                        let tx = tx.clone();
                        let mut w = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
                            if let Ok(e) = e
                                && matches!(e.kind, EventKind::Create(_) | EventKind::Modify(_))
                            {
                                e.paths.into_iter().for_each(|p| drop(tx.send(p)));
                            }
                        })
                        .ok()?;
                        w.watch(Path::new(d), RecursiveMode::Recursive).ok()?;
                        Some(w)
                    })
                    .collect();
                watched = want;
            }
        }
        // sleep for as long as nothing happens
        let nap = if pending.is_empty() && ready.is_empty() && child.is_none() { 3000 } else { 400 };
        let first = rx.recv_timeout(Duration::from_millis(nap)).ok();
        for p in first.into_iter().chain(rx.try_iter()) {
            if looks_like_media(&p) || (p.is_file() && crate::probe::is_media(&p)) {
                pending.entry(p).or_insert(Seen { size: u64::MAX, since: Instant::now() });
            }
        }
        pending.retain(|p, s| {
            let Ok(m) = std::fs::metadata(p) else { return false };
            if m.len() != s.size || m.len() == 0 {
                *s = Seen { size: m.len(), since: Instant::now() };
                return true;
            }
            if s.since.elapsed() < Duration::from_millis(1800) || !settled(p) {
                return s.since.elapsed() < Duration::from_secs(6 * 3600);
            }
            // only files that arrived after we began, not old ones that were merely touched
            let born = m.created().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
            let path = p.to_string_lossy();
            let root = watched.iter().find(|d| p.starts_with(d)).map(PathBuf::from).unwrap_or_default();
            if born >= started - 5 && looks_like_media(p) && db.by_path(&path).is_none() && !db.is_ignored(&path) && worth_it(p, &root) && !ready.contains(p) {
                ready.push(p.clone());
            }
            false
        });
        if let Some(c) = &mut child
            && !matches!(c.try_wait(), Ok(None))
        {
            child = None;
        }
        if child.is_none() && !ready.is_empty() && cfg.detect {
            // arrivals while a pop-up is showing are gathered into the next one
            let batch: Vec<PathBuf> = ready.drain(..ready.len().min(60)).collect();
            child = std::process::Command::new(crate::system::exe()).arg("--detected").args(batch).spawn().ok();
        }
    }
    drop(watchers);
}

pub fn icon_rgba() -> (Vec<u8>, u32, u32) {
    let i = image::load_from_memory(include_bytes!("../assets/icon-64.png")).unwrap().into_rgba8();
    let (w, h) = i.dimensions();
    (i.into_raw(), w, h)
}

pub fn run() {
    let Some(_only) = crate::system::Only::claim("agent") else { return };
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    let worker = std::thread::spawn(move || watch_loop(s));
    let db = Db::open().ok();
    let menu = Menu::new();
    let open = MenuItem::new("Open Reel", true, None);
    let detect = CheckMenuItem::new("Notice new downloads", true, db.as_ref().is_none_or(|d| d.settings().detect), None);
    let settings = MenuItem::new("Settings", true, None);
    let quit = MenuItem::new("Quit background helper", true, None);
    let _ = menu.append_items(&[&open, &detect, &settings, &PredefinedMenuItem::separator(), &quit]);
    let (px, w, h) = icon_rgba();
    let _tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Reel is watching for new downloads")
        .with_icon(tray_icon::Icon::from_rgba(px, w, h).unwrap())
        .build();
    let launch = |a: &[&str]| drop(std::process::Command::new(crate::system::exe()).args(a).spawn());
    unsafe {
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
            while let Ok(e) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = e {
                    launch(&[]);
                }
            }
            while let Ok(e) = MenuEvent::receiver().try_recv() {
                if e.id == open.id() {
                    launch(&[]);
                } else if e.id == settings.id() {
                    launch(&["--page", "settings"]);
                } else if e.id == detect.id() {
                    if let Some(d) = &db {
                        let mut s = d.settings();
                        s.detect = detect.is_checked();
                        d.save_settings(&s);
                    }
                } else if e.id == quit.id() {
                    PostQuitMessage(0);
                }
            }
        }
    }
    stop.store(true, Ordering::Relaxed);
    let _ = worker.join();
}
