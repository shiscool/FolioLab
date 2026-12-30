//! AI results are suggestions, never SQL commands. The transaction only adds
//! confirmed memberships and records exactly those links for one-step undo.
use crate::{ai::AiGroupSuggestion, models::Paper};
use rusqlite::{params, Connection, OptionalExtension};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

pub(crate) struct Candidate {
    pub paper: Paper,
    pub created_at: String,
}

pub(crate) struct Preview {
    pub groups: Vec<AiGroupSuggestion>,
    pub candidates: HashMap<i64, Candidate>,
    pub selected: HashSet<i64>,
    pub unclassified_only: bool,
}

pub(crate) struct Change {
    pub links: Vec<(i64, i64)>,
    pub folders: usize,
    pub skipped: usize,
}

fn sql(e: rusqlite::Error) -> String {
    e.to_string()
}

pub(crate) fn candidates(
    path: &Path,
    selected: Option<&HashSet<i64>>,
) -> Result<Vec<Candidate>, String> {
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(sql)?;
    let mut query = db
        .prepare(
            "SELECT p.id,p.title,p.journal,p.year,p.abstract_text,p.doi,p.created_at,
            (SELECT group_concat(t.name, ', ') FROM paper_tags pt JOIN tags t ON pt.tag_id=t.id
             WHERE pt.paper_id=p.id),COALESCE(p.file_hash,'')
        FROM papers p WHERE p.deleted_at IS NULL
        AND (?1 OR NOT EXISTS (SELECT 1 FROM paper_collections pc WHERE pc.paper_id=p.id))
        ORDER BY p.id",
        )
        .map_err(sql)?;
    let rows = query
        .query_map([selected.is_some()], |r| {
            let id = r.get::<_, i64>(0)?;
            if selected.is_some_and(|ids| !ids.contains(&id)) {
                return Ok(None);
            }
            Ok(Some(Candidate {
                paper: Paper {
                    id,
                    title: r.get(1)?,
                    journal: r.get(2)?,
                    year: r.get(3)?,
                    abstract_text: r.get(4)?,
                    doi: r.get(5)?,
                    tags: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
                    file_hash: r.get(8)?,
                    ..Default::default()
                },
                created_at: r.get(6)?,
            }))
        })
        .map_err(sql)?;
    rows.filter_map(Result::transpose)
        .collect::<Result<_, _>>()
        .map_err(sql)
}

pub(crate) fn can_undo(db: &Connection) -> bool {
    db.query_row("SELECT EXISTS(SELECT 1 FROM ai_added_links) OR EXISTS(SELECT 1 FROM ai_created_collections)",[],|r|r.get(0)).unwrap_or(false)
}

pub(crate) fn pending_links(db: &Connection) -> HashSet<(i64, i64)> {
    let mut set = HashSet::new();
    if let Ok(mut q) = db.prepare("SELECT paper_id, collection_id FROM ai_added_links") {
        if let Ok(rows) = q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
            for pair in rows.flatten() {
                set.insert(pair);
            }
        }
    }
    set
}

