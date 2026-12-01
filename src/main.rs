#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod db;
mod images;
mod import;
mod model;
mod update;

use eframe::egui;
use std::sync::Arc;

/// Memory-map a system font. The pages are file-backed and shared with other apps, and Windows
/// only loads the parts that are actually used, so even the 12 MB emoji font costs very little RAM.
fn map_font(path: &std::path::Path) -> Option<&'static [u8]> {
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: system font files aren't modified while in use; the map lives for the whole run.
    let map = unsafe { memmap2::Mmap::map(&file) }.ok()?;
    let map: &'static memmap2::Mmap = Box::leak(Box::new(map));
    Some(&map[..])
}

/// Use the system fonts (Segoe UI, Consolas, Segoe UI Emoji/Symbol on Windows) and fall back to
/// egui's small bundled fonts on other systems.
fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let dir = std::env::var_os("WINDIR")
        .map(|w| std::path::PathBuf::from(w).join("Fonts"))
        .unwrap_or_default();
    let mut load = |name: &str, file: &str, scale: f32| -> Option<String> {
        let bytes = map_font(&dir.join(file))?;
        let data = egui::FontData::from_static(bytes).tweak(egui::FontTweak { scale, ..Default::default() });
        fonts.font_data.insert(name.into(), Arc::new(data));
        Some(name.to_string())
    };
    let ui = load("ui", "segoeui.ttf", 1.0);
    // Semibold (600) for emphasis; Segoe UI Bold only if Semibold is missing.
    let bold = load("ui-bold", "seguisb.ttf", 1.0).or_else(|| load("ui-bold", "segoeuib.ttf", 1.0));
    let mono = load("mono", "consola.ttf", 1.0);
    let symbols: Vec<String> = [load("emoji", "seguiemj.ttf", 0.92), load("symbols", "seguisym.ttf", 1.0)].into_iter().flatten().collect();

    let builtin = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    // Order: the system UI font, then system emoji/symbols, then egui's small bundled fonts as a
    // last resort (they also cover emoji on systems without Segoe UI Emoji).
    let family = |primary: Option<String>| -> Vec<String> {
        primary.into_iter().chain(symbols.iter().cloned()).chain(builtin.iter().cloned()).collect()
    };
    let mono_builtin = fonts.families.get(&egui::FontFamily::Monospace).cloned().unwrap_or_default();
    let mono_fam: Vec<String> = mono.into_iter().chain(symbols.iter().cloned()).chain(mono_builtin).collect();
    fonts.families.insert(egui::FontFamily::Proportional, family(ui));
    fonts.families.insert(egui::FontFamily::Name("bold".into()), family(bold));
    fonts.families.insert(egui::FontFamily::Monospace, mono_fam);
    ctx.set_fonts(fonts);
}

/// Only one copy of Nation may run at a time; two copies would overwrite each other's saves.
/// The lock is an open file that Windows won't let a second process open; it's released on exit.
#[cfg(windows)]
fn single_instance(dir: &std::path::Path) -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(dir.join("nation.lock")).ok()
}

#[cfg(not(windows))]
fn single_instance(dir: &std::path::Path) -> Option<std::fs::File> {
    std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(dir.join("nation.lock")).ok()
}

/// Match the AppUserModelID the installer puts on the Start menu shortcut, so Windows treats the
/// window and the shortcut as the same app (taskbar grouping, pinning, jump lists).
#[cfg(windows)]
fn set_app_id() {
    let id: Vec<u16> = "com.subtlemoon.nation".encode_utf16().chain(Some(0)).collect();
    unsafe { windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
}

#[cfg(not(windows))]
fn set_app_id() {}

fn main() -> eframe::Result {
    set_app_id();
    let dir = model::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let Some(_lock) = single_instance(&dir) else {
        already_running();
        return Ok(());
    };
    let path = dir.join("workspace.json");
    let ws = model::Workspace::load(&path);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Nation")
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([480.0, 360.0])
            .with_app_id("com.subtlemoon.nation")
            .with_icon(egui::IconData { rgba: include_bytes!("../icons/icon-64.rgba").to_vec(), width: 64, height: 64 }),
        ..Default::default()
    };
    eframe::run_native(
        "Nation",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            app::style(&cc.egui_ctx);
            Ok(Box::new(app::App::new(cc.egui_ctx.clone(), ws, path)))
        }),
    )
}

#[cfg(windows)]
fn already_running() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (text, title) = (wide("Nation is already open."), wide("Nation"));
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION) };
}

#[cfg(not(windows))]
fn already_running() {
    eprintln!("Nation is already open.");
}
