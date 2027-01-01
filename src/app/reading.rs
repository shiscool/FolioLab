use super::*;
use crate::models::{now, valid_hash, PdfAnnotation};
use crate::reader::{ReaderAction, ReaderContent, ReaderState, ReaderTabInfo};

#[derive(Clone)]
pub(super) enum AnnHistoryOp {
    Created(PdfAnnotation),
    Deleted(PdfAnnotation),
    Edited {
        before: PdfAnnotation,
        after: PdfAnnotation,
    },
}

pub(super) struct Reading {
    pub view: ReaderState,
    pub personal_id: Option<i64>,
    pub annotations: Vec<PdfAnnotation>,
    pub messages: Vec<crate::models::ChatMessage>,
    pub undo_stack: Vec<AnnHistoryOp>,
    pub redo_stack: Vec<AnnHistoryOp>,
}

impl Reading {
    pub(super) fn chat_key(&self) -> String {
        let sha = &self.view.paper_sha256;
        if let Some(id) = self.personal_id {
            format!("reader:personal:{id}:{sha}")
        } else if let Some(id) = &self.view.community_id {
            format!("reader:community:{id}:{sha}")
        } else {
            format!(
                "reader:group:{}:{}:{sha}",
                self.view.group_id.as_deref().unwrap_or_default(),
                self.view.room_id.as_deref().unwrap_or_default(),
            )
        }
    }

    pub(super) fn key(&self) -> egui::Id {
        egui::Id::new((
            self.personal_id,
            &self.view.group_id,
            &self.view.room_id,
            &self.view.community_id,
        ))
    }
}
#[derive(Default)]
pub(super) struct WindowTabs {
    pub left: Vec<Reading>,
    pub right: Vec<Reading>,
    pub(super) split: Option<egui::Id>,
    source: Option<sources::Pending>,
    pending: Option<Receiver<Result<Paper, String>>>,
}

impl WindowTabs {
    pub(super) fn swap_with(&mut self, app: &mut PaperApp) {
        std::mem::swap(&mut self.left, &mut app.reader_tabs_left);
        std::mem::swap(&mut self.right, &mut app.reader_tabs_right);
        std::mem::swap(&mut self.split, &mut app.split_reader);
        std::mem::swap(&mut self.source, &mut app.sources.pending);
        std::mem::swap(&mut self.pending, &mut app.open_rx);
    }
}
impl Reading {
    pub(super) fn bookmarks(
        &mut self,
        db: &Connection,
        owner: &str,
        change: Option<database::bookmarks::Change>,
    ) -> Result<(), String> {
        let scope = database::bookmarks::Scope {
            owner,
            hash: &self.view.paper_sha256,
            paper: self.personal_id,
            room: self.view.room_id.as_deref(),
            community: self.view.community_id.as_deref(),
        };
        if let Some(operation) = change {
            scope.change(db, self.view.page_count, operation)?;
        }
        self.view.bookmarks = scope.load(db)?;
        Ok(())
    }
}

impl PaperApp {
    pub(super) fn open_paper(&mut self, paper: &Paper) -> Result<(), String> {
        if paper.pdf_path.trim().is_empty() {
            return Err("该文献尚未关联 PDF 附件。".into());
        }
        self.open_rx = None;
        self.open_detached_pending = false;
        if valid_hash(&paper.file_hash) {
            return self.open_private_reader(paper);
        }
        // Pre-V6 libraries may have attachments without a stored hash.
        let mut paper = paper.clone();
        let (tx, rx) = mpsc::channel();
        self.open_rx = Some(rx);
        self.set_notice(NoticeKind::Info, "正在识别 PDF 文件…");
        std::thread::spawn(move || {
            let result = pdf_tools::file_hash(Path::new(&paper.pdf_path)).map(|hash| {
                paper.file_hash = hash;
                paper
            });
            let _ = tx.send(result);
        });
        Ok(())
    }

    /// Open a personal-library paper in its own OS window. All UI entry points
    /// use this path; `open_paper` remains for the in-window tab restoration
    /// and legacy workspace snapshots.
    pub(super) fn open_paper_detached(&mut self, paper: &Paper) -> Result<(), String> {
        if paper.pdf_path.trim().is_empty() {
            return Err("该文献尚未关联 PDF 附件。".into());
        }
        self.open_rx = None;
        if valid_hash(&paper.file_hash) {
            self.open_detached_pending = false;
            return self.open_private_reader_detached(paper);
        }
        let mut paper = paper.clone();
        let (tx, rx) = mpsc::channel();
        self.open_rx = Some(rx);
        self.open_detached_pending = true;
        self.set_notice(NoticeKind::Info, "正在识别 PDF 文件…");
        std::thread::spawn(move || {
            let result = pdf_tools::file_hash(Path::new(&paper.pdf_path)).map(|hash| {
                paper.file_hash = hash;
                paper
            });
            let _ = tx.send(result);
        });
        Ok(())
    }

