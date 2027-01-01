use crate::collab::protocol::OnlineMember;
use crate::models::now;
use crate::models::{ChatMessage, NormRect, PdfAnnotation, UserIdentity};
use crate::theme::{
    primary_button_state, secondary_button, secondary_button_state, section_header, ThemePalette,
};
use eframe::egui;
use pdf_engine::PdfEngine;
use std::path::PathBuf;
use uuid::Uuid;
mod annotation_editor;
pub(crate) mod bilingual;
mod bookmarks;
mod canvas;
mod geometry;
mod paint;
mod pdf_engine;
pub(crate) mod prefs;
mod search;
mod side_panel;
mod sources;
mod view;
pub(crate) use bilingual::{PageLayoutBlock, TranslatedBlock, TranslatedPage};
pub(crate) use pdf_engine::{PdfTextReader, VerifiedPdf};
pub(crate) use prefs::{ReaderPrefs, TranslateEngine, TranslateSplitLayout};
pub(crate) use search::index::quote_ranges;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReaderTool {
    Pan,
    Select,
    Highlight,
    Underline,
    Strikeout,
    Area,
    Note,
}

impl ReaderTool {
    pub fn kind_str(self) -> &'static str {
        match self {
            Self::Highlight => "highlight",
            Self::Underline => "underline",
            Self::Strikeout => "strikeout",
            Self::Area => "area",
            Self::Note => "note",
            Self::Select => "select",
            Self::Pan => "pan",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum ReaderRightTab {
    Annotations,
    Translate,
    AskAi,
    Chat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum ReaderLeftTab {
    Library,
    Outline,
    Bookmarks,
}

#[derive(Clone, Debug)]
pub(crate) struct ReaderTabInfo {
    pub title: String,
    pub active: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ReaderLibraryEntry {
    pub collection_ids: Vec<i64>,
    pub id: i64,
    pub title: String,
    pub year: String,
    pub has_pdf: bool,
    pub is_open: bool,
    pub is_active: bool,
}

#[derive(Default)]
pub(crate) struct ReaderAction {
    pub close_reader: bool,
    pub detach: bool,
    pub split_tab: Option<usize>,
    pub split_with: Option<i64>,
    pub end_split: bool,
    pub reference_page: Option<(i64, usize)>,
    pub to_group: bool,
    pub to_library: bool,
    pub bookmark: Option<crate::database::bookmarks::Change>,
    pub ai_text: Option<(String, bool)>,
    pub explained: Option<crate::evidence::Highlight>,
    pub ask_ai_question: Option<String>,
    pub clear_ai_chat: bool,
    pub show_ai_history: bool,
    pub source_link: Option<crate::evidence::Link>,
    pub select_ai_model: Option<String>,
    pub select_reasoning_effort: Option<String>,
    pub refresh_ai_models: bool,
    pub open_ai_settings: bool,
    pub open_reader_settings: bool,
    pub translate_current_page: bool,
    pub translate_page: Option<usize>,
    pub translate_full_doc: bool,
    pub cancel_ai_job: bool,
    pub cancel_translate_job: bool,
    pub clear_translation: bool,
    pub set_translate_engine: Option<TranslateEngine>,
    pub set_translate_split: Option<TranslateSplitLayout>,
    pub open_external: bool,
    pub new_annotation: Option<PdfAnnotation>,
    pub delete_annotation_id: Option<String>,
    pub undo_annotation: bool,
    pub redo_annotation: bool,
    pub switch_tab: Option<usize>,
    pub close_tab: Option<usize>,
    pub open_library_paper_id: Option<i64>,
    pub send_chat: Option<(String, Option<usize>, Option<String>)>,
    pub invite_members: Vec<String>,
    pub broadcast_follow_page: Option<usize>,
    pub page_changed: Option<usize>,
}

pub(crate) struct ReaderState {
    pub paper_title: String,
    pub paper_sha256: String,
    pub pdf_path: PathBuf,
    pub group_id: Option<String>,
    pub room_id: Option<String>,
    pub community_id: Option<String>,
    pub current_page: usize,
    pub page_count: usize,
    pub zoom: f32,
    pub tool: ReaderTool,
    pub active_color: String,
    pub left_tab: ReaderLeftTab,
    pub library_search: String,
    pub bookmarks: Vec<crate::database::bookmarks::Bookmark>,
    bookmark_editor: bookmarks::Editor,
    pub right_tab: ReaderRightTab,
    pub author_filter: Option<String>,
    pub follow_user_id: Option<String>,
    pub follow_presenter: bool,
    pub is_presenter: bool,
    pub draft_target: Option<String>,
    pub chat_draft: String,
    pub ai_scope_target: String,
    pub ai_scope: crate::ai::SendScope,
    pub ai_draft: String,
    pub ai_quote: Option<(usize, String)>,
    pub focus_ai_input: bool,
    pub model_search: String,
    pub model_picker_open: bool,
    pub chat_ref_page: Option<usize>,
    pub chat_ref_ann_id: Option<String>,
    pub note_draft: String,
    pub pending_note_pos: Option<(usize, NormRect)>,
    pub focus_note_input: bool,
    pub drag_start: Option<egui::Pos2>,
    pub drag_page: Option<usize>,
    pub trans_drag_start: Option<egui::Pos2>,
    pub trans_drag_page: Option<usize>,
    pub selected_annotation_id: Option<String>,
    pub context_ann_id: Option<String>,
    pub show_invite_popup: bool,
    pub invite_selected_users: Vec<String>,
    engine: PdfEngine,
    find: search::Find,
    focus_rect: Option<NormRect>,
    pub source: Option<crate::evidence::Highlight>,
    pub explained: Option<crate::evidence::Highlight>,
    page_jump_input: String,
    pub fit_width: bool,
    // Normalized offsets from the displayed page, independent of display DPI.
    pub viewport_offset: Option<(f32, f32)>,
    pub restore_offset: Option<(f32, f32)>,
    pub show_outline: bool,
    pub show_bilingual_split: bool,
    pub bilingual_plain_mode: bool,
    last_orig_scroll_y: f32,
    last_trans_scroll_y: f32,
    sync_orig_scroll_y: Option<f32>,
    sync_trans_scroll_y: Option<f32>,
    scroll_to_page: Option<usize>,
    pinned_page: bool,
    scroll_to: Option<String>,
    flash_until: f64,
    edit: Option<PdfAnnotation>,
    selection: Option<PdfAnnotation>,
    selection_on_translated: bool,
}

pub(crate) const ANNOTATION_COLORS: [(&str, &str); 5] = [
    ("暖黄", "#FDE047"),
    ("薄荷", "#86EFAC"),
    ("浅蓝", "#93C5FD"),
    ("桃粉", "#FDA4AF"),
    ("薰衣草", "#D8B4FE"),
];
pub(crate) fn hex_to_color32(hex: &str, alpha: u8) -> egui::Color32 {
    let clean = hex.trim_start_matches('#');
    if clean.len() != 6 || !clean.is_ascii() {
        return egui::Color32::from_rgb(253, 224, 71).gamma_multiply_u8(alpha);
    }
    let ch = |i| u8::from_str_radix(&clean[i..i + 2], 16).unwrap_or(200);
    // egui's painter blends in gamma space. Scale the ink in the same space
    // so a translucent highlight leaves the original black glyphs legible.
    egui::Color32::from_rgb(ch(0), ch(2), ch(4)).gamma_multiply_u8(alpha)
}

impl ReaderState {
    pub fn open(
        paper_title: String,
        paper_sha256: String,
        pdf_path: PathBuf,
        start_page: usize,
        group_id: Option<String>,
        room_id: Option<String>,
    ) -> Self {
        let engine = PdfEngine::deferred(pdf_path.clone());
        let page_count = 0;
        let clamped_page = start_page.min(u16::MAX as usize);
        Self {
            paper_title,
            paper_sha256,
            pdf_path,
            group_id,
            room_id,
            community_id: None,
            current_page: clamped_page,
            page_count,
            zoom: 1.0,
            tool: ReaderTool::Pan,
            active_color: "#FDE047".to_owned(),
            left_tab: ReaderLeftTab::Library,
            library_search: String::new(),
            bookmarks: vec![],
            bookmark_editor: bookmarks::Editor::default(),
            right_tab: ReaderRightTab::Annotations,
            author_filter: None,
            follow_user_id: None,
            follow_presenter: false,
            is_presenter: false,
            draft_target: None,
            chat_draft: String::new(),
            ai_scope_target: String::new(),
            ai_scope: Default::default(),
            ai_draft: String::new(),
            ai_quote: None,
            focus_ai_input: false,
            model_search: String::new(),
            model_picker_open: false,
            chat_ref_page: None,
            chat_ref_ann_id: None,
            note_draft: String::new(),
            pending_note_pos: None,
            focus_note_input: false,
            drag_start: None,
            drag_page: None,
            trans_drag_start: None,
            trans_drag_page: None,
            selected_annotation_id: None,
            context_ann_id: None,
            show_invite_popup: false,
            invite_selected_users: Vec::new(),
            engine,
            find: search::Find::default(),
            focus_rect: None,
            source: None,
            explained: None,
            fit_width: false,
            viewport_offset: None,
            restore_offset: None,
            show_outline: false,
            show_bilingual_split: false,
            bilingual_plain_mode: false,
            last_orig_scroll_y: 0.0,
            last_trans_scroll_y: 0.0,
            sync_orig_scroll_y: None,
            sync_trans_scroll_y: None,
            scroll_to_page: (clamped_page > 0).then_some(clamped_page),
            pinned_page: false,
            scroll_to: None,
            flash_until: 0.,
            edit: None,
            selection: None,
            selection_on_translated: false,
            page_jump_input: (clamped_page + 1).to_string(),
        }
    }

    pub(crate) fn extract_layouts(
        &self,
        single_page: Option<usize>,
    ) -> std::sync::mpsc::Receiver<Result<Vec<(usize, Vec<PageLayoutBlock>, String)>, String>> {
        self.engine.extract_layouts(single_page)
    }

    pub(crate) fn go_to(&mut self, page: usize, id: Option<String>) {
        let max = if self.page_count == 0 {
            u16::MAX as usize
        } else {
            self.page_count - 1
        };
        let page = page.min(max);
        self.current_page = page;
        self.page_jump_input = (page + 1).to_string();
        self.selected_annotation_id = id.clone();
        self.scroll_to = id;
        self.scroll_to_page = Some(page);
        self.focus_rect = None;
        self.source = None;
        self.viewport_offset = None;
        self.restore_offset = None;
        self.drag_start = None;
        self.drag_page = None;
        self.trans_drag_start = None;
        self.trans_drag_page = None;
    }
    pub(crate) fn forget_annotation(&mut self, id: &str) {
        if self.edit.as_ref().is_some_and(|a| a.id == id) {
            self.edit = None;
        }
        if self.chat_ref_ann_id.as_deref() == Some(id) {
            self.chat_ref_ann_id = None;
        }
        if self.selected_annotation_id.as_deref() == Some(id) {
            self.selected_annotation_id = None;
        }
    }

    pub(crate) fn follow_member(&mut self, id: Option<String>, members: &[OnlineMember]) {
        self.follow_user_id = id;
        self.follow_presenter = true;
        self.is_presenter = false;
        if let Some(page) = members
            .iter()
            .find(|m| {
                Some(&m.user_id) == self.follow_user_id.as_ref()
                    && m.active_paper_id == self.room_id
            })
            .and_then(|m| m.active_page)
        {
            self.go_to(page, None);
        }
    }

    pub(crate) fn jump_to_message(&mut self, msg: &ChatMessage) {
        if self.room_id.as_ref() == Some(&msg.room_id)
            && self.group_id.as_ref() == Some(&msg.group_id)
        {
            if let Some(page) = msg.ref_page {
                self.author_filter = None;
                self.go_to(page, msg.ref_annotation_id.clone());
            }
        }
    }

    fn annotation_on_page(
        &self,
        identity: &UserIdentity,
        page_index: usize,
        kind: &str,
        rects: Vec<NormRect>,
        text: String,
    ) -> PdfAnnotation {
        PdfAnnotation {
            id: Uuid::new_v4().to_string(),
            paper_sha256: self.paper_sha256.clone(),
            group_id: self.group_id.clone(),
            page_index,
            kind: kind.to_owned(),
            color: self.active_color.clone(),
            rects,
            selected_text: text,
            comment: String::new(),
            author_id: identity.user_id.clone(),
            author_name: identity.user_name.clone(),
            author_color: identity.user_color.clone(),
            version: 1,
            updated_at: now(),
            deleted_at: None,
        }
    }
}
pub(crate) struct Reference<'a> {
    pub view: &'a mut ReaderState,
    pub annotations: &'a [PdfAnnotation],
    pub personal_id: Option<i64>,
    pub tab: usize,
}

pub(crate) struct ReaderContent<'a> {
    pub identity: &'a UserIdentity,
    pub annotations: &'a [PdfAnnotation],
    pub chat_messages: &'a [ChatMessage],
    pub online_members: &'a [OnlineMember],
    pub can_moderate: bool,
    pub ai_messages: &'a [crate::ai::AiChatMessage],
    pub ai_ready: bool,
    pub block_reader_keys: bool,
    pub ai_busy: bool,
    pub ai_endpoint: &'a str,
    pub ai_model: &'a str,
    pub ai_reasoning_effort: &'a str,
    pub ai_models: &'a [String],
    pub dark_mode: bool,
    pub prefs: &'a ReaderPrefs,
    pub open_tabs: &'a [ReaderTabInfo],
    pub collection_counts: &'a std::collections::HashMap<i64,usize>,
    pub collections: &'a [crate::models::Collection],
    pub library_entries: &'a [ReaderLibraryEntry],
    pub selection_source: &'a str,
    pub selection_result: &'a str,
    pub selection_is_translate: bool,
    pub page_translations: Option<&'a std::collections::HashMap<usize, TranslatedPage>>,
    pub translate_busy: bool,
    pub translate_status: Option<String>,
}
