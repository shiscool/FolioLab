//! The Hub and each replica use the same transaction to project a committed
//! event into queries for the sidebar, the reader and its chat history.
use super::{put_annotation, soft_delete_annotation};
use crate::collab::protocol::{SyncEvent, SyncPayload, WsMessage};
use crate::models::{valid_hash, GroupFolder, GroupInfo, GroupPaper};
use rusqlite::{params, Connection, OptionalExtension, Row};
use uuid::Uuid;

pub(crate) fn messages(
    db: &Connection,
    group: &str,
    room: &str,
) -> Result<Vec<crate::models::ChatMessage>> {
    let mut q=db.prepare("SELECT id,seq,author_id,author_name,author_color,content,ref_page,ref_annotation_id,created_at
        FROM chat_messages WHERE group_id=?1 AND room_id=?2 ORDER BY seq").map_err(err)?;
    let rows = q
        .query_map([group, room], |r| {
            Ok(crate::models::ChatMessage {
                id: r.get(0)?,
                group_id: group.into(),
                room_id: room.into(),
                seq: r.get(1)?,
                author_id: r.get(2)?,
                author_name: r.get(3)?,
                author_color: r.get(4)?,
                content: r.get(5)?,
                ref_page: r.get(6)?,
                ref_annotation_id: r.get(7)?,
                created_at: r.get(8)?,
            })
        })
        .map_err(err)?;
    rows.collect::<std::result::Result<_, _>>().map_err(err)
}

type Result<T> = std::result::Result<T, String>;
fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

pub(crate) fn save_group(db: &Connection, g: &GroupInfo) -> Result<()> {
    if Uuid::parse_str(&g.id).is_err() {
        return Err("无效群组 ID".into());
    }
    db.execute(
        "INSERT INTO groups(id,name,role,host_addr,pin,access_token,last_seq,created_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
         ON CONFLICT(id) DO UPDATE SET name=excluded.name,host_addr=excluded.host_addr,
         access_token=excluded.access_token,pin=excluded.pin WHERE groups.role=excluded.role",
        params![
            g.id,
            g.name,
            g.role,
            g.host_addr,
            g.pin,
            g.access_token,
            g.last_seq,
            g.created_at
        ],
    )
    .map_err(err)
    .and_then(|c| {
        if c == 1 {
            Ok(())
        } else {
            Err("该群组已在本机托管。".into())
        }
    })
}

pub(crate) fn remove_group(db: &Connection, group: &str) -> Result<()> {
    for sql in [
        "DELETE FROM group_outbox WHERE group_id=?1",
        "DELETE FROM chat_messages WHERE group_id=?1",
        "DELETE FROM group_papers WHERE group_id=?1",
        "DELETE FROM group_folders WHERE group_id=?1",
        "DELETE FROM pdf_annotations WHERE group_id=?1",
        "DELETE FROM groups WHERE id=?1",
    ] {
        db.execute(sql, [group]).map_err(err)?;
    }
    Ok(())
}

pub(crate) fn folders(db: &Connection, group: &str) -> Result<Vec<GroupFolder>> {
    let mut q = db
        .prepare(
            "SELECT id,parent_id,name,sort_order,updated_at FROM group_folders
        WHERE group_id=?1 AND deleted_at IS NULL ORDER BY sort_order,name COLLATE NOCASE,id",
        )
        .map_err(err)?;
    let rows = q
        .query_map([group], |r| {
            Ok(GroupFolder {
                id: r.get(0)?,
                group_id: group.into(),
                parent_id: r.get(1)?,
                name: r.get(2)?,
                sort_order: r.get(3)?,
                updated_at: r.get(4)?,
                deleted_at: None,
            })
        })
        .map_err(err)?;
    rows.collect::<std::result::Result<_, _>>().map_err(err)
}

fn paper_row(r: &Row<'_>) -> rusqlite::Result<GroupPaper> {
    Ok(GroupPaper {
        id: r.get(0)?,
        group_id: r.get(1)?,
        folder_id: r.get(2)?,
        sha256: r.get(3)?,
        title: r.get(4)?,
        authors: r.get(5)?,
        year: r.get(6)?,
        journal: r.get(7)?,
        doi: r.get(8)?,
        abstract_text: r.get(9)?,
        uploaded_by_id: r.get(10)?,
        uploaded_by_name: r.get(11)?,
        local_cached_path: r.get(12)?,
        updated_at: r.get(13)?,
        deleted_at: r.get(14)?,
    })
}
const PAPER_QUERY:&str="SELECT id,group_id,folder_id,sha256,title,authors,year,journal,doi,abstract_text,
    uploaded_by_id,uploaded_by_name,local_cached_path,updated_at,deleted_at FROM group_papers WHERE group_id=?1";

pub(crate) fn papers(db: &Connection, group: &str) -> Result<Vec<GroupPaper>> {
    let mut q = db
        .prepare(&format!("{PAPER_QUERY} ORDER BY updated_at DESC,id"))
        .map_err(err)?;
    let rows = q.query_map([group], paper_row).map_err(err)?;
    rows.collect::<std::result::Result<_, _>>().map_err(err)
}

pub(crate) fn paper(db: &Connection, group: &str, id: &str) -> Result<Option<GroupPaper>> {
    db.query_row(
        &format!("{PAPER_QUERY} AND id=?2"),
        params![group, id],
        paper_row,
    )
    .optional()
    .map_err(err)
}

pub(crate) fn folder_exists(db: &Connection, group: &str, id: Option<&str>) -> Result<bool> {
    let Some(id) = id else { return Ok(true) };
    db.query_row("SELECT EXISTS(SELECT 1 FROM group_folders WHERE group_id=?1 AND id=?2 AND deleted_at IS NULL)",
        [group,id],|r|r.get(0)).map_err(err)
}

pub(crate) fn set_cache(db: &Connection, group: &str, hash: &str, path: &str) -> Result<()> {
    db.execute(
        "UPDATE group_papers SET local_cached_path=?3 WHERE group_id=?1 AND sha256=?2",
        [group, hash, path],
    )
    .map_err(err)?;
    Ok(())
}

pub(crate) fn enqueue(db: &Connection, group: &str, payload: SyncPayload) -> Result<WsMessage> {
    let request_id = Uuid::new_v4().to_string();
    let json = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    if db
        .execute(
            "INSERT INTO group_outbox(request_id,group_id,payload) VALUES(?1,?2,?3)",
            params![request_id, group, json],
        )
        .map_err(err)?
        != 1
    {
        return Err("未能加入本地队列".into());
    }
    Ok(WsMessage::Submit {
        request_id,
        payload,
    })
}

pub(crate) fn pending(db: &Connection, group: &str) -> Result<Vec<WsMessage>> {
    let mut q = db
        .prepare("SELECT request_id,payload FROM group_outbox WHERE group_id=?1 ORDER BY rowid")
        .map_err(err)?;
    let rows = q
        .query_map([group], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(err)?;
    rows.map(|r| {
        let (request_id, json) = r.map_err(err)?;
        Ok(WsMessage::Submit {
            request_id,
            payload: serde_json::from_str(&json).map_err(|e| e.to_string())?,
        })
    })
    .collect()
}

pub(crate) fn acknowledge(db: &Connection, group: &str, request: &str) -> Result<()> {
    db.execute(
        "DELETE FROM group_outbox WHERE group_id=?1 AND request_id=?2",
        [group, request],
    )
    .map_err(err)?;
    Ok(())
}

pub(crate) fn apply_batch(db: &Connection, group: &str, events: &[SyncEvent]) -> Result<Vec<bool>> {
    let tx = db.unchecked_transaction().map_err(err)?;
    let changes = events
        .iter()
        .map(|event| project(&tx, group, event))
        .collect::<Result<Vec<_>>>()?;
    tx.commit().map_err(err)?;
    Ok(changes)
}

pub(crate) fn apply(db: &Connection, group: &str, event: &SyncEvent) -> Result<bool> {
    let tx = db.unchecked_transaction().map_err(err)?;
    let changed = project(&tx, group, event)?;
    tx.commit().map_err(err)?;
    Ok(changed)
}

/// The caller owns the transaction; host event log and replica advance atomically.
pub(crate) fn project(db: &Connection, group: &str, event: &SyncEvent) -> Result<bool> {
    let last: i64 = db
        .query_row("SELECT last_seq FROM groups WHERE id=?1", [group], |r| {
            r.get(0)
        })
        .map_err(err)?;
    if event.seq <= last {
        acknowledge(db, group, &event.request_id)?;
        return Ok(false);
    }
    if event.seq != last + 1 {
        return Err(format!(
            "事件序号不连续，等待重连补拉（{last} → {}）。",
            event.seq
        ));
    }
    let changed=match &event.payload {
        SyncPayload::FolderUpsert{folder:f} if f.group_id==group && !f.id.is_empty() => {
            // Delete only the folder. Keep its children and PDFs in its parent on every replica.
            if f.deleted_at.is_some() {
                db.execute("UPDATE group_folders SET parent_id=?1 WHERE group_id=?2 AND parent_id=?3",params![f.parent_id,group,f.id]).map_err(err)?;
                db.execute("UPDATE group_papers SET folder_id=?1 WHERE group_id=?2 AND folder_id=?3",params![f.parent_id,group,f.id]).map_err(err)?;
            }
            db.execute("INSERT INTO group_folders(id,group_id,parent_id,name,sort_order,updated_at,deleted_at)
                VALUES (?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(id) DO UPDATE SET
                parent_id=excluded.parent_id,name=excluded.name,sort_order=excluded.sort_order,
                updated_at=excluded.updated_at,deleted_at=excluded.deleted_at
                WHERE group_folders.group_id=excluded.group_id",
                params![f.id,group,f.parent_id,f.name,f.sort_order,f.updated_at,f.deleted_at]).map_err(err)?==1
        }
        SyncPayload::PaperUpsert{paper:p} if p.group_id==group && valid_hash(&p.sha256) => {
            // Import metadata only: cache paths are local to each replica.
            db.execute("INSERT INTO group_papers(id,group_id,folder_id,sha256,title,authors,year,journal,doi,
                abstract_text,uploaded_by_id,uploaded_by_name,updated_at,deleted_at)
                VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
                ON CONFLICT(id) DO UPDATE SET folder_id=excluded.folder_id,title=excluded.title,authors=excluded.authors,
                year=excluded.year,journal=excluded.journal,doi=excluded.doi,abstract_text=excluded.abstract_text,
                updated_at=excluded.updated_at,deleted_at=excluded.deleted_at
                WHERE group_papers.group_id=excluded.group_id AND group_papers.sha256=excluded.sha256",
                params![p.id,group,p.folder_id,p.sha256,p.title,p.authors,p.year,p.journal,p.doi,
                    p.abstract_text,p.uploaded_by_id,p.uploaded_by_name,p.updated_at,p.deleted_at]).map_err(err)?==1
        }
        SyncPayload::PaperPurge{paper_id}=>{
            let Some(old)=paper(db,group,paper_id)? else {return Err("群组文献不存在".into())};
            db.execute("DELETE FROM chat_messages WHERE group_id=?1 AND room_id=?2",[group,paper_id]).map_err(err)?;
            db.execute("DELETE FROM pdf_annotations WHERE group_id=?1 AND paper_sha256=?2",[group,&old.sha256]).map_err(err)?;
            db.execute("DELETE FROM group_papers WHERE group_id=?1 AND id=?2 AND deleted_at IS NOT NULL",
                [group,paper_id]).map_err(err)?==1
        }
        SyncPayload::AnnotationUpsert{annotation:a} if a.group_id.as_deref()==Some(group) => put_annotation(db,a)?,
        SyncPayload::AnnotationDelete{annotation_id,paper_sha256,deleted_at} =>
            soft_delete_annotation(db,paper_sha256,Some(group),annotation_id,deleted_at)?,
        SyncPayload::ChatMessage{message:m} if m.group_id==group=>{
            db.execute("INSERT INTO chat_messages(id,group_id,room_id,seq,author_id,author_name,author_color,
                content,ref_page,ref_annotation_id,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![m.id,group,m.room_id,event.seq,m.author_id,m.author_name,m.author_color,m.content,
                    m.ref_page,m.ref_annotation_id,m.created_at]).map_err(err)?==1
        }
        _=>false,
    };
    if !changed {
        return Err("群组、对象版本或事件内容无效。".into());
    }
    acknowledge(db, group, &event.request_id)?;
    db.execute(
        "UPDATE groups SET last_seq=?2 WHERE id=?1",
        params![group, event.seq],
    )
    .map_err(err)?;
    Ok(true)
}
