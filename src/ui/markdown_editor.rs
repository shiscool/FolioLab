//! Word & Markdown rich cursor-aware editor component for Blog composer & Profile README.
//! Features:
//! - Exact cursor insertion & selection wrapping (bold/italic/code/link/heading/quote/list/image/GIF/file)
//! - Full undo/redo history stack synced with programmatic inserts (`Ctrl+Z` / `Ctrl+Y` / `Ctrl+Shift+Z`)
//! - Word/Markdown shortcuts (`Ctrl+C/X/V/A`, `Ctrl+B`, `Ctrl+I`, `Ctrl+K`, ``Ctrl+` ``, `Ctrl+1/2/3`, `Tab`/`Shift+Tab`)
//! - Clipboard screenshot paste (`Ctrl+V` when clipboard holds an image -> auto-saves PNG & inserts `![截图](path)` at cursor)
//! - Drag-and-drop local image/GIF/file insertion at cursor
//! - Editor right-click context menu & live character/line counter.

use crate::theme::{
    apply_context_menu_style, ctx_menu_item, ctx_menu_sep, row_centered, ThemePalette, RADIUS_LG,
    RADIUS_MD, TEXT_BASE, TEXT_SM, TEXT_XS,
};
use eframe::egui;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    text: String,
    cursor_char: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct MarkdownEditorState {
    pub last_cursor: (usize, usize),
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    last_observed: String,
    initialized: bool,
    slash_start: Option<usize>,
    slash_selected: usize,
    slash_query_prev: String,
    slash_scroll_to_selected: bool,
    pending_files_rx:
        Option<std::sync::Arc<std::sync::Mutex<std::sync::mpsc::Receiver<Vec<PathBuf>>>>>,
}

impl Default for MarkdownEditorState {
    fn default() -> Self {
        Self {
            last_cursor: (0, 0),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_observed: String::new(),
            initialized: false,
            slash_start: None,
            slash_selected: 0,
            slash_query_prev: String::new(),
            slash_scroll_to_selected: false,
            pending_files_rx: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlashAction {
    Paragraph,
    Heading1,
    Heading2,
    Heading3,
    Bullet,
    TaskList,
    Numbered,
    Quote,
    Code,
    Divider,
    Table,
    Link,
    Image,
    Attachment,
}

struct SlashCommand {
    action: SlashAction,
    icon: &'static str,
    zh: &'static str,
    en: &'static str,
    hint_zh: &'static str,
    hint_en: &'static str,
    keywords: &'static str,
}

const SLASH_COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        action: SlashAction::Paragraph,
        icon: "T",
        zh: "正文",
        en: "Text",
        hint_zh: "普通段落",
        hint_en: "Plain paragraph",
        keywords: "text paragraph zhengwen 正文 普通",
    },
    SlashCommand {
        action: SlashAction::Heading1,
        icon: "H1",
        zh: "一级标题",
        en: "Heading 1",
        hint_zh: "页面大标题",
        hint_en: "Large section heading",
        keywords: "h1 heading1 title biaoti 标题 一级",
    },
    SlashCommand {
        action: SlashAction::Heading2,
        icon: "H2",
        zh: "二级标题",
        en: "Heading 2",
        hint_zh: "章节标题",
        hint_en: "Medium section heading",
        keywords: "h2 heading2 title biaoti 标题 二级",
    },
    SlashCommand {
        action: SlashAction::Heading3,
        icon: "H3",
        zh: "三级标题",
        en: "Heading 3",
        hint_zh: "小节标题",
        hint_en: "Small section heading",
        keywords: "h3 heading3 title biaoti 标题 三级",
    },
    SlashCommand {
        action: SlashAction::Bullet,
        icon: "•",
        zh: "无序列表",
        en: "Bulleted list",
        hint_zh: "创建项目符号列表",
        hint_en: "Create a bulleted list",
        keywords: "bullet list ul wuxu 列表 无序",
    },
    SlashCommand {
        action: SlashAction::TaskList,
        icon: "☐",
        zh: "任务列表",
        en: "To-do list",
        hint_zh: "创建待办事项",
        hint_en: "Track tasks",
        keywords: "todo task checkbox renwu 任务 待办 复选",
    },
    SlashCommand {
        action: SlashAction::Numbered,
        icon: "1.",
        zh: "有序列表",
        en: "Numbered list",
        hint_zh: "创建编号列表",
        hint_en: "Create a numbered list",
        keywords: "number numbered ordered list ol youxu 列表 有序",
    },
    SlashCommand {
        action: SlashAction::Quote,
        icon: "“",
        zh: "引用",
        en: "Quote",
        hint_zh: "引用一段文字",
        hint_en: "Capture a quote",
        keywords: "quote blockquote yinyong 引用",
    },
    SlashCommand {
        action: SlashAction::Code,
        icon: "</>",
        zh: "代码块",
        en: "Code block",
        hint_zh: "插入代码片段",
        hint_en: "Insert a code block",
        keywords: "code block daima 代码",
    },
    SlashCommand {
        action: SlashAction::Divider,
        icon: "—",
        zh: "分割线",
        en: "Divider",
        hint_zh: "用横线分隔内容",
        hint_en: "Separate with a divider",
        keywords: "divider hr line fenge 分割线",
    },
    SlashCommand {
        action: SlashAction::Table,
        icon: "▦",
        zh: "表格",
        en: "Table",
        hint_zh: "插入 Markdown 表格",
        hint_en: "Insert a table",
        keywords: "table grid biaoge 表格",
    },
    SlashCommand {
        action: SlashAction::Link,
        icon: "↗",
        zh: "链接",
        en: "Link",
        hint_zh: "插入网页或文献链接",
        hint_en: "Add a link",
        keywords: "link url lianjie 链接",
    },
    SlashCommand {
        action: SlashAction::Image,
        icon: "▣",
        zh: "图片 / GIF",
        en: "Image / GIF",
        hint_zh: "从本机选择图片或动图",
        hint_en: "Choose an image or GIF",
        keywords: "image picture gif tupian 图片 动图",
    },
    SlashCommand {
        action: SlashAction::Attachment,
        icon: "＋",
        zh: "附件",
        en: "File",
        hint_zh: "插入 PDF、文档或代码附件",
        hint_en: "Attach a PDF, document or file",
        keywords: "attachment file pdf fujian 附件 文件",
    },
];

fn slash_matches(command: &SlashCommand, query: &str, _is_zh: bool) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    format!(
        "{} {} {} {} {}",
        command.zh, command.en, command.hint_zh, command.hint_en, command.keywords
    )
    .to_lowercase()
    .contains(&query)
}

