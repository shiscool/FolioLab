//! A checkpoint describes local documents, not external paths or live LAN/AI
//! sessions. Resolve identities against the current library on every restore.
use super::reading::Reading;
use super::*;
use crate::reader::{ReaderLeftTab, ReaderRightTab, ReaderState};
use serde::{Deserialize, Serialize};

const PREF: &str = "reader_workspace_v1";

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
enum Source {
    Personal(i64),
    Community(String),
    Group { group: String, room: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Tab {
    source: Source,
    sha: String,
    page: usize,
    offset: Option<(f32, f32)>,
    zoom: f32,
    fit: bool,
    right: ReaderRightTab,
    split: bool,
    plain: bool,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct SavedWindow {
    tabs: Vec<Tab>,
    active: usize,
    outline: bool,
    left: ReaderLeftTab,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    comparison: Option<Source>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Snapshot {
    // Keep the original top-level fields readable by older workspace clients.
    #[serde(flatten)]
    main: SavedWindow,
    hidden: bool,
    selected: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    detached: Vec<SavedWindow>,
}

impl SavedWindow {
    fn capture(
        left: &[Reading],
        active: Option<&Reading>,
        right: &[Reading],
        split: Option<egui::Id>,
    ) -> Self {
        let mut window = Self {
            tabs: vec![],
            active: 0,
            outline: active.is_some_and(|r| r.view.show_outline),
            left: active.map_or(ReaderLeftTab::Library, |r| r.view.left_tab),
            comparison: None,
        };
        for doc in left.iter().chain(active).chain(right) {
            let Some(tab) = Tab::capture(doc) else {
                continue;
            };
            if active.is_some_and(|r| std::ptr::eq(r, doc)) {
                window.active = window.tabs.len();
            }
            if split == Some(doc.key()) {
                window.comparison = Some(tab.source.clone());
            }
            window.tabs.push(tab);
        }
        window
    }
}

struct Pending {
    snapshot: Snapshot,
    verified: Receiver<HashMap<(usize, usize), PathBuf>>,
    keep_library: bool,
}

#[derive(Default)]
pub(super) struct Workspace {
    last: Option<Snapshot>,
    pending: Option<Pending>,
    due: Option<Instant>,
}

impl Workspace {
    pub(super) fn restoring(&self) -> bool {
        self.pending.is_some()
    }
}

impl Tab {
    fn capture(reader: &Reading) -> Option<Self> {
        let view = &reader.view;
        let source = match reader.personal_id {
            Some(id) => Source::Personal(id),
            None if view.community_id.is_some() => Source::Community(view.community_id.clone()?),
            None => Source::Group {
                group: view.group_id.clone()?,
                room: view.room_id.clone()?,
            },
        };
        Some(Self {
            source,
            sha: view.paper_sha256.clone(),
            page: view.current_page,
            offset: view.restore_offset.or(view.viewport_offset),
            zoom: view.zoom,
            fit: view.fit_width,
            right: view.right_tab,
            split: view.show_bilingual_split,
            plain: view.bilingual_plain_mode,
        })
    }

    fn resolve(&self, app: &PaperApp) -> Result<Option<(String, PathBuf)>, String> {
        let db = &app.db;
        if !crate::models::valid_hash(&self.sha) {
            return Ok(None);
        }
        let row = |r: &rusqlite::Row<'_>| Ok((r.get(0)?, PathBuf::from(r.get::<_, String>(1)?)));
        match &self.source {
            Source::Community(id) => return Ok(app.local_pool_pdf(id, &self.sha)),
            Source::Personal(id) => db.query_row(
                "SELECT title,pdf_path FROM papers WHERE id=?1 AND file_hash=?2
                 AND deleted_at IS NULL AND pdf_path<>''",
                params![id, self.sha],
                row,
            ),
            Source::Group { group, room } => db.query_row(
                "SELECT title,local_cached_path FROM group_papers WHERE group_id=?1 AND id=?2
                 AND sha256=?3 AND deleted_at IS NULL AND local_cached_path<>''
                 AND EXISTS(SELECT 1 FROM groups WHERE id=?1)",
                params![group, room, self.sha],
                row,
            ),
        }
        .optional()
        .map_err(|e| e.to_string())
    }

    fn restore(&self, app: &PaperApp, checked: &Path) -> Result<Option<Reading>, String> {
        // A delete, move, or re-import may have completed while the worker ran.
        let Some((title, path)) = self.resolve(app)?.filter(|(_, path)| path == checked) else {
            return Ok(None);
        };
        let db = &app.db;
        let (personal_id, group, room, messages) = match &self.source {
            Source::Community(_) => (None, None, None, vec![]),
            Source::Personal(id) => (Some(*id), None, None, vec![]),
            Source::Group { group, room } => (
                None,
                Some(group.clone()),
                Some(room.clone()),
                database::shared::messages(db, group, room)?,
            ),
        };
        let annotations = database::annotations(db, &self.sha, group.as_deref())?;
        let mut view = ReaderState::open(title, self.sha.clone(), path, self.page, group, room);
        if let Source::Community(id) = &self.source {
            view.community_id = Some(id.clone());
        }
        view.zoom = self.zoom.clamp(0.45, 2.5);
        view.fit_width = self.fit;
        view.restore_offset = self
            .offset
            .map(|(x, y)| (x.clamp(0., 1.), y.clamp(-1., 1.)));
        view.right_tab = match self.right {
            ReaderRightTab::Chat if view.group_id.is_none() => ReaderRightTab::Annotations,
            tab => tab,
        };
        view.show_bilingual_split = self.split;
        view.bilingual_plain_mode = self.plain;
        let mut reading = Reading {
            view,
            personal_id,
            annotations,
            messages,
            undo_stack: vec![],
            redo_stack: vec![],
        };
        reading.bookmarks(db, &app.identity.user_id, None)?;
        Ok(Some(reading))
    }
}

impl PaperApp {
    fn workspace_snapshot(&self) -> Option<Snapshot> {
        if !self.reader_prefs.restore_workspace {
            return None;
        }
        let main = SavedWindow::capture(
            &self.reader_tabs_left,
            self.reader.as_ref(),
            &self.reader_tabs_right,
            self.split_reader,
        );
        let detached: Vec<_> = self
            .detached
            .iter()
            .map(|(_, doc, tabs)| {
                SavedWindow::capture(&tabs.left, Some(doc), &tabs.right, tabs.split)
            })
            .filter(|window| !window.tabs.is_empty())
            .collect();
        if main.tabs.is_empty() && detached.is_empty() {
            return None;
        }
        Some(Snapshot {
            main,
            detached,
            hidden: self.reader_hidden,
            selected: self.selected.as_ref().map(|p| p.id),
        })
    }

    pub(super) fn start_workspace_restore(&mut self) -> Result<(), String> {
        let Some(raw) = self.get_pref(PREF) else {
            return Ok(());
        };
        if !self.reader_prefs.restore_workspace {
            return self.write_workspace(None);
        }
        let snapshot: Snapshot = serde_json::from_str(&raw)
            .map_err(|_| "上次的阅读工作区无法解析，已正常打开文库。".to_string())?;
        if snapshot.main.tabs.is_empty() && snapshot.detached.is_empty() {
            return self.write_workspace(None);
        }
        if let Some(paper) = self
            .papers
            .iter()
            .find(|p| Some(p.id) == snapshot.selected)
            .cloned()
        {
            self.select_for_edit(Some(paper))?;
        }
        // A PDF may be open at different pages in several windows. Validate
        // the bytes once but restore each window's independent viewport.
        let mut paths = HashMap::<(PathBuf, String), Vec<(usize, usize)>>::new();
        for (window, saved) in std::iter::once(&snapshot.main)
            .chain(&snapshot.detached)
            .enumerate()
        {
            for (index, tab) in saved.tabs.iter().enumerate() {
                if let Some((_, path)) = tab.resolve(self)? {
                    paths
                        .entry((path, tab.sha.clone()))
                        .or_default()
                        .push((window, index));
                }
            }
        }
        let (tx, verified) = mpsc::channel();
        std::thread::Builder::new()
            .name("folio-workspace".into())
            .spawn(move || {
                // Keep all file reads (including potentially slow mapped drives)
                // off the UI thread. A changed PDF must not inherit old coordinates.
                let mut valid = HashMap::new();
                for ((path, hash), indices) in paths {
                    if path.is_file()
                        && pdf_tools::file_hash(&path).is_ok_and(|s| s.eq_ignore_ascii_case(&hash))
                    {
                        valid.extend(indices.into_iter().map(|index| (index, path.clone())));
                    }
                }
                let _ = tx.send(valid);
            })
            .map_err(|e| e.to_string())?;
        self.workspace.pending = Some(Pending {
            snapshot,
            verified,
            keep_library: false,
        });
        Ok(())
    }

    pub(super) fn poll_workspace(&mut self, ctx: &egui::Context) {
        let Some(pending) = &mut self.workspace.pending else {
            return;
        };
        if !self.reader_prefs.restore_workspace {
            self.workspace.pending = None;
            if let Err(e) = self.write_workspace(None) {
                self.set_notice(NoticeKind::Error, e);
            }
            return;
        }
        // Never take focus away after the user has started working.
        pending.keep_library |= ctx.input(|i| {
            i.pointer.any_pressed()
                || i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key { pressed: true, .. } | egui::Event::Text(_)
                    )
                })
                || !i.raw.dropped_files.is_empty()
        });
        let verified = match pending.verified.try_recv() {
            Ok(files) => files,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(30));
                return;
            }
            Err(_) => {
                self.workspace.pending = None;
                self.set_notice(NoticeKind::Error, "无法核对上次阅读的附件。");
                return;
            }
        };
        let Some(Pending {
            snapshot,
            keep_library,
            ..
        }) = self.workspace.pending.take()
        else {
            return;
        };
        let mut skipped = 0;
        for (window, saved) in std::iter::once(&snapshot.main)
            .chain(&snapshot.detached)
            .enumerate()
        {
            let mut restored = vec![];
            let mut preferred = 0;
            let mut best = usize::MAX;
            let mut comparison = None;
            let mut opened = HashSet::new();
            if window == 0 {
                opened.extend(
                    self.reader_tabs_left
                        .iter()
                        .chain(self.reader.iter())
                        .chain(&self.reader_tabs_right)
                        .filter_map(Tab::capture)
                        .map(|t| t.source),
                );
            }
            for (index, tab) in saved.tabs.iter().enumerate() {
                if !opened.insert(tab.source.clone()) {
                    continue;
                }
                let Some(path) = verified.get(&(window, index)) else {
                    skipped += 1;
                    continue;
                };
                let Ok(Some(mut reader)) = tab.restore(self, path) else {
                    skipped += 1;
                    continue;
                };
                reader.view.show_outline = saved.outline;
                reader.view.left_tab = saved.left;
                if let Some(group) = reader.view.group_id.as_deref() {
                    reader.view.active_color = self.identity_for_group(group).user_color;
                }
                if Some(&tab.source) == saved.comparison.as_ref() {
                    comparison = Some(reader.key());
                }
                if index.abs_diff(saved.active) < best {
                    preferred = restored.len();
                    best = index.abs_diff(saved.active);
                }
                restored.push(reader);
            }
            if restored.is_empty() {
                continue;
            }
            if window == 0 && self.reader.is_some() {
                restored.append(&mut self.reader_tabs_left);
                self.reader_tabs_left = restored;
                continue;
            }
            let right = restored.split_off(preferred + 1);
            let Some(active) = restored.pop() else {
                continue;
            };
            let split = comparison.filter(|key| *key != active.key());
            if window == 0 {
                self.reader_tabs_left = restored;
                self.reader = Some(active);
                self.reader_tabs_right = right;
                self.split_reader = split;
                self.reader_hidden = snapshot.hidden || keep_library || self.open_rx.is_some();
                if !self.reader_hidden {
                    self.update_tab_presence(None);
                }
            } else {
                let mut tabs = reading::WindowTabs::default();
                tabs.left = restored;
                tabs.right = right;
                tabs.split = split;
                self.detached.push((
                    egui::ViewportId::from_hash_of(uuid::Uuid::new_v4()),
                    active,
                    tabs,
                ));
            }
        }
        self.workspace.last = Some(snapshot);
        if skipped > 0 {
            let message = if self.language == Language::Chinese {
                format!("恢复工作区时跳过了 {skipped} 份已移除、缺失或变更的 PDF。")
            } else {
                format!("Skipped {skipped} removed, unavailable or changed PDFs.")
            };
            self.set_notice(NoticeKind::Info, message);
        }
    }

    fn write_workspace(&mut self, snapshot: Option<Snapshot>) -> Result<(), String> {
        if let Some(s) = &snapshot {
            let json = serde_json::to_string(s).map_err(|e| e.to_string())?;
            self.db.execute(
                "INSERT INTO app_prefs(key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![PREF, json],
            )
        } else {
            self.db
                .execute("DELETE FROM app_prefs WHERE key=?1", [PREF])
        }
        .map_err(|e| format!("保存阅读工作区失败 · {e}"))?;
        self.workspace.last = snapshot;
        self.workspace.due = None;
        Ok(())
    }

    pub(super) fn checkpoint_workspace(&mut self) -> Result<(), String> {
        if self.workspace.restoring() {
            return Ok(());
        }
        let next = self.workspace_snapshot();
        if self.workspace.last != next {
            self.write_workspace(next)?;
        }
        Ok(())
    }

    pub(super) fn workspace_frame(&mut self, ctx: &egui::Context) {
        if self.workspace.restoring() || self.maintenance.is_some() {
            return;
        }
        let next = self.workspace_snapshot();
        if self.workspace.last == next {
            self.workspace.due = None;
            return;
        }
        let due = *self
            .workspace
            .due
            .get_or_insert_with(|| Instant::now() + Duration::from_millis(850));
        if !ctx.input(|i| i.viewport().close_requested()) && Instant::now() < due {
            ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
            return;
        }
        if let Err(e) = self.write_workspace(next) {
            self.workspace.due = None;
            self.set_notice(NoticeKind::Error, e);
        }
    }
}
