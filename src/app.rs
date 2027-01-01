use crate::citations::{bibtex_for, ris_for, write_csv_rows};
use crate::i18n::{text as tr, Language};
use crate::icons::{icon_button, paint_icon, Icon};
use crate::models::{Annotation, Collection, Paper, SortOrder, Tag};
use crate::theme::{
    apply_theme_with_accent, citation_preview_box, clean_checkbox, compact_button,
    danger_button, primary_button, primary_button_state, secondary_button,
    secondary_button_state, section_header, sidebar_nav_item, status_badge,
    AccentPreset, RADIUS_LG, RADIUS_MD, RADIUS_PILL, RADIUS_SM, TEXT_BASE, TEXT_LG, TEXT_MD,
    TEXT_SM, TEXT_XS,
};
use crate::word_bridge::{
    endnote_enw_for, endnote_temp_citation, endnote_xml_for_papers, format_reference,
    insert_into_active_ms_word, insert_into_wordcraft, is_wordcraft_gui_running, normalize_doc_key,
    open_in_wordcraft, parse_endnote_or_ris, plan_citations, word_sources_xml, wordcraft_cli_path,
    CitationStyle, InsertResult, MsWordInsertMode, WordCraftOptions, WordCraftPlacement,
    DEFAULT_WORDCRAFT_DIR,
};
use eframe::egui;
use rusqlite::{params, Connection, OptionalExtension};

use std::collections::{HashMap, HashSet};
use std::fs;

use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
    Arc,
};
use std::time::{Duration, Instant};

use crate::theme::ThemePalette;
use crate::{database, pdf_tools};

