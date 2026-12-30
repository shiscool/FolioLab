use super::*;

impl PaperApp {
    pub(super) fn citation_panel(
        &mut self,
        ui: &mut egui::Ui,
        p: ThemePalette,
        is_zh: bool,
        input_w: f32,
    ) {
        let mut trigger_insert_primary = false;
        let mut trigger_pick_existing_docx = false;
        let mut trigger_pick_new_docx = false;
        let mut trigger_open_docx = false;
        let mut trigger_clear_selection = false;
        let mut prefs_dirty = false;
        let mut copy_text: Option<(String, String)> = None;

        let active_targets = self.papers_for_action();

        // Mode 1: Insert Citation Configuration Panel
        egui::Frame::NONE
            .fill(p.canvas)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(RADIUS_LG))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                // Header
                ui.horizontal(|ui| {
                    let (qr, _) =
                        ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    paint_icon(ui.painter(), qr, Icon::Quote, p.primary);
                    section_header(
                        ui,
                        &p,
                        if is_zh {
                            "插入引用配置"
                        } else {
                            "Insert citation"
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if compact_button(ui, &p, if is_zh { "收起" } else { "Hide" }).clicked() {
                            self.show_details_panel = false;
                        }
                    });
                });

                ui.add_space(12.0);

                // Section A: Target Document
                section_header(
                    ui,
                    &p,
                    if is_zh {
                        "目标文档"
                    } else {
                        "Target document"
                    },
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(
                            self.target_engine == TargetEngine::WordCraft,
                            "WordCraft",
                        )
                        .clicked()
                    {
                        self.target_engine = TargetEngine::WordCraft;
                        prefs_dirty = true;
                    }
                    if ui
                        .selectable_label(
                            self.target_engine == TargetEngine::MsWord,
                            if is_zh {
                                "Word 实时光标"
                            } else {
                                "MS Word Cursor"
                            },
                        )
                        .clicked()
                    {
                        self.target_engine = TargetEngine::MsWord;
                        prefs_dirty = true;
                    }
                });
                ui.add_space(4.0);

                // Current target document name & connection status
                let target_trimmed = self.wordcraft_target_docx.trim().to_owned();
                let target_path = PathBuf::from(&target_trimmed);
                let target_name = if target_trimmed.is_empty() {
                    if is_zh {
                        "未选择目标文档"
                    } else {
                        "No document selected"
                    }
                } else {
                    target_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&target_trimmed)
                };
                let (status_label, status_color) = if self.target_engine == TargetEngine::WordCraft
                {
                    if !wordcraft_cli_path(&self.wordcraft_dir).exists() {
                        (
                            if is_zh {
                                "未找到 WordCraft"
                            } else {
                                "WordCraft missing"
                            },
                            p.error,
                        )
                    } else if target_trimmed.is_empty() {
                        (if is_zh { "待选择" } else { "Not set" }, p.warning)
                    } else if self.word_status.running(ui.ctx()) {
                        (
                            if is_zh {
                                "WordCraft 运行中"
                            } else {
                                "WordCraft open"
                            },
                            p.success,
                        )
                    } else if target_path.exists() {
                        (if is_zh { "文件就绪" } else { "Ready" }, p.success)
                    } else {
                        (
                            if is_zh {
                                "将新建文件"
                            } else {
                                "Will create"
                            },
                            p.primary,
                        )
                    }
                } else {
                    (
                        if is_zh {
                            "优先复用已打开 Word"
                        } else {
                            "Reuses open Word"
                        },
                        p.primary,
                    )
                };

                egui::Frame::NONE
                    .fill(p.surface_card)
                    .stroke(egui::Stroke::new(1.0_f32, p.hairline_soft))
                    .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(target_name)
                                        .strong()
                                        .size(TEXT_SM)
                                        .color(p.ink),
                                )
                                .truncate(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(status_label)
                                            .size(TEXT_XS)
                                            .color(status_color),
                                    );
                                },
                            );
                        });
                    });
                ui.add_space(4.0);
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.wordcraft_target_docx)
                            .desired_width(input_w - 16.0)
                            .hint_text(if is_zh {
                                "点击「浏览」或「新建」选择 .docx"
                            } else {
                                "Browse or create a .docx"
                            }),
                    )
                    .changed()
                {
                    prefs_dirty = true;
                }
                ui.horizontal(|ui| {
                    if secondary_button(ui, &p, if is_zh { "浏览" } else { "Browse" }).clicked() {
                        trigger_pick_existing_docx = true;
                    }
                    if secondary_button(ui, &p, if is_zh { "新建" } else { "New" }).clicked() {
                        trigger_pick_new_docx = true;
                    }
                    let can_open = !target_trimmed.is_empty() && target_path.exists();
                    if secondary_button_state(
                        ui,
                        &p,
                        if is_zh { "打开" } else { "Open" },
                        can_open,
                        Some(if is_zh {
                            "目标文档尚未创建"
                        } else {
                            "Document does not exist yet"
                        }),
                    )
                    .clicked()
                    {
                        trigger_open_docx = true;
                    }
                });
                if !self.recent_docs.is_empty() {
                    ui.add_space(2.0);
                    egui::ComboBox::from_id_salt("recent_docs_combo")
                        .selected_text(if is_zh {
                            "最近使用的文档…"
                        } else {
                            "Recent documents…"
                        })
                        .width(input_w - 16.0)
                        .show_ui(ui, |ui| {
                            for doc in self.recent_docs.clone() {
                                let label = Path::new(&doc)
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or(&doc)
                                    .to_owned();
                                if ui
                                    .selectable_label(self.wordcraft_target_docx == doc, label)
                                    .on_hover_text(&doc)
                                    .clicked()
                                {
                                    self.wordcraft_target_docx = doc;
                                    prefs_dirty = true;
                                }
                            }
                        });
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                // Section B: Selected Papers
                ui.horizontal(|ui| {
                    section_header(
                        ui,
                        &p,
                        if is_zh { "已选文献" } else { "Selected" },
                    );
                    if !active_targets.is_empty() {
                        ui.label(
                            egui::RichText::new(active_targets.len().to_string())
                                .size(TEXT_XS)
                                .color(p.primary),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let has_sel = !self.selected_ids.is_empty() || self.selected.is_some();
                        if secondary_button_state(
                            ui,
                            &p,
                            if is_zh { "清空选择" } else { "Clear" },
                            has_sel,
                            Some(if is_zh {
                                "当前没有已选文献"
                            } else {
                                "Nothing selected"
                            }),
                        )
                        .clicked()
                        {
                            trigger_clear_selection = true;
                        }
                    });
                });
                ui.add_space(4.0);
                if active_targets.is_empty() {
                    ui.label(
                        egui::RichText::new(if is_zh {
                            "请在中间列表中勾选或点击需要引用的文献。"
                        } else {
                            "Check or click papers in the list to cite."
                        })
                        .size(TEXT_SM)
                        .color(p.muted_soft),
                    );
                } else {
                    egui::Frame::NONE
                        .fill(p.surface_card)
                        .stroke(egui::Stroke::new(1.0_f32, p.hairline_soft))
                        .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            for (idx, paper) in active_targets.iter().take(4).enumerate() {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!(
                                            "{}. {}",
                                            idx + 1,
                                            paper.title
                                        ))
                                        .size(TEXT_SM)
                                        .color(p.body),
                                    )
                                    .truncate(),
                                );
                            }
                            if active_targets.len() > 4 {
                                ui.label(
                                    egui::RichText::new(if is_zh {
                                        format!("… 等共 {} 篇", active_targets.len())
                                    } else {
                                        format!("… and {} more", active_targets.len() - 4)
                                    })
                                    .size(TEXT_XS)
                                    .color(p.muted),
                                );
                            }
                        });
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                // Section C: Citation Format & Live Preview
                section_header(
                    ui,
                    &p,
                    if is_zh {
                        "引用格式与预览"
                    } else {
                        "Format & preview"
                    },
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(if is_zh { "格式" } else { "Style" })
                            .size(TEXT_SM)
                            .color(p.muted),
                    );
                    let prev_style = self.citation_style;
                    egui::ComboBox::from_id_salt("citation_style_combo")
                        .selected_text(self.citation_style.display_label())
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for style in CitationStyle::ALL {
                                ui.selectable_value(
                                    &mut self.citation_style,
                                    style,
                                    style.display_label(),
                                );
                            }
                        });
                    if self.citation_style != prev_style {
                        prefs_dirty = true;
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(if is_zh { "样式" } else { "Script" })
                            .size(TEXT_SM)
                            .color(p.muted),
                    );
                    if ui
                        .selectable_label(
                            !self.citation_superscript,
                            if is_zh { "非上标 [1]" } else { "Normal [1]" },
                        )
                        .clicked()
                    {
                        self.citation_superscript = false;
                        prefs_dirty = true;
                    }
                    if ui
                        .selectable_label(
                            self.citation_superscript,
                            if is_zh { "上标 ^[1]" } else { "Superscript" },
                        )
                        .clicked()
                    {
                        self.citation_superscript = true;
                        prefs_dirty = true;
                    }
                });
                if self.target_engine == TargetEngine::WordCraft {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(if is_zh { "位置" } else { "Place" })
                                .size(TEXT_SM)
                                .color(p.muted),
                        );
                        egui::ComboBox::from_id_salt("wc_placement_combo")
                            .selected_text(match self.wordcraft_placement {
                                WordCraftPlacement::BeforeBibliography => {
                                    if is_zh {
                                        "正文末尾"
                                    } else {
                                        "Before bibliography"
                                    }
                                }
                                WordCraftPlacement::ReplaceMarker => {
                                    if is_zh {
                                        "替换正文占位符"
                                    } else {
                                        "Replace body marker"
                                    }
                                }
                            })
                            .width(165.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.wordcraft_placement,
                                    WordCraftPlacement::BeforeBibliography,
                                    if is_zh {
                                        "正文末尾"
                                    } else {
                                        "Before bibliography"
                                    },
                                );
                                ui.selectable_value(
                                    &mut self.wordcraft_placement,
                                    WordCraftPlacement::ReplaceMarker,
                                    if is_zh {
                                        "替换正文占位符"
                                    } else {
                                        "Replace body marker"
                                    },
                                );
                            });
                    });
                    if self.wordcraft_placement == WordCraftPlacement::ReplaceMarker {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(if is_zh { "占位符" } else { "Marker" })
                                    .size(TEXT_SM)
                                    .color(p.muted),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.wordcraft_marker)
                                    .desired_width(130.0)
                                    .hint_text("{{cite}} / [3]"),
                            );
                        });
                    }
                }
                ui.checkbox(
                    &mut self.wordcraft_include_bib,
                    if is_zh {
                        "自动维护文末参考文献表"
                    } else {
                        "Maintain bibliography"
                    },
                );
                if self.target_engine == TargetEngine::WordCraft {
                    ui.checkbox(
                        &mut self.wordcraft_open_after,
                        if is_zh {
                            "未打开时自动启动 WordCraft"
                        } else {
                            "Launch WordCraft if not open"
                        },
                    );
                }

                // Live WYSIWYG Preview
                ui.add_space(6.0);
                let doc_key = self.current_doc_key();
                let existing_reg = self.load_doc_registry(&doc_key);
                let preview_plan =
                    plan_citations(&existing_reg, &active_targets, self.citation_style);
                ui.label(
                    egui::RichText::new(if is_zh {
                        "实时正文效果预览"
                    } else {
                        "Live Preview"
                    })
                    .size(TEXT_XS)
                    .color(p.muted),
                );
                citation_preview_box(
                    ui,
                    &p,
                    &preview_plan.in_text,
                    self.citation_superscript,
                    is_zh,
                );

                ui.add_space(10.0);

                // Section D: Primary Action Button ("插入引用")
                let disabled_reason = self.insert_disabled_reason(&active_targets);
                let can_insert = disabled_reason.is_none();
                let btn_text = if self.inserting {
                    if is_zh {
                        "正在插入…"
                    } else {
                        "Inserting…"
                    }
                } else if is_zh {
                    "插入引用"
                } else {
                    "Insert Citation"
                };
                if primary_button_state(
                    ui,
                    &p,
                    btn_text,
                    can_insert,
                    disabled_reason.as_deref(),
                    Some(input_w - 16.0),
                )
                .clicked()
                {
                    trigger_insert_primary = true;
                }

                ui.add_space(6.0);
                let has_papers = !active_targets.is_empty();
                let no_paper_tip = if is_zh {
                    "请先选择至少一篇文献"
                } else {
                    "Select at least one paper first"
                };
                ui.horizontal_wrapped(|ui| {
                    if secondary_button_state(
                        ui,
                        &p,
                        if is_zh {
                            "复制 EndNote 标记"
                        } else {
                            "Copy EndNote"
                        },
                        has_papers,
                        Some(no_paper_tip),
                    )
                    .clicked()
                    {
                        let txt = active_targets
                            .iter()
                            .map(endnote_temp_citation)
                            .collect::<Vec<_>>()
                            .join(" ");
                        copy_text = Some((
                            txt.clone(),
                            if is_zh {
                                format!("已复制 EndNote 标记：{txt}")
                            } else {
                                format!("Copied EndNote tag: {txt}")
                            },
                        ));
                    }
                    if secondary_button_state(
                        ui,
                        &p,
                        if is_zh {
                            "复制参考文献"
                        } else {
                            "Copy Ref"
                        },
                        has_papers,
                        Some(no_paper_tip),
                    )
                    .clicked()
                    {
                        let txt = active_targets
                            .iter()
                            .map(|paper| format_reference(paper, self.citation_style))
                            .collect::<Vec<_>>()
                            .join("\n");
                        copy_text = Some((
                            txt,
                            if is_zh {
                                format!(
                                    "已复制 {} 条 {} 参考文献。",
                                    active_targets.len(),
                                    self.citation_style.display_label()
                                )
                            } else {
                                format!(
                                    "Copied {} {} reference(s).",
                                    active_targets.len(),
                                    self.citation_style.display_label()
                                )
                            },
                        ));
                    }
                });
            });

        self.citation_history_ui(ui, p, is_zh);
        if prefs_dirty {
            self.save_prefs();
        }
        if trigger_clear_selection {
            self.selected_ids.clear();
            if let Err(e) = self.select_for_edit(None) {
                self.set_notice(NoticeKind::Error, e);
            }
        }
        if let Some((txt, msg)) = copy_text {
            ui.ctx().copy_text(txt);
            self.set_notice(NoticeKind::Success, msg);
        }
        if trigger_pick_existing_docx {
            let _ = self.pick_wordcraft_docx(false);
        }
        if trigger_pick_new_docx {
            let _ = self.pick_wordcraft_docx(true);
        }
        if trigger_open_docx {
            if self.wordcraft_target_docx.trim().is_empty() {
                self.set_notice(
                    NoticeKind::Error,
                    if is_zh {
                        "请先选择目标 .docx 文档。"
                    } else {
                        "Pick a target .docx first."
                    },
                );
            } else {
                match open_in_wordcraft(
                    &self.wordcraft_dir,
                    Path::new(self.wordcraft_target_docx.trim()),
                ) {
                    Ok(msg) => self.set_notice(NoticeKind::Success, msg),
                    Err(err) => self.set_notice(NoticeKind::Error, err),
                }
            }
        }
        if trigger_insert_primary {
            let targets = self.papers_for_action();
            self.start_insert_citation(targets);
        }
    }

    pub(super) fn citation_history_ui(&mut self, ui: &mut egui::Ui, p: ThemePalette, is_zh: bool) {
        // Citation Insertion History
        if !self.citation_history.is_empty() {
            ui.add_space(10.0);
            egui::Frame::NONE
                .fill(p.canvas)
                .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.collapsing(
                        egui::RichText::new(if is_zh {
                            format!("插入历史（{}）", self.citation_history.len())
                        } else {
                            format!("Insertion History ({})", self.citation_history.len())
                        })
                        .size(TEXT_SM)
                        .color(p.muted),
                        |ui| {
                            for item in &self.citation_history {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(&item.citation_text)
                                            .strong()
                                            .size(TEXT_SM)
                                            .color(p.primary),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(format!(
                                                "{} · {} ({})",
                                                item.doc_name,
                                                item.style,
                                                if item.superscript {
                                                    if is_zh {
                                                        "上标"
                                                    } else {
                                                        "sup"
                                                    }
                                                } else if is_zh {
                                                    "普通"
                                                } else {
                                                    "norm"
                                                }
                                            ))
                                            .size(TEXT_XS)
                                            .color(p.muted),
                                        )
                                        .truncate(),
                                    );
                                });
                                ui.label(
                                    egui::RichText::new(&item.created_at)
                                        .size(TEXT_XS)
                                        .color(p.muted_soft),
                                );
                            }
                        },
                    );
                });
        }
    }
}
