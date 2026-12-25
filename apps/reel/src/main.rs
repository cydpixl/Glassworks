#![windows_subsystem = "windows"]
//! Reel Media Player. One program, three jobs:
//!   reel [files]           the player and library
//!   reel --background      the tray helper that notices downloads
//!   reel --detected files  identify new files and show the pop-up (started by the helper)
mod agent;
mod app;
mod captions;
mod db;
mod dev;
mod glass;
mod identify;
mod import;
mod library;
mod look;
mod mpv;
mod player;
mod probe;
mod settings;
mod stage;
mod system;
mod toast;
mod ui;

use eframe::egui;
use std::path::PathBuf;

pub fn options() -> eframe::NativeOptions {
    eframe::NativeOptions { renderer: eframe::Renderer::Glow, multisampling: 0, depth_buffer: 0, stencil_buffer: 0, persist_window: false, ..Default::default() }
}

/// Only one of these may ever be asked for from outside, and none of them opens anything by itself.
fn main() {
    mark("main");
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    if args.first().map(String::as_str) != Some("--uninstall") {
        db::adopt();
    }
    match args.first().map(String::as_str) {
        Some("--background") => return agent::run(),
        Some("--detected") => return toast::run(args[1..].iter().map(PathBuf::from).collect()),
        Some("--install") => {
            match system::install() {
                Ok(_) => println!("installed"),
                Err(e) => {
                    system::message(&e);
                    std::process::exit(1);
                }
            }
            return;
        }
        Some("--uninstall") => return system::uninstall(),
        Some("--identify") => return identify_only(&args[1..]),
        _ => {}
    }
    let mut page = String::new();
    let mut open = vec![];
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        if a == "--page" {
            page = it.next().unwrap_or_default();
        } else if a.contains("://") {
            open.push(a);
        } else {
            open.push(std::path::absolute(&a).map(|p| p.to_string_lossy().into_owned()).unwrap_or(a));
        }
    }
    let only = system::Only::claim("window");
    if only.is_none() && system::tell_running(&system::Message { open: open.clone(), page: page.clone() }) {
        return;
    }
    // the engine is a big file: start reading it while the window is being made
    std::thread::spawn(mpv::warm);
    let testing = testing();
    let (px, w, h) = agent::icon_rgba();
    let size = std::env::var("REEL_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(a, b)| Some([a.parse().ok()?, b.parse().ok()?]))).unwrap_or([1240.0f32, 780.0]);
    let opt = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Reel")
            .with_inner_size(size)
            .with_min_inner_size([280.0, 170.0])
            .with_decorations(false)
            .with_active(!testing)
            .with_taskbar(!testing)
            .with_drag_and_drop(true)
            .with_icon(egui::IconData { rgba: px, width: w, height: h }),
        centered: !testing,
        ..options()
    };
    let mut opt = opt;
    if testing {
        // far outside every screen, so test runs never get in anyone's way
        opt.viewport = opt.viewport.with_position([200.0, 9000.0]);
    }
    let r = eframe::run_native("Reel", opt, Box::new(move |cc| Ok(Box::new(app::App::new(cc, open, page, only)?))));
    if let Err(e) = r {
        system::message(&format!("Reel could not start.\n\n{e}"));
    }
    mark("gone");
}

/// `--identify files...`: print what Reel makes of each file, without adding anything.
fn identify_only(files: &[String]) {
    let Ok(p) = probe::Prober::new() else { return eprintln!("no engine") };
    for f in files {
        let path = std::path::absolute(f).unwrap_or(f.into());
        match p.probe(&path) {
            Some(i) => {
                let mut it = identify::offline(&path, &identify::origin(&path), &i.tags, i.duration, i.has_video);
                (it.width, it.height, it.codec) = (i.width, i.height, i.codec);
                let ok = identify::online(&mut it);
                println!("{}\n  -> {} | {} | {} | {} {}x{} {:.0}s | online: {ok} | thumb: {}", path.display(), it.shelf(), it.headline(), it.subline(), it.codec, it.width, it.height, it.duration, i.thumb.is_some());
            }
            None => println!("{}\n  -> UNREADABLE", path.display()),
        }
    }
}

/// Start-up stopwatch, printed when REEL_TIME is set.
pub fn mark(what: &str) {
    static T: std::sync::OnceLock<Option<std::time::Instant>> = std::sync::OnceLock::new();
    if let Some(t) = T.get_or_init(|| std::env::var_os("REEL_TIME").map(|_| std::time::Instant::now())) {
        eprintln!("{:>5} ms  {what}", t.elapsed().as_millis());
    }
}

/// A scripted test run: silent, and off the screen.
pub fn testing() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var_os("REEL_SCRIPT").is_some())
}