    pub(super) fn poll_reader_open(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.open_rx else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(30));
                return;
            }
            Err(_) => Err("无法读取 PDF 文件".into()),
        };
        self.open_rx = None;
        let detached = std::mem::take(&mut self.open_detached_pending);
        let result = result.and_then(|paper| {
            let changed = self
                .db
                .execute(
                    "UPDATE papers SET file_hash=?1 WHERE id=?2 AND pdf_path=?3",
                    params![paper.file_hash, paper.id, paper.pdf_path],
                )
                .map_err(|e| e.to_string())?;
            if changed == 0 {
                return Err("文献记录已改变，请重新选择。".into());
            }
            if detached {
                self.open_private_reader_detached(&paper)
            } else {
                self.open_private_reader(&paper)
            }
        });
        if let Err(err) = result {
            self.set_notice(NoticeKind::Error, err);
        }
    }

    fn mark_read(&mut self, paper: &Paper) -> Result<(), String> {
        self.db.execute("UPDATE papers SET last_read_at=CURRENT_TIMESTAMP, reading_status=CASE WHEN reading_status='To read' THEN 'Reading' ELSE reading_status END WHERE id=?1",[paper.id]).map_err(|e|e.to_string())?;
        self.reload()?;
        if let Some(selected) = self.selected.as_mut().filter(|p| p.id == paper.id) {
            if selected.reading_status == "To read" {
                selected.reading_status = "Reading".into();
            }
            selected.last_read_at = self
                .papers
                .iter()
                .find(|p| p.id == paper.id)
                .and_then(|p| p.last_read_at.clone());
            selected.file_hash = paper.file_hash.clone();
        }
        Ok(())
    }

    pub(super) fn reader_tab_count(&self) -> usize {
        self.reader_tabs_left.len()
            + usize::from(self.reader.is_some())
            + self.reader_tabs_right.len()
    }

    pub(super) fn current_group_tab(&self) -> Option<String> {
        self.reader.as_ref().and_then(|r| r.view.group_id.clone())
    }

    pub(super) fn update_tab_presence(&self, previous: Option<String>) {
        let active = self.current_group_tab();
        if let Some(old) = previous.filter(|g| Some(g) != active.as_ref()) {
            self.report_reading(&old);
        }
        if let Some(group) = active {
            self.report_reading(&group);
        }
    }

    pub(super) fn switch_reader_tab(&mut self, target_idx: usize) {
        if target_idx >= self.reader_tab_count() {
            return;
        }
        let previous_group = self.current_group_tab();
        if self.split_reader.is_some()
            && self
                .reader_tabs_left
                .iter()
                .chain(self.reader.iter())
                .chain(self.reader_tabs_right.iter())
                .nth(target_idx)
                .map(Reading::key)
                == self.split_reader
        {
            if let Some(main) = self.reader.as_mut() {
                main.view.reanchor_page();
            }
            self.split_reader = self.reader.as_ref().map(Reading::key);
        }
        let keep_outline = self.reader.as_ref().is_some_and(|r| r.view.show_outline);
        let keep_left_tab = self
            .reader
            .as_ref()
            .map_or(crate::reader::ReaderLeftTab::Library, |r| r.view.left_tab);
        let keep_lib_search = self
            .reader
            .as_ref()
            .map(|r| r.view.library_search.clone())
            .unwrap_or_default();
        let mut all = std::mem::take(&mut self.reader_tabs_left);
        if let Some(cur) = self.reader.take() {
            all.push(cur);
        }
        all.extend(std::mem::take(&mut self.reader_tabs_right));
        let mut right = all.split_off(target_idx + 1);
        let mut active = all.pop();
        if let Some(r) = active.as_mut() {
            if self.split_reader.is_some() {
                r.view.prepare_comparison();
            }
            r.view.show_outline = keep_outline;
            r.view.left_tab = keep_left_tab;
            r.view.library_search = keep_lib_search;
        }
        self.reader_tabs_left = all;
        self.reader = active;
        self.reader_tabs_right.append(&mut right);
        self.reader_hidden = false;
        self.update_tab_presence(previous_group);
    }

    pub(super) fn close_reader_tab(&mut self, idx: usize) {
        if idx >= self.reader_tab_count() {
            return;
        }
        let previous_group = self.current_group_tab();
        let keep_outline = self.reader.as_ref().is_some_and(|r| r.view.show_outline);
        let keep_left_tab = self
            .reader
            .as_ref()
            .map_or(crate::reader::ReaderLeftTab::Library, |r| r.view.left_tab);
        let keep_lib_search = self
            .reader
            .as_ref()
            .map(|r| r.view.library_search.clone())
            .unwrap_or_default();
        let mut all = std::mem::take(&mut self.reader_tabs_left);
        let active_idx = all.len();
        if let Some(cur) = self.reader.take() {
            all.push(cur);
        }
        all.extend(std::mem::take(&mut self.reader_tabs_right));
        if idx < all.len() {
            all.remove(idx);
        }
        if all.is_empty() {
            self.split_reader = None;
            self.reader_hidden = false;
            self.update_tab_presence(previous_group);
            return;
        }
        let next_idx = if idx < active_idx {
            active_idx.saturating_sub(1)
        } else {
            active_idx.min(all.len() - 1)
        };
        let mut right = all.split_off(next_idx + 1);
        let mut active = all.pop();
        if let Some(r) = active.as_mut() {
            r.view.show_outline = keep_outline;
            r.view.left_tab = keep_left_tab;
            r.view.library_search = keep_lib_search;
        }
        self.reader_tabs_left = all;
        self.reader = active;
        self.reader_tabs_right.append(&mut right);
        if idx == active_idx {
            self.update_tab_presence(previous_group);
        }
    }

    fn find_open_tab_by_paper(&self, paper_id: i64, sha256: &str) -> Option<usize> {
        let matches = |r: &Reading| {
            r.personal_id == Some(paper_id)
                || (r.personal_id.is_some() && !sha256.is_empty() && r.view.paper_sha256 == sha256)
        };
        if let Some(i) = self.reader_tabs_left.iter().position(matches) {
            return Some(i);
        }
        if self.reader.as_ref().is_some_and(matches) {
            return Some(self.reader_tabs_left.len());
        }
        if let Some(i) = self.reader_tabs_right.iter().position(matches) {
            return Some(self.reader_tabs_left.len() + usize::from(self.reader.is_some()) + i);
        }
        None
    }

    fn build_private_reader(&mut self, paper: &Paper) -> Result<Reading, String> {
        let keep_outline = self.reader.as_ref().is_some_and(|r| r.view.show_outline);
        let keep_left_tab = self
            .reader
            .as_ref()
            .map_or(crate::reader::ReaderLeftTab::Library, |r| r.view.left_tab);
        let keep_lib_search = self
            .reader
            .as_ref()
            .map(|r| r.view.library_search.clone())
            .unwrap_or_default();
        let annotations = database::annotations(&self.db, &paper.file_hash, None)?;
        self.mark_read(paper)?;
        let mut view = ReaderState::open(
            paper.title.clone(),
            paper.file_hash.clone(),
            paper.pdf_path.clone().into(),
            (paper.current_page.max(1) - 1) as usize,
            None,
            None,
        );
        view.show_outline = keep_outline;
        view.left_tab = keep_left_tab;
        view.library_search = keep_lib_search;
        let mut reader = Reading {
            view,
            personal_id: Some(paper.id),
            annotations,
            messages: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        reader.bookmarks(&self.db, &self.identity.user_id, None)?;
        Ok(reader)
    }

    pub(super) fn push_detached_reader(&mut self, reading: Reading) -> egui::ViewportId {
        let id = egui::ViewportId::from_hash_of(("detached_reader", uuid::Uuid::new_v4()));
        self.detached
            .push((id, reading, WindowTabs::default()));
        self.focus_viewport = Some(id);
        id
    }

    fn open_private_reader(&mut self, paper: &Paper) -> Result<(), String> {
        if let Some(existing_idx) = self.find_open_tab_by_paper(paper.id, &paper.file_hash) {
            self.switch_reader_tab(existing_idx);
            self.notice.clear();
            return Ok(());
        }
        let reader = self.build_private_reader(paper)?;
        let previous_group = self.current_group_tab();
        if let Some(prev) = self.reader.take() {
            self.reader_tabs_left.push(prev);
        }
        self.reader = Some(reader);
        self.reader_hidden = false;
        self.update_tab_presence(previous_group);
        self.notice.clear();
        Ok(())
    }

    pub(super) fn open_private_reader_detached(&mut self, paper: &Paper) -> Result<(), String> {
        let existing = self.detached.iter().find_map(|(id, reader, _)| {
            (reader.personal_id == Some(paper.id)
                || (reader.personal_id.is_some()
                    && !paper.file_hash.is_empty()
                    && reader.view.paper_sha256.eq_ignore_ascii_case(&paper.file_hash)))
                .then_some(*id)
        });
        if let Some(id) = existing {
            self.focus_viewport = Some(id);
            self.notice.clear();
            return Ok(());
        }
        let reader = self.build_private_reader(paper)?;
        self.push_detached_reader(reader);
        self.notice.clear();
        Ok(())
    }

    /// Resolve saved IDs against the current pool and its current access rules.
    /// Never persist a path supplied by a chat message or a workspace snapshot.
    pub(super) fn local_pool_pdf(&self, paper_id: &str, hash: &str) -> Option<(String, PathBuf)> {
        let db = self.community.db.as_ref()?;
        let (pool_id, title, path): (String, String, String) = db
            .query_row(
                "SELECT pool_id, title, pdf_path FROM public_pool_papers
             WHERE id=?1 AND (sha256=?2 COLLATE NOCASE OR sha256='') AND pdf_path<>''",
                params![paper_id, hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok()?;
        let pool = self.community.pools.iter().find(|p| p.id == pool_id)?;
        self.community
            .can_access_pool(pool)
            .then(|| (title, PathBuf::from(path)))
    }

    pub(super) fn community_reader(
        &self,
        paper_id: &str,
        title: &str,
        hash: String,
        path: PathBuf,
    ) -> Result<Reading, String> {
        let annotations = database::annotations(&self.db, &hash, None)?;
        let mut view = ReaderState::open(title.to_owned(), hash, path, 0, None, None);
        view.community_id = Some(paper_id.to_owned());
        let mut reader = Reading {
            view,
            personal_id: None,
            annotations,
            messages: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        reader.bookmarks(&self.db, &self.identity.user_id, None)?;
        Ok(reader)
    }

    pub(super) fn open_community_pdf(
        &mut self,
        paper_id: &str,
        title: &str,
        doi: &str,
        sha256: &str,
        pdf_path: &str,
    ) -> Result<(), String> {
        let mut path = PathBuf::from(pdf_path);
        let mut hash = sha256.to_owned();
        // Legacy fallback (Image #12): if an older pool entry has empty/missing pdf_path,
        // automatically look up the local personal library by sha256 -> doi -> title and backfill!
        if !path.is_file() {
            let found: Option<(String, String)> = (|| {
                if !sha256.trim().is_empty() {
                    if let Ok(Some(pair)) = self
                        .db
                        .query_row(
                            "SELECT pdf_path, file_hash FROM papers WHERE file_hash = ?1 AND pdf_path != '' LIMIT 1",
                            [sha256.trim()],
                            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                        )
                        .optional()
                    {
                        if Path::new(&pair.0).is_file() {
                            return Some(pair);
                        }
                    }
                }
                if !doi.trim().is_empty() {
                    if let Ok(Some(pair)) = self
                        .db
                        .query_row(
                            "SELECT pdf_path, file_hash FROM papers WHERE LOWER(TRIM(doi)) = LOWER(TRIM(?1)) AND pdf_path != '' LIMIT 1",
                            [doi.trim()],
                            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                        )
                        .optional()
                    {
                        if Path::new(&pair.0).is_file() {
                            return Some(pair);
                        }
                    }
                }
                if !title.trim().is_empty() {
                    if let Ok(Some(pair)) = self
                        .db
                        .query_row(
                            "SELECT pdf_path, file_hash FROM papers WHERE LOWER(TRIM(title)) = LOWER(TRIM(?1)) AND pdf_path != '' LIMIT 1",
                            [title.trim()],
                            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                        )
                        .optional()
                    {
                        if Path::new(&pair.0).is_file() {
                            return Some(pair);
                        }
                    }
                }
                None
            })();
            if let Some((local_pdf, local_hash)) = found {
                let uid = self.identity.user_id.clone();
                if let Ok((new_hash, new_path)) =
                    self.community
                        .backfill_pool_paper_pdf(paper_id, Path::new(&local_pdf), &uid)
                {
                    path = PathBuf::from(new_path);
                    hash = if !new_hash.is_empty() {
                        new_hash
                    } else {
                        local_hash
                    };
                } else {
                    path = PathBuf::from(local_pdf);
                    hash = local_hash;
                }
            }
        }
        if !path.is_file() {
            return Err("未找到本地 PDF 文件：若是旧版本上传或他人共享，请重新上传或等待云端拉取。".into());
        }
        let hash = if valid_hash(&hash) {
            hash
        } else {
            pdf_tools::file_hash(&path)?
        };
        let reading = self.community_reader(paper_id, title, hash, path)?;
        // Open in a dedicated standalone Reader window so the user stays seamlessly in the Community window too
        let vp_id = egui::ViewportId::from_hash_of(("community_pdf_reader", pdf_path, now()));
        self.focus_viewport = Some(vp_id);
        self.detached.push((vp_id, reading, WindowTabs::default()));
        Ok(())
    }

    pub(super) fn open_external(&mut self, paper: &Paper) -> Result<(), String> {
        open::that(&paper.pdf_path).map_err(|e| e.to_string())?;
        self.mark_read(paper)
    }

    pub(super) fn draw_detached(&mut self, ctx: &egui::Context, _p: &ThemePalette, zh: bool) {
        if self.detached.is_empty() {
            return;
        }
        let main = self.reader.take();
        let hidden = self.reader_hidden;
        let focus_id = self.focus_viewport.take();
        let dark = self.dark_mode;
        let accent = self.accent_preset;
        for (id, doc, mut tabs) in std::mem::take(&mut self.detached) {
            tabs.swap_with(self);
            let builder = egui::ViewportBuilder::default()
                .with_title(&doc.view.paper_title)
                .with_decorations(false)
                .with_transparent(false)
                .with_inner_size([1040., 800.])
                .with_min_inner_size([720., 480.]);
            self.reader = Some(doc);
            self.reader_hidden = false;
            ctx.show_viewport_immediate(id, builder, |child, _| {
                let theme_key = egui::Id::new(("detached_reader_theme", id));
                let prev_theme = child
                    .data(|d| d.get_temp::<(bool, crate::theme::AccentPreset)>(theme_key));
                let cp = if prev_theme != Some((dark, accent)) {
                    child.data_mut(|d| d.insert_temp(theme_key, (dark, accent)));
                    crate::theme::apply_theme_with_accent(child, dark, accent)
                } else {
                    ThemePalette::for_mode_with_accent(dark, accent)
                };
                child
                    .layer_painter(egui::LayerId::background())
                    .rect_filled(child.screen_rect(), 0.0, cp.canvas);
                crate::win_hooks::sync_window_and_flush_emojis(child);
                crate::theme::handle_window_resize_edges(child);
                if focus_id == Some(id) {
                    child.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    child.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    child.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                if child.input(|i| i.viewport().close_requested()) {
                    self.reader = None;
                } else {
                    self.poll_reader_open(child);
                    self.poll_source(child);
                    self.reader_ui(child, &cp, zh);
                }
            });
            tabs.swap_with(self);
            if let Some(doc) = self.reader.take() {
                self.detached.push((id, doc, tabs));
            }
        }
        self.reader = main;
        self.reader_hidden = hidden;
    }
    pub(super) fn reader_ui(&mut self, ctx: &egui::Context, p: &ThemePalette, is_zh: bool) {
        if self.reader_catalog_dirty {
            self.reader_catalog_dirty = false;
            if let Err(err) = self.reload_reader_catalog() {
                self.reader_catalog.clear();
                self.set_notice(NoticeKind::Error, err.to_string());
            }
        }
        let offline = self
            .reader
            .as_ref()
            .and_then(|r| r.view.group_id.as_ref())
            .is_some_and(|group| !self.lan.online.contains(group));
        if offline || !self.notice.is_empty() || !self.lan.jobs.is_empty() {
            egui::TopBottomPanel::bottom("reader_events")
                .frame(egui::Frame::NONE.fill(p.sidebar).inner_margin(6))
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if offline {
                            ui.colored_label(p.warning, "群组离线，批注和消息将在重连后同步。");
                        }
                        if let Some(job) = self.lan.current_job() {
                            ui.spinner();
                            ui.weak(format!(
                                "{} · {}%",
                                job.label,
                                job.progress.load(std::sync::atomic::Ordering::Relaxed)
                            ));
                        }
                        if !self.notice.is_empty() {
                            ui.colored_label(
                                match self.notice_kind {
                                    NoticeKind::Error => p.error,
                                    NoticeKind::Success => p.success,
                                    NoticeKind::Info => p.muted,
                                },
                                &self.notice,
                            );
                            if ui.small_button("×").clicked() {
                                self.notice.clear();
                            }
                        }
                    });
                });
        }
        let ai_ready = !self.ai.client.config.model.trim().is_empty()
            && self.ai.client.config.endpoint().is_ok();
        let ai_busy = self.ai.job.is_some();
        let reader_paper_key = {
            let Some(reader) = &self.reader else {
                return;
            };
            let reader_paper_key = reader.chat_key();
            self.activate_saved_chat(&reader_paper_key);
            reader_paper_key
        };
        let ai_model = self.ai.client.config.model.as_str();
        let translate_busy = self.ai.translate_job.is_some();
        let translate_status = self.ai.translate_job.as_ref().map(|j| {
            j.progress.map_or_else(
                || j.label.clone(),
                |(n, total)| format!("{} ({n}/{total})", j.label),
            )
        });

        // Build tab list & library drawer entries before borrowing active reader mutably
        let mut open_tabs = Vec::with_capacity(self.reader_tab_count());
        let mut open_ids = HashSet::new();
        for r in &self.reader_tabs_left {
            if let Some(id) = r.personal_id {
                open_ids.insert(id);
            }
            open_tabs.push(ReaderTabInfo {
                title: r.view.paper_title.clone(),
                active: false,
            });
        }
        let active_personal_id = self.reader.as_ref().and_then(|r| r.personal_id);
        if let Some(r) = &self.reader {
            if let Some(id) = r.personal_id {
                open_ids.insert(id);
            }
            open_tabs.push(ReaderTabInfo {
                title: r.view.paper_title.clone(),
                active: true,
            });
        }
        for r in &self.reader_tabs_right {
            if let Some(id) = r.personal_id {
                open_ids.insert(id);
            }
            open_tabs.push(ReaderTabInfo {
                title: r.view.paper_title.clone(),
                active: false,
            });
        }
        for entry in &mut self.reader_catalog {
            entry.is_open = open_ids.contains(&entry.id);
            entry.is_active = active_personal_id == Some(entry.id);
        }

        let group_identity = self
            .reader
            .as_ref()
            .and_then(|r| r.view.group_id.as_deref())
            .map(|g| self.identity_for_group(g))
            .unwrap_or_else(|| self.identity.clone());
        let (mut action, reader_sha, reader_paper_key) = {
            let Some(reader) = self.reader.as_mut() else {
                return;
            };
            let reader_sha = reader.view.paper_sha256.clone();
            let page_translations = self.ai.page_translations.get(&reader_sha);
            let ai_messages = &self.ai.chat_history;
            let display_models = self.ai.display_models();
            let data = ReaderContent {
                identity: &group_identity,
                annotations: &reader.annotations,
                chat_messages: &reader.messages,
                online_members: reader
                    .view
                    .group_id
                    .as_ref()
                    .and_then(|g| self.lan.members.get(g))
                    .map_or(&[], Vec::as_slice),
                can_moderate: self.groups.iter().any(|g| {
                    Some(&g.id) == reader.view.group_id.as_ref()
                        && (matches!(g.role.as_str(), "host" | "cloud_host")
                            || self
                                .lan
                                .admins
                                .get(&g.id)
                                .and_then(|m| m.get(&self.identity.user_id))
                                .is_some_and(|a| a.rights.moderate))
                }),
                ai_messages,
                block_reader_keys: self.show_settings_modal || self.ai.history.open,
                ai_ready,
                ai_busy,
                ai_endpoint: &self.ai.client.config.base_url,
                ai_model,
                ai_reasoning_effort: &self.ai.client.config.reasoning_effort,
                ai_models: &display_models,
                dark_mode: self.dark_mode,
                prefs: &self.reader_prefs,
                open_tabs: &open_tabs,
                collection_counts: &self.counts.collections,
                library_entries: &self.reader_catalog,
                collections: &self.collections,
                selection_source: &self.ai.selection_source,
                selection_result: &self.ai.selection_result,
                selection_is_translate: self.ai.selection_is_translate,
                page_translations,
                translate_busy,
                translate_status,
            };
            let mut reference = None;
            if let Some(key) = self.split_reader {
                let active = self.reader_tabs_left.len();
                if let Some((i, other)) = self
                    .reader_tabs_left
                    .iter_mut()
                    .chain(self.reader_tabs_right.iter_mut())
                    .enumerate()
                    .find(|(_, r)| r.key() == key)
                {
                    reference = Some(crate::reader::Reference {
                        view: &mut other.view,
                        annotations: &other.annotations,
                        personal_id: other.personal_id,
                        tab: if i < active { i } else { i + 1 },
                    });
                } else if self.open_rx.is_none() {
                    self.split_reader = None;
                }
            }
            let view = &mut reader.view;
            let target = view.group_id.as_ref().map(|g| {
                serde_json::json!([
                    self.cloud_server_addr,
                    group_identity.user_id,
                    g,
                    view.room_id,
                    view.paper_sha256
                ])
                .to_string()
            });
            if view.draft_target != target {
                let saved = target.as_ref().and_then(|key| {
                    self.db
                        .query_row(
                            "SELECT draft FROM reading_drafts WHERE target=?1",
                            [key],
                            |r| r.get::<_, String>(0),
                        )
                        .ok()
                });
                (view.chat_draft, view.chat_ref_page, view.chat_ref_ann_id) = saved
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default();
                view.draft_target = target;
            }
            let before = (
                view.chat_draft.clone(),
                view.chat_ref_page,
                view.chat_ref_ann_id.clone(),
            );
            let action = view.show(ctx, p, is_zh, data, reference);
            if let Some(target) = &view.draft_target {
                let after = (&view.chat_draft, view.chat_ref_page, &view.chat_ref_ann_id);
                if after != (&before.0, before.1, &before.2) {
                    let result = if after.0.is_empty() && after.1.is_none() && after.2.is_none() {
                        self.db
                            .execute("DELETE FROM reading_drafts WHERE target=?1", [target])
                    } else {
                        self.db.execute(
                            "INSERT OR REPLACE INTO reading_drafts VALUES(?1,?2)",
                            params![target, serde_json::json!(after).to_string()],
                        )
                    };
                    if let Err(err) = result {
                        self.notice = format!("讨论草稿保存失败：{err}");
                    }
                }
            }
            (action, reader_sha, reader_paper_key)
        };
        if let Some(link) = action.source_link.take() {
            self.follow_source_detached(&reader_paper_key, link);
        }
        if action.show_ai_history || action.clear_ai_chat {
            self.show_history(&reader_paper_key, action.clear_ai_chat);
        }
        if let Some(model) = action.select_ai_model.take() {
            self.ai.client.config.model = model.clone();
            let _ = self.save_ai();
            self.set_notice(NoticeKind::Info, format!("已切换 AI 模型：{model}"));
        }
        if let Some(effort) = action.select_reasoning_effort.take() {
            self.ai.client.config.reasoning_effort = effort;
            let _ = self.save_ai();
        }
        if action.refresh_ai_models {
            if self.ai.job.is_none() {
                self.ai.list_models();
            } else {
                self.set_notice(NoticeKind::Error, "已有 AI 任务正在进行。");
            }
        }
        if action.clear_translation {
            if let Some(r) = self.reader.as_mut() {
                r.view.explained = None;
            }
            self.ai.clear_selection();
        }
        if action.cancel_ai_job {
            self.ai.cancel();
            self.set_notice(NoticeKind::Info, self.ai.feedback.clone());
        }
        if action.cancel_translate_job {
            self.ai.cancel_translation();
            self.set_notice(NoticeKind::Info, self.ai.feedback.clone());
        }
        if let Some(engine) = action.set_translate_engine {
            self.reader_prefs.translate_engine = engine;
            self.save_prefs();
        }
        if let Some(split) = action.set_translate_split {
            self.reader_prefs.translate_split = split;
            self.save_prefs();
        }
        if action.open_ai_settings {
            self.settings_tab = SettingsTab::Ai;
            self.show_settings_modal = true;
        }
        if action.open_reader_settings {
            self.settings_tab = SettingsTab::Reader;
            self.show_settings_modal = true;
        }
        if action.translate_current_page
            || action.translate_page.is_some()
            || action.translate_full_doc
        {
            if self.ai.translate_job.is_none() {
                let extracted = self.reader.as_mut().map(|reader| {
                    let target_page = action.translate_page.unwrap_or(reader.view.current_page);
                    let single = (action.translate_current_page || action.translate_page.is_some())
                        .then_some(target_page);
                    reader.view.right_tab = crate::reader::ReaderRightTab::Translate;
                    if self.reader_prefs.translate_split
                        != crate::reader::TranslateSplitLayout::SidebarOnly
                    {
                        reader.view.show_bilingual_split = true;
                    }
                    (target_page, reader.view.extract_layouts(single))
                });
                if let Some((target_page, layouts_rx)) = extracted {
                    let prefer_google = self.reader_prefs.translate_engine
                        == crate::reader::TranslateEngine::Google;
                    self.ai
                        .translate_pages(reader_sha, layouts_rx, target_page, prefer_google);
                }
            } else {
                self.set_notice(NoticeKind::Error, "已有全文翻译任务正在进行。");
            }
        }
        if let Some(question) = action.ask_ai_question.take() {
            if let Some(reader) = self.reader.as_mut() {
                reader.view.right_tab = crate::reader::ReaderRightTab::AskAi;
            }
            if self.ai.job.is_none() {
                let scope = self
                    .reader
                    .as_mut()
                    .map(|r| std::mem::take(&mut r.view.ai_scope))
                    .unwrap_or_default();
                let ctx_text = if let Some(reader) = self.reader.as_ref() {
                    self.ai.scope.history = scope.history;
                    let mut ctx_parts = Vec::new();
                    if let Some(paper) = reader
                        .personal_id
                        .filter(|_| scope.notes)
                        .and_then(|id| self.reader_paper(id).ok())
                    {
                        if !paper.notes.trim().is_empty() {
                            ctx_parts.push(format!("个人笔记：{}", paper.notes));
                        }
                    }
                    let ann_lines: Vec<String> = reader
                        .annotations
                        .iter()
                        .filter(|a| scope.annotations && a.deleted_at.is_none())
                        .take(12)
                        .map(|a| {
                            format!(
                                "[p.{}] 原文：{} | 批注：{}",
                                a.page_index + 1,
                                a.selected_text.trim(),
                                a.comment.trim()
                            )
                        })
                        .collect();
                    if !ann_lines.is_empty() {
                        ctx_parts.push(format!("用户批注：\n{}", ann_lines.join("\n")));
                    }
                    ctx_parts.join("\n")
                } else {
                    String::new()
                };
                let pdf_path = self
                    .reader
                    .as_ref()
                    .filter(|_| scope.pdf)
                    .map(|r| r.view.pdf_path.clone());
                self.ask_with_history(reader_paper_key, ctx_text, pdf_path, question);
            } else {
                self.set_notice(NoticeKind::Error, "已有 AI 任务正在进行。");
            }
        }
        if let Some((text, translate)) = action.ai_text.take() {
            if self.ai.job.is_none() {
                if let Some(reader) = self.reader.as_mut() {
                    reader.view.explained = action.explained.take();
                    reader.view.right_tab = crate::reader::ReaderRightTab::Translate;
                }
                let prefer_google =
                    self.reader_prefs.translate_engine == crate::reader::TranslateEngine::Google;
                self.ai.explain(text, translate, prefer_google);
            } else {
                self.set_notice(NoticeKind::Error, "已有 AI 任务正在进行。");
            }
        }
        if let Err(error) = self.reader_actions(action) {
            self.set_notice(NoticeKind::Error, error);
        }
    }

    pub(super) fn update_reading_page(&mut self, id: i64, page: usize) -> Result<(), String> {
        self.db
            .execute(
                "UPDATE papers SET current_page=?1 WHERE id=?2",
                params![page + 1, id],
            )
            .map_err(|e| e.to_string())?;
        if let Some(row) = self.papers.iter_mut().find(|p| p.id == id) {
            row.current_page = page as i64 + 1;
        }
        if let Some(selected) = self.selected.as_mut().filter(|p| p.id == id) {
            selected.current_page = page as i64 + 1;
            self.annotation_page = selected.current_page;
        }
        if let Some(base) = self.editor.base.as_mut().filter(|p| p.id == id) {
            base.current_page = page as i64 + 1;
        }
        if let Some(row) = self.hidden_original.as_mut().filter(|p| p.id == id) {
            row.current_page = page as i64 + 1;
        }
        Ok(())
    }
    pub(super) fn reader_actions(&mut self, mut action: ReaderAction) -> Result<(), String> {
        if let Some((id, page)) = action.reference_page {
            self.update_reading_page(id, page)?;
        }
        if action.end_split {
            for doc in self
                .reader
                .iter_mut()
                .chain(self.reader_tabs_left.iter_mut())
                .chain(self.reader_tabs_right.iter_mut())
            {
                doc.view.reanchor_page();
            }
            self.split_reader = None;
            return Ok(());
        }
        if let Some(idx) = action.split_tab {
            let target = self
                .reader_tabs_left
                .iter_mut()
                .chain(self.reader.iter_mut())
                .chain(self.reader_tabs_right.iter_mut())
                .nth(idx)
                .ok_or("文献已关闭")?;
            self.split_reader = Some(target.key());
            target.view.prepare_comparison();
            if let Some(main) = self.reader.as_mut() {
                main.view.prepare_comparison();
            }
            return Ok(());
        }
        if let Some(id) = action.split_with {
            let paper = self.reader_paper(id)?;
            let original = self.reader.as_ref().map(Reading::key);
            self.open_paper(&paper)?;
            if let Some(doc) = self
                .reader_tabs_left
                .last_mut()
                .filter(|r| Some(r.key()) == original)
            {
                doc.view.prepare_comparison();
            }
            self.split_reader = original;
            if let Some(main) = self.reader.as_mut() {
                main.view.prepare_comparison();
            }
            return Ok(());
        }
        if action.detach {
            if let Some(doc) = self.reader.take() {
                let id = egui::ViewportId::from_hash_of(uuid::Uuid::new_v4());
                self.detached.push((id, doc, WindowTabs::default()));
                self.split_reader = None;
                self.reader = self.reader_tabs_left.pop().or_else(|| {
                    (!self.reader_tabs_right.is_empty()).then(|| self.reader_tabs_right.remove(0))
                });
            }
            return Ok(());
        }
        if action.to_library || action.to_group {
            self.reader_hidden = true;
            if let Some(group) = self.current_group_tab() {
                self.report_reading(&group);
            }
            if action.to_library {
                self.lan.personal();
            } else {
                self.go_to_group();
            }
            return Ok(());
        }
        if let Some(paper_id) = action.open_library_paper_id {
            let paper = self.reader_paper(paper_id)?;
            self.open_paper(&paper)?;
            return Ok(());
        }
        if let Some(idx) = action.switch_tab {
            self.switch_reader_tab(idx);
            return Ok(());
        }
        if let Some(idx) = action.close_tab {
            self.close_reader_tab(idx);
            return Ok(());
        }
        let Some(reader) = self.reader.as_mut() else {
            return Ok(());
        };
        if let Some(change) = action.bookmark.take() {
            // Consume private changes before processing any group commands.
            reader.bookmarks(&self.db, &self.identity.user_id, Some(change))?;
        }
        if action.open_external {
            open::that(&reader.view.pdf_path).map_err(|e| e.to_string())?;
        }
        if reader.view.group_id.is_some() {
            return self.coreading_actions(action);
        }
        if let Some(id) = reader.personal_id {
            if let Some(page) = action.page_changed {
                self.update_reading_page(id, page)?;
            }
            let Some(reader) = self.reader.as_mut() else {
                return Ok(());
            };
            let hash = reader.view.paper_sha256.clone();
            let mut changed = None;
            let mut undo_notice: Option<&'static str> = None;
            if action.undo_annotation {
                if let Some(op) = reader.undo_stack.pop() {
                    match &op {
                        AnnHistoryOp::Created(ann) => {
                            let _ = database::soft_delete_annotation(
                                &self.db,
                                &hash,
                                None,
                                &ann.id,
                                &now(),
                            )?;
                        }
                        AnnHistoryOp::Deleted(ann) => {
                            let mut restored = ann.clone();
                            restored.deleted_at = None;
                            restored.updated_at = now();
                            let _ = database::restore_private_annotation(&self.db, &restored)?;
                        }
                        AnnHistoryOp::Edited { before, .. } => {
                            let mut restored = before.clone();
                            restored.updated_at = now();
                            let _ = database::restore_private_annotation(&self.db, &restored)?;
                        }
                    }
                    reader.redo_stack.push(op);
                    reader.annotations = database::annotations(&self.db, &hash, None)?;
                    undo_notice = Some("已撤销批注操作 (Ctrl+Z)");
                }
            } else if action.redo_annotation {
                if let Some(op) = reader.redo_stack.pop() {
                    match &op {
                        AnnHistoryOp::Created(ann) => {
                            let mut restored = ann.clone();
                            restored.deleted_at = None;
                            restored.updated_at = now();
                            let _ = database::restore_private_annotation(&self.db, &restored)?;
                        }
                        AnnHistoryOp::Deleted(ann) => {
                            let _ = database::soft_delete_annotation(
                                &self.db,
                                &hash,
                                None,
                                &ann.id,
                                &now(),
                            )?;
                        }
                        AnnHistoryOp::Edited { after, .. } => {
                            let mut restored = after.clone();
                            restored.updated_at = now();
                            let _ = database::restore_private_annotation(&self.db, &restored)?;
                        }
                    }
                    reader.undo_stack.push(op);
                    reader.annotations = database::annotations(&self.db, &hash, None)?;
                    undo_notice = Some("已重做批注操作 (Ctrl+Y)");
                }
            } else if let Some(ann) = action.new_annotation {
                if ann.author_id != self.identity.user_id
                    || ann.group_id.is_some()
                    || ann.paper_sha256 != hash
                {
                    return Err("批注与当前文献不符。".into());
                }
                let prev = reader
                    .annotations
                    .iter()
                    .find(|a| a.id == ann.id && a.deleted_at.is_none())
                    .cloned();
                let written = database::put_annotation(&self.db, &ann)?;
                if written {
                    let op = if let Some(before) = prev {
                        AnnHistoryOp::Edited {
                            before,
                            after: ann.clone(),
                        }
                    } else {
                        AnnHistoryOp::Created(ann.clone())
                    };
                    reader.undo_stack.push(op);
                    reader.redo_stack.clear();
                }
                changed = Some(written);
            } else if let Some(id) = action.delete_annotation_id {
                let prev = reader
                    .annotations
                    .iter()
                    .find(|a| a.id == id && a.deleted_at.is_none())
                    .cloned();
                let written = database::soft_delete_annotation(&self.db, &hash, None, &id, &now())?;
                if written {
                    if let Some(deleted) = prev {
                        reader.undo_stack.push(AnnHistoryOp::Deleted(deleted));
                        reader.redo_stack.clear();
                    }
                }
                changed = Some(written);
            }
            if let Some(written) = changed {
                reader.annotations = database::annotations(&self.db, &hash, None)?;
                if !written {
                    return Err("该批注已被修改或删除，已刷新列表。".into());
                }
            }
            if let Some(msg) = undo_notice {
                self.set_notice(NoticeKind::Info, msg);
            }
        }
        if action.close_reader {
            self.reader_hidden = true;
        }
        Ok(())
    }
}
