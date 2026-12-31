//! Local UI font manager supporting System Default, 6 open-source free Chinese fonts
//! (downloaded on-demand to local `<data_dir>/fonts/`), and user-selected local `.ttf/.otf/.ttc` files.
//! 100% local storage — zero server data or traffic.

use eframe::egui;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum UiFontPreset {
    #[default]
    System,
    HarmonyOsSans,
    MiSans,
    LxgwWenKai,
    NotoSansSc,
    NotoSerifSc,
    SmileySans,
    Custom,
}

impl UiFontPreset {
    pub const DOWNLOADABLE: &'static [Self] = &[
        Self::System,
        Self::HarmonyOsSans,
        Self::MiSans,
        Self::LxgwWenKai,
        Self::NotoSansSc,
        Self::NotoSerifSc,
        Self::SmileySans,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::HarmonyOsSans => "harmonyos_sans",
            Self::MiSans => "misans",
            Self::LxgwWenKai => "lxgw_wenkai",
            Self::NotoSansSc => "noto_sans_sc",
            Self::NotoSerifSc => "noto_serif_sc",
            Self::SmileySans => "smiley_sans",
            Self::Custom => "custom",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim() {
            "harmonyos_sans" => Self::HarmonyOsSans,
            "misans" => Self::MiSans,
            "lxgw_wenkai" => Self::LxgwWenKai,
            "noto_sans_sc" => Self::NotoSansSc,
            "noto_serif_sc" => Self::NotoSerifSc,
            "smiley_sans" => Self::SmileySans,
            "custom" => Self::Custom,
            _ => Self::System,
        }
    }

    pub fn label(self, is_zh: bool) -> &'static str {
        match self {
            Self::System => if is_zh { "系统默认（微软雅黑）" } else { "System Default" },
            Self::HarmonyOsSans => "HarmonyOS Sans SC",
            Self::MiSans => "MiSans",
            Self::LxgwWenKai => if is_zh { "霞鹜文楷 (LXGW WenKai)" } else { "LXGW WenKai" },
            Self::NotoSansSc => if is_zh { "思源黑体 (Noto Sans SC)" } else { "Noto Sans SC" },
            Self::NotoSerifSc => if is_zh { "思源宋体 (Noto Serif SC)" } else { "Noto Serif SC" },
            Self::SmileySans => if is_zh { "得意黑 (Smiley Sans)" } else { "Smiley Sans" },
            Self::Custom => if is_zh { "自定义本地字体" } else { "Custom Local Font" },
        }
    }

    pub fn tagline(self, is_zh: bool) -> &'static str {
        match self {
            Self::System => if is_zh { "Windows 内置" } else { "Built-in" },
            Self::HarmonyOsSans => if is_zh { "圆润现代 · 桌面首选" } else { "Clean modern UI" },
            Self::MiSans => if is_zh { "极简干练 · 清晰利落" } else { "Crisp geometric" },
            Self::LxgwWenKai => if is_zh { "温润书卷 · 暖纸绝配" } else { "Editorial Kai" },
            Self::NotoSansSc => if is_zh { "修长全能 · 字符最全" } else { "Full CJK sans" },
            Self::NotoSerifSc => if is_zh { "经典衬线 · 期刊质感" } else { "Academic serif" },
            Self::SmileySans => if is_zh { "微斜人文 · 个性风格" } else { "Expressive display" },
            Self::Custom => if is_zh { "本地 .ttf/.otf/.ttc" } else { "Local font file" },
        }
    }

    pub fn cache_filename(self) -> Option<&'static str> {
        match self {
            Self::System | Self::Custom => None,
            Self::HarmonyOsSans => Some("HarmonyOS_Sans_SC_Regular.ttf"),
            Self::MiSans => Some("MiSans-Regular.ttf"),
            Self::LxgwWenKai => Some("LXGWWenKai-Regular.ttf"),
            Self::NotoSansSc => Some("NotoSansSC-Regular.ttf"),
            Self::NotoSerifSc => Some("NotoSerifSC-Regular.ttf"),
            Self::SmileySans => Some("SmileySans-Oblique.ttf"),
        }
    }

    /// Reliable open-source CDN / GitHub release mirrors for each free font.
    pub fn download_urls(self) -> &'static [&'static str] {
        match self {
            Self::System | Self::Custom => &[],
            Self::HarmonyOsSans => &[
                "https://cdn.jsdelivr.net/gh/irozhi/HarmonyOS-Sans@main/HarmonyOS_Sans_SC/HarmonyOS_Sans_SC_Regular.ttf",
                "https://raw.githubusercontent.com/irozhi/HarmonyOS-Sans/main/HarmonyOS_Sans_SC/HarmonyOS_Sans_SC_Regular.ttf",
            ],
            Self::MiSans => &[
                "https://cdn.jsdelivr.net/gh/HyperOS-Font/MiSans@main/MiSans-Regular.ttf",
                "https://cdn.jsdelivr.net/gh/dsy4567/MiSans@main/MiSans-Regular.ttf",
            ],
            Self::LxgwWenKai => &[
                "https://cdn.jsdelivr.net/gh/lxgw/LxgwWenKai@main/fonts/TTF/LXGWWenKai-Regular.ttf",
                "https://raw.githubusercontent.com/lxgw/LxgwWenKai/main/fonts/TTF/LXGWWenKai-Regular.ttf",
            ],
            Self::NotoSansSc => &[
                "https://cdn.jsdelivr.net/gh/google/fonts@main/ofl/notosanssc/NotoSansSC%5Bwght%5D.ttf",
                "https://raw.githubusercontent.com/google/fonts/main/ofl/notosanssc/NotoSansSC%5Bwght%5D.ttf",
            ],
            Self::NotoSerifSc => &[
                "https://cdn.jsdelivr.net/gh/google/fonts@main/ofl/notoserifsc/NotoSerifSC%5Bwght%5D.ttf",
                "https://raw.githubusercontent.com/google/fonts/main/ofl/notoserifsc/NotoSerifSC%5Bwght%5D.ttf",
            ],
            Self::SmileySans => &[
                "https://cdn.jsdelivr.net/gh/atelier-anchor/smiley-sans@main/output/SmileySans-Oblique.ttf",
                "https://github.com/atelier-anchor/smiley-sans/releases/latest/download/SmileySans-Oblique.ttf",
            ],
        }
    }
}

