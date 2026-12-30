//! Private AI exchanges. Never store system prompts, automatic PDF context,
//! HTTP diagnostics, credentials, or LAN messages in this table.
use crate::ai::AiChatMessage;
use crate::evidence::Trace;
use rusqlite::{params, Connection};

pub(crate) fn initialize(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS ai_turns (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            owner_id TEXT NOT NULL,
            thread_key TEXT NOT NULL,
            paper_id INTEGER REFERENCES papers(id) ON DELETE CASCADE,
            group_paper_id TEXT REFERENCES group_papers(id) ON DELETE CASCADE,
            question TEXT NOT NULL,
            answer TEXT,
            model TEXT NOT NULL,
            sources_json TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            CHECK (paper_id IS NULL OR group_paper_id IS NULL)
        );
        CREATE TABLE IF NOT EXISTS ai_note_sources (
            paper_id INTEGER NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
            answer_hash TEXT NOT NULL,
            answer_bytes INTEGER NOT NULL,
            sources_json TEXT NOT NULL,
            PRIMARY KEY (paper_id,answer_hash)
        );
        CREATE INDEX IF NOT EXISTS ai_turns_thread ON ai_turns(owner_id,thread_key,id);
        CREATE INDEX IF NOT EXISTS ai_turns_person ON ai_turns(owner_id,id);
        CREATE INDEX IF NOT EXISTS ai_turns_paper ON ai_turns(paper_id);
        CREATE INDEX IF NOT EXISTS ai_turns_group ON ai_turns(group_paper_id);",
    )?;
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('ai_turns') WHERE name='sources_json')",
        [],
        |row| row.get(0),
    )?;
    if !exists {
        db.execute_batch("ALTER TABLE ai_turns ADD COLUMN sources_json TEXT;")?;
    }
    Ok(())
}

pub(crate) struct Turn {
    pub thread: String,
    pub title: String,
    pub question: String,
    pub answer: Option<String>,
    pub trace: Option<Trace>,
    pub model: String,
    pub time: String,
}

/// Use the exact v0.6.6 routing key. The two optional foreign keys track
/// permanent removal, including when SQLite later reuses a paper number.
pub(crate) fn begin(
    db: &Connection,
    owner: &str,
    key: &str,
    model: &str,
    question: &str,
) -> Result<i64, String> {
    let parts: Vec<_> = key.split(':').collect();
    let (paper, room) = match parts.as_slice() {
        ["general"] => (None, None),
        ["reader", "community", id, hash] if !id.is_empty() && crate::models::valid_hash(hash) => {
            (None, None)
        }
        ["paper", id] | ["reader", "personal", id, _] => {
            (Some(id.parse::<i64>().map_err(|e| e.to_string())?), None)
        }
        ["reader", "group", _, room, _] => (None, Some(*room)),
        _ => return Err("无法识别 AI 会话。".into()),
    };
    db.query_row(
        "INSERT INTO ai_turns(owner_id,thread_key,paper_id,group_paper_id,question,model)
         VALUES(?1,?2,?3,?4,?5,?6) RETURNING id",
        params![owner, key, paper, room, question, model],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
pub(crate) fn finish(
    db: &Connection,
    owner: &str,
    key: &str,
    id: i64,
    answer: &str,
) -> Result<(), String> {
    finish_traced(db, owner, key, id, answer, None)
}

pub(crate) fn finish_traced(
    db: &Connection,
    owner: &str,
    key: &str,
    id: i64,
    answer: &str,
    trace: Option<&Trace>,
) -> Result<(), String> {
    let sources = trace
        .filter(|s| s.validate(answer))
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| e.to_string())?;
    // Never insert here: a late reply cannot recreate a cleared turn.
    db.execute(
        "UPDATE ai_turns SET answer=?1, sources_json=?5 WHERE id=?2 AND owner_id=?3 AND thread_key=?4 AND answer IS NULL",
        params![answer,id,owner,key,sources]
    ).map(|_| ()).map_err(|e| e.to_string())
}

pub(crate) fn clear(db: &Connection, owner: &str, key: Option<&str>) -> Result<(), String> {
    db.execute(
        "DELETE FROM ai_turns WHERE owner_id=?1 AND (?2 IS NULL OR thread_key=?2)",
        params![owner, key],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

pub(crate) const PAGE_SIZE: usize = 16;
pub(crate) const RECENT: usize = 40;

pub(crate) fn page(
    db: &Connection,
    owner: &str,
    key: Option<&str>,
    query: &str,
    offset: usize,
    limit: usize,
) -> Result<Vec<Turn>, String> {
    let base = "SELECT a.thread_key, COALESCE(p.title,g.title,''),a.question,a.answer,a.model,
                strftime('%Y-%m-%d %H:%M',a.created_at,'localtime'),a.sources_json
              FROM ai_turns a LEFT JOIN papers p ON p.id=a.paper_id
              LEFT JOIN group_papers g ON g.id=a.group_paper_id WHERE a.owner_id=?1";
    // Distinct statement shapes let SQLite use the per-thread index when a
    // single paper is open, without scanning other papers or earlier pages.
    let mut sql = base.to_owned();
    if key.is_some() {
        sql.push_str(" AND a.thread_key=?2");
    }
    if !query.trim().is_empty() {
        sql.push_str(
            " AND (instr(lower(a.question),lower(?3)) OR instr(lower(a.answer),lower(?3))
            OR instr(lower(COALESCE(p.title,g.title,'')),lower(?3)))",
        );
    }
    sql.push_str(" ORDER BY a.id DESC LIMIT ?4 OFFSET ?5");
    let mut stmt = db.prepare_cached(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![owner, key, query.trim(), limit, offset], |row| {
            let answer: Option<String> = row.get(3)?;
            let trace = row
                .get::<_, Option<String>>(6)?
                .as_deref()
                .zip(answer.as_deref())
                .and_then(|(raw, text)| Trace::decode(raw, text));
            Ok(Turn {
                trace,
                thread: row.get(0)?,
                title: row.get(1)?,
                question: row.get(2)?,
                answer,
                model: row.get(4)?,
                time: row.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub(crate) fn recent(
    db: &Connection,
    owner: &str,
    key: &str,
) -> Result<Vec<AiChatMessage>, String> {
    let mut messages = Vec::new();
    for turn in page(db, owner, Some(key), "", 0, RECENT)?.into_iter().rev() {
        messages.push(AiChatMessage {
            role: "user".into(),
            content: turn.question,
            trace: None,
        });
        if let Some(answer) = turn.answer {
            messages.push(AiChatMessage {
                role: "assistant".into(),
                content: answer,
                trace: turn.trace,
            });
        }
    }
    Ok(messages)
}
