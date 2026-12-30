#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use app::PaperApp;
use eframe::egui;
use std::fs;
use std::sync::Arc;

mod ai;
mod app;
mod backup;
mod citations;
mod collab;
mod community;
mod database;
mod evidence;
mod i18n;
mod icons;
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
    let img = image::load_from_memory(EMBEDDED_ICO).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: img.into_raw(),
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
            let cjk_candidates = [
                "C:/Windows/Fonts/msyh.ttc",
                "C:/Windows/Fonts/msyh.TTF",
                "C:/Windows/Fonts/msyh.ttf",
                "C:/Windows/Fonts/simhei.ttf",
            ];
            let emoji_candidates = [
                ("paper-vault-emoji", "C:/Windows/Fonts/seguiemj.ttf"),
                ("paper-vault-symbol", "C:/Windows/Fonts/seguisym.ttf"),
            ];
            let mut fonts = egui::FontDefinitions::default();
            let mut custom_order: Vec<String> = Vec::new();
            if let Some(bytes) = cjk_candidates.iter().find_map(|p| fs::read(p).ok()) {
                fonts.font_data.insert(
                    "paper-vault-cjk".to_owned(),
                    egui::FontData::from_owned(bytes).into(),
                );
                custom_order.push("paper-vault-cjk".to_owned());
            }
            for (name, path) in emoji_candidates {
                if let Ok(bytes) = fs::read(path) {
                    fonts.font_data.insert(
                        name.to_owned(),
                        egui::FontData::from_owned(bytes).into(),
                    );
                    custom_order.push(name.to_owned());
                }
            }
            if !custom_order.is_empty() {
                for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                    let list = fonts.families.entry(family).or_default();
                    for (idx, font_name) in custom_order.iter().enumerate() {
                        list.insert(idx, font_name.clone());
                    }
                }
                creation_context.egui_ctx.set_fonts(fonts);
            }
            Ok(Box::new(app))
        }),
    )
}