pub(crate) fn fonts_dir(data_dir: &Path) -> PathBuf {
    let dir = data_dir.join("fonts");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub(crate) fn cached_font_path(data_dir: &Path, preset: UiFontPreset, custom_path: &str) -> Option<PathBuf> {
    match preset {
        UiFontPreset::System => None,
        UiFontPreset::Custom => {
            let p = PathBuf::from(custom_path.trim());
            p.is_file().then_some(p)
        }
        other => other.cache_filename().map(|name| fonts_dir(data_dir).join(name)),
    }
}

/// Structural SFNT / TrueType Collection validation (rejects HTML/JSON/corrupt/truncated payloads fast).
fn validate_sfnt_face(bytes: &[u8], offset: usize) -> bool {
    if bytes.len() < offset.saturating_add(12) {
        return false;
    }
    let tag = &bytes[offset..offset + 4];
    if tag != b"\x00\x01\x00\x00" && tag != b"OTTO" && tag != b"true" {
        return false;
    }
    let num_tables = u16::from_be_bytes([bytes[offset + 4], bytes[offset + 5]]) as usize;
    if num_tables == 0 || num_tables > 512 {
        return false;
    }
    let dir_end = offset.saturating_add(12).saturating_add(num_tables * 16);
    if dir_end > bytes.len() {
        return false;
    }
    let mut has_head = false;
    let mut has_hhea = false;
    let mut has_maxp = false;
    let mut has_cmap = false;
    for i in 0..num_tables {
        let rec = offset + 12 + i * 16;
        let t_tag = &bytes[rec..rec + 4];
        let t_off = u32::from_be_bytes([bytes[rec + 8], bytes[rec + 9], bytes[rec + 10], bytes[rec + 11]]) as usize;
        let t_len = u32::from_be_bytes([bytes[rec + 12], bytes[rec + 13], bytes[rec + 14], bytes[rec + 15]]) as usize;
        if t_off.checked_add(t_len).is_none_or(|end| end > bytes.len()) {
            return false;
        }
        match t_tag {
            b"head" => has_head = t_len >= 54,
            b"hhea" => has_hhea = t_len >= 36,
            b"maxp" => has_maxp = t_len >= 6,
            b"cmap" => has_cmap = t_len >= 4,
            _ => {}
        }
    }
    has_head && has_hhea && has_maxp && has_cmap
}

fn validate_sfnt_structure(bytes: &[u8]) -> bool {
    if bytes.len() < 64 {
        return false;
    }
    if &bytes[0..4] == b"ttcf" {
        if bytes.len() < 16 {
            return false;
        }
        let num_fonts = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        if num_fonts == 0 || num_fonts > 64 || bytes.len() < 12 + num_fonts * 4 {
            return false;
        }
        let first_off = u32::from_be_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
        validate_sfnt_face(bytes, first_off)
    } else {
        validate_sfnt_face(bytes, 0)
    }
}

/// Strictly validate font bytes (structure + real epaint/ab_glyph parse & layout inside an initialized
/// offscreen egui frame) so corrupt fonts NEVER panic UI while valid TrueType/OpenType/TTC fonts ALWAYS pass.
pub(crate) fn validate_font_bytes(bytes: &[u8]) -> bool {
    if !validate_sfnt_structure(bytes) {
        return false;
    }
    let owned = bytes.to_vec();
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let mut defs = egui::FontDefinitions::empty();
        defs.font_data
            .insert("probe".to_owned(), egui::FontData::from_owned(owned).into());
        defs.families
            .insert(egui::FontFamily::Proportional, vec!["probe".to_owned()]);
        let ctx = egui::Context::default();
        ctx.set_fonts(defs);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            ctx.fonts(|f| {
                let _ = f.layout_no_wrap(
                    "Abc测试".to_owned(),
                    egui::FontId::proportional(14.0),
                    egui::Color32::WHITE,
                );
            });
        });
    }))
    .is_ok()
}

