//! Word & Markdown rich cursor-aware editor component for Blog composer & Profile README.
//! Features:
//! - Exact cursor insertion & selection wrapping (bold/italic/code/link/heading/quote/list/image/GIF/file)
//! - Full undo/redo history stack synced with programmatic inserts (`Ctrl+Z` / `Ctrl+Y` / `Ctrl+Shift+Z`)
//! - Word/Markdown shortcuts (`Ctrl+C/X/V/A`, `Ctrl+B`, `Ctrl+I`, `Ctrl+K`, ``Ctrl+` ``, `Ctrl+1/2/3`, `Tab`/`Shift+Tab`)
//! - Clipboard screenshot paste (`Ctrl+V` when clipboard holds an image -> auto-saves PNG & inserts `![截图](path)` at cursor)
//! - Drag-and-drop local image/GIF/file insertion at cursor
//! - Editor right-click context menu & live character/line counter.

use crate::theme::{
    apply_context_menu_style, compact_button, ctx_menu_item, ctx_menu_sep, row_centered,
    ThemePalette, TEXT_BASE, TEXT_XS,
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
            pending_files_rx: None,
        }
    }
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
        self.pending_files_rx = None;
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
        let raw_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("附件")
            .replace(['[', ']'], "");
        let name = crate::theme::clean_attachment_display_name(&raw_name);
        let norm_path = path.to_string_lossy().replace('\\', "/");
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

