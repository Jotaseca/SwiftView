#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod canvas;
mod editor;
mod highlight;
mod icon;
mod layout;
#[cfg(target_os = "macos")]
mod macos_menu;
mod palette;
mod persistence;
mod theme;
mod toolbar;
mod tree;
mod watcher;

use std::path::PathBuf;

use app::SwiftViewApp;

fn main() -> eframe::Result {
    let initial_dir = std::env::args_os().nth(1).map(PathBuf::from);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SwiftView")
            .with_icon(icon::window_icon())
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([820.0, 540.0]),
        ..Default::default()
    };

    eframe::run_native(
        "SwiftView",
        options,
        Box::new(move |_cc| Ok(Box::new(SwiftViewApp::new(initial_dir)))),
    )
}
