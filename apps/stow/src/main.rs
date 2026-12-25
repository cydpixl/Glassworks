#![windows_subsystem = "windows"]
//! Stow, a file manager.
//!   stow [folder or file]   opens it, in the window that is already there if there is one
//!   stow --background       starts hidden and ready (this is what runs with Windows)
//!   stow --pick <answer file> <picture|media|file|folder>   lets another program ask for a file
//!   stow --install / --uninstall
mod app;
mod browse;
mod chrome;
mod dev;
mod files;
mod glass;
mod look;
mod ops;
mod pages;
mod pics;
mod system;
mod tidy;
mod ui;
mod walk;

use eframe::egui;

fn main() {
    let mut args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    match args.first().map(String::as_str) {
        Some("--install") => {
            if let Err(e) = system::install() {
                system::message(&e);
                std::process::exit(1);
            }
            return;
        }
        Some("--uninstall") => return system::uninstall(),
        Some("--give-back") => return system::give_back(),
        _ => {}
    }
    let mut pick = None;
    let mut select = vec![];
    if args.first().is_some_and(|a| a == "--select") && args.len() > 1 {
        // a folder with one thing in it chosen: what "Show in folder" means
        let f = std::path::absolute(&args[1]).map(|p| p.to_string_lossy().into_owned()).unwrap_or(args[1].clone());
        args = vec![std::path::Path::new(&f).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or(f.clone())];
        select = vec![f];
    }
    if args.first().is_some_and(|a| a == "--pick") && args.len() > 2 {
        let p = system::Pick { out: args[1].clone().into(), what: args[2].clone() };
        args = vec![p.start()];
        pick = Some(p);
    }
    let background = args.first().is_some_and(|a| a == "--background");
    args.retain(|a| a != "--background");
    // relative paths mean something only here, not in the window that may already be running
    for a in args.iter_mut() {
        // Windows passes a drive as "C:\", which arrives as C:" once the backslash has escaped the quote
        if a.ends_with('"') {
            *a = format!("{}\\", a.trim_end_matches('"'));
        }
        let p = std::path::Path::new(a.as_str());
        if !a.starts_with("stow:") && !a.starts_with("::") && p.is_relative() && p.exists() {
            *a = std::path::absolute(p).map(|p| p.to_string_lossy().into_owned()).unwrap_or(a.clone());
        }
    }
    let only = system::Only::claim();
    if only.is_none() && (background || system::tell_running(&system::Message { open: args.clone(), select: select.clone(), pick: pick.clone() })) {
        return;
    }
    let cfg = system::Cfg::load();
    let size = std::env::var("STOW_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(a, b)| Some([a.parse().ok()?, b.parse().ok()?]))).unwrap_or(cfg.size);
    let icon = image::load_from_memory(include_bytes!("../assets/icon-64.png")).map(|i| i.into_rgba8()).unwrap_or_default();
    let quiet = testing() || background;
    let mut view = egui::ViewportBuilder::default()
        .with_title("Stow")
        .with_inner_size(size)
        .with_min_inner_size([560.0, 420.0])
        .with_decorations(false)
        .with_active(!quiet)
        .with_taskbar(!testing())
        .with_maximized(cfg.max && !quiet)
        .with_drag_and_drop(true)
        .with_icon(egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() });
    if quiet {
        // far outside every screen: test runs stay out of the way, and the hidden start is never seen
        view = view.with_position([200.0, 9000.0]);
    }
    let opt = eframe::NativeOptions { viewport: view, centered: !quiet, renderer: eframe::Renderer::Glow, multisampling: 0, depth_buffer: 0, stencil_buffer: 0, persist_window: false, clipboard_shortcuts: false, ..Default::default() };
    if let Err(e) = eframe::run_native("Stow", opt, Box::new(move |cc| Ok(Box::new(app::App::new(cc, args, select, pick, background, only)?)))) {
        system::message(&format!("Stow could not start.\n\n{e}"));
    }
}

/// A scripted test run: off the screen, and it opens nothing for real.
pub fn testing() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var_os("STOW_SCRIPT").is_some())
}
