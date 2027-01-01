use super::*;

#[cfg(windows)]
fn reveal_in_windows_shell(path: &Path) -> bool {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    const COINIT_APARTMENTTHREADED: u32 = 0x2;

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
        fn CoUninitialize();
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ILCreateFromPathW(psz_path: *const u16) -> *mut c_void;
        fn SHOpenFolderAndSelectItems(
            pidl_folder: *const c_void,
            cidl: u32,
            apidl: *const *const c_void,
            dw_flags: u32,
        ) -> i32;
        fn ILFree(pidl: *mut c_void);
    }

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let hr_init = CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED);
        let pidl = ILCreateFromPathW(wide.as_ptr());
        let ok = if !pidl.is_null() {
            let hr = SHOpenFolderAndSelectItems(pidl, 0, std::ptr::null(), 0);
            ILFree(pidl);
            hr >= 0
        } else {
            false
        };
        if hr_init >= 0 {
            CoUninitialize();
        }
        ok
    }
}

impl PaperApp {
    /// Open OS file manager and highlight/select the paper's original imported file if it still
    /// exists on disk; otherwise open its original folder or fall back to the local vault copy.
    pub(super) fn reveal_paper_location(paper: &Paper) {
        let src = paper.source_path.trim();
        if !src.is_empty() {
            let src_path = Path::new(src);
            if src_path.exists() {
                Self::reveal_in_explorer(src);
                return;
            }
            if let Some(parent) = src_path.parent() {
                if parent.exists() {
                    let _ = open::that(parent);
                    return;
                }
            }
        }
        Self::reveal_in_explorer(&paper.pdf_path);
    }