impl MarkdownEditorState {
    fn spawn_file_pick(&mut self, images_only: bool) {
        if self.pending_files_rx.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending_files_rx = Some(std::sync::Arc::new(std::sync::Mutex::new(rx)));
        std::thread::spawn(move || {
            let mut dlg = rfd::FileDialog::new();
            if images_only {
                dlg = dlg
                    .set_title("选择图片 / GIF")
                    .add_filter("图片 / GIF", &["png", "jpg", "jpeg", "gif", "webp"]);
            } else {
                dlg = dlg.set_title("选择附件");
            }
            let files = dlg.pick_files().unwrap_or_default();
            let _ = tx.send(files);
        });
    }

    fn poll_file_pick(&mut self, ctx: &egui::Context) -> Vec<PathBuf> {
        let Some(rx_arc) = self.pending_files_rx.clone() else {
            return Vec::new();
        };
        let status = rx_arc
            .lock()
            .ok()
            .map(|rx| rx.try_recv());
        match status {
            Some(Ok(files)) => {
                self.pending_files_rx = None;
                files
            }
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
                Vec::new()
            }
            _ => {
                self.pending_files_rx = None;
                Vec::new()
            }
        }
    }
    pub fn reset(&mut self, text: &str) {
        let len = text.chars().count();
        self.last_cursor = (len, len);
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_observed = text.to_owned();
        self.initialized = true;
        self.slash_start = None;
        self.slash_selected = 0;
        self.slash_query_prev.clear();
        self.slash_scroll_to_selected = false;
        self.pending_files_rx = None;
    }

    fn close_slash(&mut self) {
        self.slash_start = None;
        self.slash_selected = 0;
        self.slash_query_prev.clear();
        self.slash_scroll_to_selected = false;
    }

    fn slash_query(&self, text: &str) -> Option<String> {
        let start = self.slash_start?;
        let chars: Vec<char> = text.chars().collect();
        if chars.get(start) != Some(&'/') {
            return None;
        }
        let cursor = self.last_cursor.1.min(chars.len());
        if cursor <= start {
            return None;
        }
        let query: String = chars[start + 1..cursor].iter().collect();
        if query.contains(['\n', '\r']) {
            return None;
        }
        Some(query)
    }

    fn slash_filtered(&self, text: &str, is_zh: bool) -> Vec<usize> {
        let Some(query) = self.slash_query(text) else {
            return Vec::new();
        };
        SLASH_COMMANDS
            .iter()
            .enumerate()
            .filter(|(_, command)| slash_matches(command, &query, is_zh))
            .map(|(index, _)| index)
            .collect()
    }

    fn sync_external(&mut self, text: &str) {
        if !self.initialized {
            self.reset(text);
            return;
        }
        if text != self.last_observed {
            self.push_undo(&self.last_observed.clone(), self.last_cursor.1);
            self.last_observed = text.to_owned();
        }
    }

    fn push_undo(&mut self, prev_text: &str, cursor_char: usize) {
        if self.undo_stack.last().is_some_and(|s| s.text == prev_text) {
            return;
        }
        self.undo_stack.push(Snapshot {
            text: prev_text.to_owned(),
            cursor_char,
        });
        if self.undo_stack.len() > 80 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn undo(&mut self, text: &mut String) -> Option<usize> {
        let prev = self.undo_stack.pop()?;
        let cur_cursor = self.last_cursor.1.min(text.chars().count());
        self.redo_stack.push(Snapshot {
            text: text.clone(),
            cursor_char: cur_cursor,
        });
        *text = prev.text;
        self.last_observed = text.clone();
        let pos = prev.cursor_char.min(text.chars().count());
        self.last_cursor = (pos, pos);
        Some(pos)
    }

    pub fn redo(&mut self, text: &mut String) -> Option<usize> {
        let next = self.redo_stack.pop()?;
        let cur_cursor = self.last_cursor.1.min(text.chars().count());
        self.undo_stack.push(Snapshot {
            text: text.clone(),
            cursor_char: cur_cursor,
        });
        *text = next.text;
        self.last_observed = text.clone();
        let pos = next.cursor_char.min(text.chars().count());
        self.last_cursor = (pos, pos);
        Some(pos)
    }

    /// Replace the current selection `(start..end)` (in char indices) with `replacement` and return new cursor char index.
    pub fn replace_selection(&mut self, text: &mut String, replacement: &str) -> usize {
        self.sync_external(text);
        let total = text.chars().count();
        let (a, b) = self.last_cursor;
        let start = a.min(b).min(total);
        let end = a.max(b).min(total);
        self.push_undo(text, end);
        let b_start = char_to_byte(text, start);
        let b_end = char_to_byte(text, end);
        text.replace_range(b_start..b_end, replacement);
        let new_pos = start + replacement.chars().count();
        self.last_cursor = (new_pos, new_pos);
        self.last_observed = text.clone();
        new_pos
    }

    /// Replace an arbitrary character-index range, preserving undo history.
    pub fn replace_char_range(
        &mut self,
        text: &mut String,
        start: usize,
        end: usize,
        replacement: &str,
    ) -> usize {
        self.sync_external(text);
        let total = text.chars().count();
        let start = start.min(end).min(total);
        let end = start.max(end.min(total));
        self.push_undo(text, end);
        let b_start = char_to_byte(text, start);
        let b_end = char_to_byte(text, end);
        text.replace_range(b_start..b_end, replacement);
        let new_pos = start + replacement.chars().count();
        self.last_cursor = (new_pos, new_pos);
        self.last_observed = text.clone();
        new_pos
    }

    /// Wrap current selection with `prefix` / `suffix`, or insert `prefix + placeholder + suffix` at cursor.
    pub fn wrap_selection(
        &mut self,
        text: &mut String,
        prefix: &str,
        suffix: &str,
        placeholder: &str,
    ) -> (usize, usize) {
        self.sync_external(text);
        let total = text.chars().count();
        let (a, b) = self.last_cursor;
        let start = a.min(b).min(total);
        let end = a.max(b).min(total);
        self.push_undo(text, end);
        let b_start = char_to_byte(text, start);
        let b_end = char_to_byte(text, end);
        let selected = if end > start {
            text[b_start..b_end].to_owned()
        } else {
            placeholder.to_owned()
        };
        let inserted = format!("{prefix}{selected}{suffix}");
        text.replace_range(b_start..b_end, &inserted);
        let sel_start = start + prefix.chars().count();
        let sel_end = sel_start + selected.chars().count();
        self.last_cursor = (sel_start, sel_end);
        self.last_observed = text.clone();
        (sel_start, sel_end)
    }

    /// Prefix the line containing the cursor with `line_prefix` (e.g. `## `, `> `, `- `).
    pub fn insert_line_prefix(&mut self, text: &mut String, line_prefix: &str) -> usize {
        self.sync_external(text);
        let total = text.chars().count();
        let cur = self.last_cursor.0.min(self.last_cursor.1).min(total);
        self.push_undo(text, cur);
        let byte_cur = char_to_byte(text, cur);
        let line_start_byte = text[..byte_cur].rfind('\n').map_or(0, |i| i + 1);
        text.insert_str(line_start_byte, line_prefix);
        let new_pos = cur + line_prefix.chars().count();
        self.last_cursor = (new_pos, new_pos);
        self.last_observed = text.clone();
        new_pos
    }

    /// Apply Tab (indent +4 spaces) or Shift+Tab (unindent up to 4 leading spaces on current line).
    /// Extracted for deterministic testing (fixes D03 where Shift+Tab added spaces).
    pub fn apply_tab_indent(&mut self, text: &mut String, unindent: bool) -> Option<usize> {
        if !unindent {
            return Some(self.replace_selection(text, "    "));
        }
        self.sync_external(text);
        let total = text.chars().count();
        let cur = self.last_cursor.0.min(self.last_cursor.1).min(total);
        let byte_cur = char_to_byte(text, cur);
        let line_start = text[..byte_cur].rfind('\n').map_or(0, |idx| idx + 1);
        let removable = text[line_start..]
            .bytes()
            .take(4)
            .take_while(|&b| b == b' ')
            .count();
        if removable == 0 {
            return None;
        }
        self.push_undo(text, cur);
        text.replace_range(line_start..line_start + removable, "");
        let new_pos = cur.saturating_sub(removable);
        self.last_cursor = (new_pos, new_pos);
        self.last_observed = text.clone();
        Some(new_pos)
    }

    /// Insert a media/file Markdown snippet at the exact cursor position.
    pub fn insert_media_at_cursor(&mut self, text: &mut String, path: &Path) -> usize {
        self.insert_media_at_cursor_in(text, path, "community_media")
    }

    pub fn insert_media_at_cursor_in(
        &mut self,
        text: &mut String,
        path: &Path,
        media_folder: &str,
    ) -> usize {
        let raw_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("附件")
            .replace(['[', ']'], "");
        let name = crate::theme::clean_attachment_display_name(&raw_name);
        let folder = media_folder.trim_matches('/');
        let norm_path = format!(
            "{folder}/{}",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
        let is_image = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| {
                matches!(
                    e.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
                )
            })
            .unwrap_or(false);
        let snippet = if is_image {
            format!("\n![{name}]({norm_path})\n")
        } else {
            format!("[📎 {name}]({norm_path})")
        };
        self.replace_selection(text, &snippet)
    }
}