pub(crate) fn accept_link(
    db: &mut Connection,
    paper_id: i64,
    collection_id: i64,
) -> Result<(), String> {
    let tx = db.transaction().map_err(sql)?;
    tx.execute(
        "DELETE FROM ai_added_links WHERE paper_id=?1 AND collection_id=?2",
        params![paper_id, collection_id],
    )
    .map_err(sql)?;
    let remain: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM ai_added_links WHERE collection_id=?1",
            [collection_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if remain == 0 {
        tx.execute(
            "DELETE FROM ai_created_collections WHERE collection_id=?1",
            [collection_id],
        )
        .map_err(sql)?;
    }
    tx.commit().map_err(sql)
}

pub(crate) fn accept_all_in_collection(
    db: &mut Connection,
    collection_id: i64,
) -> Result<usize, String> {
    let tx = db.transaction().map_err(sql)?;
    let count = tx
        .execute(
            "DELETE FROM ai_added_links WHERE collection_id=?1",
            [collection_id],
        )
        .map_err(sql)?;
    tx.execute(
        "DELETE FROM ai_created_collections WHERE collection_id=?1",
        [collection_id],
    )
    .map_err(sql)?;
    tx.commit().map_err(sql)?;
    Ok(count)
}

/// Reject a single AI-organized membership, returning the paper to its previous state.
/// Deletes the collection (and its AI-created parent if now empty) if it was newly created by AI.
pub(crate) fn reject_link(
    db: &mut Connection,
    paper_id: i64,
    collection_id: i64,
) -> Result<bool, String> {
    let tx = db.transaction().map_err(sql)?;
    let parent_id: Option<i64> = tx
        .query_row(
            "SELECT parent_id FROM collections WHERE id=?1",
            [collection_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?
        .flatten();
    tx.execute(
        "DELETE FROM paper_collections WHERE paper_id=?1 AND collection_id=?2",
        params![paper_id, collection_id],
    )
    .map_err(sql)?;
    tx.execute(
        "DELETE FROM ai_added_links WHERE paper_id=?1 AND collection_id=?2",
        params![paper_id, collection_id],
    )
    .map_err(sql)?;
    let removed_col = tx
        .execute(
            "DELETE FROM collections WHERE id=?1
             AND EXISTS(SELECT 1 FROM ai_created_collections a WHERE a.collection_id=collections.id AND a.name=collections.name)
             AND NOT EXISTS(SELECT 1 FROM paper_collections p WHERE p.collection_id=collections.id)
             AND NOT EXISTS(SELECT 1 FROM collections c WHERE c.parent_id=collections.id)",
            [collection_id],
        )
        .map_err(sql)?
        > 0;
    if removed_col {
        tx.execute(
            "DELETE FROM ai_created_collections WHERE collection_id=?1",
            [collection_id],
        )
        .map_err(sql)?;
        if let Some(pid) = parent_id {
            let removed_parent = tx
                .execute(
                    "DELETE FROM collections WHERE id=?1
                     AND EXISTS(SELECT 1 FROM ai_created_collections a WHERE a.collection_id=collections.id AND a.name=collections.name)
                     AND NOT EXISTS(SELECT 1 FROM paper_collections p WHERE p.collection_id=collections.id)
                     AND NOT EXISTS(SELECT 1 FROM collections c WHERE c.parent_id=collections.id)",
                    [pid],
                )
                .map_err(sql)?
                > 0;
            if removed_parent {
                tx.execute(
                    "DELETE FROM ai_created_collections WHERE collection_id=?1",
                    [pid],
                )
                .map_err(sql)?;
            }
        }
    }
    tx.commit().map_err(sql)?;
    Ok(removed_col)
}

/// Ensure a single-segment or hierarchical `"大合集 / 小合集"` path exists in `collections`.
pub(crate) fn collection_name(
    tx: &Connection,
    parent: Option<i64>,
    leaf: &str,
) -> Result<String, String> {
    if let Some(pid) = parent {
        let name: String = tx
            .query_row("SELECT name FROM collections WHERE id=?1", [pid], |r| {
                r.get(0)
            })
            .map_err(sql)?;
        return Ok(format!("{name} / {leaf}"));
    }
    // Free a legacy bare child name before inserting a root with the same leaf.
    let legacy: Option<(i64,String)> = tx.query_row(
        "SELECT c.id,p.name FROM collections c JOIN collections p ON c.parent_id=p.id WHERE c.name=?1",
        [leaf], |r| Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql)?;
    if let Some((id, parent)) = legacy {
        let qualified = format!("{parent} / {leaf}");
        tx.execute(
            "UPDATE collections SET name=?1 WHERE id=?2",
            params![qualified, id],
        )
        .map_err(sql)?;
        tx.execute(
            "UPDATE ai_created_collections SET name=?1 WHERE collection_id=?2",
            params![qualified, id],
        )
        .map_err(sql)?;
    }
    Ok(leaf.to_owned())
}

pub(crate) fn ensure_segment(
    tx: &rusqlite::Transaction<'_>,
    parent: Option<i64>,
    leaf: &str,
    ai_count: Option<&mut usize>,
) -> Result<i64, String> {
    let name = collection_name(tx, parent, leaf)?;
    if let Some(id) = tx.query_row(
        "SELECT id FROM collections WHERE parent_id IS ?1 AND (name=?2 OR name=?3) ORDER BY name=?2 DESC LIMIT 1",
        params![parent,name,leaf],|r| r.get(0)).optional().map_err(sql)? {
        return Ok(id);
    }
    tx.execute(
        "INSERT INTO collections(name,parent_id) VALUES(?1,?2)",
        params![name, parent],
    )
    .map_err(sql)?;
    let id = tx.last_insert_rowid();
    if let Some(count) = ai_count {
        tx.execute(
            "INSERT INTO ai_created_collections(collection_id,name) VALUES(?1,?2)",
            params![id, name],
        )
        .map_err(sql)?;
        *count += 1;
    }
    Ok(id)
}

fn ensure_collection_path(
    tx: &rusqlite::Transaction<'_>,
    raw_path: &str,
    folders_created: &mut usize,
) -> Result<i64, String> {
    let mut parent = None;
    for seg in raw_path
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(3)
    {
        parent = Some(ensure_segment(tx, parent, seg, Some(folders_created))?);
    }
    parent.ok_or_else(|| "合集名不能为空。".into())
}

pub(crate) fn apply(db: &mut Connection, preview: &Preview) -> Result<Change, String> {
    let tx = db.transaction().map_err(sql)?;
    tx.execute_batch("DELETE FROM ai_added_links; DELETE FROM ai_created_collections;")
        .map_err(sql)?;
    let mut change = Change {
        links: vec![],
        folders: 0,
        skipped: 0,
    };
    let mut seen = HashSet::new();
    for g in preview.groups.iter().filter(|g| g.enabled) {
        let name = g.folder.trim();
        if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
            return Err("集合名不能为空或超过 100 字。".into());
        }
        let mut target = None;
        for &id in &g.paper_ids {
            if !preview.selected.contains(&id) || !seen.insert(id) {
                continue;
            }
            let Some(candidate) = preview.candidates.get(&id) else {
                return Err("整理结果包含未提交的论文。".into());
            };
            let paper = &candidate.paper;
            let current:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM papers p WHERE p.id=?1 AND p.title=?2
                    AND p.doi=?3 AND COALESCE(file_hash,'')=?4 AND p.created_at=?5 AND p.deleted_at IS NULL
                    AND (NOT ?6 OR NOT EXISTS(SELECT 1 FROM paper_collections pc WHERE pc.paper_id=p.id)))",
                params![id,paper.title,paper.doi,paper.file_hash,candidate.created_at,preview.unclassified_only],|r|r.get(0)).map_err(sql)?;
            if !current {
                change.skipped += 1;
                continue;
            }
            let cid = match target {
                Some(cid) => cid,
                None => {
                    let cid = ensure_collection_path(&tx, name, &mut change.folders)?;
                    target = Some(cid);
                    cid
                }
            };
            if tx
                .execute(
                    "INSERT OR IGNORE INTO paper_collections(paper_id,collection_id) VALUES(?1,?2)",
                    params![id, cid],
                )
                .map_err(sql)?
                == 1
            {
                tx.execute(
                    "INSERT INTO ai_added_links(paper_id,collection_id) VALUES(?1,?2)",
                    params![id, cid],
                )
                .map_err(sql)?;
                change.links.push((id, cid));
            } else {
                change.skipped += 1;
            }
        }
    }
    if change.links.is_empty() {
        return Err("未产生新关联。请检查勾选项，论文可能已归类、修改或删除。".into());
    }
    tx.commit().map_err(sql)?;
    Ok(change)
}

