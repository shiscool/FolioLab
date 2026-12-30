//! Private editor drafts. Only user-changed fields are persisted. File paths,
//! identity, access timestamps and unchanged collection links stay authoritative in SQLite.
use crate::models::{Collection, Paper};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

// Declare the set of editable fields once for dirty detection, serialization and restore.
macro_rules! editor_fields {
    ($($field:ident: $kind:ty),+ $(,)?) => {
        #[derive(Debug, Default, Serialize, Deserialize)]
        #[serde(default)]
        pub(crate) struct Changes {
            $(#[serde(skip_serializing_if = "Option::is_none")]
              $field: Option<$kind>,)+
            added: Vec<i64>,
            removed: Vec<i64>,
        }

        impl Changes {
            pub fn dirty(base: &Paper, form: &Paper) -> bool {
                $(base.$field != form.$field ||)+
                base.collection_ids.len() != form.collection_ids.len()
                    || !base.collection_ids.iter().all(|id| form.collection_ids.contains(id))
            }

            pub fn between(base: &Paper, form: &Paper) -> Self {
                let difference = |a: &[i64], b: &[i64]| {
                    a.iter().copied().filter(|id| !b.contains(id)).collect()
                };
                Self {
                    $($field: (base.$field != form.$field).then(|| form.$field.clone()),)+
                    added: difference(&form.collection_ids, &base.collection_ids),
                    removed: difference(&base.collection_ids, &form.collection_ids),
                }
            }

            pub fn apply(self, form: &mut Paper, collections: &[Collection]) {
                $(if let Some(value) = self.$field { form.$field = value; })+
                form.collection_ids.retain(|id| !self.removed.contains(id));
                for id in self.added {
                    if collections.iter().any(|c| c.id == id) && !form.collection_ids.contains(&id) {
                        form.collection_ids.push(id);
                    }
                }
                form.collection_ids.sort_unstable();
            }
        }
    };
}

editor_fields!(
    title: String, authors: String, year: String, journal: String, doi: String,
    abstract_text: String, tags: String, reading_status: String, rating: i64,
    notes: String, volume: String, issue: String, pages: String, current_page: i64,
);

pub(crate) fn load(db: &Connection, id: i64) -> Result<Option<Changes>, String> {
    let data = db
        .query_row(
            "SELECT changes FROM paper_drafts WHERE paper_id=?1",
            [id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    data.map(|data| serde_json::from_str(&data).map_err(|e| e.to_string()))
        .transpose()
}

pub(crate) fn store(db: &Connection, id: i64, changes: &Changes) -> Result<(), String> {
    let data = serde_json::to_string(changes).map_err(|e| e.to_string())?;
    db.execute(
        "INSERT INTO paper_drafts(paper_id, changes) VALUES(?1,?2)
                ON CONFLICT(paper_id) DO UPDATE SET changes=excluded.changes",
        params![id, data],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) fn clear(db: &Connection, id: i64) -> Result<(), String> {
    db.execute("DELETE FROM paper_drafts WHERE paper_id=?1", [id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// An AI summary may finish while a different paper is being edited.
pub(super) fn append_summary(
    db: &Connection,
    id: i64,
    text: &str,
    linked: bool,
) -> Result<(), String> {
    if let Some(mut draft) = load(db, id)? {
        if let Some(notes) = &mut draft.notes {
            *notes = super::organize::append_notes(notes, text, linked);
            store(db, id, &draft)?;
        }
    }
    Ok(())
}
