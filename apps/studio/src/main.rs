//! Skin Studio: one window, one big live gameplay view, lazer-style settings on the side.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
#[cfg(test)]
mod audit;
mod blur;
mod element_creator;
mod export;
mod maps;
mod motion;
mod skin_editor;
mod skin_ini;
mod paths;
mod state;
mod studio;
mod theme;
mod tour;
mod ui;

fn main() {
    app::run();
}
