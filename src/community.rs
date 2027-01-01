//! Local + Cloud Public Library Pools, Academic Blog, Message Center (Bilibili/WeChat style),
//! User Profiles (Weibo/Douyin style), Media/GIF rendering, and 3,240+ Chinese schools directory.

use crate::collab::community_proto::{
    match_edu_cn_university, BlogComment, BlogPost, BookmarkEntry, DirectMessage,
    DiscussionGroupMeta, DiscussionPaperLink, EndorseCodeRecord, MessageSettings,
    NotificationItem, PoolComment, PoolFolder, PoolMemberInfo, PublicPool, PublicPoolPaper,
    ThemeVoteProposal, UniversityMembersSnapshot, UniversityTheme, VerificationProfile,
};
use crate::markdown_editor::MarkdownEditorState;
use crate::community_export::ExportDialogState;
use crate::models::now;
use crate::theme::{AccentPreset, ThemePalette, RADIUS_MD};
use eframe::egui;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Curated Ministry of Education Chinese universities & vocational colleges (3,240 entries, MIT).
const CN_SCHOOLS_RAW: &str = include_str!("../assets/cn_schools.txt");

static CN_SCHOOLS_INDEX: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();

fn cn_schools_list() -> &'static Vec<(&'static str, &'static str)> {
    CN_SCHOOLS_INDEX.get_or_init(|| {
        CN_SCHOOLS_RAW
            .lines()
            .filter_map(|line| line.split_once('|'))
            .map(|(n, c)| (n.trim(), c.trim()))
            .filter(|(n, _)| !n.is_empty())
            .collect()
    })
}

pub(crate) fn search_cn_schools(query: &str, limit: usize) -> Vec<(&'static str, &'static str)> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let list = cn_schools_list();
    let ql = q.to_lowercase();
    let mut prefix = Vec::new();
    let mut contains = Vec::new();
    for &(name, city) in list {
        let nl = name.to_lowercase();
        if nl.starts_with(&ql) {
            prefix.push((name, city));
        } else if nl.contains(&ql) || city.to_lowercase().contains(&ql) {
            contains.push((name, city));
        }
        if prefix.len() >= limit {
            break;
        }
    }
    prefix.extend(contains);
    prefix.truncate(limit);
    prefix
}

/// Strict canonical university name validation & anti-spoofing:
/// - Each university has ONE unique official full name (no abbreviations, no lookalikes).
/// - Rejects adding digits, ASCII letters, or symbols onto any university name (e.g. "西安电子科技大学1", "清华大学A").
pub(crate) fn validate_university_name(
    input: &str,
    verified_uni: Option<&str>,
) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if let Some(vu) = verified_uni.map(str::trim).filter(|s| !s.is_empty()) {
        if trimmed == vu {
            return Ok(vu.to_owned());
        }
    }
    let schools = cn_schools_list();
    if schools.iter().any(|(name, _)| *name == trimmed) {
        return Ok(trimmed.to_owned());
    }
    // Anti-impersonation check: strip digits, ASCII letters, whitespace, and punctuation
    let has_ascii_alnum = trimmed.chars().any(|c| c.is_ascii_alphanumeric());
    let stripped: String = trimmed
        .chars()
        .filter(|c| {
            !c.is_ascii_alphanumeric()
                && !c.is_whitespace()
                && !matches!(
                    c,
                    '_' | '-' | '.' | '·' | '(' | ')' | '（' | '）' | '#' | '@' | '/' | '\\'
                )
        })
        .collect();
    if !stripped.is_empty()
        && schools.iter().any(|(name, _)| {
            *name == stripped || stripped.contains(name) || name.contains(&stripped)
        })
    {
        return Err(
            "高校名称须使用唯一官方全称，禁止使用简称或在高校名后附加数字、字母及符号仿冒".into(),
        );
    }
    if has_ascii_alnum {
        return Err("高校名称不允许包含数字或英文字母，请使用官方中文全称".into());
    }
    Err("未在教育部官方高校名录中找到该校名，请填写完整官方高校全称".into())
}

/// Extract First Author + Corresponding Author (or First Author only if corresponding cannot be located).
pub(crate) fn format_authors_first_and_corr(authors: &str) -> String {
    let parts: Vec<&str> = authors
        .split([';', '；', ',', '，'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return String::new();
    }
    let first = parts[0].trim_end_matches(['*', '†', '‡']).trim();
    if parts.len() == 1 {
        return first.to_owned();
    }
    let corr = parts
        .iter()
        .skip(1)
        .find(|a| {
            let low = a.to_lowercase();
            a.contains('*')
                || a.contains('†')
                || low.contains("corresp")
                || a.contains("通讯")
        })
        .map(|a| a.trim_end_matches(['*', '†', '‡']).trim());
    if let Some(c) = corr {
        format!("{first}, {c} (通讯)")
    } else {
        format!("{first} 等")
    }
}

/// Format RFC3339 timestamp to local system time `YYYY-MM-DD HH:MM` (properly handling timezones & day boundaries).
pub(crate) fn format_short_time(iso: &str) -> String {
    let trimmed = iso.trim();
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return dt
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string();
    }
    if trimmed.len() >= 16 {
        trimmed[..16].replace('T', " ")
    } else {
        trimmed.to_owned()
    }
}

/// Clean legacy journal strings that may contain trailing `;year;;doi` chunks.
pub(crate) fn clean_pool_journal(journal: &str) -> String {
    let trimmed = journal.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some((head, rest)) = trimmed.split_once(';') {
        if rest.contains("10.") || rest.contains(";;") {
            return head.trim().to_owned();
        }
    }
    trimmed.to_owned()
}

/// Human-friendly countdown string for timed campus theme votes.
pub(crate) fn remaining_time_label(expires_at: &str) -> String {
    let Ok(exp) = chrono::DateTime::parse_from_rfc3339(expires_at) else {
        return "进行中".into();
    };
    let secs = (exp.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_seconds();
    if secs <= 0 {
        return "已截止".into();
    }
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    if days > 0 {
        format!("剩余 {days}天 {hours}小时")
    } else if hours > 0 {
        format!("剩余 {hours}小时 {mins}分")
    } else {
        format!("剩余 {}分钟", mins.max(1))
    }
}

pub(crate) const EMOJI_CATEGORIES: &[(&str, &[&str])] = &[
    (
        "常用情绪",
        &[
            "😀", "😄", "😁", "😂", "🤣", "😊", "😉", "😍", "🥳", "🤔", "😮", "😅", "😭", "😎",
            "🤯", "😴",
        ],
    ),
    (
        "手势互动",
        &[
            "👍", "👎", "👏", "🙌", "🤝", "🙏", "💪", "👌", "✌️", "🤞", "🫶", "❤️", "🔥", "✨",
            "🎉", "💯",
        ],
    ),
    (
        "科研学术",
        &[
            "📚", "📖", "📝", "🧪", "🔬", "🧬", "💻", "📊", "📈", "🧠", "💡", "🎓", "🏫", "🏆",
            "🚀", "☕",
        ],
    ),
    (
        "颜文字",
        &[
            "(ง •̀_•́)ง",
            "(｡･ω･｡)",
            "(๑•̀ㅂ•́)و✧",
            "(´･_･`)",
            "o(╥﹏╥)o",
            "(￣▽￣)ノ",
            "(✧∀✧)",
            "φ(゜▽゜*)♪",
        ],
    ),
];

/// Full-color procedural stickers (`sticker://<key>`) rendered cleanly in RGBA inside egui.
pub(crate) const COLOR_STICKERS: &[(&str, &str)] = &[
    ("smile", "开心"),
    ("heart", "点赞"),
    ("fire", "很赞"),
    ("star", "收藏"),
    ("thumbs", "牛"),
    ("bulb", "灵感"),
    ("check", "同意"),
    ("rocket", "起飞"),
    ("book", "读完"),
    ("coffee", "摸鱼"),
    ("trophy", "顶刊"),
    ("party", "祝贺"),
];

pub(crate) struct PoolEnrichResult {
    pub paper_id: String,
    pub title: String,
    pub authors: String,
    pub year: String,
    pub journal: String,
    pub doi: String,
}

/// Decoded image or animated GIF frames for inline comment/DM rendering.
pub(crate) struct DecodedMedia {
    pub frames: Vec<(egui::TextureHandle, u64)>, // (texture, delay_ms)
    pub size: egui::Vec2,
}

#[derive(Default)]
pub(crate) struct MediaCache {
    items: HashMap<String, Option<DecodedMedia>>,
    remote_dir: Option<PathBuf>,
    pending_remote: HashSet<String>,
    remote_tx: Option<mpsc::Sender<(String, Option<PathBuf>)>>,
    remote_rx: Option<mpsc::Receiver<(String, Option<PathBuf>)>>,
    remote_files: HashMap<String, Option<PathBuf>>,
    /// Set whenever the user clicks an inline image/GIF/SVG rendered via `paint_media`,
    /// so the community window can open the in-app HD Lightbox instead of launching an external app.
    pub clicked_image: Option<String>,
}

impl MediaCache {
    pub fn set_remote_cache_dir(&mut self, dir: PathBuf) {
        self.remote_dir = Some(dir);
    }

    pub fn poll_remote(&mut self) {
        if let Some(rx) = &self.remote_rx {
            while let Ok((url, path_opt)) = rx.try_recv() {
                self.pending_remote.remove(&url);
                self.remote_files.insert(url.clone(), path_opt);
                self.items.remove(&url);
            }
        }
    }

    pub fn resolve_media(&self, path: &str) -> String {
        if let Some(name) = path.strip_prefix("papers/note_media/") {
            if !name.contains(['/', '\\', ':']) && name != ".." && name != "." {
                if let Some(dir) = self
                    .remote_dir
                    .as_deref()
                    .and_then(Path::parent)
                    .and_then(Path::parent)
                {
                    return dir.join(path).to_string_lossy().to_string();
                }
            }
        }
        if let Some(name) = path.strip_prefix("community_media/") {
            if !name.contains(['/', '\\', ':']) && name != ".." && name != "." {
                if let Some(dir) = self.remote_dir.as_deref().and_then(Path::parent) {
                    return dir.join(name).to_string_lossy().to_string();
                }
            }
        }
        path.into()
    }
    pub fn texture_and_size(
        &mut self,
        ctx: &egui::Context,
        path: &str,
    ) -> Option<(egui::TextureId, egui::Vec2)> {
        let resolved = self.resolve_media(path);
        let path = resolved.as_str();
        self.poll_remote();
        if path.starts_with("http://") || path.starts_with("https://") {
            if let Some(local_opt) = self.remote_files.get(path).cloned() {
                let local = local_opt?;
                let local_str = local.to_string_lossy().into_owned();
                if !self.items.contains_key(path) {
                    let decoded = load_media_textures(ctx, &local_str);
                    self.items.insert(path.to_owned(), decoded);
                }
            } else {
                if !self.pending_remote.contains(path) {
                    self.pending_remote.insert(path.to_owned());
                    if self.remote_tx.is_none() {
                        let (tx, rx) = mpsc::channel();
                        self.remote_tx = Some(tx);
                        self.remote_rx = Some(rx);
                    }
                    if let Some(tx) = self.remote_tx.clone() {
                        let url = path.to_owned();
                        let cache_dir = self
                            .remote_dir
                            .clone()
                            .unwrap_or_else(|| std::env::temp_dir().join("foliolab_remote_media"));
                        std::thread::spawn(move || {
                            let res = download_remote_media(&url, &cache_dir);
                            let _ = tx.send((url, res));
                        });
                    }
                }
                ctx.request_repaint_after(Duration::from_millis(180));
                return None;
            }
        } else if !self.items.contains_key(path) {
            let decoded = if let Some(key) = path.strip_prefix("sticker://") {
                Some(build_color_sticker_media(ctx, key))
            } else {
                load_media_textures(ctx, path)
            };
            self.items.insert(path.to_owned(), decoded);
        }
        let media = self.items.get(path)?.as_ref()?;
        if media.frames.is_empty() {
            return None;
        }
        let tex_id = if media.frames.len() == 1 {
            media.frames[0].0.id()
        } else {
            let total_ms: u64 = media
                .frames
                .iter()
                .map(|(_, d)| (*d).max(40))
                .sum::<u64>()
                .max(100);
            let now_ms = (ctx.input(|i| i.time) * 1000.0) as u64 % total_ms;
            let mut acc = 0u64;
            let mut chosen = 0usize;
            for (idx, (_, d)) in media.frames.iter().enumerate() {
                acc += (*d).max(40);
                if now_ms < acc {
                    chosen = idx;
                    break;
                }
            }
            ctx.request_repaint_after(Duration::from_millis(60));
            media.frames[chosen].0.id()
        };
        Some((tex_id, media.size))
    }

    pub fn paint_media(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        path: &str,
        max_w: f32,
        max_h: f32,
    ) -> Option<egui::Response> {
        let (tex_id, size) = self.texture_and_size(ctx, path)?;
        let is_sticker = path.starts_with("sticker://");
        let (mw, mh) = if is_sticker {
            (max_w.min(44.0), max_h.min(44.0))
        } else {
            (max_w, max_h)
        };
        let scale = (mw / size.x.max(1.0)).min(mh / size.y.max(1.0)).min(1.0);
        let disp = size * scale;
        let resp = ui.add(
            egui::Image::new(egui::load::SizedTexture::new(tex_id, disp))
                .corner_radius(egui::CornerRadius::same(if is_sticker { 10 } else { 6 }))
                .sense(if is_sticker {
                    egui::Sense::hover()
                } else {
                    egui::Sense::click()
                }),
        );
        if !is_sticker {
            if resp.clicked() {
                self.clicked_image = Some(path.to_owned());
            }
            resp.context_menu(|ui| {
                if ui.button("复制图片").clicked() {
                    let src = path.to_owned();
                    #[cfg(target_os = "windows")]
                    {
                        use std::os::windows::process::CommandExt;
                        let escaped = src.replace('\'', "''");
                        let script = format!(
                            "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $img = [System.Drawing.Image]::FromFile('{escaped}'); [System.Windows.Forms.Clipboard]::SetImage($img); $img.Dispose()"
                        );
                        let _ = std::process::Command::new("powershell")
                            .args(["-NoProfile", "-STA", "-Command", &script])
                            .creation_flags(0x0800_0000)
                            .spawn();
                    }
                    #[cfg(not(target_os = "windows"))]
                    {
                        ctx.copy_text(src);
                    }
                    ui.close_menu();
                }
                if ui.button("下载（另存为）").clicked() {
                    let default_name = Path::new(path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("image.png");
                    if let Some(dest) = rfd::FileDialog::new()
                        .set_file_name(default_name)
                        .save_file()
                    {
                        let _ = std::fs::copy(path, &dest);
                    }
                    ui.close_menu();
                }
            });
        }
        Some(resp)
    }

    /// Paint an image onto `rect` using exact aspect-preserving `object-fit: cover` (ZERO distortion).
    pub fn paint_cover(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: egui::Rect,
        path: &str,
        alpha: u8,
        dark: bool,
    ) -> bool {
        self.paint_cover_aligned(ctx, painter, rect, path, alpha, dark, 0.5, 0.5)
    }

    /// Paint an image onto `rect` with adjustable crop focal point `(focus_x, focus_y)` in `0.0..=1.0`.
    pub fn paint_cover_aligned(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: egui::Rect,
        path: &str,
        alpha: u8,
        dark: bool,
        focus_x: f32,
        focus_y: f32,
    ) -> bool {
        let Some((tex_id, tex_size)) = self.texture_and_size(ctx, path) else {
            return false;
        };
        if tex_size.x <= 0.0 || tex_size.y <= 0.0 || rect.width() < 8.0 || rect.height() < 8.0 {
            return false;
        }
        let uv = cover_uv_aligned(rect.size(), tex_size, focus_x, focus_y);
        let tint = if dark {
            egui::Color32::from_rgba_unmultiplied(185, 182, 178, alpha)
        } else {
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
        };
        painter.with_clip_rect(rect).image(tex_id, rect, uv, tint);
        true
    }
}

pub(crate) fn cover_uv(dst: egui::Vec2, src: egui::Vec2) -> egui::Rect {
    cover_uv_aligned(dst, src, 0.5, 0.5)
}

fn cover_uv_aligned(dst: egui::Vec2, src: egui::Vec2, focus_x: f32, focus_y: f32) -> egui::Rect {
    let scale = (dst.x / src.x).max(dst.y / src.y);
    let size = dst / (src * scale);
    let fx = focus_x.clamp(0.0, 1.0);
    let fy = focus_y.clamp(0.0, 1.0);
    let min_x = (1.0 - size.x).max(0.0) * fx;
    let min_y = (1.0 - size.y).max(0.0) * fy;
    egui::Rect::from_min_size(egui::pos2(min_x, min_y), size)
}

fn copy_attachment(source: &Path, directory: &Path) -> Option<String> {
    let ext = source.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg") {
        return None;
    }
    std::fs::create_dir_all(directory).ok()?;
    let destination = directory.join(format!("{}.{ext}", Uuid::new_v4().simple()));
    std::fs::copy(source, &destination).ok()?;
    Some(destination.to_string_lossy().into_owned())
}

pub(crate) fn attachment_input(
    ui: &mut egui::Ui,
    editor: egui::TextEdit<'_>,
    id_key: impl std::hash::Hash,
    directory: &Path,
    attachments: &mut Vec<String>,
) -> egui::Response {
    attachment_input_with_ctrl_enter(ui, editor, id_key, directory, attachments).0
}

pub(crate) fn attachment_input_with_ctrl_enter(
    ui: &mut egui::Ui,
    editor: egui::TextEdit<'_>,
    id_key: impl std::hash::Hash,
    directory: &Path,
    attachments: &mut Vec<String>,
) -> (egui::Response, bool) {
    let id = ui.make_persistent_id(id_key);
    let ctrl_enter = crate::theme::consume_ctrl_enter(ui, id);
    let ctx = ui.ctx().clone();
    let paste = crate::win_hooks::image_paste_requested(&ctx)
        || ui.input(|i| i.events.iter().any(|event| matches!(event, egui::Event::Paste(_))));
    if paste && ctx.memory(|memory| memory.has_focus(id)) {
        if let Some(path) = crate::win_hooks::paste_clipboard_image_to_dir(directory) {
            crate::win_hooks::consume_image_paste(&ctx);
            attachments.push(path.to_string_lossy().into_owned());
        }
    }
    let response = ui.add(editor.id(id).margin(egui::Margin::symmetric(10, 6)));
    if response.contains_pointer() {
        let paths = ui.input(|input| input.raw.dropped_files.clone());
        attachments.extend(paths.iter().filter_map(|file| copy_attachment(file.path.as_deref()?, directory)));
    }
    (response, ctrl_enter)
}

pub(crate) fn attachment_previews(
    ui: &mut egui::Ui,
    cache: &mut MediaCache,
    attachments: &mut Vec<String>,
    id_key: impl std::hash::Hash,
) {
    if attachments.is_empty() {
        return;
    }
    let ctx = ui.ctx().clone();
    let mut remove = None;
    egui::ScrollArea::horizontal().id_salt(id_key).show(ui, |ui| {
        ui.horizontal(|ui| {
            for (index, path) in attachments.iter().enumerate() {
                if cache.paint_media(&ctx, ui, path, 128., 66.).is_none() {
                    let name = Path::new(path).file_name().and_then(|name| name.to_str()).unwrap_or("图片");
                    ui.weak(name);
                }
                if ui.small_button("×").on_hover_text("移除此附件").clicked() {
                    remove = Some(index);
                }
            }
        });
    });
    if let Some(index) = remove {
        attachments.remove(index);
    }
}

/// Shared upgraded Emoji & Color Sticker Picker (categorized Unicode + kaomoji + full-color stickers + Win+. tip).
pub(crate) fn paint_emoji_picker(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    p: &ThemePalette,
    media_cache: &mut MediaCache,
    text_draft: &mut String,
    media_draft: &mut Vec<String>,
    open: &mut bool,
    id_salt: impl std::hash::Hash,
) {
    if !*open {
        return;
    }
    let tab_id = ui.make_persistent_id(("emoji_picker_tab", id_salt));
    let mut tab: usize = ctx.data(|d| d.get_temp(tab_id).unwrap_or(0));
    egui::Frame::NONE
        .fill(p.sidebar)
        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
        .corner_radius(egui::CornerRadius::same(RADIUS_MD))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_max_width(420.0);
            ui.vertical(|ui| {
                crate::theme::row_centered(ui, 24.0, |ui| {
                    let labels = ["彩色贴纸", "常用情绪", "手势互动", "科研学术", "颜文字"];
                    for (idx, lbl) in labels.iter().enumerate() {
                        if ui.selectable_label(tab == idx, *lbl).clicked() {
                            tab = idx;
                            ctx.data_mut(|d| d.insert_temp(tab_id, tab));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").clicked() {
                            *open = false;
                        }
                    });
                });
                ui.add_space(4.0);
                if tab == 0 {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                        for &(key, label) in COLOR_STICKERS {
                            let path = format!("sticker://{key}");
                            if let Some((tex_id, _)) = media_cache.texture_and_size(ctx, &path) {
                                let btn = ui
                                    .add(
                                        egui::Button::image(egui::load::SizedTexture::new(
                                            tex_id,
                                            egui::vec2(30.0, 30.0),
                                        ))
                                        .fill(p.surface_card)
                                        .corner_radius(egui::CornerRadius::same(8)),
                                    )
                                    .on_hover_text(label);
                                if btn.clicked() {
                                    media_draft.push(path);
                                    *open = false;
                                }
                            }
                        }
                    });
                } else if let Some((_, list)) = EMOJI_CATEGORIES.get(tab - 1) {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                        for &item in *list {
                            let btn = egui::Button::new(
                                egui::RichText::new(item).size(if tab == 4 { 12.0 } else { 15.0 }),
                            )
                            .fill(p.surface_card)
                            .corner_radius(egui::CornerRadius::same(6));
                            if ui.add(btn).clicked() {
                                text_draft.push_str(item);
                                *open = false;
                            }
                        }
                    });
                }
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("提示：输入框内可直接按 Win + . 调用微软系统彩色表情面板")
                        .size(10.5)
                        .color(p.muted_soft),
                );
            });
        });
}

/// Resolve the uploaded university emblem image path (if any).
pub(crate) fn university_emblem_path(theme: Option<&UniversityTheme>) -> Option<&str> {
    let th = theme?;
    if !th.emblem_path.trim().is_empty() {
        Some(th.emblem_path.trim())
    } else if th.mode == "emblem" && !th.image_path.trim().is_empty() {
        Some(th.image_path.trim())
    } else {
        None
    }
}

pub(crate) fn pool_image_wallpaper(
    ctx: &egui::Context,
    rect: egui::Rect,
    image_path: &str,
    media_cache: &mut MediaCache,
    p: &ThemePalette,
    dark: bool,
    active: bool,
) -> Option<egui::Shape> {
    if image_path.trim().is_empty() {
        return None;
    }
    let (texture, size) = media_cache.texture_and_size(ctx, image_path)?;
    let radius = egui::CornerRadius::same(crate::theme::RADIUS_MD);
    let tint = egui::Color32::WHITE.gamma_multiply(if dark { 0.70 } else { 0.78 });
    let wallpaper = egui::epaint::RectShape::filled(rect, radius, tint)
        .with_texture(texture, cover_uv(rect.size(), size));
    // Rounded soft frosted veil matching exact card CornerRadius (zero white corner bleed!)
    let [cr, cg, cb, _] = p.surface_card.to_srgba_unmultiplied();
    let scrim = egui::Color32::from_rgba_unmultiplied(cr, cg, cb, if dark { 95 } else { 88 });
    let border = egui::epaint::RectShape::stroke(
        rect,
        radius,
        egui::Stroke::new(1.0_f32, if active { p.primary } else { p.hairline_soft }),
        egui::StrokeKind::Inside,
    );
    Some(egui::Shape::Vec(vec![
        wallpaper.into(),
        egui::Shape::rect_filled(rect, radius, scrim),
        border.into(),
    ]))
}

pub(crate) fn pool_card_wallpaper(
    ctx: &egui::Context,
    rect: egui::Rect,
    theme: Option<&UniversityTheme>,
    media_cache: &mut MediaCache,
    p: &ThemePalette,
    dark: bool,
    active: bool,
) -> Option<egui::Shape> {
    let th = theme.filter(|theme| theme.mode == "custom_image")?;
    pool_image_wallpaper(ctx, rect, &th.image_path, media_cache, p, dark, active)
}

pub(crate) fn paint_pool_emblem(
    ctx: &egui::Context,
    painter: &egui::Painter,
    rect: egui::Rect,
    theme: Option<&UniversityTheme>,
    media_cache: &mut MediaCache,
    color: egui::Color32,
) {
    if let Some((texture, size)) =
        university_emblem_path(theme).and_then(|path| media_cache.texture_and_size(ctx, path))
    {
        let scale = (rect.width() / size.x).min(rect.height() / size.y);
        painter.image(
            texture,
            egui::Rect::from_center_size(rect.center(), size * scale),
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            egui::Color32::WHITE,
        );
    } else {
        crate::icons::paint_icon(painter, rect, crate::icons::Icon::Folder, color);
    }
}

/// Preview renderer for the University Theme Vote modal (matches the exact pool folder card aesthetic,
/// with crisp emblem icon + vivid wallpaper-style campus background and ZERO white veil).
pub(crate) fn paint_university_background(
    ctx: &egui::Context,
    painter: &egui::Painter,
    rect: egui::Rect,
    university: &str,
    theme: Option<&UniversityTheme>,
    media_cache: &mut MediaCache,
    p: &ThemePalette,
    dark: bool,
) {
    let uni = university.trim();
    if uni.is_empty() || rect.width() < 40.0 || rect.height() < 40.0 {
        return;
    }
    painter.rect(
        rect, crate::theme::RADIUS_MD, p.surface_card,
        egui::Stroke::new(1.0_f32, p.hairline_soft), egui::StrokeKind::Inside,
    );
    if let Some(wallpaper) = pool_card_wallpaper(ctx, rect, theme, media_cache, p, dark, false) {
        painter.add(wallpaper);
    }
    let icon = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 28., rect.center().y), egui::vec2(38., 38.),
    );
    painter.circle_filled(icon.center(), 19., p.surface_input);
    paint_pool_emblem(ctx, painter, icon.shrink(3.), theme, media_cache, p.primary);
    painter.text(
        egui::pos2(rect.left() + 56., rect.center().y), egui::Align2::LEFT_CENTER,
        uni, egui::FontId::proportional(14.), p.ink,
    );
}

fn download_remote_media(url: &str, cache_dir: &Path) -> Option<PathBuf> {
    use sha2::{Digest, Sha256};
    let _ = std::fs::create_dir_all(cache_dir);
    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    let key = format!("{:x}", hasher.finalize());
    let ext = url
        .split('?')
        .next()
        .and_then(|u| Path::new(u).extension())
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg"))
        .unwrap_or_else(|| "img".to_owned());
    let dst = cache_dir.join(format!("remote_{}.{ext}", &key[..16]));
    if dst.is_file() {
        return Some(dst);
    }
    let resp = ureq::get(url)
        .timeout(Duration::from_secs(10))
        .set("User-Agent", "FolioLab/0.6")
        .call()
        .ok()?;
    let mut bytes = Vec::new();
    use std::io::Read;
    resp.into_reader()
        .take(8 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() {
        return None;
    }
    std::fs::write(&dst, &bytes).ok()?;
    Some(dst)
}

fn build_color_sticker_media(ctx: &egui::Context, key: &str) -> DecodedMedia {
    let n = 64usize;
    let mut pixels = vec![0u8; n * n * 4];
    let (bg_a, bg_b, glyph): ([u8; 3], [u8; 3], &str) = match key {
        "smile" => ([255, 214, 70], [245, 158, 11], "smile"),
        "heart" => ([255, 107, 129], [225, 29, 72], "heart"),
        "fire" => ([255, 169, 64], [234, 88, 12], "fire"),
        "star" => ([253, 224, 71], [234, 179, 8], "star"),
        "thumbs" => ([56, 189, 248], [37, 99, 235], "thumbs"),
        "bulb" => ([250, 204, 21], [217, 119, 6], "bulb"),
        "check" => ([74, 222, 128], [22, 163, 74], "check"),
        "rocket" => ([129, 140, 248], [79, 70, 229], "rocket"),
        "book" => ([45, 212, 191], [15, 118, 110], "book"),
        "coffee" => ([217, 148, 96], [146, 64, 14], "coffee"),
        "trophy" => ([251, 191, 36], [180, 83, 9], "trophy"),
        _ => ([244, 114, 182], [192, 38, 211], "party"),
    };

    let c = (n as f32) * 0.5;
    let r = (n as f32) * 0.44;
    for y in 0..n {
        for x in 0..n {
            let fx = x as f32 + 0.5 - c;
            let fy = y as f32 + 0.5 - c;
            let dist = (fx * fx + fy * fy).sqrt();
            let edge = (r - dist).clamp(0.0, 1.5) / 1.5;
            if edge <= 0.0 {
                continue;
            }
            let t = ((y as f32) / (n as f32)).clamp(0.0, 1.0);
            let mut pr = bg_a[0] as f32 * (1.0 - t) + bg_b[0] as f32 * t;
            let mut pg = bg_a[1] as f32 * (1.0 - t) + bg_b[1] as f32 * t;
            let mut pb = bg_a[2] as f32 * (1.0 - t) + bg_b[2] as f32 * t;
            // Subtle top highlight
            let hi = (1.0 - ((fx + 6.0).powi(2) + (fy + 10.0).powi(2)).sqrt() / 22.0).max(0.0);
            pr = (pr + hi * 38.0).min(255.0);
            pg = (pg + hi * 38.0).min(255.0);
            pb = (pb + hi * 38.0).min(255.0);

            let nx = fx / r;
            let ny = fy / r;
            let fg_alpha: f32 = match glyph {
                "smile" => {
                    let eye_l = ((nx + 0.32).powi(2) + (ny + 0.16).powi(2)).sqrt();
                    let eye_r = ((nx - 0.32).powi(2) + (ny + 0.16).powi(2)).sqrt();
                    let mouth_r = (nx * nx + (ny - 0.06).powi(2)).sqrt();
                    let mouth = ny > 0.10 && (mouth_r - 0.44).abs() < 0.095;
                    if eye_l < 0.13 || eye_r < 0.13 || mouth { 0.92 } else { 0.0 }
                }
                "heart" => {
                    let hx = nx * 1.35;
                    let hy = -ny * 1.35 - 0.1;
                    let v = (hx * hx + hy * hy - 0.55).powi(3) - hx * hx * hy.powi(3);
                    if v < 0.0 { 0.95 } else { 0.0 }
                }
                "star" => {
                    let ang = ny.atan2(nx);
                    let rad = (nx * nx + ny * ny).sqrt();
                    let star_r = 0.42 + 0.24 * (5.0 * ang + std::f32::consts::FRAC_PI_2).cos();
                    if rad < star_r { 0.95 } else { 0.0 }
                }
                "check" => {
                    let d1 = ((nx + 0.10) - (ny - 0.24)).abs() * 0.707;
                    let s1 = nx >= -0.45 && nx <= -0.08 && d1 < 0.11;
                    let d2 = ((nx + 0.10) + (ny - 0.24)).abs() * 0.707;
                    let s2 = nx >= -0.10 && nx <= 0.48 && d2 < 0.11;
                    if s1 || s2 { 0.96 } else { 0.0 }
                }
                "fire" => {
                    let outer = (nx * 1.45).powi(2) + (ny - 0.08 + 0.28 * nx.abs()).powi(2) < 0.42;
                    if outer { 0.92 } else { 0.0 }
                }
                "thumbs" => {
                    let palm = nx > -0.35 && nx < 0.38 && ny > -0.05 && ny < 0.42;
                    let thumb = nx > -0.12 && nx < 0.16 && ny > -0.48 && ny <= 0.02;
                    if palm || thumb { 0.94 } else { 0.0 }
                }
                "bulb" => {
                    let globe = (nx * nx + (ny + 0.14).powi(2)).sqrt() < 0.36;
                    let base = nx.abs() < 0.18 && ny >= 0.20 && ny < 0.46;
                    if globe || base { 0.94 } else { 0.0 }
                }
                "rocket" => {
                    let body = (nx * 2.2).powi(2) + (ny + 0.04).powi(2) < 0.36;
                    let fin = ny > 0.12 && ny < 0.42 && nx.abs() > 0.16 && nx.abs() < 0.44;
                    if body || fin { 0.95 } else { 0.0 }
                }
                "book" => {
                    let left = nx > -0.46 && nx < -0.04 && ny.abs() < 0.34;
                    let right = nx > 0.04 && nx < 0.46 && ny.abs() < 0.34;
                    if left || right { 0.94 } else { 0.0 }
                }
                "coffee" => {
                    let cup = nx > -0.36 && nx < 0.26 && ny > -0.12 && ny < 0.40;
                    let handle = ((nx - 0.28).powi(2) + (ny - 0.10).powi(2)).sqrt();
                    let ring = (handle - 0.17).abs() < 0.06 && nx > 0.24;
                    if cup || ring { 0.94 } else { 0.0 }
                }
                "trophy" => {
                    let cup = nx.abs() < 0.32 && ny > -0.38 && ny < 0.10;
                    let stem = nx.abs() < 0.09 && ny >= 0.10 && ny < 0.34;
                    let foot = nx.abs() < 0.28 && ny >= 0.34 && ny < 0.46;
                    if cup || stem || foot { 0.95 } else { 0.0 }
                }
                _ => {
                    let cone = ny > -0.36 && ny < 0.40 && nx.abs() < (ny + 0.42) * 0.58;
                    let dot1 = ((nx - 0.32).powi(2) + (ny + 0.28).powi(2)).sqrt() < 0.10;
                    let dot2 = ((nx + 0.30).powi(2) + (ny + 0.22).powi(2)).sqrt() < 0.09;
                    if cone || dot1 || dot2 { 0.95 } else { 0.0 }
                }
            };

            let (fr, fg, fb) = if glyph == "smile" {
                (62.0, 38.0, 12.0)
            } else {
                (255.0, 255.0, 255.0)
            };
            let rr = pr * (1.0 - fg_alpha) + fr * fg_alpha;
            let gg = pg * (1.0 - fg_alpha) + fg * fg_alpha;
            let bb = pb * (1.0 - fg_alpha) + fb * fg_alpha;
            let idx = (y * n + x) * 4;
            pixels[idx] = rr.round() as u8;
            pixels[idx + 1] = gg.round() as u8;
            pixels[idx + 2] = bb.round() as u8;
            pixels[idx + 3] = (edge * 255.0).round() as u8;
        }
    }
    let ci = egui::ColorImage::from_rgba_unmultiplied([n, n], &pixels);
    let tex = ctx.load_texture(format!("sticker_{key}"), ci, egui::TextureOptions::LINEAR);
    DecodedMedia {
        frames: vec![(tex, 0)],
        size: egui::vec2(n as f32, n as f32),
    }
}

fn shared_svg_fontdb() -> &'static std::sync::Arc<resvg::usvg::fontdb::Database> {
    static DB: std::sync::OnceLock<std::sync::Arc<resvg::usvg::fontdb::Database>> =
        std::sync::OnceLock::new();
    DB.get_or_init(|| {
        let mut db = resvg::usvg::fontdb::Database::new();
        db.load_system_fonts();
        std::sync::Arc::new(db)
    })
}

/// Rasterize an SVG document (including GitHub Profile SVG banners, badges & embedded images)
/// at crisp 2x HiDPI resolution into premultiplied RGBA pixels.
pub(crate) fn rasterize_svg_bytes(bytes: &[u8]) -> Option<([usize; 2], Vec<u8>)> {
    let mut opt = resvg::usvg::Options::default();
    opt.fontdb = shared_svg_fontdb().clone();
    let tree = resvg::usvg::Tree::from_data(bytes, &opt).ok()?;
    let sz = tree.size();
    let base_w = sz.width().max(1.0);
    let base_h = sz.height().max(1.0);
    // Target 2x HiDPI capped cleanly at 1600px on longest side
    let max_dim = base_w.max(base_h);
    let scale = (2.0_f32).min(1600.0 / max_dim).max(0.25);
    let pw = (base_w * scale).round().clamp(1.0, 1600.0) as u32;
    let ph = (base_h * scale).round().clamp(1.0, 1600.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(pw, ph)?;
    let transform = resvg::tiny_skia::Transform::from_scale(pw as f32 / base_w, ph as f32 / base_h);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(([pw as usize, ph as usize], pixmap.take()))
}

fn looks_like_svg(path: &Path, bytes: &[u8]) -> bool {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
    {
        return true;
    }
    let head_len = bytes.len().min(512);
    if let Ok(head) = std::str::from_utf8(&bytes[..head_len]) {
        let lower = head.to_ascii_lowercase();
        return lower.contains("<svg") || (lower.contains("<?xml") && lower.contains("svg"));
    }
    false
}

fn load_media_textures(ctx: &egui::Context, path: &str) -> Option<DecodedMedia> {
    let p = Path::new(path);
    if !p.is_file() {
        return None;
    }
    let bytes = std::fs::read(p).ok()?;
    if looks_like_svg(p, &bytes) {
        let ([w, h], rgba) = rasterize_svg_bytes(&bytes)?;
        let ci = egui::ColorImage::from_rgba_premultiplied([w, h], &rgba);
        let tex = ctx.load_texture(format!("comm_svg_{path}"), ci, egui::TextureOptions::LINEAR);
        return Some(DecodedMedia {
            frames: vec![(tex, 0)],
            size: egui::vec2(w as f32, h as f32),
        });
    }
    let is_gif = bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"));
    if is_gif {
        use image::AnimationDecoder;
        if let Ok(decoder) = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&bytes)) {
            let raw_frames = decoder.into_frames().take(120);
            let mut frames = Vec::new();
            let mut sz = egui::vec2(120.0, 120.0);
            for (idx, f) in raw_frames.flatten().enumerate() {
                let (num, den) = f.delay().numer_denom_ms();
                let delay_ms = (num as u64 / (den.max(1) as u64)).clamp(10, 10_000);
                let mut rgba = f.into_buffer();
                let (mut w, mut h) = rgba.dimensions();
                if w > 640 || h > 640 {
                    let scale = (640.0 / w as f32).min(640.0 / h as f32);
                    let nw = ((w as f32 * scale).round() as u32).max(1);
                    let nh = ((h as f32 * scale).round() as u32).max(1);
                    rgba = image::imageops::resize(&rgba, nw, nh, image::imageops::FilterType::Triangle);
                    w = nw;
                    h = nh;
                }
                sz = egui::vec2(w as f32, h as f32);
                let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
                let tex = ctx.load_texture(
                    format!("comm_gif_{path}_{idx}"),
                    ci,
                    egui::TextureOptions::LINEAR,
                );
                frames.push((tex, delay_ms));
            }
            if !frames.is_empty() {
                return Some(DecodedMedia { frames, size: sz });
            }
        }
    }
    let mut img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let (mut w, mut h) = img.dimensions();
    if w > 2048 || h > 2048 {
        let scale = (2048.0 / w as f32).min(2048.0 / h as f32);
        let nw = ((w as f32 * scale).round() as u32).max(1);
        let nh = ((h as f32 * scale).round() as u32).max(1);
        img = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
        w = nw;
        h = nh;
    }
    let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    let tex = ctx.load_texture(format!("comm_img_{path}"), ci, egui::TextureOptions::LINEAR);
    Some(DecodedMedia {
        frames: vec![(tex, 0)],
        size: egui::vec2(w as f32, h as f32),
    })
}

/// Lightbox target for in-app HD image/GIF/SVG preview or zoomed Avatar inspection.
#[derive(Clone, Debug)]
pub(crate) enum LightboxTarget {
    Image {
        path: String,
    },
    Avatar {
        display_name: String,
        role: String,
        university: String,
        edu_verified: bool,
        endorsed: bool,
        is_self: bool,
        color_hex: String,
        image_url: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommunityTab {
    Pools,
    Discussions,
    Blog,
    Messages,
    Profile,
    Bookmarks,
    History,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlogCategoryFilter {
    All,
    Reading,
    Help,
    Urgent,
    Normal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BookmarkFilter {
    All,
    Paper,
    Blog,
    Pool,
}

#[derive(Clone, Debug)]
pub(crate) struct DetachedProfileTarget {
    pub user_id: Option<String>,
    pub display_name: String,
    pub open_frames: u8,
    pub viewport_warmed: bool,
    pub viewport_visible: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum FilePickTarget {
    UniversityEmblem {
        university: String,
        user_id: String,
    },
    UniversityThemeImage,
    PoolBackgroundImage {
        pool_id: String,
    },
    PoolPdfs {
        pool_id: String,
        user_id: String,
        user_name: String,
    },
    LocalReadme,
    PoolCommentMedia {
        pool_id: String,
    },
    BlogCommentMedia(String),
    DmMedia,
    PreviewReplyMedia(String),
}

pub(crate) struct FilePickResult {
    pub target: FilePickTarget,
    pub owner_user_id: String,
    pub session_epoch: u64,
    pub paths: Vec<PathBuf>,
}

/// Pure helper computing visible UV rectangle `(u_min..u_max, v_min..v_max)` for interactive
/// pan + zoom cropping onto a crop frame of aspect `crop_aspect = crop_w / crop_h`.
/// Uses pixel-coupled bounds (never breaking aspect ratio with arbitrary UV floors on extreme strips).
/// Returns `(uv_rect, clamped_focus_x, clamped_focus_y)`.
pub(crate) fn compute_crop_uv(
    src_size: egui::Vec2,
    crop_size: egui::Vec2,
    zoom: f32,
    focus_x: f32,
    focus_y: f32,
) -> (egui::Rect, f32, f32) {
    let sw = if src_size.x.is_finite() { src_size.x.max(1.0) } else { 1.0 };
    let sh = if src_size.y.is_finite() { src_size.y.max(1.0) } else { 1.0 };
    let cw_req = if crop_size.x.is_finite() { crop_size.x.max(1.0) } else { 1.0 };
    let ch_req = if crop_size.y.is_finite() { crop_size.y.max(1.0) } else { 1.0 };
    let aspect = (cw_req / ch_req).clamp(0.1, 10.0);
    let z = if zoom.is_finite() { zoom.clamp(1.0, 4.0) } else { 1.0 };
    let fx_in = if focus_x.is_finite() { focus_x } else { 0.5 };
    let fy_in = if focus_y.is_finite() { focus_y } else { 0.5 };

    // Largest rectangle inside (sw, sh) with exact aspect ratio `aspect`
    let (base_w, base_h) = if sw / sh >= aspect {
        (sh * aspect, sh)
    } else {
        (sw, sw / aspect)
    };
    // Cap effective zoom so neither cropped side drops below 1 pixel while preserving exact ratio
    let max_z_for_pixels = base_w.min(base_h).max(1.0);
    let eff_z = z.min(max_z_for_pixels).max(1.0);
    let crop_px_w = (base_w / eff_z).clamp(1.0, sw);
    let crop_px_h = (base_h / eff_z).clamp(1.0, sh);

    let uv_w = (crop_px_w / sw).clamp(1.0 / sw, 1.0);
    let uv_h = (crop_px_h / sh).clamp(1.0 / sh, 1.0);
    let fx = fx_in.clamp(uv_w * 0.5, 1.0 - uv_w * 0.5);
    let fy = fy_in.clamp(uv_h * 0.5, 1.0 - uv_h * 0.5);
    let uv = egui::Rect::from_min_size(
        egui::pos2(
            (fx - uv_w * 0.5).clamp(0.0, (1.0 - uv_w).max(0.0)),
            (fy - uv_h * 0.5).clamp(0.0, (1.0 - uv_h).max(0.0)),
        ),
        egui::vec2(uv_w, uv_h),
    );
    (uv, fx, fy)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MessageCategory {
    DirectMessages,
    Replies,
    Mentions,
    Likes,
    System,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProfileTab {
    Overview,
    Pools,
    Posts,
    Bookmarks,
    Comments,
    Edit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommunitySettingsTab {
    Preferences,
    Verification,
    Messages,
    Cache,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlogSubTab {
    Plaza,
    MyPosts,
    Drafts,
    Compose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PoolFilter {
    All,
    UniversityOnly,
    OtherOnly,
    MySchoolOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PoolSort {
    ModifiedNewest,
    Title,
    YearNewest,
    Uploader,
}

#[derive(Clone, Debug)]
pub(crate) struct MyCommentEntry {
    pub kind: String, // "blog" | "pool"
    pub target_id: String,
    pub target_title: String,
    pub content: String,
    pub created_at: String,
}

#[derive(Clone, Debug)]
pub(crate) struct HistoryEntry {
    pub kind: String, // "paper" | "blog"
    pub target_id: String,
    pub title: String,
    pub visited_at: String,
}

#[derive(serde::Deserialize)]
struct VerificationSnapshot {
    profile: VerificationProfile,
    admin: bool,
    codes: Vec<EndorseCodeRecord>,
    requests: Vec<VerificationRequest>,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
pub(crate) struct VerificationRequest {
    pub id: String,
    pub user_id: String,
    pub user_name: String,
    pub university: String,
    pub note: String,
    pub status: String, // "pending" | "approved" | "rejected"
    pub created_at: String,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct GroupJoinRequestInfo {
    #[serde(default)]
    pub group_id: String,
    #[serde(default)]
    pub group_name: String,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub user_name: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub created_at: String,
}

pub(crate) struct CommunityState {
    pub open: bool,
    pub tab: CommunityTab,
    pub sidebar_collapsed: bool,
    pub search_expanded: bool,
    pub global_search: String,
    pub blog_sub_tab: BlogSubTab,
    pub msg_category: MessageCategory,
    pub profile_tab: ProfileTab,
    pub viewing_user_name: Option<String>, // None = self; Some(name) = other user's profile
    pub settings_tab: CommunitySettingsTab,
    pub blog_category_filter: BlogCategoryFilter,
    pub bookmark_filter: BookmarkFilter,
    pub data_dir: PathBuf,
    pub db: Option<Connection>,
    pub media_cache: MediaCache,

    pub profile: VerificationProfile,
    pub endorse_codes: Vec<EndorseCodeRecord>,
    /// 开发者权限标志（云端确认的开发者身份）
    pub is_dev_admin: bool,
    /// 本地二次密码解锁标志（防止在外部环境误触或他人借用电脑时越权操作）
    pub dev_mode_unlocked: bool,
    pub dev_pin_hash: String,
    pub dev_pin_draft: String,
    pub dev_pin_confirm_draft: String,
    pub show_dev_mode_prompt: bool,
    pub(crate) verification_session: (String,String,String),
    verification_rx: Option<mpsc::Receiver<Result<(VerificationSnapshot,String),String>>>,
    verification_poll: Option<Instant>,
    remote_profile: Option<VerificationProfile>,
    public_discussion_rx: Option<mpsc::Receiver<Result<(Vec<DiscussionGroupMeta>, Vec<GroupJoinRequestInfo>, Vec<GroupJoinRequestInfo>), String>>>,
    pub public_discussion_poll: Option<Instant>,
    public_discussion_action_rx: Option<mpsc::Receiver<Result<String, String>>>,
    pub public_discussion_incoming: Vec<GroupJoinRequestInfo>,
    pub public_discussion_outgoing: Vec<GroupJoinRequestInfo>,
    pub public_discussion_join_approved_pending: bool,
    pub show_discussion_join_requests: Option<String>,
    /// 按高校缓存的云端成员统计与成员列表
    pub university_member_stats: HashMap<String, (usize, usize)>,
    pub university_members: HashMap<String, UniversityMembersSnapshot>,
    uni_stats_rx: Option<mpsc::Receiver<UniversityMembersSnapshot>>,
    uni_stats_fetched: HashMap<String, Instant>,
    /// 公开文库在线心跳追踪（仅在打开公开文库窗口时上报在线，本地文库登录不算在线）
    presence_last_sent: Option<Instant>,
    presence_was_open: bool,
    presence_last_stealth: bool,
    pub dev_bind_uni_draft: String,
    /// 开发者签发邀请码时的目标高校（留空表示不限高校，受邀者兑换时自选）
    pub endorse_target_uni_draft: String,
    /// 兑换通用邀请码时，受邀者自选的高校
    pub redeem_uni_draft: String,
    /// 游客提交的认证申请列表（开发者审核）
    pub verification_requests: Vec<VerificationRequest>,
    pub apply_uni_draft: String,
    pub apply_note_draft: String,
    pub pools: Vec<PublicPool>,
    pub pool_folders: Vec<PoolFolder>,
    pub all_pool_folders: Vec<PoolFolder>,
    pub bookmarks: Vec<BookmarkEntry>,
    pub discussion_metas: HashMap<String, DiscussionGroupMeta>,
    pub discussion_links: Vec<DiscussionPaperLink>,
    pub expanded_pool_ids: HashSet<String>,
    pub selected_pool_id: Option<String>,
    pub selected_pool_folder_id: Option<String>,
    pub selected_pool_paper_id: Option<String>,
    pub selected_pool_paper_ids: HashSet<String>,
    pub dragging_pool_paper_ids: Vec<String>,
    pub pool_sort: PoolSort,
    pub pool_papers: Vec<PublicPoolPaper>,
    /// Precomputed cross-library paper index keyed by `"sha:<hash>"` / `"doi:<doi>"` -> `(pool_id, pool_title, university)`.
    pub paper_cross_pool_index: HashMap<String, Vec<(String, String, String)>>,
    pub pool_comments: Vec<PoolComment>,
    pub pool_comment_draft: String,
    pub pool_comment_media: Vec<String>,
    pub pool_comment_drafts_by_key: HashMap<(String, String), (String, Vec<String>)>,
    pub active_pool_comment_draft_key: Option<(String, String)>,
    pub show_pool_emoji: bool,
    pub pool_tag_filter: Option<String>,
    pub pool_filter: PoolFilter,

    // University-wide themes & timed campus votes
    pub university_themes: HashMap<String, UniversityTheme>,
    pub theme_proposals: Vec<ThemeVoteProposal>,
    pub show_theme_vote_modal: bool,
    pub theme_vote_uni: String,
    pub theme_vote_target_mode: String,
    pub theme_vote_image_draft: String,
    pub theme_vote_desc_draft: String,
    pub theme_vote_duration_hours: u32,
    pub theme_vote_focus_x: f32,
    pub theme_vote_focus_y: f32,
    pub theme_vote_zoom: f32,

    // Normal public library custom background modal (founder / manager)
    pub pool_bg_modal_pool_id: Option<String>,
    pub pool_bg_image_draft: String,
    pub pool_bg_focus_x: f32,
    pub pool_bg_focus_y: f32,
    pub pool_bg_zoom: f32,

    // Non-blocking background OS file picker (never blocks show_viewport_immediate!)
    pub file_pick_rx: Option<mpsc::Receiver<FilePickResult>>,
    pub file_picking: bool,
    pub session_epoch: u64,
    pub draft_server: String,
    pub blog_target: Option<String>,
    pub blog_key: String,
    comment_cache: HashMap<String, (String, Vec<String>)>,
    pub preview_media_pending: HashMap<String, Vec<String>>,
    pub profile_drafts_loaded_for: Option<String>,

    pub enrich_rx: Option<mpsc::Receiver<(usize, usize, Vec<PoolEnrichResult>)>>,
    pub enriching_pool_papers: bool,

    // Pool dialogs (subfolder, edit pool, edit paper, announcement)
    pub new_pool_folder_open: bool,
    pub new_pool_folder_name: String,
    pub new_pool_folder_note: String,
    pub editing_folder_id: Option<String>,
    pub edit_folder_name: String,
    pub edit_folder_note: String,
    pub show_pool_announcement_modal: bool,
    pub pool_announcement_pool_id: Option<String>,
    pub pool_announcement_draft: String,
    pub pool_member_search_open: bool,
    pub pool_member_search: String,
    pub export_dialog: ExportDialogState,
    pub editing_pool_id: Option<String>,
    pub edit_pool_title: String,
    pub edit_pool_desc: String,
    pub edit_pool_discipline: String,
    pub edit_pool_tags: String,
    pub edit_pool_bind_uni: bool,
    pub editing_paper_id: Option<String>,
    pub edit_paper_title: String,
    pub edit_paper_authors: String,
    pub edit_paper_year: String,
    pub edit_paper_journal: String,
    pub edit_paper_doi: String,

    pub posts: Vec<BlogPost>,
    pub selected_post_id: Option<String>,
    pub comments: Vec<BlogComment>,
    pub my_comments: Vec<MyCommentEntry>,
    pub notifications: Vec<NotificationItem>,
    pub direct_messages: Vec<DirectMessage>,
    pub active_dm_peer: Option<String>,
    pub new_dm_peer_draft: String,
    pub dm_input_draft: String,
    pub dm_drafts_by_peer: HashMap<String, String>,
    pub dm_pinned_peers: Vec<String>,
    pub dm_media_draft: Vec<String>,
    pub show_dm_emoji: bool,
    pub msg_settings: MessageSettings,
    pub history: Vec<HistoryEntry>,
    pub feedback: Option<(bool, String)>,
    pub feedback_expires_at: Option<Instant>,

    // Window & unified settings modal state
    pub applied_theme: Option<(bool, AccentPreset)>,
    pub last_pos: Option<egui::Pos2>,
    pub last_size: Option<egui::Vec2>,
    pub open_initial_pos: Option<egui::Pos2>,
    pub open_initial_size: Option<egui::Vec2>,
    pub open_frames: u8,
    pub viewport_warmed: bool,
    pub viewport_visible: bool,
    pub comments_last_pos: Option<egui::Pos2>,
    pub comments_last_size: Option<egui::Vec2>,
    pub comments_open_initial_pos: Option<egui::Pos2>,
    pub comments_open_initial_size: Option<egui::Vec2>,
    pub comments_open_frames: u8,
    pub comments_viewport_warmed: bool,
    pub comments_viewport_visible: bool,
    pub open_comment_pool_ids: Vec<String>,
    pub active_comment_pool_id: Option<String>,
    pub pools_comments_always_on_top: bool,
    pub comments_applied_always_on_top: bool,
    pub pools_comments_detached: bool,
    pub pool_bg_steam_feather: bool,
    pub highlight_reply_match: Option<(String, String, Instant)>,
    pub show_settings_modal: bool,
    pub settings_search: String,
    pub detached_post_ids: Vec<String>,
    pub detached_profile_users: Vec<DetachedProfileTarget>,
    pub blog_comments_collapsed: bool,
    pub nickname_draft: String,
    pub profile_preview_mode: bool,

    // Draggable resizable pane widths/heights (persisted in SQLite community_prefs)
    pub rail_width: f32,
    pub pools_left_width: f32,
    pub pools_right_width: f32,
    pub pools_right_panel_open: bool,
    pub pools_comments_height: f32,
    pub pools_comments_collapsed: bool,
    pub blog_list_width: f32,
    pub blog_editor_ratio: f32,
    pub msg_nav_width: f32,
    pub msg_peer_width: f32,
    pub discussions_left_width: f32,
    // Community preferences (persisted in community_prefs)
    pub pref_default_tab: CommunityTab,
    pub pref_default_pool_filter: PoolFilter,
    pub pref_show_profile_bookmarks: bool,
    pub pref_show_profile_comments: bool,
    pub pref_notify_in_main_window: bool,
    /// 隐身模式（潜水）：开启后不出现在公开文库成员列表中，但仍计入总人数和在线人数
    pub pref_stealth_mode: bool,
    pub pref_followed_disciplines: Vec<String>,
    pub pref_discipline_search: String,
    pub pref_default_import_collection_id: Option<i64>,
    pub pending_delete_pool_folder: Option<(String, String, String, usize)>,
    pub delete_folder_remove_papers: bool,
    pub delete_folder_target_id: Option<String>,

    // Word/Markdown cursor-aware editor states
    pub blog_editor_state: MarkdownEditorState,
    pub readme_editor_state: MarkdownEditorState,

    // Profile multi-tag state
    pub research_tag_input: String,

    // Verification lock protection (prevent accidental overwrite once verified)
    pub verification_change_unlocked: bool,
    pub confirm_unbind_verification: bool,

    // Channel 1 (.edu.cn)
    pub edu_email_draft: String,
    pub edu_code_draft: String,
    pub edu_pending_code: Option<(String, String, i64)>,
    pub edu_sent_hint: String,
    pub smtp_host: String,
    pub smtp_port: String,
    pub smtp_user: String,
    pub smtp_pass: String,

    // Channel 2 (Alumni invite code)
    pub endorse_max_uses_draft: u32,
    pub endorse_redeem_draft: String,

    // Channel 3 + Extended GitHub-style Profile fields
    pub self_uni_draft: String,
    pub self_dept_draft: String,
    pub self_campus_draft: String,
    pub academic_role_draft: String,
    pub lab_name_draft: String,
    pub location_draft: String,
    pub website_url_draft: String,
    pub github_url_draft: String,
    pub scholar_url_draft: String,
    pub orcid_draft: String,
    pub public_email_draft: String,
    pub bio_draft: String,
    pub interests_draft: String,
    pub profile_readme_draft: String,
    pub show_school_popup: bool,

    // Create pool
    pub show_create_pool: bool,
    pub new_pool_title: String,
    pub new_pool_desc: String,
    pub new_pool_bind_uni: bool,
    pub new_pool_dept: String,
    pub new_pool_discipline: String,
    pub new_pool_tags: String,
    pub new_pool_campus_only: bool,

    // Blog composer + publish settings modal
    pub editing_post_id: Option<String>,
    pub editing_post_base_version: Option<i64>,
    pub editing_post_attachments_loaded: bool,
    pub editing_post_conflict: Option<(i64, String, String)>, // (remote_ver, remote_title, remote_body)
    /// Original non-pool/folder content snapshot captured by `begin_edit_post` to distinguish
    /// pool/folder unbind version bumps (D10) from true concurrent text edits (D09).
    pub editing_post_orig_content:
        Option<(String, String, String, String, String, String, String)>,
    pub last_urgent_poll: Option<Instant>,
    pub last_theme_poll: Option<Instant>,
    pub new_post_title: String,
    pub new_post_tags: String,
    pub new_post_summary: String,
    pub new_post_visibility: String,
    pub new_post_category: String, // "normal" | "reading" | "help" | "urgent"
    /// 0 = 1天 (24h), 1 = 3天 (72h), 2 = 7天 (168h), 3 = 自定义 (hours/days, max 15 days)
    pub new_post_deadline_preset: u8,
    pub new_post_custom_deadline_val: String,
    pub new_post_custom_deadline_is_days: bool,
    pub new_post_body: String,
    pub new_post_is_markdown: bool,
    pub new_post_split_preview: bool,
    pub new_post_attachments: Vec<String>,
    pub new_post_pool_id: Option<String>,
    pub new_post_folder_id: Option<String>,
    pub new_post_folder_name: String,
    pub new_post_ref_paper_title: String,
    pub new_post_notify_user: Option<String>,
    pub show_publish_modal: bool,

    // Blog comment composer
    pub new_comment_draft: String,
    pub new_comment_media: Vec<String>,
    pub show_blog_emoji: bool,
    pub reply_to_comment_id: Option<String>,
    pub reply_to_author: Option<String>,
    pub focus_comment_input: bool,

    // Inline reply in Message Center
}

impl CommunityState {
    pub fn open_store(data_dir: &Path, user_id: &str) -> Self {
        let _ = std::fs::create_dir_all(data_dir.join("community_pdfs"));
        let _ = std::fs::create_dir_all(data_dir.join("community_media"));
        let db_path = data_dir.join("community.sqlite3");
        let db = Connection::open(db_path).ok().and_then(|conn| {
            let _ = conn.busy_timeout(Duration::from_millis(300));
            let _ = conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;");
            init_local_community_db(&conn).ok()?;
            Some(conn)
        });
        let mut state = Self {
            open: false,
            tab: CommunityTab::Pools,
            sidebar_collapsed: false,
            search_expanded: false,
            global_search: String::new(),
            blog_sub_tab: BlogSubTab::Plaza,
            msg_category: MessageCategory::DirectMessages,
            profile_tab: ProfileTab::Overview,
            viewing_user_name: None,
            settings_tab: CommunitySettingsTab::Preferences,
            blog_category_filter: BlogCategoryFilter::All,
            bookmark_filter: BookmarkFilter::All,
            data_dir: data_dir.to_path_buf(),
            db,
            media_cache: {
                let mut mc = MediaCache::default();
                mc.set_remote_cache_dir(data_dir.join("community_media").join("remote"));
                mc
            },
            profile: VerificationProfile {
                user_id: user_id.to_owned(),
                ..Default::default()
            },
            endorse_codes: Vec::new(),
            is_dev_admin: false,
            dev_mode_unlocked: false,
            dev_pin_hash: String::new(),
            dev_pin_draft: String::new(),
            dev_pin_confirm_draft: String::new(),
            show_dev_mode_prompt: false,
            verification_session: Default::default(),
            verification_rx: None,
            verification_poll: None,
            remote_profile: None,
            public_discussion_rx: None,
            public_discussion_poll: None,
            public_discussion_action_rx: None,
            public_discussion_incoming: Vec::new(),
            public_discussion_outgoing: Vec::new(),
            public_discussion_join_approved_pending: false,
            show_discussion_join_requests: None,
            university_member_stats: HashMap::new(),
            university_members: HashMap::new(),
            uni_stats_rx: None,
            uni_stats_fetched: HashMap::new(),
            presence_last_sent: None,
            presence_was_open: false,
            presence_last_stealth: false,
            dev_bind_uni_draft: String::new(),
            endorse_target_uni_draft: String::new(),
            redeem_uni_draft: String::new(),
            verification_requests: Vec::new(),
            apply_uni_draft: String::new(),
            apply_note_draft: String::new(),
            pools: Vec::new(),
            pool_folders: Vec::new(),
            all_pool_folders: Vec::new(),
            bookmarks: Vec::new(),
            discussion_metas: HashMap::new(),
            discussion_links: Vec::new(),
            expanded_pool_ids: HashSet::new(),
            selected_pool_id: None,
            selected_pool_folder_id: None,
            selected_pool_paper_id: None,
            selected_pool_paper_ids: HashSet::new(),
            dragging_pool_paper_ids: Vec::new(),
            pool_sort: PoolSort::ModifiedNewest,
            pool_papers: Vec::new(),
            paper_cross_pool_index: HashMap::new(),
            pool_comments: Vec::new(),
            pool_comment_draft: String::new(),
            pool_comment_media: Vec::new(),
            pool_comment_drafts_by_key: HashMap::new(),
            active_pool_comment_draft_key: None,
            show_pool_emoji: false,
            pool_tag_filter: None,
            pool_filter: PoolFilter::All,
            university_themes: HashMap::new(),
            theme_proposals: Vec::new(),
            show_theme_vote_modal: false,
            theme_vote_uni: String::new(),
            theme_vote_target_mode: "custom_image".into(),
            theme_vote_image_draft: String::new(),
            theme_vote_desc_draft: String::new(),
            theme_vote_duration_hours: 72,
            theme_vote_focus_x: 0.5,
            theme_vote_focus_y: 0.5,
            theme_vote_zoom: 1.0,
            pool_bg_modal_pool_id: None,
            pool_bg_image_draft: String::new(),
            pool_bg_focus_x: 0.5,
            pool_bg_focus_y: 0.5,
            pool_bg_zoom: 1.0,
            file_pick_rx: None,
            file_picking: false,
            session_epoch: 0,
            draft_server: String::new(),
            blog_key: String::new(),
            blog_target: None,
            comment_cache: HashMap::new(),
            preview_media_pending: HashMap::new(),
            profile_drafts_loaded_for: None,
            enrich_rx: None,
            enriching_pool_papers: false,
            new_pool_folder_open: false,
            new_pool_folder_name: String::new(),
            new_pool_folder_note: String::new(),
            editing_folder_id: None,
            edit_folder_name: String::new(),
            edit_folder_note: String::new(),
            show_pool_announcement_modal: false,
            pool_announcement_pool_id: None,
            pool_announcement_draft: String::new(),
            pool_member_search_open: false,
            pool_member_search: String::new(),
            export_dialog: ExportDialogState::default(),
            editing_pool_id: None,
            edit_pool_title: String::new(),
            edit_pool_desc: String::new(),
            edit_pool_discipline: String::new(),
            edit_pool_tags: String::new(),
            edit_pool_bind_uni: false,
            editing_paper_id: None,
            edit_paper_title: String::new(),
            edit_paper_authors: String::new(),
            edit_paper_year: String::new(),
            edit_paper_journal: String::new(),
            edit_paper_doi: String::new(),
            posts: Vec::new(),
            selected_post_id: None,
            comments: Vec::new(),
            my_comments: Vec::new(),
            notifications: Vec::new(),
            direct_messages: Vec::new(),
            active_dm_peer: None,
            new_dm_peer_draft: String::new(),
            dm_input_draft: String::new(),
            dm_drafts_by_peer: HashMap::new(),
            dm_pinned_peers: Vec::new(),
            dm_media_draft: Vec::new(),
            show_dm_emoji: false,
            msg_settings: MessageSettings::default(),
            history: Vec::new(),
            feedback: None,
            feedback_expires_at: None,
            applied_theme: None,
            last_pos: None,
            last_size: None,
            open_initial_pos: None,
            open_initial_size: None,
            open_frames: 0,
            viewport_warmed: false,
            viewport_visible: false,
            comments_last_pos: None,
            comments_last_size: None,
            comments_open_initial_pos: None,
            comments_open_initial_size: None,
            comments_open_frames: 0,
            comments_viewport_warmed: false,
            comments_viewport_visible: false,
            open_comment_pool_ids: Vec::new(),
            active_comment_pool_id: None,
            pools_comments_always_on_top: true,
            comments_applied_always_on_top: false,
            pools_comments_detached: false,
            pool_bg_steam_feather: false,
            highlight_reply_match: None,
            show_settings_modal: false,
            settings_search: String::new(),
            detached_post_ids: Vec::new(),
            detached_profile_users: Vec::new(),
            blog_comments_collapsed: false,
            nickname_draft: String::new(),
            profile_preview_mode: false,
            rail_width: 210.0,
            pools_left_width: 236.0,
            pools_right_width: 220.0,
            pools_right_panel_open: true,
            pools_comments_height: 185.0,
            pools_comments_collapsed: true,
            blog_list_width: 260.0,
            blog_editor_ratio: 0.5,
            msg_nav_width: 155.0,
            msg_peer_width: 185.0,
            discussions_left_width: 250.0,
            pref_default_tab: CommunityTab::Pools,
            pref_default_pool_filter: PoolFilter::All,
            pref_show_profile_bookmarks: true,
            pref_show_profile_comments: true,
            pref_notify_in_main_window: false,
            pref_stealth_mode: false,
            pref_followed_disciplines: Vec::new(),
            pref_discipline_search: String::new(),
            pref_default_import_collection_id: None,
            pending_delete_pool_folder: None,
            delete_folder_remove_papers: false,
            delete_folder_target_id: None,
            blog_editor_state: MarkdownEditorState::default(),
            readme_editor_state: MarkdownEditorState::default(),
            research_tag_input: String::new(),
            verification_change_unlocked: false,
            confirm_unbind_verification: false,
            edu_email_draft: String::new(),
            edu_code_draft: String::new(),
            edu_pending_code: None,
            edu_sent_hint: String::new(),
            smtp_host: std::env::var("FOLIOLAB_SMTP_HOST").unwrap_or_default(),
            smtp_port: std::env::var("FOLIOLAB_SMTP_PORT").unwrap_or_else(|_| "587".into()),
            smtp_user: std::env::var("FOLIOLAB_SMTP_USER").unwrap_or_default(),
            smtp_pass: std::env::var("FOLIOLAB_SMTP_PASS").unwrap_or_default(),
            endorse_max_uses_draft: 10,
            endorse_redeem_draft: String::new(),
            self_uni_draft: String::new(),
            self_dept_draft: String::new(),
            self_campus_draft: String::new(),
            academic_role_draft: String::new(),
            lab_name_draft: String::new(),
            location_draft: String::new(),
            website_url_draft: String::new(),
            github_url_draft: String::new(),
            scholar_url_draft: String::new(),
            orcid_draft: String::new(),
            public_email_draft: String::new(),
            bio_draft: String::new(),
            interests_draft: String::new(),
            profile_readme_draft: String::new(),
            show_school_popup: false,
            show_create_pool: false,
            new_pool_title: String::new(),
            new_pool_desc: String::new(),
            new_pool_bind_uni: true,
            new_pool_dept: String::new(),
            new_pool_discipline: String::new(),
            new_pool_tags: String::new(),
            new_pool_campus_only: false,
            editing_post_id: None,
            editing_post_base_version: None,
            editing_post_attachments_loaded: false,
            editing_post_conflict: None,
            editing_post_orig_content: None,
            last_urgent_poll: None,
            last_theme_poll: None,
            new_post_title: String::new(),
            new_post_tags: String::new(),
            new_post_summary: String::new(),
            new_post_visibility: "public".into(),
            new_post_category: "normal".into(),
            new_post_deadline_preset: 0,
            new_post_custom_deadline_val: "24".into(),
            new_post_custom_deadline_is_days: false,
            new_post_body: String::new(),
            new_post_is_markdown: true,
            new_post_split_preview: false,
            new_post_attachments: Vec::new(),
            new_post_pool_id: None,
            new_post_folder_id: None,
            new_post_folder_name: String::new(),
            new_post_ref_paper_title: String::new(),
            new_post_notify_user: None,
            show_publish_modal: false,
            new_comment_draft: String::new(),
            new_comment_media: Vec::new(),
            show_blog_emoji: false,
            reply_to_comment_id: None,
            reply_to_author: None,
            focus_comment_input: false,
        };
        state.reload_local(user_id);
        state.poll_expired_urgent_posts(user_id);
        state
    }

    /// Snapshot initial position/size ONCE when opening the community window so ViewportBuilder never jitters.
    pub fn mark_opened(&mut self, user_id: &str) {
        self.open = true;
        self.open_initial_pos = self.last_pos;
        self.open_initial_size = self.last_size;
        self.open_frames = 0;
        self.applied_theme = None;
        self.reload_local(user_id);
        self.poll_expired_urgent_posts(user_id);
    }

    /// Load an existing blog post into the composer with full metadata, attachments, and base version
    /// for optimistic concurrency (fixes D02 & D09!).
    pub fn begin_edit_post(&mut self, post: &BlogPost) {
        self.editing_post_id = Some(post.id.clone());
        self.editing_post_base_version = Some(post.version);
        self.editing_post_attachments_loaded = true;
        self.editing_post_conflict = None;
        self.editing_post_orig_content = Some((
            post.title.clone(),
            post.summary.clone(),
            post.visibility.clone(),
            post.category.clone(),
            post.content_md.clone(),
            post.tags.clone(),
            post.attachments.clone(),
        ));
        self.new_post_title = post.title.clone();
        self.new_post_body = post.content_md.clone();
        self.blog_editor_state.reset(&post.content_md);
        self.new_post_tags = post.tags.clone();
        self.new_post_summary = post.summary.clone();
        self.new_post_visibility = post.visibility.clone();
        self.new_post_category = post.category.clone();
        self.new_post_pool_id = post.pool_id.clone();
        self.new_post_folder_id = post.folder_id.clone();
        self.new_post_folder_name = post.folder_name.clone();
        self.new_post_ref_paper_title = post.ref_paper_title.clone();
        self.new_post_is_markdown = post.is_markdown;
        self.new_post_attachments = post
            .attachments
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        self.blog_sub_tab = BlogSubTab::Compose;
    }

    pub fn set_feedback(&mut self, ok: bool, msg: impl Into<String>) {
        self.feedback = Some((ok, msg.into()));
        self.feedback_expires_at = Some(Instant::now() + Duration::from_secs(4));
    }

    pub fn poll_feedback_expiry(&mut self) {
        if let Some(exp) = self.feedback_expires_at {
            if Instant::now() >= exp {
                self.feedback = None;
                self.feedback_expires_at = None;
            }
        }
    }

    pub fn unread_count_by_kind(&self, kind: &str) -> usize {
        if kind == "urgent" && !self.msg_settings.notify_urgent_broadcast {
            return 0;
        }
        self.notifications
            .iter()
            .filter(|n| !n.read && n.kind == kind)
            .count()
    }

    pub fn unread_dm_count(&self) -> usize {
        self.direct_messages.iter().filter(|m| !m.read).count()
    }

    pub fn total_unread_count(&self) -> usize {
        self.notifications
            .iter()
            .filter(|n| {
                !n.read && (n.kind != "urgent" || self.msg_settings.notify_urgent_broadcast)
            })
            .count()
            + self.unread_dm_count()
    }

    pub fn open_user_profile_window(
        &mut self,
        user_id: Option<String>,
        display_name: &str,
        my_user_id: &str,
        my_name: &str,
    ) {
        let is_self = user_id.as_deref() == Some(my_user_id)
            || (user_id.is_none() && display_name.trim() == my_name.trim());
        if is_self {
            self.viewing_user_name = None;
            self.profile_preview_mode = false;
            self.profile_tab = ProfileTab::Overview;
            self.tab = CommunityTab::Profile;
            return;
        }
        let clean_name = display_name.trim();
        if clean_name.is_empty() {
            return;
        }
        let already = self.detached_profile_users.iter().any(|t| {
            (user_id.is_some() && t.user_id == user_id) || t.display_name == clean_name
        });
        if !already {
            self.detached_profile_users.push(DetachedProfileTarget {
                user_id,
                display_name: clean_name.to_owned(),
                open_frames: 0,
            viewport_warmed: false,
            viewport_visible: false,
            });
        }
    }

    pub fn resolved_urgent_deadline_hours(&self) -> Result<u32, String> {
        const MAX_HOURS: u32 = 15 * 24; // 最长不超过 15 天 (360 小时)
        match self.new_post_deadline_preset {
            0 => Ok(24),      // 1 天
            1 => Ok(72),      // 3 天
            2 => Ok(168),     // 7 天
            _ => {
                let raw = self.new_post_custom_deadline_val.trim();
                let val: u32 = raw
                    .parse()
                    .map_err(|_| "请输入有效的正整数自定义时长".to_owned())?;
                if val == 0 {
                    return Err("截止时长必须大于 0".into());
                }
                let hours = if self.new_post_custom_deadline_is_days {
                    val.saturating_mul(24)
                } else {
                    val
                };
                if hours > MAX_HOURS {
                    return Err("加急截止时长最长不超过 15 天（360 小时）".into());
                }
                Ok(hours)
            }
        }
    }

    pub fn poll_expired_urgent_posts_throttled(&mut self, user_id: &str) {
        if let Some(last) = self.last_urgent_poll {
            if last.elapsed() < Duration::from_secs(10) {
                return;
            }
        }
        self.poll_expired_urgent_posts(user_id);
    }

    /// Atomically delete ONLY urgent posts that are STILL urgent & expired in the LIVE database
    /// (fixes D06 stale-cache deletion of extended posts & D07 orphan notification cleanup!).
    pub fn poll_expired_urgent_posts(&mut self, user_id: &str) {
        self.last_urgent_poll = Some(Instant::now());
        let now_utc = chrono::Utc::now();
        let deleted_ids: Vec<String> = {
            let Some(db) = &mut self.db else { return };
            let Ok(tx) = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            else {
                return;
            };
            let candidates: Vec<(String, String, i64)> = {
                let Ok(mut stmt) = tx.prepare(
                    "SELECT id, expires_at, COALESCE(version, 1)
                     FROM blog_posts
                     WHERE category = 'urgent' AND visibility != 'draft' AND expires_at IS NOT NULL",
                ) else {
                    return;
                };
                stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default()
            };
            let expired: Vec<(String, String, i64)> = candidates
                .into_iter()
                .filter(|(_, exp, _)| {
                    chrono::DateTime::parse_from_rfc3339(exp.trim())
                        .map(|dt| now_utc >= dt.with_timezone(&chrono::Utc))
                        .unwrap_or(false)
                })
                .collect();
            if expired.is_empty() {
                let _ = tx.commit();
                return;
            }
            let mut removed = Vec::new();
            let mut ok = true;
            for (id, exp, ver) in &expired {
                match tx.execute(
                    "DELETE FROM blog_posts
                     WHERE id = ?1 AND category = 'urgent' AND expires_at = ?2 AND COALESCE(version, 1) = ?3",
                    params![id, exp, ver],
                ) {
                    Ok(1) => {
                        if tx
                            .execute(
                                "DELETE FROM community_notifications WHERE ref_post_id = ?1 AND kind = 'urgent'",
                                [id],
                            )
                            .is_err()
                            || tx
                                .execute(
                                    "DELETE FROM community_bookmarks WHERE kind = 'blog' AND target_id = ?1",
                                    [id],
                                )
                                .is_err()
                            || tx
                                .execute("DELETE FROM blog_bookmarks WHERE post_id = ?1", [id])
                                .is_err()
                        {
                            ok = false;
                            break;
                        }
                        removed.push(id.clone());
                    }
                    Ok(_) => {
                        // Row was concurrently extended, converted to normal, or already deleted -> skip safely!
                    }
                    Err(_) => {
                        // Trigger / write failure -> rollback whole transaction so notifications stay consistent!
                        ok = false;
                        break;
                    }
                }
            }
            if !ok || tx.commit().is_err() {
                return;
            }
            removed
        };
        if deleted_ids.is_empty() {
            return;
        }
        if let Some(sel) = &self.selected_post_id {
            if deleted_ids.contains(sel) {
                self.selected_post_id = None;
                self.comments.clear();
            }
        }
        self.detached_post_ids.retain(|id| !deleted_ids.contains(id));
        self.reload_local(user_id);
    }

    /// Recursive count of non-draft blogs linked to a pool (aggregates root + all subfolders).
    pub fn blog_count_for_pool(&self, pool_id: &str) -> usize {
        self.posts
            .iter()
            .filter(|p| p.visibility != "draft" && p.pool_id.as_deref() == Some(pool_id))
            .count()
    }

    /// Recursive count of non-draft blogs linked to `folder_id` or any descendant subfolder.
    pub fn blog_count_for_folder(&self, pool_id: &str, folder_id: &str) -> usize {
        let mut set = HashSet::new();
        set.insert(folder_id.to_owned());
        loop {
            let before = set.len();
            for f in &self.all_pool_folders {
                if f.pool_id == pool_id
                    && f.parent_id.as_deref().is_some_and(|pid| set.contains(pid))
                {
                    set.insert(f.id.clone());
                }
            }
            if set.len() == before {
                break;
            }
        }
        self.posts
            .iter()
            .filter(|p| {
                p.visibility != "draft"
                    && p.pool_id.as_deref() == Some(pool_id)
                    && p.folder_id.as_deref().is_some_and(|fid| set.contains(fid))
            })
            .count()
    }

    /// Atomically cascade-update display name across all 7 community tables in ONE SQLite transaction
    /// (fixes D05 partial commit — either all 7 tables update or all roll back cleanly!).
    pub fn rename_user_records(&mut self, user_id: &str, new_name: &str) -> Result<(), String> {
        let clean = new_name.trim();
        if clean.is_empty() {
            return Err("昵称不能为空".into());
        }
        let res: Result<(), String> = (|| {
            let Some(db) = &mut self.db else {
                return Err("社区数据库未打开".into());
            };
            let tx = db
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(|e| format!("无法开启改名事务：{e}"))?;
            let stmts = [
                "UPDATE public_pools SET owner_name = ?1 WHERE owner_id = ?2",
                "UPDATE public_pool_papers SET contributor_name = ?1 WHERE contributor_id = ?2",
                "UPDATE pool_comments SET author_name = ?1 WHERE author_id = ?2",
                "UPDATE blog_posts SET author_name = ?1 WHERE author_id = ?2",
                "UPDATE blog_comments SET author_name = ?1 WHERE author_id = ?2",
                "UPDATE endorse_codes SET creator_name = ?1 WHERE creator_user_id = ?2",
                "UPDATE university_theme_proposals SET proposer_name = ?1 WHERE proposer_id = ?2",
            ];
            for sql in stmts {
                tx.execute(sql, params![clean, user_id])
                    .map_err(|e| format!("同步历史昵称失败：{e}"))?;
            }
            tx.commit().map_err(|e| format!("提交改名事务失败：{e}"))
        })();
        if let Err(err) = res {
            self.set_feedback(false, format!("昵称同步失败：{err}"));
            return Err(err);
        }
        self.reload_local(user_id);
        Ok(())
    }

    fn set_msg_setting_field(&mut self, key: &str, value: bool) {
        match key {
            "msg_notify_reply" => self.msg_settings.notify_reply = value,
            "msg_notify_mention" => self.msg_settings.notify_mention = value,
            "msg_notify_like" => self.msg_settings.notify_like = value,
            "msg_notify_urgent_broadcast" => self.msg_settings.notify_urgent_broadcast = value,
            "msg_allow_stranger_dm" => self.msg_settings.allow_stranger_dm = value,
            _ => {}
        }
    }

    fn default_msg_setting_field(key: &str) -> bool {
        let def = MessageSettings::default();
        match key {
            "msg_notify_reply" => def.notify_reply,
            "msg_notify_mention" => def.notify_mention,
            "msg_notify_like" => def.notify_like,
            "msg_notify_urgent_broadcast" => def.notify_urgent_broadcast,
            "msg_allow_stranger_dm" => def.allow_stranger_dm,
            _ => true,
        }
    }

    /// Save one message setting key independently so concurrent toggles never clobber each other (R16),
    /// and strictly verify SQLite persistence — reverting UI state & surfacing an error on lock/failure (D14).
    pub fn save_message_setting_key(&mut self, key: &str, value: bool) -> Result<(), String> {
        let write_res: Result<usize, String> = match &self.db {
            Some(db) => db
                .execute(
                    "INSERT OR REPLACE INTO community_prefs(key, value) VALUES(?1, ?2)",
                    params![key, if value { "1" } else { "0" }],
                )
                .map_err(|e| e.to_string()),
            None => Err("社区数据库未打开".into()),
        };
        match write_res {
            Ok(affected) if affected >= 1 => {
                self.set_msg_setting_field(key, value);
                self.set_feedback(true, "已保存消息通知设置");
                Ok(())
            }
            Ok(_) => {
                let persisted = self.read_persisted_msg_setting(key, !value);
                self.set_msg_setting_field(key, persisted);
                let msg = "保存消息通知设置失败（未写入记录），已恢复原状态，请稍后重试".to_owned();
                self.set_feedback(false, &msg);
                Err(msg)
            }
            Err(err) => {
                let persisted = self.read_persisted_msg_setting(key, !value);
                self.set_msg_setting_field(key, persisted);
                let msg = format!("保存消息通知设置失败（数据库正忙或被锁定），已恢复原状态，请稍后重试：{err}");
                self.set_feedback(false, &msg);
                Err(msg)
            }
        }
    }

    fn read_persisted_msg_setting(&self, key: &str, fallback: bool) -> bool {
        let Some(db) = &self.db else {
            return fallback;
        };
        match db
            .query_row(
                "SELECT value FROM community_prefs WHERE key = ?1",
                [key],
                |r| r.get::<_, String>(0),
            )
            .optional()
        {
            Ok(Some(v)) => v == "1" || v.eq_ignore_ascii_case("true"),
            Ok(None) => Self::default_msg_setting_field(key),
            Err(_) => fallback,
        }
    }

    /// Save persistent resizable splitter widths/heights and community preferences.
    pub fn save_layout_prefs(&self) {
        let Some(db) = &self.db else { return };
        let tab_str = match self.pref_default_tab {
            CommunityTab::Discussions => "discussions",
            CommunityTab::Blog => "blog",
            _ => "pools",
        };
        let filter_str = match self.pref_default_pool_filter {
            PoolFilter::UniversityOnly => "university",
            PoolFilter::OtherOnly => "other",
            PoolFilter::MySchoolOnly => "my_school",
            PoolFilter::All => "all",
        };
        let pairs = [
            ("rail_width", self.rail_width.to_string()),
            ("pools_left_width", self.pools_left_width.to_string()),
            ("pools_right_width", self.pools_right_width.to_string()),
            ("pools_right_panel_open", if self.pools_right_panel_open { "1" } else { "0" }.to_owned()),
            ("pools_comments_height", self.pools_comments_height.to_string()),
            ("blog_list_width", self.blog_list_width.to_string()),
            ("blog_editor_ratio", self.blog_editor_ratio.to_string()),
            ("msg_nav_width", self.msg_nav_width.to_string()),
            ("msg_peer_width", self.msg_peer_width.to_string()),
            ("discussions_left_width", self.discussions_left_width.to_string()),
            ("pref_default_tab", tab_str.to_owned()),
            ("pref_default_pool_filter", filter_str.to_owned()),
            ("pref_show_profile_bookmarks", if self.pref_show_profile_bookmarks { "1" } else { "0" }.to_owned()),
            ("pref_show_profile_comments", if self.pref_show_profile_comments { "1" } else { "0" }.to_owned()),
            ("pref_notify_in_main_window", if self.pref_notify_in_main_window { "1" } else { "0" }.to_owned()),
            ("pref_stealth_mode", if self.pref_stealth_mode { "1" } else { "0" }.to_owned()),
            ("pref_followed_disciplines", self.pref_followed_disciplines.join("|")),
        ];
        for (k, v) in pairs {
            let _ = db.execute(
                "INSERT OR REPLACE INTO community_prefs(key, value) VALUES(?1, ?2)",
                params![k, v],
            );
        }
    }

    pub fn pool_activity_score(&self, pool: &PublicPool) -> usize {
        let blogs = self.posts.iter().filter(|b| b.pool_id.as_deref() == Some(pool.id.as_str())).count();
        pool.paper_count * 3 + blogs * 2
    }

    pub fn all_known_disciplines(&self) -> Vec<String> {
        let mut set = std::collections::BTreeSet::new();
        for p in &self.pools {
            let d = p.discipline.trim();
            if !d.is_empty() {
                set.insert(d.to_owned());
            }
            for t in p.tags.split(&[',', '，', ';', '；'][..]) {
                let t = t.trim();
                if !t.is_empty() {
                    set.insert(t.to_owned());
                }
            }
        }
        set.into_iter().collect()
    }

    pub fn remote_media_cache_bytes(&self) -> u64 {
        let dir = self.data_dir.join("community_media").join("remote");
        std::fs::read_dir(dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.metadata().ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum()
    }

    pub fn clear_remote_media_cache(&mut self) -> usize {
        let dir = self.data_dir.join("community_media").join("remote");
        let mut removed = 0usize;
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                if entry.path().is_file() && std::fs::remove_file(entry.path()).is_ok() {
                    removed += 1;
                }
            }
        }
        self.media_cache = {
            let mut mc = MediaCache::default();
            mc.set_remote_cache_dir(dir);
            mc
        };
        removed
    }

    pub fn is_bookmarked(&self, kind: &str, target_id: &str) -> bool {
        self.bookmarks
            .iter()
            .any(|b| b.kind == kind && b.target_id == target_id)
    }

    pub fn toggle_universal_bookmark(
        &mut self,
        kind: &str,
        target_id: &str,
        title: &str,
        subtitle: &str,
        pool_id: Option<&str>,
        user_id: &str,
    ) {
        let existed = self.is_bookmarked(kind, target_id);
        if let Some(db) = &self.db {
            if existed {
                let _ = db.execute(
                    "DELETE FROM community_bookmarks WHERE user_id = ?1 AND kind = ?2 AND target_id = ?3",
                    params![user_id, kind, target_id],
                );
                if kind == "blog" {
                    let _ = db.execute(
                        "DELETE FROM blog_bookmarks WHERE post_id = ?1 AND user_id = ?2",
                        params![target_id, user_id],
                    );
                }
            } else {
                let ts = now();
                let _ = db.execute(
                    "INSERT OR REPLACE INTO community_bookmarks(user_id, kind, target_id, title, subtitle, pool_id, created_at)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![user_id, kind, target_id, title, subtitle, pool_id, ts],
                );
                if kind == "blog" {
                    let _ = db.execute(
                        "INSERT OR IGNORE INTO blog_bookmarks(post_id, user_id, created_at) VALUES(?1, ?2, ?3)",
                        params![target_id, user_id, ts],
                    );
                }
            }
        }
        self.reload_local(user_id);
        self.set_feedback(true, if existed { "已取消收藏" } else { "已加入收藏" });
    }

    /// Reset all cross-user in-flight file pickers, drafts, and editor histories when switching/deleting accounts (D03).
    pub fn reset_for_account_switch(&mut self, new_user_id: &str) {
        self.session_epoch = self.session_epoch.wrapping_add(1);
        self.file_pick_rx = None;
        self.file_picking = false;
        self.preview_media_pending.clear();
        if let Some(prev_key) = self.active_pool_comment_draft_key.take() {
            let prev_text = std::mem::take(&mut self.pool_comment_draft);
            let prev_media = std::mem::take(&mut self.pool_comment_media);
            if !prev_text.is_empty() || !prev_media.is_empty() {
                self.pool_comment_drafts_by_key
                    .insert(prev_key, (prev_text, prev_media));
            } else {
                self.pool_comment_drafts_by_key.remove(&prev_key);
            }
        } else {
            self.pool_comment_draft.clear();
            self.pool_comment_media.clear();
        }
        self.blog_target = None;
        self.blog_key.clear();
        self.reply_to_author = None;
        self.reply_to_comment_id = None;
        self.new_comment_draft.clear();
        self.new_comment_media.clear();
        self.dm_input_draft.clear();
        self.dm_media_draft.clear();
        self.apply_uni_draft.clear();
        self.apply_note_draft.clear();
        self.theme_vote_image_draft.clear();
        self.pool_bg_modal_pool_id = None;
        self.pool_bg_image_draft.clear();
        self.verification_rx = None;
        self.verification_poll = None;
        self.remote_profile = None;
        self.verification_requests.clear();
        self.endorse_codes.clear();
        self.is_dev_admin = false;
        self.dev_mode_unlocked = false;
        self.dev_pin_draft.clear();
        self.dev_pin_confirm_draft.clear();
        self.show_dev_mode_prompt = false;
        self.profile_drafts_loaded_for = None;
        self.reload_local(new_user_id);
        self.readme_editor_state.reset(&self.profile_readme_draft);
        self.blog_editor_state.reset(&self.new_post_body);
    }

    /// Non-blocking OS file dialog runner bound to `(owner_user_id, session_epoch)` so late
    /// dialogs from a previous account can never pollute another user's drafts (D03).
    pub fn start_file_pick(&mut self, owner_user_id: &str, target: FilePickTarget) {
        if self.file_picking {
            return;
        }
        let owner_user_id = owner_user_id.to_owned();
        let session_epoch = self.session_epoch;
        let (tx, rx) = mpsc::channel();
        self.file_pick_rx = Some(rx);
        self.file_picking = true;
        std::thread::spawn(move || {
            let paths = match &target {
                FilePickTarget::UniversityEmblem { .. } => rfd::FileDialog::new()
                    .set_title("选择高校校徽图片")
                    .add_filter("图片", &["png", "jpg", "jpeg", "webp", "svg"])
                    .pick_file()
                    .into_iter()
                    .collect(),
                FilePickTarget::UniversityThemeImage
                | FilePickTarget::PoolBackgroundImage { .. } => rfd::FileDialog::new()
                    .set_title("选择背景图片")
                    .add_filter("背景图片", &["png", "jpg", "jpeg", "webp"])
                    .pick_file()
                    .into_iter()
                    .collect(),
                FilePickTarget::PoolPdfs { .. } => rfd::FileDialog::new()
                    .set_title("选择要上传的 PDF 文献")
                    .add_filter("PDF", &["pdf"])
                    .pick_files()
                    .unwrap_or_default(),
                FilePickTarget::LocalReadme => rfd::FileDialog::new()
                    .set_title("选择本地 README.md")
                    .add_filter("Markdown", &["md", "markdown", "txt"])
                    .pick_file()
                    .into_iter()
                    .collect(),
                FilePickTarget::PoolCommentMedia { .. }
                | FilePickTarget::BlogCommentMedia(_)
                | FilePickTarget::DmMedia
                | FilePickTarget::PreviewReplyMedia(_) => rfd::FileDialog::new()
                    .set_title("选择图片 / GIF")
                    .add_filter("图片 / GIF", &["png", "jpg", "jpeg", "gif", "webp", "svg"])
                    .pick_files()
                    .unwrap_or_default(),
            };
            let _ = tx.send(FilePickResult {
                target,
                owner_user_id,
                session_epoch,
                paths,
            });
        });
    }

    pub fn poll_file_pick(&mut self, ctx: &egui::Context, current_user_id: &str) {
        let Some(rx) = &self.file_pick_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(res) => {
                self.file_pick_rx = None;
                self.file_picking = false;
                if res.owner_user_id != current_user_id
                    || res.session_epoch != self.session_epoch
                    || res.paths.is_empty()
                {
                    return;
                }
                match res.target {
                    FilePickTarget::UniversityEmblem {
                        university,
                        user_id,
                    } => {
                        if user_id != current_user_id {
                            return;
                        }
                        if let Some(copied) = self.copy_theme_image_from(&res.paths[0]) {
                            self.save_university_emblem_path(&university, &copied, &user_id);
                        }
                    }
                    FilePickTarget::UniversityThemeImage => {
                        if !self.show_theme_vote_modal {
                            return;
                        }
                        if let Some(copied) = self.copy_theme_image_from(&res.paths[0]) {
                            self.theme_vote_image_draft = copied;
                            self.theme_vote_focus_x = 0.5;
                            self.theme_vote_focus_y = 0.5;
                            self.theme_vote_zoom = 1.0;
                        }
                    }
                    FilePickTarget::PoolBackgroundImage { pool_id } => {
                        if self.pool_bg_modal_pool_id.as_deref() == Some(pool_id.as_str()) {
                            if let Some(copied) = self.copy_theme_image_from(&res.paths[0]) {
                                self.pool_bg_image_draft = copied;
                                self.pool_bg_focus_x = 0.5;
                                self.pool_bg_focus_y = 0.5;
                                self.pool_bg_zoom = 1.0;
                            }
                        }
                    }
                    FilePickTarget::PoolPdfs {
                        pool_id,
                        user_id,
                        user_name,
                    } => {
                        if user_id == current_user_id {
                            self.upload_pdf_paths_to_pool(&pool_id, res.paths, &user_id, &user_name);
                        }
                    }
                    FilePickTarget::LocalReadme => {
                        if self.profile_tab != ProfileTab::Edit {
                            return;
                        }
                        if let Ok(content) = std::fs::read_to_string(&res.paths[0]) {
                            self.profile_readme_draft = content;
                            self.readme_editor_state.reset(&self.profile_readme_draft);
                            self.set_feedback(true, "已插入本地 README.md");
                        } else {
                            self.set_feedback(false, "无法读取所选 README 文件");
                        }
                    }
                    FilePickTarget::PoolCommentMedia { pool_id } => {
                        let dir = self.media_dir();
                        let added: Vec<String> = res
                            .paths
                            .iter()
                            .filter_map(|p| copy_attachment(p, &dir))
                            .collect();
                        if !added.is_empty() {
                            let target_key = self.pool_key(current_user_id, &pool_id);
                            if self.active_pool_comment_draft_key.as_ref() == Some(&target_key) {
                                self.pool_comment_media.extend(added);
                            } else {
                                self.pool_comment_drafts_by_key
                                    .entry(target_key)
                                    .or_default()
                                    .1
                                    .extend(added);
                            }
                        }
                    }
                    FilePickTarget::BlogCommentMedia(key) => {
                        let dir = self.media_dir();
                        let added = res.paths.iter().filter_map(|p| copy_attachment(p, &dir));
                        if key == self.blog_key {
                            self.new_comment_media.extend(added);
                        } else {
                            let (text, mut media) = self.read_comment(&key);
                            media.extend(added);
                            self.write_comment(&key, &text, &media);
                        }
                    }
                    FilePickTarget::DmMedia => {
                        let dir = self.media_dir();
                        self.dm_media_draft.extend(
                            res.paths
                                .iter()
                                .filter_map(|p| copy_attachment(p, &dir)),
                        );
                    }
                    FilePickTarget::PreviewReplyMedia(key) => {
                        let dir = self.media_dir();
                        self.preview_media_pending
                            .entry(key)
                            .or_default()
                            .extend(res.paths.iter().filter_map(|p| copy_attachment(p, &dir)));
                    }
                }
            }
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(80));
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.file_pick_rx = None;
                self.file_picking = false;
            }
        }
    }

    pub fn copy_theme_image_from(&self, file: &Path) -> Option<String> {
        let dir = self.data_dir.join("community_media").join("uni_themes");
        let _ = std::fs::create_dir_all(&dir);
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("png")
            .to_ascii_lowercase();
        let dst = dir.join(format!("{}.{ext}", Uuid::new_v4().simple()));
        std::fs::copy(file, &dst).ok()?;
        Some(dst.to_string_lossy().into_owned())
    }

    /// Save an already-copied emblem image path for `university` (D07: surfaces DB errors).
    pub fn save_university_emblem_path(
        &mut self,
        university: &str,
        img_path: &str,
        user_id: &str,
    ) -> bool {
        let uni = university.trim();
        if uni.is_empty() || img_path.trim().is_empty() {
            return false;
        }
        let Some(db) = &self.db else {
            self.set_feedback(false, "本地社区数据库未就绪，无法保存校徽");
            return false;
        };
        let cur_mode = self
            .university_themes
            .get(uni)
            .map(|t| t.mode.clone())
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| "emblem".into());
        let cur_bg = self
            .university_themes
            .get(uni)
            .map(|t| t.image_path.clone())
            .unwrap_or_default();
        if let Err(err) = db.execute(
            "INSERT INTO university_themes(university, mode, image_path, emblem_path, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(university) DO UPDATE SET
               emblem_path = excluded.emblem_path,
               updated_at = excluded.updated_at",
            params![uni, cur_mode, cur_bg, img_path, now()],
        ) {
            self.set_feedback(false, format!("保存校徽失败：{err}"));
            return false;
        }
        self.reload_local(user_id);
        self.set_feedback(true, format!("已上传「{uni}」官方校徽"));
        true
    }

    /// Upload a real university emblem image asynchronously (non-blocking).
    pub fn upload_university_emblem(&mut self, university: &str, user_id: &str) {
        if self.is_guest_readonly() {
            self.set_feedback(false, "游客仅可浏览，请先申请认证");
            return;
        }
        let uni = university.trim();
        if uni.is_empty() {
            self.set_feedback(false, "该文库尚未关联高校");
            return;
        }
        if !self.can_vote_university_theme(uni) {
            self.set_feedback(false, format!("仅「{uni}」已认证成员可上传本校校徽"));
            return;
        }
        self.start_file_pick(
            user_id,
            FilePickTarget::UniversityEmblem {
                university: uni.to_owned(),
                user_id: user_id.to_owned(),
            },
        );
    }

    /// Check whether `user_id` is allowed to edit a normal (non-university) public library's custom background.
    /// Founders (`owner_id`) and managers (`is_dev_admin`) have permission.
    pub fn can_edit_pool_background(&self, pool: &PublicPool, user_id: &str) -> bool {
        pool.university.trim().is_empty()
            && !self.is_guest_readonly()
            && (pool.owner_id == user_id || self.is_dev_admin)
    }

    /// Set or clear custom background image for a normal (non-university) public library.
    /// Returns `true` iff persisted cleanly to SQLite (D07).
    pub fn set_pool_background(&mut self, pool_id: &str, bg_image_path: &str, user_id: &str) -> bool {
        let Some(pool) = self.pools.iter().find(|p| p.id == pool_id).cloned() else {
            self.set_feedback(false, "目标文库不存在或已删除");
            return false;
        };
        if !self.can_edit_pool_background(&pool, user_id) {
            self.set_feedback(false, "仅文库创始人或管理员可更改普通文库背景");
            return false;
        }
        let Some(db) = &self.db else {
            self.set_feedback(false, "本地社区数据库未就绪，无法保存文库背景");
            return false;
        };
        match db.execute(
            "UPDATE public_pools SET bg_image_path = ?1 WHERE id = ?2",
            params![bg_image_path.trim(), pool_id],
        ) {
            Ok(rows) if rows > 0 => {
                self.reload_local(user_id);
                if bg_image_path.trim().is_empty() {
                    self.set_feedback(true, "已恢复默认文库背景");
                } else {
                    self.set_feedback(true, "已更新文库背景");
                }
                true
            }
            Ok(_) => {
                self.set_feedback(false, "保存文库背景失败：未找到对应文库记录");
                false
            }
            Err(err) => {
                self.set_feedback(false, format!("保存文库背景失败：{err}"));
                false
            }
        }
    }

    // ── Discussion Groups (Public/Private Toggle + Paper Binding) ─────────────
    pub fn is_discussion_public(&self, group_id: &str) -> bool {
        self.discussion_metas
            .get(group_id)
            .is_some_and(|m| m.is_public)
    }

    pub fn sync_discussion_meta(
        &mut self,
        group_id: &str,
        group_name: &str,
        owner_id: &str,
        member_count: usize,
    ) {
        let is_pub = self.is_discussion_public(group_id);
        let ts = now();
        let changed = self.discussion_metas.get(group_id).is_none_or(|m| {
            m.group_name != group_name || m.member_count != member_count || m.owner_id != owner_id
        });
        if !changed {
            return;
        }
        let meta = DiscussionGroupMeta {
            group_id: group_id.to_owned(),
            group_name: group_name.to_owned(),
            is_public: is_pub,
            owner_id: owner_id.to_owned(),
            member_count,
            updated_at: ts.clone(),
        };
        if let Some(db) = &self.db {
            let _ = db.execute(
                "INSERT INTO discussion_group_meta(group_id, group_name, is_public, owner_id, member_count, updated_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(group_id) DO UPDATE SET
                   group_name = excluded.group_name,
                   owner_id = excluded.owner_id,
                   member_count = excluded.member_count,
                   updated_at = excluded.updated_at",
                params![
                    meta.group_id,
                    meta.group_name,
                    if meta.is_public { 1 } else { 0 },
                    meta.owner_id,
                    meta.member_count as i64,
                    ts
                ],
            );
        }
        self.discussion_metas.insert(group_id.to_owned(), meta);
    }

    pub fn set_discussion_public(
        &mut self,
        group_id: &str,
        group_name: &str,
        owner_id: &str,
        member_count: usize,
        is_public: bool,
        user_id: &str,
    ) {
        let _ = self.set_discussion_public_checked(
            group_id,
            group_name,
            owner_id,
            member_count,
            is_public,
            user_id,
        );
    }

    /// Persist discussion group visibility with strict write verification (fixes D04 false success under lock!).
    pub fn set_discussion_public_checked(
        &mut self,
        group_id: &str,
        group_name: &str,
        owner_id: &str,
        member_count: usize,
        is_public: bool,
        user_id: &str,
    ) -> Result<(), String> {
        let ts = now();
        let write_res = {
            let Some(db) = &self.db else {
                let err = "社区数据库未打开".to_owned();
                self.set_feedback(false, &err);
                return Err(err);
            };
            db.execute(
                "INSERT INTO discussion_group_meta(group_id, group_name, is_public, owner_id, member_count, updated_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(group_id) DO UPDATE SET
                   group_name = excluded.group_name,
                   is_public = excluded.is_public,
                   owner_id = excluded.owner_id,
                   member_count = excluded.member_count,
                   updated_at = excluded.updated_at",
                params![
                    group_id,
                    group_name,
                    if is_public { 1 } else { 0 },
                    owner_id,
                    member_count as i64,
                    ts
                ],
            )
            .map_err(|e| e.to_string())
        };
        // Always reload real persisted state so UI accurately mirrors DB even on failure!
        self.reload_local(user_id);
        match write_res {
            Ok(affected) if affected >= 1 => {
                self.sync_discussion_visibility_to_server(group_id, is_public);
                self.set_feedback(
                    true,
                    if is_public {
                        format!("讨论组「{group_name}」已设为公开，将在关联论文中显示")
                    } else {
                        format!("讨论组「{group_name}」已设为私密")
                    },
                );
                Ok(())
            }
            Ok(_) => {
                let err = "更新讨论组公开状态失败：未影响任何记录".to_owned();
                self.set_feedback(false, &err);
                Err(err)
            }
            Err(err) => {
                self.set_feedback(false, format!("更新讨论组公开状态失败（请重试）：{err}"));
                Err(err)
            }
        }
    }

    fn sync_discussion_visibility_to_server(&self, group_id: &str, is_public: bool) {
        let (addr, token, _) = self.verification_session.clone();
        if addr.trim().is_empty() || token.trim().is_empty() {
            return;
        }
        let group_id = group_id.to_owned();
        std::thread::spawn(move || {
            let _ = crate::collab::client::verification_call(
                &addr,
                &token,
                "/api/discussion/visibility",
                &serde_json::json!({ "group_id": group_id, "is_public": is_public }),
            );
        });
    }

    pub fn poll_public_discussions(&mut self, ctx: &egui::Context) {
        let (addr, token, _) = self.verification_session.clone();
        let mut finished: Option<Result<(Vec<DiscussionGroupMeta>, Vec<GroupJoinRequestInfo>, Vec<GroupJoinRequestInfo>), String>> = None;
        if let Some(rx) = &self.public_discussion_rx {
            match rx.try_recv() {
                Ok(res) => finished = Some(res),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(150));
                }
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
        }
        if let Some(res) = finished {
            self.public_discussion_rx = None;
            if let Ok((metas, incoming, outgoing)) = res {
                let old_approved: HashSet<String> = self
                    .public_discussion_outgoing
                    .iter()
                    .filter(|r| r.status == "approved")
                    .map(|r| format!("{}:{}", r.group_id, r.user_id))
                    .collect();
                if outgoing.iter().any(|r| {
                    r.status == "approved"
                        && !old_approved.contains(&format!("{}:{}", r.group_id, r.user_id))
                }) {
                    self.public_discussion_join_approved_pending = true;
                }
                self.public_discussion_incoming = incoming;
                self.public_discussion_outgoing = outgoing;
                if let Some(db) = &self.db {
                    for meta in &metas {
                        let _ = db.execute(
                            "INSERT INTO discussion_group_meta(group_id, group_name, is_public, owner_id, member_count, updated_at)
                             VALUES(?1, ?2, 1, ?3, ?4, ?5)
                             ON CONFLICT(group_id) DO UPDATE SET
                               group_name = excluded.group_name,
                               is_public = 1,
                               owner_id = CASE WHEN excluded.owner_id <> '' THEN excluded.owner_id ELSE discussion_group_meta.owner_id END,
                               member_count = excluded.member_count,
                               updated_at = excluded.updated_at",
                            params![
                                meta.group_id,
                                meta.group_name,
                                meta.owner_id,
                                meta.member_count as i64,
                                meta.updated_at
                            ],
                        );
                    }
                }
                for meta in metas {
                    self.discussion_metas.insert(meta.group_id.clone(), meta);
                }
            }
        }
        let due = self
            .public_discussion_poll
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(15));
        if self.public_discussion_rx.is_none()
            && due
            && !addr.trim().is_empty()
            && !token.trim().is_empty()
            && self.open
        {
            self.public_discussion_poll = Some(Instant::now());
            let (tx, rx) = mpsc::channel();
            self.public_discussion_rx = Some(rx);
            std::thread::spawn(move || {
                let result = (|| -> Result<(Vec<DiscussionGroupMeta>, Vec<GroupJoinRequestInfo>, Vec<GroupJoinRequestInfo>), String> {
                    let public = crate::collab::client::get_json(&addr, &token, "/api/discussion/public")?;
                    let metas: Vec<DiscussionGroupMeta> = serde_json::from_value(public).unwrap_or_default();
                    let reqs = crate::collab::client::get_json(&addr, &token, "/api/discussion/requests")
                        .unwrap_or_else(|_| serde_json::json!({"incoming": [], "outgoing": []}));
                    let incoming: Vec<GroupJoinRequestInfo> = serde_json::from_value(reqs["incoming"].clone()).unwrap_or_default();
                    let outgoing: Vec<GroupJoinRequestInfo> = serde_json::from_value(reqs["outgoing"].clone()).unwrap_or_default();
                    Ok((metas, incoming, outgoing))
                })();
                let _ = tx.send(result);
            });
        }
    }

    pub fn poll_public_discussion_actions(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.public_discussion_action_rx {
            match rx.try_recv() {
                Ok(Ok(msg)) => {
                    self.public_discussion_action_rx = None;
                    if !msg.is_empty() {
                        self.set_feedback(true, msg);
                    }
                }
                Ok(Err(err)) => {
                    self.public_discussion_action_rx = None;
                    self.set_feedback(false, err);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(150));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.public_discussion_action_rx = None;
                }
            }
        }
    }

    pub fn apply_public_discussion(&mut self, group_id: &str, group_name: &str) {
        let (addr, token, _) = self.verification_session.clone();
        if addr.trim().is_empty() || token.trim().is_empty() {
            self.set_feedback(false, "请先登录云端账号后再申请加入");
            return;
        }
        if self.public_discussion_action_rx.is_some() {
            self.set_feedback(false, "正在处理上一次申请，请稍候");
            return;
        }
        let group_id = group_id.to_owned();
        let group_name = group_name.to_owned();
        let (tx, rx) = mpsc::channel();
        self.public_discussion_action_rx = Some(rx);
        std::thread::spawn(move || {
            let res = crate::collab::client::verification_call(
                &addr,
                &token,
                "/api/discussion/apply",
                &serde_json::json!({ "group_id": group_id }),
            )
            .map(|v| {
                v["message"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("已向「{group_name}」提交加入申请，等待群主审核"))
            });
            let _ = tx.send(res);
        });
    }

    pub fn resolve_public_discussion_request(
        &mut self,
        group_id: &str,
        user_id: &str,
        approve: bool,
    ) {
        let (addr, token, _) = self.verification_session.clone();
        if addr.trim().is_empty() || token.trim().is_empty() {
            self.set_feedback(false, "请先登录云端账号");
            return;
        }
        let group_id = group_id.to_owned();
        let user_id = user_id.to_owned();
        let (tx, rx) = mpsc::channel();
        self.public_discussion_action_rx = Some(rx);
        std::thread::spawn(move || {
            let res = crate::collab::client::verification_call(
                &addr,
                &token,
                "/api/discussion/request/resolve",
                &serde_json::json!({
                    "group_id": group_id,
                    "user_id": user_id,
                    "approve": approve,
                }),
            )
            .map(|_| if approve { "已同意加入申请".to_owned() } else { "已拒绝加入申请".to_owned() });
            let _ = tx.send(res);
        });
        self.public_discussion_poll = None;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn bind_paper_to_discussion(
        &mut self,
        group_id: &str,
        paper_title: &str,
        paper_doi: &str,
        paper_sha256: &str,
        pool_id: Option<&str>,
        pool_paper_id: Option<&str>,
        user_id: &str,
    ) {
        let title = paper_title.trim();
        if title.is_empty() || group_id.trim().is_empty() {
            return;
        }
        let clean_doi = paper_doi.trim().to_ascii_lowercase();
        let clean_sha = paper_sha256.trim().to_ascii_lowercase();
        let key = normalize_paper_match_key(title, &clean_doi, &clean_sha);
        let already = self.discussion_links.iter().any(|l| {
            l.group_id == group_id
                && (l.paper_key == key
                    || (pool_paper_id.is_some() && l.pool_paper_id.as_deref() == pool_paper_id)
                    || (!clean_doi.is_empty() && l.paper_doi.to_ascii_lowercase() == clean_doi)
                    || (!clean_sha.is_empty() && l.paper_sha256.to_ascii_lowercase() == clean_sha))
        });
        if already {
            self.set_feedback(true, "该论文已关联到此讨论组");
            return;
        }
        let write_res = if let Some(db) = &self.db {
            db.execute(
                "INSERT INTO discussion_paper_links(id, group_id, paper_key, paper_title, paper_doi, paper_sha256, pool_id, pool_paper_id, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    Uuid::new_v4().to_string(),
                    group_id,
                    key,
                    title,
                    clean_doi,
                    clean_sha,
                    pool_id,
                    pool_paper_id,
                    now()
                ],
            )
            .map_err(|e| e.to_string())
        } else {
            Err("社区数据库未打开".into())
        };
        self.reload_local(user_id);
        match write_res {
            Ok(_) => self.set_feedback(true, format!("已将「{title}」设为讨论论文")),
            Err(err) => self.set_feedback(false, format!("关联论文失败：{err}")),
        }
    }

    pub fn unbind_paper_from_discussion(&mut self, link_id: &str, user_id: &str) {
        if let Some(db) = &self.db {
            let _ = db.execute("DELETE FROM discussion_paper_links WHERE id = ?1", [link_id]);
        }
        self.reload_local(user_id);
        self.set_feedback(true, "已取消关联讨论论文");
    }

    pub fn links_for_discussion(&self, group_id: &str) -> Vec<&DiscussionPaperLink> {
        self.discussion_links
            .iter()
            .filter(|l| l.group_id == group_id)
            .collect()
    }

    /// Return all PUBLIC discussion groups linked to `paper`.
    /// Strict strong-ID priority (fixes D11): if both sides have SHA-256 or DOI and they DISAGREE,
    /// NEVER falsely match by identical title! Title fallback applies ONLY when strong IDs don't conflict.
    pub fn public_discussions_for_paper(&self, paper: &PublicPoolPaper) -> Vec<DiscussionGroupMeta> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for link in &self.discussion_links {
            if !paper_link_matches(link, paper) {
                continue;
            }
            if let Some(meta) = self.discussion_metas.get(&link.group_id) {
                if meta.is_public && seen.insert(meta.group_id.clone()) {
                    out.push(meta.clone());
                }
            }
        }
        out
    }

    pub fn media_dir(&self) -> PathBuf {
        self.data_dir.join("community_media")
    }

    pub fn reload_local(&mut self, user_id: &str) {
        let Some(db) = &self.db else { return };
        self.profile = db
            .query_row(
                "SELECT user_id, edu_email, edu_university, edu_verified, endorsed, endorsed_university,
                        endorsed_lab, endorsed_by, self_university, self_department,
                        COALESCE(self_campus, ''), COALESCE(academic_role, ''), COALESCE(lab_name, ''),
                        COALESCE(location, ''), COALESCE(website_url, ''), COALESCE(github_url, ''),
                        COALESCE(scholar_url, ''), COALESCE(orcid, ''), COALESCE(public_email, ''),
                        COALESCE(bio, ''), COALESCE(research_interests, ''), COALESCE(profile_readme, '')
                 FROM user_verification WHERE user_id = ?1",
                [user_id],
                |r| {
                    Ok(VerificationProfile {
                        user_id: r.get(0)?,
                        edu_email: r.get(1)?,
                        edu_university: r.get(2)?,
                        edu_verified: r.get::<_, i64>(3)? != 0,
                        endorsed: r.get::<_, i64>(4)? != 0,
                        endorsed_university: r.get(5)?,
                        endorsed_lab: r.get(6)?,
                        endorsed_by: r.get(7)?,
                        self_university: r.get(8)?,
                        self_department: r.get(9)?,
                        self_campus: r.get(10)?,
                        academic_role: r.get(11)?,
                        lab_name: r.get(12)?,
                        location: r.get(13)?,
                        website_url: r.get(14)?,
                        github_url: r.get(15)?,
                        scholar_url: r.get(16)?,
                        orcid: r.get(17)?,
                        public_email: r.get(18)?,
                        bio: r.get(19)?,
                        research_interests: r.get(20)?,
                        profile_readme: r.get(21)?,
                    })
                },
            )
            .optional()
            .unwrap_or(None)
            .unwrap_or_else(|| VerificationProfile {
                user_id: user_id.to_owned(),
                ..Default::default()
            });
        if self.profile_drafts_loaded_for.as_deref() != Some(user_id) {
            self.session_epoch = self.session_epoch.wrapping_add(1);
            self.file_pick_rx = None;
            self.file_picking = false;
            self.preview_media_pending.clear();
            self.profile_drafts_loaded_for = Some(user_id.to_owned());
            let verified_or_admin =
                self.profile.edu_verified || self.profile.endorsed || self.is_dev_admin;
            // Guest / unverified affiliation form starts clean (never pre-filled by default)
            self.self_uni_draft = if verified_or_admin {
                self.profile.self_university.clone()
            } else {
                String::new()
            };
            self.self_dept_draft = if verified_or_admin {
                self.profile.self_department.clone()
            } else {
                String::new()
            };
            self.self_campus_draft = if verified_or_admin {
                self.profile.self_campus.clone()
            } else {
                String::new()
            };
            self.academic_role_draft = self.profile.academic_role.clone();
            self.lab_name_draft = self.profile.lab_name.clone();
            self.location_draft = self.profile.location.clone();
            self.website_url_draft = self.profile.website_url.clone();
            self.github_url_draft = self.profile.github_url.clone();
            self.scholar_url_draft = self.profile.scholar_url.clone();
            self.orcid_draft = self.profile.orcid.clone();
            self.public_email_draft = self.profile.public_email.clone();
            self.bio_draft = self.profile.bio.clone();
            self.interests_draft = self.profile.research_interests.clone();
            self.profile_readme_draft = self.profile.profile_readme.clone();
        }

        if self.verification_session.1.is_empty(){
        if let Ok(mut stmt) = db.prepare(
            "SELECT code, university, lab_name, creator_name, max_uses, used_count, created_at
             FROM endorse_codes WHERE creator_user_id=?1 AND used_count<max_uses ORDER BY created_at DESC",
        ) {
            self.endorse_codes = stmt
                .query_map([user_id], |r| {
                    Ok(EndorseCodeRecord {
                        code: r.get(0)?,
                        university: r.get(1)?,
                        lab_name: r.get(2)?,
                        creator_name: r.get(3)?,
                        max_uses: r.get(4)?,
                        used_count: r.get(5)?,
                        created_at: r.get(6)?,
                        expires_at: String::new(),
                        revoked: false,
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }

        } else {
            Self::apply_remote_profile(
                &mut self.profile,
                self.remote_profile.as_ref(),
                self.is_dev_admin,
            );
        }

        if let Ok(mut stmt) = db.prepare(
            "SELECT p.id, p.title, p.description, p.university, p.department, p.discipline,
                    COALESCE(p.tags, ''), p.visibility, p.owner_id, p.owner_name, p.owner_edu_verified,
                    COALESCE(p.bg_image_path, ''), COALESCE(p.announcement, ''), p.created_at,
                    (SELECT COUNT(*) FROM public_pool_papers pp WHERE pp.pool_id = p.id)
             FROM public_pools p ORDER BY p.created_at DESC",
        ) {
            self.pools = stmt
                .query_map([], |r| {
                    Ok(PublicPool {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        description: r.get(2)?,
                        university: r.get(3)?,
                        department: r.get(4)?,
                        discipline: r.get(5)?,
                        tags: r.get(6)?,
                        visibility: r.get(7)?,
                        owner_id: r.get(8)?,
                        owner_name: r.get(9)?,
                        owner_edu_verified: r.get::<_, i64>(10)? != 0,
                        bg_image_path: r.get(11)?,
                        announcement: r.get(12)?,
                        created_at: r.get(13)?,
                        paper_count: r.get::<_, i64>(14)?.max(0) as usize,
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }

        self.paper_cross_pool_index.clear();
        if let Ok(mut stmt) = db.prepare(
            "SELECT pp.pool_id, p.title, COALESCE(p.university, ''), COALESCE(pp.sha256, ''), COALESCE(pp.doi, '')
             FROM public_pool_papers pp
             JOIN public_pools p ON p.id = pp.pool_id",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            }) {
                for (pid, ptitle, puni, sha, doi) in rows.flatten() {
                    let entry = (pid, ptitle, puni);
                    let clean_sha = sha.trim().to_ascii_lowercase();
                    if !clean_sha.is_empty() {
                        let list = self
                            .paper_cross_pool_index
                            .entry(format!("sha:{clean_sha}"))
                            .or_default();
                        if !list.iter().any(|x| x.0 == entry.0) {
                            list.push(entry.clone());
                        }
                    }
                    let clean_doi = doi.trim().to_ascii_lowercase();
                    if !clean_doi.is_empty() {
                        let list = self
                            .paper_cross_pool_index
                            .entry(format!("doi:{clean_doi}"))
                            .or_default();
                        if !list.iter().any(|x| x.0 == entry.0) {
                            list.push(entry);
                        }
                    }
                }
            }
        }

        if let Ok(mut stmt) = db.prepare(
            "SELECT p.id, p.pool_id, p.folder_id, COALESCE(p.folder_name, ''),
                    COALESCE(p.ref_paper_title, ''), p.title,
                    COALESCE(p.summary, ''), COALESCE(p.visibility, 'public'),
                    COALESCE(p.category, 'normal'), p.expires_at,
                    p.content_md, COALESCE(p.is_markdown, 1), COALESCE(p.attachments, ''), p.tags,
                    p.author_id, p.author_name, p.author_university, p.author_edu_verified,
                    p.author_endorsed, COALESCE(p.author_role, ''), COALESCE(p.version, 1), p.created_at,
                    (SELECT COUNT(*) FROM blog_likes l WHERE l.post_id = p.id),
                    (SELECT EXISTS(SELECT 1 FROM blog_likes l WHERE l.post_id = p.id AND l.user_id = ?1)),
                    (SELECT EXISTS(SELECT 1 FROM community_bookmarks b WHERE b.kind = 'blog' AND b.target_id = p.id AND b.user_id = ?1)),
                    (SELECT COUNT(*) FROM blog_comments c WHERE c.post_id = p.id)
             FROM blog_posts p ORDER BY p.created_at DESC",
        ) {
            self.posts = stmt
                .query_map([user_id], |r| {
                    Ok(BlogPost {
                        id: r.get(0)?,
                        pool_id: r.get(1)?,
                        folder_id: r.get(2)?,
                        folder_name: r.get(3)?,
                        ref_paper_title: r.get(4)?,
                        title: r.get(5)?,
                        summary: r.get(6)?,
                        visibility: r.get(7)?,
                        category: r.get(8)?,
                        expires_at: r.get(9)?,
                        content_md: r.get(10)?,
                        is_markdown: r.get::<_, i64>(11)? != 0,
                        attachments: r.get(12)?,
                        tags: r.get(13)?,
                        author_id: r.get(14)?,
                        author_name: r.get(15)?,
                        author_university: r.get(16)?,
                        author_edu_verified: r.get::<_, i64>(17)? != 0,
                        author_endorsed: r.get::<_, i64>(18)? != 0,
                        author_role: r.get(19)?,
                        version: r.get(20)?,
                        created_at: r.get(21)?,
                        likes_count: r.get::<_, i64>(22)?.max(0) as usize,
                        liked_by_me: r.get::<_, i64>(23)? != 0,
                        bookmarked_by_me: r.get::<_, i64>(24)? != 0,
                        comment_count: r.get::<_, i64>(25)?.max(0) as usize,
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }

        if let Ok(mut stmt) = db.prepare(
            "SELECT id, pool_id, parent_id, name, COALESCE(note, ''), created_at FROM pool_folders ORDER BY name COLLATE NOCASE",
        ) {
            self.all_pool_folders = stmt
                .query_map([], |r| {
                    Ok(PoolFolder {
                        id: r.get(0)?,
                        pool_id: r.get(1)?,
                        parent_id: r.get(2)?,
                        name: r.get(3)?,
                        note: r.get(4)?,
                        created_at: r.get(5)?,
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }

        if let Ok(mut stmt) = db.prepare(
            "SELECT kind, target_id, title, subtitle, pool_id, created_at
             FROM community_bookmarks WHERE user_id = ?1 ORDER BY created_at DESC",
        ) {
            self.bookmarks = stmt
                .query_map([user_id], |r| {
                    Ok(BookmarkEntry {
                        kind: r.get(0)?,
                        target_id: r.get(1)?,
                        title: r.get(2)?,
                        subtitle: r.get(3)?,
                        pool_id: r.get(4)?,
                        created_at: r.get(5)?,
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }

        if let Ok(mut stmt) = db.prepare(
            "SELECT group_id, group_name, is_public, owner_id, member_count, updated_at FROM discussion_group_meta",
        ) {
            self.discussion_metas = stmt
                .query_map([], |r| {
                    let gid: String = r.get(0)?;
                    Ok((
                        gid.clone(),
                        DiscussionGroupMeta {
                            group_id: gid,
                            group_name: r.get(1)?,
                            is_public: r.get::<_, i64>(2)? != 0,
                            owner_id: r.get(3)?,
                            member_count: r.get::<_, i64>(4)?.max(0) as usize,
                            updated_at: r.get(5)?,
                        },
                    ))
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }

        if let Ok(mut stmt) = db.prepare(
            "SELECT id, group_id, paper_key, paper_title, paper_doi, paper_sha256, pool_id, pool_paper_id, created_at
             FROM discussion_paper_links ORDER BY created_at DESC",
        ) {
            self.discussion_links = stmt
                .query_map([], |r| {
                    Ok(DiscussionPaperLink {
                        id: r.get(0)?,
                        group_id: r.get(1)?,
                        paper_key: r.get(2)?,
                        paper_title: r.get(3)?,
                        paper_doi: r.get(4)?,
                        paper_sha256: r.get(5)?,
                        pool_id: r.get(6)?,
                        pool_paper_id: r.get(7)?,
                        created_at: r.get(8)?,
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }

        // Load persistent message settings (per-key granular storage takes precedence over legacy blob — R16)
        if let Ok(Some(raw)) = db
            .query_row(
                "SELECT value FROM community_prefs WHERE key = 'message_settings'",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()
        {
            if let Ok(ms) = serde_json::from_str::<MessageSettings>(&raw) {
                self.msg_settings = ms;
            }
        }
        let load_bool = |key: &str| -> Option<bool> {
            db.query_row(
                "SELECT value FROM community_prefs WHERE key = ?1",
                [key],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        };
        if let Some(v) = load_bool("msg_notify_reply") {
            self.msg_settings.notify_reply = v;
        }
        if let Some(v) = load_bool("msg_notify_mention") {
            self.msg_settings.notify_mention = v;
        }
        if let Some(v) = load_bool("msg_notify_like") {
            self.msg_settings.notify_like = v;
        }
        if let Some(v) = load_bool("msg_notify_urgent_broadcast") {
            self.msg_settings.notify_urgent_broadcast = v;
        }
        if let Some(v) = load_bool("msg_allow_stranger_dm") {
            self.msg_settings.allow_stranger_dm = v;
        }
        let load_f32 = |key: &str, default: f32, lo: f32, hi: f32| -> f32 {
            db.query_row(
                "SELECT value FROM community_prefs WHERE key = ?1",
                [key],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
            .and_then(|s| s.parse::<f32>().ok())
            .map(|v| v.clamp(lo, hi))
            .unwrap_or(default)
        };
        self.rail_width = load_f32("rail_width", 210.0, 168.0, 320.0);
        self.pools_left_width = load_f32("pools_left_width", 236.0, 196.0, 280.0);
        self.pools_right_width = load_f32("pools_right_width", 220.0, 180.0, 300.0);
        if let Some(v) = load_bool("pools_right_panel_open") {
            self.pools_right_panel_open = v;
        }
        self.pools_comments_height = load_f32("pools_comments_height", 185.0, 96.0, 420.0);
        self.blog_list_width = load_f32("blog_list_width", 260.0, 185.0, 440.0);
        self.blog_editor_ratio = load_f32("blog_editor_ratio", 0.5, 0.25, 0.78);
        self.msg_nav_width = load_f32("msg_nav_width", 155.0, 120.0, 260.0);
        self.msg_peer_width = load_f32("msg_peer_width", 185.0, 130.0, 320.0);
        self.discussions_left_width = load_f32("discussions_left_width", 250.0, 175.0, 400.0);
        if let Some(v) = load_bool("pref_show_profile_bookmarks") {
            self.pref_show_profile_bookmarks = v;
        }
        if let Some(v) = load_bool("pref_show_profile_comments") {
            self.pref_show_profile_comments = v;
        }
        if let Some(v) = load_bool("pref_notify_in_main_window") {
            self.pref_notify_in_main_window = v;
        }
        if let Some(v) = load_bool("pref_stealth_mode") {
            self.pref_stealth_mode = v;
        }
        let load_str = |key: &str| -> Option<String> {
            db.query_row("SELECT value FROM community_prefs WHERE key = ?1", [key], |r| r.get::<_, String>(0))
                .optional()
                .ok()
                .flatten()
        };
        if let Some(s) = load_str("pref_default_tab") {
            self.pref_default_tab = match s.as_str() {
                "discussions" => CommunityTab::Discussions,
                "blog" => CommunityTab::Blog,
                _ => CommunityTab::Pools,
            };
        }
        if let Some(s) = load_str("pref_default_pool_filter") {
            self.pref_default_pool_filter = match s.as_str() {
                "university" => PoolFilter::UniversityOnly,
                "other" => PoolFilter::OtherOnly,
                "my_school" => PoolFilter::MySchoolOnly,
                _ => PoolFilter::All,
            };
        }
        if let Some(s) = load_str("dev_mode_pin_hash") {
            self.dev_pin_hash = s;
        }
        if let Some(s) = load_str("pref_followed_disciplines") {
            self.pref_followed_disciplines = s
                .split('|')
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .map(str::to_owned)
                .collect();
        }

        // My comments across blogs & pools
        let mut my_list = Vec::new();
        if let Ok(mut stmt) = db.prepare(
            "SELECT c.post_id, COALESCE(p.title, ''), c.content, c.created_at
             FROM blog_comments c LEFT JOIN blog_posts p ON p.id = c.post_id
             WHERE c.author_id = ?1 ORDER BY c.created_at DESC",
        ) {
            if let Ok(rows) = stmt.query_map([user_id], |r| {
                Ok(MyCommentEntry {
                    kind: "blog".into(),
                    target_id: r.get(0)?,
                    target_title: r.get(1)?,
                    content: r.get(2)?,
                    created_at: r.get(3)?,
                })
            }) {
                my_list.extend(rows.flatten());
            }
        }
        if let Ok(mut stmt) = db.prepare(
            "SELECT c.pool_id, COALESCE(p.title, ''), c.content, c.created_at
             FROM pool_comments c LEFT JOIN public_pools p ON p.id = c.pool_id
             WHERE c.author_id = ?1 ORDER BY c.created_at DESC",
        ) {
            if let Ok(rows) = stmt.query_map([user_id], |r| {
                Ok(MyCommentEntry {
                    kind: "pool".into(),
                    target_id: r.get(0)?,
                    target_title: r.get(1)?,
                    content: r.get(2)?,
                    created_at: r.get(3)?,
                })
            }) {
                my_list.extend(rows.flatten());
            }
        }
        my_list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        self.my_comments = my_list;

        if let Ok(mut stmt) = db.prepare(
            "SELECT id, target_user_name, from_user_name, kind, title, content, ref_pool_id, ref_post_id, is_read, created_at
             FROM community_notifications ORDER BY created_at DESC LIMIT 200",
        ) {
            self.notifications = stmt
                .query_map([], |r| {
                    Ok(NotificationItem {
                        id: r.get(0)?,
                        target_user_name: r.get(1)?,
                        from_user_name: r.get(2)?,
                        kind: r.get(3)?,
                        title: r.get(4)?,
                        content: r.get(5)?,
                        ref_pool_id: r.get(6)?,
                        ref_post_id: r.get(7)?,
                        read: r.get::<_, i64>(8)? != 0,
                        created_at: r.get(9)?,
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }

        if let Ok(mut stmt) = db.prepare(
            "SELECT id, peer_name, from_name, to_name, content, COALESCE(media_json, '[]'), is_read, created_at
             FROM direct_messages ORDER BY created_at ASC LIMIT 500",
        ) {
            self.direct_messages = stmt
                .query_map([], |r| {
                    let media_raw: String = r.get(5)?;
                    let media_paths = serde_json::from_str(&media_raw).unwrap_or_default();
                    Ok(DirectMessage {
                        id: r.get(0)?,
                        peer_name: r.get(1)?,
                        from_name: r.get(2)?,
                        to_name: r.get(3)?,
                        content: r.get(4)?,
                        media_paths,
                        read: r.get::<_, i64>(6)? != 0,
                        created_at: r.get(7)?,
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }

        if let Ok(mut stmt) = db.prepare(
            "SELECT kind, target_id, title, visited_at FROM view_history ORDER BY visited_at DESC LIMIT 100",
        ) {
            self.history = stmt
                .query_map([], |r| {
                    Ok(HistoryEntry {
                        kind: r.get(0)?,
                        target_id: r.get(1)?,
                        title: r.get(2)?,
                        visited_at: r.get(3)?,
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }

        if let Ok(mut stmt) = db.prepare(
            "SELECT university, mode, image_path, COALESCE(emblem_path, ''), updated_at FROM university_themes",
        ) {
            self.university_themes = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        UniversityTheme {
                            university: r.get(0)?,
                            mode: r.get(1)?,
                            image_path: r.get(2)?,
                            emblem_path: r.get(3)?,
                            updated_at: r.get(4)?,
                        },
                    ))
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }

        if let Ok(mut stmt) = db.prepare(
            "SELECT p.id, p.university, p.proposer_id, p.proposer_name, p.target_mode,
                    p.image_path, p.description, p.duration_hours, p.created_at, p.expires_at, p.status,
                    (SELECT COUNT(*) FROM university_theme_votes v WHERE v.proposal_id = p.id AND v.approve = 1),
                    (SELECT COUNT(*) FROM university_theme_votes v WHERE v.proposal_id = p.id AND v.approve = 0),
                    (SELECT v.approve FROM university_theme_votes v WHERE v.proposal_id = p.id AND v.user_id = ?1)
             FROM university_theme_proposals p ORDER BY p.created_at DESC LIMIT 40",
        ) {
            self.theme_proposals = stmt
                .query_map([user_id], |r| {
                    let my_vote_raw: Option<i64> = r.get(13)?;
                    Ok(ThemeVoteProposal {
                        id: r.get(0)?,
                        university: r.get(1)?,
                        proposer_id: r.get(2)?,
                        proposer_name: r.get(3)?,
                        target_mode: r.get(4)?,
                        image_path: r.get(5)?,
                        description: r.get(6)?,
                        duration_hours: r.get::<_, i64>(7)?.max(1) as u32,
                        created_at: r.get(8)?,
                        expires_at: r.get(9)?,
                        status: r.get(10)?,
                        yes_votes: r.get::<_, i64>(11)?.max(0) as usize,
                        no_votes: r.get::<_, i64>(12)?.max(0) as usize,
                        my_vote: my_vote_raw.map(|v| v != 0),
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }

        if let Some(pid) = self.selected_pool_id.clone() {
            self.load_pool_folders(&pid);
            self.load_pool_papers(&pid);
        }
        // D30: Keep comment list & draft strictly bound to the active comments tab when comments window is open
        let comment_pid = if !self.pools_comments_collapsed {
            self.active_comment_pool_id
                .clone()
                .or_else(|| self.selected_pool_id.clone())
        } else {
            self.selected_pool_id.clone()
        };
        if let Some(cpid) = comment_pid {
            self.load_pool_comments(&cpid, user_id);
        }
        if let Some(post_id) = self.selected_post_id.clone() {
            self.load_post_comments(&post_id, user_id);
        }
    }

    pub fn load_pool_folders(&mut self, pool_id: &str) {
        let Some(db) = &self.db else { return };
        if let Ok(mut stmt) = db.prepare(
            "SELECT id, pool_id, parent_id, name, COALESCE(note, ''), created_at FROM pool_folders WHERE pool_id = ?1 ORDER BY name COLLATE NOCASE",
        ) {
            self.pool_folders = stmt
                .query_map([pool_id], |r| {
                    Ok(PoolFolder {
                        id: r.get(0)?,
                        pool_id: r.get(1)?,
                        parent_id: r.get(2)?,
                        name: r.get(3)?,
                        note: r.get(4)?,
                        created_at: r.get(5)?,
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }
    }

    pub fn load_pool_papers(&mut self, pool_id: &str) {
        self.pool_papers = self.read_pool_papers(pool_id);
    }

    pub fn read_pool_papers(&self, pool_id: &str) -> Vec<PublicPoolPaper> {
        let Some(db) = &self.db else { return Vec::new() };
        if let Ok(mut stmt) = db.prepare(
            "SELECT id, pool_id, folder_id, COALESCE(sha256, ''), COALESCE(pdf_path, ''),
                    title, authors, year, journal, doi, abstract_text, contributor_id,
                    contributor_name, COALESCE(contributor_role, ''), created_at, COALESCE(updated_at, created_at)
             FROM public_pool_papers WHERE pool_id = ?1 ORDER BY COALESCE(updated_at, created_at) DESC",
        ) {
            return stmt
                .query_map([pool_id], |r| {
                    Ok(PublicPoolPaper {
                        id: r.get(0)?,
                        pool_id: r.get(1)?,
                        folder_id: r.get(2)?,
                        sha256: r.get(3)?,
                        pdf_path: r.get(4)?,
                        title: r.get(5)?,
                        authors: r.get(6)?,
                        year: r.get(7)?,
                        journal: r.get(8)?,
                        doi: r.get(9)?,
                        abstract_text: r.get(10)?,
                        contributor_id: r.get(11)?,
                        contributor_name: r.get(12)?,
                        contributor_role: r.get(13)?,
                        created_at: r.get(14)?,
                        updated_at: r.get(15)?,
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }
        Vec::new()
    }

    fn pool_key(&self, user: &str, pool: &str) -> (String, String) {
        (
            serde_json::json!([self.draft_server, user]).to_string(),
            pool.to_owned(),
        )
    }
    pub fn read_comment(&mut self, key: &str) -> (String, Vec<String>) {
        if let Some(saved) = self.comment_cache.get(key) {
            return saved.clone();
        }
        let saved = self
            .db
            .as_ref()
            .and_then(|db| {
                db.query_row(
                    "SELECT content,media_json FROM comment_drafts WHERE target=?1",
                    [key],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .ok()
            })
            .map(|(text, m)| (text, serde_json::from_str(&m).unwrap_or_default()))
            .unwrap_or_default();
        self.comment_cache.insert(key.into(), saved.clone());
        saved
    }
    pub fn write_comment(&mut self, key: &str, text: &str, media: &[String]) {
        if key.is_empty()
            || self
                .comment_cache
                .get(key)
                .is_some_and(|(t, m)| t == text && m == media)
        {
            return;
        }
        let Some(db) = &self.db else {
            return;
        };
        let result = if text.is_empty() && media.is_empty() {
            db.execute("DELETE FROM comment_drafts WHERE target=?1", [key])
        } else {
            db.execute(
                "INSERT OR REPLACE INTO comment_drafts VALUES(?1,?2,?3)",
                params![key, text, serde_json::json!(media).to_string()],
            )
        };
        match result {
            Ok(_) => {
                self.comment_cache
                    .insert(key.into(), (text.into(), media.to_vec()));
            }
            Err(e) => self.set_feedback(false, format!("草稿未保存：{e}")),
        }
    }
    pub fn save_comments(&mut self) {
        if let Some(target) = &self.active_pool_comment_draft_key {
            let key = serde_json::json!(target).to_string();
            self.write_comment(
                &key,
                &self.pool_comment_draft.clone(),
                &self.pool_comment_media.clone(),
            );
        }
        if !self.blog_key.is_empty() {
            self.write_comment(
                &self.blog_key.clone(),
                &self.new_comment_draft.clone(),
                &self.new_comment_media.clone(),
            );
        }
    }
    pub fn switch_blog(&mut self, uid: &str, id: &str, version: i64) {
        let target = serde_json::json!([self.draft_server, uid, id, version]).to_string();
        if self.blog_target.as_ref() != Some(&target) {
            self.reply_to_author = None;
            self.reply_to_comment_id = None;
            self.blog_target = Some(target.clone());
        }
        let key = serde_json::json!(["blog", target, self.reply_to_comment_id]).to_string();
        if self.blog_key != key {
            self.save_comments();
            (self.new_comment_draft, self.new_comment_media) = self.read_comment(&key);
            self.blog_key = key;
        }
    }

    /// Isolate pool comment text & media drafts per `(user_id, pool_id)` so switching libraries
    /// or accounts never leaks one library's draft/attachments into another (fixes D30!).
    pub fn switch_pool_comment_draft(&mut self, user_id: &str, pool_id: &str) {
        let next_key = self.pool_key(user_id, pool_id);
        if self.active_pool_comment_draft_key.as_ref() == Some(&next_key) {
            return;
        }
        if let Some(prev_key) = self.active_pool_comment_draft_key.take() {
            let prev_text = std::mem::take(&mut self.pool_comment_draft);
            let prev_media = std::mem::take(&mut self.pool_comment_media);
            if !prev_text.is_empty() || !prev_media.is_empty() {
                self.pool_comment_drafts_by_key
                    .insert(prev_key, (prev_text, prev_media));
            } else {
                self.pool_comment_drafts_by_key.remove(&prev_key);
            }
        }
        if let Some((saved_text, saved_media)) = self.pool_comment_drafts_by_key.remove(&next_key) {
            self.pool_comment_draft = saved_text;
            self.pool_comment_media = saved_media;
        } else {
            (self.pool_comment_draft, self.pool_comment_media) =
                self.read_comment(&serde_json::json!(next_key).to_string());
        }
        self.active_pool_comment_draft_key = Some(next_key);
    }

    pub fn load_pool_comments(&mut self, pool_id: &str, user_id: &str) {
        self.switch_pool_comment_draft(user_id, pool_id);
        self.pool_comments = self.read_pool_comments(pool_id, user_id);
    }

    /// When the comments window is already open, append `pool_id` to its left icon rail
    /// and switch the active tab without spawning any new window.
    pub fn sync_open_comments_for_pool(&mut self, pool_id: &str, user_id: &str) {
        if !self.pools_comments_collapsed {
            if !self.open_comment_pool_ids.iter().any(|id| id == pool_id) {
                self.open_comment_pool_ids.push(pool_id.to_owned());
            }
            if self.active_comment_pool_id.as_deref() != Some(pool_id) {
                self.active_comment_pool_id = Some(pool_id.to_owned());
                self.load_pool_comments(pool_id, user_id);
            }
        }
    }

    pub fn read_pool_comments(&self, pool_id: &str, user_id: &str) -> Vec<PoolComment> {
        let Some(db) = &self.db else { return Vec::new() };
        if let Ok(mut stmt) = db.prepare(
            "SELECT c.id, c.pool_id, c.author_id, c.author_name, c.author_university, c.author_edu_verified,
                    COALESCE(c.author_role, ''), c.content, COALESCE(c.media_json, '[]'),
                    (SELECT COUNT(*) FROM comment_likes l WHERE l.comment_id = c.id),
                    (SELECT EXISTS(SELECT 1 FROM comment_likes l WHERE l.comment_id = c.id AND l.user_id = ?2)),
                    c.created_at
             FROM pool_comments c WHERE c.pool_id = ?1 ORDER BY c.created_at ASC",
        ) {
            return stmt
                .query_map(params![pool_id, user_id], |r| {
                    let media_raw: String = r.get(8)?;
                    Ok(PoolComment {
                        id: r.get(0)?,
                        pool_id: r.get(1)?,
                        author_id: r.get(2)?,
                        author_name: r.get(3)?,
                        author_university: r.get(4)?,
                        author_edu_verified: r.get::<_, i64>(5)? != 0,
                        author_role: r.get(6)?,
                        content: r.get(7)?,
                        media_paths: serde_json::from_str(&media_raw).unwrap_or_default(),
                        likes_count: r.get::<_, i64>(9)?.max(0) as usize,
                        liked_by_me: r.get::<_, i64>(10)? != 0,
                        created_at: r.get(11)?,
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }
        Vec::new()
    }

    pub fn load_post_comments(&mut self, post_id: &str, user_id: &str) {
        self.comments = self.read_post_comments(post_id, user_id);
    }

    pub fn read_post_comments(&self, post_id: &str, user_id: &str) -> Vec<BlogComment> {
        let Some(db) = &self.db else { return Vec::new() };
        if let Ok(mut stmt) = db.prepare(
            "SELECT c.id, c.post_id, c.parent_comment_id, c.author_id, c.author_name, c.author_university,
                    c.author_edu_verified, c.author_endorsed, COALESCE(c.author_role, ''),
                    c.content, COALESCE(c.media_json, '[]'),
                    (SELECT COUNT(*) FROM comment_likes l WHERE l.comment_id = c.id),
                    (SELECT EXISTS(SELECT 1 FROM comment_likes l WHERE l.comment_id = c.id AND l.user_id = ?2)),
                    c.created_at
             FROM blog_comments c WHERE c.post_id = ?1 ORDER BY c.created_at ASC",
        ) {
            return stmt
                .query_map(params![post_id, user_id], |r| {
                    let media_raw: String = r.get(10)?;
                    Ok(BlogComment {
                        id: r.get(0)?,
                        post_id: r.get(1)?,
                        parent_comment_id: r.get(2)?,
                        author_id: r.get(3)?,
                        author_name: r.get(4)?,
                        author_university: r.get(5)?,
                        author_edu_verified: r.get::<_, i64>(6)? != 0,
                        author_endorsed: r.get::<_, i64>(7)? != 0,
                        author_role: r.get(8)?,
                        content: r.get(9)?,
                        media_paths: serde_json::from_str(&media_raw).unwrap_or_default(),
                        likes_count: r.get::<_, i64>(11)?.max(0) as usize,
                        liked_by_me: r.get::<_, i64>(12)? != 0,
                        created_at: r.get(13)?,
                    })
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
        }
        Vec::new()
    }

    pub fn record_history(&mut self, kind: &str, target_id: &str, title: &str, user_id: &str) {
        if let Some(db) = &self.db {
            let _ = db.execute(
                "INSERT INTO view_history(kind, target_id, title, visited_at)
                 VALUES(?1, ?2, ?3, ?4)
                 ON CONFLICT(kind, target_id) DO UPDATE SET title=excluded.title, visited_at=excluded.visited_at",
                params![kind, target_id, title, now()],
            );
        }
        self.reload_local(user_id);
    }

    pub fn can_access_pool(&self, pool: &PublicPool) -> bool {
        if pool.visibility != "campus_verified" {
            return true;
        }
        self.is_dev_admin
            || (self.profile.edu_verified && self.profile.edu_university == pool.university)
            || (self.profile.endorsed && self.profile.endorsed_university == pool.university)
    }

    /// 游客一律禁写；关联了高校的文库仅该高校已认证成员（或开发者管理员）可执行写操作。
    pub fn can_contribute_to_pool(&self, pool: &PublicPool) -> bool {
        if self.is_guest_readonly() {
            return false;
        }
        let uni = pool.university.trim();
        if uni.is_empty() {
            true
        } else {
            self.can_vote_university_theme(uni)
        }
    }

    pub fn pool_contribute_denied_reason(&self, pool: &PublicPool) -> String {
        if self.is_guest_readonly() {
            "游客仅可浏览，请先申请认证".to_owned()
        } else {
            let uni = pool.university.trim();
            if uni.is_empty() {
                "当前账号无权操作该文库".to_owned()
            } else {
                format!("仅「{uni}」已认证成员可操作该高校文库")
            }
        }
    }

    fn require_pool_contribute(&mut self, pool_id: &str) -> bool {
        if self.is_guest_readonly() {
            self.set_feedback(false, "游客仅可浏览，请先申请认证");
            return false;
        }
        if let Some(pool) = self.pools.iter().find(|p| p.id == pool_id).cloned() {
            if !self.can_contribute_to_pool(&pool) {
                let msg = self.pool_contribute_denied_reason(&pool);
                self.set_feedback(false, msg);
                return false;
            }
        }
        true
    }

    pub fn send_edu_code(&mut self) {
        let email = self.edu_email_draft.trim().to_ascii_lowercase();
        let Some(university) = match_edu_cn_university(&email) else {
            self.set_feedback(false, "请输入有效的 .edu.cn（或 ucas.ac.cn）教育邮箱");
            return;
        };
        let raw = Uuid::new_v4();
        let b = raw.as_bytes();
        let code = format!(
            "{:06}",
            u32::from_be_bytes([b[0], b[1], b[2], b[3]]) % 1_000_000
        );
        let expires = chrono::Utc::now().timestamp() + 600;
        self.edu_pending_code = Some((email.clone(), code.clone(), expires));
        if !self.smtp_host.trim().is_empty() && !self.smtp_user.trim().is_empty() {
            match send_smtp_mail_basic(
                &self.smtp_host,
                self.smtp_port.parse::<u16>().unwrap_or(587),
                &self.smtp_user,
                &self.smtp_pass,
                &email,
                &university,
                &code,
            ) {
                Ok(()) => {
                    self.edu_sent_hint = format!("已发送验证码至 {email}（{university}）");
                    self.set_feedback(true, format!("验证码已发送至 {email}"));
                }
                Err(err) => {
                    self.edu_sent_hint = format!("SMTP 发送失败：{err}");
                    self.set_feedback(false, format!("邮件发送失败：{err}"));
                }
            }
        } else {
            self.edu_sent_hint = format!("{university} · 未配置 SMTP（测试验证码：{code}）");
            self.set_feedback(true, format!("已生成测试验证码：{code}（配置 SMTP 后将直发邮箱）"));
        }
    }

    pub fn is_verified_locked(&self) -> bool {
        (self.profile.edu_verified || self.profile.endorsed) && !self.verification_change_unlocked
    }

    pub fn clear_verification(&mut self, user_id: &str) {
        if let Some(db) = &self.db {
            let _ = db.execute(
                "UPDATE user_verification
                 SET edu_email = '', edu_university = '', edu_verified = 0,
                     endorsed = 0, endorsed_university = '', endorsed_lab = '', endorsed_by = '',
                     updated_at = ?2
                 WHERE user_id = ?1",
                params![user_id, now()],
            );
        }
        self.verification_change_unlocked = false;
        self.confirm_unbind_verification = false;
        self.edu_pending_code = None;
        self.edu_email_draft.clear();
        self.edu_code_draft.clear();
        self.edu_sent_hint.clear();
        self.reload_local(user_id);
        self.set_feedback(true, "已解除高校认证绑定，可重新认证");
    }

    pub fn verify_edu_code(&mut self, user_id: &str) {
        if self.is_verified_locked() {
            self.set_feedback(false, "当前已认证高校处于锁定保护状态，请先点击「更换认证」解锁");
            return;
        }
        let email = self.edu_email_draft.trim().to_ascii_lowercase();
        let input = self.edu_code_draft.trim();
        let Some((pending_email, pending_code, expires)) = self.edu_pending_code.clone() else {
            self.set_feedback(false, "请先发送验证码");
            return;
        };
        if chrono::Utc::now().timestamp() > expires {
            self.set_feedback(false, "验证码已过期");
            return;
        }
        if pending_email != email || pending_code != input {
            self.set_feedback(false, "验证码不正确");
            return;
        }
        let Some(university) = match_edu_cn_university(&email) else {
            self.set_feedback(false, "邮箱域名无效");
            return;
        };
        if let Some(db) = &self.db {
            let _ = db.execute(
                "INSERT INTO user_verification(user_id, edu_email, edu_university, edu_verified, updated_at)
                 VALUES(?1, ?2, ?3, 1, ?4)
                 ON CONFLICT(user_id) DO UPDATE SET
                   edu_email = excluded.edu_email,
                   edu_university = excluded.edu_university,
                   edu_verified = 1,
                   updated_at = excluded.updated_at",
                params![user_id, email, university, now()],
            );
        }
        self.edu_pending_code = None;
        self.edu_code_draft.clear();
        self.edu_sent_hint.clear();
        self.verification_change_unlocked = false;
        self.push_notification(
            user_id,
            "系统",
            "system",
            "高校教育邮箱认证通过",
            &format!("已成功认证「{university}」教育邮箱。"),
            None,
            None,
        );
        self.reload_local(user_id);
        self.set_feedback(true, format!("已认证：{university}"));
    }

    /// 游客模式判定：未认证且非开发者管理员时仅可只读浏览（不能评论/留言/发帖）
    pub fn is_guest_readonly(&self) -> bool {
        !self.is_dev_admin && !self.profile.edu_verified && !self.profile.endorsed
    }

    fn apply_remote_profile(
        local: &mut VerificationProfile,
        remote: Option<&VerificationProfile>,
        preserve_dev_local: bool,
    ) {
        let empty = VerificationProfile::default();
        let remote = remote.unwrap_or(&empty);
        if preserve_dev_local
            && !remote.edu_verified
            && !remote.endorsed
            && (local.edu_verified || local.endorsed)
        {
            return;
        }
        // Locally established school verification wins over an unverified remote profile.
        // (Used for self-hosted/local-first certification without forcing a second OTP flow.)
        if local.edu_verified
            && !local.edu_university.trim().is_empty()
            && !remote.edu_verified
        {
            local.endorsed = remote.endorsed;
            local.endorsed_university = remote.endorsed_university.clone();
            local.endorsed_by = remote.endorsed_by.clone();
            local.endorsed_lab = remote.endorsed_lab.clone();
            return;
        }
        local.edu_verified = remote.edu_verified;
        local.edu_email = remote.edu_email.clone();
        local.edu_university = remote.edu_university.clone();
        local.endorsed = remote.endorsed;
        local.endorsed_university = remote.endorsed_university.clone();
        local.endorsed_by = remote.endorsed_by.clone();
        local.endorsed_lab = remote.endorsed_lab.clone();
    }

    pub fn sync_verification(&mut self,ctx:&egui::Context,addr:&str,token:&str,uid:&str){
        let session=&self.verification_session;
        if session.0!=addr || session.1!=token || session.2!=uid {
            self.verification_session=(addr.into(),token.into(),uid.into());
            self.reset_for_account_switch(uid);
        }
        if token.is_empty(){return;}
        if let Some(rx)=&self.verification_rx{
            match rx.try_recv(){
                Ok(Ok((snap,msg))) if snap.profile.user_id==uid=>{
                    self.is_dev_admin=snap.admin;
                    self.remote_profile=Some(snap.profile);
                    Self::apply_remote_profile(
                        &mut self.profile,
                        self.remote_profile.as_ref(),
                        self.is_dev_admin,
                    );
                    self.endorse_codes=snap.codes;
                    self.verification_requests=snap.requests;
                    if !msg.is_empty(){self.set_feedback(true,msg);}
                }
                Ok(Err(e))=>self.set_feedback(false,e),
                Err(mpsc::TryRecvError::Empty)=>{ctx.request_repaint_after(Duration::from_millis(100));return;}
                _=>self.set_feedback(false,"认证会话已失效，请重新登录")
            }
            self.verification_rx=None;
        }
        if self.open && self.verification_poll.is_none_or(|last|last.elapsed()>=Duration::from_secs(60)){
            self.request_verification("status");
        }
    }

    /// 仅在打开公开文库窗口时上报在线心跳，关闭窗口立即下线；本地文库登录不算在线。
    pub fn poll_community_presence(&mut self) {
        let is_open = self.open;
        let stealth = self.pref_stealth_mode;
        let (addr, token, _) = self.verification_session.clone();
        let state_changed =
            is_open != self.presence_was_open || (is_open && stealth != self.presence_last_stealth);
        let heartbeat_due = is_open
            && self
                .presence_last_sent
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(20));
        if !state_changed && !heartbeat_due {
            return;
        }
        self.presence_was_open = is_open;
        self.presence_last_stealth = stealth;
        self.presence_last_sent = Some(Instant::now());
        if state_changed {
            self.uni_stats_fetched.clear();
        }
        if addr.trim().is_empty() || token.trim().is_empty() {
            return;
        }
        std::thread::spawn(move || {
            let _ = crate::collab::client::verification_call(
                &addr,
                &token,
                "/api/community/presence",
                &serde_json::json!({ "online": is_open, "stealth": stealth }),
            );
        });
    }

    fn drain_uni_stats_rx(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.uni_stats_rx {
            match rx.try_recv() {
                Ok(snap) => {
                    self.university_member_stats
                        .insert(snap.university.clone(), (snap.online, snap.total));
                    self.university_members
                        .insert(snap.university.clone(), snap);
                    self.uni_stats_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(120));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.uni_stats_rx = None;
                }
            }
        }
    }

    fn trigger_uni_stats_fetch(&mut self, u: &str) {
        let addr = self.verification_session.0.clone();
        let token = self.verification_session.1.clone();
        let stale = self
            .uni_stats_fetched
            .get(u)
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(20));
        if stale && self.uni_stats_rx.is_none() && !addr.trim().is_empty() {
            self.uni_stats_fetched.insert(u.to_owned(), Instant::now());
            let uni_owned = u.to_owned();
            let (tx, rx) = mpsc::channel();
            self.uni_stats_rx = Some(rx);
            std::thread::spawn(move || {
                if let Ok(v) = crate::collab::client::verification_call(
                    &addr,
                    &token,
                    "/api/community/university-stats",
                    &serde_json::json!({ "university": uni_owned }),
                ) {
                    let online = v["online"].as_u64().unwrap_or(0) as usize;
                    let total = v["total"].as_u64().unwrap_or(0) as usize;
                    let has_member_list = v.get("members").is_some_and(|m| m.is_array());
                    let members: Vec<PoolMemberInfo> = v
                        .get("members")
                        .and_then(|m| serde_json::from_value(m.clone()).ok())
                        .unwrap_or_default();
                    let _ = tx.send(UniversityMembersSnapshot {
                        university: uni_owned,
                        online,
                        total,
                        members,
                        has_member_list,
                    });
                }
            });
        }
    }

    fn is_self_member_of_university(&self, u: &str) -> bool {
        if (self.profile.edu_verified && self.profile.edu_university.trim() == u)
            || (self.profile.endorsed && self.profile.endorsed_university.trim() == u)
        {
            return true;
        }
        let uid = self.profile.user_id.as_str();
        if uid.is_empty() {
            return false;
        }
        self.db
            .as_ref()
            .and_then(|db| {
                db.query_row(
                    "SELECT EXISTS(
                        SELECT 1 FROM user_verification
                        WHERE user_id = ?1
                          AND ((edu_verified != 0 AND edu_university = ?2)
                            OR (endorsed != 0 AND endorsed_university = ?2))
                    )",
                    params![uid, u],
                    |r| r.get::<_, i64>(0),
                )
                .ok()
            })
            .unwrap_or(0)
            != 0
    }

    /// 查询或异步刷新某高校的「在线 / 已认证总人数」（本地文库登录不算在线，仅打开公开文库才在线）。
    pub fn poll_university_member_stats(&mut self, ctx: &egui::Context, uni: &str) -> (usize, usize) {
        let u = uni.trim();
        if u.is_empty() {
            return (0, 0);
        }
        self.drain_uni_stats_rx(ctx);
        self.trigger_uni_stats_fetch(u);
        let self_member = self.is_self_member_of_university(u);
        let self_online = usize::from(self.open && self_member);
        if let Some(snap) = self.university_members.get(u) {
            if snap.has_member_list {
                let self_is_online = self.open && self_member;
                let self_id = self.profile.user_id.as_str();
                let listed = snap
                    .members
                    .iter()
                    .find(|m| !self_id.is_empty() && m.user_id == self_id);
                let mut total = snap.total.max(snap.members.len());
                let mut online = snap
                    .online
                    .max(snap.members.iter().filter(|m| m.online).count());
                if self_member {
                    match listed {
                        Some(member) => {
                            if member.online != self_is_online {
                                if self_is_online {
                                    online = online.saturating_add(1);
                                } else {
                                    online = online.saturating_sub(1);
                                }
                            }
                        }
                        None => {
                            if !self.pref_stealth_mode {
                                total = total.saturating_add(1);
                                if self_is_online {
                                    online = online.saturating_add(1);
                                }
                            } else if snap.total == 0 {
                                total = 1;
                                if self_is_online {
                                    online = online.max(1);
                                }
                            }
                        }
                    }
                }
                online = online.min(total);
                return (online, total);
            }
            // Compatibility with older servers that lack presence/members endpoint
            let total = snap.total.max(usize::from(self_member));
            let online = if self_online > 0 {
                snap.online.max(1).min(total)
            } else {
                snap.online.min(total)
            };
            return (online, total);
        }
        let local_total = self
            .db
            .as_ref()
            .and_then(|db| {
                db.query_row(
                    "SELECT COUNT(DISTINCT user_id) FROM user_verification
                     WHERE (edu_verified != 0 AND edu_university = ?1)
                        OR (endorsed != 0 AND endorsed_university = ?1)",
                    [u],
                    |r| r.get::<_, i64>(0),
                )
                .ok()
            })
            .unwrap_or(0)
            .max(0) as usize;
        (self_online, local_total.max(usize::from(self_member)))
    }

    /// 获取某个文库（高校文库或普通文库）的「在线 / 总人数」与可见成员列表。
    /// 隐身用户不会出现在 `members` 中，但仍计入 `online` 与 `total`。
    pub fn poll_pool_members(
        &mut self,
        ctx: &egui::Context,
        pool: &PublicPool,
        my_user_id: &str,
        my_user_name: &str,
        my_user_color: &str,
    ) -> UniversityMembersSnapshot {
        let uni = pool.university.trim();
        if !uni.is_empty() {
            self.drain_uni_stats_rx(ctx);
            self.trigger_uni_stats_fetch(uni);
            if let Some(snap) = self.university_members.get(uni).cloned() {
                if snap.has_member_list {
                    let mut out = snap;
                    for m in &mut out.members {
                        if m.user_id == pool.owner_id {
                            m.is_owner = true;
                        }
                    }
                    let self_member = self.is_self_member_of_university(uni)
                        || self.is_pool_member(&pool.id, my_user_id);
                    let self_listed = out.members.iter().any(|m| m.user_id == my_user_id);
                    if self_member && !self_listed {
                        if !self.pref_stealth_mode {
                            out.members.push(PoolMemberInfo {
                                user_id: my_user_id.to_owned(),
                                display_name: my_user_name.to_owned(),
                                user_color: my_user_color.to_owned(),
                                academic_role: self.profile.academic_role.clone(),
                                is_owner: pool.owner_id == my_user_id,
                                is_admin: self.is_dev_admin,
                                online: self.open,
                            });
                            out.total = out.total.saturating_add(1);
                            if self.open {
                                out.online = out.online.saturating_add(1);
                            }
                        } else if out.total == 0 {
                            out.total = 1;
                            if self.open {
                                out.online = out.online.max(1);
                            }
                        }
                    } else if self_member {
                        let was_online = out
                            .members
                            .iter()
                            .find(|m| m.user_id == my_user_id)
                            .is_some_and(|m| m.online);
                        if let Some(member) =
                            out.members.iter_mut().find(|m| m.user_id == my_user_id)
                        {
                            member.online = self.open;
                        }
                        if self.open != was_online {
                            if self.open {
                                out.online = out.online.saturating_add(1);
                            } else {
                                out.online = out.online.saturating_sub(1);
                            }
                        }
                    }
                    if let Some(db) = &self.db {
                        if let Ok(mut stmt) = db.prepare(
                            "SELECT user_id, user_name FROM pool_members WHERE pool_id = ?1",
                        ) {
                            if let Ok(rows) = stmt.query_map([&pool.id], |r| {
                                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                            }) {
                                for (member_id, member_name) in rows.flatten() {
                                    if member_id.trim().is_empty()
                                        || out.members.iter().any(|m| m.user_id == member_id)
                                    {
                                        continue;
                                    }
                                    let online = self.open && member_id == my_user_id;
                                    out.members.push(PoolMemberInfo {
                                        user_id: member_id.clone(),
                                        display_name: member_name,
                                        user_color: if member_id == my_user_id {
                                            my_user_color.to_owned()
                                        } else {
                                            String::new()
                                        },
                                        academic_role: if member_id == my_user_id {
                                            self.profile.academic_role.clone()
                                        } else {
                                            String::new()
                                        },
                                        is_owner: member_id == pool.owner_id,
                                        is_admin: member_id == my_user_id && self.is_dev_admin,
                                        online,
                                    });
                                    out.total = out.total.saturating_add(1);
                                    if online {
                                        out.online = out.online.saturating_add(1);
                                    }
                                }
                            }
                        }
                    }
                    out.total = out.total.max(out.members.len());
                    out.online = out.online.min(out.total);
                    out.members.sort_by(|a, b| {
                        b.online
                            .cmp(&a.online)
                            .then_with(|| b.is_owner.cmp(&a.is_owner))
                            .then_with(|| b.is_admin.cmp(&a.is_admin))
                            .then_with(|| {
                                a.display_name
                                    .to_lowercase()
                                    .cmp(&b.display_name.to_lowercase())
                            })
                    });
                    return out;
                }
            }
            // Fallback for offline mode or older server without `members` array
            let mut by_id: HashMap<String, PoolMemberInfo> = HashMap::new();
            let self_member = self.is_self_member_of_university(uni)
                || self.is_pool_member(&pool.id, my_user_id);
            if self_member {
                by_id.insert(
                    my_user_id.to_owned(),
                    PoolMemberInfo {
                        user_id: my_user_id.to_owned(),
                        display_name: my_user_name.to_owned(),
                        user_color: my_user_color.to_owned(),
                        academic_role: self.profile.academic_role.clone(),
                        is_owner: pool.owner_id == my_user_id,
                        is_admin: self.is_dev_admin,
                        online: self.open,
                    },
                );
            }
            if let Some(db) = &self.db {
                if let Ok(mut stmt) = db.prepare(
                    "SELECT user_id, user_name FROM pool_members WHERE pool_id = ?1",
                ) {
                    if let Ok(rows) = stmt.query_map([&pool.id], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                    }) {
                        for (uid, name) in rows.flatten() {
                            if uid.trim().is_empty() {
                                continue;
                            }
                            by_id.entry(uid.clone()).or_insert(PoolMemberInfo {
                                user_id: uid.clone(),
                                display_name: name,
                                user_color: if uid == my_user_id {
                                    my_user_color.to_owned()
                                } else {
                                    String::new()
                                },
                                academic_role: if uid == my_user_id {
                                    self.profile.academic_role.clone()
                                } else {
                                    String::new()
                                },
                                is_owner: uid == pool.owner_id,
                                is_admin: uid == my_user_id && self.is_dev_admin,
                                online: self.open && uid == my_user_id,
                            });
                        }
                    }
                }
                if let Ok(mut stmt) = db.prepare(
                    "SELECT user_id, COALESCE(academic_role, '') FROM user_verification
                     WHERE (edu_verified != 0 AND edu_university = ?1)
                        OR (endorsed != 0 AND endorsed_university = ?1)",
                ) {
                    if let Ok(rows) = stmt.query_map([uni], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                    }) {
                        for (uid, role) in rows.flatten() {
                            if uid == my_user_id {
                                continue;
                            }
                            let name = self
                                .pool_papers
                                .iter()
                                .find(|p| p.contributor_id == uid)
                                .map(|p| p.contributor_name.clone())
                                .or_else(|| {
                                    self.pool_comments
                                        .iter()
                                        .find(|c| c.author_id == uid)
                                        .map(|c| c.author_name.clone())
                                })
                                .unwrap_or_else(|| {
                                    if uid == pool.owner_id {
                                        pool.owner_name.clone()
                                    } else {
                                        format!("成员 {}", &uid[..uid.len().min(6)])
                                    }
                                });
                            by_id.entry(uid.clone()).or_insert(PoolMemberInfo {
                                user_id: uid.clone(),
                                display_name: name,
                                user_color: String::new(),
                                academic_role: role,
                                is_owner: uid == pool.owner_id,
                                is_admin: false,
                                online: false,
                            });
                        }
                    }
                }
            }
            let (remote_online, remote_total) = self
                .university_members
                .get(uni)
                .map(|s| (s.online, s.total))
                .unwrap_or((0, 0));
            let total = by_id.len().max(remote_total);
            let local_online = usize::from(self.open && self_member);
            let online = local_online.max(remote_online).min(total);
            let mut members: Vec<PoolMemberInfo> = by_id
                .into_values()
                .filter(|m| !(self.pref_stealth_mode && m.user_id == my_user_id))
                .collect();
            members.sort_by(|a, b| {
                b.online
                    .cmp(&a.online)
                    .then_with(|| b.is_owner.cmp(&a.is_owner))
                    .then_with(|| b.is_admin.cmp(&a.is_admin))
                    .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
            });
            return UniversityMembersSnapshot {
                university: uni.to_owned(),
                online,
                total,
                members,
                has_member_list: true,
            };
        }

        // Ordinary (non-university) library pool: owner + contributors + commenters
        let mut by_id: HashMap<String, PoolMemberInfo> = HashMap::new();
        if !pool.owner_id.trim().is_empty() {
            by_id.insert(
                pool.owner_id.clone(),
                PoolMemberInfo {
                    user_id: pool.owner_id.clone(),
                    display_name: pool.owner_name.clone(),
                    user_color: if pool.owner_id == my_user_id {
                        my_user_color.to_owned()
                    } else {
                        String::new()
                    },
                    academic_role: if pool.owner_id == my_user_id {
                        self.profile.academic_role.clone()
                    } else {
                        String::new()
                    },
                    is_owner: true,
                    is_admin: pool.owner_id == my_user_id && self.is_dev_admin,
                    online: self.open && pool.owner_id == my_user_id,
                },
            );
        }
        if let Some(db) = &self.db {
            if let Ok(mut stmt) = db.prepare(
                "SELECT user_id, user_name FROM pool_members WHERE pool_id = ?1",
            ) {
                if let Ok(rows) = stmt.query_map([&pool.id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                }) {
                    for (uid, name) in rows.flatten() {
                        if uid.trim().is_empty() {
                            continue;
                        }
                        by_id.entry(uid.clone()).or_insert(PoolMemberInfo {
                            user_id: uid.clone(),
                            display_name: name,
                            user_color: if uid == my_user_id {
                                my_user_color.to_owned()
                            } else {
                                String::new()
                            },
                            academic_role: if uid == my_user_id {
                                self.profile.academic_role.clone()
                            } else {
                                String::new()
                            },
                            is_owner: uid == pool.owner_id,
                            is_admin: uid == my_user_id && self.is_dev_admin,
                            online: self.open && uid == my_user_id,
                        });
                    }
                }
            }
            if let Ok(mut stmt) = db.prepare(
                "SELECT DISTINCT contributor_id, contributor_name, COALESCE(contributor_role, '')
                 FROM public_pool_papers WHERE pool_id = ?1",
            ) {
                if let Ok(rows) = stmt.query_map([&pool.id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                }) {
                    for (uid, name, role) in rows.flatten() {
                        if uid.trim().is_empty() {
                            continue;
                        }
                        by_id.entry(uid.clone()).or_insert(PoolMemberInfo {
                            user_id: uid.clone(),
                            display_name: name,
                            user_color: if uid == my_user_id {
                                my_user_color.to_owned()
                            } else {
                                String::new()
                            },
                            academic_role: role,
                            is_owner: uid == pool.owner_id,
                            is_admin: uid == my_user_id && self.is_dev_admin,
                            online: self.open && uid == my_user_id,
                        });
                    }
                }
            }
            if let Ok(mut stmt) = db.prepare(
                "SELECT DISTINCT author_id, author_name, COALESCE(author_role, '')
                 FROM pool_comments WHERE pool_id = ?1",
            ) {
                if let Ok(rows) = stmt.query_map([&pool.id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                }) {
                    for (uid, name, role) in rows.flatten() {
                        if uid.trim().is_empty() {
                            continue;
                        }
                        by_id.entry(uid.clone()).or_insert(PoolMemberInfo {
                            user_id: uid.clone(),
                            display_name: name,
                            user_color: if uid == my_user_id {
                                my_user_color.to_owned()
                            } else {
                                String::new()
                            },
                            academic_role: role,
                            is_owner: uid == pool.owner_id,
                            is_admin: uid == my_user_id && self.is_dev_admin,
                            online: self.open && uid == my_user_id,
                        });
                    }
                }
            }
        }
        let total = by_id.len();
        let online = by_id.values().filter(|m| m.online).count();
        let mut members: Vec<PoolMemberInfo> = by_id
            .into_values()
            .filter(|m| !(self.pref_stealth_mode && m.user_id == my_user_id))
            .collect();
        members.sort_by(|a, b| {
            b.online
                .cmp(&a.online)
                .then_with(|| b.is_owner.cmp(&a.is_owner))
                .then_with(|| b.is_admin.cmp(&a.is_admin))
                .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
        });
        UniversityMembersSnapshot {
            university: String::new(),
            online,
            total,
            members,
            has_member_list: true,
        }
    }

    pub fn pool_member_counts(
        &mut self,
        ctx: &egui::Context,
        pool: &PublicPool,
        my_user_id: &str,
        my_user_name: &str,
        my_user_color: &str,
    ) -> (usize, usize) {
        let snap = self.poll_pool_members(ctx, pool, my_user_id, my_user_name, my_user_color);
        (snap.online, snap.total)
    }

    pub fn request_verification(&mut self,action:&str){
        use serde_json::json;
        let (addr,token,_)=self.verification_session.clone();
        if token.is_empty(){self.set_feedback(false,"请先登录云端账号");return;}
        if self.verification_rx.is_some(){self.set_feedback(false,"正在同步认证，请稍后重试");return;}
        let endpoint="/api/community/verification";
        let (path,body,msg)=match action {
            "create"=>{
                let dev_mode = self.dev_admin_active();
                let uni = if dev_mode {
                    self.endorse_target_uni_draft.clone()
                } else if (self.profile.edu_verified && !self.profile.edu_university.trim().is_empty())
                    || (self.profile.endorsed && !self.profile.endorsed_university.trim().is_empty())
                {
                    // General invite code: recipient chooses their university when redeeming.
                    "不限高校（受邀者自选）".to_owned()
                } else {
                    self.set_feedback(false, "请先完成高校认证后再生成邀请码（开发者请先解锁开发者模式）");
                    return;
                };
                let max_uses = if dev_mode { self.endorse_max_uses_draft } else { 1 };
                ("/api/auth/endorse/create",json!({"university":uni,"lab_name":"","max_uses":max_uses,"developer_mode":dev_mode}),"已生成邀请码")
            }
            "redeem"=>("/api/auth/endorse/redeem",json!({"code":self.endorse_redeem_draft,"university":self.redeem_uni_draft}),"已兑换邀请码"),
            "send"=>("/api/auth/edu/send-code",json!({"edu_email":self.edu_email_draft}),""),
            "verify"=>("/api/auth/edu/verify",json!({"edu_email":self.edu_email_draft,"code":self.edu_code_draft}),"认证成功"),
            "apply"=>(endpoint,json!({"action":"apply","university":self.apply_uni_draft,"note":self.apply_note_draft}),"已提交申请"),
            "dev_bind"=>{
                let uni = self.dev_bind_uni_draft.trim().to_owned();
                if uni.is_empty() {
                    self.set_feedback(false, "请先选择或填写目标高校");
                    return;
                }
                let uid_local = self.verification_session.2.clone();
                if let Some(db) = &self.db {
                    let _ = db.execute(
                        "INSERT INTO user_verification(user_id, endorsed, endorsed_university, endorsed_by, self_university, updated_at)
                         VALUES(?1, 1, ?2, '开发者认证', ?2, ?3)
                         ON CONFLICT(user_id) DO UPDATE SET
                           endorsed = 1,
                           endorsed_university = excluded.endorsed_university,
                           endorsed_by = '开发者认证',
                           self_university = CASE WHEN self_university = '' THEN excluded.self_university ELSE self_university END,
                           updated_at = excluded.updated_at",
                        params![uid_local, uni, now()],
                    );
                }
                self.profile.endorsed = true;
                self.profile.endorsed_university = uni.clone();
                self.profile.endorsed_by = "开发者认证".into();
                self.uni_stats_fetched.clear();
                (endpoint, json!({"action": "dev_bind", "university": uni}), "已绑定高校认证")
            }
            "clear"=>(endpoint,json!({"action":"clear"}),"已解除认证"),
            "clear_codes"=>("/api/auth/endorse/clear",json!({}),"已清空邀请码"),
            "status"=>(endpoint,json!({"action":"status"}),""),
            _=>{
                let Some((op,id))=action.split_once(':') else{return};
                (endpoint,json!({"action":op,"id":id,"code":id}),"已处理")
            }
        };
        let (tx,rx)=mpsc::channel();
        self.verification_rx=Some(rx);
        self.verification_poll=Some(Instant::now());
        std::thread::spawn(move||{
            let result=(||{
                let call=|path,body:&serde_json::Value|crate::collab::client::verification_call(&addr,&token,path,body);
                let first=call(path,&body)?;
                let message=first["message"].as_str().unwrap_or(msg).to_string();
                let data=if path==endpoint {first} else {call(endpoint,&json!({"action":"status"}))?};
                Ok((serde_json::from_value(data).map_err(|e|e.to_string())?,message))
            })();
            let _=tx.send(result);
        });
    }

    pub fn create_endorse_code(&mut self, user_id: &str, creator_name: &str) {
        // 开发者权限：管理员可无限签发跨校邀请码（留空表示受邀者兑换时自选高校）
        // 普通已认证用户：同一时间限 1 个有效邀请码（单次使用），受邀者自选高校
        if !self.is_dev_admin
            && ((!self.profile.edu_verified || self.profile.edu_university.is_empty())
                && (!self.profile.endorsed || self.profile.endorsed_university.is_empty()))
        {
            self.set_feedback(false, "需先完成高校认证");
            return;
        }
        if !self.is_dev_admin {
            let active_count: i64 = self
                .db
                .as_ref()
                .and_then(|db| {
                    db.query_row(
                        "SELECT COUNT(*) FROM endorse_codes WHERE creator_user_id = ?1 AND used_count < max_uses",
                        [user_id],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .unwrap_or(0);
            if active_count >= 1 {
                self.set_feedback(false, "您已有未使用的邀请码，请先复制、清空或等待过期后再生成");
                return;
            }
        }
        let max_uses = if self.is_dev_admin {
            self.endorse_max_uses_draft.clamp(1, 100)
        } else {
            1
        };
        let target_uni = if self.is_dev_admin {
            let u = self.endorse_target_uni_draft.trim();
            if u.is_empty() {
                "不限高校（受邀者自选）".to_owned()
            } else {
                u.to_owned()
            }
        } else {
            "不限高校（受邀者自选）".to_owned()
        };
        let raw = Uuid::new_v4().simple().to_string().to_ascii_uppercase();
        let code = format!("FL-{}-{}", &raw[..4], &raw[4..8]);
        if let Some(db) = &self.db {
            let _ = db.execute(
                "INSERT INTO endorse_codes(code, creator_user_id, creator_name, university, lab_name, max_uses, used_count, created_at)
                 VALUES(?1, ?2, ?3, ?4, '', ?5, 0, ?6)",
                params![code, user_id, creator_name, target_uni, max_uses, now()],
            );
        }
        self.reload_local(user_id);
        self.set_feedback(true, format!("已生成校友邀请码：{code}"));
    }

    /// Delete/revoke a generated alumni invite code (Image #2 fix).
    pub fn delete_endorse_code(&mut self, code: &str, user_id: &str) {
        if let Some(db) = &self.db {
            let _ = db.execute("UPDATE endorse_codes SET used_count=max_uses WHERE code=?1 AND creator_user_id=?2", params![code,user_id]);
        }
        self.reload_local(user_id);
        self.set_feedback(true, format!("已删除邀请码 {code}"));
    }

    pub fn redeem_endorse_code(&mut self, user_id: &str) {
        if self.is_verified_locked() {
            self.set_feedback(false, "当前已认证高校处于锁定保护状态，请先点击「更换认证」解锁");
            return;
        }
        let code = self.endorse_redeem_draft.trim().to_ascii_uppercase();
        if code.is_empty() {
            self.set_feedback(false, "请输入校友邀请码");
            return;
        }
        let Some(db) = &self.db else { return };
        let row: Option<(String, String, u32, u32)> = db
            .query_row(
                "SELECT university, creator_name, max_uses, used_count FROM endorse_codes WHERE code = ?1",
                [&code],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .unwrap_or(None);
        let Some((university, creator_name, max_uses, used_count)) = row else {
            self.set_feedback(false, "邀请码不存在或已失效");
            return;
        };
        if used_count >= max_uses {
            self.set_feedback(false, "邀请码次数已用尽");
            return;
        }
        let final_uni = if university == "不限高校（受邀者自选）" || university.trim().is_empty() {
            let picked = self.redeem_uni_draft.trim().to_owned();
            if picked.is_empty() {
                self.set_feedback(false, "该邀请码为跨校通用码，请先填写您的高校名称后再兑换");
                return;
            }
            picked
        } else {
            university
        };
        let _ = db.execute(
            "UPDATE endorse_codes SET used_count = used_count + 1 WHERE code = ?1",
            [&code],
        );
        let _ = db.execute(
            "INSERT INTO user_verification(user_id, endorsed, endorsed_university, endorsed_lab, endorsed_by, updated_at)
             VALUES(?1, 1, ?2, '', ?3, ?4)
             ON CONFLICT(user_id) DO UPDATE SET
               endorsed = 1,
               endorsed_university = excluded.endorsed_university,
               endorsed_by = excluded.endorsed_by,
               updated_at = excluded.updated_at",
            params![user_id, final_uni, creator_name, now()],
        );
        self.endorse_redeem_draft.clear();
        self.redeem_uni_draft.clear();
        self.verification_change_unlocked = false;
        self.reload_local(user_id);
        self.set_feedback(true, format!("已绑定校友高校：{final_uni}"));
    }

    pub fn sync_profile_drafts_from_loaded(&mut self) {
        self.self_uni_draft = self.profile.self_university.clone();
        self.self_dept_draft = self.profile.self_department.clone();
        self.self_campus_draft = self.profile.self_campus.clone();
        self.academic_role_draft = self.profile.academic_role.clone();
        self.lab_name_draft = self.profile.lab_name.clone();
        self.location_draft = self.profile.location.clone();
        self.website_url_draft = self.profile.website_url.clone();
        self.github_url_draft = self.profile.github_url.clone();
        self.scholar_url_draft = self.profile.scholar_url.clone();
        self.orcid_draft = self.profile.orcid.clone();
        self.public_email_draft = self.profile.public_email.clone();
        self.bio_draft = self.profile.bio.clone();
        self.interests_draft = self.profile.research_interests.clone();
        self.profile_readme_draft = self.profile.profile_readme.clone();
    }

    pub fn save_self_affiliation(&mut self, user_id: &str) {
        let uni = if self.profile.edu_verified || self.profile.endorsed {
            self.profile.self_university.clone()
        } else {
            match validate_university_name(&self.self_uni_draft, None) {
                Ok(v) => v,
                Err(msg) => {
                    self.set_feedback(false, msg);
                    return;
                }
            }
        };
        let dept = self.self_dept_draft.trim().to_owned();
        let campus = self.self_campus_draft.trim().to_owned();
        let role = match self.academic_role_draft.trim() {
            "老师" | "学生" | "校友" => self.academic_role_draft.trim().to_owned(),
            _ => String::new(),
        };
        self.academic_role_draft = role.clone();
        let lab = self.lab_name_draft.trim().to_owned();
        let loc = self.location_draft.trim().to_owned();
        let web = self.website_url_draft.trim().to_owned();
        let gh = self.github_url_draft.trim().to_owned();
        let scholar = self.scholar_url_draft.trim().to_owned();
        let orcid = self.orcid_draft.trim().to_owned();
        let pub_email = self.public_email_draft.trim().to_owned();
        let bio = self.bio_draft.trim().to_owned();
        let interests = self.interests_draft.trim().to_owned();
        let readme = self.profile_readme_draft.clone();
        if let Some(db) = &self.db {
            let _ = db.execute(
                "INSERT INTO user_verification(
                    user_id, self_university, self_department, self_campus, academic_role, lab_name,
                    location, website_url, github_url, scholar_url, orcid, public_email,
                    bio, research_interests, profile_readme, updated_at
                 )
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                 ON CONFLICT(user_id) DO UPDATE SET
                   self_university = excluded.self_university,
                   self_department = excluded.self_department,
                   self_campus = excluded.self_campus,
                   academic_role = excluded.academic_role,
                   lab_name = excluded.lab_name,
                   location = excluded.location,
                   website_url = excluded.website_url,
                   github_url = excluded.github_url,
                   scholar_url = excluded.scholar_url,
                   orcid = excluded.orcid,
                   public_email = excluded.public_email,
                   bio = excluded.bio,
                   research_interests = excluded.research_interests,
                   profile_readme = excluded.profile_readme,
                   updated_at = excluded.updated_at",
                params![
                    user_id, uni, dept, campus, role, lab, loc, web, gh, scholar, orcid,
                    pub_email, bio, interests, readme, now()
                ],
            );
            // Cascade updated role icon across user's historical posts, papers, and comments
            let _ = db.execute(
                "UPDATE public_pool_papers SET contributor_role = ?1 WHERE contributor_id = ?2",
                params![role, user_id],
            );
            let _ = db.execute(
                "UPDATE pool_comments SET author_role = ?1 WHERE author_id = ?2",
                params![role, user_id],
            );
            let _ = db.execute(
                "UPDATE blog_posts SET author_role = ?1 WHERE author_id = ?2",
                params![role, user_id],
            );
            let _ = db.execute(
                "UPDATE blog_comments SET author_role = ?1 WHERE author_id = ?2",
                params![role, user_id],
            );
        }
        self.reload_local(user_id);
        self.set_feedback(true, "已保存个人资料与主页");
    }

    pub fn dev_admin_active(&self) -> bool {
        self.is_dev_admin && self.dev_mode_unlocked
    }

    fn hash_dev_pin(pin: &str) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(b"foliolab_dev_pin_v1:");
        h.update(pin.as_bytes());
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn submit_dev_mode_pin(&mut self) -> bool {
        let pin = self.dev_pin_draft.trim().to_owned();
        if self.dev_pin_hash.is_empty() {
            if pin.chars().count() < 4 {
                self.set_feedback(false, "二次密码至少需要 4 位字符");
                return false;
            }
            if pin != self.dev_pin_confirm_draft.trim() {
                self.set_feedback(false, "两次输入的二次密码不一致");
                return false;
            }
            let hash = Self::hash_dev_pin(&pin);
            if let Some(db) = &self.db {
                let _ = db.execute(
                    "INSERT OR REPLACE INTO community_prefs(key, value) VALUES('dev_mode_pin_hash', ?1)",
                    params![hash],
                );
            }
            self.dev_pin_hash = hash;
            self.dev_mode_unlocked = true;
            self.dev_pin_draft.clear();
            self.dev_pin_confirm_draft.clear();
            self.show_dev_mode_prompt = false;
            self.set_feedback(true, "已设置二次密码并进入开发者模式");
            true
        } else if Self::hash_dev_pin(&pin) == self.dev_pin_hash {
            self.dev_mode_unlocked = true;
            self.dev_pin_draft.clear();
            self.show_dev_mode_prompt = false;
            self.set_feedback(true, "已进入开发者模式");
            true
        } else {
            self.set_feedback(false, "二次密码不正确");
            false
        }
    }

    pub fn create_pool(&mut self, user_id: &str, owner_name: &str) {
        if self.is_guest_readonly() {
            self.set_feedback(false,"游客仅可浏览，请先申请认证");
            return ;
        }
        let title = self.new_pool_title.trim().to_owned();
        if title.is_empty() {
            self.set_feedback(false, "请输入文库名称");
            return;
        }
        if self.pools.iter().any(|p| p.title.trim().eq_ignore_ascii_case(&title)) {
            self.set_feedback(false, format!("文库名称「{title}」已存在，请更换名称"));
            return;
        }
        if self.new_pool_campus_only && !self.profile.edu_verified {
            self.set_feedback(false, "校内私密池需先通过 .edu.cn 邮箱认证");
            return;
        }
        let visibility = if self.new_pool_campus_only {
            "campus_verified"
        } else {
            "public"
        };
        let university = if self.new_pool_campus_only || self.new_pool_bind_uni {
            self.pool_affiliation().unwrap_or_default().to_owned()
        } else {
            String::new()
        };
        let discipline = self
            .new_pool_discipline
            .trim()
            .chars()
            .take(12)
            .collect::<String>();
        let clean_tags: String = self
            .new_pool_tags
            .split([',', '，', ';', '；'])
            .map(|t| t.trim().chars().take(12).collect::<String>())
            .filter(|t| !t.is_empty())
            .take(3)
            .collect::<Vec<_>>()
            .join(",");
        let id = Uuid::new_v4().to_string();
        let result = self.db.as_ref().ok_or_else(|| "本地数据库未就绪".to_owned()).and_then(|db| {
            db.execute(
                "INSERT INTO public_pools(id, title, description, university, department, discipline, tags, visibility, owner_id, owner_name, owner_edu_verified, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    id,
                    title,
                    self.new_pool_desc.trim(),
                    university,
                    self.new_pool_dept.trim(),
                    discipline,
                    clean_tags,
                    visibility,
                    user_id,
                    owner_name,
                    if self.profile.edu_verified { 1 } else { 0 },
                    now()
                ],
            ).map_err(|err| err.to_string())
        });
        if let Err(err) = result {
            self.set_feedback(false, format!("创建文库失败：{err}"));
            return;
        }
        self.new_pool_title.clear();
        self.new_pool_desc.clear();
        self.new_pool_discipline.clear();
        self.new_pool_tags.clear();
        self.show_create_pool = false;
        self.selected_pool_id = Some(id);
        self.selected_pool_folder_id = None;
        self.reload_local(user_id);
        self.set_feedback(true, "已创建文库");
    }

    pub fn pool_affiliation(&self) -> Option<&str> {
        let uni = if self.profile.edu_verified {
            self.profile.edu_university.trim()
        } else if self.profile.endorsed {
            self.profile.endorsed_university.trim()
        } else {
            ""
        };
        (!uni.is_empty()).then_some(uni)
    }

    /// Explicit membership in a public library. Owners are implicit members.
    pub fn is_pool_member(&self, pool_id: &str, user_id: &str) -> bool {
        if user_id.trim().is_empty() {
            return false;
        }
        if self
            .pools
            .iter()
            .any(|p| p.id == pool_id && p.owner_id == user_id)
        {
            return true;
        }
        self.db
            .as_ref()
            .and_then(|db| {
                db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pool_members WHERE pool_id = ?1 AND user_id = ?2)",
                    params![pool_id, user_id],
                    |r| r.get::<_, i64>(0),
                )
                .ok()
            })
            .unwrap_or(0)
            != 0
    }

    pub fn toggle_pool_member(
        &mut self,
        pool_id: &str,
        user_id: &str,
        user_name: &str,
    ) -> bool {
        let Some(pool) = self.pools.iter().find(|p| p.id == pool_id).cloned() else {
            self.set_feedback(false, "文库不存在");
            return false;
        };
        if self.is_guest_readonly() {
            self.set_feedback(false, "游客仅可浏览，请先申请认证");
            return false;
        }
        if self.pool_owner_is_current(&pool, user_id, user_name) {
            return true;
        }
        if !self.can_access_pool(&pool) {
            self.set_feedback(false, format!("仅限已通过 {} 高校认证的成员访问", pool.university));
            return false;
        }
        let joined = self.is_pool_member(pool_id, user_id);
        if !joined && !self.pool_join_eligible(&pool) {
            self.set_feedback(false, self.pool_join_block_reason(&pool));
            return false;
        }
        if let Some(db) = &self.db {
            let res = if joined {
                db.execute(
                    "DELETE FROM pool_members WHERE pool_id = ?1 AND user_id = ?2",
                    params![pool_id, user_id],
                )
            } else {
                db.execute(
                    "INSERT OR REPLACE INTO pool_members(pool_id, user_id, user_name, joined_at)
                     VALUES(?1, ?2, ?3, ?4)",
                    params![pool_id, user_id, user_name.trim(), now()],
                )
            };
            if let Err(err) = res {
                self.set_feedback(false, format!("更新文库成员状态失败：{err}"));
                return joined;
            }
        }
        let now_joined = !joined;
        self.set_feedback(
            true,
            if now_joined {
                format!("已加入文库「{}」", pool.title)
            } else {
                format!("已退出文库「{}」（仍可浏览和留言）", pool.title)
            },
        );
        now_joined
    }

    /// Owner check including legacy local data where the old owner_id was orphaned
    /// (not present in user_verification) but the local display name still matches.
    pub fn pool_owner_is_current(
        &self,
        pool: &PublicPool,
        user_id: &str,
        user_name: &str,
    ) -> bool {
        if pool.owner_id == user_id {
            return true;
        }
        if !pool.owner_name.trim().is_empty()
            && pool.owner_name.trim() == user_name.trim()
            && !pool.owner_id.trim().is_empty()
        {
            return self
                .db
                .as_ref()
                .and_then(|db| {
                    db.query_row(
                        "SELECT NOT EXISTS(SELECT 1 FROM user_verification WHERE user_id = ?1)",
                        [&pool.owner_id],
                        |r| r.get::<_, i64>(0),
                    )
                    .ok()
                })
                .unwrap_or(0)
                != 0;
        }
        false
    }

    pub fn pool_join_eligible(&self, pool: &PublicPool) -> bool {
        if self.is_guest_readonly() {
            return false;
        }
        let uni = pool.university.trim();
        if uni.is_empty() || self.is_dev_admin {
            return true;
        }
        (self.profile.edu_verified && self.profile.edu_university.trim() == uni)
            || (self.profile.endorsed && self.profile.endorsed_university.trim() == uni)
    }

    pub fn pool_join_block_reason(&self, pool: &PublicPool) -> String {
        let uni = pool.university.trim();
        if uni.is_empty() {
            "游客仅可浏览，请先完成高校认证".to_owned()
        } else if self.is_guest_readonly() {
            format!("仅限「{uni}」已认证师生/校友加入，请先完成本校认证")
        } else if self.profile.edu_verified || self.profile.endorsed {
            format!("仅限本校师生和本校校友加入（当前认证：{}）", self.profile.display_university())
        } else {
            format!("仅限「{uni}」已认证师生/校友加入")
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_pool_full(
        &mut self,
        pool_id: &str,
        title: &str,
        desc: &str,
        discipline: &str,
        tags: &str,
        university_override: Option<&str>,
        user_id: &str,
    ) {
        if self.is_guest_readonly() {
            self.set_feedback(false,"游客仅可浏览，请先申请认证");
            return ;
        }
        let t = title.trim();
        if t.is_empty() {
            self.set_feedback(false, "文库名称不能为空");
            return;
        }
        if self
            .pools
            .iter()
            .any(|p| p.id != pool_id && p.title.trim().eq_ignore_ascii_case(t))
        {
            self.set_feedback(false, format!("文库名称「{t}」已存在，请更换名称"));
            return;
        }
        let disc: String = discipline.trim().chars().take(12).collect();
        let clean_tags: String = tags
            .split([',', '，', ';', '；'])
            .map(|s| s.trim().chars().take(12).collect::<String>())
            .filter(|s| !s.is_empty())
            .take(3)
            .collect::<Vec<_>>()
            .join(",");
        let affiliation = university_override.map(str::trim);
        if affiliation.is_some_and(|uni| !uni.is_empty() && self.pool_affiliation() != Some(uni)) {
            self.set_feedback(false, "仅可关联当前已认证高校");
            return;
        }
        let result = self.db.as_ref().ok_or_else(|| "本地数据库未就绪".to_owned()).and_then(|db| {
            db.execute(
                "UPDATE public_pools SET title=?1, description=?2, discipline=?3, tags=?4,
                        university=COALESCE(?5, university)
                 WHERE id=?6 AND owner_id=?7
                   AND (visibility <> 'campus_verified' OR ?5 IS NULL OR university = ?5)",
                params![t, desc.trim(), disc, clean_tags, affiliation, pool_id, user_id],
            ).map_err(|err| err.to_string())
        });
        match result {
            Ok(1) => {}
            Ok(_) => {
                self.set_feedback(false, "更新文库失败：无权修改或文库已不存在");
                return;
            }
            Err(err) => {
                self.set_feedback(false, format!("更新文库失败：{err}"));
                return;
            }
        }
        self.editing_pool_id = None;
        self.reload_local(user_id);
        self.set_feedback(true, "已更新文库");
    }

    pub fn delete_pool(&mut self, pool_id: &str, user_id: &str) {
        if self.is_guest_readonly() {
            self.set_feedback(false,"游客仅可浏览，请先申请认证");
            return ;
        }
        let is_owner = self
            .pools
            .iter()
            .find(|p| p.id == pool_id)
            .is_some_and(|p| p.owner_id == user_id);
        if !is_owner && !self.dev_admin_active() {
            self.set_feedback(false, "仅文库创建者可删除该文库");
            return;
        }
        let res: Result<(), String> = (|| {
            let Some(db) = &mut self.db else {
                return Err("本地数据库未打开".into());
            };
            let tx = db
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(|e| format!("删除文库失败：{e}"))?;
            tx.execute(
                "UPDATE blog_posts
                 SET pool_id = NULL, folder_id = NULL, folder_name = '', version = COALESCE(version, 1) + 1
                 WHERE pool_id = ?1",
                [pool_id],
            )
            .map_err(|e| format!("解绑关联博客失败：{e}"))?;
            tx.execute("DELETE FROM pool_folders WHERE pool_id = ?1", [pool_id])
                .map_err(|e| format!("清理子目录失败：{e}"))?;
            tx.execute("DELETE FROM public_pool_papers WHERE pool_id = ?1", [pool_id])
                .map_err(|e| format!("清理文库文献失败：{e}"))?;
            tx.execute("DELETE FROM pool_comments WHERE pool_id = ?1", [pool_id])
                .map_err(|e| format!("清理文库留言失败：{e}"))?;
            tx.execute("DELETE FROM public_pools WHERE id = ?1", [pool_id])
                .map_err(|e| format!("删除文库失败：{e}"))?;
            tx.commit().map_err(|e| format!("提交删除文库失败：{e}"))
        })();
        if let Err(err) = res {
            self.set_feedback(false, err);
            return;
        }
        if self.selected_pool_id.as_deref() == Some(pool_id) {
            self.selected_pool_id = None;
            self.selected_pool_folder_id = None;
            self.selected_pool_paper_id = None;
            self.pool_papers.clear();
            self.pool_folders.clear();
            self.pool_comments.clear();
        }
        if self.new_post_pool_id.as_deref() == Some(pool_id) {
            self.new_post_pool_id = None;
            self.new_post_folder_id = None;
            self.new_post_folder_name.clear();
        }
        self.reload_local(user_id);
        self.set_feedback(true, "已删除文库");
    }

    pub fn create_pool_folder(
        &mut self,
        pool_id: &str,
        parent_id: Option<String>,
        name: &str,
        user_id: &str,
    ) {
        self.create_pool_folder_with_note(pool_id, parent_id, name, "", user_id);
    }

    pub fn create_pool_folder_with_note(
        &mut self,
        pool_id: &str,
        parent_id: Option<String>,
        name: &str,
        note: &str,
        user_id: &str,
    ) {
        if !self.require_pool_contribute(pool_id) {
            return;
        }
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let note = note.trim();
        if let Some(db) = &self.db {
            let _ = db.execute(
                "INSERT INTO pool_folders(id, pool_id, parent_id, name, note, created_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                params![Uuid::new_v4().to_string(), pool_id, parent_id, name, note, now()],
            );
        }
        self.new_pool_folder_open = false;
        self.new_pool_folder_name.clear();
        self.new_pool_folder_note.clear();
        self.reload_local(user_id);
        self.set_feedback(true, format!("已新建子目录「{name}」"));
    }

    pub fn update_pool_folder(
        &mut self,
        folder_id: &str,
        name: &str,
        note: &str,
        user_id: &str,
    ) {
        let Some(pool_id) = self
            .pool_folders
            .iter()
            .chain(&self.all_pool_folders)
            .find(|f| f.id == folder_id)
            .map(|f| f.pool_id.clone())
        else {
            return;
        };
        if !self.require_pool_contribute(&pool_id) {
            return;
        }
        let name = name.trim();
        if name.is_empty() {
            self.set_feedback(false, "子目录名称不能为空");
            return;
        }
        let note = note.trim();
        if let Some(db) = &self.db {
            let _ = db.execute(
                "UPDATE pool_folders SET name = ?1, note = ?2 WHERE id = ?3",
                params![name, note, folder_id],
            );
        }
        self.editing_folder_id = None;
        self.edit_folder_name.clear();
        self.edit_folder_note.clear();
        self.reload_local(user_id);
        self.set_feedback(true, format!("已更新子目录「{name}」"));
    }

    pub fn can_edit_pool_announcement(&self, pool: &PublicPool, user_id: &str) -> bool {
        if self.is_guest_readonly() {
            return false;
        }
        if self.dev_admin_active() || pool.owner_id == user_id {
            return true;
        }
        let uni = pool.university.trim();
        !uni.is_empty() && self.can_vote_university_theme(uni)
    }

    pub fn update_pool_announcement(
        &mut self,
        pool_id: &str,
        announcement: &str,
        user_id: &str,
    ) {
        let Some(pool) = self.pools.iter().find(|p| p.id == pool_id).cloned() else {
            return;
        };
        if !self.can_edit_pool_announcement(&pool, user_id) {
            self.set_feedback(false, "无权编辑该文库公告");
            return;
        }
        let text = announcement.trim().to_owned();
        if let Some(db) = &self.db {
            let _ = db.execute(
                "UPDATE public_pools SET announcement = ?1 WHERE id = ?2",
                params![text, pool_id],
            );
        }
        self.show_pool_announcement_modal = false;
        self.pool_announcement_pool_id = None;
        self.reload_local(user_id);
        self.set_feedback(true, "已更新文库公告");
    }

    /// Atomically delete `folder_id` and any descendant subfolders, migrating their papers AND
    /// linked blog posts cleanly back to root (`folder_id = NULL`) so ZERO dangling references remain (fixes D10!).
    pub fn delete_pool_folder(&mut self, folder_id: &str, user_id: &str) {
        self.delete_pool_folder_with_action(folder_id, user_id, false, None);
    }

    pub fn delete_pool_folder_with_action(
        &mut self,
        folder_id: &str,
        user_id: &str,
        delete_papers: bool,
        move_to_folder: Option<&str>,
    ) {
        if self.is_guest_readonly() {
            self.set_feedback(false, "游客仅可浏览，请先申请认证");
            return;
        }
        if let Some(pool_id) = self
            .pool_folders
            .iter()
            .chain(&self.all_pool_folders)
            .find(|f| f.id == folder_id)
            .map(|f| f.pool_id.clone())
        {
            if !self.require_pool_contribute(&pool_id) {
                return;
            }
        }
        let result: Result<(HashSet<String>, usize, usize, Option<String>), String> = (|| {
            let Some(db) = &mut self.db else {
                return Err("本地数据库未打开".into());
            };
            let tx = db
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(|e| format!("删除子目录失败：无法开启数据库事务（{e}）"))?;
            // Verify source folder still exists inside the same transaction
            let source_pool_id: String = tx
                .query_row(
                    "SELECT pool_id FROM pool_folders WHERE id = ?1",
                    [folder_id],
                    |r| r.get(0),
                )
                .map_err(|_| "要删除的子目录已不存在，请刷新后重试".to_owned())?;
            // Gather target folder + all nested descendants from live DB
            let all_rows: Vec<(String, Option<String>)> = tx
                .prepare("SELECT id, parent_id FROM pool_folders WHERE pool_id = ?1")
                .map_err(|e| format!("读取子目录结构失败：{e}"))?
                .query_map([&source_pool_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
                })
                .map_err(|e| format!("查询子目录结构失败：{e}"))?
                .flatten()
                .collect();
            let mut to_remove = HashSet::new();
            to_remove.insert(folder_id.to_owned());
            loop {
                let before = to_remove.len();
                for (id, parent) in &all_rows {
                    if parent.as_deref().is_some_and(|p| to_remove.contains(p)) {
                        to_remove.insert(id.clone());
                    }
                }
                if to_remove.len() == before {
                    break;
                }
            }
            // D28: Validate migration target inside the SAME transaction (must exist, belong to same pool, not in deleted subtree)
            let mut resolved_target_name: Option<String> = None;
            let safe_target: Option<&str> = if !delete_papers {
                if let Some(target_id) = move_to_folder.filter(|t| !t.trim().is_empty()) {
                    if to_remove.contains(target_id) {
                        return Err("目标迁移目录不能是待删除目录或其子目录，已回滚".into());
                    }
                    let target_row: Option<(String, String)> = tx
                        .query_row(
                            "SELECT pool_id, name FROM pool_folders WHERE id = ?1",
                            [target_id],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .ok();
                    let Some((target_pool, target_name)) = target_row else {
                        return Err("目标迁移目录已失效或不存在，已回滚操作，请重新选择".into());
                    };
                    if target_pool != source_pool_id {
                        return Err("目标迁移目录不属于当前文库，已回滚操作".into());
                    }
                    resolved_target_name = Some(target_name);
                    Some(target_id)
                } else {
                    None
                }
            } else {
                None
            };
            let mut affected_papers = 0usize;
            let mut affected_blogs = 0usize;
            for fid in &to_remove {
                let expected_papers: usize = tx
                    .query_row(
                        "SELECT COUNT(*) FROM public_pool_papers WHERE folder_id = ?1",
                        [fid],
                        |r| r.get::<_, i64>(0),
                    )
                    .map_err(|e| format!("统计目录内文献数失败，已回滚：{e}"))?
                    .max(0) as usize;
                let changed = if delete_papers {
                    tx.execute(
                        "DELETE FROM public_pool_papers WHERE folder_id = ?1",
                        [fid],
                    )
                    .map_err(|e| format!("删除目录内文献失败，已回滚：{e}"))?
                } else {
                    tx.execute(
                        "UPDATE public_pool_papers SET folder_id = ?2 WHERE folder_id = ?1",
                        rusqlite::params![fid, safe_target],
                    )
                    .map_err(|e| format!("迁移目录内文献失败，已回滚：{e}"))?
                };
                if changed != expected_papers {
                    return Err(format!(
                        "目录内文献处理数与预期不符（预期 {expected_papers}，实际 {changed}），已回滚以防数据悬空"
                    ));
                }
                let remaining_in_fid: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM public_pool_papers WHERE folder_id = ?1",
                        [fid],
                        |r| r.get(0),
                    )
                    .unwrap_or(1);
                if remaining_in_fid != 0 {
                    return Err("目录内仍有未迁出的文献，已回滚以防数据悬空".into());
                }
                affected_papers += changed;
                let expected_blogs: usize = tx
                    .query_row(
                        "SELECT COUNT(*) FROM blog_posts WHERE folder_id = ?1",
                        [fid],
                        |r| r.get::<_, i64>(0),
                    )
                    .map_err(|e| format!("统计关联博客数失败，已回滚：{e}"))?
                    .max(0) as usize;
                let changed_blogs = tx
                    .execute(
                        "UPDATE blog_posts
                         SET folder_id = NULL, folder_name = '', version = COALESCE(version, 1) + 1
                         WHERE folder_id = ?1",
                        [fid],
                    )
                    .map_err(|e| format!("迁移关联博客失败，已回滚：{e}"))?;
                if changed_blogs != expected_blogs {
                    return Err(format!(
                        "关联博客解绑数与预期不符（预期 {expected_blogs}，实际 {changed_blogs}），已回滚以防数据悬空"
                    ));
                }
                let remaining_blogs: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM blog_posts WHERE folder_id = ?1",
                        [fid],
                        |r| r.get(0),
                    )
                    .unwrap_or(1);
                if remaining_blogs != 0 {
                    return Err("目录内仍有未解绑的关联博客，已回滚以防数据悬空".into());
                }
                affected_blogs += changed_blogs;
                let deleted_folders = tx
                    .execute("DELETE FROM pool_folders WHERE id = ?1", [fid])
                    .map_err(|e| format!("删除子目录失败，已回滚：{e}"))?;
                if deleted_folders != 1 {
                    return Err("子目录删除未生效，已回滚以防目录结构异常".into());
                }
                let remaining_folder: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM pool_folders WHERE id = ?1",
                        [fid],
                        |r| r.get(0),
                    )
                    .unwrap_or(1);
                if remaining_folder != 0 {
                    return Err("子目录删除后仍有残留记录，已回滚".into());
                }
            }
            tx.commit()
                .map_err(|e| format!("删除子目录提交失败：{e}"))?;
            Ok((to_remove, affected_papers, affected_blogs, resolved_target_name))
        })();
        let (deleted_set, affected_papers, affected_blogs, resolved_target_name) = match result {
            Ok(v) => v,
            Err(err) => {
                self.set_feedback(false, err);
                return;
            }
        };
        if self
            .selected_pool_folder_id
            .as_deref()
            .is_some_and(|s| deleted_set.contains(s))
        {
            self.selected_pool_folder_id = None;
        }
        if self
            .new_post_folder_id
            .as_deref()
            .is_some_and(|s| deleted_set.contains(s))
        {
            self.new_post_folder_id = None;
            self.new_post_folder_name.clear();
        }
        self.reload_local(user_id);
        let msg = if delete_papers {
            if affected_blogs > 0 {
                format!("已删除子目录（永久删除 {affected_papers} 篇文献，{affected_blogs} 篇关联博客已移至根目录）")
            } else {
                format!("已删除子目录（已永久删除 {affected_papers} 篇文献）")
            }
        } else if let Some(target_name) = resolved_target_name {
            if affected_blogs > 0 {
                format!("已删除子目录（{affected_papers} 篇文献已移至「{target_name}」，{affected_blogs} 篇关联博客已移至根目录）")
            } else {
                format!("已删除子目录（{affected_papers} 篇文献已移至「{target_name}」）")
            }
        } else if affected_blogs > 0 {
            format!("已删除子目录（{affected_papers} 篇文献与 {affected_blogs} 篇关联博客已移至根目录）")
        } else {
            format!("已删除子目录（{affected_papers} 篇文献已移至根目录）")
        };
        self.set_feedback(true, msg);
    }

    fn store_community_pdf(&self, src: &Path) -> Result<(String, String), String> {
        let hash = crate::pdf_tools::file_hash(src)?;
        let dir = self.data_dir.join("community_pdfs");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let dst = dir.join(format!("{hash}.pdf"));
        if !dst.try_exists().map_err(|e| e.to_string())? {
            let tmp = dir.join(format!("{}.partial", Uuid::new_v4()));
            let result = (|| {
                std::fs::copy(src, &tmp).map_err(|e| e.to_string())?;
                if crate::pdf_tools::file_hash(&tmp)? != hash {
                    return Err("PDF 复制校验失败".to_string());
                }
                std::fs::rename(&tmp, &dst).map_err(|e| e.to_string())
            })();
            if result.is_err() {
                let _ = std::fs::remove_file(tmp);
            }
            result?;
        } else if crate::pdf_tools::file_hash(&dst)? != hash {
            return Err("本地社区副本损坏".into());
        }
        Ok((hash, dst.to_string_lossy().into_owned()))
    }

    /// Return `(distinct_university_count, holdings)` across all pools containing this paper
    /// (matched by SHA-256 or DOI). Each holding is `(pool_id, pool_title, university)`.
    pub fn cross_pool_holdings_for_paper(
        &self,
        paper: &PublicPoolPaper,
    ) -> (usize, Vec<(String, String, String)>) {
        let mut seen_pools = HashSet::new();
        let mut holdings = Vec::new();
        let clean_sha = paper.sha256.trim().to_ascii_lowercase();
        if !clean_sha.is_empty() {
            if let Some(list) = self.paper_cross_pool_index.get(&format!("sha:{clean_sha}")) {
                for item in list {
                    if seen_pools.insert(item.0.clone()) {
                        holdings.push(item.clone());
                    }
                }
            }
        }
        let clean_doi = paper.doi.trim().to_ascii_lowercase();
        if !clean_doi.is_empty() {
            if let Some(list) = self.paper_cross_pool_index.get(&format!("doi:{clean_doi}")) {
                for item in list {
                    if seen_pools.insert(item.0.clone()) {
                        holdings.push(item.clone());
                    }
                }
            }
        }
        let mut unis = HashSet::new();
        for (_, _, u) in &holdings {
            let trimmed = u.trim();
            if !trimmed.is_empty() {
                unis.insert(trimmed.to_owned());
            }
        }
        (unis.len(), holdings)
    }

    /// Return published blogs linked to this paper: `(post_id, post_title, author_name)`.
    pub fn linked_blogs_for_paper(
        &self,
        paper: &PublicPoolPaper,
    ) -> Vec<(String, String, String)> {
        let clean_title = paper.title.trim();
        if clean_title.is_empty() {
            return Vec::new();
        }
        let title_lower = clean_title.to_ascii_lowercase();
        let long_enough = clean_title.chars().count() >= 6;
        self.posts
            .iter()
            .filter(|post| {
                if post.visibility == "draft" {
                    return false;
                }
                let ref_t = post.ref_paper_title.trim();
                if !ref_t.is_empty() && ref_t.to_ascii_lowercase() == title_lower {
                    return true;
                }
                long_enough
                    && post.pool_id.as_deref() == Some(paper.pool_id.as_str())
                    && post.title.to_ascii_lowercase().contains(&title_lower)
            })
            .map(|post| (post.id.clone(), post.title.clone(), post.author_name.clone()))
            .collect()
    }

    /// Check whether `pool_id` already contains a paper with the same SHA-256 or DOI.
    /// Returns `Some((existing_title, existing_contributor_name))` if a duplicate exists.
    pub fn find_duplicate_paper_in_pool(
        &self,
        pool_id: &str,
        sha256: &str,
        doi: &str,
    ) -> Option<(String, String)> {
        let db = self.db.as_ref()?;
        let clean_sha = sha256.trim().to_ascii_lowercase();
        let clean_doi = doi.trim().to_ascii_lowercase();
        if clean_sha.is_empty() && clean_doi.is_empty() {
            return None;
        }
        if !clean_sha.is_empty() {
            if let Ok(found) = db.query_row(
                "SELECT title, contributor_name FROM public_pool_papers
                 WHERE pool_id = ?1 AND LOWER(TRIM(COALESCE(sha256, ''))) = ?2
                 LIMIT 1",
                params![pool_id, clean_sha],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            ) {
                return Some(found);
            }
        }
        if !clean_doi.is_empty() {
            if let Ok(found) = db.query_row(
                "SELECT title, contributor_name FROM public_pool_papers
                 WHERE pool_id = ?1 AND LOWER(TRIM(COALESCE(doi, ''))) = ?2
                 LIMIT 1",
                params![pool_id, clean_doi],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            ) {
                return Some(found);
            }
        }
        None
    }

    pub fn contribute_paper_to_pool(
        &mut self,
        pool_id: &str,
        paper: &crate::models::Paper,
        user_id: &str,
        user_name: &str,
    ) {
        let _ = self.contribute_paper_to_pool_checked(pool_id, paper, user_id, user_name);
    }

    /// Upload several local papers in one user action. Each row is still validated
    /// independently (duplicates and write failures are reported) and the local
    /// view reloads once at the end.
    pub fn contribute_papers_to_pool(
        &mut self,
        pool_id: &str,
        papers: &[crate::models::Paper],
        user_id: &str,
        user_name: &str,
    ) {
        if papers.is_empty() {
            return;
        }
        if papers.len() == 1 {
            let _ = self.contribute_paper_to_pool_checked(pool_id, &papers[0], user_id, user_name);
            return;
        }
        if self.is_guest_readonly() {
            self.set_feedback(false, "游客仅可浏览，请先申请认证");
            return;
        }
        if let Some(pool) = self.pools.iter().find(|pool| pool.id == pool_id) {
            if !self.can_access_pool(pool) {
                self.set_feedback(false, "需通过教育邮箱认证后方可上传到该校内私密池");
                return;
            }
        }
        let mut uploaded = 0usize;
        let mut skipped = 0usize;
        let mut failures = Vec::new();
        for paper in papers {
            match self.contribute_paper_to_pool_inner(pool_id, paper, user_id, user_name) {
                Ok(None) => uploaded += 1,
                Ok(Some(_)) => skipped += 1,
                Err(reason) => failures.push(reason),
            }
        }
        if uploaded > 0 {
            self.reload_local(user_id);
        }
        let first_error = failures.first().cloned().unwrap_or_default();
        let failed = failures.len();
        let (ok, message) = if failed == 0 {
            if uploaded == 0 {
                (
                    false,
                    format!("所选 {skipped} 篇文献均已存在于该文库中，已自动跳过重复上传"),
                )
            } else if skipped == 0 {
                (
                    true,
                    format!("已保存到本机 {uploaded} 篇文献（尚未确认同步）"),
                )
            } else {
                (
                    true,
                    format!("已保存到本机 {uploaded} 篇文献，自动跳过 {skipped} 篇重复文献（尚未确认同步）"),
                )
            }
        } else if uploaded > 0 {
            (
                false,
                format!(
                    "已保存到本机 {uploaded} 篇，跳过 {skipped} 篇重复文献，{failed} 篇失败：{first_error}"
                ),
            )
        } else if skipped > 0 {
            (
                false,
                format!("跳过 {skipped} 篇重复文献，{failed} 篇上传失败：{first_error}"),
            )
        } else {
            (false, first_error)
        };
        self.set_feedback(ok, message);
    }

    /// Returns `Ok(true)` if inserted, `Ok(false)` if skipped as duplicate in the same pool,
    /// `Err(())` if rejected by permissions.
    fn contribute_paper_to_pool_checked(
        &mut self,
        pool_id: &str,
        paper: &crate::models::Paper,
        user_id: &str,
        user_name: &str,
    ) -> Result<bool, ()> {
        match self.contribute_paper_to_pool_inner(pool_id, paper, user_id, user_name) {
            Ok(None) => {
                self.reload_local(user_id);
                self.set_feedback(
                    true,
                    format!("已保存到本机「{}」，尚未确认同步", paper.title),
                );
                Ok(true)
            }
            Ok(Some((existing_title, existing_uploader))) => {
                self.set_feedback(
                    false,
                    format!(
                        "该文库已存在相同文献「{}」（由 {} 上传），已自动跳过重复上传",
                        existing_title, existing_uploader
                    ),
                );
                Ok(false)
            }
            Err(reason) => {
                self.set_feedback(false, reason);
                Err(())
            }
        }
    }

    /// Returns `Ok(None)` when inserted or `Ok(Some((title, uploader)))` when the
    /// same pool already holds the paper. Does not touch UI feedback or reload.
    fn contribute_paper_to_pool_inner(
        &mut self,
        pool_id: &str,
        paper: &crate::models::Paper,
        user_id: &str,
        user_name: &str,
    ) -> Result<Option<(String, String)>, String> {
        if self.is_guest_readonly() {
            return Err("游客仅可浏览，请先申请认证".into());
        }
        if let Some(pool) = self.pools.iter().find(|p| p.id == pool_id) {
            if !self.can_access_pool(pool) {
                return Err("需通过教育邮箱认证后方可上传到该校内私密池".into());
            }
        }
        let (sha256, pdf_path) = if !paper.pdf_path.trim().is_empty() {
            match self.store_community_pdf(Path::new(&paper.pdf_path)) {
                Ok(pair) => pair,
                Err(e) => {
                    return Err(format!("PDF 保存失败：{e}"));
                }
            }
        } else {
            (paper.file_hash.clone(), String::new())
        };
        if let Some(found) = self.find_duplicate_paper_in_pool(pool_id, &sha256, &paper.doi) {
            return Ok(Some(found));
        }
        let ts = now();
        let folder_id = if self.selected_pool_id.as_deref() == Some(pool_id) {
            self.selected_pool_folder_id.clone()
        } else {
            None
        };
        let Some(db) = &self.db else {
            return Err("社区数据库不可用".into());
        };
        let result = db.execute(
                "INSERT INTO public_pool_papers(id, pool_id, folder_id, sha256, pdf_path, title, authors, year, journal, doi, abstract_text, contributor_id, contributor_name, contributor_role, created_at, updated_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                params![
                    Uuid::new_v4().to_string(),
                    pool_id,
                    folder_id,
                    sha256,
                    pdf_path,
                    paper.title,
                    paper.authors,
                    paper.year,
                    paper.journal,
                    paper.doi,
                    paper.abstract_text,
                    user_id,
                    user_name,
                    self.profile.academic_role,
                    ts,
                    ts
                ],
            );
        match result {
            Ok(1) => Ok(None),
            Ok(_) => Err("本地保存失败：未写入记录".into()),
            Err(e) => Err(format!("本地保存失败：{e}")),
        }
    }

    pub fn upload_pdf_paths_to_pool(
        &mut self,
        pool_id: &str,
        files: Vec<PathBuf>,
        user_id: &str,
        user_name: &str,
    ) {
        if !self.require_pool_contribute(pool_id) {
            return;
        }
        let mut uploaded = 0usize;
        let mut skipped_dups = 0usize;
        for file in files {
            if !file.is_file() {
                self.set_feedback(false, format!("文件不可用：{}", file.display()));
                return;
            }
            let extracted = crate::pdf_tools::extract_text(&file, 400_000);
            let scanned = crate::pdf_tools::scan_pdf_metadata(&file, extracted.as_deref());
            let title = scanned.title.unwrap_or_else(|| {
                file.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Untitled")
                    .to_owned()
            });
            let paper = crate::models::Paper {
                title,
                authors: scanned.authors.unwrap_or_default(),
                year: scanned.year.unwrap_or_default(),
                journal: scanned.journal.unwrap_or_default(),
                doi: scanned.doi.unwrap_or_default(),
                abstract_text: scanned.abstract_text.unwrap_or_default(),
                pdf_path: file.to_string_lossy().into_owned(),
                ..Default::default()
            };
            match self.contribute_paper_to_pool_checked(pool_id, &paper, user_id, user_name) {
                Ok(true) => uploaded += 1,
                Ok(false) => skipped_dups += 1,
                Err(()) => return,
            }
        }
        if uploaded > 0 && skipped_dups > 0 {
            self.set_feedback(
                true,
                format!("已保存到本机 {uploaded} 篇文献，自动跳过 {skipped_dups} 篇重复文献"),
            );
        } else if uploaded > 0 {
            self.set_feedback(true, format!("已保存到本机 {uploaded} 篇文献"));
        } else if skipped_dups > 0 {
            self.set_feedback(
                false,
                format!("所选 {skipped_dups} 篇文献均已存在于该文库中，已自动跳过重复上传"),
            );
        }
    }

    pub fn upload_pdfs_to_pool(&mut self, pool_id: &str, user_id: &str, user_name: &str) {
        if !self.require_pool_contribute(pool_id) {
            return;
        }
        self.start_file_pick(
            user_id,
            FilePickTarget::PoolPdfs {
                pool_id: pool_id.to_owned(),
                user_id: user_id.to_owned(),
                user_name: user_name.to_owned(),
            },
        );
    }

    pub fn delete_pool_papers(&mut self, ids: &[String], user_id: &str) {
        if self.is_guest_readonly() {
            self.set_feedback(false, "游客仅可浏览，请先申请认证");
            return;
        }
        if let Some(pool_id) = ids
            .first()
            .and_then(|id| self.pool_papers.iter().find(|p| &p.id == id))
            .map(|p| p.pool_id.clone())
        {
            if !self.require_pool_contribute(&pool_id) {
                return;
            }
        }
        if let Some(db) = &self.db {
            for id in ids {
                let _ = db.execute("DELETE FROM public_pool_papers WHERE id = ?1", [id]);
            }
        }
        if let Some(sel) = &self.selected_pool_paper_id {
            if ids.contains(sel) {
                self.selected_pool_paper_id = None;
            }
        }
        for id in ids {
            self.selected_pool_paper_ids.remove(id);
        }
        self.reload_local(user_id);
        self.set_feedback(true, format!("已删除 {} 篇文献", ids.len()));
    }

    /// Backfill `sha256` & `pdf_path` for an older pool paper when resolved from local personal library.
    pub fn backfill_pool_paper_pdf(
        &mut self,
        paper_id: &str,
        src: &Path,
        user_id: &str,
    ) -> Result<(String, String), String> {
        let (sha256, pdf_path) = self.store_community_pdf(src)?;
        if pdf_path.is_empty() {
            return Err("无法复制 PDF 到公共文库缓存目录".into());
        }
        if self
            .db
            .as_ref()
            .ok_or("社区数据库不可用")?
            .execute(
                "UPDATE public_pool_papers SET sha256 = ?1, pdf_path = ?2 WHERE id = ?3",
                params![sha256, pdf_path, paper_id],
            )
            .map_err(|e| e.to_string())?
            != 1
        {
            return Err("未找到要更新的记录".into());
        }
        self.reload_local(user_id);
        Ok((sha256, pdf_path))
    }

    pub fn move_pool_papers(
        &mut self,
        paper_ids: &[String],
        folder_id: Option<String>,
        user_id: &str,
    ) {
        if self.is_guest_readonly() {
            self.set_feedback(false, "游客仅可浏览，请先申请认证");
            return;
        }
        if let Some(pool_id) = paper_ids
            .first()
            .and_then(|id| self.pool_papers.iter().find(|p| &p.id == id))
            .map(|p| p.pool_id.clone())
        {
            if !self.require_pool_contribute(&pool_id) {
                return;
            }
        }
        if paper_ids.is_empty() {
            return;
        }
        let ts = now();
        if let Some(db) = &self.db {
            for id in paper_ids {
                let _ = db.execute(
                    "UPDATE public_pool_papers SET folder_id = ?1, updated_at = ?2 WHERE id = ?3",
                    params![folder_id, ts, id],
                );
            }
        }
        self.reload_local(user_id);
        if paper_ids.len() == 1 {
            self.set_feedback(true, "已移动文献");
        } else {
            self.set_feedback(true, format!("已移动 {} 篇文献", paper_ids.len()));
        }
    }

    /// Non-blocking background metadata enrichment for 1 or more pool papers.
    pub fn start_batch_enrich_pool_papers(&mut self, papers: Vec<PublicPoolPaper>) {
        if papers.is_empty() || self.enriching_pool_papers {
            return;
        }
        if !self.require_pool_contribute(&papers[0].pool_id) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.enrich_rx = Some(rx);
        self.enriching_pool_papers = true;
        let total = papers.len();
        self.set_feedback(true, format!("正在后台联网补全 {total} 篇文献元数据…"));
        std::thread::spawn(move || {
            let mut ok_list = Vec::new();
            let mut failed = 0usize;
            for paper in papers {
                let pdf_p =
                    (!paper.pdf_path.trim().is_empty()).then(|| PathBuf::from(&paper.pdf_path));
                match crate::pdf_tools::fetch_online_metadata(
                    &paper.title,
                    &paper.doi,
                    &paper.journal,
                    pdf_p.as_deref(),
                ) {
                    Ok(meta) => {
                        ok_list.push(PoolEnrichResult {
                            paper_id: paper.id.clone(),
                            title: meta
                                .title
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or(paper.title),
                            authors: meta
                                .authors
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or(paper.authors),
                            year: meta
                                .year
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or(paper.year),
                            journal: meta
                                .journal
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or(paper.journal),
                            doi: meta
                                .doi
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or(paper.doi),
                        });
                    }
                    Err(_) => failed += 1,
                }
            }
            let _ = tx.send((ok_list.len(), failed, ok_list));
        });
    }

    pub fn poll_pool_enrich(&mut self, user_id: &str) {
        let Some(rx) = &self.enrich_rx else { return };
        if let Ok((ok_cnt, fail_cnt, results)) = rx.try_recv() {
            self.enrich_rx = None;
            self.enriching_pool_papers = false;
            if let Some(db) = &self.db {
                let ts = now();
                for r in &results {
                    let _ = db.execute(
                        "UPDATE public_pool_papers SET title=?1, authors=?2, year=?3, journal=?4, doi=?5, updated_at=?6 WHERE id=?7",
                        params![r.title, r.authors, r.year, r.journal, r.doi, ts, r.paper_id],
                    );
                }
            }
            self.reload_local(user_id);
            if fail_cnt == 0 {
                self.set_feedback(true, format!("已联网补全 {ok_cnt} 篇文献信息"));
            } else {
                self.set_feedback(
                    ok_cnt > 0,
                    format!("补全完成：成功 {ok_cnt} 篇，失败 {fail_cnt} 篇"),
                );
            }
        }
    }

    // ── University-wide Theme & Timed Campus Voting ───────────────────────────
    pub fn theme_for_university(&self, uni: &str) -> Option<&UniversityTheme> {
        let u = uni.trim();
        if u.is_empty() {
            None
        } else {
            self.university_themes.get(u)
        }
    }

    pub fn can_vote_university_theme(&self, uni: &str) -> bool {
        let u = uni.trim();
        if u.is_empty() {
            return false;
        }
        // 开发者权限：管理员可直接管理任意高校的校徽与背景投票
        self.is_dev_admin
            || (self.profile.edu_verified && self.profile.edu_university == u)
            || (self.profile.endorsed && self.profile.endorsed_university == u)
    }

    pub fn crop_image_file(
        src_path: &str,
        crop_aspect: f32,
        zoom: f32,
        focus_x: f32,
        focus_y: f32,
        max_dim: u32,
    ) -> Result<String, String> {
        let src = Path::new(src_path);
        let img = image::ImageReader::open(src)
            .map_err(|e| format!("无法打开背景图片：{e}"))?
            .with_guessed_format()
            .map_err(|e| format!("无法识别图片格式：{e}"))?
            .decode()
            .map_err(|e| format!("无法解码背景图片：{e}"))?;
        let iw = img.width().max(1);
        let ih = img.height().max(1);
        let aspect = if crop_aspect.is_finite() {
            crop_aspect.clamp(0.25, 6.0)
        } else {
            1.0
        };
        let out = src.with_file_name(format!("{}.png", Uuid::new_v4()));
        if zoom < 0.999 {
            // Steam-style ambient feathered composite: softly blurred full cover backdrop + alpha-feathered foreground edges
            let out_w = max_dim.max(360);
            let out_h = ((out_w as f32 / aspect).round() as u32).max(100);
            let mut canvas = img
                .resize_to_fill(out_w, out_h, image::imageops::FilterType::Triangle)
                .blur(16.0)
                .to_rgba8();
            let base_scale = (out_w as f32 / iw as f32).max(out_h as f32 / ih as f32);
            let z = zoom.clamp(0.30, 1.0);
            let dw = ((iw as f32 * base_scale * z).round() as u32).max(1);
            let dh = ((ih as f32 * base_scale * z).round() as u32).max(1);
            let mut fg = img
                .resize_exact(dw, dh, image::imageops::FilterType::Lanczos3)
                .to_rgba8();
            // Smooth alpha feathering on left/right edges so foreground melts seamlessly into blurred backdrop
            let feather_x = ((dw as f32) * 0.22).max(12.0);
            for y in 0..dh {
                for x in 0..dw {
                    let dl = x as f32 / feather_x;
                    let dr = (dw.saturating_sub(1).saturating_sub(x)) as f32 / feather_x;
                    let edge_factor = dl.min(dr).clamp(0.0, 1.0);
                    // Smoothstep curve for ultra-natural edge dissolve
                    let alpha_mul = edge_factor * edge_factor * (3.0 - 2.0 * edge_factor);
                    if alpha_mul < 0.999 {
                        let px = fg.get_pixel_mut(x, y);
                        px.0[3] = ((px.0[3] as f32) * alpha_mul).round() as u8;
                    }
                }
            }
            let fx = focus_x.clamp(0.0, 1.0);
            let fy = focus_y.clamp(0.0, 1.0);
            let ox = (out_w as f32 * 0.5 - fx * dw as f32).round() as i64;
            let oy = (out_h as f32 * 0.5 - fy * dh as f32).round() as i64;
            image::imageops::overlay(&mut canvas, &fg, ox, oy);
            canvas
                .save(&out)
                .map_err(|e| format!("保存适配背景图片失败：{e}"))?;
        } else {
            let (uv, _, _) = compute_crop_uv(
                egui::vec2(iw as f32, ih as f32),
                egui::vec2(aspect * 100.0, 100.0),
                zoom,
                focus_x,
                focus_y,
            );
            let x0 = ((uv.min.x * iw as f32).round() as u32).min(iw - 1);
            let y0 = ((uv.min.y * ih as f32).round() as u32).min(ih - 1);
            let cw = ((uv.width() * iw as f32).round() as u32).clamp(1, iw - x0);
            let ch = ((uv.height() * ih as f32).round() as u32).clamp(1, ih - y0);
            img.crop_imm(x0, y0, cw, ch)
                .thumbnail(max_dim, max_dim)
                .save(&out)
                .map_err(|e| format!("保存裁剪图片失败：{e}"))?;
        }
        Ok(out.to_string_lossy().into_owned())
    }

    pub fn crop_theme_draft(&self) -> Result<String, String> {
        Self::crop_image_file(
            &self.theme_vote_image_draft,
            3.6,
            self.theme_vote_zoom,
            self.theme_vote_focus_x,
            self.theme_vote_focus_y,
            1280,
        )
    }

    pub fn save_pool_bg_source(&self, pool_id: &str, src_path: &str) {
        if let Some(db) = &self.db {
            let key = format!("pool_bg_source:{pool_id}");
            let _ = db.execute(
                "INSERT OR REPLACE INTO community_prefs(key, value) VALUES(?1, ?2)",
                params![key, src_path],
            );
        }
    }

    pub fn pool_bg_source_for(&self, pool_id: &str) -> Option<String> {
        let db = self.db.as_ref()?;
        let key = format!("pool_bg_source:{pool_id}");
        let path: String = db
            .query_row("SELECT value FROM community_prefs WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()?;
        if !path.is_empty() && std::path::Path::new(&path).is_file() {
            Some(path)
        } else {
            None
        }
    }

    pub fn pool_icon_for(&self, pool_id: &str) -> Option<String> {
        let db = self.db.as_ref()?;
        let key = format!("pool_icon:{pool_id}");
        let path: String = db
            .query_row("SELECT value FROM community_prefs WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()?;
        if !path.is_empty() && std::path::Path::new(&path).is_file() {
            Some(path)
        } else {
            None
        }
    }

    pub fn save_circular_icon_png(src: &Path, dst: &Path) -> Result<(), String> {
        let img = image::ImageReader::open(src)
            .map_err(|e| format!("无法打开图标图片：{e}"))?
            .with_guessed_format()
            .map_err(|e| format!("无法识别图标格式：{e}"))?
            .decode()
            .map_err(|e| format!("无法解码图标图片：{e}"))?;
        let side = 128u32;
        let mut rgba = img
            .resize_to_fill(side, side, image::imageops::FilterType::Lanczos3)
            .to_rgba8();
        let center = (side as f32 - 1.0) * 0.5;
        let radius = side as f32 * 0.5 - 0.5;
        for y in 0..side {
            for x in 0..side {
                let dx = x as f32 - center;
                let dy = y as f32 - center;
                let dist = (dx * dx + dy * dy).sqrt();
                let cov = (radius - dist + 0.5).clamp(0.0, 1.0);
                let px = rgba.get_pixel_mut(x, y);
                px.0[3] = ((px.0[3] as f32) * cov).round() as u8;
            }
        }
        rgba.save(dst).map_err(|e| format!("保存圆形图标失败：{e}"))
    }

    pub fn save_pool_icon(&self, pool_id: &str, path: &str) {
        if let Some(db) = &self.db {
            let key = format!("pool_icon:{pool_id}");
            let _ = db.execute(
                "INSERT INTO community_prefs(key, value) VALUES(?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, path],
            );
        }
    }

    pub fn crop_pool_bg_draft(&self) -> Result<String, String> {
        Self::crop_image_file(
            &self.pool_bg_image_draft,
            3.6,
            self.pool_bg_zoom,
            self.pool_bg_focus_x,
            self.pool_bg_focus_y,
            1280,
        )
    }

    pub fn create_theme_proposal(
        &mut self,
        university: &str,
        target_mode: &str,
        image_path: &str,
        description: &str,
        duration_hours: u32,
        user_id: &str,
        user_name: &str,
    ) {
        let uni = university.trim();
        if !self.can_vote_university_theme(uni) {
            self.set_feedback(false, format!("仅「{uni}」已认证成员可发起本校背景投票"));
            return;
        }
        if target_mode == "custom_image" && !Path::new(image_path).is_file() {
            self.set_feedback(false, "请先选择一张有效的背景图片");
            return;
        }
        let hours = duration_hours.clamp(1, 24 * 14);
        let created = chrono::Utc::now();
        let expires = created + chrono::Duration::hours(hours as i64);
        let id = Uuid::new_v4().to_string();
        let Some(db) = &self.db else {
            self.set_feedback(false, "本地社区数据库未就绪，无法发起背景投票");
            return;
        };
        if let Err(err) = db.execute(
            "INSERT INTO university_theme_proposals(id, university, proposer_id, proposer_name, target_mode, image_path, description, duration_hours, created_at, expires_at, status)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'active')",
            params![
                id,
                uni,
                user_id,
                user_name,
                target_mode,
                image_path,
                description.trim(),
                hours,
                created.to_rfc3339(),
                expires.to_rfc3339()
            ],
        ) {
            self.set_feedback(false, format!("发起背景投票失败：{err}"));
            return;
        }
        // Proposer automatically votes Yes
        if let Err(err) = db.execute(
            "INSERT OR REPLACE INTO university_theme_votes(proposal_id, user_id, approve, voted_at)
             VALUES(?1, ?2, 1, ?3)",
            params![id, user_id, created.to_rfc3339()],
        ) {
            self.set_feedback(false, format!("记录发起人赞成票失败：{err}"));
            return;
        }
        self.push_notification(
            uni,
            user_name,
            "system",
            &format!("【{uni}】发起文库背景限时投票（{hours} 小时）"),
            if description.trim().is_empty() {
                "本校成员发起了文库统一背景更换提案，请前往文库参与投票。"
            } else {
                description.trim()
            },
            self.selected_pool_id.as_deref(),
            None,
        );
        self.theme_vote_image_draft.clear();
        self.theme_vote_desc_draft.clear();
        self.reload_local(user_id);
        self.set_feedback(true, format!("已向「{uni}」校内成员发起限时投票"));
    }

    pub fn cast_theme_vote(&mut self, proposal_id: &str, approve: bool, user_id: &str) {
        let Some(prop) = self.theme_proposals.iter().find(|p| p.id == proposal_id).cloned() else {
            return;
        };
        if prop.status != "active" {
            self.set_feedback(false, "该投票已结束");
            return;
        }
        if !self.can_vote_university_theme(&prop.university) {
            self.set_feedback(false, format!("仅「{}」已认证成员可参与投票", prop.university));
            return;
        }
        if let Some(db) = &self.db {
            let _ = db.execute(
                "INSERT OR REPLACE INTO university_theme_votes(proposal_id, user_id, approve, voted_at)
                 VALUES(?1, ?2, ?3, ?4)",
                params![proposal_id, user_id, if approve { 1 } else { 0 }, now()],
            );
        }
        self.reload_local(user_id);
        self.set_feedback(true, if approve { "已投赞成票" } else { "已投反对票" });
    }

    pub fn poll_and_settle_theme_proposals_throttled(&mut self, user_id: &str) {
        if let Some(last) = self.last_theme_poll {
            if last.elapsed() < Duration::from_secs(5) {
                return;
            }
        }
        self.last_theme_poll = Some(Instant::now());
        self.poll_and_settle_theme_proposals(user_id);
    }

    pub fn poll_and_settle_theme_proposals(&mut self, user_id: &str) {
        let now_utc = chrono::Utc::now();
        let expired: Vec<String> = self
            .theme_proposals
            .iter()
            .filter(|p| p.status == "active")
            .filter(|p| {
                chrono::DateTime::parse_from_rfc3339(&p.expires_at)
                    .map(|dt| now_utc >= dt.with_timezone(&chrono::Utc))
                    .unwrap_or(false)
            })
            .map(|p| p.id.clone())
            .collect();
        for id in expired {
            self.force_settle_theme_proposal(&id, user_id);
        }
    }

    pub fn force_settle_theme_proposal(&mut self, proposal_id: &str, user_id: &str) {
        let Some(prop) = self
            .theme_proposals
            .iter()
            .find(|p| p.id == proposal_id && p.status == "active")
            .cloned()
        else {
            return;
        };
        let passed = prop.yes_votes > prop.no_votes;
        let new_status = if passed { "approved" } else { "rejected" };
        if let Some(db) = &self.db {
            let _ = db.execute(
                "UPDATE university_theme_proposals SET status = ?1 WHERE id = ?2",
                params![new_status, proposal_id],
            );
            if passed {
                let _ = db.execute(
                    "INSERT INTO university_themes(university, mode, image_path, updated_at)
                     VALUES(?1, ?2, ?3, ?4)
                     ON CONFLICT(university) DO UPDATE SET
                       mode = excluded.mode,
                       image_path = excluded.image_path,
                       updated_at = excluded.updated_at",
                    params![prop.university, prop.target_mode, prop.image_path, now()],
                );
            }
        }
        self.push_notification(
            &prop.university,
            "系统",
            "system",
            &format!(
                "【{}】文库背景投票已结算：{}",
                prop.university,
                if passed { "已通过并生效" } else { "未通过" }
            ),
            &format!("赞成 {} 票 / 反对 {} 票", prop.yes_votes, prop.no_votes),
            self.selected_pool_id.as_deref(),
            None,
        );
        self.reload_local(user_id);
        self.set_feedback(
            passed,
            if passed {
                format!("投票通过！已更新「{}」统一文库背景", prop.university)
            } else {
                "投票未通过，保持原背景".into()
            },
        );
    }

    pub fn update_pool_paper(
        &mut self,
        paper_id: &str,
        title: &str,
        authors: &str,
        year: &str,
        journal: &str,
        doi: &str,
        user_id: &str,
    ) {
        if self.is_guest_readonly() {
            self.set_feedback(false, "游客仅可浏览，请先申请认证");
            return;
        }
        if let Some(pool_id) = self
            .pool_papers
            .iter()
            .find(|p| p.id == paper_id)
            .map(|p| p.pool_id.clone())
        {
            if !self.require_pool_contribute(&pool_id) {
                return;
            }
        }
        if let Some(db) = &self.db {
            let _ = db.execute(
                "UPDATE public_pool_papers SET title=?1, authors=?2, year=?3, journal=?4, doi=?5, updated_at=?6 WHERE id=?7",
                params![
                    title.trim(),
                    authors.trim(),
                    year.trim(),
                    journal.trim(),
                    doi.trim(),
                    now(),
                    paper_id
                ],
            );
        }
        self.editing_paper_id = None;
        self.reload_local(user_id);
        self.set_feedback(true, "已更新文献信息");
    }

    pub fn add_pool_comment(&mut self, pool_id: &str, user_id: &str, author_name: &str) {
        let submit_key = self.pool_key(user_id, pool_id);
        if let Some(active_key) = &self.active_pool_comment_draft_key {
            if active_key != &submit_key {
                self.set_feedback(false, "当前草稿属于其他文库或账号，请先切换后再发送");
                return;
            }
        } else {
            self.active_pool_comment_draft_key = Some(submit_key.clone());
        }
        let content = self.pool_comment_draft.clone();
        let media = self.pool_comment_media.clone();
        if self.submit_pool_comment(pool_id, user_id, author_name, &content, &media) {
            self.pool_comment_drafts_by_key.remove(&submit_key);
            if self.active_pool_comment_draft_key.as_ref() == Some(&submit_key) {
                self.pool_comment_draft.clear();
                self.pool_comment_media.clear();
            }
        }
    }

    pub fn submit_pool_comment(
        &mut self, pool_id: &str, user_id: &str, author_name: &str,
        content: &str, media: &[String],
    ) -> bool {
        if self.is_guest_readonly() {
            self.set_feedback(false,"游客仅可浏览，请先申请认证");
            return false;
        }
        let content = content.trim();
        if content.is_empty() && media.is_empty() {
            return false;
        }
        let media_json = serde_json::to_string(media).unwrap_or_else(|_| "[]".into());
        let result = self.db.as_ref().ok_or_else(|| "本地数据库未就绪".to_owned()).and_then(|db| {
            db.execute(
                "INSERT INTO pool_comments(id, pool_id, author_id, author_name, author_university, author_edu_verified, author_role, content, media_json, created_at)
                 SELECT ?1, id, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10 FROM public_pools
                 WHERE id = ?2 AND (visibility <> 'campus_verified' OR (?6 = 1 AND university = ?11))",
                params![
                    Uuid::new_v4().to_string(), pool_id, user_id, author_name,
                    self.profile.display_university(), self.profile.edu_verified, self.profile.academic_role,
                    content, media_json, now(), self.profile.edu_university,
                ],
            ).map_err(|err| err.to_string())
        });
        if !self.confirm_comment_insert(result) {
            return false;
        }
        let pool_title = self.pools.iter().find(|p| p.id == pool_id)
            .map(|p| p.title.clone()).unwrap_or_default();
        self.emit_mentions(content, author_name, "mention", &pool_title, Some(pool_id), None);
        self.reload_local(user_id);
        true
    }

    fn confirm_comment_insert(&mut self, result: Result<usize, String>) -> bool {
        match result {
            Ok(1) => true,
            Ok(_) => {
                self.set_feedback(false, "目标不存在或无权留言");
                false
            }
            Err(err) => {
                self.set_feedback(false, format!("发送留言失败：{err}"));
                false
            }
        }
    }

    pub fn delete_pool_comment(&mut self, comment_id: &str, user_id: &str) {
        if self.is_guest_readonly() {
            self.set_feedback(false,"游客仅可浏览，请先申请认证");
            return ;
        }
        if let Some(db) = &self.db {
            let _ = db.execute("DELETE FROM pool_comments WHERE id = ?1", [comment_id]);
        }
        self.reload_local(user_id);
        self.set_feedback(true, "已删除留言");
    }

    pub fn delete_blog_comment(&mut self, comment_id: &str, user_id: &str) {
        if self.is_guest_readonly() {
            self.set_feedback(false,"游客仅可浏览，请先申请认证");
            return ;
        }
        if let Some(db) = &self.db {
            let _ = db.execute("DELETE FROM blog_comments WHERE id = ?1", [comment_id]);
        }
        self.reload_local(user_id);
        self.set_feedback(true, "已删除评论");
    }

    pub fn toggle_comment_like(
        &mut self,
        comment_id: &str,
        comment_author: &str,
        liker_id: &str,
        liker_name: &str,
        ref_post_id: Option<&str>,
        ref_pool_id: Option<&str>,
    ) {
        if self.is_guest_readonly() {
            self.set_feedback(false,"游客仅可浏览，请先申请认证");
            return ;
        }
        if let Some(db) = &self.db {
            let existed: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM comment_likes WHERE comment_id = ?1 AND user_id = ?2)",
                    params![comment_id, liker_id],
                    |r| r.get::<_, i64>(0).map(|v| v != 0),
                )
                .unwrap_or(false);
            if existed {
                let _ = db.execute(
                    "DELETE FROM comment_likes WHERE comment_id = ?1 AND user_id = ?2",
                    params![comment_id, liker_id],
                );
            } else {
                let _ = db.execute(
                    "INSERT OR IGNORE INTO comment_likes(comment_id, user_id) VALUES(?1, ?2)",
                    params![comment_id, liker_id],
                );
                if self.msg_settings.notify_like {
                    self.push_notification(
                        comment_author,
                        liker_name,
                        "like",
                        &format!("{liker_name} 赞了你的评论"),
                        "",
                        ref_pool_id,
                        ref_post_id,
                    );
                }
            }
        }
        self.reload_local(liker_id);
    }

    pub fn publish_post(&mut self, user_id: &str, author_name: &str) {
        let _ = self.publish_post_checked(user_id, author_name);
    }

    /// Atomic, verified blog publish/draft save (fixes D01, D02, D07, D09, D10):
    /// - Validates folder existence & pool ownership inside transaction.
    /// - Checks optimistic concurrency `version` on edit (never silently overwrites another writer!).
    /// - Preserves existing `attachments` when not explicitly loaded/cleared.
    /// - Writes blog post + urgent broadcast + @mention notifications in ONE atomic transaction.
    /// - Verifies `rows_affected == 1` and `tx.commit().is_ok()` BEFORE clearing any edit buffers or `editing_post_id`!
    pub fn publish_post_checked(
        &mut self,
        user_id: &str,
        author_name: &str,
    ) -> Result<String, String> {
        if self.is_guest_readonly() && self.new_post_visibility!="draft" {
            self.set_feedback(false,"游客仅可浏览，请先申请认证");
            return Err("游客仅可浏览，请先申请认证".into());
        }
        let title = self.new_post_title.trim().to_owned();
        let body = self.new_post_body.trim().to_owned();
        if title.is_empty() || body.is_empty() {
            let msg = "请填写标题和正文".to_owned();
            self.set_feedback(false, &msg);
            return Err(msg);
        }
        let pool_id = self
            .new_post_pool_id
            .clone()
            .filter(|s| !s.trim().is_empty());
        let folder_id = if pool_id.is_some() {
            self.new_post_folder_id
                .clone()
                .filter(|s| !s.trim().is_empty())
        } else {
            None
        };
        let ref_paper = if pool_id.is_some() {
            self.new_post_ref_paper_title.trim().to_owned()
        } else {
            String::new()
        };
        let vis = if self.new_post_visibility.is_empty() {
            "public".to_owned()
        } else {
            self.new_post_visibility.clone()
        };
        let category = match self.new_post_category.as_str() {
            "reading" | "help" | "urgent" => self.new_post_category.clone(),
            _ => "normal".to_owned(),
        };
        let expires_at = if category == "urgent" && vis != "draft" {
            match self.resolved_urgent_deadline_hours() {
                Ok(hours) => Some(
                    (chrono::Utc::now() + chrono::Duration::hours(hours as i64)).to_rfc3339(),
                ),
                Err(msg) => {
                    self.set_feedback(false, &msg);
                    return Err(msg);
                }
            }
        } else {
            None
        };
        let summary = self.new_post_summary.trim().to_owned();
        let tags_trimmed = self.new_post_tags.trim().to_owned();
        let is_md_int = if self.new_post_is_markdown { 1 } else { 0 };
        let draft_attachments = self.new_post_attachments.join("\n");
        let attachments_loaded = self.editing_post_attachments_loaded;
        let editing_id = self.editing_post_id.clone();
        let expected_ver = self.editing_post_base_version;
        let notify_u = self.new_post_notify_user.clone();
        let notify_mention = self.msg_settings.notify_mention;
        let author_uni = self.profile.display_university().to_owned();
        let author_edu = if self.profile.edu_verified { 1 } else { 0 };
        let author_end = if self.profile.endorsed { 1 } else { 0 };
        let author_role = self.profile.academic_role.clone();
        let ts = now();

        let mut conflict_payload: Option<(i64, String, String)> = None;
        let mut synced_unbind_ver: Option<i64> = None;
        let orig_content_ref = self.editing_post_orig_content.clone();

        let tx_result: Result<String, String> = (|| {
            let Some(db) = &mut self.db else {
                return Err("社区数据库未打开".into());
            };
            let tx = db
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(|e| format!("数据库正忙或被锁定：{e}"))?;

            // Helper: when a stale edit fails ONLY because its pool/folder was unbound by deletion,
            // check if DB content is unchanged so re-selecting a valid target succeeds in one retry
            // while still preserving full D09 conflict detection if another writer edited text.
            let check_unbind_only_version =
                |tx: &rusqlite::Transaction<'_>, expect_pool_unbound: bool| -> Option<i64> {
                    let edit_id = editing_id.as_deref()?;
                    let row: (i64, Option<String>, Option<String>, String, String, String, String, String, String, String) = tx
                        .query_row(
                            "SELECT COALESCE(version, 1), pool_id, folder_id, title,
                                    COALESCE(summary, ''), COALESCE(visibility, 'public'),
                                    COALESCE(category, 'normal'), content_md,
                                    COALESCE(tags, ''), COALESCE(attachments, '')
                             FROM blog_posts WHERE id = ?1",
                            [edit_id],
                            |r| {
                                Ok((
                                    r.get(0)?,
                                    r.get(1)?,
                                    r.get(2)?,
                                    r.get(3)?,
                                    r.get(4)?,
                                    r.get(5)?,
                                    r.get(6)?,
                                    r.get(7)?,
                                    r.get(8)?,
                                    r.get(9)?,
                                ))
                            },
                        )
                        .optional()
                        .ok()
                        .flatten()?;
                    let (db_ver, db_pid, db_fid, dt, ds, dv, dc, db_body, dtags, datt) = row;
                    let unbound_matches = if expect_pool_unbound {
                        db_pid.is_none()
                    } else {
                        db_fid.is_none()
                    };
                    if !unbound_matches {
                        return None;
                    }
                    let orig = orig_content_ref.as_ref().cloned().or_else(|| {
                        self.posts.iter().find(|p| p.id == edit_id).map(|p| {
                            (
                                p.title.clone(),
                                p.summary.clone(),
                                p.visibility.clone(),
                                p.category.clone(),
                                p.content_md.clone(),
                                p.tags.clone(),
                                p.attachments.clone(),
                            )
                        })
                    })?;
                    if (dt, ds, dv, dc, db_body, dtags, datt) == orig {
                        Some(db_ver)
                    } else {
                        None
                    }
                };

            // D10: Validate pool existence FIRST (even when folder_id is None!), then subfolder ownership
            if let Some(pid) = &pool_id {
                let pool_exists: bool = tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM public_pools WHERE id = ?1)",
                        [pid],
                        |r| r.get::<_, i64>(0).map(|v| v != 0),
                    )
                    .map_err(|e| format!("校验关联文库失败：{e}"))?;
                if !pool_exists {
                    synced_unbind_ver = check_unbind_only_version(&tx, true);
                    return Err("关联的文库已被删除，请重新选择文库或取消关联后再保存".into());
                }
            }
            let resolved_folder_name = if let (Some(pid), Some(fid)) = (&pool_id, &folder_id) {
                let row: Option<String> = tx
                    .query_row(
                        "SELECT name FROM pool_folders WHERE id = ?1 AND pool_id = ?2",
                        params![fid, pid],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| format!("校验子目录失败：{e}"))?;
                match row {
                    Some(name) => name,
                    None => {
                        synced_unbind_ver = check_unbind_only_version(&tx, false);
                        return Err(
                            "关联的子目录已被删除或不属于当前文库，请重新选择目录后再保存".into(),
                        );
                    }
                }
            } else {
                String::new()
            };

            let post_id = if let Some(edit_id) = &editing_id {
                let existing: Option<(i64, String, String, String)> = tx
                    .query_row(
                        "SELECT COALESCE(version, 1), title, content_md, COALESCE(attachments, '')
                         FROM blog_posts WHERE id = ?1",
                        [edit_id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .optional()
                    .map_err(|e| format!("读取原博客失败：{e}"))?;
                let Some((db_ver, db_title, db_body, db_attachments)) = existing else {
                    return Err(
                        "原草稿或博客已被删除（未更新任何记录），已保留当前编辑内容".into(),
                    );
                };

                // D09: Optimistic concurrency guard — NEVER silently overwrite another writer's edit!
                let base_ver = expected_ver.or_else(|| {
                    self.posts
                        .iter()
                        .find(|p| &p.id == edit_id)
                        .map(|p| p.version)
                });
                if let Some(exp_v) = base_ver {
                    if db_ver != exp_v {
                        conflict_payload = Some((db_ver, db_title, db_body));
                        return Err(format!(
                            "保存冲突：该博客已被另一窗口更新至 v{db_ver}（当前基于 v{exp_v}），已保留双方内容供合并"
                        ));
                    }
                }

                // D02: Preserve existing attachments when caller did not explicitly load/clear attachments
                let final_attachments = if !attachments_loaded && draft_attachments.is_empty() {
                    db_attachments
                } else {
                    draft_attachments.clone()
                };

                let affected = tx
                    .execute(
                        "UPDATE blog_posts
                         SET pool_id=?1, folder_id=?2, folder_name=?3, ref_paper_title=?4, title=?5,
                             summary=?6, visibility=?7, category=?8, expires_at=?9, content_md=?10,
                             is_markdown=?11, attachments=?12, tags=?13, author_role=?14,
                             version = COALESCE(version, 1) + 1
                         WHERE id=?15 AND COALESCE(version, 1) = ?16",
                        params![
                            pool_id,
                            folder_id,
                            resolved_folder_name,
                            ref_paper,
                            title,
                            summary,
                            vis,
                            category,
                            expires_at,
                            body,
                            is_md_int,
                            final_attachments,
                            tags_trimmed,
                            author_role,
                            edit_id,
                            db_ver
                        ],
                    )
                    .map_err(|e| format!("更新博客失败：{e}"))?;
                if affected != 1 {
                    return Err("更新博客未影响目标记录，已保留当前编辑内容".into());
                }
                edit_id.clone()
            } else {
                let id = Uuid::new_v4().to_string();
                let affected = tx
                    .execute(
                        "INSERT INTO blog_posts(id, pool_id, folder_id, folder_name, ref_paper_title, title, summary, visibility, category, expires_at, content_md, is_markdown, attachments, tags, author_id, author_name, author_university, author_edu_verified, author_endorsed, author_role, version, created_at)
                         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, 1, ?21)",
                        params![
                            id,
                            pool_id,
                            folder_id,
                            resolved_folder_name,
                            ref_paper,
                            title,
                            summary,
                            vis,
                            category,
                            expires_at,
                            body,
                            is_md_int,
                            draft_attachments,
                            tags_trimmed,
                            user_id,
                            author_name,
                            author_uni,
                            author_edu,
                            author_end,
                            author_role,
                            ts
                        ],
                    )
                    .map_err(|e| format!("保存博客失败：{e}"))?;
                if affected != 1 {
                    return Err("写入博客失败（未写入记录），已保留当前编辑内容".into());
                }
                id
            };

            // D07: Sync urgent notifications atomically inside the SAME transaction (zero orphan notifications!)
            if vis == "draft" || category != "urgent" {
                tx.execute(
                    "DELETE FROM community_notifications WHERE ref_post_id = ?1 AND kind = 'urgent'",
                    [&post_id],
                )
                .map_err(|e| format!("清理历史加急通知失败：{e}"))?;
            }
            if vis != "draft" {
                if category == "urgent" {
                    // Idempotent: clear any prior urgent broadcast for this post before inserting
                    tx.execute(
                        "DELETE FROM community_notifications WHERE ref_post_id = ?1 AND kind = 'urgent'",
                        [&post_id],
                    )
                    .map_err(|e| format!("同步加急通知失败：{e}"))?;
                    let deadline_hint = expires_at
                        .as_deref()
                        .map(|e| format!("截止时间：{}（本地时间，到期自动删除）", format_short_time(e)))
                        .unwrap_or_default();
                    tx.execute(
                        "INSERT INTO community_notifications(id, target_user_name, from_user_name, kind, title, content, ref_pool_id, ref_post_id, is_read, created_at)
                         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9)",
                        params![
                            Uuid::new_v4().to_string(),
                            "__ALL__",
                            author_name,
                            "urgent",
                            format!("【加急广播】{author_name} 发布了加急贴「{title}」"),
                            deadline_hint,
                            pool_id.as_deref(),
                            Some(post_id.as_str()),
                            ts
                        ],
                    )
                    .map_err(|e| format!("写入加急广播通知失败：{e}"))?;
                }
                if let Some(ref target_u) = notify_u {
                    tx.execute(
                        "INSERT INTO community_notifications(id, target_user_name, from_user_name, kind, title, content, ref_pool_id, ref_post_id, is_read, created_at)
                         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9)",
                        params![
                            Uuid::new_v4().to_string(),
                            target_u,
                            author_name,
                            "mention",
                            format!("{author_name} 针对你的文献发表了博客"),
                            title,
                            pool_id.as_deref(),
                            Some(post_id.as_str()),
                            ts
                        ],
                    )
                    .map_err(|e| format!("写入文献作者提醒失败：{e}"))?;
                }
                if notify_mention {
                    for word in body.split_whitespace() {
                        if let Some(rest) = word.strip_prefix('@') {
                            let target = rest.trim_matches(|c: char| {
                                !c.is_alphanumeric() && c != '_' && c != '-'
                            });
                            if !target.is_empty() {
                                tx.execute(
                                    "INSERT INTO community_notifications(id, target_user_name, from_user_name, kind, title, content, ref_pool_id, ref_post_id, is_read, created_at)
                                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9)",
                                    params![
                                        Uuid::new_v4().to_string(),
                                        target,
                                        author_name,
                                        "mention",
                                        format!("{author_name} @了 {target} · {title}"),
                                        body,
                                        pool_id.as_deref(),
                                        Some(post_id.as_str()),
                                        ts
                                    ],
                                )
                                .map_err(|e| format!("写入 @ 提醒失败：{e}"))?;
                            }
                        }
                    }
                }
            }

            tx.commit().map_err(|e| format!("提交博客事务失败：{e}"))?;
            Ok(post_id)
        })();

        match tx_result {
            Ok(post_id) => {
                // ONLY clear composer buffers & editing_post_id AFTER transaction commit succeeds!
                self.editing_post_id = None;
                self.editing_post_base_version = None;
                self.editing_post_attachments_loaded = false;
                self.editing_post_conflict = None;
                self.editing_post_orig_content = None;
                self.new_post_notify_user = None;
                self.new_post_title.clear();
                self.new_post_tags.clear();
                self.new_post_summary.clear();
                self.new_post_visibility = "public".into();
                self.new_post_category = "normal".into();
                self.new_post_deadline_preset = 0;
                self.new_post_body.clear();
                self.blog_editor_state.reset("");
                self.new_post_attachments.clear();
                self.new_post_pool_id = None;
                self.new_post_folder_id = None;
                self.new_post_folder_name.clear();
                self.new_post_ref_paper_title.clear();
                self.show_publish_modal = false;
                self.selected_post_id = Some(post_id.clone());
                self.blog_sub_tab = if vis == "draft" {
                    BlogSubTab::Drafts
                } else {
                    BlogSubTab::Plaza
                };
                self.reload_local(user_id);
                self.set_feedback(
                    true,
                    if vis == "draft" {
                        "已存为草稿"
                    } else if category == "urgent" {
                        "已发布加急博客并写入本地全员广播提醒"
                    } else {
                        "已发布博客"
                    },
                );
                Ok(post_id)
            }
            Err(err) => {
                if let Some(conflict) = conflict_payload {
                    self.editing_post_conflict = Some(conflict);
                }
                if let Some(v) = synced_unbind_ver {
                    self.editing_post_base_version = Some(v);
                }
                // Preserve ALL composer fields and `editing_post_id` intact for immediate retry!
                self.set_feedback(false, &err);
                Err(err)
            }
        }
    }

    pub fn delete_post(&mut self, post_id: &str, user_id: &str) {
        let res: Result<(), String> = (|| {
            let Some(db) = &mut self.db else {
                return Err("本地数据库未打开".into());
            };
            let tx = db
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(|e| format!("删除博客失败：{e}"))?;
            let affected = tx
                .execute("DELETE FROM blog_posts WHERE id = ?1", [post_id])
                .map_err(|e| format!("删除博客失败：{e}"))?;
            if affected == 0 {
                return Err("博客不存在或已被删除".into());
            }
            tx.execute(
                "DELETE FROM community_notifications WHERE ref_post_id = ?1 AND kind = 'urgent'",
                [post_id],
            )
            .map_err(|e| format!("清理加急通知失败：{e}"))?;
            tx.execute(
                "DELETE FROM community_bookmarks WHERE kind = 'blog' AND target_id = ?1",
                [post_id],
            )
            .map_err(|e| format!("清理博客收藏失败：{e}"))?;
            tx.execute("DELETE FROM blog_bookmarks WHERE post_id = ?1", [post_id])
                .map_err(|e| format!("清理旧收藏失败：{e}"))?;
            tx.commit().map_err(|e| format!("提交删除博客失败：{e}"))
        })();
        if let Err(err) = res {
            self.set_feedback(false, err);
            return;
        }
        if self.selected_post_id.as_deref() == Some(post_id) {
            self.selected_post_id = None;
            self.comments.clear();
        }
        self.detached_post_ids.retain(|id| id != post_id);
        self.reload_local(user_id);
        self.set_feedback(true, "已删除博客");
    }

    pub fn post_comment(&mut self, post_id: &str, user_id: &str, author_name: &str) {
        let content = self.new_comment_draft.clone();
        let media = self.new_comment_media.clone();
        let reply_author = self.reply_to_author.clone();
        let parent_id = self.reply_to_comment_id.clone();
        if self.submit_post_comment(
            post_id, user_id, author_name, &content, &media,
            reply_author.as_deref(), parent_id.as_deref(),
        ) {
            self.new_comment_draft.clear();
            self.new_comment_media.clear();
            self.reply_to_comment_id = None;
            self.reply_to_author = None;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn submit_post_comment(
        &mut self, post_id: &str, user_id: &str, author_name: &str,
        content: &str, media: &[String], target_reply_author: Option<&str>,
        parent_id: Option<&str>,
    ) -> bool {
        if self.is_guest_readonly() {
            self.set_feedback(false,"游客仅可浏览，请先申请认证");
            return false;
        }
        let content = content.trim();
        if content.is_empty() && media.is_empty() {
            return false;
        }
        let final_content = if let Some(target_author) = &target_reply_author {
            if !content.is_empty() && !content.starts_with(&format!("@{target_author}")) {
                format!("@{target_author} {content}")
            } else {
                content.to_owned()
            }
        } else {
            content.to_owned()
        };
        let media_json = serde_json::to_string(media).unwrap_or_else(|_| "[]".into());
        let result = self.db.as_ref().ok_or_else(|| "本地数据库未就绪".to_owned()).and_then(|db| {
            db.execute(
                "INSERT INTO blog_comments(id, post_id, parent_comment_id, author_id, author_name, author_university, author_edu_verified, author_endorsed, author_role, content, media_json, created_at)
                 SELECT ?1, id, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12 FROM blog_posts
                 WHERE id=?2 AND visibility <> 'draft' AND (?3 IS NULL OR EXISTS(SELECT 1 FROM blog_comments WHERE id=?3 AND post_id=?2))",
                params![
                    Uuid::new_v4().to_string(),
                    post_id,
                    parent_id,
                    user_id,
                    author_name,
                    self.profile.display_university(),
                    if self.profile.edu_verified { 1 } else { 0 },
                    if self.profile.endorsed { 1 } else { 0 },
                    self.profile.academic_role,
                    final_content,
                    media_json,
                    now()
                ],
            ).map_err(|err| err.to_string())
        });
        if !self.confirm_comment_insert(result) {
            return false;
        }
        let post_info = self
            .posts
            .iter()
            .find(|p| p.id == post_id)
            .map(|p| (p.title.clone(), p.author_name.clone()));
        if let Some((post_title, post_author)) = post_info {
            let reply_target = target_reply_author.unwrap_or(&post_author);
            let notif_body = if !media.is_empty() {
                if final_content.is_empty() {
                    "[图片]".to_owned()
                } else {
                    format!("{final_content} [图片]")
                }
            } else {
                final_content.clone()
            };
            if self.msg_settings.notify_reply {
                self.push_notification(
                    reply_target,
                    author_name,
                    "reply",
                    &format!("{author_name} 回复了「{post_title}」"),
                    &notif_body,
                    None,
                    Some(post_id),
                );
            }
            self.emit_mentions(&final_content, author_name, "mention", &post_title, None, Some(post_id));
        }
        self.reload_local(user_id);
        true
    }

    pub fn toggle_like(&mut self, post_id: &str, user_id: &str, liker_name: &str) {
        if self.is_guest_readonly() {
            self.set_feedback(false,"游客仅可浏览，请先申请认证");
            return ;
        }
        let mut newly_liked = false;
        if let Some(db) = &self.db {
            let existed: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM blog_likes WHERE post_id = ?1 AND user_id = ?2)",
                    params![post_id, user_id],
                    |r| r.get::<_, i64>(0).map(|v| v != 0),
                )
                .unwrap_or(false);
            if existed {
                let _ = db.execute(
                    "DELETE FROM blog_likes WHERE post_id = ?1 AND user_id = ?2",
                    params![post_id, user_id],
                );
            } else {
                let _ = db.execute(
                    "INSERT OR IGNORE INTO blog_likes(post_id, user_id) VALUES(?1, ?2)",
                    params![post_id, user_id],
                );
                newly_liked = true;
            }
        }
        if newly_liked && self.msg_settings.notify_like {
            if let Some(p) = self.posts.iter().find(|x| x.id == post_id).cloned() {
                self.push_notification(
                    &p.author_name,
                    liker_name,
                    "like",
                    &format!("{liker_name} 赞了你的博客「{}」", p.title),
                    "",
                    None,
                    Some(post_id),
                );
            }
        }
        self.reload_local(user_id);
    }

    pub fn toggle_bookmark(&mut self, post_id: &str, user_id: &str) {
        let (title, sub, pool_id) = self
            .posts
            .iter()
            .find(|p| p.id == post_id)
            .map(|p| (p.title.clone(), p.author_name.clone(), p.pool_id.clone()))
            .unwrap_or_else(|| (String::new(), String::new(), None));
        self.toggle_universal_bookmark("blog", post_id, &title, &sub, pool_id.as_deref(), user_id);
    }

    pub fn pin_dm_peer(&mut self, peer: &str) {
        let peer = peer.trim();
        if peer.is_empty() {
            return;
        }
        if !self.dm_pinned_peers.iter().any(|p| p == peer) {
            self.dm_pinned_peers.insert(0, peer.to_owned());
        }
        self.active_dm_peer = Some(peer.to_owned());
    }

    pub fn delete_dm_conversation(&mut self, peer_name: &str, user_id: &str) {
        if let Some(db) = &self.db {
            let _ = db.execute(
                "DELETE FROM direct_messages WHERE peer_name = ?1",
                [peer_name],
            );
        }
        self.dm_pinned_peers.retain(|p| p != peer_name);
        self.dm_drafts_by_peer.remove(peer_name);
        if self.active_dm_peer.as_deref() == Some(peer_name) {
            self.active_dm_peer = None;
        }
        self.reload_local(user_id);
        self.set_feedback(true, format!("已删除与「{peer_name}」的对话"));
    }

    /// Return all known registered users `(username, university, role)` discovered across pools, papers, posts, comments, DMs, and profiles.
    pub fn known_community_users(&self) -> Vec<(String, String, String)> {
        let mut map: std::collections::BTreeMap<String, (String, String)> = std::collections::BTreeMap::new();
        let mut add = |name: &str, uni: &str, role: &str| {
            let n = name.trim();
            if n.is_empty() || n == "系统" {
                return;
            }
            let entry = map.entry(n.to_owned()).or_insert_with(|| (String::new(), String::new()));
            if entry.0.is_empty() && !uni.trim().is_empty() {
                entry.0 = uni.trim().to_owned();
            }
            if entry.1.is_empty() && !role.trim().is_empty() {
                entry.1 = role.trim().to_owned();
            }
        };
        for p in &self.pools {
            add(&p.owner_name, &p.university, "");
        }
        for pp in &self.pool_papers {
            add(&pp.contributor_name, "", &pp.contributor_role);
        }
        for c in &self.pool_comments {
            add(&c.author_name, &c.author_university, &c.author_role);
        }
        for post in &self.posts {
            add(&post.author_name, &post.author_university, &post.author_role);
        }
        for c in &self.comments {
            add(&c.author_name, &c.author_university, &c.author_role);
        }
        for dm in &self.direct_messages {
            add(&dm.peer_name, "", "");
            add(&dm.from_name, "", "");
        }
        for n in &self.notifications {
            add(&n.from_user_name, "", "");
        }
        map.into_iter().map(|(name, (uni, role))| (name, uni, role)).collect()
    }

    pub fn send_direct_message(&mut self, peer_name: &str, from_name: &str, user_id: &str) {
        if self.is_guest_readonly() {
            self.set_feedback(false,"游客仅可浏览，请先申请认证");
            return ;
        }
        let peer = peer_name.trim();
        let draft = self
            .dm_drafts_by_peer
            .get(peer)
            .cloned()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| self.dm_input_draft.clone());
        let content = draft.trim().to_owned();
        if peer.is_empty() || (content.is_empty() && self.dm_media_draft.is_empty()) {
            return;
        }
        let media_json = serde_json::to_string(&self.dm_media_draft).unwrap_or_else(|_| "[]".into());
        if let Some(db) = &self.db {
            let _ = db.execute(
                "INSERT INTO direct_messages(id, peer_name, from_name, to_name, content, media_json, is_read, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, 1, ?7)",
                params![Uuid::new_v4().to_string(), peer, from_name, peer, content, media_json, now()],
            );
        }
        self.dm_drafts_by_peer.remove(peer);
        self.dm_input_draft.clear();
        self.dm_media_draft.clear();
        self.pin_dm_peer(peer);
        self.reload_local(user_id);
    }

    /// Send a lightweight QQ-style "poke" as a direct message to the peer.
    pub fn poke_user(&mut self, peer_name: &str, from_name: &str, user_id: &str) {
        let peer = peer_name.trim();
        if self.is_guest_readonly() {
            self.set_feedback(false, "游客仅可浏览，请先申请认证");
            return;
        }
        if peer.is_empty() {
            return;
        }
        if let Some(db) = &self.db {
            let _ = db.execute(
                "INSERT INTO direct_messages(id, peer_name, from_name, to_name, content, media_json, is_read, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, '[]', 1, ?6)",
                params![
                    Uuid::new_v4().to_string(),
                    peer,
                    from_name,
                    peer,
                    format!("👋 {from_name} 戳了戳你"),
                    now()
                ],
            );
        }
        self.pin_dm_peer(peer);
        self.reload_local(user_id);
        self.set_feedback(true, format!("已戳了戳「{peer}」"));
    }

    pub fn is_following(&self, follower_id: &str, target_id: &str) -> bool {
        if follower_id.is_empty() || target_id.is_empty() || follower_id == target_id {
            return false;
        }
        self.db
            .as_ref()
            .and_then(|db| {
                db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM community_follows WHERE follower_id = ?1 AND target_id = ?2)",
                    params![follower_id, target_id],
                    |r| r.get::<_, i64>(0),
                )
                .ok()
            })
            .unwrap_or(0)
        != 0
    }

    /// Users followed by the current local account (used for @ mention picker).
    pub fn followed_users(&self) -> Vec<(String, String)> {
        let follower = self.profile.user_id.as_str();
        if follower.is_empty() {
            return Vec::new();
        }
        self.db
            .as_ref()
            .and_then(|db| {
                db.prepare(
                    "SELECT target_name, target_id FROM community_follows
                     WHERE follower_id = ?1 ORDER BY target_name COLLATE NOCASE",
                )
                .ok()
                .map(|mut stmt| {
                    stmt.query_map([follower], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                    })
                    .ok()
                    .map(|rows| rows.flatten().collect())
                    .unwrap_or_default()
                })
            })
            .unwrap_or_default()
    }

    pub fn toggle_follow(
        &mut self,
        follower_id: &str,
        target_id: &str,
        target_name: &str,
    ) -> bool {
        if follower_id.trim().is_empty()
            || target_id.trim().is_empty()
            || follower_id == target_id
        {
            return false;
        }
        let was_following = self.is_following(follower_id, target_id);
        if let Some(db) = &self.db {
            let result = if was_following {
                db.execute(
                    "DELETE FROM community_follows WHERE follower_id = ?1 AND target_id = ?2",
                    params![follower_id, target_id],
                )
            } else {
                db.execute(
                    "INSERT OR REPLACE INTO community_follows(follower_id, target_id, target_name, created_at)
                     VALUES(?1, ?2, ?3, ?4)",
                    params![follower_id, target_id, target_name.trim(), now()],
                )
            };
            if let Err(err) = result {
                self.set_feedback(false, format!("关注操作失败：{err}"));
                return was_following;
            }
        }
        let now_following = !was_following;
        self.set_feedback(
            true,
            if now_following {
                format!("已关注「{}」", target_name.trim())
            } else {
                format!("已取消关注「{}」", target_name.trim())
            },
        );
        now_following
    }

    pub fn mark_dm_peer_read(&mut self, peer_name: &str, user_id: &str) {
        if let Some(db) = &self.db {
            let _ = db.execute(
                "UPDATE direct_messages SET is_read = 1 WHERE peer_name = ?1",
                [peer_name],
            );
        }
        self.reload_local(user_id);
    }

    pub fn mark_kind_notifications_read(&mut self, kind: &str, user_id: &str) {
        if let Some(db) = &self.db {
            let _ = db.execute(
                "UPDATE community_notifications SET is_read = 1 WHERE kind = ?1",
                [kind],
            );
        }
        self.reload_local(user_id);
    }

    pub fn mark_notification_read(&mut self, notification_id: &str, user_id: &str) {
        if let Some(db) = &self.db {
            let _ = db.execute(
                "UPDATE community_notifications SET is_read = 1 WHERE id = ?1",
                [notification_id],
            );
        }
        self.reload_local(user_id);
    }

    pub fn clear_notifications(&mut self, kind: &str, user_id: &str) {
        if let Some(db) = &self.db {
            if kind == "system" {
                let _ = db.execute(
                    "DELETE FROM community_notifications WHERE kind IN ('system', 'urgent')",
                    [],
                );
            } else {
                let _ = db.execute(
                    "DELETE FROM community_notifications WHERE kind = ?1",
                    [kind],
                );
            }
        }
        self.reload_local(user_id);
    }

    pub fn mark_all_notifications_read(&mut self, user_id: &str) {
        if let Some(db) = &self.db {
            let _ = db.execute("UPDATE community_notifications SET is_read = 1", []);
            let _ = db.execute("UPDATE direct_messages SET is_read = 1", []);
        }
        self.reload_local(user_id);
    }

    fn emit_mentions(
        &self,
        text: &str,
        from_user: &str,
        kind: &str,
        title: &str,
        pool_id: Option<&str>,
        post_id: Option<&str>,
    ) {
        if !self.msg_settings.notify_mention {
            return;
        }
        for word in text.split_whitespace() {
            if let Some(rest) = word.strip_prefix('@') {
                let target = rest.trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '-');
                if !target.is_empty() {
                    self.push_notification(
                        target,
                        from_user,
                        kind,
                        &format!("{from_user} @了 {target} · {title}"),
                        text,
                        pool_id,
                        post_id,
                    );
                }
            }
        }
    }

    fn push_notification(
        &self,
        target_user: &str,
        from_user: &str,
        kind: &str,
        title: &str,
        content: &str,
        pool_id: Option<&str>,
        post_id: Option<&str>,
    ) {
        if let Some(db) = &self.db {
            let _ = db.execute(
                "INSERT INTO community_notifications(id, target_user_name, from_user_name, kind, title, content, ref_pool_id, ref_post_id, is_read, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9)",
                params![
                    Uuid::new_v4().to_string(),
                    target_user,
                    from_user,
                    kind,
                    title,
                    content,
                    pool_id,
                    post_id,
                    now()
                ],
            );
        }
    }
}

fn send_smtp_mail_basic(
    host: &str,
    port: u16,
    user: &str,
    pass: &str,
    to_email: &str,
    university: &str,
    code: &str,
) -> Result<(), String> {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;
    let addr = format!("{}:{port}", host.trim());
    let stream = TcpStream::connect(&addr).map_err(|e| format!("连接 {addr} 失败：{e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(8)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(8)));
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
    let mut writer = stream;

    let read_line = |r: &mut BufReader<TcpStream>| -> Result<String, String> {
        let mut s = String::new();
        r.read_line(&mut s).map_err(|e| e.to_string())?;
        Ok(s)
    };
    let _ = read_line(&mut reader)?;
    writeln!(writer, "EHLO foliolab.local\r").map_err(|e| e.to_string())?;
    let _ = read_line(&mut reader)?;
    if !pass.trim().is_empty() {
        writeln!(writer, "AUTH LOGIN\r").map_err(|e| e.to_string())?;
        let _ = read_line(&mut reader)?;
        writeln!(writer, "{}\r", base64_encode(user.trim().as_bytes())).map_err(|e| e.to_string())?;
        let _ = read_line(&mut reader)?;
        writeln!(writer, "{}\r", base64_encode(pass.trim().as_bytes())).map_err(|e| e.to_string())?;
        let resp = read_line(&mut reader)?;
        if !resp.starts_with("235") {
            return Err(format!("SMTP 认证失败：{resp}"));
        }
    }
    writeln!(writer, "MAIL FROM:<{}>\r", user.trim()).map_err(|e| e.to_string())?;
    let _ = read_line(&mut reader)?;
    writeln!(writer, "RCPT TO:<{to_email}>\r").map_err(|e| e.to_string())?;
    let _ = read_line(&mut reader)?;
    writeln!(writer, "DATA\r").map_err(|e| e.to_string())?;
    let _ = read_line(&mut reader)?;
    writeln!(
        writer,
        "From: FolioLab <{}>\r\nTo: <{to_email}>\r\nSubject: FolioLab 教育邮箱验证码\r\nContent-Type: text/plain; charset=UTF-8\r\n\r\n您好，您正在认证「{university}」教育邮箱，验证码为：{code}（10 分钟内有效）。\r\n.\r",
        user.trim()
    )
    .map_err(|e| e.to_string())?;
    let data_resp = read_line(&mut reader)?;
    let _ = writeln!(writer, "QUIT\r");
    if !data_resp.starts_with("250") {
        return Err(format!("邮件投递被拒：{data_resp}"));
    }
    Ok(())
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn init_local_community_db(db: &Connection) -> Result<(), String> {
    db.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS comment_drafts(target TEXT PRIMARY KEY,content TEXT NOT NULL,media_json TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS community_follows (
             follower_id TEXT NOT NULL,
             target_id TEXT NOT NULL,
             target_name TEXT NOT NULL DEFAULT '',
             created_at TEXT NOT NULL,
             PRIMARY KEY(follower_id, target_id)
         );
         CREATE TABLE IF NOT EXISTS pool_members (
             pool_id TEXT NOT NULL,
             user_id TEXT NOT NULL,
             user_name TEXT NOT NULL DEFAULT '',
             joined_at TEXT NOT NULL,
             PRIMARY KEY(pool_id, user_id),
             FOREIGN KEY(pool_id) REFERENCES public_pools(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS verification_requests (
             id TEXT PRIMARY KEY,
             user_id TEXT NOT NULL,
             user_name TEXT NOT NULL,
             university TEXT NOT NULL,
             note TEXT NOT NULL DEFAULT '',
             status TEXT NOT NULL DEFAULT 'pending',
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS user_verification (
             user_id TEXT PRIMARY KEY,
             edu_email TEXT NOT NULL DEFAULT '',
             edu_university TEXT NOT NULL DEFAULT '',
             edu_verified INTEGER NOT NULL DEFAULT 0,
             endorsed INTEGER NOT NULL DEFAULT 0,
             endorsed_university TEXT NOT NULL DEFAULT '',
             endorsed_lab TEXT NOT NULL DEFAULT '',
             endorsed_by TEXT NOT NULL DEFAULT '',
             self_university TEXT NOT NULL DEFAULT '',
             self_department TEXT NOT NULL DEFAULT '',
             self_campus TEXT NOT NULL DEFAULT '',
             bio TEXT NOT NULL DEFAULT '',
             research_interests TEXT NOT NULL DEFAULT '',
             updated_at TEXT NOT NULL DEFAULT ''
         );
         CREATE TABLE IF NOT EXISTS endorse_codes (
             code TEXT PRIMARY KEY,
             creator_user_id TEXT NOT NULL,
             creator_name TEXT NOT NULL,
             university TEXT NOT NULL,
             lab_name TEXT NOT NULL,
             max_uses INTEGER NOT NULL,
             used_count INTEGER NOT NULL DEFAULT 0,
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS public_pools (
             id TEXT PRIMARY KEY,
             title TEXT NOT NULL,
             description TEXT NOT NULL DEFAULT '',
             university TEXT NOT NULL DEFAULT '',
             department TEXT NOT NULL DEFAULT '',
             discipline TEXT NOT NULL DEFAULT '',
             tags TEXT NOT NULL DEFAULT '',
             visibility TEXT NOT NULL DEFAULT 'public',
             owner_id TEXT NOT NULL,
             owner_name TEXT NOT NULL,
             owner_edu_verified INTEGER NOT NULL DEFAULT 0,
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS pool_folders (
             id TEXT PRIMARY KEY,
             pool_id TEXT NOT NULL,
             parent_id TEXT,
             name TEXT NOT NULL,
             created_at TEXT NOT NULL,
             FOREIGN KEY(pool_id) REFERENCES public_pools(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS public_pool_papers (
             id TEXT PRIMARY KEY,
             pool_id TEXT NOT NULL,
             folder_id TEXT,
             sha256 TEXT NOT NULL DEFAULT '',
             pdf_path TEXT NOT NULL DEFAULT '',
             title TEXT NOT NULL,
             authors TEXT NOT NULL DEFAULT '',
             year TEXT NOT NULL DEFAULT '',
             journal TEXT NOT NULL DEFAULT '',
             doi TEXT NOT NULL DEFAULT '',
             abstract_text TEXT NOT NULL DEFAULT '',
             contributor_id TEXT NOT NULL,
             contributor_name TEXT NOT NULL,
             created_at TEXT NOT NULL,
             updated_at TEXT NOT NULL DEFAULT '',
             FOREIGN KEY(pool_id) REFERENCES public_pools(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS pool_comments (
             id TEXT PRIMARY KEY,
             pool_id TEXT NOT NULL,
             author_id TEXT NOT NULL,
             author_name TEXT NOT NULL,
             author_university TEXT NOT NULL DEFAULT '',
             author_edu_verified INTEGER NOT NULL DEFAULT 0,
             content TEXT NOT NULL,
             media_json TEXT NOT NULL DEFAULT '[]',
             created_at TEXT NOT NULL,
             FOREIGN KEY(pool_id) REFERENCES public_pools(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS blog_posts (
             id TEXT PRIMARY KEY,
             pool_id TEXT,
             ref_paper_title TEXT NOT NULL DEFAULT '',
             title TEXT NOT NULL,
             summary TEXT NOT NULL DEFAULT '',
             visibility TEXT NOT NULL DEFAULT 'public',
             content_md TEXT NOT NULL,
             is_markdown INTEGER NOT NULL DEFAULT 1,
             attachments TEXT NOT NULL DEFAULT '',
             tags TEXT NOT NULL DEFAULT '',
             author_id TEXT NOT NULL,
             author_name TEXT NOT NULL,
             author_university TEXT NOT NULL DEFAULT '',
             author_edu_verified INTEGER NOT NULL DEFAULT 0,
             author_endorsed INTEGER NOT NULL DEFAULT 0,
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS blog_comments (
             id TEXT PRIMARY KEY,
             post_id TEXT NOT NULL,
             parent_comment_id TEXT,
             author_id TEXT NOT NULL,
             author_name TEXT NOT NULL,
             author_university TEXT NOT NULL DEFAULT '',
             author_edu_verified INTEGER NOT NULL DEFAULT 0,
             author_endorsed INTEGER NOT NULL DEFAULT 0,
             content TEXT NOT NULL,
             media_json TEXT NOT NULL DEFAULT '[]',
             created_at TEXT NOT NULL,
             FOREIGN KEY(post_id) REFERENCES blog_posts(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS blog_likes (
             post_id TEXT NOT NULL,
             user_id TEXT NOT NULL,
             PRIMARY KEY (post_id, user_id),
             FOREIGN KEY(post_id) REFERENCES blog_posts(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS blog_bookmarks (
             post_id TEXT NOT NULL,
             user_id TEXT NOT NULL,
             created_at TEXT NOT NULL,
             PRIMARY KEY (post_id, user_id),
             FOREIGN KEY(post_id) REFERENCES blog_posts(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS comment_likes (
             comment_id TEXT NOT NULL,
             user_id TEXT NOT NULL,
             PRIMARY KEY (comment_id, user_id)
         );
         CREATE TABLE IF NOT EXISTS community_notifications (
             id TEXT PRIMARY KEY,
             target_user_name TEXT NOT NULL,
             from_user_name TEXT NOT NULL,
             kind TEXT NOT NULL,
             title TEXT NOT NULL,
             content TEXT NOT NULL,
             ref_pool_id TEXT,
             ref_post_id TEXT,
             is_read INTEGER NOT NULL DEFAULT 0,
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS direct_messages (
             id TEXT PRIMARY KEY,
             peer_name TEXT NOT NULL,
             from_name TEXT NOT NULL,
             to_name TEXT NOT NULL,
             content TEXT NOT NULL,
             media_json TEXT NOT NULL DEFAULT '[]',
             is_read INTEGER NOT NULL DEFAULT 0,
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS view_history (
             kind TEXT NOT NULL,
             target_id TEXT NOT NULL,
             title TEXT NOT NULL,
             visited_at TEXT NOT NULL,
             PRIMARY KEY (kind, target_id)
         );
         CREATE TABLE IF NOT EXISTS university_themes (
             university TEXT PRIMARY KEY,
             mode TEXT NOT NULL DEFAULT 'emblem',
             image_path TEXT NOT NULL DEFAULT '',
             updated_at TEXT NOT NULL DEFAULT ''
         );
         CREATE TABLE IF NOT EXISTS university_theme_proposals (
             id TEXT PRIMARY KEY,
             university TEXT NOT NULL,
             proposer_id TEXT NOT NULL,
             proposer_name TEXT NOT NULL,
             target_mode TEXT NOT NULL DEFAULT 'custom_image',
             image_path TEXT NOT NULL DEFAULT '',
             description TEXT NOT NULL DEFAULT '',
             duration_hours INTEGER NOT NULL DEFAULT 72,
             created_at TEXT NOT NULL,
             expires_at TEXT NOT NULL,
             status TEXT NOT NULL DEFAULT 'active'
         );
         CREATE TABLE IF NOT EXISTS university_theme_votes (
             proposal_id TEXT NOT NULL,
             user_id TEXT NOT NULL,
             approve INTEGER NOT NULL,
             voted_at TEXT NOT NULL,
             PRIMARY KEY (proposal_id, user_id),
             FOREIGN KEY(proposal_id) REFERENCES university_theme_proposals(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS community_bookmarks (
             user_id TEXT NOT NULL,
             kind TEXT NOT NULL,
             target_id TEXT NOT NULL,
             title TEXT NOT NULL DEFAULT '',
             subtitle TEXT NOT NULL DEFAULT '',
             pool_id TEXT,
             created_at TEXT NOT NULL,
             PRIMARY KEY (user_id, kind, target_id)
         );
         CREATE TABLE IF NOT EXISTS discussion_group_meta (
             group_id TEXT PRIMARY KEY,
             group_name TEXT NOT NULL DEFAULT '',
             is_public INTEGER NOT NULL DEFAULT 0,
             owner_id TEXT NOT NULL DEFAULT '',
             member_count INTEGER NOT NULL DEFAULT 1,
             updated_at TEXT NOT NULL DEFAULT ''
         );
         CREATE TABLE IF NOT EXISTS discussion_paper_links (
             id TEXT PRIMARY KEY,
             group_id TEXT NOT NULL,
             paper_key TEXT NOT NULL,
             paper_title TEXT NOT NULL,
             paper_doi TEXT NOT NULL DEFAULT '',
             paper_sha256 TEXT NOT NULL DEFAULT '',
             pool_id TEXT,
             pool_paper_id TEXT,
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS community_prefs (
             key TEXT PRIMARY KEY,
             value TEXT NOT NULL DEFAULT ''
         );",
    )
    .map_err(|e| e.to_string())?;
    // Safe forward migrations for existing local DBs
    for sql in [
        "ALTER TABLE user_verification ADD COLUMN self_campus TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_verification ADD COLUMN academic_role TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_verification ADD COLUMN lab_name TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_verification ADD COLUMN location TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_verification ADD COLUMN website_url TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_verification ADD COLUMN github_url TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_verification ADD COLUMN scholar_url TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_verification ADD COLUMN orcid TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_verification ADD COLUMN public_email TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_verification ADD COLUMN bio TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_verification ADD COLUMN research_interests TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_verification ADD COLUMN profile_readme TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE public_pools ADD COLUMN tags TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE public_pools ADD COLUMN bg_image_path TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE public_pools ADD COLUMN announcement TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE pool_folders ADD COLUMN note TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE public_pool_papers ADD COLUMN folder_id TEXT",
        "ALTER TABLE public_pool_papers ADD COLUMN sha256 TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE public_pool_papers ADD COLUMN pdf_path TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE public_pool_papers ADD COLUMN contributor_role TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE public_pool_papers ADD COLUMN updated_at TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE pool_comments ADD COLUMN author_role TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE pool_comments ADD COLUMN media_json TEXT NOT NULL DEFAULT '[]'",
        "ALTER TABLE blog_posts ADD COLUMN folder_id TEXT",
        "ALTER TABLE blog_posts ADD COLUMN folder_name TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN ref_paper_title TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN summary TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN visibility TEXT NOT NULL DEFAULT 'public'",
        "ALTER TABLE blog_posts ADD COLUMN category TEXT NOT NULL DEFAULT 'normal'",
        "ALTER TABLE blog_posts ADD COLUMN expires_at TEXT",
        "ALTER TABLE blog_posts ADD COLUMN is_markdown INTEGER NOT NULL DEFAULT 1",
        "ALTER TABLE blog_posts ADD COLUMN attachments TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN author_role TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN version INTEGER NOT NULL DEFAULT 1",
        "ALTER TABLE blog_comments ADD COLUMN author_role TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_comments ADD COLUMN media_json TEXT NOT NULL DEFAULT '[]'",
        "ALTER TABLE university_themes ADD COLUMN emblem_path TEXT NOT NULL DEFAULT ''",
    ] {
        let _ = db.execute(sql, []);
    }
    // Migrate legacy blog_bookmarks into universal community_bookmarks once
    let _ = db.execute(
        "INSERT OR IGNORE INTO community_bookmarks(user_id, kind, target_id, title, subtitle, pool_id, created_at)
         SELECT b.user_id, 'blog', b.post_id, COALESCE(p.title, ''), COALESCE(p.author_name, ''), p.pool_id, b.created_at
         FROM blog_bookmarks b LEFT JOIN blog_posts p ON p.id = b.post_id",
        [],
    );
    Ok(())
}

fn normalize_paper_match_key(title: &str, doi: &str, sha256: &str) -> String {
    let s = sha256.trim().to_ascii_lowercase();
    if !s.is_empty() {
        return format!("sha:{s}");
    }
    let d = doi.trim().to_ascii_lowercase();
    if !d.is_empty() {
        return format!("doi:{d}");
    }
    let clean: String = title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    format!("title:{clean}")
}

/// Strict paper-discussion matcher (fixes D11):
/// 1. If both sides carry SHA-256 -> match iff equal (never fall back to title on mismatch).
/// 2. If both sides carry DOI -> match iff equal (case-insensitive, never fall back to title on mismatch).
/// 3. If `pool_paper_id` matches `paper.id` -> match.
/// 4. If both carry distinct `pool_paper_id` inside the same pool -> NO match unless SHA-256 or DOI matched above.
/// 5. Otherwise (no strong ID conflict AND at least one side lacks strong ID) -> fallback to normalized title.
fn paper_link_matches(link: &DiscussionPaperLink, paper: &PublicPoolPaper) -> bool {
    let l_sha = link.paper_sha256.trim().to_ascii_lowercase();
    let p_sha = paper.sha256.trim().to_ascii_lowercase();
    if !l_sha.is_empty() && !p_sha.is_empty() {
        return l_sha == p_sha;
    }

    let l_doi = link.paper_doi.trim().to_ascii_lowercase();
    let p_doi = paper.doi.trim().to_ascii_lowercase();
    if !l_doi.is_empty() && !p_doi.is_empty() {
        return l_doi == p_doi;
    }

    if let Some(l_pid) = link.pool_paper_id.as_deref().filter(|s| !s.trim().is_empty()) {
        if l_pid == paper.id {
            return true;
        }
        // Distinct paper rows in the same pool with no matching DOI/SHA -> do NOT collide by title!
        if link.pool_id.as_deref() == Some(paper.pool_id.as_str()) {
            return false;
        }
    }

    // If one side has a strong DOI/SHA and the other has a DIFFERENT strong ID (e.g. pool_paper_id or DOI),
    // do not match solely by title. Only allow title fallback when neither side has conflicting strong IDs.
    let link_has_strong = !l_sha.is_empty() || !l_doi.is_empty();
    let paper_has_strong = !p_sha.is_empty() || !p_doi.is_empty();
    if link_has_strong && paper_has_strong {
        return false;
    }

    let l_title: String = link
        .paper_title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    let p_title: String = paper
        .title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    !l_title.is_empty() && l_title == p_title
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cn_schools_typeahead_and_author_formatter_and_full_community_flow() {
        let hits = search_cn_schools("西安电子", 10);
        assert!(hits.iter().any(|(n, _)| *n == "西安电子科技大学"));
        let single_char = search_cn_schools("职", 10);
        assert!(!single_char.is_empty());

        assert_eq!(
            format_authors_first_and_corr("Alice Zhang; Bob Li*; Carol Wu"),
            "Alice Zhang, Bob Li (通讯)"
        );
        assert_eq!(
            format_authors_first_and_corr("Alice Zhang; Bob Li"),
            "Alice Zhang 等"
        );

        let dir = std::env::temp_dir().join(format!("foliolab_comm2_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");

        // Channel 1 + Channel 2 delete code
        st.edu_email_draft = "alice@mails.tsinghua.edu.cn".into();
        st.send_edu_code();
        let code = st.edu_pending_code.as_ref().unwrap().1.clone();
        st.edu_code_draft = code;
        st.verify_edu_code("u1");
        assert!(st.profile.edu_verified);

        st.endorse_max_uses_draft = 5;
        st.create_endorse_code("u1", "Alice");
        assert_eq!(st.endorse_codes.len(), 1);
        let c = st.endorse_codes[0].code.clone();
        st.delete_endorse_code(&c, "u1");
        assert!(st.endorse_codes.is_empty());

        // Pool + folder + paper + delete
        st.new_pool_title = "测试池".into();
        st.create_pool("u1", "Alice");
        let pid = st.pools[0].id.clone();
        st.create_pool_folder(&pid, None, "子目录A", "u1");
        assert_eq!(st.pool_folders.len(), 1);
        st.contribute_paper_to_pool(
            &pid,
            &crate::models::Paper {
                title: "Paper 1".into(),
                authors: "First Author; Corr Author*".into(),
                year: "2025".into(),
                journal: "IEEE TPAMI".into(),
                ..Default::default()
            },
            "u1",
            "Alice",
        );
        assert_eq!(st.pool_papers.len(), 1);
        let paper_id = st.pool_papers[0].id.clone();
        st.delete_pool_papers(&[paper_id], "u1");
        assert!(st.pool_papers.is_empty());

        // Unlinked blog post must have pool_id == None
        st.new_post_title = "普通博客".into();
        st.new_post_body = "内容".into();
        st.new_post_pool_id = None;
        st.publish_post("u1", "Alice");
        assert!(st.posts[0].pool_id.is_none());

        // Verification lock protection: second edu_email cannot silently overwrite while locked
        st.edu_email_draft = "bob@pku.edu.cn".into();
        st.send_edu_code();
        st.edu_code_draft = st.edu_pending_code.as_ref().unwrap().1.clone();
        st.verify_edu_code("u1");
        assert_eq!(st.profile.edu_university, "清华大学");

        // University timed theme vote + settlement
        assert!(st.can_vote_university_theme("清华大学"));
        assert!(!st.can_vote_university_theme("北京大学"));
        st.create_theme_proposal("清华大学", "emblem", "", "恢复标准校徽", 24, "u1", "Alice");
        assert_eq!(st.theme_proposals.len(), 1);
        let prop_id = st.theme_proposals[0].id.clone();
        st.force_settle_theme_proposal(&prop_id, "u1");
        assert_eq!(
            st.theme_for_university("清华大学").map(|t| t.mode.as_str()),
            Some("emblem")
        );

        // Journal cleaner strips legacy `;year;;doi` chunks
        assert_eq!(
            clean_pool_journal("2025 IEEE ISCAS;2025;;10.1109/ISCAS56072.2025.11043304"),
            "2025 IEEE ISCAS"
        );

        // Direct message
        st.dm_input_draft = "你好，讨论一下这篇论文".into();
        st.send_direct_message("Bob", "Alice", "u1");
        assert_eq!(st.direct_messages.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn v3_anti_spoofing_urgent_deadline_bookmarks_rename_and_discussions() {
        // 1. Canonical university validation & anti-spoofing
        assert_eq!(
            validate_university_name("西安电子科技大学", None).as_deref(),
            Ok("西安电子科技大学")
        );
        assert!(validate_university_name("西电", None).is_err());
        assert!(validate_university_name("西安电子科技大学1", None).is_err());
        assert!(validate_university_name("清华大学A", None).is_err());
        assert!(validate_university_name("北京大学2025", None).is_err());
        assert!(validate_university_name("西安电子科技大学_lab", None).is_err());

        let dir = std::env::temp_dir().join(format!("foliolab_comm3_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");
        st.db.as_ref().unwrap().execute("INSERT OR REPLACE INTO user_verification(user_id, endorsed, endorsed_university) VALUES('u1',1,'清华大学')",[]).unwrap();
        st.reload_local("u1");

        // 2. Urgent deadline cap (1d, 3d, 7d, custom <= 15d = 360h)
        st.new_post_deadline_preset = 0;
        assert_eq!(st.resolved_urgent_deadline_hours(), Ok(24));
        st.new_post_deadline_preset = 1;
        assert_eq!(st.resolved_urgent_deadline_hours(), Ok(72));
        st.new_post_deadline_preset = 2;
        assert_eq!(st.resolved_urgent_deadline_hours(), Ok(168));
        st.new_post_deadline_preset = 3;
        st.new_post_custom_deadline_is_days = true;
        st.new_post_custom_deadline_val = "15".into();
        assert_eq!(st.resolved_urgent_deadline_hours(), Ok(360));
        st.new_post_custom_deadline_val = "16".into();
        assert!(st.resolved_urgent_deadline_hours().is_err());

        // 3. Pool + subfolder blog linking + parent aggregation + rename cascade
        st.new_pool_title = "测试1".into();
        st.new_pool_discipline = "计算机".into();
        st.new_pool_tags = "视觉,多模态".into();
        st.create_pool("u1", "sh");
        let pid = st.pools[0].id.clone();
        st.create_pool_folder(&pid, None, "123", "u1");
        let fid = st.pool_folders[0].id.clone();
        st.new_post_title = "子目录精读".into();
        st.new_post_body = "正文".into();
        st.new_post_pool_id = Some(pid.clone());
        st.new_post_folder_id = Some(fid.clone());
        st.new_post_folder_name = "123".into();
        st.new_post_category = "reading".into();
        st.publish_post("u1", "sh");
        assert_eq!(st.blog_count_for_folder(&pid, &fid), 1);
        assert_eq!(st.blog_count_for_pool(&pid), 1);

        st.rename_user_records("u1", "施不食油饼").unwrap();
        assert_eq!(st.pools[0].owner_name, "施不食油饼");
        assert_eq!(st.posts[0].author_name, "施不食油饼");

        // 4. Universal bookmarks (pool / paper / blog)
        st.toggle_universal_bookmark("pool", &pid, "测试1", "计算机", Some(&pid), "u1");
        assert!(st.is_bookmarked("pool", &pid));
        st.toggle_universal_bookmark("paper", "p1", "Demo Paper", "2025", Some(&pid), "u1");
        assert!(st.is_bookmarked("paper", "p1"));

        // 5. Public vs Private discussion group paper linkage
        st.contribute_paper_to_pool(
            &pid,
            &crate::models::Paper {
                title: "Attention Is All You Need".into(),
                doi: "10.48550/arXiv.1706.03762".into(),
                ..Default::default()
            },
            "u1",
            "施不食油饼",
        );
        let paper = st.pool_papers[0].clone();
        st.sync_discussion_meta("g1", "Transformer精读组", "u1", 3);
        st.bind_paper_to_discussion(
            "g1",
            &paper.title,
            &paper.doi,
            &paper.sha256,
            Some(&pid),
            Some(&paper.id),
            "u1",
        );
        // Private by default -> not shown on public pool paper
        assert!(st.public_discussions_for_paper(&paper).is_empty());
        // Toggle Public -> surfaces on pool paper
        st.set_discussion_public("g1", "Transformer精读组", "u1", 3, true, "u1");
        assert_eq!(st.public_discussions_for_paper(&paper).len(), 1);

        // 6. Urgent post expiry auto-delete
        st.new_post_title = "加急求助".into();
        st.new_post_body = "急求代码".into();
        st.new_post_category = "urgent".into();
        st.new_post_deadline_preset = 0;
        st.publish_post("u1", "施不食油饼");
        let urgent_id = st.posts.iter().find(|p| p.category == "urgent").unwrap().id.clone();
        assert!(st.notifications.iter().any(|n| n.kind == "urgent"));
        if let Some(db) = &st.db {
            let past = (chrono::Utc::now() - chrono::Duration::hours(2)).to_rfc3339();
            let _ = db.execute("UPDATE blog_posts SET expires_at = ?1 WHERE id = ?2", params![past, urgent_id]);
        }
        st.reload_local("u1");
        st.poll_expired_urgent_posts("u1");
        assert!(!st.posts.iter().any(|p| p.id == urgent_id));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn qa_r2_t01_draft_save_write_lock_and_zero_row_preserves_state() {
        let dir = std::env::temp_dir().join(format!("foliolab_qa_t01_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");
        st.db
            .as_ref()
            .unwrap()
            .busy_timeout(Duration::from_millis(50))
            .unwrap();

        st.new_post_title = "初始草稿".into();
        st.new_post_body = "初始正文".into();
        st.new_post_visibility = "draft".into();
        let post_id = st.publish_post_checked("u1", "Alice").unwrap();
        assert_eq!(st.posts.len(), 1);

        // Open for edit, then hold a write lock on another connection
        let post = st.posts[0].clone();
        st.begin_edit_post(&post);
        st.new_post_body = "新增重要链接 https://example.com".into();

        let lock_conn = Connection::open(dir.join("community.sqlite3")).unwrap();
        lock_conn.execute_batch("BEGIN IMMEDIATE;").unwrap();

        let err = st.publish_post_checked("u1", "Alice").unwrap_err();
        assert!(!err.is_empty());
        assert!(!st.feedback.as_ref().unwrap().0, "must report failure under DB write lock");
        assert_eq!(st.editing_post_id.as_deref(), Some(post_id.as_str()));
        assert_eq!(st.new_post_body, "新增重要链接 https://example.com");

        // Release lock -> single retry updates ONLY original row (no duplicate!)
        lock_conn.execute_batch("ROLLBACK;").unwrap();
        let saved_id = st.publish_post_checked("u1", "Alice").unwrap();
        assert_eq!(saved_id, post_id);
        assert_eq!(st.posts.len(), 1);
        assert_eq!(st.posts[0].content_md, "新增重要链接 https://example.com");
        assert!(st.feedback.as_ref().unwrap().0);

        // 0-row target (row deleted externally) -> must fail cleanly & keep buffer intact
        let post = st.posts[0].clone();
        st.begin_edit_post(&post);
        st.new_post_body = "绝不能丢失的新内容".into();
        lock_conn
            .execute("DELETE FROM blog_posts WHERE id = ?1", [&post_id])
            .unwrap();
        assert!(st.publish_post_checked("u1", "Alice").is_err());
        assert!(!st.feedback.as_ref().unwrap().0);
        assert_eq!(st.editing_post_id.as_deref(), Some(post_id.as_str()));
        assert_eq!(st.new_post_body, "绝不能丢失的新内容");

        drop(lock_conn);
        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn qa_r2_t02_edit_preserves_attachments_and_explicit_clear_works() {
        let dir = std::env::temp_dir().join(format!("foliolab_qa_t02_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");

        st.new_post_title = "带附件草稿".into();
        st.new_post_body = "正文".into();
        st.new_post_visibility = "draft".into();
        st.new_post_attachments = vec!["qa.gif".into(), "a.pdf".into()];
        let post_id = st.publish_post_checked("u1", "Alice").unwrap();
        assert_eq!(st.posts[0].attachments, "qa.gif\na.pdf");

        // Legacy/unloaded edit path (attachments_loaded = false, empty vec) MUST preserve DB attachments
        st.editing_post_id = Some(post_id.clone());
        st.editing_post_base_version = Some(st.posts[0].version);
        st.editing_post_attachments_loaded = false;
        st.new_post_attachments.clear();
        st.new_post_title = "改标题不丢附件".into();
        st.new_post_body = "正文2".into();
        st.new_post_visibility = "draft".into();
        st.publish_post_checked("u1", "Alice").unwrap();
        assert_eq!(st.posts[0].attachments, "qa.gif\na.pdf");

        // Standard UI edit path loads attachments and keeps them
        let post = st.posts[0].clone();
        st.begin_edit_post(&post);
        assert_eq!(st.new_post_attachments, vec!["qa.gif", "a.pdf"]);
        st.new_post_body = "正文3".into();
        st.publish_post_checked("u1", "Alice").unwrap();
        assert_eq!(st.posts[0].attachments, "qa.gif\na.pdf");

        // Explicit clear after begin_edit_post removes attachments
        let post = st.posts[0].clone();
        st.begin_edit_post(&post);
        st.new_post_attachments.clear();
        st.publish_post_checked("u1", "Alice").unwrap();
        assert!(st.posts[0].attachments.is_empty());

        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn qa_r2_t04_discussion_public_toggle_fails_honestly_under_lock() {
        let dir = std::env::temp_dir().join(format!("foliolab_qa_t04_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");
        st.db
            .as_ref()
            .unwrap()
            .busy_timeout(Duration::from_millis(50))
            .unwrap();

        st.set_discussion_public_checked("g1", "讨论组A", "u1", 2, true, "u1")
            .unwrap();
        assert!(st.is_discussion_public("g1"));

        let lock_conn = Connection::open(dir.join("community.sqlite3")).unwrap();
        lock_conn.execute_batch("BEGIN IMMEDIATE;").unwrap();

        assert!(st
            .set_discussion_public_checked("g1", "讨论组A", "u1", 2, false, "u1")
            .is_err());
        assert!(!st.feedback.as_ref().unwrap().0, "must NOT falsely report success under lock");
        assert!(
            st.is_discussion_public("g1"),
            "UI state must revert to real DB value (true) on write failure"
        );

        lock_conn.execute_batch("ROLLBACK;").unwrap();
        st.set_discussion_public_checked("g1", "讨论组A", "u1", 2, false, "u1")
            .unwrap();
        assert!(st.feedback.as_ref().unwrap().0);
        assert!(!st.is_discussion_public("g1"));
        let db_val: i64 = lock_conn
            .query_row(
                "SELECT is_public FROM discussion_group_meta WHERE group_id = 'g1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(db_val, 0);

        drop(lock_conn);
        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn qa_r2_t05_rename_atomic_rollback_on_mid_failure() {
        let dir = std::env::temp_dir().join(format!("foliolab_qa_t05_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");

        // Verify University so endorse_codes & theme_proposals can be created
        st.edu_email_draft = "alice@mails.tsinghua.edu.cn".into();
        st.send_edu_code();
        st.edu_code_draft = st.edu_pending_code.as_ref().unwrap().1.clone();
        st.verify_edu_code("u1");

        // Seed all 7 tables for u1 with "OldName" + 1 pool for u2 with same display name "OldName"
        st.new_pool_title = "P1".into();
        st.create_pool("u1", "OldName");
        let pid = st.pools[0].id.clone();
        st.contribute_paper_to_pool(
            &pid,
            &crate::models::Paper {
                title: "PaperX".into(),
                ..Default::default()
            },
            "u1",
            "OldName",
        );
        st.pool_comment_draft = "pool hi".into();
        st.add_pool_comment(&pid, "u1", "OldName");
        st.new_post_title = "BlogX".into();
        st.new_post_body = "BodyX".into();
        let post_id = st.publish_post_checked("u1", "OldName").unwrap();
        st.new_comment_draft = "blog hi".into();
        st.post_comment(&post_id, "u1", "OldName");
        st.create_endorse_code("u1", "OldName");
        st.create_theme_proposal("清华大学", "emblem", "", "desc", 24, "u1", "OldName");
        st.new_pool_title = "OtherUserPool".into();
        st.create_pool("u2", "OldName");

        // Inject failure on 4th table (blog_posts) -> ALL 7 tables must roll back!
        st.db
            .as_ref()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER fail_blog_rename BEFORE UPDATE ON blog_posts
                 BEGIN SELECT RAISE(ABORT, 'inject_rename_fail'); END;",
            )
            .unwrap();
        assert!(st.rename_user_records("u1", "NewName").is_err());
        assert!(!st.feedback.as_ref().unwrap().0);

        let pool_owner: String = st
            .db
            .as_ref()
            .unwrap()
            .query_row(
                "SELECT owner_name FROM public_pools WHERE id = ?1",
                [&pid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pool_owner, "OldName", "public_pools must roll back completely");

        // Remove trigger -> retry updates ALL 7 tables for u1, leaving u2 untouched
        st.db
            .as_ref()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_blog_rename;")
            .unwrap();
        st.rename_user_records("u1", "NewName").unwrap();
        let db = st.db.as_ref().unwrap();
        for (sql, expected) in [
            ("SELECT owner_name FROM public_pools WHERE owner_id = 'u1'", "NewName"),
            ("SELECT contributor_name FROM public_pool_papers WHERE contributor_id = 'u1'", "NewName"),
            ("SELECT author_name FROM pool_comments WHERE author_id = 'u1'", "NewName"),
            ("SELECT author_name FROM blog_posts WHERE author_id = 'u1'", "NewName"),
            ("SELECT author_name FROM blog_comments WHERE author_id = 'u1'", "NewName"),
            ("SELECT creator_name FROM endorse_codes WHERE creator_user_id = 'u1'", "NewName"),
            ("SELECT proposer_name FROM university_theme_proposals WHERE proposer_id = 'u1'", "NewName"),
            ("SELECT owner_name FROM public_pools WHERE owner_id = 'u2'", "OldName"),
        ] {
            let val: String = db.query_row(sql, [], |r| r.get(0)).unwrap();
            assert_eq!(val, expected, "mismatch for query: {sql}");
        }

        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn qa_r2_t06_t07_urgent_expiry_revalidates_live_db_and_atomic_notifications() {
        let dir = std::env::temp_dir().join(format!("foliolab_qa_t06_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");
        st.db.as_ref().unwrap().execute("INSERT OR REPLACE INTO user_verification(user_id, endorsed, endorsed_university) VALUES('u1',1,'清华大学')",[]).unwrap();
        st.reload_local("u1");

        // Publish urgent post
        st.new_post_title = "加急帖1".into();
        st.new_post_body = "急需帮助".into();
        st.new_post_category = "urgent".into();
        st.new_post_deadline_preset = 0;
        let urgent_id = st.publish_post_checked("u1", "Alice").unwrap();
        assert_eq!(
            st.notifications
                .iter()
                .filter(|n| n.kind == "urgent" && n.ref_post_id.as_deref() == Some(urgent_id.as_str()))
                .count(),
            1
        );

        // Set expired in DB & reload so st.posts caches the expired timestamp
        let past = (chrono::Utc::now() - chrono::Duration::hours(2)).to_rfc3339();
        let conn2 = Connection::open(dir.join("community.sqlite3")).unwrap();
        conn2
            .execute(
                "UPDATE blog_posts SET expires_at = ?1 WHERE id = ?2",
                params![past, urgent_id],
            )
            .unwrap();
        st.reload_local("u1");

        // T06: Another connection extends deadline BEFORE st polls -> st MUST NOT delete the extended post!
        let future = "2099-01-01T00:00:00Z";
        conn2
            .execute(
                "UPDATE blog_posts SET expires_at = ?1, version = COALESCE(version, 1) + 1 WHERE id = ?2",
                params![future, urgent_id],
            )
            .unwrap();
        st.poll_expired_urgent_posts("u1");
        let count_after: i64 = conn2
            .query_row(
                "SELECT COUNT(*) FROM blog_posts WHERE id = ?1",
                [&urgent_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count_after, 1, "stale instance must never delete an extended urgent post");

        // T07a: Block DELETE FROM blog_posts -> urgent notification MUST NOT be deleted
        conn2
            .execute(
                "UPDATE blog_posts SET expires_at = ?1 WHERE id = ?2",
                params![past, urgent_id],
            )
            .unwrap();
        conn2
            .execute_batch(
                "CREATE TRIGGER fail_urgent_del BEFORE DELETE ON blog_posts
                 BEGIN SELECT RAISE(ABORT, 'block_del'); END;",
            )
            .unwrap();
        st.poll_expired_urgent_posts("u1");
        let notif_cnt: i64 = conn2
            .query_row(
                "SELECT COUNT(*) FROM community_notifications WHERE ref_post_id = ?1 AND kind = 'urgent'",
                [&urgent_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(notif_cnt, 1, "notification must stay if post delete rolled back");

        // Drop trigger + simulate cold-start open_store -> expired urgent post AND notification both auto-cleaned!
        conn2
            .execute_batch("DROP TRIGGER fail_urgent_del;")
            .unwrap();
        drop(st);
        let mut st_cold = CommunityState::open_store(&dir, "u1");
        assert!(!st_cold.posts.iter().any(|p| p.id == urgent_id));
        assert!(!st_cold
            .notifications
            .iter()
            .any(|n| n.kind == "urgent" && n.ref_post_id.as_deref() == Some(urgent_id.as_str())));

        // T07b: Block INSERT INTO blog_posts -> publishing urgent post creates ZERO orphan notifications
        conn2
            .execute_batch(
                "CREATE TRIGGER fail_urgent_ins BEFORE INSERT ON blog_posts
                 BEGIN SELECT RAISE(ABORT, 'block_ins'); END;",
            )
            .unwrap();
        st_cold.new_post_title = "孤儿检测".into();
        st_cold.new_post_body = "不应生成孤儿通知".into();
        st_cold.new_post_category = "urgent".into();
        st_cold.new_post_deadline_preset = 0;
        assert!(st_cold.publish_post_checked("u1", "Alice").is_err());
        assert!(!st_cold.feedback.as_ref().unwrap().0);
        let orphan_cnt: i64 = conn2
            .query_row(
                "SELECT COUNT(*) FROM community_notifications WHERE kind = 'urgent'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(orphan_cnt, 0, "failed publish must create zero orphan urgent notifications");

        drop(conn2);
        drop(st_cold);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn qa_r2_t09_optimistic_concurrency_detects_conflict_and_preserves_both() {
        let dir = std::env::temp_dir().join(format!("foliolab_qa_t09_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st_a = CommunityState::open_store(&dir, "u1");
        st_a.new_post_title = "协作草稿".into();
        st_a.new_post_body = "v1内容".into();
        st_a.new_post_visibility = "draft".into();
        let post_id = st_a.publish_post_checked("u1", "Alice").unwrap();

        let mut st_b = CommunityState::open_store(&dir, "u1");
        let p_a = st_a.posts[0].clone();
        let p_b = st_b.posts[0].clone();
        st_a.begin_edit_post(&p_a);
        st_b.begin_edit_post(&p_b);

        // Instance A saves first -> succeeds (v2)
        st_a.new_post_body = "实例A保存的正文".into();
        st_a.publish_post_checked("u1", "Alice").unwrap();
        assert_eq!(st_a.posts[0].version, 2);

        // Instance B saves stale v1 -> conflict detected, DB keeps A, B retains B + conflict payload
        st_b.new_post_body = "实例B编辑的正文".into();
        assert!(st_b.publish_post_checked("u1", "Alice").is_err());
        assert!(!st_b.feedback.as_ref().unwrap().0);
        assert_eq!(st_b.new_post_body, "实例B编辑的正文");
        let (r_ver, _, r_body) = st_b.editing_post_conflict.clone().expect("conflict payload");
        assert_eq!(r_ver, 2);
        assert_eq!(r_body, "实例A保存的正文");

        // Resolve conflict by merging both & bumping base version to 2 -> updates to v3 without duplicating!
        st_b.new_post_body = format!("{r_body}\n{}", st_b.new_post_body);
        st_b.editing_post_base_version = Some(r_ver);
        st_b.editing_post_conflict = None;
        let saved_id = st_b.publish_post_checked("u1", "Alice").unwrap();
        assert_eq!(saved_id, post_id);
        assert_eq!(st_b.posts.len(), 1);
        assert_eq!(st_b.posts[0].version, 3);
        assert!(st_b.posts[0].content_md.contains("实例A保存的正文"));
        assert!(st_b.posts[0].content_md.contains("实例B编辑的正文"));

        drop(st_a);
        drop(st_b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn qa_r2_t10_delete_folder_migrates_blogs_and_rejects_stale_folder_save() {
        let dir = std::env::temp_dir().join(format!("foliolab_qa_t10_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");
        st.db.as_ref().unwrap().execute("INSERT OR REPLACE INTO user_verification(user_id, endorsed, endorsed_university) VALUES('u1',1,'清华大学')",[]).unwrap();
        st.reload_local("u1");

        st.new_pool_title = "目录迁移池".into();
        st.create_pool("u1", "Alice");
        let pid = st.pools[0].id.clone();
        st.create_pool_folder(&pid, None, "父目录", "u1");
        let parent_id = st.pool_folders[0].id.clone();
        st.create_pool_folder(&pid, Some(parent_id.clone()), "子目录", "u1");
        let child_id = st
            .pool_folders
            .iter()
            .find(|f| f.name == "子目录")
            .unwrap()
            .id
            .clone();

        // Publish 1 public blog + 1 draft blog linked to child folder
        for (title, vis) in [("公开子目录帖", "public"), ("草稿子目录帖", "draft")] {
            st.new_post_title = title.into();
            st.new_post_body = "正文".into();
            st.new_post_visibility = vis.into();
            st.new_post_pool_id = Some(pid.clone());
            st.new_post_folder_id = Some(child_id.clone());
            st.publish_post_checked("u1", "Alice").unwrap();
        }
        assert_eq!(st.blog_count_for_folder(&pid, &parent_id), 1);

        // Delete parent folder -> recursive cleanup migrates BOTH blogs to root with ZERO dangling folder_id
        st.delete_pool_folder(&parent_id, "u1");
        assert!(st.pool_folders.is_empty());
        assert!(st.posts.iter().all(|p| p.folder_id.is_none() && p.folder_name.is_empty()));
        assert_eq!(st.blog_count_for_pool(&pid), 1);

        // Attempting to publish with stale deleted folder_id -> rejected cleanly, draft kept!
        st.new_post_title = "过期目录帖".into();
        st.new_post_body = "正文保留".into();
        st.new_post_pool_id = Some(pid.clone());
        st.new_post_folder_id = Some(child_id.clone());
        assert!(st.publish_post_checked("u1", "Alice").is_err());
        assert!(!st.feedback.as_ref().unwrap().0);
        assert_eq!(st.new_post_body, "正文保留");

        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn qa_r2_t11_t13_r16_strict_paper_matching_local_time_and_independent_settings() {
        let dir = std::env::temp_dir().join(format!("foliolab_qa_t11_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");
        st.db.as_ref().unwrap().execute("INSERT OR REPLACE INTO user_verification(user_id, endorsed, endorsed_university) VALUES('u1',1,'清华大学')",[]).unwrap();
        st.reload_local("u1");

        // T11: Two same-title papers with DIFFERENT DOIs must NEVER collide
        st.new_pool_title = "DOI校验池".into();
        st.create_pool("u1", "Alice");
        let pid = st.pools[0].id.clone();
        st.contribute_paper_to_pool(
            &pid,
            &crate::models::Paper {
                title: "Same Paper Title".into(),
                doi: "10.1000/PAPER.A".into(),
                ..Default::default()
            },
            "u1",
            "Alice",
        );
        st.contribute_paper_to_pool(
            &pid,
            &crate::models::Paper {
                title: "Same Paper Title".into(),
                doi: "10.1000/PAPER.B".into(),
                ..Default::default()
            },
            "u1",
            "Alice",
        );
        let paper_a = st
            .pool_papers
            .iter()
            .find(|p| p.doi == "10.1000/PAPER.A")
            .unwrap()
            .clone();
        let paper_b = st
            .pool_papers
            .iter()
            .find(|p| p.doi == "10.1000/PAPER.B")
            .unwrap()
            .clone();
        st.set_discussion_public_checked("g_a", "A组", "u1", 2, true, "u1")
            .unwrap();
        st.bind_paper_to_discussion(
            "g_a",
            &paper_a.title,
            "10.1000/paper.a", // lowercase to test case-insensitive DOI match
            "",
            Some(&pid),
            Some(&paper_a.id),
            "u1",
        );
        assert_eq!(st.public_discussions_for_paper(&paper_a).len(), 1);
        assert!(
            st.public_discussions_for_paper(&paper_b).is_empty(),
            "same-title paper with different DOI must NOT inherit another paper's discussion group"
        );

        // T13: Local timezone conversion (never raw UTC slice)
        let utc_iso = "2026-12-30T17:34:00Z";
        let expected_local = chrono::DateTime::parse_from_rfc3339(utc_iso)
            .unwrap()
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string();
        assert_eq!(format_short_time(utc_iso), expected_local);

        // R16: Concurrent per-key message settings never clobber each other
        let mut st2 = CommunityState::open_store(&dir, "u1");
        st.msg_settings.notify_reply = false;
        st.save_message_setting_key("msg_notify_reply", false)
            .unwrap();
        st2.msg_settings.notify_urgent_broadcast = false;
        st2.save_message_setting_key("msg_notify_urgent_broadcast", false)
            .unwrap();

        let st3 = CommunityState::open_store(&dir, "u1");
        assert!(!st3.msg_settings.notify_reply);
        assert!(!st3.msg_settings.notify_urgent_broadcast);
        assert!(st3.msg_settings.notify_mention);

        drop(st);
        drop(st2);
        drop(st3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn qa_r3_d10_delete_pool_rejects_stale_new_and_edit_and_allows_single_reselect_save() {
        let dir = std::env::temp_dir().join(format!("foliolab_qa_r3_d10_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st_main = CommunityState::open_store(&dir, "u1");
        st_main.db.as_ref().unwrap().execute("INSERT OR REPLACE INTO user_verification(user_id, endorsed, endorsed_university) VALUES('u1',1,'清华大学')",[]).unwrap();
        st_main.reload_local("u1");

        st_main.new_pool_title = "待删文库".into();
        st_main.create_pool("u1", "Alice");
        let pool_del = st_main.pools[0].id.clone();
        st_main.new_pool_title = "保留文库".into();
        st_main.create_pool("u1", "Alice");
        let pool_keep = st_main
            .pools
            .iter()
            .find(|p| p.title == "保留文库")
            .unwrap()
            .id
            .clone();

        // Publish a post bound directly to pool_del (folder_id = None!)
        st_main.new_post_title = "库根博客".into();
        st_main.new_post_body = "原始内容".into();
        st_main.new_post_pool_id = Some(pool_del.clone());
        st_main.new_post_folder_id = None;
        let post_id = st_main.publish_post_checked("u1", "Alice").unwrap();

        // Open stale instance caching post at v1 + pool_del
        let mut st_old = CommunityState::open_store(&dir, "u1");
        let cached_post = st_old
            .posts
            .iter()
            .find(|p| p.id == post_id)
            .unwrap()
            .clone();
        assert_eq!(cached_post.version, 1);

        // Main instance deletes pool_del -> post unbound AND version incremented to 2
        st_main.delete_pool(&pool_del, "u1");
        let after_del = st_main
            .posts
            .iter()
            .find(|p| p.id == post_id)
            .unwrap();
        assert!(after_del.pool_id.is_none());
        assert!(after_del.folder_id.is_none());
        assert_eq!(after_del.version, 2);

        // 1. Stale instance attempts NEW post pointing at deleted pool_del (folder_id = None) -> REJECTED!
        st_old.new_post_title = "在途新建".into();
        st_old.new_post_body = "新建正文不丢失".into();
        st_old.new_post_pool_id = Some(pool_del.clone());
        st_old.new_post_folder_id = None;
        assert!(st_old.publish_post_checked("u1", "Alice").is_err());
        assert!(!st_old.feedback.as_ref().unwrap().0);
        assert_eq!(st_old.new_post_title, "在途新建");
        assert_eq!(st_old.new_post_body, "新建正文不丢失");
        // Re-select valid pool_keep -> succeeds in ONE click
        st_old.new_post_pool_id = Some(pool_keep.clone());
        let new_id = st_old.publish_post_checked("u1", "Alice").unwrap();
        assert_ne!(new_id, post_id);

        // 2. Stale instance edits cached_post (v1) still pointing at deleted pool_del -> REJECTED!
        st_old.begin_edit_post(&cached_post);
        st_old.new_post_body = "编辑正文不丢失".into();
        assert!(st_old.publish_post_checked("u1", "Alice").is_err());
        assert!(!st_old.feedback.as_ref().unwrap().0);
        assert_eq!(st_old.editing_post_id.as_deref(), Some(post_id.as_str()));
        assert_eq!(st_old.new_post_body, "编辑正文不丢失");

        // Re-select pool_keep -> succeeds in ONE click, updates original row to v3 without duplicates
        st_old.new_post_pool_id = Some(pool_keep.clone());
        let saved_id = st_old.publish_post_checked("u1", "Alice").unwrap();
        assert_eq!(saved_id, post_id);
        let updated = st_old.posts.iter().find(|p| p.id == post_id).unwrap();
        assert_eq!(updated.version, 3);
        assert_eq!(updated.pool_id.as_deref(), Some(pool_keep.as_str()));
        assert_eq!(updated.content_md, "编辑正文不丢失");

        // 3. Reopen cleanly and verify ZERO dangling pool_id or folder_id rows in SQLite
        let st_reopen = CommunityState::open_store(&dir, "u1");
        let dangling: i64 = st_reopen
            .db
            .as_ref()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM blog_posts
                 WHERE (pool_id IS NOT NULL AND pool_id NOT IN (SELECT id FROM public_pools))
                    OR (folder_id IS NOT NULL AND folder_id NOT IN (SELECT id FROM pool_folders))",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dangling, 0, "must have ZERO dangling pool or folder references after reopen");
        assert_eq!(st_reopen.posts.len(), 2);

        drop(st_main);
        drop(st_old);
        drop(st_reopen);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn qa_r3_d14_message_setting_lock_reports_failure_reverts_and_retries_cleanly() {
        let dir = std::env::temp_dir().join(format!("foliolab_qa_r3_d14_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");
        st.db
            .as_ref()
            .unwrap()
            .busy_timeout(Duration::from_millis(50))
            .unwrap();
        assert!(st.msg_settings.notify_urgent_broadcast);

        // Hold SQLite write lock -> disabling urgent broadcast MUST fail, report error, and revert UI bool!
        let lock_conn = Connection::open(dir.join("community.sqlite3")).unwrap();
        lock_conn.execute_batch("BEGIN IMMEDIATE;").unwrap();

        st.msg_settings.notify_urgent_broadcast = false;
        assert!(st
            .save_message_setting_key("msg_notify_urgent_broadcast", false)
            .is_err());
        assert!(!st.feedback.as_ref().unwrap().0);
        assert!(
            st.msg_settings.notify_urgent_broadcast,
            "failed toggle under lock must revert in-memory switch to persisted value (true)"
        );

        // Release lock -> retry succeeds, persists false, and survives concurrent other-key write & reopen
        lock_conn.execute_batch("ROLLBACK;").unwrap();
        st.save_message_setting_key("msg_notify_urgent_broadcast", false)
            .unwrap();
        assert!(st.feedback.as_ref().unwrap().0);
        assert!(!st.msg_settings.notify_urgent_broadcast);

        let mut st_other = CommunityState::open_store(&dir, "u1");
        st_other
            .save_message_setting_key("msg_notify_reply", false)
            .unwrap();

        let st_reopen = CommunityState::open_store(&dir, "u1");
        assert!(!st_reopen.msg_settings.notify_urgent_broadcast);
        assert!(!st_reopen.msg_settings.notify_reply);
        assert!(st_reopen.msg_settings.notify_mention);

        drop(lock_conn);
        drop(st);
        drop(st_other);
        drop(st_reopen);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crop_uv_supports_zoom_and_pan_on_square_and_wide_images() {
        // Even on a 1:1 image in a 1:1 crop frame, zooming 2x unlocks full X and Y panning!
        let (uv, fx, fy) = compute_crop_uv(
            egui::vec2(1000.0, 1000.0),
            egui::vec2(200.0, 200.0),
            2.0,
            0.25,
            0.75,
        );
        assert!((uv.width() - 0.5).abs() < 1e-4);
        assert!((uv.height() - 0.5).abs() < 1e-4);
        assert!((fx - 0.25).abs() < 1e-4);
        assert!((fy - 0.75).abs() < 1e-4);
        assert!((uv.min.x - 0.0).abs() < 1e-4);
        assert!((uv.max.y - 1.0).abs() < 1e-4);

        // Adversarial inputs (NaN / Inf / 0 / extreme aspect ratios) must stay finite and bounded
        for (src, crop, z, x, y) in [
            (egui::vec2(0.0, 0.0), egui::vec2(0.0, 0.0), f32::NAN, f32::NAN, f32::INFINITY),
            (egui::vec2(1.0, 1.0), egui::vec2(360.0, 100.0), 99.0, -5.0, 5.0),
            (egui::vec2(2000.0, 40.0), egui::vec2(100.0, 100.0), 1.0, 0.0, 1.0),
            (egui::vec2(40.0, 2000.0), egui::vec2(360.0, 100.0), 2.5, 1.0, 0.0),
        ] {
            let (u, rx, ry) = compute_crop_uv(src, crop, z, x, y);
            assert!(u.min.x.is_finite() && u.min.y.is_finite());
            assert!(u.max.x.is_finite() && u.max.y.is_finite());
            assert!(u.min.x >= 0.0 && u.max.x <= 1.0 + 1e-5);
            assert!(u.min.y >= 0.0 && u.max.y <= 1.0 + 1e-5);
            assert!(rx.is_finite() && ry.is_finite());
        }

        // D06 regression: extreme aspect ratio strips must preserve target ratio (no 0.01 UV distortion)
        for (src_w, src_h, aspect) in [
            (8000.0_f32, 40.0_f32, 1.0_f32),
            (8000.0_f32, 40.0_f32, 3.6_f32),
            (40.0_f32, 8000.0_f32, 1.0_f32),
            (1.0_f32, 8192.0_f32, 1.0_f32),
        ] {
            for z in [1.0_f32, 4.0_f32] {
                let (u, _, _) = compute_crop_uv(
                    egui::vec2(src_w, src_h),
                    egui::vec2(aspect * 100.0, 100.0),
                    z,
                    0.5,
                    0.5,
                );
                let px_w = (u.width() * src_w).round().max(1.0);
                let px_h = (u.height() * src_h).round().max(1.0);
                if src_w >= 4.0 && src_h >= 4.0 {
                    let got_ratio = px_w / px_h;
                    assert!(
                        (got_ratio - aspect).abs() <= 0.15,
                        "aspect mismatch for {src_w}x{src_h} @ zoom {z} target {aspect}: got {px_w}x{px_h} ({got_ratio})"
                    );
                } else {
                    // 1x8192 can be at most 1x1 at 1:1
                    assert!(px_w <= 1.0 && px_h <= 2.0, "1x8192 crop leaked: {px_w}x{px_h}");
                }
            }
        }

        // Actual 1x1 image cropping must never panic
        let dir = std::env::temp_dir().join(format!("foliolab_crop_1x1_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("tiny.png");
        image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 0, 0, 255]))
            .save(&src)
            .unwrap();
        let out = CommunityState::crop_image_file(
            src.to_str().unwrap(),
            f32::NAN,
            f32::NAN,
            f32::NAN,
            f32::INFINITY,
            512,
        )
        .expect("1x1 crop with NaN params should succeed");
        assert!(Path::new(&out).is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn guest_drafts_start_clean_and_clearing_role_persists_across_reloads() {
        let dir = std::env::temp_dir().join(format!("foliolab_role_iso_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");
        // Save affiliation & role "学生" for u1
        st.self_uni_draft = "西安电子科技大学".into();
        st.self_dept_draft = "集成电路学部".into();
        st.self_campus_draft = "长安区".into();
        st.academic_role_draft = "学生".into();
        st.save_self_affiliation("u1");
        assert_eq!(st.profile.academic_role, "学生");

        // Explicitly switch role back to "" ("不显示") -> reload must NOT revert it to "学生"
        st.academic_role_draft.clear();
        st.reload_local("u1");
        assert!(
            st.academic_role_draft.is_empty(),
            "reload_local must not overwrite explicitly cleared role back to old value"
        );
        st.save_self_affiliation("u1");
        assert!(st.profile.academic_role.is_empty());

        // Switching to a fresh unverified guest user must NOT leak u1's affiliation or role
        st.profile_drafts_loaded_for = None;
        st.reload_local("guest_2");
        assert!(st.self_uni_draft.is_empty());
        assert!(st.self_dept_draft.is_empty());
        assert!(st.self_campus_draft.is_empty());
        assert!(st.academic_role_draft.is_empty());

        // Even reopening store for unverified u1 must keep guest affiliation form clean by default
        drop(st);
        let st2 = CommunityState::open_store(&dir, "u1");
        assert!(st2.self_uni_draft.is_empty());
        assert!(st2.self_dept_draft.is_empty());
        assert!(st2.self_campus_draft.is_empty());
        drop(st2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn normal_pool_background_permissions_and_default_role_empty() {
        let dir = std::env::temp_dir().join(format!("foliolab_pool_bg_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u_owner");
        // Default academic role must be empty ("不显示")
        assert!(st.profile.academic_role.is_empty());
        assert!(st.academic_role_draft.is_empty());
        // Verify u_owner so they can create a normal pool
        st.db.as_ref().unwrap().execute(
            "INSERT OR REPLACE INTO user_verification(user_id, endorsed, endorsed_university) VALUES('u_owner',1,'清华大学')",
            [],
        ).unwrap();
        st.reload_local("u_owner");
        st.new_pool_title = "普通公开文库".into();
        st.new_pool_bind_uni = false;
        st.new_pool_campus_only = false;
        st.create_pool("u_owner", "Owner");
        let pool = st.pools.first().cloned().expect("normal pool created");
        assert!(pool.university.is_empty());
        // Owner can edit normal pool background; other non-admin user cannot; dev admin can!
        assert!(st.can_edit_pool_background(&pool, "u_owner"));
        assert!(!st.can_edit_pool_background(&pool, "u_other"));
        st.is_dev_admin = true;
        assert!(st.can_edit_pool_background(&pool, "u_other"));
        st.is_dev_admin = false;
        st.set_pool_background(&pool.id, "C:/tmp/bg.png", "u_owner");
        assert_eq!(st.pools[0].bg_image_path, "C:/tmp/bg.png");
        // D07 regression: SQLite write failure (query_only=ON) must report failure and keep old value
        st.db
            .as_ref()
            .unwrap()
            .execute_batch("PRAGMA query_only = ON;")
            .unwrap();
        assert!(!st.set_pool_background(&pool.id, "C:/tmp/blocked.png", "u_owner"));
        assert!(matches!(st.feedback, Some((false, _))));
        assert_eq!(st.pools[0].bg_image_path, "C:/tmp/bg.png");
        st.db
            .as_ref()
            .unwrap()
            .execute_batch("PRAGMA query_only = OFF;")
            .unwrap();
        assert!(st.set_pool_background(&pool.id, "", "u_owner"));
        assert!(st.pools[0].bg_image_path.is_empty());
        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn late_file_pick_from_previous_account_never_overwrites_new_account_readme() {
        let dir = std::env::temp_dir().join(format!("foliolab_d03_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let readme_a = dir.join("user_a_readme.md");
        std::fs::write(&readme_a, "# Secret User A README").unwrap();

        let mut st = CommunityState::open_store(&dir, "user_a");
        st.profile_tab = ProfileTab::Edit;
        let epoch_a = st.session_epoch;
        let (tx, rx) = mpsc::channel();
        st.file_pick_rx = Some(rx);
        st.file_picking = true;

        // Switch to user_b BEFORE user_a's late picker delivers!
        st.reset_for_account_switch("user_b");
        st.profile_tab = ProfileTab::Edit;
        // Even if a late channel somehow survived or was re-attached with user_a's epoch, poll rejects it
        let _ = tx.send(FilePickResult {
            target: FilePickTarget::LocalReadme,
            owner_user_id: "user_a".into(),
            session_epoch: epoch_a,
            paths: vec![readme_a.clone()],
        });
        let ctx = egui::Context::default();
        st.poll_file_pick(&ctx, "user_b");
        assert!(
            st.profile_readme_draft.is_empty(),
            "User B's README must NEVER be overwritten by User A's late picker"
        );

        // Also test delivering directly on a surviving receiver with mismatched owner/epoch
        let (tx2, rx2) = mpsc::channel();
        st.file_pick_rx = Some(rx2);
        st.file_picking = true;
        let _ = tx2.send(FilePickResult {
            target: FilePickTarget::LocalReadme,
            owner_user_id: "user_a".into(),
            session_epoch: epoch_a,
            paths: vec![readme_a],
        });
        st.poll_file_pick(&ctx, "user_b");
        assert!(st.profile_readme_draft.is_empty());

        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn svg_rasterizes_to_hidpi_premultiplied_rgba() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#2b5b84"/></svg>"##;
        let ([w, h], rgba) = rasterize_svg_bytes(svg).expect("svg should rasterize");
        assert_eq!((w, h), (80, 40));
        assert_eq!(rgba.len(), w * h * 4);
        let opaque = rgba.chunks_exact(4).filter(|px| px[3] == 255).count();
        assert!(opaque > 0);
    }

    #[test]
    fn attachment_copy_only_accepts_supported_image_formats() {
        let dir = std::env::temp_dir().join(format!("foliolab_attach_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("sample.png");
        std::fs::write(&png, b"fake png bytes").unwrap();
        let out_dir = dir.join("copied");
        let copied = copy_attachment(&png, &out_dir).expect("png copied");
        assert!(Path::new(&copied).is_file());
        let txt = dir.join("note.txt");
        std::fs::write(&txt, b"text").unwrap();
        assert!(copy_attachment(&txt, &out_dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn guest_cannot_submit_or_lose_text(){
        let dir=std::env::temp_dir().join(Uuid::new_v4().to_string());
        let mut st=CommunityState::open_store(&dir,"guest");
        st.pool_comment_draft="保留文字".into();
        st.add_pool_comment("p","guest","shiscool");
        assert_eq!(st.pool_comment_draft,"保留文字");
        assert!(!st.submit_post_comment("post","guest","shiscool","test",&[],None,None));
        st.new_post_title="guest post".into();
        st.new_post_body="content".into();
        st.new_post_visibility="public".into();
        assert!(st.publish_post_checked("guest","shiscool").is_err());
        assert_eq!(st.new_post_body,"content");
        drop(st);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cover_uv_crops_without_distortion() {
        let uv = cover_uv(egui::vec2(100.0, 50.0), egui::vec2(200.0, 200.0));
        assert!((uv.width() - 1.0).abs() < 1e-4);
        assert!((uv.height() - 0.5).abs() < 1e-4);
        assert!((uv.center().x - 0.5).abs() < 1e-4);
        assert!((uv.center().y - 0.5).abs() < 1e-4);
    }

    #[test]
    fn university_pool_permissions_block_guests_and_non_members() {
        let dir = std::env::temp_dir().join(format!("foliolab_perm_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u_xd");
        st.db.as_ref().unwrap().execute(
            "INSERT OR REPLACE INTO user_verification(user_id, edu_verified, edu_university) VALUES('u_xd', 1, '西安电子科技大学')",
            [],
        ).unwrap();
        st.reload_local("u_xd");
        st.new_pool_title = "西电文库".into();
        st.new_pool_bind_uni = true;
        st.create_pool("u_xd", "Alice");
        let uni_pool = st.pools.iter().find(|p| p.title == "西电文库").cloned().unwrap();
        assert_eq!(uni_pool.university, "西安电子科技大学");
        assert!(st.can_contribute_to_pool(&uni_pool));

        st.new_pool_title = "普通文库".into();
        st.new_pool_bind_uni = false;
        st.create_pool("u_xd", "Alice");
        let normal_pool = st.pools.iter().find(|p| p.title == "普通文库").cloned().unwrap();
        assert!(normal_pool.university.is_empty());

        // Guest user cannot contribute to either pool
        st.reload_local("guest_user");
        assert!(st.is_guest_readonly());
        assert!(!st.can_contribute_to_pool(&uni_pool));
        assert!(!st.can_contribute_to_pool(&normal_pool));
        st.create_pool_folder(&uni_pool.id, None, "非法目录", "guest_user");
        assert!(st.all_pool_folders.iter().all(|f| f.name != "非法目录"));

        // Verified user from another university cannot contribute to 西电文库, but can contribute to 普通文库
        st.db.as_ref().unwrap().execute(
            "INSERT OR REPLACE INTO user_verification(user_id, edu_verified, edu_university) VALUES('u_thu', 1, '清华大学')",
            [],
        ).unwrap();
        st.reload_local("u_thu");
        assert!(!st.can_contribute_to_pool(&uni_pool));
        assert!(st.can_contribute_to_pool(&normal_pool));
        st.create_pool_folder(&uni_pool.id, None, "跨校非法目录", "u_thu");
        assert!(st.all_pool_folders.iter().all(|f| f.name != "跨校非法目录"));
        st.create_pool_folder(&normal_pool.id, None, "普通合法目录", "u_thu");
        assert!(st.all_pool_folders.iter().any(|f| f.name == "普通合法目录"));

        // Developer admin can contribute to any pool
        st.is_dev_admin = true;
        assert!(st.can_contribute_to_pool(&uni_pool));

        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn qa_r6_d28_d29_d30_d31_d32_regression() {
        let dir = std::env::temp_dir().join(format!("foliolab_r6_reg_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");
        st.db.as_ref().unwrap().execute(
            "INSERT OR REPLACE INTO user_verification(user_id, edu_verified, edu_university) VALUES('u1', 1, '清华大学')",
            [],
        ).unwrap();
        st.reload_local("u1");

        // Create two pools A and B
        st.new_pool_title = "PoolA".into();
        st.create_pool("u1", "Alice");
        let pool_a = st.selected_pool_id.clone().unwrap();
        st.new_pool_title = "PoolB".into();
        st.create_pool("u1", "Alice");
        let pool_b = st.selected_pool_id.clone().unwrap();

        // D30: Pool comment drafts & attachments are isolated per (user_id, pool_id)
        st.load_pool_comments(&pool_a, "u1");
        st.pool_comment_draft = "only-A".into();
        st.pool_comment_media = vec!["fake_a.png".into()];
        st.load_pool_comments(&pool_b, "u1");
        assert!(st.pool_comment_draft.is_empty());
        assert!(st.pool_comment_media.is_empty());
        st.add_pool_comment(&pool_b, "u1", "Alice");
        assert!(st.read_pool_comments(&pool_b, "u1").is_empty());
        st.load_pool_comments(&pool_a, "u1");
        assert_eq!(st.pool_comment_draft, "only-A");
        assert_eq!(st.pool_comment_media, vec!["fake_a.png".to_owned()]);

        // D28 & D29: Folder migration validates target in same transaction & reports truthful feedback
        st.selected_pool_id = Some(pool_a.clone());
        st.create_pool_folder(&pool_a, None, "Parent", "u1");
        let parent_id = st.pool_folders.iter().find(|f| f.name == "Parent").unwrap().id.clone();
        st.create_pool_folder(&pool_a, None, "Target", "u1");
        let target_id = st.pool_folders.iter().find(|f| f.name == "Target").unwrap().id.clone();
        st.db.as_ref().unwrap().execute(
            "INSERT INTO public_pool_papers(id, pool_id, folder_id, title, authors, year, journal, doi, pdf_path, sha256, contributor_id, contributor_name, created_at)
             VALUES('p1', ?1, ?2, 'Paper 1', 'A', '2026', 'J', '', '', '', 'u1', 'Alice', '2026-01-01T00:00:00Z')",
            params![&pool_a, &parent_id],
        ).unwrap();
        // Attempt migration to a deleted/non-existent target -> MUST roll back with zero dangling refs!
        st.delete_pool_folder_with_action(&parent_id, "u1", false, Some("missing_target"));
        assert_eq!(st.feedback.as_ref().map(|(ok, _)| *ok), Some(false));
        let paper_folder: Option<String> = st.db.as_ref().unwrap().query_row(
            "SELECT folder_id FROM public_pool_papers WHERE id = 'p1'", [], |r| r.get(0)
        ).unwrap();
        assert_eq!(paper_folder.as_deref(), Some(parent_id.as_str()));
        // Migrate to real Target -> succeeds and mentions Target (not root!)
        st.delete_pool_folder_with_action(&parent_id, "u1", false, Some(&target_id));
        let (ok, msg) = st.feedback.as_ref().unwrap();
        assert!(*ok);
        assert!(msg.contains("Target"), "unexpected feedback: {msg}");
        // Permanently delete Target with paper -> succeeds and mentions 永久删除 (not root!)
        st.delete_pool_folder_with_action(&target_id, "u1", true, None);
        let (ok, msg) = st.feedback.as_ref().unwrap();
        assert!(*ok);
        assert!(msg.contains("永久删除"), "unexpected feedback: {msg}");

        // D31: Valid system font passes validation; invalid 40KB font bytes are rejected and cleaned
        if Path::new("C:/Windows/Fonts/arial.ttf").is_file() {
            assert!(crate::fonts::validate_font_file(Path::new("C:/Windows/Fonts/arial.ttf")));
        }
        let bad_font = vec![b'A'; 40_000];
        assert!(!crate::fonts::validate_font_bytes(&bad_font));
        let bad_path = crate::fonts::fonts_dir(&dir).join("HarmonyOS_Sans_SC_Regular.ttf");
        std::fs::write(&bad_path, &bad_font).unwrap();
        assert!(!crate::fonts::is_font_ready(&dir, crate::fonts::UiFontPreset::HarmonyOsSans, ""));
        assert!(!bad_path.exists());

        // D32: 34-frame GIF with wrong `.jpg` extension & 20ms/2500ms delays preserves all frames & delays
        let gif_jpg = dir.join("anim_wrong_ext.jpg");
        {
            use image::codecs::gif::{GifEncoder, Repeat};
            use image::{Delay, Frame, Rgba, RgbaImage};
            let file = std::fs::File::create(&gif_jpg).unwrap();
            let mut enc = GifEncoder::new(file);
            enc.set_repeat(Repeat::Infinite).unwrap();
            let mut frames_in = Vec::new();
            for i in 0..34u8 {
                let ms = match i {
                    0 => 20,
                    1 => 2500,
                    _ => 80,
                };
                frames_in.push(Frame::from_parts(
                    RgbaImage::from_pixel(12, 12, Rgba([i * 7, 100, 255 - i * 7, 255])),
                    0,
                    0,
                    Delay::from_numer_denom_ms(ms, 1),
                ));
            }
            enc.encode_frames(frames_in).unwrap();
        }
        let ctx = egui::Context::default();
        let decoded = load_media_textures(&ctx, gif_jpg.to_str().unwrap()).unwrap();
        assert_eq!(decoded.frames.len(), 34);
        assert_eq!(decoded.frames[0].1, 20);
        assert_eq!(decoded.frames[1].1, 2500);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pool_dedup_and_cross_school_holdings_and_linked_blogs() {
        let dir = std::env::temp_dir().join(format!("foliolab_dedup_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");
        st.db.as_ref().unwrap().execute(
            "INSERT OR REPLACE INTO user_verification(user_id, edu_verified, edu_university) VALUES('u1', 1, '西安电子科技大学')",
            [],
        ).unwrap();
        st.reload_local("u1");

        // Create two university pools (西电 + 清华)
        st.new_pool_title = "西电文库".into();
        st.new_pool_bind_uni = true;
        st.create_pool("u1", "Alice");
        let pool_xidian = st.selected_pool_id.clone().unwrap();

        st.db.as_ref().unwrap().execute(
            "INSERT INTO public_pools(id, title, description, university, department, discipline, tags, visibility, owner_id, owner_name, owner_edu_verified, created_at)
             VALUES('pool_thu', '清华文库', '', '清华大学', '', '', '', 'public', 'u2', 'Bob', 1, '2026-01-01T00:00:00Z')",
            [],
        ).unwrap();
        st.reload_local("u1");

        let paper = crate::models::Paper {
            title: "Attention Is All You Need".into(),
            authors: "Vaswani et al.".into(),
            year: "2017".into(),
            journal: "NeurIPS".into(),
            doi: "10.48550/arXiv.1706.03762".into(),
            file_hash: "a".repeat(64),
            ..Default::default()
        };
        let missing = crate::models::Paper {
            pdf_path: dir.join("missing.pdf").display().to_string(),
            ..paper.clone()
        };
        st.contribute_paper_to_pool(&pool_xidian, &missing, "u1", "Alice");
        assert!(matches!(st.feedback, Some((false, _))));
        st.db.as_ref().unwrap().execute_batch("CREATE TRIGGER block_upload BEFORE INSERT ON public_pool_papers BEGIN SELECT RAISE(IGNORE); END;").unwrap();
        st.contribute_paper_to_pool(&pool_xidian, &paper, "u1", "Alice");
        assert!(matches!(st.feedback, Some((false, _))));
        st.db
            .as_ref()
            .unwrap()
            .execute_batch("DROP TRIGGER block_upload")
            .unwrap();
        // First upload into 西电文库 succeeds
        st.contribute_paper_to_pool(&pool_xidian, &paper, "u1", "Alice");
        st.load_pool_papers(&pool_xidian);
        assert_eq!(st.pool_papers.len(), 1);
        assert_eq!(st.feedback.as_ref().map(|(ok, _)| *ok), Some(true));

        // Duplicate upload into the SAME pool (by SHA-256 or DOI) is blocked with clear feedback
        st.contribute_paper_to_pool(&pool_xidian, &paper, "u1", "Alice");
        st.load_pool_papers(&pool_xidian);
        assert_eq!(st.pool_papers.len(), 1);
        assert_eq!(st.feedback.as_ref().map(|(ok, _)| *ok), Some(false));
        assert!(st.feedback.as_ref().unwrap().1.contains("跳过重复上传"));

        // Upload of the same paper into 清华文库 succeeds and cross-school holdings report 2 universities
        st.contribute_paper_to_pool("pool_thu", &paper, "u2", "Bob");
        st.load_pool_papers(&pool_xidian);
        let (uni_count, holdings) = st.cross_pool_holdings_for_paper(&st.pool_papers[0]);
        assert_eq!(uni_count, 2);
        assert_eq!(holdings.len(), 2);

        // Published linked blog appears in linked_blogs_for_paper, draft blog does not
        st.db.as_ref().unwrap().execute(
            "INSERT INTO blog_posts(id, pool_id, ref_paper_title, title, summary, visibility, category, content_md, is_markdown, tags, author_id, author_name, created_at)
             VALUES('b1', ?1, 'Attention Is All You Need', '《Attention Is All You Need》阅读笔记', '', 'public', 'normal', 'notes', 1, '', 'u1', 'Alice', '2026-01-01T00:00:00Z'),
                   ('b2', ?1, 'Attention Is All You Need', '草稿笔记', '', 'draft', 'normal', 'draft', 1, '', 'u1', 'Alice', '2026-01-01T00:00:00Z')",
            params![&pool_xidian],
        ).unwrap();
        st.reload_local("u1");
        let blogs = st.linked_blogs_for_paper(&st.pool_papers[0]);
        assert_eq!(blogs.len(), 1);
        assert_eq!(blogs[0].0, "b1");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn batch_contribution_saves_all_selected_and_aggregates_duplicates_and_failures() {
        let dir = std::env::temp_dir().join(format!("foliolab_batch_upload_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");
        st.db
            .as_ref()
            .unwrap()
            .execute(
                "INSERT OR REPLACE INTO user_verification(user_id, edu_verified, edu_university) VALUES('u1', 1, '西安电子科技大学')",
                [],
            )
            .unwrap();
        st.reload_local("u1");
        st.new_pool_title = "西电文库".into();
        st.new_pool_bind_uni = true;
        st.create_pool("u1", "Alice");
        let pool_id = st.selected_pool_id.clone().unwrap();
        let paper = |id: &str| crate::models::Paper {
            title: format!("Paper {id}"),
            doi: format!("10.1000/{id}"),
            file_hash: id.repeat(32),
            ..Default::default()
        };
        let papers = vec![paper("a"), paper("b")];
        st.contribute_papers_to_pool(&pool_id, &papers, "u1", "Alice");
        assert_eq!(st.feedback.as_ref().map(|(ok, _)| *ok), Some(true));
        st.load_pool_papers(&pool_id);
        assert_eq!(st.pool_papers.len(), 2);

        st.contribute_papers_to_pool(&pool_id, &papers, "u1", "Alice");
        assert_eq!(st.feedback.as_ref().map(|(ok, _)| *ok), Some(false));
        assert!(st.feedback.as_ref().unwrap().1.contains("跳过重复上传"));
        st.load_pool_papers(&pool_id);
        assert_eq!(st.pool_papers.len(), 2);

        let mut mixed = vec![paper("c")];
        mixed.push(crate::models::Paper {
            title: "Missing PDF".into(),
            pdf_path: dir.join("missing.pdf").display().to_string(),
            ..Default::default()
        });
        st.contribute_papers_to_pool(&pool_id, &mixed, "u1", "Alice");
        assert_eq!(st.feedback.as_ref().map(|(ok, _)| *ok), Some(false));
        let message = &st.feedback.as_ref().unwrap().1;
        assert!(message.contains("已保存到本机 1 篇"), "{message}");
        assert!(message.contains("1 篇失败"), "{message}");
        st.load_pool_papers(&pool_id);
        assert_eq!(st.pool_papers.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pool_folder_notes_announcements_and_stealth_presence() {
        let dir = std::env::temp_dir().join(format!("foliolab_pool_ext_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");
        st.db.as_ref().unwrap().execute(
            "INSERT OR REPLACE INTO user_verification(user_id, endorsed, endorsed_university, endorsed_by)
             VALUES('u1', 1, '西安电子科技大学', '开发者认证')",
            [],
        ).unwrap();
        st.reload_local("u1");

        st.new_pool_title = "西安电子科技大学".into();
        st.new_pool_bind_uni = true;
        st.create_pool("u1", "shiscool");
        let pid = st.selected_pool_id.clone().unwrap();

        // Subfolder note creation & editing persists across reload
        st.create_pool_folder_with_note(&pid, None, "测试", "信号处理与人工智能方向", "u1");
        st.load_pool_folders(&pid);
        assert_eq!(st.pool_folders.len(), 1);
        assert_eq!(st.pool_folders[0].note, "信号处理与人工智能方向");
        let fid = st.pool_folders[0].id.clone();

        st.update_pool_folder(&fid, "测试", "最新备注内容", "u1");
        st.load_pool_folders(&pid);
        assert_eq!(st.pool_folders[0].note, "最新备注内容");

        // Announcement update persists across reload
        st.update_pool_announcement(&pid, "欢迎加入西电公开文库！", "u1");
        let pool = st.pools.iter().find(|p| p.id == pid).unwrap().clone();
        assert_eq!(pool.announcement, "欢迎加入西电公开文库！");

        // Local library login (open == false) does NOT count as online
        let ctx = egui::Context::default();
        st.open = false;
        st.pref_stealth_mode = false;
        let snap_closed = st.poll_pool_members(&ctx, &pool, "u1", "shiscool", "#4B575B");
        assert_eq!(snap_closed.online, 0);
        assert_eq!(snap_closed.total, 1);
        assert_eq!(snap_closed.members.len(), 1);

        // Opening public library marks user online & visible
        st.open = true;
        let snap_open = st.poll_pool_members(&ctx, &pool, "u1", "shiscool", "#4B575B");
        assert_eq!(snap_open.online, 1);
        assert_eq!(snap_open.total, 1);
        assert_eq!(snap_open.members.len(), 1);
        assert!(snap_open.members[0].online);

        // A remote snapshot that missed the locally verified user must still merge self in
        st.university_members.insert(
            "西安电子科技大学".into(),
            UniversityMembersSnapshot {
                university: "西安电子科技大学".into(),
                online: 0,
                total: 0,
                members: Vec::new(),
                has_member_list: true,
            },
        );
        let merged = st.poll_pool_members(&ctx, &pool, "u1", "shiscool", "#4B575B");
        assert_eq!(merged.total, 1);
        assert_eq!(merged.online, 1);
        assert_eq!(merged.members.len(), 1);
        assert_eq!(merged.members[0].user_id, "u1");
        assert_eq!(
            st.poll_university_member_stats(&ctx, "西安电子科技大学"),
            (1, 1)
        );

        // Enabling stealth hides user from member list while keeping online & total unchanged
        st.pref_stealth_mode = true;
        st.save_layout_prefs();
        let snap_stealth = st.poll_pool_members(&ctx, &pool, "u1", "shiscool", "#4B575B");
        assert_eq!(snap_stealth.online, 1);
        assert_eq!(snap_stealth.total, 1);
        assert!(snap_stealth.members.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn explicit_pool_membership_and_notification_clear_regression() {
        let dir = std::env::temp_dir().join(format!("foliolab_join_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = CommunityState::open_store(&dir, "u1");
        st.db
            .as_ref()
            .unwrap()
            .execute(
                "INSERT OR REPLACE INTO user_verification(user_id, edu_verified, edu_university) VALUES('u1', 1, '西安电子科技大学')",
                [],
            )
            .unwrap();
        st.db
            .as_ref()
            .unwrap()
            .execute(
                "INSERT OR REPLACE INTO user_verification(user_id, edu_verified, edu_university) VALUES('u2', 1, '西安电子科技大学')",
                [],
            )
            .unwrap();
        st.reload_local("u1");
        st.new_pool_title = "成员测试文库".into();
        st.new_pool_bind_uni = false;
        st.create_pool("u1", "Alice");
        let pool = st.pools.iter().find(|p| p.title == "成员测试文库").cloned().unwrap();
        assert!(st.is_pool_member(&pool.id, "u1"));
        st.reload_local("u2");
        assert!(st.toggle_pool_member(&pool.id, "u2", "Bob"));
        assert!(st.is_pool_member(&pool.id, "u2"));
        st.open = true;
        let ctx = egui::Context::default();
        let snap = st.poll_pool_members(&ctx, &pool, "u2", "Bob", "#123456");
        assert!(snap.members.iter().any(|m| m.user_id == "u2"));
        assert!(snap.total >= 2);
        assert!(!st.toggle_pool_member(&pool.id, "u2", "Bob"));
        assert!(!st.is_pool_member(&pool.id, "u2"));

        st.push_notification(
            "u2",
            "u1",
            "mention",
            "u1 @了 u2 · 成员测试文库",
            "@u2 测试",
            Some(&pool.id),
            None,
        );
        st.reload_local("u2");
        let notif_id = st
            .notifications
            .iter()
            .find(|n| n.kind == "mention")
            .map(|n| n.id.clone())
            .unwrap();
        st.mark_notification_read(&notif_id, "u2");
        assert!(st
            .notifications
            .iter()
            .find(|n| n.id == notif_id)
            .is_some_and(|n| n.read));
        st.clear_notifications("mention", "u2");
        assert!(st.notifications.iter().all(|n| n.kind != "mention"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
