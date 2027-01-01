#[cfg(not(feature = "server-only"))]
pub(crate) mod ai_history;
#[cfg_attr(feature = "server-only", path = "database/annotations.rs")]
mod annotations;
#[cfg(not(feature = "server-only"))]
pub(crate) mod bookmarks;
#[cfg(not(feature = "server-only"))]
pub(crate) mod drafts;
#[cfg(not(feature = "server-only"))]
mod library;
#[cfg(not(feature = "server-only"))]
pub(crate) mod organize;
#[cfg_attr(feature = "server-only", path = "database/shared.rs")]
pub(crate) mod shared;
pub(crate) use annotations::{
    annotations, put_annotation, restore_private_annotation, soft_delete_annotation,
};
use rusqlite::Connection;

pub(crate) fn initialize(db: &Connection) -> Result<(), String> {
    db.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS papers (
             id INTEGER PRIMARY KEY,
             title TEXT NOT NULL DEFAULT '', authors TEXT NOT NULL DEFAULT '',
             year TEXT NOT NULL DEFAULT '', journal TEXT NOT NULL DEFAULT '',
             doi TEXT NOT NULL DEFAULT '', abstract_text TEXT NOT NULL DEFAULT '',
             pdf_path TEXT NOT NULL DEFAULT '', source_path TEXT NOT NULL DEFAULT '',
             file_hash TEXT UNIQUE,
             reading_status TEXT NOT NULL DEFAULT 'To read', rating INTEGER NOT NULL DEFAULT 0,
             notes TEXT NOT NULL DEFAULT '', volume TEXT NOT NULL DEFAULT '',
             issue TEXT NOT NULL DEFAULT '', pages TEXT NOT NULL DEFAULT '',
             current_page INTEGER NOT NULL DEFAULT 1, last_read_at TEXT,
             full_text TEXT NOT NULL DEFAULT '', deleted_at TEXT,
             created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
         );
         CREATE TABLE IF NOT EXISTS collections (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
         CREATE TABLE IF NOT EXISTS paper_collections (
             paper_id INTEGER NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
             collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
             PRIMARY KEY (paper_id, collection_id)
         );
         CREATE TABLE IF NOT EXISTS tags (
             id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, color TEXT NOT NULL DEFAULT '#4F86C6'
         );
         CREATE TABLE IF NOT EXISTS paper_tags (
             paper_id INTEGER NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
             tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
             PRIMARY KEY (paper_id, tag_id)
         );
         CREATE TABLE IF NOT EXISTS annotations (
             id INTEGER PRIMARY KEY, paper_id INTEGER NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
             page INTEGER NOT NULL DEFAULT 1, quote TEXT NOT NULL DEFAULT '',
             note TEXT NOT NULL DEFAULT '', color TEXT NOT NULL DEFAULT 'yellow',
             created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
         );
         CREATE TABLE IF NOT EXISTS doc_citations (
             doc_key TEXT NOT NULL,
             paper_id INTEGER NOT NULL,
             ref_number INTEGER NOT NULL,
             PRIMARY KEY (doc_key, paper_id)
         );
         CREATE TABLE IF NOT EXISTS citation_history (
             id INTEGER PRIMARY KEY,
             doc_name TEXT NOT NULL,
             citation_text TEXT NOT NULL,
             paper_count INTEGER NOT NULL,
             style TEXT NOT NULL,
             superscript INTEGER NOT NULL DEFAULT 0,
             created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
         );
         CREATE TABLE IF NOT EXISTS app_prefs (
             key TEXT PRIMARY KEY,
             value TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS pdf_annotations (
             id TEXT PRIMARY KEY,
             paper_sha256 TEXT NOT NULL,
             group_id TEXT,
             page_index INTEGER NOT NULL,
             kind TEXT NOT NULL,
             color TEXT NOT NULL,
             rects_json TEXT NOT NULL,
             selected_text TEXT NOT NULL DEFAULT '',
             comment TEXT NOT NULL DEFAULT '',
             author_id TEXT NOT NULL,
             author_name TEXT NOT NULL,
             version INTEGER NOT NULL DEFAULT 1,
             updated_at TEXT NOT NULL,
             deleted_at TEXT
         );
         CREATE INDEX IF NOT EXISTS annotation_page ON pdf_annotations
            (group_id, paper_sha256, page_index, deleted_at);
         CREATE TABLE IF NOT EXISTS groups (
             id TEXT PRIMARY KEY,
             name TEXT NOT NULL,
             role TEXT NOT NULL,
             host_addr TEXT NOT NULL,
             pin TEXT NOT NULL DEFAULT '',
             access_token TEXT NOT NULL,
             last_seq INTEGER NOT NULL DEFAULT 0,
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS group_folders (
             id TEXT PRIMARY KEY,
             group_id TEXT NOT NULL,
             parent_id TEXT,
             name TEXT NOT NULL,
             sort_order INTEGER NOT NULL DEFAULT 0,
             updated_at TEXT NOT NULL,
             deleted_at TEXT
         );
         CREATE TABLE IF NOT EXISTS group_papers (
             id TEXT PRIMARY KEY,
             group_id TEXT NOT NULL,
             folder_id TEXT,
             sha256 TEXT NOT NULL,
             title TEXT NOT NULL,
             authors TEXT NOT NULL DEFAULT '',
             year TEXT NOT NULL DEFAULT '',
             journal TEXT NOT NULL DEFAULT '',
             doi TEXT NOT NULL DEFAULT '',
             abstract_text TEXT NOT NULL DEFAULT '',
             uploaded_by_id TEXT NOT NULL,
             uploaded_by_name TEXT NOT NULL,
             local_cached_path TEXT NOT NULL DEFAULT '',
             updated_at TEXT NOT NULL,
             deleted_at TEXT
         );
         CREATE TABLE IF NOT EXISTS chat_messages (
             id TEXT PRIMARY KEY,
             group_id TEXT NOT NULL,
             room_id TEXT NOT NULL,
             seq INTEGER NOT NULL,
             author_id TEXT NOT NULL,
             author_name TEXT NOT NULL,
             author_color TEXT NOT NULL,
             content TEXT NOT NULL,
             ref_page INTEGER,
             ref_annotation_id TEXT,
             created_at TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS group_tree ON group_folders(group_id, parent_id);
         CREATE INDEX IF NOT EXISTS group_shelf ON group_papers(group_id, folder_id, deleted_at);
         CREATE INDEX IF NOT EXISTS group_hash ON group_papers(group_id, sha256);
         CREATE INDEX IF NOT EXISTS room_history ON chat_messages(group_id, room_id, seq);
         CREATE TABLE IF NOT EXISTS ai_added_links(
             paper_id INTEGER NOT NULL,collection_id INTEGER NOT NULL,
             PRIMARY KEY(paper_id,collection_id),
             FOREIGN KEY(paper_id,collection_id) REFERENCES paper_collections(paper_id,collection_id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS ai_created_collections(
             collection_id INTEGER PRIMARY KEY REFERENCES collections(id) ON DELETE CASCADE,
             name TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS reading_drafts(target TEXT PRIMARY KEY, draft TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS group_outbox (
            request_id TEXT PRIMARY KEY,
            group_id TEXT NOT NULL,
            payload TEXT NOT NULL
         );"
    ).map_err(|error| error.to_string())?;

    for (table, name, definition) in [
        (
            "papers",
            "reading_status",
            "TEXT NOT NULL DEFAULT 'To read'",
        ),
        ("papers", "rating", "INTEGER NOT NULL DEFAULT 0"),
        ("papers", "notes", "TEXT NOT NULL DEFAULT ''"),
        ("papers", "volume", "TEXT NOT NULL DEFAULT ''"),
        ("papers", "issue", "TEXT NOT NULL DEFAULT ''"),
        ("papers", "pages", "TEXT NOT NULL DEFAULT ''"),
        ("papers", "current_page", "INTEGER NOT NULL DEFAULT 1"),
        ("papers", "last_read_at", "TEXT"),
        ("papers", "full_text", "TEXT NOT NULL DEFAULT ''"),
        ("papers", "source_path", "TEXT NOT NULL DEFAULT ''"),
        ("papers", "deleted_at", "TEXT"),
        (
            "pdf_annotations",
            "author_color",
            "TEXT NOT NULL DEFAULT '#CC785C'",
        ),
        ("groups", "pin", "TEXT NOT NULL DEFAULT ''"),
        ("tags", "color", "TEXT NOT NULL DEFAULT '#4F86C6'"),
        (
            "collections",
            "parent_id",
            "INTEGER REFERENCES collections(id) ON DELETE CASCADE",
        ),
    ] {
        let pragma = format!("PRAGMA table_info({table})");
        let mut statement = db.prepare(&pragma).map_err(|error| error.to_string())?;
        let columns = statement
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|error| error.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;
        if !columns.iter().any(|column| column == name) {
            db.execute(
                &format!("ALTER TABLE {table} ADD COLUMN {name} {definition}"),
                [],
            )
            .map_err(|error| error.to_string())?;
        }
    }
    #[cfg(not(feature = "server-only"))]
    {
        ai_history::initialize(db).map_err(|e| e.to_string())?;
        bookmarks::initialize(db).map_err(|e| e.to_string())?;
        library::initialize(db).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(crate) fn groups(db: &Connection) -> Result<Vec<crate::models::GroupInfo>, String> {
    let mut query = db
        .prepare(
            "SELECT id, name, role, host_addr, pin, access_token, last_seq, created_at
         FROM groups ORDER BY created_at, id",
        )
        .map_err(|e| e.to_string())?;
    let rows = query
        .query_map([], |r| {
            Ok(crate::models::GroupInfo {
                id: r.get(0)?,
                name: r.get(1)?,
                role: r.get(2)?,
                host_addr: r.get(3)?,
                pin: r.get(4)?,
                access_token: r.get(5)?,
                last_seq: r.get(6)?,
                created_at: r.get(7)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

pub(crate) fn identity(db: &Connection) -> Result<crate::models::UserIdentity, String> {
    let uid = uuid::Uuid::new_v4();
    let palette = [
        "#CC785C", "#3E8E7E", "#54845D", "#B67836", "#66769C", "#B75C6F",
    ];
    for (key, default) in [
        ("user_id", uid.to_string()),
        (
            "user_name",
            format!("研究员 {}", &uid.simple().to_string()[..4]),
        ),
        (
            "user_color",
            palette[uid.as_bytes()[0] as usize % palette.len()].to_owned(),
        ),
    ] {
        db.execute(
            "INSERT OR IGNORE INTO app_prefs(key,value) VALUES (?1,?2)",
            [key, &default],
        )
        .map_err(|e| e.to_string())?;
    }
    let get = |key: &str| {
        db.query_row("SELECT value FROM app_prefs WHERE key=?1", [key], |r| {
            r.get::<_, String>(0)
        })
        .map_err(|e| e.to_string())
    };
    Ok(crate::models::UserIdentity {
        user_id: get("user_id")?,
        user_name: get("user_name")?,
        user_color: get("user_color")?,
    })
}

#[cfg(test)]
mod tests {
    use super::initialize;
    use rusqlite::Connection;

    #[test]
    fn migrates_a_v1_library_without_losing_existing_papers() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE papers (id INTEGER PRIMARY KEY, title TEXT NOT NULL DEFAULT '', authors TEXT NOT NULL DEFAULT '', year TEXT NOT NULL DEFAULT '', journal TEXT NOT NULL DEFAULT '', doi TEXT NOT NULL DEFAULT '', abstract_text TEXT NOT NULL DEFAULT '', pdf_path TEXT NOT NULL DEFAULT '', file_hash TEXT UNIQUE, created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP); INSERT INTO papers(title) VALUES ('Legacy paper'); CREATE TABLE tags (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);").unwrap();
        initialize(&db).unwrap();
        let title: String = db
            .query_row("SELECT title FROM papers WHERE id=1", [], |row| row.get(0))
            .unwrap();
        let status: String = db
            .query_row("SELECT reading_status FROM papers WHERE id=1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(title, "Legacy paper");
        assert_eq!(status, "To read");
        let tag_columns: Vec<String> = {
            let mut statement = db.prepare("PRAGMA table_info(tags)").unwrap();
            statement
                .query_map([], |row| row.get(1))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        assert!(tag_columns.iter().any(|column| column == "color"));
    }
}