fn char_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map_or(s.len(), |(byte_idx, _)| byte_idx)
}

fn copy_media_into_dir(src: &Path, media_dir: &Path) -> Option<PathBuf> {
    let _ = std::fs::create_dir_all(media_dir);
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bin");
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .chars()
        .filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .take(36)
        .collect::<String>();
    let dst = media_dir.join(format!(
        "{}_{}.{}",
        if stem.is_empty() { "media" } else { &stem },
        &uuid::Uuid::new_v4().to_string()[..8],
        ext
    ));
    if std::fs::copy(src, &dst).is_ok() {
        Some(dst)
    } else {
        None
    }
}

fn set_editor_cursor(ctx: &egui::Context, id: egui::Id, start: usize, end: usize) {
    if let Some(mut te_state) = egui::TextEdit::load_state(ctx, id) {
        let range = egui::text::CCursorRange::two(
            egui::text::CCursor::new(start),
            egui::text::CCursor::new(end),
        );
        te_state.cursor.set_char_range(Some(range));
        te_state.store(ctx, id);
    }
    ctx.memory_mut(|m| m.request_focus(id));
}

pub(crate) struct MarkdownEditorResult {
    pub changed: bool,
    pub inserted_media: Vec<PathBuf>,
    pub source_link: Option<crate::evidence::Link>,
}

