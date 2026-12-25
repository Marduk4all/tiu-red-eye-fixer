//! TIU Red-Eye Fixer – Oberfläche.
// Unter Windows kein Konsolenfenster öffnen.
#![cfg_attr(windows, windows_subsystem = "windows")]

use tiu_red_eye_fixer_gui::app::{APP_NAME, App, VERSION, WINDOW_TITLE};

fn main() -> eframe::Result {
    // Ordner aus der Kommandozeile bzw. auf das Programm-Icon gezogen (macOS)
    tiu_red_eye_fixer_gui::open_files::install();
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(format!("{WINDOW_TITLE} · v{VERSION}"))
        .with_inner_size([1100.0, 800.0])
        .with_min_inner_size([760.0, 520.0])
        .with_drag_and_drop(true);
    // Fenster-/Dock-Icon in voller Auflösung.
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon.png"))
    {
        viewport = viewport.with_icon(icon);
    }
    eframe::run_native(
        APP_NAME,
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
