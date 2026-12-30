// Install after the old-library column migrations. These indexes and the
// connection-local views never rewrite a title, DOI, or collection membership.
use rusqlite::Connection;

pub(super) fn initialize(db: &Connection) -> rusqlite::Result<()> {
    // Only trusted, fixed column names are interpolated here. Use one expression
    // for the partial index, the duplicate keys, and the row lookup.
    fn normalized(field: &str) -> String {
        format!("lower(trim({field}, char(9,10,11,12,13,32,160,12288)))")
    }
    fn repeated(key: &str) -> String {
        format!(
            "SELECT id FROM papers WHERE deleted_at IS NULL AND {key} <> ''
             AND {key} IN (
                SELECT {key} FROM papers
                 WHERE deleted_at IS NULL AND {key} <> ''
                 GROUP BY {key} HAVING COUNT(*) > 1
             )"
        )
    }
    let title = normalized("title");
    let doi = normalized("doi");
    let by_title = repeated(&title);
    let by_doi = repeated(&doi);
    db.execute_batch(&format!(
        "CREATE INDEX IF NOT EXISTS active_title_v66 ON papers({title})
             WHERE deleted_at IS NULL AND {title} <> '';
         CREATE INDEX IF NOT EXISTS active_doi_v66 ON papers({doi})
             WHERE deleted_at IS NULL AND {doi} <> '';
         CREATE INDEX IF NOT EXISTS children_by_parent ON collections(parent_id);
         CREATE INDEX IF NOT EXISTS papers_by_collection
             ON paper_collections(collection_id, paper_id);
         CREATE TEMP VIEW IF NOT EXISTS duplicate_paper_ids(id) AS
             {by_title} UNION {by_doi};
         CREATE TEMP VIEW IF NOT EXISTS collection_members(ancestor, paper) AS
             WITH RECURSIVE members(ancestor, paper) AS (
                 SELECT pc.collection_id, pc.paper_id
                 FROM paper_collections pc JOIN papers p ON p.id = pc.paper_id
                 WHERE p.deleted_at IS NULL
                 UNION
                 SELECT c.parent_id, m.paper
                 FROM members m JOIN collections c ON c.id = m.ancestor
                 WHERE c.parent_id IS NOT NULL
             )
             SELECT ancestor, paper FROM members;
         CREATE TABLE IF NOT EXISTS paper_drafts(
             paper_id INTEGER PRIMARY KEY REFERENCES papers(id) ON DELETE CASCADE,
             changes TEXT NOT NULL
         );"
    ))
}