/// Render a full Word/Markdown cursor-aware editor with formatting toolbar, shortcuts,
/// clipboard image paste, drag-drop insert, and context menu.
#[allow(clippy::too_many_arguments)]
pub(crate) fn show_markdown_editor(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    p: &ThemePalette,
    id_salt: &str,
    text: &mut String,
    state: &mut MarkdownEditorState,
    media_dir: &Path,
    media_folder: &str,
    is_markdown: bool,
    is_zh: bool,
    inline_marks: &[(std::ops::Range<usize>, crate::evidence::Link)],
    min_height: f32,
) -> MarkdownEditorResult {
    state.sync_external(text);
    let edit_id = ui.make_persistent_id(("md_editor_input", id_salt));
    let mut res = MarkdownEditorResult {
        changed: false,
        inserted_media: Vec::new(),
        source_link: None,
    };
    let mut pending_cursor: Option<(usize, usize)> = None;
    for f in state.poll_file_pick(ctx) {
        let Some(saved) = copy_media_into_dir(&f, media_dir) else {
            ui.colored_label(p.error, "附件复制失败");
            continue;
        };
        let pos = state.insert_media_at_cursor_in(text, &saved, media_folder);
        pending_cursor = Some((pos, pos));
        res.inserted_media.push(saved);
        res.changed = true;
    }

    // 2. Intercept Word/Markdown shortcuts BEFORE TextEdit consumes them (only while focused!)
    let is_focused = ctx.memory(|m| m.has_focus(edit_id));
    if is_focused {
        let mut do_undo = false;
        let mut do_redo = false;
        let mut do_bold = false;
        let mut do_italic = false;
        let mut do_link = false;
        let mut do_code = false;
        let mut do_h = 0u8;
        let mut do_tab: i8 = 0;
        let mut do_list_enter = false;
        let mut do_paste_image = false;
        let slash_open = is_markdown && state.slash_start.is_some();
        let slash_count = if slash_open {
            state.slash_filtered(text, is_zh).len()
        } else {
            0
        };
        let mut slash_move: i8 = 0;
        let mut slash_accept = false;
        let mut slash_close = false;

        ctx.input_mut(|i| {
            let cmd = i.modifiers.command;
            let shift = i.modifiers.shift;
            let alt = i.modifiers.alt;
            let ime_active = i.events.iter().any(|e| matches!(e, egui::Event::Ime(_)));
            if slash_open {
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                    slash_move = 1;
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                    slash_move = -1;
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                    slash_close = true;
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                    slash_accept = true;
                }
            }
            if slash_move != 0 || slash_accept || slash_close {
                // Slash-menu navigation consumes the key before editor shortcuts.
            } else if cmd && !shift && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z) {
                do_undo = true;
            } else if (cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y))
                || (cmd
                    && shift
                    && i.consume_key(
                        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                        egui::Key::Z,
                    ))
            {
                do_redo = true;
            } else if is_markdown && cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::B) {
                do_bold = true;
            } else if is_markdown && cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::I) {
                do_italic = true;
            } else if is_markdown && cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::K) {
                do_link = true;
            } else if is_markdown
                && cmd
                && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Backtick)
            {
                do_code = true;
            } else if is_markdown && cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num1)
            {
                do_h = 1;
            } else if is_markdown && cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num2)
            {
                do_h = 2;
            } else if is_markdown && cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num3)
            {
                do_h = 3;
            // CRITICAL (D03 fix): check Shift+Tab strictly BEFORE plain Tab because egui's
            // Modifiers::NONE matches Shift loosely on non-alpha keys!
            } else if !cmd && shift && i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab) {
                do_tab = -1;
            } else if !cmd && !shift && i.consume_key(egui::Modifiers::NONE, egui::Key::Tab) {
                do_tab = 1;
            } else if is_markdown && !cmd && !shift && !alt && !ime_active {
                // Smart Markdown list continuation on Enter
                let cursor_byte = char_to_byte(text, state.last_cursor.1);
                let before = &text[..cursor_byte];
                let line_start = before.rfind('\n').map_or(0, |p| p + 1);
                let current_line = &text[line_start..cursor_byte];
                let trimmed = current_line.trim_start();
                let is_list_line = trimmed.starts_with("- ")
                    || trimmed.starts_with("* ")
                    || trimmed.starts_with("+ ")
                    || trimmed
                        .split_once(". ")
                        .is_some_and(|(n, _)| !n.is_empty() && n.len() <= 3 && n.chars().all(|c| c.is_ascii_digit()));
                if is_list_line && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                    do_list_enter = true;
                }
            }

            // Detect Ctrl+V with OS clipboard image (screenshot paste)
            if i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))
                || (cmd && i.key_pressed(egui::Key::V))
            {
                do_paste_image = true;
            }
        });

        if slash_close {
            state.close_slash();
        }
        if slash_move != 0 && slash_count > 0 {
            state.slash_selected = if slash_move > 0 {
                (state.slash_selected + 1) % slash_count
            } else {
                (state.slash_selected + slash_count - 1) % slash_count
            };
            state.slash_scroll_to_selected = true;
            pending_cursor = Some(state.last_cursor);
        }
        if slash_accept {
            let filtered = state.slash_filtered(text, is_zh);
            if let Some(&command_index) = filtered
                .get(state.slash_selected.min(filtered.len().saturating_sub(1)))
            {
                apply_slash_command(
                    state,
                    text,
                    SLASH_COMMANDS[command_index].action,
                    &mut pending_cursor,
                    &mut res,
                );
            } else {
                state.close_slash();
            }
        }

        if do_paste_image || crate::win_hooks::image_paste_requested(ctx) {
            if let Some(saved) = crate::win_hooks::paste_clipboard_image_to_dir(media_dir) {
                crate::win_hooks::consume_image_paste(ctx);
                let pos = state.insert_media_at_cursor_in(text, &saved, media_folder);
                pending_cursor = Some((pos, pos));
                res.inserted_media.push(saved);
                res.changed = true;
            }
        }
        if do_list_enter {
            let cur_char = state.last_cursor.1;
            state.push_undo(text, cur_char);
            let cursor_byte = char_to_byte(text, cur_char);
            let before = &text[..cursor_byte];
            let line_start = before.rfind('\n').map_or(0, |p| p + 1);
            let current_line = &text[line_start..cursor_byte];
            let indent_len = current_line.len() - current_line.trim_start().len();
            let indent = &current_line[..indent_len];
            let trimmed = &current_line[indent_len..];
            let (next_prefix, content_after_marker) = if let Some(rest) = trimmed.strip_prefix("- ") {
                (format!("{indent}- "), rest)
            } else if let Some(rest) = trimmed.strip_prefix("* ") {
                (format!("{indent}* "), rest)
            } else if let Some(rest) = trimmed.strip_prefix("+ ") {
                (format!("{indent}+ "), rest)
            } else if let Some((num_s, rest)) = trimmed.split_once(". ") {
                let next_num = num_s.parse::<usize>().unwrap_or(1) + 1;
                (format!("{indent}{next_num}. "), rest)
            } else {
                (String::new(), trimmed)
            };
            if content_after_marker.trim().is_empty() {
                // Empty list item: clear the marker to exit list mode cleanly
                text.replace_range(line_start..cursor_byte, "");
                let pos = text[..line_start].chars().count();
                pending_cursor = Some((pos, pos));
            } else {
                let insert = format!("\n{next_prefix}");
                text.insert_str(cursor_byte, &insert);
                let pos = text[..cursor_byte + insert.len()].chars().count();
                pending_cursor = Some((pos, pos));
            }
            state.last_observed = text.clone();
            res.changed = true;
        }
        if do_undo {
            if let Some(pos) = state.undo(text) {
                pending_cursor = Some((pos, pos));
                res.changed = true;
            }
        } else if do_redo {
            if let Some(pos) = state.redo(text) {
                pending_cursor = Some((pos, pos));
                res.changed = true;
            }
        } else if do_bold {
            pending_cursor = Some(state.wrap_selection(text, "**", "**", "加粗文本"));
            res.changed = true;
        } else if do_italic {
            pending_cursor = Some(state.wrap_selection(text, "*", "*", "斜体文本"));
            res.changed = true;
        } else if do_link {
            pending_cursor = Some(state.wrap_selection(text, "[", "](https://)", "链接文字"));
            res.changed = true;
        } else if do_code {
            pending_cursor = Some(state.wrap_selection(text, "`", "`", "code"));
            res.changed = true;
        } else if do_h > 0 {
            let pref = match do_h {
                1 => "# ",
                2 => "## ",
                _ => "### ",
            };
            let pos = state.insert_line_prefix(text, pref);
            pending_cursor = Some((pos, pos));
            res.changed = true;
        } else if do_tab == 1 {
            if let Some(pos) = state.apply_tab_indent(text, false) {
                pending_cursor = Some((pos, pos));
                res.changed = true;
            }
        } else if do_tab == -1 {
            if let Some(pos) = state.apply_tab_indent(text, true) {
                pending_cursor = Some((pos, pos));
                res.changed = true;
            }
        }
    }

    // 3. Drag-and-drop image/file directly into the editor
    let dropped: Vec<PathBuf> = ctx.input(|i| {
        i.raw
            .dropped_files
            .iter()
            .filter_map(|f| f.path.clone())
            .collect()
    });
    if !dropped.is_empty() && (is_focused || ui.rect_contains_pointer(ui.available_rect_before_wrap()))
    {
        for f in dropped {
            let Some(saved) = copy_media_into_dir(&f, media_dir) else {
                ui.colored_label(p.error, "附件复制失败");
                continue;
            };
            let pos = state.insert_media_at_cursor_in(text, &saved, media_folder);
            pending_cursor = Some((pos, pos));
            res.inserted_media.push(saved);
            res.changed = true;
        }
    }

    // 4. Notion-style document surface: borderless text, subtle footer, slash menu.
    let typed_slash = is_focused
        && is_markdown
        && ctx.input(|i| {
            i.events
                .iter()
                .any(|event| matches!(event, egui::Event::Text(text) if text == "/"))
        });
    let editor_box_h = (min_height - 58.0).max(96.0);
    let before = text.clone();
    let mut slash_anchor: Option<egui::Pos2> = None;
    let mut editor_out_holder = None;
    egui::Frame::NONE
        .fill(p.canvas)
        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
        .corner_radius(egui::CornerRadius::same(RADIUS_LG))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let out = egui::ScrollArea::vertical()
                .id_salt(("md_editor_scroll", id_salt))
                .auto_shrink([false, false])
                .max_height(editor_box_h)
                .scroll_bar_visibility(
                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                )
                .show(ui, |ui| {
                    let mut editor = egui::TextEdit::multiline(text)
                        .id(edit_id)
                        .frame(false)
                        .desired_width(f32::INFINITY)
                        .min_size(egui::vec2(100.0, editor_box_h))
                        .font(egui::FontId::proportional(TEXT_BASE))
                        .lock_focus(true);
                    if is_markdown {
                        editor = editor.hint_text(if is_zh {
                            "输入 / 打开区块菜单，开始写 Markdown…"
                        } else {
                            "Type / for blocks, start writing Markdown…"
                        });
                    }
                    editor.show(ui)
                })
                .inner;
            if out.response.changed() && *text != before {
                state.push_undo(&before, state.last_cursor.1);
                state.last_observed = text.clone();
                res.changed = true;
            }
            if let Some(range) = out.cursor_range {
                let a = range.primary.ccursor.index;
                let b = range.secondary.ccursor.index;
                if pending_cursor.is_none() {
                    state.last_cursor = (a.min(b), a.max(b));
                }
            }
            let cursor = state.last_cursor.1.min(text.chars().count());
            if typed_slash && is_markdown && pending_cursor.is_none() {
                let chars: Vec<char> = text.chars().collect();
                if cursor > 0 && chars.get(cursor - 1) == Some(&'/') {
                    let previous = cursor
                        .checked_sub(2)
                        .and_then(|index| chars.get(index))
                        .copied();
                    let token_start = chars[..cursor - 1]
                        .iter()
                        .rposition(|ch| ch.is_whitespace())
                        .map_or(0, |index| index + 1);
                    let token: String = chars[token_start..cursor - 1].iter().collect();
                    let url_like = token.ends_with(':')
                        || token.ends_with(":/")
                        || token.to_ascii_lowercase().contains("http");
                    if previous.is_none_or(|ch| ch.is_whitespace() || !ch.is_ascii_alphanumeric())
                        && !url_like
                    {
                        state.slash_start = Some(cursor - 1);
                        state.slash_selected = 0;
                        state.slash_query_prev.clear();
                        state.slash_scroll_to_selected = true;
                    }
                }
            }
            if state.slash_start.is_some() {
                if let Some(query) = state.slash_query(text) {
                    if query != state.slash_query_prev {
                        state.slash_query_prev = query;
                        state.slash_selected = 0;
                        state.slash_scroll_to_selected = true;
                    }
                    let count = state.slash_filtered(text, is_zh).len();
                    if count == 0 {
                        state.slash_selected = 0;
                    } else {
                        state.slash_selected = state.slash_selected.min(count - 1);
                    }
                } else {
                    state.close_slash();
                }
                if let Some(range) = out.cursor_range {
                    let cursor_rect = out.galley.pos_from_cursor(&range.primary);
                    slash_anchor =
                        Some(out.galley_pos + cursor_rect.left_bottom().to_vec2());
                }
            }
            if !inline_marks.is_empty() {
                res.source_link =
                    crate::evidence::ui::inline_notes(ui, p, is_zh, &out, inline_marks);
            }
            row_centered(ui, 20.0, |ui| {
                if is_markdown {
                    let compact_hint = ui.available_width() < 240.0;
                    ui.label(
                        egui::RichText::new(if compact_hint && is_zh {
                            "/ 菜单"
                        } else if compact_hint {
                            "/ menu"
                        } else if is_zh {
                            "/ 区块菜单 · Ctrl+B/I/K"
                        } else {
                            "/ blocks · Ctrl+B/I/K"
                        })
                        .size(TEXT_XS)
                        .color(p.muted_soft),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let chars = text.chars().count();
                    let lines = text.lines().count().max(1);
                    ui.label(
                        egui::RichText::new(if is_zh {
                            format!("{chars} 字 · {lines} 行")
                        } else {
                            format!("{chars} chars · {lines} lines")
                        })
                        .size(TEXT_XS)
                        .color(p.muted_soft),
                    );
                });
            });
            editor_out_holder = Some(out);
        });
    let out = editor_out_holder.expect("markdown editor output");

    // 5. Right-click editing context menu (Cut / Copy / Paste / Select All / Insert Image / Undo / Redo)
    out.response.context_menu(|ui| {
        apply_context_menu_style(ui, p);
        let (a, b) = state.last_cursor;
        let total = text.chars().count();
        let s0 = a.min(b).min(total);
        let s1 = a.max(b).min(total);
        let has_sel = s1 > s0;

        if ctx_menu_item(ui, p, "剪切", Some("Ctrl+X"), has_sel).clicked() {
            let b0 = char_to_byte(text, s0);
            let b1 = char_to_byte(text, s1);
            ctx.copy_text(text[b0..b1].to_owned());
            let pos = state.replace_selection(text, "");
            pending_cursor = Some((pos, pos));
            res.changed = true;
            ui.close_menu();
        }
        if ctx_menu_item(ui, p, "复制", Some("Ctrl+C"), has_sel).clicked() {
            let b0 = char_to_byte(text, s0);
            let b1 = char_to_byte(text, s1);
            ctx.copy_text(text[b0..b1].to_owned());
            ui.close_menu();
        }
        if ctx_menu_item(ui, p, "粘贴截图/图片", Some("Ctrl+V"), true).clicked() {
            if let Some(saved) = crate::win_hooks::paste_clipboard_image_to_dir(media_dir) {
                let pos = state.insert_media_at_cursor_in(text, &saved, media_folder);
                pending_cursor = Some((pos, pos));
                res.inserted_media.push(saved);
                res.changed = true;
            }
            ui.close_menu();
        }
        if ctx_menu_item(ui, p, "全选", Some("Ctrl+A"), !text.is_empty()).clicked() {
            pending_cursor = Some((0, text.chars().count()));
            ui.close_menu();
        }
        ctx_menu_sep(ui, p);
        if ctx_menu_item(ui, p, "撤销", Some("Ctrl+Z"), !state.undo_stack.is_empty()).clicked() {
            if let Some(pos) = state.undo(text) {
                pending_cursor = Some((pos, pos));
                res.changed = true;
            }
            ui.close_menu();
        }
        if ctx_menu_item(ui, p, "重做", Some("Ctrl+Y"), !state.redo_stack.is_empty()).clicked() {
            if let Some(pos) = state.redo(text) {
                pending_cursor = Some((pos, pos));
                res.changed = true;
            }
            ui.close_menu();
        }
        ctx_menu_sep(ui, p);
        if ctx_menu_item(ui, p, "在光标处插图/GIF…", None, true).clicked() {
            state.spawn_file_pick(true);
            ui.close_menu();
        }
    });

    if state.slash_start.is_some() {
        if let Some(anchor) = slash_anchor {
            let filtered = state.slash_filtered(text, is_zh);
            let menu_p = p.opaque();
            let screen = ctx.screen_rect();
            let menu_w = 228.0;
            let row_h = 28.0;
            let menu_h = 240.0;
            let pos = egui::pos2(
                anchor.x.clamp(
                    screen.left() + 8.0,
                    (screen.right() - menu_w - 8.0).max(screen.left() + 8.0),
                ),
                (anchor.y + 4.0).clamp(
                    screen.top() + 8.0,
                    (screen.bottom() - menu_h - 8.0).max(screen.top() + 8.0),
                ),
            );
            let mut clicked_command = None;
            let scroll_to_selected = state.slash_scroll_to_selected;
            let area = egui::Area::new(egui::Id::new(("md_slash_menu", id_salt)))
                .order(egui::Order::Foreground)
                .fixed_pos(pos)
                .fade_in(false)
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .fill(menu_p.canvas)
                        .stroke(egui::Stroke::new(1.0_f32, menu_p.hairline))
                        .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                        .inner_margin(egui::Margin::symmetric(8, 8))
                        .shadow(egui::epaint::Shadow {
                            offset: [0, 8],
                            blur: 24,
                            spread: 0,
                            color: egui::Color32::from_black_alpha(64),
                        })
                        .show(ui, |ui| {
                            ui.set_width(menu_w - 16.0);
                            egui::ScrollArea::vertical()
                                .id_salt(("md_slash_scroll", id_salt))
                                .max_height(8.0 * row_h)
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| {
                                    if filtered.is_empty() {
                                        ui.add_space(5.0);
                                        ui.label(
                                            egui::RichText::new(if is_zh {
                                                "没有匹配的命令"
                                            } else {
                                                "No matching commands"
                                            })
                                            .size(TEXT_SM)
                                            .color(menu_p.muted),
                                        );
                                        ui.add_space(5.0);
                                    }
                                    for (row_index, &command_index) in filtered.iter().enumerate() {
                                        let command = &SLASH_COMMANDS[command_index];
                                        let selected = row_index == state.slash_selected;
                                        let (rect, response) = ui.allocate_exact_size(
                                            egui::vec2(ui.available_width(), row_h),
                                            egui::Sense::click(),
                                        );
                                        if selected && scroll_to_selected {
                                            ui.scroll_to_rect(rect, Some(egui::Align::Center));
                                        }
                                        if ui.is_rect_visible(rect) {
                                            if selected || response.hovered() {
                                                ui.painter().rect_filled(
                                                    rect,
                                                    egui::CornerRadius::same(RADIUS_MD),
                                                    menu_p.primary_tint,
                                                );
                                            }
                                            ui.painter().text(
                                                egui::pos2(rect.left() + 8.0, rect.center().y),
                                                egui::Align2::LEFT_CENTER,
                                                command.icon,
                                                egui::FontId::proportional(TEXT_XS),
                                                if selected {
                                                    menu_p.primary_active
                                                } else {
                                                    menu_p.muted
                                                },
                                            );
                                            ui.painter().text(
                                                egui::pos2(rect.left() + 34.0, rect.center().y),
                                                egui::Align2::LEFT_CENTER,
                                                if is_zh { command.zh } else { command.en },
                                                egui::FontId::proportional(TEXT_SM),
                                                if selected {
                                                    menu_p.ink
                                                } else {
                                                    menu_p.body
                                                },
                                            );
                                        }
                                        if response.clicked() {
                                            clicked_command = Some(command_index);
                                        }
                                    }
                                });
                        });
                });
            let pointer = ctx.pointer_interact_pos();
            let inside = pointer.is_some_and(|pos| area.response.rect.contains(pos));
            state.slash_scroll_to_selected = false;
            if let Some(command_index) = clicked_command {
                apply_slash_command(
                    state,
                    text,
                    SLASH_COMMANDS[command_index].action,
                    &mut pending_cursor,
                    &mut res,
                );
            } else if state.slash_start.is_some()
                && ((ctx.input(|i| i.pointer.any_click()) && !inside)
                    || (!ctx.memory(|m| m.has_focus(edit_id)) && !inside))
            {
                state.close_slash();
            }
        } else {
            state.close_slash();
        }
    }

    if let Some((start, end)) = pending_cursor {
        set_editor_cursor(ctx, edit_id, start, end);
    }

    res
}