pub(crate) fn validate_font_file(path: &Path) -> bool {
    fs::read(path).is_ok_and(|bytes| validate_font_bytes(&bytes))
}

pub(crate) fn is_font_ready(data_dir: &Path, preset: UiFontPreset, custom_path: &str) -> bool {
    match preset {
        UiFontPreset::System => true,
        UiFontPreset::Custom => cached_font_path(data_dir, preset, custom_path)
            .is_some_and(|p| validate_font_file(&p)),
        _ => cached_font_path(data_dir, preset, custom_path).is_some_and(|p| {
            if !p.is_file() {
                return false;
            }
            if validate_font_file(&p) {
                true
            } else {
                // Quarantine/remove corrupt cached file so future downloads retry cleanly
                let _ = fs::remove_file(&p);
                false
            }
        }),
    }
}

/// Build `egui::FontDefinitions` with the selected local/downloaded UI font first,
/// followed by Windows CJK (`msyh.ttc`), Emoji (`seguiemj.ttf`), Symbol (`seguisym.ttf`),
/// and a dedicated `FontFamily::Name("bold")` for true Markdown `**bold**` rendering.
pub(crate) fn build_font_definitions(
    data_dir: &Path,
    preset: UiFontPreset,
    custom_path: &str,
) -> egui::FontDefinitions {
    let cjk_candidates = [
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/msyh.TTF",
        "C:/Windows/Fonts/msyh.ttf",
        "C:/Windows/Fonts/simhei.ttf",
    ];
    let cjk_bold_candidates = [
        "C:/Windows/Fonts/msyhbd.ttc",
        "C:/Windows/Fonts/msyhbd.ttf",
        "C:/Windows/Fonts/segoeuib.ttf",
    ];
    let emoji_candidates = [
        ("paper-vault-emoji", "C:/Windows/Fonts/seguiemj.ttf"),
        ("paper-vault-symbol", "C:/Windows/Fonts/seguisym.ttf"),
    ];

    let mut fonts = egui::FontDefinitions::default();
    let mut custom_order: Vec<String> = Vec::new();
    let mut bold_order: Vec<String> = Vec::new();

    if let Some(path) = cached_font_path(data_dir, preset, custom_path) {
        if let Ok(bytes) = fs::read(&path) {
            if validate_font_bytes(&bytes) {
                fonts.font_data.insert(
                    "paper-vault-ui-font".to_owned(),
                    egui::FontData::from_owned(bytes).into(),
                );
                custom_order.push("paper-vault-ui-font".to_owned());
            } else if preset != UiFontPreset::Custom {
                let _ = fs::remove_file(&path);
            }
        }
    }

    if let Some(bytes) = cjk_candidates.iter().find_map(|p| fs::read(p).ok()) {
        fonts.font_data.insert(
            "paper-vault-cjk".to_owned(),
            egui::FontData::from_owned(bytes).into(),
        );
        custom_order.push("paper-vault-cjk".to_owned());
    }
    if let Some(bytes) = cjk_bold_candidates.iter().find_map(|p| fs::read(p).ok()) {
        fonts.font_data.insert(
            "paper-vault-cjk-bold".to_owned(),
            egui::FontData::from_owned(bytes).into(),
        );
        bold_order.push("paper-vault-cjk-bold".to_owned());
    }
    for (name, path) in emoji_candidates {
        if let Ok(bytes) = fs::read(path) {
            fonts.font_data.insert(
                name.to_owned(),
                egui::FontData::from_owned(bytes).into(),
            );
            custom_order.push(name.to_owned());
            bold_order.push(name.to_owned());
        }
    }

    if !custom_order.is_empty() {
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            let list = fonts.families.entry(family).or_default();
            for (idx, font_name) in custom_order.iter().enumerate() {
                list.insert(idx, font_name.clone());
            }
        }
        let mut bold_family = bold_order;
        if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional) {
            for f in prop {
                if !bold_family.contains(f) {
                    bold_family.push(f.clone());
                }
            }
        }
        fonts
            .families
            .insert(egui::FontFamily::Name("bold".into()), bold_family);

        // Register individual preview font families for all already-cached presets so every font card
        // renders its own live typeface sample side-by-side!
        let fallback_list: Vec<String> = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for &cand in UiFontPreset::DOWNLOADABLE {
            if cand == UiFontPreset::System {
                let mut sys_fam = Vec::new();
                if fonts.font_data.contains_key("paper-vault-cjk") {
                    sys_fam.push("paper-vault-cjk".to_owned());
                }
                for f in &fallback_list {
                    if f != "paper-vault-ui-font" && !sys_fam.contains(f) {
                        sys_fam.push(f.clone());
                    }
                }
                fonts.families.insert(
                    egui::FontFamily::Name(format!("preview_{}", cand.as_str()).into()),
                    sys_fam,
                );
            } else if let Some(path) = cached_font_path(data_dir, cand, "") {
                if let Ok(bytes) = fs::read(&path) {
                    if validate_font_bytes(&bytes) {
                        let key = format!("preview_font_{}", cand.as_str());
                        fonts
                            .font_data
                            .insert(key.clone(), egui::FontData::from_owned(bytes).into());
                        let mut fam = vec![key];
                        for f in &fallback_list {
                            if f != "paper-vault-ui-font" && !fam.contains(f) {
                                fam.push(f.clone());
                            }
                        }
                        fonts.families.insert(
                            egui::FontFamily::Name(format!("preview_{}", cand.as_str()).into()),
                            fam,
                        );
                    } else {
                        let _ = fs::remove_file(&path);
                    }
                }
            }
        }
    }

    fonts
}

