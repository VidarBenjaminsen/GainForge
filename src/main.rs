#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analyze;
mod app;
mod audio;
mod demo;
mod dialog;
mod logo;
mod model;
mod mp3;
mod persist;
mod theme;
mod ui;
mod update;
mod wavio;

#[cfg(windows)]
mod tray;

fn main() {
    ui::run();
}
