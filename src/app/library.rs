use super::*;

impl PaperApp {
    fn refresh_counts(&mut self) -> Result<(), String> {
        let mut counts = self
            .db
            .query_row(
                "SELECT COUNT(*) FILTER (WHERE deleted_at IS NULL),
                    COUNT(*) FILTER (WHERE deleted_at IS NULL AND last_read_at IS NOT NULL),
                    COUNT(*) FILTER (WHERE deleted_at IS NULL AND reading_status = 'To read'),
                    COUNT(*) FILTER (WHERE deleted_at IS NULL AND reading_status = 'Reading'),
                    COUNT(*) FILTER (WHERE deleted_at IS NULL AND reading_status = 'Read'),
                    COUNT(*) FILTER (WHERE deleted_at IS NOT NULL),
                    (SELECT COUNT(*) FROM duplicate_paper_ids)
               FROM papers",
                [],
                |r| {
                    Ok(LibraryCounts {
                        all: r.get(0)?,
                        recent: r.get(1)?,
                        to_read: r.get(2)?,
                        reading: r.get(3)?,
                        read: r.get(4)?,
                        trash: r.get(5)?,
                        duplicates: r.get(6)?,
                        collections: HashMap::new(),
                    })
                },
            )
            .map_err(|e| e.to_string())?;
        // The recursive UNION eliminates repeated (ancestor, paper) pairs,
        // including direct + nested memberships and overlapping branches.
        let mut stmt = self
            .db
            .prepare("SELECT ancestor, COUNT(*) FROM collection_members GROUP BY ancestor")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, usize>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (id, count) = row.map_err(|e| e.to_string())?;
            counts.collections.insert(id, count);
        }
        self.counts = counts;
        Ok(())
    }

    fn read_paper(row: &rusqlite::Row<'_>) -> rusqlite::Result<Paper> {
        Ok(Paper {
            id: row.get(0)?,
            title: row.get(1)?,
            authors: row.get(2)?,
            year: row.get(3)?,
            journal: row.get(4)?,
            doi: row.get(5)?,
            abstract_text: row.get(6)?,
            pdf_path: row.get(7)?,
            source_path: row.get(17)?,
            file_hash: row.get(16)?,
            tags: String::new(),
            reading_status: row.get(8)?,
            rating: row.get(9)?,
            notes: row.get(10)?,
            volume: row.get(11)?,
            issue: row.get(12)?,
            pages: row.get(13)?,
            current_page: row.get(14)?,
            last_read_at: row.get(15)?,
            collection_ids: Vec::new(),
        })
    }
    pub(super) fn reader_paper(&self, id: i64) -> Result<Paper, String> {
        self.db.query_row("SELECT id,title,authors,year,journal,doi,abstract_text,pdf_path,reading_status,rating,notes,volume,issue,pages,current_page,last_read_at,COALESCE(file_hash,''),COALESCE(source_path,'') FROM papers WHERE id=?1 AND deleted_at IS NULL",[id],Self::read_paper).map_err(|e|e.to_string())
    }
    pub(super) fn reload_reader_catalog(&mut self) -> rusqlite::Result<()> {
        let mut stmt=self.db.prepare("SELECT id,title,year,trim(pdf_path) != '' FROM papers WHERE deleted_at IS NULL ORDER BY title COLLATE NOCASE")?;
        self.reader_catalog = stmt
            .query_map([], |r| {
                Ok(crate::reader::ReaderLibraryEntry {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    year: r.get(2)?,
                    has_pdf: r.get(3)?,
                    is_open: false,
                    is_active: false,
                    collection_ids: Vec::new(),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut entries: HashMap<_, _> =
            self.reader_catalog.iter_mut().map(|e| (e.id, e)).collect();
        let mut links = self
            .db
            .prepare("SELECT paper_id,collection_id FROM paper_collections")?;
        let mut rows = links.query([])?;
        while let Some(row) = rows.next()? {
            if let Some(e) = entries.get_mut(&row.get::<_, i64>(0)?) {
                e.collection_ids.push(row.get(1)?);
            }
        }
        Ok(())
    }
    pub(super) fn reload(&mut self) -> Result<(), String> {
        if self.show_trash != self.loaded_trash {
            self.select_for_edit(None)?;
        }
        self.clear_stale_selection();
        self.refresh_counts()?;
        self.refresh_summary_index();
        self.tags = {
            let mut stmt = self
                .db
                .prepare("SELECT id, name, color FROM tags ORDER BY name COLLATE NOCASE")
                .map_err(|e| e.to_string())?;
            let values = stmt
                .query_map([], |row| {
                    Ok(Tag {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        color: row.get(2)?,
                    })
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            values
        };
        self.collections = {
            let mut stmt = self
                .db
                .prepare("SELECT id, name, parent_id FROM collections ORDER BY name COLLATE NOCASE")
                .map_err(|e| e.to_string())?;
            let collections = stmt
                .query_map([], |row| {
                    Ok(Collection {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        parent_id: row.get(2)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            collections
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };
        self.reader_catalog_dirty = true;
        let pattern = format!("%{}%", self.search.trim());
        self.papers = {
            let mut stmt = self
                .db
                .prepare(&format!(
                    "WITH RECURSIVE subcols(id) AS (
                         SELECT ?1 WHERE ?1 IS NOT NULL
                         UNION
                         SELECT c.id FROM collections c JOIN subcols s ON c.parent_id = s.id
                     )
                     SELECT p.id, p.title, p.authors, p.year, p.journal,
                            p.doi, p.abstract_text, p.pdf_path, p.reading_status, p.rating, p.notes,
                            p.volume, p.issue, p.pages, p.current_page, p.last_read_at,
                            COALESCE(p.file_hash, ''), COALESCE(p.source_path, '')
                     FROM papers p
                     WHERE (?1 IS NULL OR p.id IN (
                         SELECT paper_id FROM paper_collections
                         WHERE collection_id IN (SELECT id FROM subcols)))
                       AND (?3 IS NULL OR p.reading_status = ?3)
                       AND ((?4 = 1 AND p.deleted_at IS NOT NULL) OR (?4 = 0 AND p.deleted_at IS NULL))
                       AND (?5 = 0 OR p.last_read_at IS NOT NULL)
                       AND (?6 = 0 OR p.id IN (SELECT id FROM duplicate_paper_ids))
                       AND (?7 IS NULL OR EXISTS (SELECT 1 FROM paper_tags pt JOIN tags t ON t.id=pt.tag_id WHERE pt.paper_id=p.id AND t.name=?7))
                       AND (?2 = '%%' OR p.title LIKE ?2 OR p.authors LIKE ?2
                            OR p.year LIKE ?2 OR p.journal LIKE ?2 OR p.doi LIKE ?2
                            OR p.abstract_text LIKE ?2 OR p.full_text LIKE ?2 OR p.notes LIKE ?2 OR p.source_path LIKE ?2
 OR EXISTS(SELECT 1 FROM annotations a WHERE a.paper_id=p.id AND (a.quote LIKE ?2 OR a.note LIKE ?2))
 OR EXISTS(SELECT 1 FROM pdf_annotations a WHERE a.paper_sha256=p.file_hash AND p.file_hash<>'' AND a.group_id IS NULL AND a.deleted_at IS NULL AND (a.selected_text LIKE ?2 OR a.comment LIKE ?2))
                            OR EXISTS (SELECT 1 FROM paper_tags pt JOIN tags t ON t.id = pt.tag_id
                                       WHERE pt.paper_id = p.id AND t.name LIKE ?2))
                     ORDER BY {}",
                    match self.sort_order {
                        SortOrder::TitleDesc => "p.title COLLATE NOCASE DESC, p.id",
                        SortOrder::Authors => "p.authors COLLATE NOCASE, p.title",
                        SortOrder::AuthorsDesc => "p.authors COLLATE NOCASE DESC, p.title",
                        SortOrder::YearOldest => "CAST(p.year AS INTEGER), p.title",
                        SortOrder::Journal => "p.journal COLLATE NOCASE, p.title",
                        SortOrder::JournalDesc => "p.journal COLLATE NOCASE DESC, p.title",
                        SortOrder::Status => "CASE p.reading_status WHEN 'To read' THEN 0 WHEN 'Reading' THEN 1 ELSE 2 END, p.title",
                        SortOrder::StatusDesc => "CASE p.reading_status WHEN 'To read' THEN 0 WHEN 'Reading' THEN 1 ELSE 2 END DESC, p.title",
                        SortOrder::RatingAsc => "p.rating, p.title",
                        SortOrder::Title => "p.title COLLATE NOCASE, p.id",
                        SortOrder::YearNewest =>
                            "CAST(p.year AS INTEGER) DESC, p.title COLLATE NOCASE",
                        SortOrder::RecentlyAdded => "COALESCE(p.last_read_at, p.created_at) DESC, p.id DESC",
                        SortOrder::Rating => "p.rating DESC, p.title COLLATE NOCASE",
                    }
                ))
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(
                    params![
                        self.selected_collection,
                        pattern,
                        self.status_filter,
                        self.show_trash,
                        self.show_recent,
                        self.show_duplicates,
                        self.tag_filter
                    ],
                    Self::read_paper,
                )
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };

        // Load the editor baseline even if filters exclude it. Include it only in the
        // metadata pass below, never in the displayed results or batch selection.
        let visible_len = self.papers.len();
        if let Some(id) = self
            .selected
            .as_ref()
            .map(|p| p.id)
            .filter(|id| !self.papers.iter().any(|p| p.id == *id))
        {
            let original=self.db.query_row("SELECT id,title,authors,year,journal,doi,abstract_text,pdf_path,reading_status,rating,notes,volume,issue,pages,current_page,last_read_at,COALESCE(file_hash,''),COALESCE(source_path,'') FROM papers WHERE id=?1",[id],Self::read_paper).optional().map_err(|e|e.to_string())?;
            if let Some(p) = original {
                self.papers.push(p);
            }
        }
        // Avoid a second pair of queries and a linear search for every paper.
        let rows: HashMap<i64, usize> = self
            .papers
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id, i))
            .collect();
        // Ordinary searches intentionally allow collecting papers across
        // filters for AI organization. A destructive view is always scoped.
        if self.show_trash {
            self.selected_ids
                .retain(|id| rows.get(id).is_some_and(|&i| i < visible_len));
        }
        if !rows.is_empty() {
            let mut tags = self
                .db
                .prepare(
                    "SELECT pt.paper_id,t.name FROM paper_tags pt
                JOIN tags t ON t.id=pt.tag_id ORDER BY pt.paper_id, t.name COLLATE NOCASE",
                )
                .map_err(|e| e.to_string())?;
            let mut links = self
                .db
                .prepare(
                    "SELECT paper_id,collection_id FROM paper_collections
                ORDER BY paper_id,collection_id",
                )
                .map_err(|e| e.to_string())?;
            let pairs = tags
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                .map_err(|e| e.to_string())?;
            for pair in pairs {
                let (id, name) = pair.map_err(|e| e.to_string())?;
                if let Some(&index) = rows.get(&id) {
                    let tags = &mut self.papers[index].tags;
                    if !tags.is_empty() {
                        tags.push_str(", ");
                    }
                    tags.push_str(&name);
                }
            }
            let pairs = links
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
                .map_err(|e| e.to_string())?;
            for pair in pairs {
                let (id, cid) = pair.map_err(|e| e.to_string())?;
                if let Some(&index) = rows.get(&id) {
                    self.papers[index].collection_ids.push(cid);
                }
            }
        }
        self.rebase_editor();
        self.hidden_original = if self.papers.len() > visible_len {
            self.papers.pop()
        } else {
            None
        };
        if self.loaded_collection != self.selected_collection
            || self.loaded_trash != self.show_trash
            || self.loaded_tag_filter != self.tag_filter
            || self.loaded_recent != self.show_recent
            || self.loaded_duplicates != self.show_duplicates
            || self.loaded_status_filter != self.status_filter
        {
            self.selected_ids.clear();
            self.selection_anchor = None;
            self.selection_group = self.selected_collection;
        } else if self.loaded_search != self.search {
            // Checked items can span searches for batch actions. Range selection starts afresh.
            self.selection_anchor = None;
        }
        self.loaded_search = self.search.clone();
        self.loaded_collection = self.selected_collection;
        self.loaded_status_filter = self.status_filter.clone();
        self.loaded_sort_order = self.sort_order;
        self.loaded_trash = self.show_trash;
        self.loaded_recent = self.show_recent;
        self.loaded_duplicates = self.show_duplicates;
        self.loaded_tag_filter = self.tag_filter.clone();
        Ok(())
    }

    pub(super) fn save_selected(&mut self) -> Result<(), String> {
        let Some(paper) = self.selected.clone() else {
            return Ok(());
        };
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        let updated = tx
            .execute(
                "UPDATE papers SET title=?1, authors=?2, year=?3, journal=?4,
                    doi=?5, abstract_text=?6, reading_status=?7, rating=?8, notes=?9,
                    volume=?10, issue=?11, pages=?12, current_page=?13,
                    last_read_at=CASE WHEN ?14='Read' THEN CURRENT_TIMESTAMP ELSE last_read_at END
                 WHERE id=?15",
                params![
                    paper.title.trim(),
                    paper.authors.trim(),
                    paper.year.trim(),
                    paper.journal.trim(),
                    paper.doi.trim(),
                    paper.abstract_text.trim(),
                    paper.reading_status,
                    paper.rating,
                    paper.notes.trim(),
                    paper.volume.trim(),
                    paper.issue.trim(),
                    paper.pages.trim(),
                    paper.current_page.max(1),
                    paper.reading_status,
                    paper.id
                ],
            )
            .map_err(|e| e.to_string())?;

        if updated != 1 {
            return Err(tr(self.language, "missing_draft_base").into());
        }
        tx.execute("DELETE FROM paper_tags WHERE paper_id=?1", [paper.id])
            .map_err(|e| e.to_string())?;
        for tag in paper
            .tags
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            tx.execute("INSERT OR IGNORE INTO tags (name) VALUES (?1)", [tag])
                .map_err(|e| e.to_string())?;
            let tag_id: i64 = tx
                .query_row("SELECT id FROM tags WHERE name=?1", [tag], |row| row.get(0))
                .map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT OR IGNORE INTO paper_tags (paper_id, tag_id) VALUES (?1, ?2)",
                params![paper.id, tag_id],
            )
            .map_err(|e| e.to_string())?;
        }

        // Keep unchanged membership rows intact so their AI undo records survive saving notes.
        let previous: Vec<i64> = {
            let mut q = tx
                .prepare("SELECT collection_id FROM paper_collections WHERE paper_id=?1")
                .map_err(|e| e.to_string())?;
            let rows = q
                .query_map([paper.id], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
        };
        for cid in previous {
            if !paper.collection_ids.contains(&cid) {
                tx.execute(
                    "DELETE FROM paper_collections WHERE paper_id=?1 AND collection_id=?2",
                    [paper.id, cid],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        for collection_id in paper.collection_ids {
            tx.execute(
                "INSERT OR IGNORE INTO paper_collections (paper_id, collection_id) VALUES (?1, ?2)",
                params![paper.id, collection_id],
            )
            .map_err(|e| e.to_string())?;
        }
        database::drafts::clear(&tx, paper.id)?;
        tx.commit().map_err(|e| e.to_string())?;
        self.mark_form_saved();
        let duplicate: bool = self
            .db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM duplicate_paper_ids WHERE id=?1)",
                [paper.id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        self.notice = if duplicate {
            "Saved. A paper with a matching title or DOI already exists."
        } else {
            "Paper details saved."
        }
        .to_owned();
        self.reload()?;
        self.selected = self.saved_paper(paper.id).cloned();
        self.mark_form_saved();
        Ok(())
    }

    pub(super) fn add_collection(&mut self) -> Result<(), String> {
        self.add_subcollection(None, &self.new_collection.clone())?;
        self.new_collection.clear();
        Ok(())
    }

    pub(super) fn remove_to_trash(&mut self, paper_id: i64) -> Result<(), String> {
        if self.selected.as_ref().is_some_and(|p| p.id == paper_id) {
            self.select_for_edit(None)?;
        }
        self.db
            .execute(
                "UPDATE papers SET deleted_at=CURRENT_TIMESTAMP WHERE id=?1 AND deleted_at IS NULL",
                [paper_id],
            )
            .map_err(|e| e.to_string())?;
        self.reload()
    }

    pub(super) fn restore_from_trash(&mut self, paper_id: i64) -> Result<(), String> {
        if self.selected.as_ref().is_some_and(|p| p.id == paper_id) {
            self.select_for_edit(None)?;
        }
        self.db
            .execute(
                "UPDATE papers SET deleted_at=NULL WHERE id=?1 AND deleted_at IS NOT NULL",
                [paper_id],
            )
            .map_err(|e| e.to_string())?;
        self.reload()
    }

    pub(super) fn create_empty_paper(&mut self) -> Result<(), String> {
        self.checkpoint_form()?;
        self.db.execute("INSERT INTO papers (title, created_at) VALUES ('Untitled paper', CURRENT_TIMESTAMP)", [])
            .map_err(|e| e.to_string())?;
        let id = self.db.last_insert_rowid();
        if let Some(collection_id) = self.selected_collection {
            self.db.execute("INSERT OR IGNORE INTO paper_collections (paper_id, collection_id) VALUES (?1, ?2)", params![id, collection_id])
                .map_err(|e| e.to_string())?;
        }
        self.reload()?;
        self.select_for_edit(self.papers.iter().find(|paper| paper.id == id).cloned())
    }

    pub(super) fn set_paper_status(&mut self, paper_id: i64, status: &str) -> Result<(), String> {
        self.db
            .execute(
                "UPDATE papers SET reading_status=?1 WHERE id=?2",
                params![status, paper_id],
            )
            .map_err(|e| e.to_string())?;
        if let Some(sel) = self.selected.as_mut().filter(|p| p.id == paper_id) {
            sel.reading_status = status.to_owned();
        }
        self.reload()
    }

    pub(super) fn rename_paper(&mut self, paper_id: i64, raw_title: &str) -> Result<(), String> {
        let title = raw_title.trim();
        if title.is_empty() {
            return Err(if self.language == Language::Chinese {
                "标题不能为空。".to_owned()
            } else {
                "Title cannot be empty.".to_owned()
            });
        }
        let updated = self.db.execute("UPDATE papers SET title=?1 WHERE id=?2",params![title,paper_id])
            .map_err(|e|e.to_string())?;
        if updated!=1 { return Err("文献不存在，重命名未保存".into()); }
        if let Some(sel) = self.selected.as_mut().filter(|p| p.id == paper_id) {
            sel.title = title.to_owned();
        }
        self.rename_paper_id = None;
        self.rename_paper_title.clear();
        self.reload()
    }

    pub(super) fn copy_papers_to_clipboard(&mut self, ctx: &egui::Context, ids: Vec<i64>, cut_source: Option<i64>) {
        if ids.is_empty() {
            return;
        }
        let n = ids.len();
        self.clipboard_paper_ids = ids.clone();
        self.clipboard_cut_source = cut_source;
        let titles = self
            .papers
            .iter()
            .filter(|p| ids.contains(&p.id))
            .map(|p| p.title.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        ctx.copy_text(if titles.trim().is_empty() {
            format!("{n} papers")
        } else {
            titles
        });
        let action = if cut_source.is_some() {
            "已剪切"
        } else {
            "已复制"
        };
        self.set_notice(
            NoticeKind::Success,
            format!("{action} {n} 篇文献，进入目标合集后按 Ctrl+V 或右键粘贴"),
        );
    }

    pub(super) fn paste_papers_to(&mut self, target: i64) {
        if self.clipboard_paper_ids.is_empty() {
            return;
        }
        let source_collection = self.clipboard_cut_source;
        let ids = self.clipboard_paper_ids.clone();
        let is_cut = source_collection.is_some();
        self.transfer_papers(
            &DragPapers {
                paper_ids: ids,
                source_collection,
            },
            target,
            !is_cut,
        );
        if is_cut {
            self.clipboard_paper_ids.clear();
            self.clipboard_cut_source = None;
        }
    }

    pub(super) fn paper_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() || self.dedup_plan.is_some() {
            return;
        }
        // Native egui integrations may translate keys into clipboard events.
        let (copy, cut, paste, undo, redo, select_all, rename_key, delete_key, back_key) = ctx.input(|i| {
            let cmd = i.modifiers.ctrl || i.modifiers.command;
            let shift = i.modifiers.shift;
            (
                i.events.iter().any(|e| matches!(e, egui::Event::Copy))
                    || (cmd && i.key_pressed(egui::Key::C)),
                i.events.iter().any(|e| matches!(e, egui::Event::Cut))
                    || (cmd && i.key_pressed(egui::Key::X)),
                i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))
                    || (cmd && i.key_pressed(egui::Key::V)),
                cmd && !shift && i.key_pressed(egui::Key::Z),
                (cmd && i.key_pressed(egui::Key::Y))
                    || (cmd && shift && i.key_pressed(egui::Key::Z)),
                cmd && i.key_pressed(egui::Key::A),
                i.key_pressed(egui::Key::F2),
                i.key_pressed(egui::Key::Delete),
                i.key_pressed(egui::Key::Backspace),
            )
        });
        if undo {
            if let Err(e) = self.undo_move() {
                self.set_notice(NoticeKind::Error, e);
            }
            return;
        }
        if redo {
            if let Err(e) = self.redo_move() {
                self.set_notice(NoticeKind::Error, e);
            }
            return;
        }
        if select_all && !self.papers.is_empty() {
            self.selected_ids = self.papers.iter().map(|p| p.id).collect();
            self.selection_group = self.selected_collection;
            return;
        }
        if back_key {
            if let Some(cid) = self.selected_collection {
                if let Some(parent_id) = self
                    .collections
                    .iter()
                    .find(|c| c.id == cid)
                    .and_then(|c| c.parent_id)
                {
                    self.selected_collection = Some(parent_id);
                }
            }
            return;
        }
        if rename_key {
            if self.f2_focus_collection {
                if let Some(cid) = self.selected_collection {
                    if let Some(col) = self.collections.iter().find(|c| c.id == cid) {
                        self.rename_collection_id = Some(cid);
                        self.rename_collection_focus_pending=true;
                        self.new_collection_name = self.collection_display_name(col);
                        return;
                    }
                }
            }
            if let Some(p) = self.selected.clone() {
                self.rename_paper_id = Some(p.id);
                self.rename_paper_title = p.title;
                self.rename_paper_focus_pending = true;
            }
            return;
        }
        if delete_key && !self.show_trash {
            let ids: Vec<i64> = if !self.selected_ids.is_empty() {
                self.selected_ids.iter().copied().collect()
            } else if let Some(p) = &self.selected {
                vec![p.id]
            } else {
                Vec::new()
            };
            if !ids.is_empty() {
                let count = ids.len();
                for id in ids {
                    let _ = self.remove_to_trash(id);
                }
                self.selected_ids.clear();
                self.set_notice(NoticeKind::Info, format!("已将 {count} 篇文献移至回收站"));
            }
            return;
        }
        if copy || cut {
            let mut ids: Vec<_> = self.selected_ids.iter().copied().collect();
            ids.sort_unstable();
            if ids.is_empty() {
                ids.extend(self.selected.as_ref().map(|p| p.id));
            }
            let cut_src = if cut {
                self.selection_group.or(self.selected_collection)
            } else {
                None
            };
            self.copy_papers_to_clipboard(ctx, ids, cut_src);
        }
        if paste && !self.clipboard_paper_ids.is_empty() {
            if let Some(target) = self.selected_collection {
                self.paste_papers_to(target);
            } else {
                self.set_notice(NoticeKind::Info, "请先选择一个目标合集后再粘贴（Ctrl+V）");
            }
        }
    }

    // A child section can also display papers from deeper descendants.
    // Only remove a link we can identify without guessing between folders.
    fn move_sources(&self, papers: &DragPapers, source: i64) -> Result<HashMap<i64, i64>, String> {
        let subtree: HashSet<_> = self
            .collection_tree(Some(source))
            .into_iter()
            .map(|(_, c)| c.id)
            .collect();
        let mut sources = HashMap::new();
        let mut query = self
            .db
            .prepare("SELECT collection_id FROM paper_collections WHERE paper_id=?1")
            .map_err(|e| e.to_string())?;
        for id in &papers.paper_ids {
            let links = query
                .query_map([id], |r| r.get::<_, i64>(0))
                .map_err(|e| e.to_string())?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|e| e.to_string())?;
            let mut nested = links.iter().filter(|c| subtree.contains(c));
            let actual = if links.contains(&source) {
                source
            } else {
                let Some(&only) = nested.next() else {
                    return Err("文献归属已变化，请重新选择".into());
                };
                if nested.next().is_some() {
                    return Err("文献同时归属多个子合集，请进入具体合集移动".into());
                }
                only
            };
            sources.insert(*id, actual);
        }
        Ok(sources)
    }
    pub(super) fn remove_membership(&mut self, papers: &DragPapers) -> Result<(), String> {
        let source = papers.source_collection.ok_or("请在合集中选择文献")?;
        let removed = self.move_sources(papers, source)?;
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        for (id, col) in &removed {
            tx.execute(
                "DELETE FROM paper_collections WHERE paper_id=?1 AND collection_id=?2",
                params![id, col],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        if removed.is_empty() {
            return Err("文献未直接归属此合集".into());
        }
        if let Some(p) = self.selected.as_mut() {
            p.collection_ids.retain(|id| Some(id) != removed.get(&p.id));
        }
        self.selected_ids.retain(|id| !removed.contains_key(id));
        self.pending_moves.push(PendingMove::Local {
            target: None,
            removed,
            added: vec![],
        });
        self.redo_moves.clear();
        self.reload()
    }

    pub(super) fn undo_move(&mut self) -> Result<(), String> {
        let Some(op) = self.pending_moves.last().cloned() else {
            return Ok(());
        };
        match &op {
            PendingMove::Group(original, target) => {
                let mut current =
                    database::shared::paper(&self.db, &original.group_id, &original.id)?
                        .ok_or("文献已不存在")?;
                if current.folder_id != *target || current.deleted_at.is_some() {
                    return Err("请等待群组同步，或检查文献是否已被再次移动".into());
                }
                current.folder_id = original.folder_id.clone();
                let group = current.group_id.clone();
                self.submit_group(
                    &group,
                    crate::collab::protocol::SyncPayload::PaperUpsert { paper: current },
                )?;
            }
            PendingMove::GroupFolderMove {
                group_id,
                folder_id,
                old_parent,
                ..
            } => {
                let Some(mut folder) = self
                    .lan
                    .folders
                    .iter()
                    .find(|f| &f.id == folder_id && &f.group_id == group_id)
                    .cloned()
                else {
                    return Err("群组文件夹已不存在".into());
                };
                folder.parent_id = old_parent.clone();
                self.submit_group(
                    group_id,
                    crate::collab::protocol::SyncPayload::FolderUpsert { folder },
                )?;
            }
            PendingMove::CollectionMove { id, old_parent, .. } => {
                let col = self
                    .collections
                    .iter()
                    .find(|c| c.id == *id)
                    .ok_or("合集已不存在")?;
                let leaf = self.collection_display_name(col);
                self.update_collection_path(*id, *old_parent, &leaf)?;
            }
            PendingMove::CollectionRename { id, old_name, .. } => {
                let parent = self
                    .collections
                    .iter()
                    .find(|c| c.id == *id)
                    .ok_or("合集已不存在")?
                    .parent_id;
                self.update_collection_path(*id, parent, old_name)?;
            }
            PendingMove::Local {
                target,
                removed,
                added,
            } => {
                let tx = self.db.transaction().map_err(|e| e.to_string())?;
                for (id, source) in removed {
                    tx.execute(
                        "INSERT OR IGNORE INTO paper_collections(paper_id,collection_id) VALUES(?1,?2)",
                        params![id, source],
                    )
                    .map_err(|e| e.to_string())?;
                }
                for id in added {
                    tx.execute(
                        "DELETE FROM paper_collections WHERE paper_id=?1 AND collection_id=?2",
                        params![id, target],
                    )
                    .map_err(|e| e.to_string())?;
                }
                tx.commit().map_err(|e| e.to_string())?;
                if let Some(p) = &mut self.selected {
                    if added.contains(&p.id) {
                        p.collection_ids.retain(|c| Some(*c) != *target);
                    }
                    if let Some(source) = removed.get(&p.id) {
                        if !p.collection_ids.contains(source) {
                            p.collection_ids.push(*source);
                        }
                    }
                }
            }
        }
        self.pending_moves.pop();
        self.redo_moves.push(op);
        self.reload()?;
        self.set_notice(NoticeKind::Success, "已撤销上一步操作 (Ctrl+Z)");
        Ok(())
    }

    pub(super) fn redo_move(&mut self) -> Result<(), String> {
        let Some(op) = self.redo_moves.pop() else {
            return Ok(());
        };
        match &op {
            PendingMove::Group(original, target) => {
                let mut current =
                    database::shared::paper(&self.db, &original.group_id, &original.id)?
                        .ok_or("文献已不存在")?;
                current.folder_id = target.clone();
                let group = current.group_id.clone();
                self.submit_group(
                    &group,
                    crate::collab::protocol::SyncPayload::PaperUpsert { paper: current },
                )?;
            }
            PendingMove::GroupFolderMove {
                group_id,
                folder_id,
                new_parent,
                ..
            } => {
                let Some(mut folder) = self
                    .lan
                    .folders
                    .iter()
                    .find(|f| &f.id == folder_id && &f.group_id == group_id)
                    .cloned()
                else {
                    return Err("群组文件夹已不存在".into());
                };
                folder.parent_id = new_parent.clone();
                self.submit_group(
                    group_id,
                    crate::collab::protocol::SyncPayload::FolderUpsert { folder },
                )?;
            }
            PendingMove::CollectionMove { id, new_parent, .. } => {
                let col = self
                    .collections
                    .iter()
                    .find(|c| c.id == *id)
                    .ok_or("合集已不存在")?;
                let leaf = self.collection_display_name(col);
                self.update_collection_path(*id, *new_parent, &leaf)?;
            }
            PendingMove::CollectionRename { id, new_name, .. } => {
                let parent = self
                    .collections
                    .iter()
                    .find(|c| c.id == *id)
                    .ok_or("合集已不存在")?
                    .parent_id;
                self.update_collection_path(*id, parent, new_name)?;
            }
            PendingMove::Local {
                target,
                removed,
                added,
            } => {
                let tx = self.db.transaction().map_err(|e| e.to_string())?;
                for (id, source) in removed {
                    tx.execute(
                        "DELETE FROM paper_collections WHERE paper_id=?1 AND collection_id=?2",
                        params![id, source],
                    )
                    .map_err(|e| e.to_string())?;
                }
                if let Some(t) = target {
                    for id in added {
                        tx.execute(
                            "INSERT OR IGNORE INTO paper_collections(paper_id,collection_id) VALUES(?1,?2)",
                            params![id, t],
                        )
                        .map_err(|e| e.to_string())?;
                    }
                }
                tx.commit().map_err(|e| e.to_string())?;
                if let Some(p) = &mut self.selected {
                    if let Some(source) = removed.get(&p.id) {
                        p.collection_ids.retain(|c| c != source);
                    }
                    if let Some(t) = target {
                        if added.contains(&p.id) && !p.collection_ids.contains(t) {
                            p.collection_ids.push(*t);
                        }
                    }
                }
            }
        }
        self.pending_moves.push(op);
        self.reload()?;
        self.set_notice(NoticeKind::Success, "已重做操作 (Ctrl+Y)");
        Ok(())
    }
    pub(super) fn transfer_papers(&mut self, papers: &DragPapers, target: i64, paste: bool) {
        if let Err(e) = self.link_papers(papers, target, paste) {
            self.set_notice(NoticeKind::Error, e);
        }
    }

    fn link_papers(&mut self, papers: &DragPapers, target: i64, paste: bool) -> Result<(), String> {
        let src = papers.source_collection.filter(|&id| id != target);
        let sources = src
            .map(|s| self.move_sources(papers, s))
            .transpose()?
            .unwrap_or_default();
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        let mut added = Vec::new();
        let mut removed = HashMap::new();
        let mut linked = Vec::new();
        for &id in &papers.paper_ids {
            if !tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM papers WHERE id=?1 AND deleted_at IS NULL)",
                    [id],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(|e| e.to_string())?
            {
                continue;
            }
            if tx
                .execute(
                    "INSERT OR IGNORE INTO paper_collections(paper_id,collection_id) VALUES(?1,?2)",
                    params![id, target],
                )
                .map_err(|e| e.to_string())?
                > 0
            {
                added.push(id);
            }
            if let Some(&source) = sources.get(&id).filter(|&&s| s != target) {
                if tx
                    .execute(
                        "DELETE FROM paper_collections WHERE paper_id=?1 AND collection_id=?2",
                        params![id, source],
                    )
                    .map_err(|e| e.to_string())?
                    > 0
                {
                    removed.insert(id, source);
                }
            }
            linked.push(id);
        }
        tx.commit().map_err(|e| e.to_string())?;
        if !removed.is_empty() || !added.is_empty() {
            if !removed.is_empty() {
                self.selected_ids.retain(|id| !removed.contains_key(id));
            }
            self.pending_moves.push(PendingMove::Local {
                target: Some(target),
                removed,
                added,
            });
            self.redo_moves.clear();
        }
        let first = *linked.first().ok_or("没有可用的文献")?;
        if paste {
            self.search.clear();
            self.status_filter = None;
            self.tag_filter = None;
            self.show_trash = false;
            self.show_recent = false;
            self.show_duplicates = false;
            self.collapsed_paper_groups.remove(&(target, target));
        }
        self.reload()?;
        if paste {
            self.select_for_edit(self.papers.iter().find(|p| p.id == first).cloned())?;
            self.scroll_to_paper_id = Some(first);
        } else if let Some(p) = &mut self.selected {
            if linked.contains(&p.id) {
                p.collection_ids
                    .retain(|id| Some(id) != sources.get(&p.id) || *id == target);
                if !p.collection_ids.contains(&target) {
                    p.collection_ids.push(target);
                }
            }
        }
        let verb = if paste {
            "粘贴"
        } else if src.is_some() {
            "移动"
        } else {
            "复制"
        };
        self.set_notice(
            NoticeKind::Success,
            format!(
                "已{verb} {} 篇文献到「{}」",
                linked.len(),
                self.collection_full_path(target)
            ),
        );
        Ok(())
    }

    pub(super) fn scan_duplicates(&mut self) -> Result<(), String> {
        let scope = self.selected_collection.map_or_else(
            || "全部文献".to_string(),
            |id| self.collection_full_path(id),
        );
        self.dedup_plan = None;
        let plan = self.duplicate_groups(scope).map_err(|e| e.to_string())?;
        if plan.groups.is_empty() {
            self.set_notice(NoticeKind::Info, "当前目录及子目录未发现重复文献");
        } else {
            self.dedup_plan = Some(plan);
        }
        Ok(())
    }
    fn duplicate_groups(&self, scope: String) -> rusqlite::Result<DedupPlan> {
        let mut stmt = self.db.prepare("WITH RECURSIVE scope(id) AS (
            SELECT ?1 UNION SELECT c.id FROM collections c JOIN scope s ON c.parent_id=s.id
        ) SELECT id,pdf_path,doi,title,length(notes),
 (SELECT count(*) FROM annotations WHERE paper_id=p.id)+(SELECT count(*) FROM pdf_annotations WHERE paper_sha256=p.file_hash AND group_id IS NULL AND deleted_at IS NULL),
 (SELECT group_concat(name,', ') FROM tags JOIN paper_tags ON tag_id=tags.id WHERE paper_id=p.id),
 (SELECT count(*) FROM doc_citations WHERE paper_id=p.id) FROM papers p
        WHERE deleted_at IS NULL AND (?1 IS NULL OR EXISTS (
            SELECT 1 FROM paper_collections pc WHERE pc.paper_id=p.id AND collection_id IN (SELECT id FROM scope)))
        ORDER BY ((trim(pdf_path)!='') + (trim(doi)!='') + (trim(title)!='') + (trim(authors)!='')
            + (trim(year)!='') + (trim(journal)!='') + (trim(abstract_text)!='') + (trim(notes)!='')
            + (trim(volume)!='') + (trim(issue)!='') + (trim(pages)!='')) DESC, created_at DESC, id DESC")?;
        let mut rows = stmt.query([self.selected_collection])?;
        let mut buckets = std::collections::BTreeMap::<(usize, String), Vec<i64>>::new();
        let mut details = HashMap::new();
        let mut files_by_size = HashMap::<u64, Vec<(i64, String)>>::new();
        while let Some(row) = rows.next()? {
            let id = row.get::<_, i64>(0)?;
            let path = row.get::<_, String>(1)?;
            let doi = row.get::<_, String>(2)?;
            let title = row.get::<_, String>(3)?;
            details.insert(
                id,
                format!(
                    "#{id} {title} · {doi}\n笔记 {} 字 · 批注 {} · 标签 {} · 引用文档 {}\n{path}",
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, Option<String>>(6)?
                        .unwrap_or_else(|| "—".into()),
                    row.get::<_, i64>(7)?
                ),
            );
            if let Ok(meta) = fs::metadata(&path) {
                if meta.is_file() && meta.len() > 0 {
                    files_by_size
                        .entry(meta.len())
                        .or_default()
                        .push((id, path));
                }
            }
            for (i, key) in [
                (1, doi.trim().to_lowercase()),
                (2, title.trim().to_lowercase()),
            ] {
                if !key.is_empty() {
                    buckets.entry((i, key)).or_default().push(id);
                }
            }
        }
        for files in files_by_size.into_values().filter(|files| files.len() > 1) {
            for (id, path) in files {
                if let Ok(hash) = pdf_tools::file_hash(Path::new(&path)) {
                    buckets.entry((0, hash)).or_default().push(id);
                }
            }
        }
        let mut groups = Vec::new();
        let mut seen = HashSet::new();
        for ((i, key), ids) in buckets {
            if ids.len() < 2 || !seen.insert(ids.clone()) {
                continue;
            }
            groups.push(DedupGroup {
                keep: ids[0],
                recycle: if i == 0 {
                    ids[1..].iter().copied().collect()
                } else {
                    HashSet::new()
                },
                ids,
                exact: (i == 0).then_some(key),
                reason: [
                    "PDF 内容相同",
                    "仅 DOI 匹配，需手动选择",
                    "题名匹配，需手动选择",
                ][i]
                    .into(),
            });
        }
        Ok(DedupPlan {
            scope,
            groups,
            details,
        })
    }

    pub(super) fn confirm_dedup(&mut self) -> Result<(), String> {
        let Some(plan) = self.dedup_plan.take() else {
            return Ok(());
        };
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        let mut removed = HashSet::new();
        let keepers: HashSet<_> = plan
            .groups
            .iter()
            .filter(|g| !g.recycle.is_empty())
            .map(|g| g.keep)
            .collect();
        for group in plan.groups {
            if group.recycle.is_empty() {
                continue;
            }
            let keep = group.keep;
            for &id in group.recycle.iter().chain(std::iter::once(&keep)) {
                let path: String = tx
                    .query_row(
                        "SELECT pdf_path FROM papers WHERE id=?1 AND deleted_at IS NULL",
                        [id],
                        |r| r.get(0),
                    )
                    .map_err(|_| "记录已变化，请重新扫描")?;
                if let Some(hash) = &group.exact {
                    if pdf_tools::file_hash(Path::new(&path))? != *hash {
                        return Err("文件已更改，请重新扫描".into());
                    }
                }
            }
            for id in group.recycle {
                if keepers.contains(&id) || removed.contains(&id) {
                    return Err("同一记录被重复处理或同时选为保留项，请分批操作".into());
                }
                tx.execute(
                    "INSERT OR IGNORE INTO paper_collections(paper_id,collection_id)
                    SELECT ?1,collection_id FROM paper_collections WHERE paper_id=?2",
                    params![keep, id],
                )
                .map_err(|e| e.to_string())?;
                if tx.execute("UPDATE papers SET deleted_at=CURRENT_TIMESTAMP WHERE id=?1 AND deleted_at IS NULL",[id]).map_err(|e|e.to_string())?!=1{return Err("回收失败".into());}
                removed.insert(id);
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        self.selected_ids.retain(|id| !removed.contains(id));
        self.clipboard_paper_ids.retain(|id| !removed.contains(id));
        self.reload()?;
        if let Some(selected) = &mut self.selected {
            if removed.contains(&selected.id) {
                self.select_for_edit(None)?;
            } else if let Some(updated) = self.papers.iter().find(|p| p.id == selected.id) {
                selected.collection_ids = updated.collection_ids.clone();
            }
        }
        self.set_notice(
            NoticeKind::Success,
            format!("已将 {} 篇重复文献移入回收站", removed.len()),
        );
        Ok(())
    }

    pub(super) fn batch_set_status(&mut self, status: &str) -> Result<(), String> {
        for id in &self.selected_ids {
            self.db
                .execute(
                    "UPDATE papers SET reading_status=?1 WHERE id=?2",
                    params![status, id],
                )
                .map_err(|e| e.to_string())?;
        }
        self.notice = if self.language == Language::Chinese {
            format!("已更新 {} 篇文献。", self.selected_ids.len())
        } else {
            format!("Updated {} papers.", self.selected_ids.len())
        };
        self.reload()
    }

    pub(super) fn batch_trash(&mut self) -> Result<(), String> {
        if self
            .selected
            .as_ref()
            .is_some_and(|p| self.selected_ids.contains(&p.id))
        {
            self.select_for_edit(None)?;
        }
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        for id in &self.selected_ids {
            tx.execute(
                "UPDATE papers SET deleted_at=CURRENT_TIMESTAMP WHERE id=?1 AND deleted_at IS NULL",
                [id],
            )
                .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        self.selected_ids.clear();
        self.reload()
    }

    pub(super) fn add_subcollection(
        &mut self,
        parent_id: Option<i64>,
        raw_name: &str,
    ) -> Result<(), String> {
        let name = raw_name.trim();
        if name.is_empty() {
            return Ok(());
        }
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        database::organize::ensure_segment(&tx, parent_id, name, None)?;
        tx.commit().map_err(|e| e.to_string())?;
        if let Some(pid) = parent_id {
            self.expanded_collections.insert(pid);
        }
        self.reload()
    }

    pub(super) fn collection_display_name(&self, col: &Collection) -> String {
        let Some(pid) = col.parent_id else {
            return col.name.clone();
        };
        let mut name = col.name.as_str();
        if let Some(parent) = self.collections.iter().find(|c| c.id == pid) {
            if let Some(rest) = name.strip_prefix(&parent.name) {
                if let Some(short) = rest.trim_start().strip_prefix(['/', '-']) {
                    name = short;
                }
            }
        }
        name.rsplit(" / ").next().unwrap_or(name).trim().to_owned()
    }

    /// Walk the descendants in sidebar order, starting at depth zero.
    pub(super) fn collection_tree(&self, parent: Option<i64>) -> Vec<(usize, &Collection)> {
        let mut children = HashMap::<_, Vec<_>>::new();
        for col in self.collections.iter().rev() {
            children.entry(col.parent_id).or_default().push(col);
        }
        let mut stack = vec![(0, parent)];
        let mut tree = Vec::new();
        while let Some((depth, id)) = stack.last().copied() {
            if let Some(col) = children.get_mut(&id).and_then(Vec::pop) {
                tree.push((depth, col));
                stack.push((depth + 1, Some(col.id)));
            } else {
                stack.pop();
            }
        }
        tree
    }

    pub(super) fn collection_full_path(&self, id: i64) -> String {
        let mut parts = Vec::new();
        let mut cur = Some(id);
        for _ in 0..8 {
            let Some(cid) = cur else { break };
            let Some(col) = self.collections.iter().find(|c| c.id == cid) else {
                break;
            };
            parts.push(self.collection_display_name(col));
            cur = col.parent_id;
        }
        parts.reverse();
        parts.join(" / ")
    }

    pub(super) fn move_collection(
        &mut self,
        id: i64,
        new_parent: Option<i64>,
    ) -> Result<(), String> {
        if new_parent == Some(id) {
            return Ok(());
        }
        // Prevent cycles: ensure `new_parent` is not a descendant of `id`.
        let mut cursor = new_parent;
        for _ in 0..32 {
            let Some(cid) = cursor else { break };
            if cid == id {
                return Err("不能将父合集移动到自己的子合集中。".into());
            }
            cursor = self
                .collections
                .iter()
                .find(|c| c.id == cid)
                .and_then(|c| c.parent_id);
        }
        let col = self
            .collections
            .iter()
            .find(|c| c.id == id)
            .ok_or("合集不存在")?;
        let old_parent = col.parent_id;
        if old_parent == new_parent {
            return Ok(());
        }
        let leaf = self.collection_display_name(col);
        self.update_collection_path(id, new_parent, &leaf)?;
        if let Some(pid) = new_parent {
            self.expanded_collections.insert(pid);
        }
        self.pending_moves.push(PendingMove::CollectionMove {
            id,
            old_parent,
            new_parent,
        });
        self.redo_moves.clear();
        self.reload()
    }

    fn update_collection_path(
        &mut self,
        id: i64,
        parent: Option<i64>,
        leaf: &str,
    ) -> Result<(), String> {
        let mut changes = vec![(id, parent, leaf.to_owned())];
        changes.extend(
            self.collection_tree(Some(id))
                .into_iter()
                .map(|(_, c)| (c.id, c.parent_id, self.collection_display_name(c))),
        );
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        for (cid, pid, leaf) in changes {
            let name = database::organize::collection_name(&tx, pid, &leaf)?;
            tx.execute(
                "UPDATE collections SET name=?1,parent_id=?2 WHERE id=?3",
                params![name, pid, cid],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub(super) fn rename_collection(&mut self, id: i64, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(());
        }
        let col = self
            .collections
            .iter()
            .find(|c| c.id == id)
            .ok_or("合集不存在")?;
        let parent = col.parent_id;
        let old_name = self.collection_display_name(col);
        if old_name == name {
            self.rename_collection_id = None;
            return Ok(());
        }
        self.update_collection_path(id, parent, name)?;
        self.pending_moves.push(PendingMove::CollectionRename {
            id,
            old_name,
            new_name: name.to_owned(),
        });
        self.redo_moves.clear();
        self.rename_collection_id = None;
        self.reload()
    }

    pub(super) fn delete_collection(&mut self, id: i64) -> Result<(), String> {
        self.db
            .execute("DELETE FROM collections WHERE id=?1", [id])
            .map_err(|e| e.to_string())?;
        if self.selected_collection == Some(id) {
            self.selected_collection = None;
        }
        self.reload()
    }

    pub(super) fn rename_tag(&mut self, id: i64, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(());
        }
        self.db
            .execute("UPDATE tags SET name=?1 WHERE id=?2", params![name, id])
            .map_err(|e| e.to_string())?;
        self.rename_tag_id = None;
        self.reload()
    }

    pub(super) fn set_tag_color(&mut self, id: i64, color: &str) -> Result<(), String> {
        self.db
            .execute("UPDATE tags SET color=?1 WHERE id=?2", params![color, id])
            .map_err(|e| e.to_string())?;
        self.reload()
    }

    pub(super) fn delete_tag(&mut self, id: i64) -> Result<(), String> {
        let removed_name = self
            .tags
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.name.clone());
        self.db
            .execute("DELETE FROM tags WHERE id=?1", [id])
            .map_err(|e| e.to_string())?;
        if self.rename_tag_id == Some(id) {
            self.rename_tag_id = None;
            self.rename_tag_name.clear();
        }
        if removed_name.is_some() && self.tag_filter == removed_name {
            self.tag_filter = None;
        }
        self.reload()
    }

    fn saved_paper(&self, id: i64) -> Option<&Paper> {
        self.papers
            .iter()
            .chain(self.hidden_original.iter())
            .find(|p| p.id == id)
    }

    pub(super) fn locate_selected(&mut self) -> Result<(), String> {
        let Some(id) = self.selected.as_ref().map(|p| p.id) else {
            return Ok(());
        };
        let trash: bool = self
            .db
            .query_row(
                "SELECT deleted_at IS NOT NULL FROM papers WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let original = self.saved_paper(id).ok_or("找不到这篇文献")?;
        let target = if trash {
            None
        } else {
            self.selected_collection
                .filter(|cid| original.collection_ids.contains(cid))
                .or_else(|| original.collection_ids.first().copied())
        };
        self.search.clear();
        self.tag_filter = None;
        self.status_filter = None;
        self.show_trash = trash;
        self.show_duplicates = false;
        self.show_recent = false;
        self.selected_collection = target;
        self.sidebar_collapsed = false;
        if let Some(cid) = target {
            self.sidebar_collections_open = true;
            self.collapsed_paper_groups.remove(&(cid, cid));
            let mut parent = self
                .collections
                .iter()
                .find(|c| c.id == cid)
                .and_then(|c| c.parent_id);
            while let Some(pid) = parent {
                self.expanded_collections.insert(pid);
                parent = self
                    .collections
                    .iter()
                    .find(|c| c.id == pid)
                    .and_then(|c| c.parent_id);
            }
        }
        self.reload()?;
        self.scroll_to_paper_id = Some(id);
        Ok(())
    }
    pub(super) fn load_annotations(&mut self, paper_id: i64) -> Result<(), String> {
        let mut stmt = self
            .db
            .prepare(
                "SELECT id, page, quote, note FROM annotations WHERE paper_id=?1 ORDER BY page, id",
            )
            .map_err(|e| e.to_string())?;
        self.annotations = stmt
            .query_map([paper_id], |row| {
                Ok(Annotation {
                    id: row.get(0)?,
                    page: row.get(1)?,
                    quote: row.get(2)?,
                    note: row.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub(super) fn add_annotation(&mut self) -> Result<(), String> {
        let Some(paper) = &self.selected else {
            return Ok(());
        };
        self.db
            .execute(
                "INSERT INTO annotations (paper_id, page, quote, note) VALUES (?1, ?2, ?3, ?4)",
                params![
                    paper.id,
                    self.annotation_page.max(1),
                    self.annotation_quote.trim(),
                    self.annotation_note.trim()
                ],
            )
            .map_err(|e| e.to_string())?;
        self.annotation_quote.clear();
        self.annotation_note.clear();
        self.load_annotations(paper.id)
    }

    pub(super) fn delete_annotation(&mut self, id: i64) -> Result<(), String> {
        self.db
            .execute("DELETE FROM annotations WHERE id=?1", [id])
            .map_err(|e| e.to_string())?;
        if let Some(paper) = &self.selected {
            self.load_annotations(paper.id)?;
        }
        Ok(())
    }

    pub(super) fn papers_for_action(&self) -> Vec<Paper> {
        if !self.selected_ids.is_empty() {
            self.papers
                .iter()
                .filter(|paper| self.selected_ids.contains(&paper.id))
                .cloned()
                .collect()
        } else if let Some(paper) = &self.selected {
            vec![paper.clone()]
        } else {
            Vec::new()
        }
    }
}