fn apply_slash_command(
    state: &mut MarkdownEditorState,
    text: &mut String,
    action: SlashAction,
    pending_cursor: &mut Option<(usize, usize)>,
    res: &mut MarkdownEditorResult,
) {
    let Some(start) = state.slash_start.take() else {
        return;
    };
    let total = text.chars().count();
    let cursor = state.last_cursor.1.min(total);
    let end = cursor.max(start);
    let pos = state.replace_char_range(text, start, end, "");
    *pending_cursor = Some((pos, pos));
    res.changed = true;
    match action {
        SlashAction::Paragraph => {}
        SlashAction::Heading1 => {
            let pos = state.insert_line_prefix(text, "# ");
            *pending_cursor = Some((pos, pos));
        }
        SlashAction::Heading2 => {
            let pos = state.insert_line_prefix(text, "## ");
            *pending_cursor = Some((pos, pos));
        }
        SlashAction::Heading3 => {
            let pos = state.insert_line_prefix(text, "### ");
            *pending_cursor = Some((pos, pos));
        }
        SlashAction::Bullet => {
            let pos = state.insert_line_prefix(text, "- ");
            *pending_cursor = Some((pos, pos));
        }
        SlashAction::TaskList => {
            let pos = state.insert_line_prefix(text, "- [ ] ");
            *pending_cursor = Some((pos, pos));
        }
        SlashAction::Numbered => {
            let pos = state.insert_line_prefix(text, "1. ");
            *pending_cursor = Some((pos, pos));
        }
        SlashAction::Quote => {
            let pos = state.insert_line_prefix(text, "> ");
            *pending_cursor = Some((pos, pos));
        }
        SlashAction::Code => {
            let end = state.replace_selection(text, "```\n\n```");
            let inside = end.saturating_sub(4);
            state.last_cursor = (inside, inside);
            *pending_cursor = Some((inside, inside));
        }
        SlashAction::Divider => {
            let pos = state.replace_selection(text, "\n---\n");
            *pending_cursor = Some((pos, pos));
        }
        SlashAction::Table => {
            let pos = state.replace_selection(
                text,
                "| 列 1 | 列 2 |\n| --- | --- |\n| 内容 | 内容 |\n",
            );
            *pending_cursor = Some((pos, pos));
        }
        SlashAction::Link => {
            let (a, b) = state.wrap_selection(text, "[", "](https://)", "链接文字");
            *pending_cursor = Some((a, b));
        }
        SlashAction::Image => {
            state.spawn_file_pick(true);
        }
        SlashAction::Attachment => {
            state.spawn_file_pick(false);
        }
    }
    state.slash_start = None;
    state.slash_selected = 0;
    state.slash_query_prev.clear();
    state.slash_scroll_to_selected = false;
}

