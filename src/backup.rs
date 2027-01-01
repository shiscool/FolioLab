use crate::{database, models::valid_hash};
use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub(crate) fn timestamp_for_name() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs().to_string())
        .unwrap_or_else(|_| "backup".to_owned())
}

pub(crate) fn copy_dir_contents(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let target = destination.join(entry.file_name());
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        if kind.is_symlink() {
            return Err("备份目录包含符号链接，请使用原始附件文件。".into());
        }
        if kind.is_dir() {
            copy_dir_contents(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn io(e: std::io::Error) -> String {
    e.to_string()
}
fn sql(e: rusqlite::Error) -> String {
    e.to_string()
}

fn snapshot_db(source: &Path, dest: &Path) -> Result<(), String> {
    // VACUUM INTO includes committed pages that may still be in the WAL.
    // A raw file copy of a running Hub can otherwise miss part of its journal.
    let db = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(sql)?;
    db.execute("VACUUM INTO ?1", [dest.to_string_lossy()])
        .map_err(sql)?;
    Ok(())
}
fn copy_hosted(source: &Path, dest: &Path, db: &Connection) -> Result<(), String> {
    for g in database::groups(db)?
        .into_iter()
        .filter(|g| g.role == "host")
    {
        if Uuid::parse_str(&g.id).is_err() {
            return Err("托管群组标识无效。".into());
        }
        let src = source.join("hosted").join(&g.id);
        let dst = dest.join("hosted").join(&g.id);
        fs::create_dir_all(dst.join("files")).map_err(io)?;
        snapshot_db(&src.join("hub.sqlite3"), &dst.join("hub.sqlite3"))?;
        let journal = Connection::open(dst.join("hub.sqlite3")).map_err(sql)?;
        let seq: i64 = journal
            .query_row("SELECT COALESCE(MAX(seq),0) FROM hub_events", [], |r| {
                r.get(0)
            })
            .map_err(sql)?;
        if seq < g.last_seq {
            return Err(format!("群组「{}」日志不完整。", g.name));
        }
        for paper in database::shared::papers(&journal, &g.id)? {
            if !valid_hash(&paper.sha256) {
                return Err("备份中存在无效的文件标识。".into());
            }
            let name = format!("{}.pdf", paper.sha256);
            let copy = dst.join("files").join(&name);
            fs::copy(src.join("files").join(&name), &copy).map_err(io)?;
            if crate::pdf_tools::file_hash(&copy)? != paper.sha256 {
                return Err(format!("群组附件校验失败：{}", paper.title));
            }
        }
    }
    Ok(())
}

const COMMUNITY: [&str; 2] = ["community_media", "community_pdfs"];

#[derive(serde::Serialize, serde::Deserialize)]
struct Inventory {
    root: String,
    community: bool,
    files: std::collections::BTreeMap<PathBuf, String>,
}
fn inventory(
    dir: &Path,
    base: &Path,
    files: &mut std::collections::BTreeMap<PathBuf, String>,
) -> Result<(), String> {
    for e in fs::read_dir(dir).map_err(io)? {
        let e = e.map_err(io)?;
        let p = e.path();
        let kind = e.file_type().map_err(io)?;
        if kind.is_dir() {
            inventory(&p, base, files)?;
        } else if kind.is_file() {
            files.insert(
                p.strip_prefix(base).unwrap().into(),
                crate::pdf_tools::file_hash(&p)?,
            );
        } else {
            return Err("备份包含不支持的文件类型".into());
        }
    }
    Ok(())
}
fn extras(source: &Path, stage: &Path, community: bool, creating: bool) -> Result<(), String> {
    for name in std::iter::once("summaries").chain(COMMUNITY.into_iter().filter(|_| community)) {
        let dir = source.join(name);
        if creating && !dir.try_exists().map_err(io)? {
            fs::create_dir(stage.join(name)).map_err(io)?;
        } else {
            copy_dir_contents(&dir, &stage.join(name))?;
        }
    }
    if community {
        let path = stage.join("community.sqlite3");
        snapshot_db(&source.join("community.sqlite3"), &path)?;
        let db = Connection::open(path).map_err(sql)?;
        if db
            .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .map_err(sql)?
            != "ok"
        {
            return Err("社区数据库损坏".into());
        }
        let mut stmt = db
            .prepare("SELECT pdf_path,sha256 FROM public_pool_papers WHERE pdf_path<>''")
            .map_err(sql)?;
        let mut rows = stmt.query([]).map_err(sql)?;
        while let Some(row) = rows.next().map_err(sql)? {
            let path: String = row.get(0).map_err(sql)?;
            let hash: String = row.get(1).map_err(sql)?;
            let file = stage
                .join("community_pdfs")
                .join(Path::new(&path).file_name().ok_or("无效的社区附件路径")?);
            if !file.is_file() || valid_hash(&hash) && crate::pdf_tools::file_hash(&file)? != hash {
                return Err(format!("社区附件缺失或损坏：{path}"));
            }
        }
    }
    Ok(())
}
fn rebase_community(stage: &Path, old: &Path, new: &Path) -> Result<(), String> {
    if old == new {
        return Ok(());
    }
    let db = Connection::open(stage.join("community.sqlite3")).map_err(sql)?;
    let tx = db.unchecked_transaction().map_err(sql)?;
    let columns=tx.prepare("SELECT m.name,p.name FROM sqlite_master m JOIN pragma_table_info(m.name) p WHERE m.type='table' AND p.type='TEXT' AND (p.name LIKE '%path%' OR p.name LIKE '%media%' OR p.name IN ('attachments','content_md','content','body','avatar','background','cover','profile_readme','value'))").map_err(sql)?
        .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).map_err(sql)?.collect::<Result<Vec<_>,_>>().map_err(sql)?;
    for (t, c) in columns {
        if !t
            .chars()
            .chain(c.chars())
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        {
            return Err("社区备份表名无效".into());
        }
        for name in COMMUNITY {
            let from = old.join(name).to_string_lossy().to_string();
            let to = new.join(name).to_string_lossy().to_string();
            for (a, b) in [
                (from.replace('\\', "\\\\"), to.replace('\\', "\\\\")),
                (from.replace('\\', "/"), to.replace('\\', "/")),
                (from, to),
            ] {
                tx.execute(
                    &format!("UPDATE [{t}] SET [{c}]=replace([{c}],?1,?2) WHERE instr([{c}],?1)>0"),
                    [a, b],
                )
                .map_err(sql)?;
            }
        }
    }
    tx.commit().map_err(sql)
}

pub(crate) fn snapshot(root: &Path, parent: &Path, community: bool) -> Result<PathBuf, String> {
    let parent = parent.canonicalize().map_err(io)?;
    for dir in [
        "papers",
        "hosted",
        "summaries",
        "community_media",
        "community_pdfs",
    ] {
        if root
            .join(dir)
            .canonicalize()
            .is_ok_and(|dir| parent.starts_with(dir))
        {
            return Err("请选择附件目录以外的备份位置。".into());
        }
    }
    let name = format!(
        "LocalPaperVault-backup-{}-{}",
        timestamp_for_name(),
        &Uuid::new_v4().simple().to_string()[..6]
    );
    let target = parent.join(&name);
    let stage = parent.join(format!(".{name}.partial"));
    fs::create_dir(&stage).map_err(io)?;
    snapshot_db(
        &root.join("library.sqlite3"),
        &stage.join("library.sqlite3"),
    )?;
    copy_dir_contents(&root.join("papers"), &stage.join("papers"))?;
    let db = Connection::open(stage.join("library.sqlite3")).map_err(sql)?;
    copy_hosted(root, &stage, &db)?;
    drop(db);
    extras(root, &stage, community, true)?;
    let mut manifest = Inventory {
        root: root.to_string_lossy().into_owned(),
        community,
        files: Default::default(),
    };
    inventory(&stage, &stage, &mut manifest.files)?;
    fs::write(
        stage.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(io)?;
    fs::rename(stage, &target).map_err(io)?;
    Ok(target)
}

/// Validate and rebase a complete copy before closing the active library.
pub(crate) fn stage_restore(root: &Path, source: &Path) -> Result<PathBuf, String> {
    if !source.join("library.sqlite3").is_file()
        || !source.join("papers").is_dir()
        || root
            .canonicalize()
            .map_err(io)?
            .starts_with(source.canonicalize().map_err(io)?)
    {
        return Err("所选目录不是独立的文库备份。".into());
    }
    let manifest = source.join("manifest.json");
    let manifest = if manifest.try_exists().map_err(io)? {
        let data: Inventory =
            serde_json::from_slice(&fs::read(manifest).map_err(io)?).map_err(|e| e.to_string())?;
        let mut files = Default::default();
        inventory(source, source, &mut files)?;
        files.remove(Path::new("manifest.json"));
        if files != data.files {
            return Err("备份内容与清单不符".into());
        }
        Some(data)
    } else {
        if source.join("summaries").exists() || source.join("community.sqlite3").exists() {
            return Err("备份缺少校验清单".into());
        }
        None
    };
    let stage = root.join(format!(".restore-{}", Uuid::new_v4()));
    fs::create_dir(&stage).map_err(io)?;
    snapshot_db(
        &source.join("library.sqlite3"),
        &stage.join("library.sqlite3"),
    )?;
    let mut db = Connection::open(stage.join("library.sqlite3")).map_err(sql)?;
    let integrity: String = db
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(sql)?;
    let has_papers: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='papers')",
            [],
            |r| r.get(0),
        )
        .map_err(sql)?;
    if integrity != "ok" || !has_papers {
        return Err("文库数据库校验失败，未替换当前文库。".into());
    }
    database::initialize(&db)?;
    copy_dir_contents(&source.join("papers"), &stage.join("papers"))?;
    copy_hosted(source, &stage, &db)?;
    if let Some(data) = manifest {
        extras(source, &stage, data.community, false)?;
        if data.community {
            rebase_community(&stage, Path::new(&data.root), root)?;
        }
    }
    let tx = db.transaction().map_err(sql)?;
    {
        let mut q = tx
            .prepare("SELECT id,pdf_path,COALESCE(file_hash,'') FROM papers WHERE pdf_path<>''")
            .map_err(sql)?;
        let rows = q
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(sql)?;
        for row in rows {
            let (id, path, hash) = row.map_err(sql)?;
            let name = Path::new(&path).file_name().ok_or("附件名称无效。")?;
            let staged = stage.join("papers").join(name);
            if !staged.is_file()
                || valid_hash(&hash) && crate::pdf_tools::file_hash(&staged)? != hash
            {
                return Err(format!("附件缺失或损坏：{}", name.to_string_lossy()));
            }
            let rebased = root.join("papers").join(name);
            tx.execute(
                "UPDATE papers SET pdf_path=?1 WHERE id=?2",
                rusqlite::params![rebased.to_string_lossy(), id],
            )
            .map_err(sql)?;
        }
    }
    tx.execute("UPDATE group_papers SET local_cached_path=''", [])
        .map_err(sql)?;
    tx.commit().map_err(sql)?;
    Ok(stage)
}

/// Only swap fixed library components on the same volume. Keep the previous
/// version intact and roll back renames in reverse order if any move fails.
pub(crate) fn install_restore(root: &Path, stage: &Path) -> Result<PathBuf, String> {
    if stage.parent() != Some(root)
        || !stage.join("library.sqlite3").is_file()
        || !stage.join("papers").is_dir()
    {
        return Err("恢复暂存目录不可用。".into());
    }
    let old = root.join(format!(
        "before-restore-{}-{}",
        timestamp_for_name(),
        &Uuid::new_v4().simple().to_string()[..6]
    ));
    fs::create_dir(&old).map_err(io)?;
    let mut moves = Vec::new();
    let mut apply = || -> Result<(), String> {
        let mut step = |src: PathBuf, dst: PathBuf| -> Result<(), String> {
            if src.try_exists().map_err(io)? {
                let mut attempts = 0;
                loop {
                    match fs::rename(&src, &dst) {
                        Ok(()) => break,
                        Err(_) if attempts < 20 => {
                            attempts += 1;
                            std::thread::sleep(std::time::Duration::from_millis(100));
                        }
                        Err(e) => return Err(e.to_string()),
                    }
                }
                moves.push((src, dst));
            }
            Ok(())
        };
        let mut items = vec!["papers", "hosted", "library.sqlite3"];
        if stage.join("summaries").exists() {
            items.push("summaries");
        }
        if stage.join("community.sqlite3").exists() {
            for tail in ["-wal", "-shm", "-journal"] {
                let item = format!("community.sqlite3{tail}");
                step(root.join(&item), old.join(&item))?;
            }
            items.extend(COMMUNITY);
            items.push("community.sqlite3");
        }
        for item in [
            "library.sqlite3-wal",
            "library.sqlite3-shm",
            "library.sqlite3-journal",
        ]
        .into_iter()
        .chain(items.iter().copied())
        {
            step(root.join(item), old.join(item))?;
        }
        for item in items {
            step(stage.join(item), root.join(item))?;
        }
        Ok(())
    };
    if let Err(error) = apply() {
        let mut rollback_failed = false;
        for (src, dst) in moves.into_iter().rev() {
            rollback_failed |= fs::rename(dst, src).is_err();
        }
        return Err(if rollback_failed {
            format!("恢复回滚失败，请检查原始副本 {}：{error}", old.display())
        } else {
            format!("恢复失败，已保留原文库：{error}")
        });
    }
    let _ = fs::remove_dir(stage);
    Ok(old)
}
