mod loader;
#[cfg(target_os = "macos")]
mod native_menu;
mod viewer;

use std::path::PathBuf;

fn main() -> eframe::Result {
    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("MacView")
            .with_inner_size([1100.0, 760.0])
            .with_min_inner_size([320.0, 240.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "MacView",
        options,
        Box::new(move |cc| Ok(Box::new(viewer::ViewerApp::new(cc, initial_path.clone())?))),
    )
}