pub(crate) fn spawn_font_download(
    data_dir: PathBuf,
    preset: UiFontPreset,
) -> mpsc::Receiver<Result<UiFontPreset, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let Some(filename) = preset.cache_filename() else {
            let _ = tx.send(Ok(preset));
            return;
        };
        let dest = fonts_dir(&data_dir).join(filename);
        if dest.is_file() {
            if validate_font_file(&dest) {
                let _ = tx.send(Ok(preset));
                return;
            }
            let _ = fs::remove_file(&dest);
        }
        let agent = ureq::AgentBuilder::new()
            .timeout(std::time::Duration::from_secs(60))
            .user_agent("FolioLab-FontDownloader/1.0")
            .build();
        let mut last_err = String::from("无可用下载地址");
        for url in preset.download_urls() {
            match agent.get(*url).call() {
                Ok(resp) => {
                    let mut bytes = Vec::new();
                    match std::io::Read::read_to_end(&mut resp.into_reader(), &mut bytes) {
                        Ok(_) if validate_font_bytes(&bytes) => {
                            let tmp = dest.with_extension("tmp");
                            if let Err(e) = fs::write(&tmp, &bytes) {
                                last_err = format!("写入字体文件失败：{e}");
                                continue;
                            }
                            if let Err(e) = fs::rename(&tmp, &dest) {
                                let _ = fs::remove_file(&tmp);
                                last_err = format!("保存字体文件失败：{e}");
                                continue;
                            }
                            let _ = tx.send(Ok(preset));
                            return;
                        }
                        Ok(_) => last_err = "下载的字体文件无效或已损坏".to_owned(),
                        Err(e) => last_err = format!("读取字体数据失败：{e}"),
                    }
                }
                Err(ureq::Error::Status(code, _)) => last_err = format!("HTTP {code}"),
                Err(e) => last_err = format!("网络错误：{e}"),
            }
        }
        let _ = tx.send(Err(format!("下载 {} 失败（{last_err}），可尝试手动选择本地字体文件", preset.label(true))));
    });
    rx
}
