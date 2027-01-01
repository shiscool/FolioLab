//! Resolve a paper only from the conversation which owns the clicked link.
//! Open the file and locate glyphs off the UI thread, then recheck the live
//! record before switching tabs. A stale task must not take the user's focus.
use super::*;
use crate::evidence::{fingerprint, Highlight, Link, Trace};
use crate::reader::{PdfTextReader, ReaderAction, VerifiedPdf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Default)]
pub(super) struct Sources {
    pub notes: NoteSources,
    pub pending: Option<Pending>,
}

#[derive(Default)]
pub(super) struct NoteSources {
    key: Option<i64>,
    records: HashMap<String, (usize, String)>,
    matched_text: String,
    pub visible: Vec<Trace>,
    pub inline: Vec<(std::ops::Range<usize>, Link)>,
}

impl NoteSources {
    pub fn refresh(&mut self, db: &Connection, paper: &Paper) -> Result<(), String> {
        const MARKER: &str = "【AI 论文总结】\n";
        if !paper.notes.contains(MARKER) {
            *self = Self::default();
            return Ok(());
        }
        if self.key != Some(paper.id) {
            let mut q=db.prepare_cached(
                "SELECT answer_hash,answer_bytes,sources_json FROM ai_note_sources WHERE paper_id=?1"
            ).map_err(|e|e.to_string())?;
            let rows = q
                .query_map([paper.id], |row| {
                    Ok((row.get(0)?, (row.get(1)?, row.get(2)?)))
                })
                .map_err(|e| e.to_string())?;
            self.records = rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
            self.key = Some(paper.id);
            self.matched_text.clear();
        }
        if self.matched_text == paper.notes {
            return Ok(());
        }
        self.matched_text.clone_from(&paper.notes);
        self.visible.clear();
        self.inline.clear();
        // Changes elsewhere in the note do not invalidate this answer. Never
        // attach links to a user's replacement text or a plain pasted page tag.
        for (start, _) in paper.notes.match_indices(MARKER) {
            let rest = &paper.notes[start + MARKER.len()..];
            let mut matching: Vec<_> = self
                .records
                .iter()
                .filter_map(|(hash, (len, encoded))| {
                    let answer = rest.get(..*len)?;
                    if fingerprint(answer) != *hash {
                        return None;
                    }
                    Trace::decode(encoded, answer).map(|trace| (*len, trace))
                })
                .collect();
            matching.sort_by_key(|(n, _)| *n);
            if let Some((_, trace)) = matching.pop() {
                // egui counts Unicode characters, the stored answers use byte
                // indices. Convert once on edit, including preceding paragraphs.
                let mut offset = paper.notes[..start + MARKER.len()].chars().count();
                let mut previous = 0;
                for citation in &trace.links {
                    let lo = offset + rest[previous..citation.start].chars().count();
                    offset = lo + rest[citation.start..citation.end].chars().count();
                    previous = citation.end;
                    self.inline.push((
                        lo..offset,
                        Link {
                            file_hash: trace.file_hash.clone(),
                            target: citation.target.clone(),
                        },
                    ));
                }
                self.visible.push(trace);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Location {
    Paper(i64),
    Group(String, String),
    Community(String),
}
impl Location {
    fn parse(key: &str, hash: &str) -> Result<Self, String> {
        let parts: Vec<_> = key.split(':').collect();
        let bad = || "引用与来源文献不匹配。".to_owned();
        if !crate::models::valid_hash(hash) {
            return Err(bad());
        }
        match parts.as_slice() {
            ["paper", n] => Ok(Self::Paper(n.parse().map_err(|_| bad())?)),
            ["reader", "personal", n, h] if h.eq_ignore_ascii_case(hash) => {
                Ok(Self::Paper(n.parse().map_err(|_| bad())?))
            }
            ["reader", "community", id, h] if !id.is_empty() && h.eq_ignore_ascii_case(hash) => {
                Ok(Self::Community(id.to_string()))
            }
            ["reader", "group", g, r, h] if h.eq_ignore_ascii_case(hash) => {
                Ok(Self::Group(g.to_string(), r.to_string()))
            }
            _ => Err(bad()),
        }
    }
    fn path(&self, app: &PaperApp, hash: &str) -> Result<PathBuf, String> {
        let db = &app.db;
        let (name,stored):(String,String)=match self {
            Self::Community(id) => return app.local_pool_pdf(id, hash)
                .map(|(_,path)| path).ok_or_else(|| "无法访问来源社区论文或其附件已更换。".to_owned()),
            Self::Paper(id)=>db.query_row(
                "SELECT pdf_path,COALESCE(file_hash,'') FROM papers WHERE id=?1 AND deleted_at IS NULL",
                [id],|r|Ok((r.get(0)?,r.get(1)?))),
            Self::Group(group,room)=>db.query_row(
                "SELECT local_cached_path,sha256 FROM group_papers
                 WHERE group_id=?1 AND id=?2 AND deleted_at IS NULL
                 AND EXISTS(SELECT 1 FROM groups WHERE id=?1)",
                params![group,room],|r|Ok((r.get(0)?,r.get(1)?))),
        }.optional().map_err(|e|e.to_string())?.ok_or("来源文献已移除或在回收站中。")?;
        if !stored.is_empty() && !stored.eq_ignore_ascii_case(hash) {
            return Err("附件已更换，不能跳转到旧引用。".into());
        }
        if name.trim().is_empty() {
            return Err(if matches!(self, Self::Group(..)) {
                "请先在群组中下载这篇论文，再查看原文。"
            } else {
                "原 PDF 附件已移除。"
            }
            .to_owned());
        }
        Ok(name.into())
    }
}

#[derive(PartialEq)]
enum Origin {
    Reading(egui::Id, String, usize),
    Library(Option<i64>, Option<String>),
}

pub(super) struct Pending {
    rx: Receiver<Result<Highlight, String>>,
    cancel: Arc<AtomicBool>,
    origin: Origin,
    detached: bool,
    started: Instant,
    path: PathBuf,
    hash: String,
    destination: Location,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl PaperApp {
    fn source_origin(&self) -> Origin {
        if let Some(r) = self.reader.as_ref().filter(|_| !self.reader_hidden) {
            Origin::Reading(r.key(), r.view.paper_sha256.clone(), r.view.current_page)
        } else {
            Origin::Library(
                self.selected.as_ref().map(|p| p.id),
                self.lan.active.clone(),
            )
        }
    }

    pub(super) fn follow_source(&mut self, key: &str, link: Link) {
        self.follow_source_mode(key, link, false);
    }

    /// UI entry point: citations and note links always open in a standalone
    /// reader window instead of replacing the library in the main window.
    pub(super) fn follow_source_detached(&mut self, key: &str, link: Link) {
        self.follow_source_mode(key, link, true);
    }

    fn follow_source_mode(&mut self, key: &str, link: Link, detached: bool) {
        self.sources.pending = None;
        self.ai.history.open = false;
        self.ai.history.confirm = false;
        self.ai.history.rows.clear();
        if let Err(e) = self.start_source(key, link, detached) {
            self.set_notice(NoticeKind::Error, e);
        }
    }

    fn start_source(&mut self, key: &str, link: Link, detached: bool) -> Result<(), String> {
        if !link.target.valid() {
            return Err("无效的原文引用。".into());
        }
        let destination = Location::parse(key, &link.file_hash)?;
        let path = destination.path(self, &link.file_hash)?;
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let worker_path = path.clone();
        let hash = link.file_hash.clone();
        std::thread::Builder::new()
            .name("folio-citation".into())
            .spawn(move || {
                let result = VerifiedPdf::open(&worker_path, Some(&link.file_hash), &worker_cancel)
                    .and_then(|file| PdfTextReader::open(file, &worker_cancel))
                    .and_then(|reader| reader.locate(link.target, &worker_cancel));
                let _ = tx.send(result);
            })
            .map_err(|e| e.to_string())?;
        self.sources.pending = Some(Pending {
            rx,
            cancel,
            origin: self.source_origin(),
            path,
            hash,
            destination,
            detached,
            started: Instant::now(),
        });
        Ok(())
    }

    fn source_origin_current(&self, origin: &Origin) -> bool {
        match origin {
            Origin::Reading(key, hash, page) => {
                let matches = |reader: &reading::Reading| {
                    reader.key() == *key
                        && reader.view.paper_sha256.eq_ignore_ascii_case(hash)
                        && reader.view.current_page == *page
                };
                self.reader
                    .as_ref()
                    .filter(|_| !self.reader_hidden)
                    .is_some_and(matches)
                    || self.detached.iter().any(|(_, reader, _)| matches(reader))
            }
            Origin::Library(selected, active) => {
                self.reader.as_ref().is_none_or(|_| self.reader_hidden)
                    && self.selected.as_ref().map(|paper| paper.id) == *selected
                    && self.lan.active == *active
            }
        }
    }

    pub(super) fn poll_source(&mut self, ctx: &egui::Context) {
        let Some(task) = self.sources.pending.as_ref() else {
            return;
        };
        if !self.source_origin_current(&task.origin)
            || ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.sources.pending = None;
            return;
        }
        let result = match task.rx.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => {
                if task.started.elapsed() > Duration::from_millis(180) {
                    let zh = self.language == Language::Chinese;
                    egui::TopBottomPanel::bottom("source-wait").show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.weak(if zh {
                                "正在核对原文位置…"
                            } else {
                                "Locating the source…"
                            });
                            if ui
                                .small_button(if zh { "取消" } else { "Cancel" })
                                .clicked()
                            {
                                self.sources.pending = None;
                            }
                        });
                    });
                }
                ctx.request_repaint_after(Duration::from_millis(20));
                return;
            }
            Err(_) => Err("定位服务已结束，请重试。".into()),
        };
        let Some(task) = self.sources.pending.take() else {
            return;
        };
        if let Err(e) = result.and_then(|mark| self.show_source(&task, mark)) {
            self.set_notice(NoticeKind::Error, e);
        }
        ctx.request_repaint();
    }

    fn show_source(&mut self, task: &Pending, mark: Highlight) -> Result<(), String> {
        if task.destination.path(self, &task.hash)? != task.path {
            return Err("定位期间附件已变更，请重试。".into());
        }
        let target_matches = |r: &reading::Reading| match &task.destination {
            Location::Paper(id) => r.personal_id == Some(*id),
            Location::Community(id) => r.view.community_id.as_ref() == Some(id),
            Location::Group(g, room) => {
                r.view.group_id.as_ref() == Some(g) && r.view.room_id.as_ref() == Some(room)
            }
        };
        let page = mark.page;
        let detached = task.detached;
        let existing_detached = self.detached.iter().find_map(|(id, reader, _)| {
            target_matches(reader).then(|| {
                (
                    *id,
                    reader.view.paper_sha256.clone(),
                    reader.view.pdf_path.clone(),
                )
            })
        });
        if let Some((id, hash, path)) = existing_detached {
            if !hash.eq_ignore_ascii_case(&task.hash) || path != task.path {
                return Err("当前标签的附件已变动，请关闭旧标签后重试。".into());
            }
            self.focus_viewport = Some(id);
            if let Some((_, reader, _)) = self
                .detached
                .iter_mut()
                .find(|(viewport, _, _)| *viewport == id)
            {
                reader.view.show_source(mark);
            }
            if let Location::Paper(paper_id) = &task.destination {
                self.update_reading_page(*paper_id, page)?;
            }
            self.notice.clear();
            return Ok(());
        }
        let existing_embedded = self
            .reader_tabs_left
            .iter()
            .chain(self.reader.iter())
            .chain(&self.reader_tabs_right)
            .position(target_matches);
        // A legacy restored workspace may still host an in-window reader.
        // Prefer that existing view when it already matches the source, while
        // all new UI opens use dedicated reader windows.
        if detached && existing_embedded.is_none() {
            match &task.destination {
                Location::Paper(id) => {
                    let (title, status): (String, String) = self
                        .db
                        .query_row(
                            "SELECT title,reading_status FROM papers WHERE id=?1 AND deleted_at IS NULL",
                            [id],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )
                        .map_err(|e| e.to_string())?;
                    self.db
                        .execute(
                            "UPDATE papers SET file_hash=?2 WHERE id=?1 AND COALESCE(file_hash,'')=''",
                            params![id, task.hash],
                        )
                        .map_err(|e| e.to_string())?;
                    self.open_paper_detached(&Paper {
                        id: *id,
                        title,
                        reading_status: status,
                        file_hash: task.hash.clone(),
                        pdf_path: task.path.to_string_lossy().to_string(),
                        current_page: page as i64 + 1,
                        ..Default::default()
                    })?;
                    let reader = self
                        .detached
                        .iter_mut()
                        .find(|(_, reader, _)| target_matches(reader))
                        .map(|(_, reader, _)| reader)
                        .ok_or("未能打开对应的原文窗口。")?;
                    if !reader
                        .view
                        .paper_sha256
                        .eq_ignore_ascii_case(&task.hash)
                    {
                        return Err("来源文件不匹配。".into());
                    }
                    reader.view.show_source(mark);
                    self.update_reading_page(*id, page)?;
                    self.notice.clear();
                    return Ok(());
                }
                Location::Community(id) => {
                    let (title, path) = self
                        .local_pool_pdf(id, &task.hash)
                        .ok_or("社区论文已移除或无法访问。")?;
                    let reader = self.community_reader(id, &title, task.hash.clone(), path)?;
                    let viewport = self.push_detached_reader(reader);
                    if let Some((_, reader, _)) = self
                        .detached
                        .iter_mut()
                        .find(|(candidate, _, _)| *candidate == viewport)
                    {
                        reader.view.show_source(mark);
                    }
                    self.notice.clear();
                    return Ok(());
                }
                Location::Group(group, room) => {
                    let paper = database::shared::paper(&self.db, group, room)?
                        .ok_or("群组论文已移除。")?;
                    self.received_pdf(
                        paper,
                        task.path.clone(),
                        lan::Download::ReadDetached,
                        false,
                    )?;
                    if let Some((_, reader, _)) = self.detached.iter_mut().find(|(_, reader, _)| {
                        target_matches(reader)
                    }) {
                        reader.view.show_source(mark);
                    }
                    self.notice.clear();
                    return Ok(());
                }
            }
        }
        let existing = self
            .reader_tabs_left
            .iter()
            .chain(self.reader.iter())
            .chain(&self.reader_tabs_right)
            .enumerate()
            .find(|(_, r)| target_matches(r))
            .filter(|_| existing_embedded.is_some())
            .map(|(i, r)| (i, r.view.paper_sha256.clone(), r.view.pdf_path.clone()));
        if let Some((index, hash, path)) = existing {
            if !hash.eq_ignore_ascii_case(&task.hash) || path != task.path {
                return Err("当前标签的附件已变动，请关闭旧标签后重试。".into());
            }
            if self.reader_hidden || index != self.reader_tabs_left.len() {
                self.switch_reader_tab(index);
            }
        } else {
            match &task.destination {
                Location::Paper(id) => {
                    let (title,status):(String,String)=self.db.query_row(
                        "SELECT title,reading_status FROM papers WHERE id=?1 AND deleted_at IS NULL",
                        [id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|e|e.to_string())?;
                    self.db.execute("UPDATE papers SET file_hash=?2 WHERE id=?1 AND COALESCE(file_hash,'')=''",
                        params![id,task.hash]).map_err(|e|e.to_string())?;
                    self.open_paper(&Paper {
                        id: *id,
                        title,
                        reading_status: status,
                        file_hash: task.hash.clone(),
                        pdf_path: task.path.to_string_lossy().to_string(),
                        current_page: mark.page as i64 + 1,
                        ..Default::default()
                    })?;
                }
                Location::Community(id) => {
                    let (title, path) = self
                        .local_pool_pdf(id, &task.hash)
                        .ok_or("社区论文已移除或无法访问。")?;
                    let previous = self.current_group_tab();
                    let reader = self.community_reader(id, &title, task.hash.clone(), path)?;
                    if let Some(old) = self.reader.replace(reader) {
                        self.reader_tabs_left.push(old);
                    }
                    self.reader_hidden = false;
                    self.update_tab_presence(previous);
                }
                Location::Group(g, room) => {
                    let p =
                        database::shared::paper(&self.db, g, room)?.ok_or("群组论文已移除。")?;
                    self.received_pdf(p, task.path.clone(), lan::Download::Read, false)?;
                }
            }
        }
        let r = self
            .reader
            .as_mut()
            .filter(|r| target_matches(r))
            .ok_or("未能打开对应的原文标签。")?;
        if !r.view.paper_sha256.eq_ignore_ascii_case(&task.hash) {
            return Err("来源文件不匹配。".into());
        }
        r.view.show_source(mark);
        self.reader_hidden = false;
        self.notice.clear();
        self.reader_actions(ReaderAction {
            page_changed: Some(page),
            ..Default::default()
        })
    }
}