#[cfg(test)]
mod tests {
    use super::{
        apply_slash_command, MarkdownEditorResult, MarkdownEditorState, SlashAction, SLASH_COMMANDS,
    };
    use std::path::Path;

    #[test]
    fn inserts_at_cursor_wraps_selection_and_supports_undo_redo() {
        let mut st = MarkdownEditorState::default();
        let mut doc = "你好世界".to_owned();
        st.reset(&doc);

        // Place cursor right between 你好 and 世界 (char index 2)
        st.last_cursor = (2, 2);
        let pos = st.insert_media_at_cursor(&mut doc, Path::new("C:\\tmp\\demo.gif"));
        assert!(doc.starts_with("你好\n![demo.gif](community_media/demo.gif)\n世界"));
        assert!(pos > 2);

        // Undo restores exact original text
        assert!(st.undo(&mut doc).is_some());
        assert_eq!(doc, "你好世界");

        // Redo re-applies the GIF insert
        assert!(st.redo(&mut doc).is_some());
        assert!(doc.contains("![demo.gif](community_media/demo.gif)"));

        // Wrap selection ("你好") with bold
        st.last_cursor = (0, 2);
        let (s0, s1) = st.wrap_selection(&mut doc, "**", "**", "bold");
        assert!(doc.starts_with("**你好**"));
        assert_eq!((s0, s1), (2, 4));
    }