fn copy_media_into_dir(src: &Path, media_dir: &Path) -> PathBuf {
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
        dst
    } else {
        src.to_path_buf()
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
    is_markdown: bool,
    min_height: f32,
) -> MarkdownEditorResult {
    state.sync_external(text);
    let edit_id = ui.make_persistent_id(("md_editor_input", id_salt));
    let mut res = MarkdownEditorResult {
        changed: false,
        inserted_media: Vec::new(),
    };
    let mut pending_cursor: Option<(usize, usize)> = None;
    for f in state.poll_file_pick(ctx) {
        let saved = copy_media_into_dir(&f, media_dir);
        let pos = state.insert_media_at_cursor(text, &saved);
        pending_cursor = Some((pos, pos));
        res.inserted_media.push(saved);
        res.changed = true;
    }

    // 1. Responsive Word/Markdown toolbar (folds formatting into compact menu in narrow split panes — fixes D12!)
    let toolbar_avail = ui.available_width();
    let narrow = toolbar_avail < 470.0;
    row_centered(ui, 28.0, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if is_markdown && !narrow {
            if compact_button(ui, p, "B")
                .on_hover_text("加粗 (Ctrl+B)")
                .clicked()
            {
                pending_cursor = Some(state.wrap_selection(text, "**", "**", "加粗文本"));
                res.changed = true;
            }
            if compact_button(ui, p, "I")
                .on_hover_text("斜体 (Ctrl+I)")
                .clicked()
            {
                pending_cursor = Some(state.wrap_selection(text, "*", "*", "斜体文本"));
                res.changed = true;
            }
            if compact_button(ui, p, "H1")
                .on_hover_text("一级标题 (Ctrl+1)")
                .clicked()
            {
                let pos = state.insert_line_prefix(text, "# ");
                pending_cursor = Some((pos, pos));
                res.changed = true;
            }
            if compact_button(ui, p, "引用")
                .on_hover_text("引用块")
                .clicked()
            {
                let pos = state.insert_line_prefix(text, "> ");
                pending_cursor = Some((pos, pos));
                res.changed = true;
            }
            if compact_button(ui, p, "</>")
                .on_hover_text("行内代码 (Ctrl+`)")
                .clicked()
            {
                pending_cursor = Some(state.wrap_selection(text, "`", "`", "code"));
                res.changed = true;
            }
            if compact_button(ui, p, "列表")
                .on_hover_text("无序列表")
                .clicked()
            {
                let pos = state.insert_line_prefix(text, "- ");
                pending_cursor = Some((pos, pos));
                res.changed = true;
            }
            if compact_button(ui, p, "链接")
                .on_hover_text("插入链接 (Ctrl+K)")
                .clicked()
            {
                pending_cursor = Some(state.wrap_selection(text, "[", "](https://)", "链接文字"));
                res.changed = true;
            }
        } else if is_markdown {
            crate::theme::aligned_dropdown(
                ui,
                p,
                ("md_fmt_menu", id_salt),
                74.0,
                "格式",
                |ui| {
                    if ctx_menu_item(ui, p, "加粗", Some("Ctrl+B"), true).clicked() {
                        pending_cursor = Some(state.wrap_selection(text, "**", "**", "加粗文本"));
                        res.changed = true;
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ctx_menu_item(ui, p, "斜体", Some("Ctrl+I"), true).clicked() {
                        pending_cursor = Some(state.wrap_selection(text, "*", "*", "斜体文本"));
                        res.changed = true;
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ctx_menu_item(ui, p, "一级标题", Some("Ctrl+1"), true).clicked() {
                        let pos = state.insert_line_prefix(text, "# ");
                        pending_cursor = Some((pos, pos));
                        res.changed = true;
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ctx_menu_item(ui, p, "引用块", None, true).clicked() {
                        let pos = state.insert_line_prefix(text, "> ");
                        pending_cursor = Some((pos, pos));
                        res.changed = true;
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ctx_menu_item(ui, p, "行内代码", Some("Ctrl+`"), true).clicked() {
                        pending_cursor = Some(state.wrap_selection(text, "`", "`", "code"));
                        res.changed = true;
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ctx_menu_item(ui, p, "无序列表", None, true).clicked() {
                        let pos = state.insert_line_prefix(text, "- ");
                        pending_cursor = Some((pos, pos));
                        res.changed = true;
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ctx_menu_item(ui, p, "插入链接", Some("Ctrl+K"), true).clicked() {
                        pending_cursor =
                            Some(state.wrap_selection(text, "[", "](https://)", "链接文字"));
                        res.changed = true;
                        ui.memory_mut(|m| m.close_popup());
                    }
                },
            );
        }
        if compact_button(ui, p, if narrow { "插图" } else { "插图/GIF" })
            .on_hover_text("在光标位置插入图片或 GIF 动图（也支持 Ctrl+V 直接粘贴截图）")
            .clicked()
        {
            state.spawn_file_pick(true);
        }
        if compact_button(ui, p, if narrow { "附件" } else { "插附件" })
            .on_hover_text("在光标位置插入 PDF / 文档 / 代码附件")
            .clicked()
        {
            state.spawn_file_pick(false);
        }
        if compact_button(ui, p, "↶")
            .on_hover_text("撤销 (Ctrl+Z)")
            .clicked()
        {
            if let Some(pos) = state.undo(text) {
                pending_cursor = Some((pos, pos));
                res.changed = true;
            }
        }
        if compact_button(ui, p, "↷")
            .on_hover_text("重做 (Ctrl+Y)")
            .clicked()
        {
            if let Some(pos) = state.redo(text) {
                pending_cursor = Some((pos, pos));
                res.changed = true;
            }
        }
    });

    ui.add_space(4.0);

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

        ctx.input_mut(|i| {
            let cmd = i.modifiers.command;
            let shift = i.modifiers.shift;
            let alt = i.modifiers.alt;
            let ime_active = i.events.iter().any(|e| matches!(e, egui::Event::Ime(_)));
            if cmd && !shift && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z) {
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

        if do_paste_image || crate::win_hooks::image_paste_requested(ctx) {
            if let Some(saved) = crate::win_hooks::paste_clipboard_image_to_dir(media_dir) {
                crate::win_hooks::consume_image_paste(ctx);
                let pos = state.insert_media_at_cursor(text, &saved);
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
            let saved = copy_media_into_dir(&f, media_dir);
            let pos = state.insert_media_at_cursor(text, &saved);
            pending_cursor = Some((pos, pos));
            res.inserted_media.push(saved);
            res.changed = true;
        }
    }

    // 4. Multiline TextEdit inside ScrollArea with fixed persistent Id + non-overlapping footer counter
    let editor_box_h = (min_height - 20.0).max(120.0);
    let before = text.clone();
    let out = egui::ScrollArea::vertical()
        .id_salt(("md_editor_scroll", id_salt))
        .auto_shrink([false, false])
        .max_height(editor_box_h)
        .show(ui, |ui| {
            egui::TextEdit::multiline(text)
                .id(edit_id)
                .desired_width(f32::INFINITY)
                .min_size(egui::vec2(100.0, editor_box_h))
                .font(egui::FontId::proportional(TEXT_BASE))
                .lock_focus(true)
                .show(ui)
        })
        .inner;
    row_centered(ui, 18.0, |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let chars = text.chars().count();
            let lines = text.lines().count().max(1);
            ui.label(
                egui::RichText::new(format!("{chars} 字 · {lines} 行"))
                    .size(TEXT_XS)
                    .color(p.muted_soft),
            );
        });
    });

    if out.response.changed() && *text != before {
        state.push_undo(&before, state.last_cursor.1);
        state.last_observed = text.clone();
        res.changed = true;
    }

    // Track live cursor range whenever present
    if let Some(range) = out.cursor_range {
        let a = range.primary.ccursor.index;
        let b = range.secondary.ccursor.index;
        if pending_cursor.is_none() {
            state.last_cursor = (a.min(b), a.max(b));
        }
    }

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
                let pos = state.insert_media_at_cursor(text, &saved);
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

    if let Some((start, end)) = pending_cursor {
        set_editor_cursor(ctx, edit_id, start, end);
    }

    res
}

#[cfg(test)]
mod tests {
    use super::MarkdownEditorState;
    use std::path::Path;

    #[test]
    fn inserts_at_cursor_wraps_selection_and_supports_undo_redo() {
        let mut st = MarkdownEditorState::default();
        let mut doc = "你好世界".to_owned();
        st.reset(&doc);

        // Place cursor right between 你好 and 世界 (char index 2)
        st.last_cursor = (2, 2);
        let pos = st.insert_media_at_cursor(&mut doc, Path::new("C:\\tmp\\demo.gif"));
        assert!(doc.starts_with("你好\n![demo.gif](C:/tmp/demo.gif)\n世界"));
        assert!(pos > 2);

        // Undo restores exact original text
        assert!(st.undo(&mut doc).is_some());
        assert_eq!(doc, "你好世界");

        // Redo re-applies the GIF insert
        assert!(st.redo(&mut doc).is_some());
        assert!(doc.contains("![demo.gif](C:/tmp/demo.gif)"));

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
}