mod citation;
mod coreading;
mod editor;
mod files;
mod history;
mod intelligence;
mod lan;
mod library;
mod maintenance;
mod metadata;
#[cfg(test)]
mod metadata_tests;
mod reading;
mod sources;
#[cfg(test)]
mod tests;
mod transfers;
mod trash;
#[path = "ui/mod.rs"]
mod ui;
mod workspace;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoticeKind {
    Info,
    Success,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AppMode {
    InsertCitation,
    Details,
    AskAi,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsTab {
    General,
    Reader,
    Profile,
    Verification,
    WordCraft,
    EndNote,
    Ai,
    Storage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetEngine {
    WordCraft,
    MsWord,
}

#[derive(Clone, Debug)]
struct CitationHistoryItem {
    doc_name: String,
    citation_text: String,
    style: String,
    superscript: bool,
    created_at: String,
}

#[derive(Clone, Debug, Default)]
struct LibraryCounts {
    all: usize,
    recent: usize,
    to_read: usize,
    reading: usize,
    read: usize,
    duplicates: usize,
    trash: usize,
    collections: HashMap<i64, usize>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct CloudAuthDraft {
    pub mode_register: bool,
    pub server_addr: String,
    pub username: String,
    pub password: String,
    pub confirm_password: String,
    pub display_name: String,
    pub initialized: bool,
    pub editing_server_addr: bool,
    pub show_server_addr: bool,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct PaperTableColumns {
    pub show_authors: bool,
    pub show_year: bool,
    pub show_journal: bool,
    pub show_status: bool,
    pub show_rating: bool,
    pub authors_w: f32,
    pub year_w: f32,
    pub journal_w: f32,
    pub status_w: f32,
    pub rating_w: f32,
}

impl Default for PaperTableColumns {
    fn default() -> Self {
        Self {
            show_authors: true,
            show_year: true,
            show_journal: true,
            show_status: true,
            show_rating: false,
            authors_w: 145.0,
            year_w: 48.0,
            journal_w: 165.0,
            status_w: 72.0,
            rating_w: 64.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum BatchEnrichScope {
    All,
    Selected,
    Collection(i64),
}

pub(super) enum BatchEnrichEvent {
    Started {
        index: usize,
        title: String,
    },
    Updated {
        original: Box<Paper>,
        meta: pdf_tools::ScannedMetadata,
    },
    Failed {
        #[allow(dead_code)]
        paper_id: i64,
    },
    Finished {
        cancelled: bool,
    },
}

pub(super) struct BatchEnrichState {
    pub total: usize,
    pub done: usize,
    pub updated: usize,
    pub failed: usize,
    pub current_title: String,
    pub cancel: Arc<AtomicBool>,
    pub rx: Receiver<BatchEnrichEvent>,
}

impl Drop for BatchEnrichState {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Clone)]
pub(crate) struct DragPapers {
    pub paper_ids: Vec<i64>,
    pub source_collection: Option<i64>,
}

#[derive(Default)]
struct ImportReport {
    added: usize,
    skipped: usize,
    errors: Vec<String>,
    trash: Vec<(i64, String, String)>,
    collection: Option<i64>,
}

struct DedupPlan {
    scope: String,
    groups: Vec<DedupGroup>,
    details: HashMap<i64, String>,
}
struct DedupGroup {
    ids: Vec<i64>,
    keep: i64,
    recycle: HashSet<i64>,
    exact: Option<String>,
    reason: String,
}

#[derive(Clone)]
enum PendingMove {
    Local {
        target: Option<i64>,
        removed: HashMap<i64, i64>,
        added: Vec<i64>,
    },
    CollectionMove {
        id: i64,
        old_parent: Option<i64>,
        new_parent: Option<i64>,
    },
    CollectionRename {
        id: i64,
        old_name: String,
        new_name: String,
    },
    Group(Box<crate::models::GroupPaper>, Option<String>),
    GroupFolderMove {
        group_id: String,
        folder_id: String,
        old_parent: Option<String>,
        new_parent: Option<String>,
    },
}
pub(crate) struct PaperApp {
    db: Connection,
    data_dir: PathBuf,
    maintenance: Option<maintenance::Task>,
    identity: crate::models::UserIdentity,
    selection_anchor: Option<i64>,
    selection_group: Option<i64>,
    identity_draft: Option<crate::models::UserIdentity>,
    reader: Option<reading::Reading>,
    reader_tabs_left: Vec<reading::Reading>,
    reader_tabs_right: Vec<reading::Reading>,
    detached: Vec<(egui::ViewportId, reading::Reading, reading::WindowTabs)>,
    focus_viewport: Option<egui::ViewportId>,
    reader_catalog_dirty: bool,
    reader_catalog: Vec<crate::reader::ReaderLibraryEntry>,
    pending_moves: Vec<PendingMove>,
    redo_moves: Vec<PendingMove>,
    search_open: bool,
    reader_hidden: bool,
    workspace: workspace::Workspace,
    sources: sources::Sources,
    open_rx: Option<Receiver<Result<Paper, String>>>,
    open_detached_pending: bool,
    ai: intelligence::Intelligence,
    lan: lan::Lan,
    community: crate::community::CommunityState,
    groups: Vec<crate::models::GroupInfo>,
    papers: Vec<Paper>,
    collections: Vec<Collection>,
    selected_collection: Option<i64>,
    selected: Option<Paper>,
    hidden_original: Option<Paper>,
    split_reader: Option<egui::Id>,
    editor: editor::Editor,
    lookup_start: Option<Paper>,
    search: String,
    loaded_search: String,
    loaded_collection: Option<i64>,
    loaded_status_filter: Option<String>,
    loaded_sort_order: SortOrder,
    loaded_trash: bool,
    loaded_recent: bool,
    loaded_duplicates: bool,
    new_collection: String,
    notice: String,
    status_filter: Option<String>,
    sort_order: SortOrder,
    language: Language,
    selected_ids: HashSet<i64>,
    dedup_plan: Option<DedupPlan>,
    scroll_to_paper_id: Option<i64>,
    clipboard_paper_ids: Vec<i64>,
    clipboard_cut_source: Option<i64>,
    group_clipboard: Option<(String, Vec<crate::models::GroupPaper>, bool)>,
    library_root_folders_view: bool,
    show_trash: bool,
    show_recent: bool,
    show_duplicates: bool,
    new_collection_name: String,
    rename_collection_id: Option<i64>,
    expanded_collections: HashSet<i64>,
    collapsed_paper_groups: HashSet<(i64, i64)>,
    new_subcollection_parent: Option<i64>,
    new_subcollection_name: String,
    wallpaper: crate::wallpaper::WallpaperEngine,
    update_rx: Option<Receiver<(bool, Result<crate::updater::ReleaseInfo, String>)>>,
    update_checking: bool,
    available_update: Option<crate::updater::ReleaseInfo>,
    show_update_modal: bool,
    dismissed_update_tag: String,
    update_dl_rx: Option<mpsc::Receiver<crate::updater::UpdateDownloadEvent>>,
    update_downloading: bool,
    update_dl_progress: (u64, Option<u64>),
    update_dl_error: Option<String>,
    backup_community: bool,
    restore_confirmation: bool,
    annotations: Vec<Annotation>,
    annotation_page: i64,
    annotation_quote: String,
    annotation_note: String,
    pending_delete: Option<trash::DeleteRequest>,
    tags: Vec<Tag>,
    tag_filter: Option<String>,
    loaded_tag_filter: Option<String>,
    rename_tag_id: Option<i64>,
    rename_tag_name: String,
    rename_paper_id: Option<i64>,
    pub(crate) f2_focus_collection: bool,
    rename_paper_title: String,
    rename_paper_focus_pending: bool,
    rename_collection_focus_pending: bool,
    dark_mode: bool,
    accent_preset: AccentPreset,
    pub(crate) ui_font_preset: crate::fonts::UiFontPreset,
    pub(crate) custom_font_path: String,
    pub(crate) ui_font_scale: f32,
    font_download_rx: Option<mpsc::Receiver<Result<crate::fonts::UiFontPreset, String>>>,
    font_downloading: Option<crate::fonts::UiFontPreset>,
    font_needs_reload: bool,
    app_mode: AppMode,
    target_engine: TargetEngine,
    show_details_panel: bool,
    sidebar_collapsed: bool,
    left_sidebar_width: f32,
    right_panel_width: f32,
    table_columns: PaperTableColumns,
    cloud_server_addr: String,
    cloud_auth_token: String,
    cloud_username: String,
    cloud_auth_draft: CloudAuthDraft,
    group_nicknames: HashMap<String, String>,
    avatar_texture: Option<egui::TextureHandle>,
    avatar_hd_texture: Option<egui::TextureHandle>,
    avatar_loaded: bool,
    sidebar_library_open: bool,
    sidebar_groups_open: bool,
    sidebar_collections_open: bool,
    sidebar_tags_open: bool,
    show_settings_modal: bool,
    settings_tab: SettingsTab,
    settings_search: String,
    counts: LibraryCounts,
    notice_kind: NoticeKind,
    notice_expires_at: Option<Instant>,
    citation_style: CitationStyle,
    wordcraft_dir: String,
    wordcraft_target_docx: String,
    recent_docs: Vec<String>,
    wordcraft_placement: WordCraftPlacement,
    wordcraft_marker: String,
    citation_superscript: bool,
    wordcraft_include_bib: bool,
    wordcraft_open_after: bool,
    ms_word_mode: MsWordInsertMode,
    import_rx: Option<Receiver<Result<ImportReport, String>>>,
    import_report: Option<ImportReport>,
    word_status: citation::WordStatus,
    inserting: bool,
    insert_rx: Option<Receiver<Result<InsertResult, String>>>,
    searching_online: bool,
    online_rx: Option<Receiver<(i64, Result<pdf_tools::ScannedMetadata, String>)>>,
    batch_enrich: Option<BatchEnrichState>,
    show_batch_enrich_modal: bool,
    batch_enrich_scope: BatchEnrichScope,
    batch_enrich_skip_complete: bool,
    notes_preview_mode: bool,
    notes_editor_state: crate::markdown_editor::MarkdownEditorState,
    notes_editor_paper_id: Option<i64>,
    citation_history: Vec<CitationHistoryItem>,
    reader_prefs: crate::reader::ReaderPrefs,
    applied_theme_mode: Option<(bool, AccentPreset)>,
    applied_window_title: String,
    minimize_to_tray: bool,
    auto_start: bool,
    force_quit_requested: bool,
    wallpaper_pick_rx: Option<Receiver<Option<PathBuf>>>,
    confirm_delete_account: bool,
    delete_account_password: String,
}

impl PaperApp {
    pub(crate) fn new() -> Result<Self, String> {
        // Separate profiles allow a host and peer on the same computer.
        let data_dir = std::env::var_os("LPV_DATA_DIR")
            .filter(|root| !root.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::data_local_dir()
                    .unwrap_or_else(|| {
                        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
                    })
                    .join("LocalPaperVault")
            });
        Self::open_library(data_dir)
    }

    fn open_library(data_dir: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(data_dir.join("papers")).map_err(|e| e.to_string())?;
        let db = Connection::open(data_dir.join("library.sqlite3")).map_err(|e| e.to_string())?;
        database::initialize(&db)?;
        crate::updater::cleanup_stale_update_files();

        let identity = database::identity(&db)?;
        let community = crate::community::CommunityState::open_store(&data_dir, &identity.user_id);
        let mut app = Self {
            identity,
            selection_anchor: None,
            selection_group: None,
            identity_draft: None,
            reader: None,
            reader_tabs_left: Vec::new(),
            reader_tabs_right: Vec::new(),
            reader_catalog_dirty: true,
            reader_catalog: Vec::new(),
            detached: Vec::new(),
            focus_viewport: None,
            pending_moves: Vec::new(),
            redo_moves: Vec::new(),
            search_open: false,
            reader_hidden: false,
            workspace: workspace::Workspace::default(),
            sources: sources::Sources::default(),
            open_rx: None,
            open_detached_pending: false,
            ai: intelligence::Intelligence::load(&db),
            lan: lan::Lan::default(),
            community,
            groups: database::groups(&db)?,
            db,
            data_dir,
            maintenance: None,
            papers: Vec::new(),
            collections: Vec::new(),
            selected_collection: None,
            selected: None,
            hidden_original: None,
            split_reader: None,
            editor: editor::Editor::default(),
            lookup_start: None,
            search: String::new(),
            loaded_search: String::new(),
            loaded_collection: None,
            loaded_status_filter: None,
            loaded_sort_order: SortOrder::RecentlyAdded,
            loaded_trash: false,
            loaded_recent: false,
            loaded_duplicates: false,
            new_collection: String::new(),
            notice: String::new(),
            status_filter: None,
            sort_order: SortOrder::RecentlyAdded,
            language: Language::Chinese,
            selected_ids: HashSet::new(),
            dedup_plan: None,
            scroll_to_paper_id: None,
            clipboard_paper_ids: Vec::new(),
            clipboard_cut_source: None,
            group_clipboard: None,
            library_root_folders_view: false,
            show_trash: false,
            show_recent: false,
            show_duplicates: false,
            new_collection_name: String::new(),
            rename_collection_id: None,
            expanded_collections: HashSet::new(),
            collapsed_paper_groups: HashSet::new(),
            new_subcollection_parent: None,
            new_subcollection_name: String::new(),
            wallpaper: crate::wallpaper::WallpaperEngine::default(),
            update_rx: None,
            update_checking: false,
            available_update: None,
            show_update_modal: false,
            dismissed_update_tag: String::new(),
            update_dl_rx: None,
            update_downloading: false,
            update_dl_progress: (0, None),
            update_dl_error: None,
            backup_community: false,
            restore_confirmation: false,
            annotations: Vec::new(),
            annotation_page: 1,
            annotation_quote: String::new(),
            annotation_note: String::new(),
            pending_delete: None,
            tags: Vec::new(),
            tag_filter: None,
            loaded_tag_filter: None,
            rename_tag_id: None,
            rename_tag_name: String::new(),
            rename_paper_id: None,
            f2_focus_collection: false,
            rename_paper_title: String::new(),
            rename_paper_focus_pending: false,
            rename_collection_focus_pending: false,
            dark_mode: false,
            accent_preset: AccentPreset::InkTeal,
            ui_font_preset: crate::fonts::UiFontPreset::System,
            custom_font_path: String::new(),
            ui_font_scale: 1.0,
            font_download_rx: None,
            font_downloading: None,
            font_needs_reload: false,
            applied_theme_mode: None,
            applied_window_title: String::new(),
            minimize_to_tray: false,
            auto_start: crate::win_hooks::is_auto_start_enabled(),
            force_quit_requested: false,
            wallpaper_pick_rx: None,
            confirm_delete_account: false,
            delete_account_password: String::new(),
            app_mode: AppMode::Details,
            target_engine: TargetEngine::MsWord,
            show_details_panel: true,
            sidebar_collapsed: false,
            left_sidebar_width: 232.0,
            right_panel_width: 345.0,
            table_columns: PaperTableColumns::default(),
            cloud_server_addr: String::new(),
            cloud_auth_token: String::new(),
            cloud_username: String::new(),
            cloud_auth_draft: CloudAuthDraft::default(),
            group_nicknames: HashMap::new(),
            avatar_texture: None,
            avatar_hd_texture: None,
            avatar_loaded: false,
            sidebar_library_open: true,
            sidebar_groups_open: true,
            sidebar_collections_open: true,
            sidebar_tags_open: true,
            show_settings_modal: false,
            settings_tab: SettingsTab::General,
            settings_search: String::new(),
            counts: LibraryCounts::default(),
            notice_kind: NoticeKind::Info,
            notice_expires_at: None,
            citation_style: CitationStyle::GbT7714,
            wordcraft_dir: DEFAULT_WORDCRAFT_DIR.to_owned(),
            wordcraft_target_docx: String::new(),
            recent_docs: Vec::new(),
            wordcraft_placement: WordCraftPlacement::BeforeBibliography,
            wordcraft_marker: "{{cite}}".to_owned(),
            citation_superscript: false,
            wordcraft_include_bib: true,
            wordcraft_open_after: true,
            ms_word_mode: MsWordInsertMode::MergedCitation,
            import_rx: None,
            import_report: None,
            word_status: citation::WordStatus::default(),
            inserting: false,
            insert_rx: None,
            searching_online: false,
            online_rx: None,
            batch_enrich: None,
            show_batch_enrich_modal: false,
            batch_enrich_scope: BatchEnrichScope::All,
            batch_enrich_skip_complete: true,
            notes_preview_mode: true,
            notes_editor_state: crate::markdown_editor::MarkdownEditorState::default(),
            notes_editor_paper_id: None,
            citation_history: Vec::new(),
            reader_prefs: crate::reader::ReaderPrefs::default(),
        };
        app.load_prefs();
        app.load_citation_history();
        app.refresh_summary_index();
        app.reload()?;
        app.select_for_edit(app.papers.first().cloned())?;
        if let Err(err) = app.start_workspace_restore() {
            app.set_notice(NoticeKind::Error, err);
        }
        app.resume_groups();
        #[cfg(not(test))]
        app.check_for_updates(false);
        Ok(app)
    }

    fn get_pref(&self, key: &str) -> Option<String> {
        self.db
            .query_row("SELECT value FROM app_prefs WHERE key=?1", [key], |row| {
                row.get::<_, String>(0)
            })
            .optional()
            .ok()
            .flatten()
    }

    fn set_pref(&self, key: &str, value: &str) {
        let _ = self.db.execute(
            "INSERT INTO app_prefs (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        );
    }

    fn load_prefs(&mut self) {
        self.dark_mode = self.get_pref("dark_mode").as_deref() == Some("1");
        if let Some(accent) = self.get_pref("accent_preset") {
            self.accent_preset = AccentPreset::from_str(&accent);
        }
        if let Some(font) = self.get_pref("ui_font_preset") {
            self.ui_font_preset = crate::fonts::UiFontPreset::from_str(&font);
        }
        if let Some(fp) = self.get_pref("custom_font_path") {
            self.custom_font_path = fp;
        }
        if let Some(sc) = self.get_pref("ui_font_scale").and_then(|s| s.parse::<f32>().ok()) {
            self.ui_font_scale = sc.clamp(0.85, 1.30);
        }
        if let Some(lang) = self.get_pref("language") {
            self.language = if lang == "en" {
                Language::English
            } else {
                Language::Chinese
            };
        }
        if let Some(style) = self.get_pref("citation_style") {
            self.citation_style = CitationStyle::from_key(&style);
        }
        if let Some(sup) = self.get_pref("citation_superscript") {
            self.citation_superscript = sup == "1" || sup == "true";
        }
        if let Some(dir) = self.get_pref("wordcraft_dir") {
            if !dir.trim().is_empty() {
                self.wordcraft_dir = dir;
            }
        }
        if let Some(doc) = self.get_pref("wordcraft_target_docx") {
            self.wordcraft_target_docx = doc;
        }
        if let Some(engine) = self.get_pref("target_engine") {
            self.target_engine = if engine == "msword" {
                TargetEngine::MsWord
            } else {
                TargetEngine::WordCraft
            };
        }
        if let Some(recent) = self.get_pref("recent_docs") {
            self.recent_docs = recent
                .split('|')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
        }
        if let Some(raw) = self.get_pref("reader_prefs") {
            if let Ok(rp) = serde_json::from_str::<crate::reader::ReaderPrefs>(&raw) {
                self.reader_prefs = rp.migrate();
            }
        }
        if let Some(mode) = self.get_pref("wallpaper_mode") {
            self.wallpaper.mode = crate::wallpaper::WallpaperMode::from_str(&mode);
        }
        if let Some(path) = self.get_pref("wallpaper_path") {
            self.wallpaper.image_path = path;
        }
        if let Some(op) = self
            .get_pref("wallpaper_opacity")
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|o| o.is_finite())
        {
            let clamped = op.clamp(0., 1.);
            self.wallpaper.opacity = clamped;
            self.wallpaper.opacity_top = clamped;
            self.wallpaper.opacity_left = clamped;
            self.wallpaper.opacity_center = clamped;
            self.wallpaper.opacity_right = clamped;
        }
        if let Some(op) = self
            .get_pref("wallpaper_opacity_top")
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|o| o.is_finite())
        {
            self.wallpaper.opacity_top = op.clamp(0., 1.);
        }
        if let Some(op) = self
            .get_pref("wallpaper_opacity_left")
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|o| o.is_finite())
        {
            self.wallpaper.opacity_left = op.clamp(0., 1.);
        }
        if let Some(op) = self
            .get_pref("wallpaper_opacity_center")
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|o| o.is_finite())
        {
            self.wallpaper.opacity_center = op.clamp(0., 1.);
            self.wallpaper.opacity = self.wallpaper.opacity_center;
        }
        if let Some(op) = self
            .get_pref("wallpaper_opacity_right")
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|o| o.is_finite())
        {
            self.wallpaper.opacity_right = op.clamp(0., 1.);
        }
        if let Some(v) = self.get_pref("wallpaper_top") {
            self.wallpaper.apply_top = v == "1";
        }
        if let Some(v) = self.get_pref("wallpaper_left") {
            self.wallpaper.apply_left = v == "1";
        }
        if let Some(v) = self.get_pref("wallpaper_center") {
            self.wallpaper.apply_center = v == "1";
        }
        if let Some(v) = self.get_pref("wallpaper_right") {
            self.wallpaper.apply_right = v == "1";
        }
        if let Some(tag) = self.get_pref("dismissed_update_tag") {
            self.dismissed_update_tag = tag;
        }
        if let Some(raw) = self.get_pref("table_columns") {
            if let Ok(cols) = serde_json::from_str::<PaperTableColumns>(&raw) {
                self.table_columns = cols;
            }
        }
        if let Some(addr) = self.get_pref("cloud_server_addr") {
            self.cloud_server_addr = addr;
        }
        if let Some(tok) = self.get_pref("cloud_auth_token") {
            self.cloud_auth_token = tok;
        }
        if let Some(user) = self.get_pref("cloud_username") {
            self.cloud_username = user;
        }
        if let Some(raw) = self.get_pref("group_nicknames") {
            if let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&raw) {
                self.group_nicknames = map;
            }
        }
        if let Some(v) = self.get_pref("minimize_to_tray") {
            self.minimize_to_tray = v == "1";
        }
        self.auto_start = crate::win_hooks::is_auto_start_enabled();
        if let Some(raw) = self.get_pref("community_win_pos") {
            if let Some((xs, ys)) = raw.split_once(',') {
                if let (Ok(x), Ok(y)) = (xs.trim().parse::<f32>(), ys.trim().parse::<f32>()) {
                    self.community.last_pos = Some(egui::pos2(x, y));
                }
            }
        }
        if let Some(raw) = self.get_pref("community_win_size") {
            if let Some((ws, hs)) = raw.split_once(',') {
                if let (Ok(w), Ok(h)) = (ws.trim().parse::<f32>(), hs.trim().parse::<f32>()) {
                    if w >= 600.0 && h >= 420.0 {
                        self.community.last_size = Some(egui::vec2(w, h));
                    }
                }
            }
        }
    }

    pub(crate) fn saved_main_window_rect(&self) -> (Option<[f32; 2]>, Option<[f32; 2]>) {
        let pos = self.get_pref("main_win_pos").and_then(|raw| {
            let (xs, ys) = raw.split_once(',')?;
            Some([xs.trim().parse::<f32>().ok()?, ys.trim().parse::<f32>().ok()?])
        });
        let size = self.get_pref("main_win_size").and_then(|raw| {
            let (ws, hs) = raw.split_once(',')?;
            let (w, h) = (ws.trim().parse::<f32>().ok()?, hs.trim().parse::<f32>().ok()?);
            (w >= 900.0 && h >= 600.0).then_some([w, h])
        });
        (pos, size)
    }

    pub(super) fn persist_main_window_rect(&self, ctx: &egui::Context) {
        let (pos, size) = ctx.input(|i| {
            let vp = i.viewport();
            if vp.maximized.unwrap_or(false) || vp.minimized.unwrap_or(false) {
                return (None, None);
            }
            let pos = vp.outer_rect.map(|r| r.min);
            let size = vp
                .inner_rect
                .filter(|r| r.width() >= 900.0 && r.height() >= 600.0)
                .map(|r| r.size());
            (pos, size)
        });
        if let Some(p) = pos {
            self.set_pref("main_win_pos", &format!("{},{}", p.x, p.y));
        }
        if let Some(s) = size {
            self.set_pref("main_win_size", &format!("{},{}", s.x, s.y));
        }
    }

    pub(crate) fn font_data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub(crate) fn select_ui_font(&mut self, preset: crate::fonts::UiFontPreset) {
        if preset == crate::fonts::UiFontPreset::Custom {
            if crate::fonts::is_font_ready(&self.data_dir, preset, &self.custom_font_path) {
                self.ui_font_preset = preset;
                self.font_needs_reload = true;
                self.save_prefs();
                self.set_notice(
                    NoticeKind::Success,
                    format!("已切换界面字体为 {}", preset.label(self.language == Language::Chinese)),
                );
            } else {
                self.ui_font_preset = crate::fonts::UiFontPreset::System;
                self.custom_font_path.clear();
                self.font_needs_reload = true;
                self.save_prefs();
                self.set_notice(
                    NoticeKind::Error,
                    "所选字体文件无效或已损坏，已回退为系统默认字体".to_owned(),
                );
            }
            return;
        }
        if crate::fonts::is_font_ready(&self.data_dir, preset, &self.custom_font_path) {
            self.ui_font_preset = preset;
            self.font_needs_reload = true;
            self.save_prefs();
            self.set_notice(
                NoticeKind::Success,
                format!("已切换界面字体为 {}", preset.label(self.language == Language::Chinese)),
            );
        } else {
            self.font_downloading = Some(preset);
            self.font_download_rx = Some(crate::fonts::spawn_font_download(
                self.data_dir.clone(),
                preset,
            ));
            self.set_notice(
                NoticeKind::Info,
                format!("正在下载字体 {} 到本地…", preset.label(self.language == Language::Chinese)),
            );
        }
    }

    pub(crate) fn poll_font_updates(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.font_download_rx {
            match rx.try_recv() {
                Ok(Ok(preset)) => {
                    self.font_download_rx = None;
                    self.font_downloading = None;
                    if crate::fonts::is_font_ready(&self.data_dir, preset, &self.custom_font_path) {
                        self.ui_font_preset = preset;
                        self.font_needs_reload = true;
                        self.save_prefs();
                        self.set_notice(
                            NoticeKind::Success,
                            format!("字体 {} 下载完成并已应用", preset.label(self.language == Language::Chinese)),
                        );
                    } else {
                        self.ui_font_preset = crate::fonts::UiFontPreset::System;
                        self.font_needs_reload = true;
                        self.save_prefs();
                        self.set_notice(
                            NoticeKind::Error,
                            format!("字体 {} 校验失败，已恢复为系统默认字体", preset.label(self.language == Language::Chinese)),
                        );
                    }
                }
                Ok(Err(err)) => {
                    self.font_download_rx = None;
                    self.font_downloading = None;
                    self.set_notice(NoticeKind::Error, err);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(200));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.font_download_rx = None;
                    self.font_downloading = None;
                }
            }
        }
        if self.font_needs_reload {
            self.font_needs_reload = false;
            let defs = crate::fonts::build_font_definitions(
                &self.data_dir,
                self.ui_font_preset,
                &self.custom_font_path,
            );
            ctx.set_fonts(defs);
        }
        let target_zoom = self.ui_font_scale.clamp(0.85, 1.30);
        if (ctx.zoom_factor() - target_zoom).abs() > 0.005 {
            ctx.set_zoom_factor(target_zoom);
        }
    }

