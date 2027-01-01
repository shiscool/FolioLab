use super::lan::{Download, Outcome};
use super::reading::Reading;
use super::*;
use crate::collab::client;
use crate::database::shared;
use crate::models::{now, valid_hash, GroupInfo, GroupPaper};
use crate::reader::ReaderState;
use std::sync::atomic::Ordering;
use uuid::Uuid;

impl PaperApp {
    pub(super) fn upload_files(
        &mut self,
        group: &str,
        folder: Option<String>,
        files: Vec<PathBuf>,
    ) {
        for file in files {
            self.upload_pdf(group, folder.clone(), file, None);
        }
    }

    pub(super) fn upload_pdf(
        &mut self,
        group: &str,
        folder: Option<String>,
        source: PathBuf,
        personal: Option<Paper>,
    ) {
        let Some(g) = self.groups.iter().find(|g| g.id == group).cloned() else {
            return;
        };
        if !self.lan.online.contains(group) {
            self.set_notice(NoticeKind::Error, "请等待群组连接成功再上传。");
            return;
        }
        let label = source
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let owner = self.identity_for_group(group);
        self.lan.spawn(
            format!("upload:{group}:{}", source.display()),
            format!("正在上传 {label}"),
            move |progress| {
                let sha256 = pdf_tools::file_hash(&source)?;
                let meta = personal.unwrap_or_else(|| {
                    let text = pdf_tools::extract_text(&source, 2_000_000);
                    let scanned = pdf_tools::scan_pdf_metadata(&source, text.as_deref());
                    Paper {
                        title: scanned.title.unwrap_or_else(|| label.clone()),
                        authors: scanned.authors.unwrap_or_default(),
                        year: scanned.year.unwrap_or_default(),
                        journal: scanned.journal.unwrap_or_default(),
                        doi: scanned.doi.unwrap_or_default(),
                        abstract_text: scanned.abstract_text.unwrap_or_default(),
                        ..Default::default()
                    }
                });
                client::upload_group_pdf(
                    &endpoint(&g),
                    &g.access_token,
                    &sha256,
                    &source,
                    move |sent, size| {
                        progress.store((sent * 100 / size.max(1)).min(100), Ordering::Relaxed);
                    },
                )?;
                Ok(Outcome::Uploaded(GroupPaper {
                    id: Uuid::new_v4().to_string(),
                    group_id: g.id,
                    folder_id: folder,
                    sha256,
                    title: if meta.title.trim().is_empty() {
                        label
                    } else {
                        meta.title
                    },
                    authors: meta.authors,
                    year: meta.year,
                    journal: meta.journal,
                    doi: meta.doi,
                    abstract_text: meta.abstract_text,
                    uploaded_by_id: owner.user_id,
                    uploaded_by_name: owner.user_name,
                    local_cached_path: String::new(),
                    updated_at: now(),
                    deleted_at: None,
                }))
            },
        );
    }

    pub(super) fn download_pdf(&mut self, paper: GroupPaper, mode: Download) {
        let Some(g) = self.groups.iter().find(|g| g.id == paper.group_id).cloned() else {
            return;
        };
        if !valid_hash(&paper.sha256)
            || Uuid::parse_str(&g.id).is_err()
            || paper.deleted_at.is_some()
        {
            self.set_notice(NoticeKind::Error, "文献无效或已移入群组回收站。");
            return;
        }
        let dir = self.data_dir.clone();
        let path = dir
            .join("cache")
            .join(&g.id)
            .join(format!("{}.pdf", paper.sha256));
        self.lan.spawn(
            format!("pdf:{}", paper.id),
            format!("正在读取 {}", paper.title),
            move |progress| {
                client::download_group_pdf(
                    &endpoint(&g),
                    &g.access_token,
                    &paper.sha256,
                    &path,
                    |n, total| {
                        progress.store(n * 100 / total.max(1), Ordering::Relaxed);
                    },
                )?;
                if mode == Download::External {
                    open::that(&path).map_err(|e| format!("无法用外部程序打开 PDF：{e}"))?;
                }
                let added = if matches!(mode, Download::Collect | Download::CollectInto(_)) {
                    let target = if let Download::CollectInto(id) = mode {
                        Some(id)
                    } else {
                        None
                    };
                    let db =
                        Connection::open(dir.join("library.sqlite3")).map_err(|e| e.to_string())?;
                    db.execute_batch("PRAGMA foreign_keys=ON;")
                        .map_err(|e| e.to_string())?;
                    Self::import_one_pdf(&db, &dir, target, &path, Some(&paper))?
                } else {
                    false
                };
                Ok(Outcome::Received(paper, path, mode, added))
            },
        );
    }

