// REFLAY — personal Hypixel Bedwars overlay. Made by refrased.
// Windows release builds get no console window behind the overlay.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod api;
mod app;
mod config;
mod demo;
mod hotkey;
mod logparse;
mod session;
mod stats;
mod tail;
mod threat;

use eframe::egui;
use std::io::Write;

/// Crash handler from the first build: write crash.log next to the exe
/// AND in the config dir (%LOCALAPPDATA%\REFLAY on Windows). Panic
/// payloads only — config/API key are never included.
fn install_crash_handler() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = format!(
            "REFLAY crash at {} ms\n{}\n",
            api::now_ms(),
            info
        );
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join("crash.log"))
                {
                    let _ = f.write_all(message.as_bytes());
                }
            }
        }
        let dir = config::config_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("crash.log"))
        {
            let _ = f.write_all(message.as_bytes());
        }
        default_hook(info);
    }));
}

fn main() -> eframe::Result<()> {
    install_crash_handler();
    let cfg = config::Config::load();

    let viewport = egui::ViewportBuilder::default()
        .with_title("REFLAY — Bedwars overlay")
        .with_inner_size([cfg.window_width.max(560.0), cfg.window_height.max(300.0)])
        .with_min_inner_size([560.0, 300.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true)
        .with_window_level(if cfg.always_on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        })
        .with_mouse_passthrough(false);

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "REFLAY",
        options,
        Box::new(move |cc| Ok(Box::new(app::ReflayApp::new(cc, cfg)))),
    )
}
