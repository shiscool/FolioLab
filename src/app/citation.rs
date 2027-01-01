use super::*;

/// tasklist can be slow on managed workstations; cache its result and never
/// invoke it from the egui thread even when the citation panel is visible.
#[derive(Default)]
pub(super) struct WordStatus {
    running: bool,
    last: Option<Instant>,
    pending: Option<Receiver<bool>>,
}
impl WordStatus {
    pub fn running(&mut self, ctx: &egui::Context) -> bool {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(value) => {
                    self.running = value;
                    self.pending = None;
                    self.last = Some(Instant::now());
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.last = Some(Instant::now());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let refresh = Duration::from_secs(4);
        if self.pending.is_none() && self.last.is_none_or(|t| t.elapsed() >= refresh) {
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(is_wordcraft_gui_running());
                repaint.request_repaint();
            });
        }
        ctx.request_repaint_after(refresh);
        self.running
    }
}

impl PaperApp {
    pub(super) fn remember_recent_doc(&mut self, path: &str) {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return;
        }
        self.recent_docs
            .retain(|p| !p.eq_ignore_ascii_case(trimmed));
        self.recent_docs.insert(0, trimmed.to_owned());
        self.recent_docs.truncate(6);
        self.save_prefs();
    }

    pub(super) fn load_doc_registry(&self, doc_key: &str) -> HashMap<i64, usize> {
        let mut map = HashMap::new();
        if let Ok(mut stmt) = self
            .db
            .prepare("SELECT paper_id, ref_number FROM doc_citations WHERE doc_key=?1")
        {
            if let Ok(rows) = stmt.query_map([doc_key], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?.max(1) as usize))
            }) {
                for (pid, num) in rows.flatten() {
                    map.insert(pid, num);
                }
            }
        }
        map
    }

    pub(super) fn save_doc_registry(
        &self,
        doc_key: &str,
        registry: &HashMap<i64, usize>,
        reset_first: bool,
    ) -> rusqlite::Result<()> {
        let tx = self.db.unchecked_transaction()?;
        if reset_first {
            tx.execute("DELETE FROM doc_citations WHERE doc_key=?1", [doc_key])?;
        }
        for (paper_id, ref_num) in registry {
            if tx.execute(
                "INSERT INTO doc_citations (doc_key, paper_id, ref_number) VALUES (?1, ?2, ?3)
                 ON CONFLICT(doc_key, paper_id) DO UPDATE SET ref_number=excluded.ref_number",
                params![doc_key, paper_id, *ref_num as i64],
            )? != 1
            {
                return Err(rusqlite::Error::QueryReturnedNoRows);
            }
        }
        tx.commit()
    }

    pub(super) fn load_citation_history(&mut self) {
        self.citation_history.clear();
        if let Ok(mut stmt) = self.db.prepare(
            "SELECT doc_name, citation_text, style, superscript, created_at
             FROM citation_history ORDER BY id DESC LIMIT 12",
        ) {
            if let Ok(rows) = stmt.query_map([], |row| {
                Ok(CitationHistoryItem {
                    doc_name: row.get(0)?,
                    citation_text: row.get(1)?,
                    style: row.get(2)?,
                    superscript: row.get::<_, i64>(3)? != 0,
                    created_at: row.get(4)?,
                })
            }) {
                self.citation_history = rows.flatten().collect();
            }
        }
    }

    pub(super) fn record_citation_history(&mut self, result: &InsertResult) {
        let _ = self.db.execute(
            "INSERT INTO citation_history (doc_name, citation_text, paper_count, style, superscript)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                result.doc_name,
                result.citation_text,
                result.paper_count as i64,
                self.citation_style.display_label(),
                if self.citation_superscript { 1i64 } else { 0i64 }
            ],
        );
        self.load_citation_history();
    }

    pub(super) fn current_doc_key(&self) -> String {
        match self.target_engine {
            TargetEngine::WordCraft => {
                if self.wordcraft_target_docx.trim().is_empty() {
                    "wordcraft:default".to_owned()
                } else {
                    normalize_doc_key(Path::new(self.wordcraft_target_docx.trim()))
                }
            }
            TargetEngine::MsWord => {
                if self.wordcraft_target_docx.trim().is_empty() {
                    "msword:active".to_owned()
                } else {
                    normalize_doc_key(Path::new(self.wordcraft_target_docx.trim()))
                }
            }
        }
    }

    pub(super) fn pick_wordcraft_docx(&mut self, create_new: bool) -> Option<PathBuf> {
        let picked = if create_new {
            rfd::FileDialog::new()
                .set_title(if self.language == Language::Chinese {
                    "新建或覆盖目标 WordCraft 文档 (.docx)"
                } else {
                    "Create target WordCraft document (.docx)"
                })
                .set_file_name("paper_draft.docx")
                .add_filter("Word Document", &["docx"])
                .save_file()
        } else {
            rfd::FileDialog::new()
                .set_title(if self.language == Language::Chinese {
                    "选择已有 WordCraft / Word 文档 (.docx)"
                } else {
                    "Choose existing WordCraft / Word document (.docx)"
                })
                .add_filter("Word Document", &["docx"])
                .pick_file()
        };
        if let Some(ref path) = picked {
            let s = path.display().to_string();
            self.wordcraft_target_docx = s.clone();
            self.remember_recent_doc(&s);
        }
        picked
    }

    pub(super) fn insert_disabled_reason(&self, papers: &[Paper]) -> Option<String> {
        let is_zh = self.language == Language::Chinese;
        if self.inserting {
            return Some(if is_zh {
                "正在插入中，请稍候…".to_owned()
            } else {
                "Inserting citation…".to_owned()
            });
        }
        if papers.is_empty() {
            return Some(if is_zh {
                "请先在列表中勾选或点击至少一篇文献".to_owned()
            } else {
                "Select or check at least one paper first".to_owned()
            });
        }
        if self.target_engine == TargetEngine::WordCraft {
            let trimmed = self.wordcraft_target_docx.trim();
            if trimmed.is_empty() {
                return Some(if is_zh {
                    "请先点击「浏览」或「新建」选择目标 .docx 文档".to_owned()
                } else {
                    "Browse or create a target .docx document first".to_owned()
                });
            }
            let path = Path::new(trimmed);
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() && !parent.exists() {
                    return Some(if is_zh {
                        "目标文档所在目录不存在，请重新选择".to_owned()
                    } else {
                        "Target folder does not exist".to_owned()
                    });
                }
            }
            if !wordcraft_cli_path(&self.wordcraft_dir).exists() {
                return Some(if is_zh {
                    "未检测到 wordcraft-cli.exe，请在设置中检查目录".to_owned()
                } else {
                    "wordcraft-cli.exe not found; check Settings".to_owned()
                });
            }
        }
        None
    }

    /// Launch non-blocking citation insertion in a worker thread to prevent UI freezes and double clicks.
    pub(super) fn start_insert_citation(&mut self, papers: Vec<Paper>) {
        if let Some(reason) = self.insert_disabled_reason(&papers) {
            self.set_notice(NoticeKind::Error, reason);
            return;
        }
        self.save_prefs();
        let doc_key = self.current_doc_key();
        let existing_registry = self.load_doc_registry(&doc_key);
        let engine = self.target_engine;
        let wordcraft_dir = self.wordcraft_dir.clone();
        let target_path = PathBuf::from(self.wordcraft_target_docx.trim());
        let style = self.citation_style;
        let superscript = self.citation_superscript;
        let include_bib = self.wordcraft_include_bib;
        let bib_title = if self.language == Language::Chinese {
            "参考文献".to_owned()
        } else {
            "References".to_owned()
        };
        let opts = WordCraftOptions {
            style,
            placement: self.wordcraft_placement,
            marker: self.wordcraft_marker.clone(),
            superscript,
            include_bibliography: include_bib,
            bib_title: bib_title.clone(),
            open_if_not_running: self.wordcraft_open_after,
        };
        let ms_mode = self.ms_word_mode;

        let (tx, rx) = mpsc::channel();
        self.inserting = true;
        self.insert_rx = Some(rx);
        self.set_notice(
            NoticeKind::Info,
            if self.language == Language::Chinese {
                "正在写入引用，请稍候…"
            } else {
                "Inserting citation…"
            },
        );

        std::thread::spawn(move || {
            let res = match engine {
                TargetEngine::WordCraft => insert_into_wordcraft(
                    &wordcraft_dir,
                    &target_path,
                    &papers,
                    &existing_registry,
                    &opts,
                ),
                TargetEngine::MsWord => {
                    let target_opt =
                        (!target_path.as_os_str().is_empty()).then_some(target_path.as_path());
                    insert_into_active_ms_word(
                        &papers,
                        target_opt,
                        &existing_registry,
                        crate::word_bridge::MsWordOptions {
                            style,
                            mode: ms_mode,
                            superscript,
                            include_bibliography: include_bib,
                            bib_title: &bib_title,
                        },
                    )
                }
            };
            let _ = tx.send(res);
        });
    }

    pub(super) fn cite_in_wordcraft(&mut self, papers: &[Paper]) {
        self.target_engine = TargetEngine::WordCraft;
        self.start_insert_citation(papers.to_vec());
    }

    pub(super) fn cite_in_ms_word(&mut self, papers: &[Paper]) {
        self.target_engine = TargetEngine::MsWord;
        self.start_insert_citation(papers.to_vec());
    }
}
