//! The saved paper and the editable form have separate lifetimes. Switching
//! papers checkpoints a private delta instead of implicitly publishing edits.
use super::*;
use crate::database::drafts::{self, Changes};

#[derive(Default)]
pub(super) struct Editor {
    pub base: Option<Paper>,
    checkpoint: Option<Paper>,
    stored: bool,
    due: Option<Instant>,
}

impl PaperApp {
    pub(super) fn editor_base(&self, id: i64) -> Option<&Paper> {
        self.editor
            .base
            .as_ref()
            .filter(|row| row.id == id)
            .or_else(|| self.papers.iter().find(|row| row.id == id))
    }

    pub(super) fn selected_is_dirty(&self) -> bool {
        self.selected.as_ref().is_some_and(|form| {
            self.editor_base(form.id)
                .is_none_or(|row| Changes::dirty(row, form))
        })
    }

    pub(super) fn checkpoint_form(&mut self) -> Result<(), String> {
        let Some(form) = &self.selected else {
            return Ok(());
        };
        if self.editor.checkpoint.as_ref() == Some(form) {
            return Ok(());
        }
        let Some(base) = self.editor_base(form.id) else {
            return Err(tr(self.language, "missing_draft_base").into());
        };
        let changed = Changes::dirty(base, form);
        if changed {
            drafts::store(&self.db, form.id, &Changes::between(base, form))?;
        } else if self.editor.stored {
            drafts::clear(&self.db, form.id)?;
        }
        self.editor.stored = changed;
        self.editor.checkpoint = Some(form.clone());
        self.editor.due = None;
        Ok(())
    }

    // Checkpoint only changed forms, at most once per interval during typing.
    pub(super) fn checkpoint_frame(&mut self, ctx: &egui::Context) {
        if matches!(self.maintenance, Some(maintenance::Task::Installing(_)))
            || self.selected.is_none()
            || self.selected == self.editor.checkpoint
        {
            return;
        }
        let closing = ctx.input(|i| i.viewport().close_requested());
        let due = *self
            .editor
            .due
            .get_or_insert_with(|| Instant::now() + Duration::from_millis(700));
        let remaining = due.saturating_duration_since(Instant::now());
        if !closing && !remaining.is_zero() {
            ctx.request_repaint_after(remaining);
            return;
        }
        if let Err(e) = self.checkpoint_form() {
            if closing {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            self.set_notice(NoticeKind::Error, e);
            self.editor.due = Some(Instant::now() + Duration::from_secs(2));
            ctx.request_repaint_after(Duration::from_secs(2));
        }
    }

    pub(super) fn select_for_edit(&mut self, next: Option<Paper>) -> Result<(), String> {
        if self.selected.as_ref().map(|p| p.id) == next.as_ref().map(|p| p.id) {
            return Ok(());
        }
        self.checkpoint_form()?;
        // Do all fallible reads before replacing the current editor.
        let mut form = next.clone();
        let mut stored = false;
        if let Some(p) = &mut form {
            if let Some(draft) = drafts::load(&self.db, p.id)? {
                draft.apply(p, &self.collections);
                stored = true;
            }
            self.load_annotations(p.id)?;
            self.annotation_page = p.current_page.max(1);
        } else {
            self.annotations.clear();
        }
        self.online_rx = None;
        self.searching_online = false;
        self.lookup_start = None;
        self.editor = Editor {
            base: next,
            checkpoint: form.clone(),
            stored,
            due: None,
        };
        self.selected = form;
        Ok(())
    }

    /// Refresh unchanged fields after bulk changes or asynchronous imports.
    /// Preserve only fields that the user actually edited.
    pub(super) fn rebase_editor(&mut self) {
        let Some(form) = &mut self.selected else {
            return;
        };
        let Some(fresh) = self.papers.iter().find(|p| p.id == form.id) else {
            return;
        };
        if let Some(base) = self.editor.base.as_ref().filter(|p| p.id == form.id) {
            if base == fresh {
                return;
            }
            let pending = Changes::between(base, form);
            *form = fresh.clone();
            pending.apply(form, &self.collections);
        }
        self.editor.base = Some(fresh.clone());
        self.editor.checkpoint = None;
    }

    pub(super) fn mark_form_saved(&mut self) {
        self.editor = Editor {
            base: self.selected.clone(),
            checkpoint: self.selected.clone(),
            ..Default::default()
        };
    }
}