    #[test]
    fn tab_and_shift_tab_roundtrip_restores_text_and_cursor() {
        let mut st = MarkdownEditorState::default();
        let mut doc = String::new();
        st.reset(&doc);

        assert_eq!(st.apply_tab_indent(&mut doc, false), Some(4));
        assert_eq!(doc, "    ");
        assert_eq!(st.last_cursor, (4, 4));

        assert_eq!(st.apply_tab_indent(&mut doc, true), Some(0));
        assert_eq!(doc, "");
        assert_eq!(st.last_cursor, (0, 0));

        // Second Shift+Tab on empty line is a clean no-op
        assert_eq!(st.apply_tab_indent(&mut doc, true), None);
        assert_eq!(doc, "");
    }

    #[test]
    fn slash_menu_filters_and_turns_slash_query_into_notion_blocks() {
        let mut state = MarkdownEditorState::default();
        let mut doc = "existing\n".to_owned();
        state.reset(&doc);
        doc.push('/');
        state.last_cursor = (10, 10);
        state.slash_start = Some(9);
        assert!(state.slash_filtered(&doc, true).len() >= 8);
        assert!(SLASH_COMMANDS.iter().all(|command| command.zh != "公式"));

        doc.push_str("h1");
        state.last_cursor = (12, 12);
        let filtered = state.slash_filtered(&doc, true);
        assert_eq!(filtered.len(), 1);
        assert_eq!(SLASH_COMMANDS[filtered[0]].action, SlashAction::Heading1);
        let mut result = MarkdownEditorResult {
            changed: false,
            inserted_media: Vec::new(),
            source_link: None,
        };
        let mut pending = None;
        apply_slash_command(
            &mut state,
            &mut doc,
            SlashAction::Heading1,
            &mut pending,
            &mut result,
        );
        assert_eq!(doc, "existing\n# ");
        assert_eq!(pending, Some((11, 11)));
        assert!(result.changed);
        assert!(state.slash_start.is_none());

        let mut doc = String::new();
        state.reset(&doc);
        doc.push('/');
        state.last_cursor = (1, 1);
        state.slash_start = Some(0);
        let mut pending = None;
        apply_slash_command(
            &mut state,
            &mut doc,
            SlashAction::Bullet,
            &mut pending,
            &mut result,
        );
        assert_eq!(doc, "- ");
        assert_eq!(pending, Some((2, 2)));
    }

