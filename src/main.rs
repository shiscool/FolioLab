#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use app::PaperApp;
use eframe::egui;
use std::sync::Arc;

mod ai;
mod app;
mod backup;
mod citations;
mod collab;
mod community;
mod community_export;
mod database;
mod evidence;
mod fonts;
mod i18n;
mod icons;
mod markdown;
#[path = "ui/markdown_editor.rs"]
mod markdown_editor;
mod models;
mod pdf_tools;
mod reader;
mod theme;
mod updater;
mod wallpaper;
mod win_hooks;
mod word_bridge;

fn load_window_icon() -> Option<Arc<egui::IconData>> {
    const EMBEDDED_ICO: &[u8] = include_bytes!("../assets/app.ico");
    // Extract the largest embedded PNG frame from our multi-size ICO (always decodes cleanly for taskbar/titlebar)
    let png_sig: &[u8] = b"\x89PNG\r\n\x1a\n";
    let mut best: Option<(u32, image::RgbaImage)> = None;
    let mut pos = 0;
    while let Some(rel) = EMBEDDED_ICO[pos..].windows(png_sig.len()).position(|w| w == png_sig) {
        let start = pos + rel;
        if let Ok(img) = image::load_from_memory_with_format(&EMBEDDED_ICO[start..], image::ImageFormat::Png) {
            let rgba = img.to_rgba8();
            let area = rgba.width() * rgba.height();
            if best.as_ref().is_none_or(|(b_area, _)| area > *b_area) {
                best = Some((area, rgba));
            }
        }
        pos = start + png_sig.len();
    }
    let rgba = best
        .map(|(_, img)| img)
        .or_else(|| image::load_from_memory(EMBEDDED_ICO).ok().map(|i| i.to_rgba8()))?;
    let (width, height) = rgba.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    }))
}

fn main() -> eframe::Result<()> {
    let app = PaperApp::new().unwrap_or_else(|error| {
        eprintln!("Could not open the local library: {error}");
        std::process::exit(1);
    });
    let (saved_pos, saved_size) = app.saved_main_window_rect();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(saved_size.unwrap_or([1440.0, 900.0]))
        .with_min_inner_size([1040.0, 680.0])
        .with_decorations(false)
        .with_transparent(false);
    if let Some(pos) = saved_pos {
        viewport = viewport.with_position(pos);
    }
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Local Paper Vault",
        options,
        Box::new(move |creation_context| {
            let defs = fonts::build_font_definitions(
                app.font_data_dir(),
                app.ui_font_preset,
                &app.custom_font_path,
            );
            creation_context.egui_ctx.set_fonts(defs);
            Ok(Box::new(app))
        }),
    )
}