    pub(super) fn received_pdf(
        &mut self,
        paper: GroupPaper,
        path: PathBuf,
        mode: Download,
        added: bool,
    ) -> Result<(), String> {
        let p = shared::paper(&self.db, &paper.group_id, &paper.id)?
            .filter(|p| p.deleted_at.is_none())
            .ok_or("群组论文已被移除。")?;
        shared::set_cache(&self.db, &p.group_id, &p.sha256, &path.to_string_lossy())?;
        self.refresh_group()?;
        match mode {
            Download::External => self.set_notice(NoticeKind::Success, "已用系统程序打开 PDF。"),
            Download::Cache => self.set_notice(NoticeKind::Success, "PDF 已缓存，可离线打开。"),
            Download::Collect | Download::CollectInto(_) => {
                self.reload()?;
                self.set_notice(
                    NoticeKind::Success,
                    if added {
                        "已复制到我的文库。"
                    } else {
                        "我的文库或回收站中已有此 PDF。"
                    },
                );
            }
            Download::Read | Download::ReadDetached | Download::JoinRoom => {
                let detached = mode == Download::ReadDetached;
                let matches = |r: &Reading| {
                    r.view.group_id.as_ref() == Some(&p.group_id)
                        && r.view.room_id.as_ref() == Some(&p.id)
                        && r.view.paper_sha256 == p.sha256
                };
                if detached {
                    if let Some((id, _, _)) = self
                        .detached
                        .iter()
                        .find(|(_, reader, _)| matches(reader))
                    {
                        self.focus_viewport = Some(*id);
                        self.select_group(&p.group_id, p.folder_id, false);
                        self.notice.clear();
                        return Ok(());
                    }
                } else {
                    let existing = self
                        .reader_tabs_left
                        .iter()
                        .chain(self.reader.iter())
                        .chain(&self.reader_tabs_right)
                        .position(matches);
                    if let Some(index) = existing {
                        self.switch_reader_tab(index);
                        self.select_group(&p.group_id, p.folder_id, false);
                        if mode == Download::JoinRoom {
                            if let Some(reader) = self.reader.as_mut() {
                                reader.view.right_tab = crate::reader::ReaderRightTab::Chat;
                            }
                        }
                        self.notice.clear();
                        return Ok(());
                    }
                }
                let previous_group = self.current_group_tab();
                let messages = shared::messages(&self.db, &p.group_id, &p.id)?;
                let annotations = database::annotations(&self.db, &p.sha256, Some(&p.group_id))?;
                self.open_rx = None;
                self.select_group(&p.group_id, p.folder_id, false);
                let mut reader = Reading {
                    view: ReaderState::open(
                        p.title,
                        p.sha256,
                        path,
                        0,
                        Some(p.group_id),
                        Some(p.id),
                    ),
                    personal_id: None,
                    annotations,
                    messages,
                    undo_stack: Vec::new(),
                    redo_stack: Vec::new(),
                };
                reader.bookmarks(&self.db, &self.identity.user_id, None)?;
                reader.view.active_color = self.identity.user_color.clone();
                if mode == Download::JoinRoom {
                    reader.view.right_tab = crate::reader::ReaderRightTab::Chat;
                }
                if detached {
                    self.push_detached_reader(reader);
                } else {
                    if let Some(previous) = self.reader.replace(reader) {
                        self.reader_tabs_left.push(previous);
                    }
                    self.reader_hidden = false;
                    self.update_tab_presence(previous_group);
                }
                self.notice.clear();
            }
        }
        Ok(())
    }
}

fn endpoint(g: &GroupInfo) -> String {
    if g.role == "host" {
        if let Ok(addr) = g.host_addr.parse::<std::net::SocketAddr>() {
            return format!("127.0.0.1:{}", addr.port());
        }
    }
    g.host_addr.clone()
}
