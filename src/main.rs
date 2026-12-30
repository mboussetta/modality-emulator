// Release builds on Windows open no console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::{Ui, ViewportBuilder};

const APP_NAME: &str = "DICOM Modality Emulator";

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_inner_size([1100.0, 700.0]),
        ..Default::default()
    };
    eframe::run_ui_native(APP_NAME, options, |ui, _frame| window(ui))
}

fn window(ui: &mut Ui) {
    ui.heading(APP_NAME);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, RawInput, Shape};

    #[test]
    fn window_shows_the_app_name() {
        let mut output = Context::default().run_ui(RawInput::default(), window);
        output.textures_delta.clear(); // no renderer here; egui panics if they are dropped unapplied
        let shows_name = output.shapes.iter().any(|s| match &s.shape {
            Shape::Text(t) => t.galley.text() == APP_NAME,
            _ => false,
        });
        assert!(shows_name);
    }
}
