// Release builds on Windows open no console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::ViewportBuilder;
use modality_emulator::config;
use modality_emulator::ui::{APP_NAME, Window};

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../packaging/icon.png"));
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1200.0, 760.0])
            // the name of the .desktop file, by which Linux finds the icon in the task bar
            .with_app_id("modality-emulator")
            .with_icon(icon.unwrap_or_default()),
        ..Default::default()
    };
    let dir = config::directory().and_then(|dir| {
        config::create(&dir)?;
        Ok(dir)
    });
    match dir {
        Ok(dir) => eframe::run_native(
            APP_NAME,
            options,
            Box::new(|cc| Ok(Box::new(Window::open(&cc.egui_ctx, dir)?))),
        ),
        // there may be no console to say it on
        Err(error) => eframe::run_ui_native(APP_NAME, options, move |ui, _frame| {
            ui.label(format!(
                "There is no place for settings and exams: {error:#}"
            ));
        }),
    }
}
