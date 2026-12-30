//! Non-destructive OpenAlex/Crossref completion. Save only eligible blank fields,
//! never the rest of the live form (which may contain unpublished local edits).
use super::*;

fn unfilled(value: &str, title: bool) -> bool {
    let value = value.trim();
    value.is_empty() || (title && value.eq_ignore_ascii_case("Untitled paper"))
}

// Both the group operation and the single-document lookup honor draft edits,
// including a deliberate clear or a change made while the worker was busy.
fn fill_empty_fields(
    db: &mut Connection,
    start: &Paper,
    saved: &mut Paper,
    form: &mut Paper,
    mut meta: pdf_tools::ScannedMetadata,
) -> Result<usize, String> {
    if start.id != saved.id
        || start.id != form.id
        || start.title != form.title
        || start.doi != form.doi
        || start.file_hash != form.file_hash
    {
        return Ok(0);
    }
    meta.title = meta
        .title
        .map(|title| pdf_tools::clean_metadata_title(&title));
    let tx = db.transaction().map_err(|e| e.to_string())?;
    let mut count = 0;
    macro_rules! fill {
        ($($field:ident),+ $(,)?) => {
            $(if let Some(value) = meta.$field.as_deref().map(str::trim) {
                let title = stringify!($field) == "title";
                if unfilled(&saved.$field, title)
                    && !unfilled(value, title)
                    && start.$field == form.$field
                    && saved.$field == form.$field
                {
                    let changed = tx.execute(
                        concat!("UPDATE papers SET ", stringify!($field), "=?1 WHERE id=?2 AND ",
                            stringify!($field), "=?3 AND deleted_at IS NULL"),
                        params![value, saved.id, &saved.$field],
                    ).map_err(|e| e.to_string())?;
                    if changed == 1 {
                        saved.$field = value.to_owned();
                        form.$field = value.to_owned();
                        count += 1;
                    }
                }
            })+
        };
    }
    fill!(
        title,
        authors,
        year,
        journal,
        volume,
        issue,
        pages,
        doi,
        abstract_text
    );
    tx.commit().map_err(|e| e.to_string())?;
    Ok(count)
}

impl PaperApp {
    pub(super) fn apply_online_metadata(&mut self, id: i64, meta: pdf_tools::ScannedMetadata) {
        let before = self.lookup_start.take();
        let Some(mut form) = self.selected.as_ref().filter(|p| p.id == id).cloned() else {
            return;
        };
        let lookup = before.unwrap_or_else(|| form.clone());
        if lookup.id != id || lookup.title != form.title || lookup.doi != form.doi {
            self.set_notice(NoticeKind::Info, tr(self.language, "lookup_changed"));
            return;
        }
        let Some(mut saved) = self.editor_base(id).cloned() else {
            return;
        };
        let result = fill_empty_fields(&mut self.db, &lookup, &mut saved, &mut form, meta);
        match result {
            Ok(0) => self.set_notice(NoticeKind::Info, tr(self.language, "lookup_no_blanks")),
            Ok(n) => {
                self.editor.base = Some(saved);
                self.selected = Some(form);
                if let Err(err) = self.reload() {
                    self.set_notice(NoticeKind::Error, err);
                } else {
                    self.set_notice(
                        NoticeKind::Success,
                        if self.language == Language::Chinese {
                            format!("已补全并保存 {n} 个空字段，保留已有内容。")
                        } else {
                            format!("Filled and saved {n} empty fields. Existing values were kept.")
                        },
                    );
                }
            }
            Err(error) => self.set_notice(NoticeKind::Error, error),
        }
    }

    pub(super) fn apply_batch_paper_metadata(
        &mut self,
        original: &Paper,
        meta: pdf_tools::ScannedMetadata,
    ) -> Result<bool, String> {
        let id = original.id;
        let mut saved = self.reader_paper(id)?;
        if original.title != saved.title
            || original.doi != saved.doi
            || original.file_hash != saved.file_hash
            || original.pdf_path != saved.pdf_path
        {
            return Ok(false);
        }
        let before = saved.clone();
        let mut form = if let Some(live) = self.selected.as_ref().filter(|p| p.id == id) {
            live.clone()
        } else {
            let mut draft = saved.clone();
            if let Some(changes) = database::drafts::load(&self.db, id)? {
                changes.apply(&mut draft, &self.collections);
            }
            draft
        };
        if fill_empty_fields(&mut self.db, original, &mut saved, &mut form, meta)? == 0 {
            return Ok(false);
        }
        for row in self
            .papers
            .iter_mut()
            .chain(self.hidden_original.iter_mut())
            .chain(self.editor.base.iter_mut())
            .chain(self.selected.iter_mut())
            .filter(|row| row.id == id)
        {
            database::drafts::Changes::between(&before, &saved).apply(row, &self.collections);
        }
        Ok(true)
    }
}