#[cfg(test)]
pub(crate) fn undo(db: &mut Connection) -> Result<Change, String> {
    let tx = db.transaction().map_err(sql)?;
    let links: Vec<(i64, i64)> = {
        let mut q = tx
            .prepare("SELECT paper_id,collection_id FROM ai_added_links")
            .map_err(sql)?;
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)?
    };
    for &(id, cid) in &links {
        tx.execute(
            "DELETE FROM paper_collections WHERE paper_id=?1 AND collection_id=?2",
            [id, cid],
        )
        .map_err(sql)?;
    }
    let folders = tx
        .execute(
            "DELETE FROM collections WHERE EXISTS(SELECT 1 FROM ai_created_collections a
         WHERE a.collection_id=collections.id AND a.name=collections.name)
         AND NOT EXISTS(SELECT 1 FROM paper_collections p WHERE p.collection_id=collections.id)",
            [],
        )
        .map_err(sql)?;
    tx.execute_batch("DELETE FROM ai_added_links; DELETE FROM ai_created_collections;")
        .map_err(sql)?;
    tx.commit().map_err(sql)?;
    Ok(Change {
        links,
        folders,
        skipped: 0,
    })
}

pub(crate) fn stamp(db: &Connection, id: i64) -> Result<String, String> {
    db.query_row(
        "SELECT created_at FROM papers WHERE id=?1 AND deleted_at IS NULL",
        [id],
        |r| r.get(0),
    )
    .optional()
    .map_err(sql)?
    .ok_or_else(|| "这篇论文已被移除。".into())
}

pub(crate) fn append_notes(notes: &str, summary: &str, with_sources: bool) -> String {
    // Distinguish explicitly saved plain text from legacy notes that the
    // upstream library migrates to standalone Markdown files on next launch.
    let heading = if with_sources {
        "【AI 论文总结】"
    } else {
        "【AI 中文速读】"
    };
    format!(
        "{}{}{heading}\n{}",
        notes,
        if notes.trim().is_empty() { "" } else { "\n\n" },
        summary.trim()
    )
}