    #[test]
    fn slash_query_disappears_when_deleted_or_split_across_lines() {
        let mut state = MarkdownEditorState::default();
        let mut doc = "/link".to_owned();
        state.reset(&doc);
        state.last_cursor = (5, 5);
        state.slash_start = Some(0);
        assert_eq!(state.slash_filtered(&doc, true).len(), 1);
        doc = "x/link".to_owned();
        assert!(state.slash_query(&doc).is_none());
        doc = "/link\nmore".to_owned();
        state.last_cursor = (10, 10);
        assert!(state.slash_query(&doc).is_none());
    }

    #[test]
    fn notes_media_uses_the_papers_note_media_prefix() {
        let mut state = MarkdownEditorState::default();
        let mut doc = String::new();
        state.reset(&doc);
        let pos = state.insert_media_at_cursor_in(
            &mut doc,
            Path::new("C:\\tmp\\note.png"),
            "papers/note_media",
        );
        assert_eq!(pos, doc.chars().count());
        assert!(doc.contains("![note.png](papers/note_media/note.png)"));
    }
}

pub(crate) fn export_button(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    root: &Path,
    md: &str,
    blog: bool,
) -> Result<(), String> {
    if crate::icons::icon_button(
        ui,
        crate::icons::Icon::Download,
        p.muted,
        p.surface_card,
        None,
        26.,
    )
    .on_hover_text("导出 Markdown 和正文附件")
    .clicked()
    {
        if let Some(dest) = rfd::FileDialog::new()
            .set_title("选择导出位置，将新建 Markdown 文件夹")
            .pick_folder()
        {
            export_markdown(root, &dest, md, blog)?;
        }
    }
    Ok(())
}

fn export_markdown(root: &Path, dest: &Path, md: &str, blog: bool) -> Result<(), String> {
    let folder = if blog {
        "community_media"
    } else {
        "papers/note_media"
    };
    let base = root.join(folder);
    let mut text = md
        .replace(&base.to_string_lossy().replace('\\', "/"), folder)
        .replace(base.to_string_lossy().as_ref(), folder);
    text = text.replace(&format!(r"{folder}\"), &format!("{folder}/"));
    if text.contains("file://")
        || text.contains(r"\\")
        || text
            .replace("https://", "")
            .replace("http://", "")
            .as_bytes()
            .windows(3)
            .any(|w| w[0].is_ascii_alphabetic() && w[1] == b':' && matches!(w[2], b'/' | b'\\'))
    {
        return Err("检测到本机路径，请先移除或重新插入附件。".into());
    }
    let out = dest.join(format!(
        "FolioLab-{}",
        &uuid::Uuid::new_v4().simple().to_string()[..10]
    ));
    let mut files = std::collections::BTreeSet::new();
    for part in text.split("](").skip(1) {
        let Some((link, _)) = part.split_once(')') else {
            continue;
        };
        if link.starts_with("https://") || link.starts_with("http://") || link.starts_with('#') {
            continue;
        }
        if let Some(name) = link.strip_prefix(&format!("{folder}/")) {
            if name.contains(['/', '\\', ':']) || name == "." || name == ".." {
                return Err("附件名称无效".into());
            }
            let path = base.join(name);
            if !path.is_file() || path.is_symlink() || base.is_symlink() {
                return Err(format!("附件不可用：{name}"));
            }
            files.insert(name);
        } else if link.starts_with('/') || link.contains(':') || link.contains('\\') {
            return Err("请移除本机链接后导出".into());
        }
    }
    std::fs::create_dir(&out).map_err(|e| e.to_string())?;
    if !files.is_empty() {
        std::fs::create_dir_all(out.join(folder)).map_err(|e| e.to_string())?;
        for name in files {
            std::fs::copy(base.join(name), out.join(folder).join(name))
                .map_err(|e| e.to_string())?;
        }
    }
    std::fs::write(out.join("document.md"), text).map_err(|e| e.to_string())
}

#[test]
fn portable_export_preserves_resources_and_rejects_external_local_paths() {
    let dir = std::env::temp_dir().join(format!("folio-export-{}", uuid::Uuid::new_v4()));
    let media = dir.join("community_media");
    std::fs::create_dir_all(&media).unwrap();
    let img = media.join("示例 图.png");
    std::fs::write(&img, "png").unwrap();
    let dest = dir.join("out");
    std::fs::create_dir(&dest).unwrap();
    export_markdown(
        &dir,
        &dest,
        &format!("![test]({})", img.to_string_lossy().replace('\\', "/")),
        true,
    )
    .unwrap();
    let out = std::fs::read_dir(&dest)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(
        std::fs::read_to_string(out.join("document.md")).unwrap(),
        "![test](community_media/示例 图.png)"
    );
    assert!(out.join("community_media/示例 图.png").is_file());
    assert!(export_markdown(&dir, &dest, "[private](C:/private/foo.pdf)", true).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
