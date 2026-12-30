//! Personal library trash. Freeze the confirmation scope and only unlink owned files
//! from rows actually removed by the committed transaction.
use super::*;

pub(super) struct DeleteRequest {
    targets: Vec<TrashTarget>,
    pub summary: String,
}

struct TrashTarget {
    id: i64,
    title: String,
    path: String,
    hash: String,
    trashed_at: String,
}

impl PaperApp {
    pub(super) fn clear_stale_selection(&mut self) {
        if self.lan.active.is_some() || self.show_trash != self.loaded_trash {
            self.selected_ids.clear();
            self.pending_delete = None;
        }
    }

    pub(super) fn request_delete(&mut self, single: Option<i64>) -> Result<(), String> {
        self.pending_delete = None;
        if !self.show_trash || !self.loaded_trash || self.lan.active.is_some() {
            return Err(tr(self.language, "trash_changed").to_owned());
        }
        let mut stmt = self
            .db
            .prepare(
                "SELECT deleted_at FROM papers
             WHERE id=?1 AND deleted_at IS NOT NULL AND title=?2 AND pdf_path=?3
               AND COALESCE(file_hash,'')=?4",
            )
            .map_err(|e| e.to_string())?;
        let mut targets = Vec::new();
        for p in &self.papers {
            if !single.map_or_else(|| self.selected_ids.contains(&p.id), |id| id == p.id) {
                continue;
            }
            let trashed_at = stmt
                .query_row(params![p.id, p.title, p.pdf_path, p.file_hash], |r| {
                    r.get(0)
                })
                .optional()
                .map_err(|e| e.to_string())?
                .ok_or_else(|| tr(self.language, "trash_changed").to_owned())?;
            targets.push(TrashTarget {
                id: p.id,
                title: p.title.clone(),
                path: p.pdf_path.clone(),
                hash: p.file_hash.clone(),
                trashed_at,
            });
        }
        if targets.is_empty() {
            return Err(tr(self.language, "trash_changed").to_owned());
        }
        let mut summary = format!("{} {}", targets.len(), tr(self.language, "count"));
        for item in targets.iter().take(8) {
            summary.push_str("\n• ");
            summary.extend(item.title.chars().take(72));
        }
        if targets.len() > 8 {
            summary.push_str("\n…");
        }
        self.pending_delete = Some(DeleteRequest { targets, summary });
        Ok(())
    }

    fn forget_deleted_paper(&mut self, id: i64, hash: &str, path: &str) {
        self.ai.forget_paper(id, hash);
        let _ = fs::remove_file(self.summary_path(id));
        self.detached.retain_mut(|(_, active, tabs)| {
            tabs.left.retain(|r| r.personal_id != Some(id));
            tabs.right.retain(|r| r.personal_id != Some(id));
            if active.personal_id == Some(id) {
                let Some(next) = tabs
                    .left
                    .pop()
                    .or_else(|| (!tabs.right.is_empty()).then(|| tabs.right.remove(0)))
                else {
                    return false;
                };
                *active = next;
            }
            if !tabs
                .left
                .iter()
                .chain(&tabs.right)
                .any(|r| tabs.split == Some(r.key()))
            {
                tabs.split = None;
            }
            true
        });
        self.reader_tabs_left.retain(|r| r.personal_id != Some(id));
        self.reader_tabs_right.retain(|r| r.personal_id != Some(id));
        if self
            .reader
            .as_ref()
            .is_some_and(|r| r.personal_id == Some(id))
        {
            self.close_reader_tab(self.reader_tabs_left.len());
        }
        if let Ok(mut cache) = self.ai.pdf_text_cache.lock() {
            cache.remove(path);
        }
    }

    pub(super) fn delete_forever(&mut self, request: DeleteRequest) -> Result<(), String> {
        let changed = tr(self.language, "trash_changed");
        if !self.show_trash || !self.loaded_trash || self.lan.active.is_some() {
            return Err(changed.to_string());
        }
        let visible: HashSet<_> = self.papers.iter().map(|p| p.id).collect();
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        let mut paths = HashSet::new();
        {
            let mut remove = tx
                .prepare(
                    "DELETE FROM papers
                  WHERE id=?1 AND deleted_at IS NOT NULL AND deleted_at=?2
                    AND title=?3 AND pdf_path=?4 AND COALESCE(file_hash,'')=?5
                  RETURNING pdf_path, source_path",
                )
                .map_err(|e| e.to_string())?;
            for item in &request.targets {
                if !visible.contains(&item.id) {
                    return Err(changed.to_owned());
                }
                let (path, source): (String, String) = remove
                    .query_row(
                        params![item.id, item.trashed_at, item.title, item.path, item.hash],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| changed.to_owned())?;
                if !path.is_empty() && !path.eq_ignore_ascii_case(&source) {
                    paths.insert(path);
                }
            }
        }
        // A shared attachment may also be a source of another record.
        if !paths.is_empty() {
            let mut refs = tx
                .prepare("SELECT pdf_path, source_path FROM papers")
                .map_err(|e| e.to_string())?;
            let rows = refs
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(|e| e.to_string())?;
            let mut retained = HashSet::new();
            for row in rows {
                let (pdf, src) = row.map_err(|e| e.to_string())?;
                for reference in [pdf, src] {
                    if !reference.is_empty() {
                        retained.insert(path_key(&reference));
                    }
                }
            }
            paths.retain(|p| !retained.contains(&path_key(p)));
        }
        tx.commit().map_err(|e| e.to_string())?;
        for item in request.targets {
            self.selected_ids.remove(&item.id);
            if self.selected.as_ref().is_some_and(|p| p.id == item.id) {
                self.selected = None;
                self.editor = editor::Editor::default();
                self.lookup_start = None;
                self.online_rx = None;
                self.searching_online = false;
                self.annotations.clear();
            }
            // In-flight work must not write into a later row that reuses this id.
            self.forget_deleted_paper(item.id, &item.hash, &item.path);
        }
        let unremoved = paths
            .iter()
            .filter(|p| !remove_library_copy(&self.data_dir.join("papers"), Path::new(p)))
            .count();
        self.reload()?;
        if unremoved != 0 {
            return Err(format!(
                "{} ({unremoved})",
                tr(self.language, "attachment_retained")
            ));
        }
        Ok(())
    }
}

fn path_key(path: &str) -> String {
    #[cfg(windows)]
    {
        path.replace('/', "\\").to_lowercase()
    }
    #[cfg(not(windows))]
    {
        path.to_owned()
    }
}

fn remove_library_copy(folder: &Path, file: &Path) -> bool {
    // The importer owns only direct children of <profile>/papers. In
    // particular, never remove an external original or follow a directory link.
    if file.parent() != Some(folder) || folder.is_symlink() || file.is_symlink() {
        return false;
    }
    match fs::remove_file(file) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}