#[cfg(test)]
pub(crate) fn save_summary(
    db: &mut Connection,
    id: i64,
    created: &str,
    summary: &str,
) -> Result<String, String> {
    save_summary_with_sources(db, id, created, summary, None)
}

pub(crate) fn save_summary_with_sources(
    db: &mut Connection,
    id: i64,
    created: &str,
    summary: &str,
    trace: Option<&crate::evidence::Trace>,
) -> Result<String, String> {
    let tx = db.transaction().map_err(sql)?;
    let notes: String = tx
        .query_row(
            "SELECT notes FROM papers WHERE id=?1 AND created_at=?2 AND deleted_at IS NULL",
            params![id, created],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?
        .ok_or("论文已移除，没有写入笔记。")?;
    let linked = trace.is_some_and(|t| t.validate(summary));
    let updated = append_notes(&notes, summary, linked);
    tx.execute(
        "UPDATE papers SET notes=?1 WHERE id=?2",
        params![updated, id],
    )
    .map_err(sql)?;
    super::drafts::append_summary(&tx, id, summary, linked)?;
    store_summary_sources(&tx, id, summary, trace)?;
    tx.commit().map_err(sql)?;
    Ok(updated)
}

pub(crate) fn store_summary_sources(
    db: &Connection,
    id: i64,
    summary: &str,
    trace: Option<&crate::evidence::Trace>,
) -> Result<(), String> {
    if let Some(trace) = trace.filter(|t| t.validate(summary)) {
        let hash: String = db
            .query_row(
                "SELECT COALESCE(file_hash,'') FROM papers WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .map_err(sql)?;
        if crate::models::valid_hash(&hash) && !hash.eq_ignore_ascii_case(&trace.file_hash) {
            return Err("附件已发生变化，未写入旧论文的总结。".into());
        }
        let json = serde_json::to_string(trace).map_err(|e| e.to_string())?;
        db.execute(
            "INSERT INTO ai_note_sources(paper_id,answer_hash,answer_bytes,sources_json)
            VALUES(?1,?2,?3,?4) ON CONFLICT(paper_id,answer_hash) DO UPDATE
            SET answer_bytes=excluded.answer_bytes,sources_json=excluded.sources_json",
            params![
                id,
                crate::evidence::fingerprint(summary),
                summary.len(),
                json
            ],
        )
        .map_err(sql)?;
    }
    Ok(())
}

#[test]
fn root_and_child_paths_are_distinct_in_both_orders() {
    for root_first in [false, true] {
        let mut db = Connection::open_in_memory().unwrap();
        crate::database::initialize(&db).unwrap();
        let tx = db.transaction().unwrap();
        let mut n = 0;
        if root_first {
            ensure_collection_path(&tx, "神经网络", &mut n).unwrap();
        }
        let child = ensure_collection_path(&tx, "SPAD/神经网络", &mut n).unwrap();
        let root = ensure_collection_path(&tx, "神经网络", &mut n).unwrap();
        assert_ne!(root, child);
        assert_eq!(n, 3);
        assert_eq!(
            tx.query_row(
                "SELECT name FROM collections WHERE id=?1 AND parent_id IS NULL",
                [root],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "神经网络"
        );
        assert_eq!(
            tx.query_row(
                "SELECT name FROM collections WHERE id=?1 AND parent_id IS NOT NULL",
                [child],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "SPAD / 神经网络"
        );
        assert_eq!(
            ensure_collection_path(&tx, "神经网络", &mut n).unwrap(),
            root
        );
    }
}

#[test]
fn legacy_child_and_undo_record_are_requalified() {
    let mut db = Connection::open_in_memory().unwrap();
    crate::database::initialize(&db).unwrap();
    let tx = db.transaction().unwrap();
    tx.execute_batch(
        "INSERT INTO collections(id,name,parent_id) VALUES(1,'SPAD',NULL),(2,'神经网络',1);
        INSERT INTO ai_created_collections(collection_id,name) VALUES(2,'神经网络');",
    )
    .unwrap();
    let mut n = 0;
    let root = ensure_collection_path(&tx, "神经网络", &mut n).unwrap();
    assert_ne!(root, 2);
    assert_eq!(
        ensure_collection_path(&tx, "SPAD/神经网络", &mut n).unwrap(),
        2
    );
    assert_eq!(
        tx.query_row(
            "SELECT name FROM ai_created_collections WHERE collection_id=2",
            [],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "SPAD / 神经网络"
    );
}
