// No console window behind the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod draw;
mod finger;
mod gobo;
mod icons;
mod lang;
mod menu;
mod stage;
#[cfg(test)]
mod shots;
#[cfg(test)]
mod tests;
mod theme;
mod things;
mod wheel;

use app::App;
use eframe::egui;

/// Linux finds the icon of a window through the .desktop file of this name.
pub(crate) const ID: &str = "app.lichtpult.Lichtpult";

/// macOS takes the icon from the app bundle and fits it to the others in the
/// Dock, so ours is only set when there is no bundle.
fn icon() -> egui::IconData {
    let bundled = std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"));
    if bundled { Default::default() } else { theme::icon() }
}

fn main() -> eframe::Result {
    let file = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    lichtpult_live::library::take_over();
    let dir = lichtpult_live::library::folder().and_then(|d| Some(d.parent()?.to_path_buf()));
    lang::speak(dir.as_ref().and_then(|d| lang::chosen(&d.join("settings.json"))).unwrap_or_else(lang::of_computer));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Lichtpult").with_app_id(ID)
            .with_icon(icon())
            // On a Mac our toolbar is the title bar.
            .with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false)
            .with_inner_size([1380.0, 860.0]).with_min_inner_size([820.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native("Lichtpult", options, Box::new(move |cc| {
        let mut app = App::new(&cc.egui_ctx, Default::default(), vec![], true);
        app.asks_finger(finger::asker());
        app.guarded_by(dir.as_ref().map(|d| d.join("lock.json")));
        app.remember(dir.as_ref().map(|d| d.join("last.json")));
        app.remember_assistant(dir.as_ref().map(|d| d.join("assistant.json")));
        if let Some(f) = file {
            app.open(&f);
        }
        app.welcome(dir.map(|d| d.join("settings.json")));
        Ok(Box::new(app))
    }))
}
