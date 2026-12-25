#![windows_subsystem = "windows"]
//! Pulse, a task manager.
//!   pulse [page]            opens it, in the window that is already there if there is one
//!   pulse --background      starts hidden and ready (this is what runs with Windows)
//!   pulse --mini            the small view that stays on top
//!   pulse --install / --install-full / --uninstall
//!   pulse --instead …       Windows asked for Task Manager
//!   pulse --do …            one job, as administrator
mod act;
mod app;
mod chrome;
mod demo;
mod dev;
mod glass;
mod guard;
mod icons;
mod know;
mod look;
mod pages;
mod probe;
mod settings;
mod system;
mod trail;
mod ui;

use eframe::egui;

fn main() {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let first = args.first().map(String::as_str).unwrap_or("");
    let fail = |r: Result<(), String>| {
        if let Err(e) = r {
            system::message(&e);
            std::process::exit(1);
        }
    };
    match first {
        "--install" => return fail(system::install()),
        "--install-full" => return fail(if system::elevated() { system::install_full() } else { system::as_admin(&["replace", "on"]) }),
        "--uninstall" => return system::uninstall(),
        "--do" => std::process::exit(system::do_it(&args[1..]).is_err() as i32),
        // started plainly by a Pulse that has more rights
        "--run" => return fail(act::run(&args[1..].join(" "), false)),
        _ => {}
    }
    let background = first == "--background";
    let page = if first.starts_with("--") { String::new() } else { first.to_string() };
    let m = system::Message { page: page.clone(), mini: first == "--mini", quit: first == "--takeover" };
    let mut only = system::Only::claim();
    if only.is_none() {
        if background || system::tell_running(&m) && !m.quit {
            return;
        }
        // the copy with fewer rights makes way
        for _ in 0..40 {
            only = system::Only::claim();
            if only.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    let cfg = system::Cfg::load();
    let size = std::env::var("PULSE_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(a, b)| Some([a.parse().ok()?, b.parse().ok()?]))).unwrap_or(cfg.size);
    let icon = image::load_from_memory(include_bytes!("../assets/icon-64.png")).map(|i| i.into_rgba8()).unwrap_or_default();
    let quiet = testing() || background;
    let mut view = egui::ViewportBuilder::default()
        .with_title("Pulse")
        .with_inner_size(size)
        .with_min_inner_size([260.0, 120.0])
        .with_decorations(false)
        .with_active(!quiet)
        .with_taskbar(!testing())
        .with_maximized(cfg.max && !quiet && !m.mini)
        .with_drag_and_drop(true)
        .with_icon(egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() });
    if quiet {
        // far outside every screen: test runs stay out of the way, and the hidden start is never seen
        view = view.with_position([200.0, 9000.0]);
    }
    let opt = eframe::NativeOptions { viewport: view, centered: !quiet, renderer: eframe::Renderer::Glow, multisampling: 0, depth_buffer: 0, stencil_buffer: 0, persist_window: false, ..Default::default() };
    if let Err(e) = eframe::run_native("Pulse", opt, Box::new(move |cc| Ok(Box::new(app::App::new(cc, m, background, only)?)))) {
        system::message(&format!("Pulse could not start.\n\n{e}"));
    }
}

/// A scripted test run: off the screen, and it changes nothing for real.
pub fn testing() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var_os("PULSE_SCRIPT").is_some())
}
