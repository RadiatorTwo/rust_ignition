//! Ignition's launcher: recomp_kit's launcher (installs from a CD image, the settings of
//! `Game::options`, backups, Play) in a look of its own after the game's menus (look.rs). It
//! goes next to the game's program:
//!
//! ```text
//! cargo build --release                                  (the game: target/release/rust_ignition)
//! cargo build --release --manifest-path launcher/Cargo.toml
//! ```
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod look;

fn main() -> launcher::eframe::Result {
    let mut l = launcher::Launcher::new(&rust_ignition::GAME, look::IgnitionLook, "rust_ignition");
    l.version = env!("CARGO_PKG_VERSION");
    l.icon = Some(look::icon());
    launcher::run(l)
}