    fn save_prefs(&self) {
        self.set_pref("dark_mode", if self.dark_mode { "1" } else { "0" });
        self.set_pref("accent_preset", self.accent_preset.as_str());
        self.set_pref("ui_font_preset", self.ui_font_preset.as_str());
        self.set_pref("custom_font_path", &self.custom_font_path);
        self.set_pref("ui_font_scale", &format!("{:.2}", self.ui_font_scale));
        self.set_pref(
            "language",
            if self.language == Language::Chinese {
                "zh"
            } else {
                "en"
            },
        );
        self.set_pref("citation_style", self.citation_style.to_key());
        self.set_pref(
            "citation_superscript",
            if self.citation_superscript { "1" } else { "0" },
        );
        self.set_pref("wordcraft_dir", &self.wordcraft_dir);
        self.set_pref("wordcraft_target_docx", &self.wordcraft_target_docx);
        self.set_pref(
            "target_engine",
            match self.target_engine {
                TargetEngine::WordCraft => "wordcraft",
                TargetEngine::MsWord => "msword",
            },
        );
        self.set_pref("recent_docs", &self.recent_docs.join("|"));
        if let Ok(json) = serde_json::to_string(&self.reader_prefs) {
            self.set_pref("reader_prefs", &json);
        }
        self.set_pref("wallpaper_mode", self.wallpaper.mode.as_str());
        self.set_pref("wallpaper_path", &self.wallpaper.image_path);
        self.set_pref(
            "wallpaper_opacity",
            &format!("{:.3}", self.wallpaper.opacity_center),
        );
        self.set_pref(
            "wallpaper_opacity_top",
            &format!("{:.3}", self.wallpaper.opacity_top),
        );
        self.set_pref(
            "wallpaper_opacity_left",
            &format!("{:.3}", self.wallpaper.opacity_left),
        );
        self.set_pref(
            "wallpaper_opacity_center",
            &format!("{:.3}", self.wallpaper.opacity_center),
        );
        self.set_pref(
            "wallpaper_opacity_right",
            &format!("{:.3}", self.wallpaper.opacity_right),
        );
        self.set_pref(
            "wallpaper_top",
            if self.wallpaper.apply_top { "1" } else { "0" },
        );
        self.set_pref(
            "wallpaper_left",
            if self.wallpaper.apply_left { "1" } else { "0" },
        );
        self.set_pref(
            "wallpaper_center",
            if self.wallpaper.apply_center {
                "1"
            } else {
                "0"
            },
        );
        self.set_pref(
            "wallpaper_right",
            if self.wallpaper.apply_right { "1" } else { "0" },
        );
        self.set_pref("dismissed_update_tag", &self.dismissed_update_tag);
        if let Ok(json) = serde_json::to_string(&self.table_columns) {
            self.set_pref("table_columns", &json);
        }
        self.set_pref(
            "minimize_to_tray",
            if self.minimize_to_tray { "1" } else { "0" },
        );
        self.set_pref("cloud_server_addr", &self.cloud_server_addr);
        self.set_pref("cloud_auth_token", &self.cloud_auth_token);
        self.set_pref("cloud_username", &self.cloud_username);
        if let Ok(json) = serde_json::to_string(&self.group_nicknames) {
            self.set_pref("group_nicknames", &json);
        }
    }