    /// Open OS file manager asynchronously via native Win32 Shell API (`SHOpenFolderAndSelectItems`)
    /// so it opens instantaneously with zero lag, normal window placement, and exact file selection.
    pub(super) fn reveal_in_explorer(path: &str) {
        let trimmed = path.trim().trim_start_matches(r"\\?\");
        if trimmed.is_empty() {
            return;
        }
        let owned = trimmed.to_owned();
        std::thread::spawn(move || {
            let p = Path::new(&owned);
            #[cfg(windows)]
            {
                if p.exists() && reveal_in_windows_shell(p) {
                    return;
                }
            }
            if let Some(parent) = p.parent() {
                if parent.exists() {
                    let _ = open::that(parent);
                }
            }
        });
    }

    pub(super) fn import_pdfs(&mut self) {
        let Some(files) = rfd::FileDialog::new()
            .add_filter("PDF documents", &["pdf"])
            .set_title(tr(self.language, "import_picker"))
            .pick_files()
        else {
            return;
        };

        self.queue_import(files);
    }

    pub(super) fn queue_import(&mut self, files: Vec<PathBuf>) {
        if self.import_rx.is_some() {
            self.set_notice(NoticeKind::Info, "PDF 正在导入，请稍后再添加。");
            return;
        }
        let (tx, rx) = mpsc::channel();
        let dir = self.data_dir.clone();
        let collection = self.selected_collection;
        self.import_rx = Some(rx);
        self.set_notice(
            NoticeKind::Info,
            format!("正在导入 {} 篇 PDF…", files.len()),
        );
        std::thread::spawn(move || {
            let _ = tx.send(Self::import_batch(&dir, collection, files));
        });
    }

    pub(super) fn poll_import(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.import_rx else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(60));
                return;
            }
            Err(_) => Err("PDF 导入线程意外退出。".to_owned()),
        };
        self.import_rx = None;
        match self.reload().and(result) {
            Ok(report) => {
                let message = format!(
                    "已导入 {} 篇，跳过 {} 篇重复文献，回收站 {} 篇，失败 {} 篇。",
                    report.added,
                    report.skipped,
                    report.trash.len(),
                    report.errors.len()
                );
                self.set_notice(
                    if report.errors.is_empty() {
                        NoticeKind::Success
                    } else {
                        NoticeKind::Error
                    },
                    message,
                );
                if !report.errors.is_empty() || !report.trash.is_empty() {
                    self.import_report = Some(report);
                }
            }
            Err(msg) => self.set_notice(NoticeKind::Error, msg),
        }
    }

    pub(super) fn restore_import_hit(
        &mut self,
        id: i64,
        hash: &str,
        collection: Option<i64>,
    ) -> Result<(), String> {
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        let path:String=tx.query_row("SELECT pdf_path FROM papers WHERE id=?1 AND file_hash=?2 AND deleted_at IS NOT NULL",params![id,hash],|r|r.get(0)).map_err(|_|"记录已变化，请重新导入")?;
        if pdf_tools::file_hash(Path::new(&path))? != hash {
            return Err("原附件已损坏，未恢复".into());
        }
        if tx
            .execute("UPDATE papers SET deleted_at=NULL WHERE id=?1", [id])
            .map_err(|e| e.to_string())?
            != 1
        {
            return Err("恢复失败".into());
        }
        if let Some(target) = collection {
            tx.execute(
                "INSERT OR IGNORE INTO paper_collections(paper_id,collection_id) VALUES(?1,?2)",
                params![id, target],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        self.reload()
    }

    fn import_batch(
        data_dir: &Path,
        collection: Option<i64>,
        files: Vec<PathBuf>,
    ) -> Result<ImportReport, String> {
        let db = Connection::open(data_dir.join("library.sqlite3")).map_err(|e| e.to_string())?;
        db.execute_batch("PRAGMA foreign_keys=ON;")
            .map_err(|e| e.to_string())?;
        let mut report = ImportReport {
            collection,
            ..Default::default()
        };
        for source in files {
            match Self::import_pdf_checked(
                &db,
                data_dir,
                collection,
                &source,
                None,
                Some(&mut report.trash),
            ) {
                Ok(Some(true)) => report.added += 1,
                Ok(Some(false)) => report.skipped += 1,
                Ok(None) => (),
                Err(e) => report.errors.push(format!("{} · {e}", source.display())),
            }
        }
        Ok(report)
    }

    pub(super) fn import_one_pdf(
        db: &Connection,
        data_dir: &Path,
        collection: Option<i64>,
        source: &Path,
        group_meta: Option<&crate::models::GroupPaper>,
    ) -> Result<bool, String> {
        Self::import_pdf_checked(db, data_dir, collection, source, group_meta, None)?
            .ok_or_else(|| "文献在回收站中，请先恢复".into())
    }

    fn import_pdf_checked(
        db: &Connection,
        data_dir: &Path,
        collection: Option<i64>,
        source: &Path,
        group_meta: Option<&crate::models::GroupPaper>,
        trash: Option<&mut Vec<(i64, String, String)>>,
    ) -> Result<Option<bool>, String> {
        let hash = pdf_tools::file_hash(source)?;
        let exists: Option<(i64,bool)> = db
            .query_row(
                "SELECT id,deleted_at IS NOT NULL FROM papers WHERE file_hash = ?1 ORDER BY deleted_at IS NULL DESC",
                [&hash],
                |row| Ok((row.get(0)?,row.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((id, deleted)) = exists {
            if deleted {
                if let Some(items) = trash {
                    if !items.iter().any(|i| i.0 == id) {
                        items.push((id, hash, source.display().to_string()));
                    }
                }
                return Ok(None);
            }
            if let Some(target) = collection {
                return db
                    .execute(
                        "INSERT OR IGNORE INTO paper_collections(paper_id,collection_id)
                         SELECT id,?2 FROM papers WHERE id=?1 AND deleted_at IS NULL",
                        params![id, target],
                    )
                    .map(|n| Some(n > 0))
                    .map_err(|e| e.to_string());
            }
            return Ok(Some(false));
        }

        let filename = source
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("paper.pdf");
        // Preserve Unicode / Chinese characters and clean spaces; only strip OS-illegal path chars.
        let clean_name: String = filename
            .chars()
            .map(|c| {
                if c.is_control()
                    || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                {
                    '_'
                } else {
                    c
                }
            })
            .collect::<String>()
            .trim()
            .to_owned();
        let clean_name = if clean_name.is_empty() {
            "paper.pdf".to_owned()
        } else {
            clean_name
        };
        let papers_dir = data_dir.join("papers");
        let mut stored = papers_dir.join(&clean_name);
        if stored.exists() {
            let stem = Path::new(&clean_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("paper");
            let ext = Path::new(&clean_name)
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("pdf");
            let mut n = 2usize;
            while stored.exists() {
                stored = papers_dir.join(format!("{stem} ({n}).{ext}"));
                n += 1;
            }
        }
        let mut input = fs::File::open(source).map_err(|e| e.to_string())?;
        let mut output = fs::File::create_new(&stored).map_err(|e| e.to_string())?;
        struct PendingCopy(Option<PathBuf>);
        impl Drop for PendingCopy {
            fn drop(&mut self) {
                if let Some(path) = self.0.take() {
                    let _ = fs::remove_file(path);
                }
            }
        }
        let mut pending = PendingCopy(Some(stored.clone()));
        let copied = std::io::copy(&mut input, &mut output);
        drop(output);
        copied.map_err(|e| e.to_string())?;
        if pdf_tools::file_hash(&stored)? != hash {
            return Err("复制期间文件发生变化".into());
        }
        let fallback_title = source
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("Untitled paper");
        let extracted = pdf_tools::extract_text(&stored, 2_000_000);
        let mut scanned = pdf_tools::scan_pdf_metadata(&stored, extracted.as_deref());
        if let Some(meta) = group_meta {
            for (value, slot) in [
                (&meta.title, &mut scanned.title),
                (&meta.authors, &mut scanned.authors),
                (&meta.year, &mut scanned.year),
                (&meta.journal, &mut scanned.journal),
                (&meta.doi, &mut scanned.doi),
                (&meta.abstract_text, &mut scanned.abstract_text),
            ] {
                if !value.trim().is_empty() {
                    *slot = Some(value.clone());
                }
            }
        }
        let title = scanned.title.as_deref().unwrap_or(fallback_title);
        let authors = scanned.authors.as_deref().unwrap_or("");
        let year = scanned.year.as_deref().unwrap_or("");
        let journal = scanned.journal.as_deref().unwrap_or("");
        let doi = scanned.doi.as_deref().unwrap_or("");
        let abstract_text = scanned.abstract_text.as_deref().unwrap_or("");

        let source_path_str = source
            .canonicalize()
            .unwrap_or_else(|_| source.to_path_buf())
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_owned();
        let tx = db.unchecked_transaction().map_err(|e| e.to_string())?;
        if tx.execute(
                "INSERT INTO papers (title, authors, year, journal, doi, abstract_text, pdf_path, source_path, file_hash, full_text)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    title,
                    authors,
                    year,
                    journal,
                    doi,
                    abstract_text,
                    stored.to_string_lossy(),
                    source_path_str,
                    hash,
                    extracted.as_deref().unwrap_or("")
                ],
            )
            .map_err(|e| e.to_string())?!=1{return Err("文献未写入".into());}
        let paper_id = tx.last_insert_rowid();
        if let Some(collection_id) = collection {
            if tx
                .execute(
                    "INSERT INTO paper_collections (paper_id, collection_id) VALUES (?1, ?2)",
                    params![paper_id, collection_id],
                )
                .map_err(|e| e.to_string())?
                != 1
            {
                return Err("合集关联未写入".into());
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        pending.0 = None;
        Ok(Some(true))
    }

    pub(super) fn export_bibliography(&mut self, ris: bool) {
        let extension = if ris { "ris" } else { "bib" };
        let name = if ris { "papers.ris" } else { "papers.bib" };
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(name)
            .add_filter(extension.to_uppercase(), &[extension])
            .save_file()
        else {
            return;
        };
        let result = {
            let mut output = String::new();
            for paper in &self.papers {
                let citation = if ris {
                    ris_for(paper)
                } else {
                    bibtex_for(paper)
                };
                output.push_str(&citation);
            }
            fs::write(&path, output).map_err(|e| e.to_string())
        };
        self.notice = result
            .map(|_| format!("Exported {} entries.", self.papers.len()))
            .unwrap_or_else(|error| format!("Export failed: {error}"));
    }

    pub(super) fn export_csv(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("papers.csv")
            .add_filter("CSV", &["csv"])
            .save_file()
        else {
            return;
        };
        match self.write_csv(&path) {
            Ok(()) => self.notice = format!("Exported {} visible paper(s).", self.papers.len()),
            Err(e) => self.notice = format!("CSV export failed: {e}"),
        }
    }

    pub(super) fn export_selected_csv(&mut self) {
        if self.selected_ids.is_empty() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("selected-papers.csv")
            .add_filter("CSV", &["csv"])
            .save_file()
        else {
            return;
        };
        let selected: Vec<Paper> = self
            .papers
            .iter()
            .filter(|paper| self.selected_ids.contains(&paper.id))
            .cloned()
            .collect();
        let result = write_csv_rows(&path, &selected);
        self.notice = result
            .map(|_| format!("Exported {} selected papers.", selected.len()))
            .unwrap_or_else(|error| format!("CSV export failed: {error}"));
    }

    pub(super) fn write_csv(&self, path: &Path) -> Result<(), String> {
        write_csv_rows(path, &self.papers)
    }

    pub(super) fn import_endnote_or_ris_dialog(&mut self) {
        let Some(files) = rfd::FileDialog::new()
            .set_title(if self.language == Language::Chinese {
                "导入 EndNote / RIS 文献文件"
            } else {
                "Import EndNote / RIS references"
            })
            .add_filter("EndNote / RIS", &["enw", "ris", "xml"])
            .pick_files()
        else {
            return;
        };
        let mut imported = 0usize;
        for path in files {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("ris");
            let Ok(content) = fs::read_to_string(&path) else {
                self.notice = format!("Could not read {}", path.display());
                continue;
            };
            let parsed = parse_endnote_or_ris(&content, ext);
            for paper in parsed {
                let inserted = self.db.execute(
                    "INSERT INTO papers (title, authors, year, journal, doi, abstract_text, volume, issue, pages, reading_status, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'To read', CURRENT_TIMESTAMP)",
                    params![
                        paper.title,
                        paper.authors,
                        paper.year,
                        paper.journal,
                        paper.doi,
                        paper.abstract_text,
                        paper.volume,
                        paper.issue,
                        paper.pages
                    ],
                );
                if inserted.is_ok() {
                    let paper_id = self.db.last_insert_rowid();
                    if let Some(collection_id) = self.selected_collection {
                        let _ = self.db.execute(
                            "INSERT OR IGNORE INTO paper_collections (paper_id, collection_id) VALUES (?1, ?2)",
                            params![paper_id, collection_id],
                        );
                    }
                    for tag in paper
                        .tags
                        .split(',')
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                    {
                        let _ = self
                            .db
                            .execute("INSERT OR IGNORE INTO tags (name) VALUES (?1)", [tag]);
                        if let Ok(tag_id) =
                            self.db
                                .query_row("SELECT id FROM tags WHERE name=?1", [tag], |row| {
                                    row.get::<_, i64>(0)
                                })
                        {
                            let _ = self.db.execute(
                                "INSERT OR IGNORE INTO paper_tags (paper_id, tag_id) VALUES (?1, ?2)",
                                params![paper_id, tag_id],
                            );
                        }
                    }
                    imported += 1;
                }
            }
        }
        if let Err(error) = self.reload() {
            self.notice = error;
        } else {
            self.notice = if self.language == Language::Chinese {
                format!("已从 EndNote/RIS 导入 {imported} 篇文献。")
            } else {
                format!("Imported {imported} reference(s) from EndNote/RIS.")
            };
        }
    }

    pub(super) fn export_endnote_enw(&mut self, papers: &[Paper]) {
        if papers.is_empty() {
            self.notice = if self.language == Language::Chinese {
                "没有可导出的文献。"
            } else {
                "No papers to export."
            }
            .to_owned();
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("papers.enw")
            .add_filter("EndNote Tagged", &["enw"])
            .save_file()
        else {
            return;
        };
        let mut out = String::new();
        for paper in papers {
            out.push_str(&endnote_enw_for(paper));
        }
        self.notice = fs::write(&path, out)
            .map(|_| {
                if self.language == Language::Chinese {
                    format!("已导出 {} 篇 EndNote (.enw) 文献。", papers.len())
                } else {
                    format!("Exported {} EndNote (.enw) entries.", papers.len())
                }
            })
            .unwrap_or_else(|e| format!("Export failed: {e}"));
    }

    pub(super) fn export_endnote_xml(&mut self, papers: &[Paper]) {
        if papers.is_empty() {
            self.notice = if self.language == Language::Chinese {
                "没有可导出的文献。"
            } else {
                "No papers to export."
            }
            .to_owned();
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("endnote_library.xml")
            .add_filter("EndNote XML", &["xml"])
            .save_file()
        else {
            return;
        };
        let xml = endnote_xml_for_papers(papers);
        self.notice = fs::write(&path, xml)
            .map(|_| {
                if self.language == Language::Chinese {
                    format!("已导出 {} 篇 EndNote XML 文献。", papers.len())
                } else {
                    format!("Exported {} EndNote XML entries.", papers.len())
                }
            })
            .unwrap_or_else(|e| format!("Export failed: {e}"));
    }

    pub(super) fn export_word_sources_xml(&mut self, papers: &[Paper]) {
        if papers.is_empty() {
            self.notice = if self.language == Language::Chinese {
                "没有可导出的文献。"
            } else {
                "No papers to export."
            }
            .to_owned();
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("Sources.xml")
            .add_filter("Word Sources XML", &["xml"])
            .save_file()
        else {
            return;
        };
        let xml = word_sources_xml(papers);
        self.notice = fs::write(&path, xml)
            .map(|_| {
                if self.language == Language::Chinese {
                    format!(
                        "已导出 Word / WordCraft 原生 Sources.xml（{} 篇）。",
                        papers.len()
                    )
                } else {
                    format!(
                        "Exported Word / WordCraft Sources.xml ({} entries).",
                        papers.len()
                    )
                }
            })
            .unwrap_or_else(|e| format!("Export failed: {e}"));
    }
}
