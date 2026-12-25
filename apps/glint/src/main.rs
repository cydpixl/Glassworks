#![windows_subsystem = "windows"]
//! Glint, a phone as a webcam.
//!   glint                   opens it, in the window that is already there if there is one
//!   glint --background      starts hidden and ready (this is what runs with Windows)
//!   glint --install / --uninstall
mod app;
mod dev;
mod engine;
#[allow(dead_code)]
mod glass;
mod hub;
#[path = "../shared/lane.rs"]
mod lane;
mod look;
mod mind;
mod net;
mod panels;
mod settings;
mod system;
mod tape;
mod ui;
mod video;
mod view;

use eframe::egui;

fn main() {
    let first = std::env::args().nth(1).unwrap_or_default();
    match first.as_str() {
        "--install" => {
            if let Err(e) = system::install() {
                system::message(&e);
                std::process::exit(1);
            }
            return;
        }
        "--uninstall" => return system::uninstall(),
        _ => {}
    }
    let background = first == "--background";
    let Some(only) = system::Only::claim() else {
        if !background {
            system::tell_running(&system::Message { show: true, quit: false });
        }
        return;
    };
    let cfg = system::Cfg::load();
    let size = std::env::var("GLINT_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(a, b)| Some([a.parse().ok()?, b.parse().ok()?]))).unwrap_or(cfg.size);
    let icon = image::load_from_memory(include_bytes!("../assets/icon-64.png")).map(|i| i.into_rgba8()).unwrap_or_default();
    let quiet = testing() || background;
    let mut view = egui::ViewportBuilder::default()
        .with_title("Glint")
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
    let opt = eframe::NativeOptions { viewport: view, centered: !quiet, renderer: eframe::Renderer::Glow, multisampling: 0, depth_buffer: 0, stencil_buffer: 0, persist_window: false, ..Default::default() };
    if let Err(e) = eframe::run_native("Glint", opt, Box::new(move |cc| Ok(Box::new(app::App::new(cc, cfg, background, only)?)))) {
        system::message(&format!("Glint could not start.\n\n{e}"));
    }
}

/// A scripted test run: off the screen, and it changes nothing for real.
pub fn testing() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var_os("GLINT_SCRIPT").is_some())
}