    pub(super) fn identity_for_group(&self, group_id: &str) -> crate::models::UserIdentity {
        let mut id = self.identity.clone();
        if let Some(custom) = self.group_nicknames.get(group_id) {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                id.user_name = trimmed.to_owned();
            }
        }
        id
    }

    pub(super) fn avatar_file_path(&self) -> PathBuf {
        let safe_uid: String = self
            .identity
            .user_id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        if safe_uid.is_empty() {
            self.data_dir.join("avatar.png")
        } else {
            self.data_dir.join("avatars").join(format!("{safe_uid}.png"))
        }
    }

    pub(super) fn avatar_hd_file_path(&self) -> PathBuf {
        let safe_uid: String = self
            .identity
            .user_id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        if safe_uid.is_empty() {
            self.data_dir.join("avatar_hd.png")
        } else {
            self.data_dir.join("avatars").join(format!("{safe_uid}_hd.png"))
        }
    }

    pub(super) fn reset_avatar_cache(&mut self) {
        self.avatar_loaded = false;
        self.avatar_texture = None;
        self.avatar_hd_texture = None;
    }

    pub(super) fn ensure_avatar_texture(&mut self, ctx: &egui::Context) {
        if self.avatar_loaded {
            return;
        }
        self.avatar_loaded = true;
        let path = self.avatar_file_path();
        let Ok(bytes) = fs::read(&path) else {
            self.avatar_texture = None;
            self.avatar_hd_texture = None;
            return;
        };
        let Ok(img) = image::load_from_memory(&bytes) else {
            self.avatar_texture = None;
            self.avatar_hd_texture = None;
            return;
        };
        let rgba = img.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        self.avatar_texture = Some(ctx.load_texture(
            "foliolab_user_avatar",
            color_img,
            egui::TextureOptions::LINEAR,
        ));
        // Also load HD square avatar for zoom lightbox (falls back to circular avatar.png if absent)
        if let Ok(hd_bytes) = fs::read(self.avatar_hd_file_path()) {
            if let Ok(hd_img) = image::load_from_memory(&hd_bytes) {
                let hd_rgba = hd_img.to_rgba8();
                let hd_size = [hd_rgba.width() as usize, hd_rgba.height() as usize];
                let hd_ci = egui::ColorImage::from_rgba_unmultiplied(hd_size, hd_rgba.as_raw());
                self.avatar_hd_texture = Some(ctx.load_texture(
                    "foliolab_user_avatar_hd",
                    hd_ci,
                    egui::TextureOptions::LINEAR,
                ));
            }
        }
    }

    pub(super) fn pick_and_save_avatar(&mut self, ctx: &egui::Context) {
        let Some(picked) = rfd::FileDialog::new()
            .set_title("选择头像图片")
            .add_filter("图片", &["png", "jpg", "jpeg"])
            .pick_file()
        else {
            return;
        };
        let bytes = match fs::read(&picked) {
            Ok(b) => b,
            Err(e) => {
                self.set_notice(NoticeKind::Error, format!("读取图片失败：{e}"));
                return;
            }
        };
        let img = match image::load_from_memory(&bytes) {
            Ok(i) => i,
            Err(e) => {
                self.set_notice(NoticeKind::Error, format!("无法解析图片格式：{e}"));
                return;
            }
        };
        // Center-crop to square: save HD copy (up to 512x512) for zoom lightbox + 128x128 circular avatar
        let (w, h) = (img.width(), img.height());
        let side = w.min(h).max(1);
        let cropped = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);
        let hd_side = side.min(512);
        let hd_rgba = cropped
            .resize_exact(hd_side, hd_side, image::imageops::FilterType::Lanczos3)
            .to_rgba8();
        let hd_path = self.avatar_hd_file_path();
        if let Some(parent) = hd_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = hd_rgba.save_with_format(&hd_path, image::ImageFormat::Png);
        let hd_ci = egui::ColorImage::from_rgba_unmultiplied(
            [hd_side as usize, hd_side as usize],
            hd_rgba.as_raw(),
        );
        self.avatar_hd_texture = Some(ctx.load_texture(
            "foliolab_user_avatar_hd",
            hd_ci,
            egui::TextureOptions::LINEAR,
        ));

        let mut rgba = cropped
            .resize_exact(128, 128, image::imageops::FilterType::Lanczos3)
            .to_rgba8();
        let center = 63.5_f32;
        let radius = 63.5_f32;
        for (x, y, px) in rgba.enumerate_pixels_mut() {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist >= radius {
                px[3] = 0;
            } else if dist > radius - 1.2 {
                let factor = ((radius - dist) / 1.2).clamp(0.0, 1.0);
                px[3] = ((px[3] as f32) * factor).round() as u8;
            }
        }
        let dest = self.avatar_file_path();
        if let Err(e) = rgba.save_with_format(&dest, image::ImageFormat::Png) {
            self.set_notice(NoticeKind::Error, format!("保存头像失败：{e}"));
            return;
        }
        let color_img = egui::ColorImage::from_rgba_unmultiplied([128, 128], rgba.as_raw());
        self.avatar_texture = Some(ctx.load_texture(
            "foliolab_user_avatar",
            color_img,
            egui::TextureOptions::LINEAR,
        ));
        self.avatar_loaded = true;
        self.set_notice(NoticeKind::Success, "账号头像已更新。");
    }

    pub(super) fn clear_avatar(&mut self) {
        let _ = fs::remove_file(self.avatar_file_path());
        let _ = fs::remove_file(self.avatar_hd_file_path());
        self.avatar_texture = None;
        self.avatar_hd_texture = None;
        self.avatar_loaded = true;
        self.set_notice(NoticeKind::Info, "已恢复默认字母头像。");
    }

    pub(super) fn check_for_updates(&mut self, manual: bool) {
        if self.update_checking {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.update_checking = true;
        self.update_rx = Some(rx);
        if manual {
            self.set_notice(
                NoticeKind::Info,
                if self.language == Language::Chinese {
                    "正在检查 GitHub 最新版本…"
                } else {
                    "Checking GitHub for updates…"
                },
            );
        }
        std::thread::spawn(move || {
            let res = crate::updater::fetch_latest_release();
            let _ = tx.send((manual, res));
        });
    }

    pub(super) fn start_in_app_update(&mut self, info: &crate::updater::ReleaseInfo) {
        if self.update_downloading {
            return;
        }
        let Some(asset) = info.asset.clone() else {
            let _ = open::that(&info.html_url);
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.update_downloading = true;
        self.update_dl_progress = (0, None);
        self.update_dl_error = None;
        self.update_dl_rx = Some(rx);
        std::thread::spawn(move || {
            crate::updater::download_update_exe(asset, tx);
        });
    }

    pub(super) fn poll_update(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.update_dl_rx {
            let mut finished = false;
            loop {
                match rx.try_recv() {
                    Ok(crate::updater::UpdateDownloadEvent::Progress { downloaded, total }) => {
                        self.update_dl_progress = (downloaded, total);
                    }
                    Ok(crate::updater::UpdateDownloadEvent::ReadyToRestart(tmp_exe, expected)) => {
                        finished = true;
                        self.update_downloading = false;
                        // The native updater exits the old process immediately, so eframe's
                        // normal on_exit callback cannot save the current workspace here.
                        let result = self.checkpoint_profile().and_then(|_| {
                            crate::updater::apply_update_and_relaunch(&tmp_exe, &expected)
                        });
                        match result {
                            Ok(()) => {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                std::process::exit(0);
                            }
                            Err(err) => {
                                self.update_dl_error = Some(err);
                            }
                        }
                        break;
                    }
                    Ok(crate::updater::UpdateDownloadEvent::Error(err)) => {
                        finished = true;
                        self.update_downloading = false;
                        self.update_dl_error = Some(err);
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(Duration::from_millis(60));
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        finished = true;
                        self.update_downloading = false;
                        break;
                    }
                }
            }
            if finished {
                self.update_dl_rx = None;
            }
        }
        let Some(rx) = &self.update_rx else {
            return;
        };
        match rx.try_recv() {
            Ok((manual, result)) => {
                self.update_checking = false;
                self.update_rx = None;
                let current = env!("CARGO_PKG_VERSION");
                match result {
                    Ok(info) => {
                        if crate::updater::is_newer_version(current, &info.tag_name) {
                            self.available_update = Some(info.clone());
                            // Do not pop up the update modal automatically on background checks;
                            // show a quiet badge beside "Settings" unless the user checked manually.
                            if manual {
                                self.show_update_modal = true;
                                self.set_notice(
                                    NoticeKind::Success,
                                    format!("发现新版本 {}！", info.tag_name),
                                );
                            }
                        } else if manual {
                            self.set_notice(
                                NoticeKind::Success,
                                if self.language == Language::Chinese {
                                    format!("当前已是最新版本（v{current}）。")
                                } else {
                                    format!("You are up to date (v{current}).")
                                },
                            );
                        }
                    }
                    Err(err) => {
                        if manual {
                            self.set_notice(NoticeKind::Error, err);
                        }
                    }
                }
            }
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
            Err(_) => {
                self.update_checking = false;
                self.update_rx = None;
            }
        }
    }

    fn set_notice(&mut self, kind: NoticeKind, message: impl Into<String>) {
        self.notice_kind = kind;
        self.notice = message.into();
        self.notice_expires_at = if kind == NoticeKind::Success {
            Some(Instant::now() + Duration::from_secs(5))
        } else {
            None
        };
    }

    fn start_online_metadata_search(&mut self) {
        if self.searching_online {
            return;
        }
        let Some(paper) = self.selected.clone() else {
            self.set_notice(
                NoticeKind::Error,
                if self.language == Language::Chinese {
                    "请先选择一篇文献。"
                } else {
                    "Select a paper first."
                },
            );
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.lookup_start = Some(paper.clone());
        self.searching_online = true;
        self.online_rx = Some(rx);
        self.set_notice(
            NoticeKind::Info,
            if self.language == Language::Chinese {
                "正在联网检索作者、期刊、年份与摘要…"
            } else {
                "Searching OpenAlex & Crossref for metadata & abstract…"
            },
        );
        let paper_id = paper.id;
        let title = paper.title;
        let doi = paper.doi;
        let current_journal = paper.journal;
        let pdf_path = (!paper.pdf_path.trim().is_empty()).then(|| PathBuf::from(&paper.pdf_path));
        std::thread::spawn(move || {
            let res = pdf_tools::fetch_online_metadata(
                &title,
                &doi,
                &current_journal,
                pdf_path.as_deref(),
            );
            let _ = tx.send((paper_id, res));
        });
    }
    pub(super) fn paper_needs_online_enrich(p: &Paper) -> bool {
        let title = p.title.trim();
        pdf_tools::is_junk_pdf_title(title)
            || title.contains("&#")
            || title.starts_with('[')
            || title.starts_with('(')
            || title.starts_with('（')
            || p.authors.trim().is_empty()
            || p.journal.trim().is_empty()
            || p.year.trim().is_empty()
            || p.doi.trim().is_empty()
            || p.abstract_text.trim().is_empty()
    }

    pub(super) fn papers_for_batch_enrich(&self, scope: &BatchEnrichScope) -> Vec<Paper> {
        let mut list: Vec<Paper> = match scope {
            BatchEnrichScope::Selected => self
                .papers
                .iter()
                .filter(|p| self.selected_ids.contains(&p.id))
                .cloned()
                .collect(),
            BatchEnrichScope::All | BatchEnrichScope::Collection(_) => {
                let mut rows = Vec::new();
                let sql = match scope {
                    BatchEnrichScope::Collection(_) => {
                        "WITH RECURSIVE subcols(id) AS (
                             SELECT ?1
                             UNION ALL
                             SELECT c.id FROM collections c JOIN subcols s ON c.parent_id = s.id
                         )
                         SELECT DISTINCT p.id, p.title, p.authors, p.year, p.journal,
                                p.volume, p.issue, p.pages, p.doi, p.reading_status, p.rating,
                                p.notes, p.abstract_text, p.pdf_path,
                                COALESCE(p.source_path, ''), COALESCE(p.file_hash, ''),
                                p.current_page, p.last_read_at
                         FROM papers p
                         JOIN paper_collections pc ON pc.paper_id = p.id
                         WHERE p.deleted_at IS NULL AND pc.collection_id IN (SELECT id FROM subcols)
                         ORDER BY p.id DESC"
                    }
                    _ => {
                        "SELECT id, title, authors, year, journal,
                                volume, issue, pages, doi, reading_status, rating,
                                notes, abstract_text, pdf_path,
                                COALESCE(source_path, ''), COALESCE(file_hash, ''),
                                current_page, last_read_at
                         FROM papers
                         WHERE deleted_at IS NULL
                         ORDER BY id DESC"
                    }
                };
                if let Ok(mut stmt) = self.db.prepare(sql) {
                    let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<Paper> {
                        Ok(Paper {
                            id: row.get(0)?,
                            title: row.get(1)?,
                            authors: row.get(2)?,
                            year: row.get(3)?,
                            journal: row.get(4)?,
                            volume: row.get(5)?,
                            issue: row.get(6)?,
                            pages: row.get(7)?,
                            doi: row.get(8)?,
                            reading_status: row.get(9)?,
                            rating: row.get(10)?,
                            tags: String::new(),
                            notes: row.get(11)?,
                            abstract_text: row.get(12)?,
                            pdf_path: row.get(13)?,
                            source_path: row.get(14)?,
                            file_hash: row.get(15)?,
                            current_page: row.get(16)?,
                            last_read_at: row.get(17)?,
                            collection_ids: Vec::new(),
                        })
                    };
                    if let BatchEnrichScope::Collection(cid) = scope {
                        if let Ok(iter) = stmt.query_map([*cid], map_row) {
                            rows.extend(iter.flatten());
                        }
                    } else if let Ok(iter) = stmt.query_map([], map_row) {
                        rows.extend(iter.flatten());
                    }
                }
                rows
            }
        };
        if self.batch_enrich_skip_complete {
            list.retain(Self::paper_needs_online_enrich);
        }
        list
    }

    pub(super) fn start_batch_online_enrich(&mut self, scope: BatchEnrichScope) {
        if self.batch_enrich.is_some() {
            return;
        }
        let targets = self.papers_for_batch_enrich(&scope);
        if targets.is_empty() {
            self.set_notice(
                NoticeKind::Info,
                if self.language == Language::Chinese {
                    "当前范围内所有文献信息已完整，无需重复补全。"
                } else {
                    "All papers in scope already have complete metadata."
                },
            );
            return;
        }
        let total = targets.len();
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = cancel.clone();
        self.batch_enrich = Some(BatchEnrichState {
            total,
            done: 0,
            updated: 0,
            failed: 0,
            current_title: targets[0].title.clone(),
            cancel,
            rx,
        });
        std::thread::spawn(move || {
            let mut cancelled = false;
            for (idx, paper) in targets.into_iter().enumerate() {
                if cancel_worker.load(Ordering::Acquire) {
                    cancelled = true;
                    break;
                }
                let _ = tx.send(BatchEnrichEvent::Started {
                    index: idx,
                    title: paper.title.clone(),
                });
                let pdf_path =
                    (!paper.pdf_path.trim().is_empty()).then(|| PathBuf::from(&paper.pdf_path));
                match pdf_tools::fetch_online_metadata(
                    &paper.title,
                    &paper.doi,
                    &paper.journal,
                    pdf_path.as_deref(),
                ) {
                    Ok(meta) => {
                        let _ = tx.send(BatchEnrichEvent::Updated {
                            original: Box::new(paper),
                            meta,
                        });
                    }
                    Err(_) => {
                        let _ = tx.send(BatchEnrichEvent::Failed { paper_id: paper.id });
                    }
                }
                if cancel_worker.load(Ordering::Acquire) {
                    cancelled = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(650));
            }
            let _ = tx.send(BatchEnrichEvent::Finished { cancelled });
        });
    }

    pub(super) fn poll_batch_enrich(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        let mut finished_cancelled = None;
        if let Some(state) = self.batch_enrich.as_mut() {
            while let Ok(ev) = state.rx.try_recv() {
                match ev {
                    BatchEnrichEvent::Started { index, title } => {
                        state.done = index;
                        state.current_title = title;
                    }
                    BatchEnrichEvent::Updated { original, meta } => {
                        state.done = (state.done + 1).min(state.total);
                        events.push((original, meta));
                    }
                    BatchEnrichEvent::Failed { .. } => {
                        state.done = (state.done + 1).min(state.total);
                        state.failed += 1;
                    }
                    BatchEnrichEvent::Finished { cancelled } => {
                        finished_cancelled = Some(cancelled);
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_millis(80));
        }
        let mut newly_updated = 0usize;
        let mut newly_unchanged = 0usize;
        for (original, meta) in events {
            match self.apply_batch_paper_metadata(&original, meta) {
                Ok(true) => newly_updated += 1,
                Ok(false) => newly_unchanged += 1,
                Err(err) => {
                    newly_unchanged += 1;
                    self.set_notice(NoticeKind::Error, err);
                }
            }
        }
        if let Some(state) = self.batch_enrich.as_mut() {
            state.updated += newly_updated;
            state.failed += newly_unchanged;
        }
        if let Some(cancelled) = finished_cancelled {
            let (updated, failed) = self
                .batch_enrich
                .take()
                .map(|s| (s.updated, s.failed))
                .unwrap_or((0, 0));
            let _ = self.reload();
            let msg = if self.language == Language::Chinese {
                if cancelled {
                    format!("已停止批量补全：实际更新 {updated} 篇，未命中/无变化 {failed} 篇。")
                } else {
                    format!("批量联网补全完成：实际更新 {updated} 篇，未命中/无变化 {failed} 篇。")
                }
            } else if cancelled {
                format!("Batch enrichment stopped: updated {updated}, missed/unchanged {failed}.")
            } else {
                format!("Batch enrichment complete: updated {updated}, missed/unchanged {failed}.")
            };
            self.set_notice(
                if updated > 0 {
                    NoticeKind::Success
                } else {
                    NoticeKind::Info
                },
                msg,
            );
        }
    }
}

impl Drop for PaperApp {
    fn drop(&mut self) {
        crate::win_hooks::remove_tray_icon();
    }
}
