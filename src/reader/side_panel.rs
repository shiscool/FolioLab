use super::*;

fn quoted_snippet(annotation: &PdfAnnotation) -> String {
    let text = if annotation.selected_text.trim().is_empty() {
        &annotation.comment
    } else {
        &annotation.selected_text
    };
    let mut chars = text
        .trim()
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c });
    let mut snippet: String = chars.by_ref().take(14).collect();
    if chars.next().is_some() {
        snippet.push('…');
    }
    snippet
}

impl ReaderState {
    pub(super) fn side_panel(
        &mut self,
        ctx: &egui::Context,
        p: &ThemePalette,
        is_zh: bool,
        data: &ReaderContent<'_>,
        action: &mut ReaderAction,
    ) {
        let in_group = self.group_id.is_some();
        let ReaderContent {
            identity,
            annotations,
            chat_messages,
            online_members,
            ..
        } = *data;
        // Right sidebar: Annotations & Co-Reading Chatroom
        egui::SidePanel::right("reader_right")
            .resizable(true)
            .default_width(340.0)
            .min_width(280.0)
            .max_width(440.0)
            .frame(
                egui::Frame::NONE
                    .fill(p.sidebar)
                    .inner_margin(egui::Margin::symmetric(12, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(
                            self.right_tab == ReaderRightTab::Annotations,
                            if is_zh {
                                format!("批注 ({})", annotations.len())
                            } else {
                                format!("Notes ({})", annotations.len())
                            },
                        )
                        .clicked()
                    {
                        self.right_tab = ReaderRightTab::Annotations;
                    }
                    if ui
                        .selectable_label(
                            self.right_tab == ReaderRightTab::Translate,
                            if is_zh { "翻译" } else { "Translate" },
                        )
                        .clicked()
                    {
                        self.right_tab = ReaderRightTab::Translate;
                    }
                    if ui
                        .selectable_label(
                            self.right_tab == ReaderRightTab::AskAi,
                            "AI",
                        )
                        .clicked()
                    {
                        self.right_tab = ReaderRightTab::AskAi;
                    }
                    if in_group
                        && ui
                            .selectable_label(
                                self.right_tab == ReaderRightTab::Chat,
                                if is_zh {
                                    format!("共读聊天室 ({})", chat_messages.len())
                                } else {
                                    format!("Chat ({})", chat_messages.len())
                                },
                            )
                            .clicked()
                        {
                            self.right_tab = ReaderRightTab::Chat;
                        }
                    if self.right_tab == ReaderRightTab::AskAi && ui.available_width() > 26. {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::icons::icon_button(ui, crate::icons::Icon::Clock, p.muted, p.surface_card, None, 24.)
                                .on_hover_text(if is_zh { "AI 历史记录" } else { "AI history" }).clicked() {
                                action.show_ai_history = true;
                            }
                        });
                    }
                });
                ui.separator();

                match self.right_tab {
                    ReaderRightTab::Annotations => {
                        if in_group {
                            let mut authors=std::collections::BTreeMap::new();
                            for ann in annotations {
                                if ann.author_id!=identity.user_id{authors.insert(ann.author_id.clone(),ann.author_name.clone());}
                            }
                            let mine=if is_zh{"仅看我的批注"}else{"Only mine"};
                            let all=if is_zh{"显示全部批注"}else{"Everyone"};
                            let label=match self.author_filter.as_ref(){
                                Some(id) if id==&identity.user_id=>mine,
                                Some(id)=>authors.get(id).map_or(all,String::as_str),
                                None=>all,
                            };
                            egui::ComboBox::from_id_salt("notes_by_author").selected_text(label).show_ui(ui,|ui|{
                                ui.selectable_value(&mut self.author_filter,None,all);
                                ui.selectable_value(&mut self.author_filter,Some(identity.user_id.clone()),mine);
                                for (id,name) in authors{ui.selectable_value(&mut self.author_filter,Some(id),name);}
                            });
                        }
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            let filtered: Vec<&PdfAnnotation> = annotations
                                .iter()
                                .filter(|a| {
                                    a.deleted_at.is_none()
                                        && self.author_filter.as_ref().is_none_or(|id|id==&a.author_id)
                                })
                                .collect();
                            if filtered.is_empty() {
                                ui.label(
                                    egui::RichText::new(if is_zh {
                                        "在左侧 PDF 页面上拖动即可创建高亮、下划线或批注。"
                                    } else {
                                        "Drag on the PDF page to add highlights, underlines, or notes."
                                    })
                                    .size(12.0)
                                    .color(p.muted),
                                );
                            }
                            let mut last_page=None;
                            for ann in filtered {
                                if last_page != Some(ann.page_index) {
                                    section_header(ui,p,&format!("p.{}",ann.page_index+1));
                                    last_page=Some(ann.page_index);
                                }
                                let is_sel =
                                    self.selected_annotation_id.as_deref() == Some(&ann.id);
                                let can_delete =
                                    ann.author_id == identity.user_id || data.can_moderate;
                                let card_frame = egui::Frame::NONE
                                    .fill(if is_sel { p.primary_tint } else { p.surface_input })
                                    .stroke(egui::Stroke::new(
                                        1.0_f32,
                                        if is_sel { p.primary } else { p.hairline_soft },
                                    ))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if can_delete
                                                        && ui.small_button("×").on_hover_text("Delete").clicked()
                                                    {
                                                        action.delete_annotation_id =
                                                            Some(ann.id.clone());
                                                    }
                                                    if ui
                                                        .small_button(if is_zh {
                                                            "跳转"
                                                        } else {
                                                            "Go"
                                                        })
                                                        .clicked()
                                                    {
                                                        self.go_to(ann.page_index, Some(ann.id.clone()));
                                                    }
                                                    if ann.author_id == identity.user_id
                                                        && ui
                                                            .small_button(if is_zh {
                                                                "编辑"
                                                            } else {
                                                                "Edit"
                                                            })
                                                            .clicked()
                                                    {
                                                        self.edit = Some(ann.clone());
                                                    }
                                                    if in_group
                                                        && ui
                                                            .small_button(if is_zh {
                                                                "讨论"
                                                            } else {
                                                                "Chat"
                                                            })
                                                            .clicked()
                                                    {
                                                        self.right_tab = ReaderRightTab::Chat;
                                                        self.chat_ref_page = Some(ann.page_index);
                                                        self.chat_ref_ann_id =
                                                            Some(ann.id.clone());
                                                    }
                                                    ui.with_layout(
                                                        egui::Layout::left_to_right(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            let (dot, _) = ui.allocate_exact_size(
                                                                egui::vec2(10.0, 10.0),
                                                                egui::Sense::hover(),
                                                            );
                                                            ui.painter().circle_filled(
                                                                dot.center(),
                                                                4.0,
                                                                hex_to_color32(
                                                                    if in_group {
                                                                        &ann.author_color
                                                                    } else {
                                                                        &ann.color
                                                                    },
                                                                    255,
                                                                ),
                                                            );
                                                            ui.add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(format!(
                                                                        "p.{} · {}",
                                                                        ann.page_index + 1,
                                                                        ann.author_name
                                                                    ))
                                                                    .strong()
                                                                    .size(11.5)
                                                                    .color(p.ink),
                                                                )
                                                                .truncate(),
                                                            );
                                                        },
                                                    );
                                                },
                                            );
                                        });
                                        if !ann.selected_text.is_empty() {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "“{}”",
                                                    ann.selected_text
                                                ))
                                                .size(11.5)
                                                .color(p.muted),
                                            );
                                        }
                                        if !ann.comment.is_empty() {
                                            ui.label(
                                                egui::RichText::new(&ann.comment)
                                                    .size(12.5)
                                                    .color(p.body),
                                            );
                                        }
                                    });
                                let card_resp = ui.interact(
                                    card_frame.response.rect,
                                    ui.id().with(("ann_card_ctx", &ann.id)),
                                    egui::Sense::click(),
                                );
                                if card_resp.clicked() {
                                    self.selected_annotation_id = Some(ann.id.clone());
                                }
                                card_resp.context_menu(|ui| {
                                    if ui.button(if is_zh { "跳转到该处" } else { "Jump to page" }).clicked() {
                                        self.go_to(ann.page_index, Some(ann.id.clone()));
                                        ui.close_menu();
                                    }
                                    if ann.author_id == identity.user_id
                                        && ui.button(if is_zh { "编辑批注" } else { "Edit" }).clicked()
                                    {
                                        self.edit = Some(ann.clone());
                                        ui.close_menu();
                                    }
                                    if can_delete
                                        && ui
                                            .button(if is_zh {
                                                "删除批注    (Delete)"
                                            } else {
                                                "Delete    (Delete)"
                                            })
                                            .clicked()
                                    {
                                        action.delete_annotation_id = Some(ann.id.clone());
                                        ui.close_menu();
                                    }
                                });
                                ui.add_space(5.0);
                            }
                        });
                    }
                    ReaderRightTab::Translate => {
                        // Engine & split-screen toggle controls (click 左右/上下 again to collapse)
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(5.0, 4.0);
                            if ui
                                .selectable_label(
                                    data.prefs.translate_engine == TranslateEngine::Google,
                                    "Google",
                                )
                                .clicked()
                            {
                                action.set_translate_engine = Some(TranslateEngine::Google);
                            }
                            if ui
                                .selectable_label(
                                    data.prefs.translate_engine == TranslateEngine::Ai,
                                    "AI",
                                )
                                .clicked()
                            {
                                action.set_translate_engine = Some(TranslateEngine::Ai);
                            }
                            ui.separator();
                            let is_lr = self.show_bilingual_split
                                && data.prefs.translate_split == TranslateSplitLayout::SideBySide;
                            if ui
                                .selectable_label(is_lr, if is_zh { "左右" } else { "L/R" })
                                .on_hover_text(if is_zh {
                                    "点击展开左右双语对照，再点一次收起"
                                } else {
                                    "Toggle side-by-side split"
                                })
                                .clicked()
                            {
                                if is_lr {
                                    self.show_bilingual_split = false;
                                } else {
                                    action.set_translate_split =
                                        Some(TranslateSplitLayout::SideBySide);
                                    self.show_bilingual_split = true;
                                }
                            }
                            let is_tb = self.show_bilingual_split
                                && data.prefs.translate_split == TranslateSplitLayout::TopBottom;
                            if ui
                                .selectable_label(is_tb, if is_zh { "上下" } else { "T/B" })
                                .on_hover_text(if is_zh {
                                    "点击展开上下双语对照，再点一次收起"
                                } else {
                                    "Toggle top-bottom split"
                                })
                                .clicked()
                            {
                                if is_tb {
                                    self.show_bilingual_split = false;
                                } else {
                                    action.set_translate_split =
                                        Some(TranslateSplitLayout::TopBottom);
                                    self.show_bilingual_split = true;
                                }
                            }
                            if ui
                                .small_button(if is_zh { "设置" } else { "Prefs" })
                                .clicked()
                            {
                                action.open_reader_settings = true;
                            }
                        });
                        ui.add_space(6.0);

                        // Full-document / current-page translation actions
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 5.0);
                            if primary_button_state(
                                ui,
                                p,
                                &if is_zh {
                                    format!("翻译第 {} 页", self.current_page + 1)
                                } else {
                                    format!("Page {}", self.current_page + 1)
                                },
                                !data.translate_busy,
                                None,
                                None,
                            )
                            .clicked()
                            {
                                action.translate_current_page = true;
                            }
                            if secondary_button_state(
                                ui,
                                p,
                                &if is_zh {
                                    format!("全文翻译 ({} 页)", self.page_count.max(1))
                                } else {
                                    format!("Full doc ({}p)", self.page_count.max(1))
                                },
                                !data.translate_busy && self.page_count > 0,
                                None,
                            )
                            .clicked()
                            {
                                action.translate_full_doc = true;
                            }
                        });
                        if data.translate_busy {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    egui::RichText::new(
                                        data.translate_status
                                            .as_deref()
                                            .unwrap_or("正在翻译中…"),
                                    )
                                    .size(11.5)
                                    .color(p.ink),
                                );
                                if ui
                                    .small_button(if is_zh { "停止" } else { "Stop" })
                                    .clicked()
                                {
                                    action.cancel_translate_job = true;
                                }
                            });
                        } else if data.ai_busy && data.selection_result.trim().is_empty() {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    egui::RichText::new("正在翻译选中内容…")
                                        .size(11.5)
                                        .color(p.ink),
                                );
                                if ui
                                    .small_button(if is_zh { "停止" } else { "Stop" })
                                    .clicked()
                                {
                                    action.cancel_ai_job = true;
                                }
                            });
                        }

                        ui.add_space(6.0);
                        ui.separator();

                        egui::ScrollArea::vertical()
                            .id_salt("reader_translate_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                // 1. Selection translation / AI explanation card
                                if !data.selection_result.trim().is_empty()
                                    || !data.selection_source.trim().is_empty()
                                {
                                    ui.horizontal(|ui| {
                                        section_header(
                                            ui,
                                            p,
                                            if data.selection_is_translate {
                                                if is_zh { "划词译文" } else { "TRANSLATION" }
                                            } else if is_zh {
                                                "AI 解释"
                                            } else {
                                                "AI EXPLANATION"
                                            },
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .small_button(if is_zh { "清空" } else { "Clear" })
                                                    .clicked()
                                                {
                                                    action.clear_translation = true;
                                                }
                                                if !data.selection_result.trim().is_empty()
                                                    && ui
                                                        .small_button(if is_zh { "复制" } else { "Copy" })
                                                        .clicked()
                                                {
                                                    ctx.copy_text(data.selection_result.to_owned());
                                                }
                                            },
                                        );
                                    });
                                    ui.add_space(4.0);
                                    egui::Frame::NONE
                                        .fill(p.surface_input)
                                        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                                        .corner_radius(egui::CornerRadius::same(9))
                                        .inner_margin(egui::Margin::same(10))
                                        .show(ui, |ui| {
                                            ui.set_width((ui.available_width() - 4.0).max(150.0));
                                            if !data.selection_source.trim().is_empty() {
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(format!(
                                                            "“{}”",
                                                            data.selection_source.trim()
                                                        ))
                                                        .size(11.5)
                                                        .color(p.muted),
                                                    )
                                                    .wrap(),
                                                );
                                                ui.add_space(6.0);
                                                ui.separator();
                                                ui.add_space(6.0);
                                            }
                                            if !data.selection_is_translate && !data.selection_result.trim().is_empty() {
                                                if let Some(mark)=self.explained.as_ref().filter(|m|
                                                    m.page<self.page_count && m.excerpt==data.selection_source) {
                                                    let label=if is_zh {"原选区"}else{"Selection"};
                                                    if ui.link(egui::RichText::new(format!("{label} [p.{}]",mark.page+1))
                                                        .size(12.).underline().color(p.primary_active)).clicked() {
                                                        self.show_source(mark.clone());
                                                    }
                                                }
                                            }
                                            if data.selection_result.trim().is_empty() && data.ai_busy {
                                                ui.label(
                                                    egui::RichText::new("正在获取译文…")
                                                        .size(12.0)
                                                        .color(p.muted),
                                                );
                                            } else {
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(data.selection_result)
                                                            .size(13.0)
                                                            .color(p.ink),
                                                    )
                                                    .wrap()
                                                    .selectable(true),
                                                );
                                            }
                                        });
                                    ui.add_space(10.0);
                                } else {
                                    ui.add_space(6.0);
                                    ui.label(
                                        egui::RichText::new(if is_zh {
                                            "在左侧 PDF 中划词后点「翻译」或按 Ctrl+T，结果会直接显示在这里（不再弹窗）；也可以点上方按钮进行当页或全文双语对照翻译。"
                                        } else {
                                            "Select text and press Translate (Ctrl+T) to view translations here without popups, or use page/full-document bilingual translation above."
                                        })
                                        .size(12.0)
                                        .color(p.muted),
                                    );
                                    ui.add_space(8.0);
                                }

                                // 2. Current page full translation preview in sidebar
                                if let Some(page_tr) = data
                                    .page_translations
                                    .and_then(|m| m.get(&self.current_page))
                                {
                                    let page_text = &page_tr.plain_text;
                                    ui.horizontal(|ui| {
                                        section_header(
                                            ui,
                                            p,
                                            &if is_zh {
                                                format!("第 {} 页整页译文", self.current_page + 1)
                                            } else {
                                                format!("PAGE {} TRANSLATION", self.current_page + 1)
                                            },
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .small_button(if is_zh { "复制" } else { "Copy" })
                                                    .clicked()
                                                {
                                                    ctx.copy_text(page_text.clone());
                                                }
                                            },
                                        );
                                    });
                                    ui.add_space(4.0);
                                    egui::Frame::NONE
                                        .fill(p.surface_input)
                                        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                                        .corner_radius(egui::CornerRadius::same(9))
                                        .inner_margin(egui::Margin::same(10))
                                        .show(ui, |ui| {
                                            ui.set_width((ui.available_width() - 4.0).max(150.0));
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(page_text)
                                                        .size(12.5)
                                                        .color(p.ink),
                                                )
                                                .wrap()
                                                .selectable(true),
                                            );
                                        });
                                }
                            });
                    }
                    ReaderRightTab::AskAi => {
                        if !data.ai_ready {
                            ui.add_space(6.0);
                            egui::Frame::NONE
                                .fill(p.primary_tint)
                                .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                                .corner_radius(egui::CornerRadius::same(10))
                                .inner_margin(egui::Margin::same(12))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(if is_zh {
                                            "尚未配置 AI API，请先填写接口地址、模型与 Key。"
                                        } else {
                                            "Configure your AI API in Settings first."
                                        })
                                        .size(12.0)
                                        .color(p.ink),
                                    );
                                    ui.add_space(6.0);
                                    if primary_button_state(
                                        ui,
                                        p,
                                        if is_zh { "配置 AI API" } else { "Configure AI" },
                                        true,
                                        None,
                                        None,
                                    )
                                    .clicked()
                                    {
                                        action.open_ai_settings = true;
                                    }
                                });
                        }

                        // Fig 5 Antigravity-style floating rounded AI composer pinned at bottom
                        egui::TopBottomPanel::bottom("reader_ai_input")
                            .show_separator_line(false)
                            .frame(
                                egui::Frame::NONE
                                    .fill(egui::Color32::TRANSPARENT)
                                    .inner_margin(egui::Margin {
                                        left: 2,
                                        right: 2,
                                        top: 6,
                                        bottom: 4,
                                    }),
                            )
                            .show_inside(ui, |ui| {
                                let target=serde_json::json!([data.identity.user_id,data.ai_endpoint]).to_string();
                                if target!=self.ai_scope_target{self.ai_scope_target=target;self.ai_scope=Default::default();}
                                self.ai_scope.controls(ui,data.ai_endpoint,is_zh);
                                let mut clear_quote = false;
                                let mut composer_send = false;
                                let card = egui::Frame::NONE
                                    .fill(p.surface_input)
                                    .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                                    .corner_radius(egui::CornerRadius::same(16))
                                    .inner_margin(egui::Margin::symmetric(12, 10))
                                    .show(ui, |ui| {
                                        if let Some((q_page, q_text)) = &self.ai_quote {
                                            let preview: String = q_text.chars().take(72).collect();
                                            let preview = if q_text.chars().count() > 72 {
                                                format!("{preview}…")
                                            } else {
                                                preview
                                            };
                                            egui::Frame::NONE
                                                .fill(p.primary_tint)
                                                .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                                                .corner_radius(egui::CornerRadius::same(8))
                                                .inner_margin(egui::Margin::symmetric(8, 4))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                if ui.small_button("×").clicked() {
                                                                    clear_quote = true;
                                                                }
                                                                ui.with_layout(
                                                                    egui::Layout::left_to_right(
                                                                        egui::Align::Center,
                                                                    ),
                                                                    |ui| {
                                                                        ui.add(
                                                                            egui::Label::new(
                                                                                egui::RichText::new(
                                                                                    format!(
                                                                                        "p.{} · “{}”",
                                                                                        q_page + 1,
                                                                                        preview
                                                                                    ),
                                                                                )
                                                                                .size(11.0)
                                                                                .color(p.ink),
                                                                            )
                                                                            .truncate(),
                                                                        );
                                                                    },
                                                                );
                                                            },
                                                        );
                                                    });
                                                });
                                            ui.add_space(6.0);
                                        }
                                        let resp = ui.add_enabled(
                                            data.ai_ready && !data.ai_busy,
                                            egui::TextEdit::multiline(&mut self.ai_draft)
                                                .frame(false)
                                                .desired_rows(2)
                                                .desired_width(ui.available_width())
                                                .hint_text(if self.ai_quote.is_some() {
                                                    if is_zh {
                                                        "针对引用提问（Ctrl+Enter 发送）…"
                                                    } else {
                                                        "Ask about the quote (Ctrl+Enter)…"
                                                    }
                                                } else if is_zh {
                                                    "描述任务或提出问题…"
                                                } else {
                                                    "Ask anything about this paper…"
                                                }),
                                        );
                                        if self.focus_ai_input {
                                            resp.request_focus();
                                            self.focus_ai_input = false;
                                        }
                                        if resp.has_focus()
                                            && ui.input(|i| {
                                                i.modifiers.ctrl && i.key_pressed(egui::Key::Enter)
                                            })
                                        {
                                            composer_send = true;
                                        }
                                        ui.add_space(6.0);
                                        // Bottom bar inside composer: [+] [✦ Model ⌄] ... [↑]
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            ui.menu_button(
                                                egui::RichText::new("+")
                                                    .size(15.0)
                                                    .strong()
                                                    .color(p.muted),
                                                |ui| {
                                                    for (label, prompt) in [
                                                        (
                                                            if is_zh { "总结全文" } else { "Summarize" },
                                                            "请总结这篇论文的研究问题、核心方法和主要实验结论。",
                                                        ),
                                                        (
                                                            if is_zh { "解读方法" } else { "Methods" },
                                                            "请结合整篇论文详细解读方法与关键创新点。",
                                                        ),
                                                        (
                                                            if is_zh { "结合批注提问" } else { "Use notes" },
                                                            "请结合我在这篇论文上做的批注，帮我梳理重点和待解决的疑问。",
                                                        ),
                                                    ] {
                                                        if ui
                                                            .add_enabled(
                                                                data.ai_ready && !data.ai_busy,
                                                                egui::Button::new(label),
                                                            )
                                                            .clicked()
                                                        {
                                                            action.ask_ai_question =
                                                                Some(prompt.to_owned());
                                                            ui.close_menu();
                                                        }
                                                    }
                                                    ui.separator();
                                                    if ui.button(if is_zh { "AI 历史记录" } else { "AI history" }).clicked() {
                                                        action.show_ai_history = true;
                                                        ui.close_menu();
                                                    }
                                                    if !data.ai_messages.is_empty()
                                                        && ui
                                                            .button(if is_zh {
                                                                "清空对话"
                                                            } else {
                                                                "Clear chat"
                                                            })
                                                            .clicked()
                                                    {
                                                        action.clear_ai_chat = true;
                                                        ui.close_menu();
                                                    }
                                                    if ui
                                                        .button(if is_zh {
                                                            "AI 与模型设置…"
                                                        } else {
                                                            "AI Settings…"
                                                        })
                                                        .clicked()
                                                    {
                                                        action.open_ai_settings = true;
                                                        ui.close_menu();
                                                    }
                                                },
                                            );
                                            let pill_max = (ui.available_width() - 38.0).max(96.0);
                                            let trig = crate::theme::model_pill_button(
                                                ui,
                                                p,
                                                data.ai_model,
                                                data.ai_reasoning_effort,
                                                pill_max,
                                                is_zh,
                                            );
                                            let trig_rect = trig.rect;
                                            let mut opened_now = false;
                                            if trig.clicked() {
                                                self.model_picker_open = !self.model_picker_open;
                                                if self.model_picker_open {
                                                    self.model_search.clear();
                                                    opened_now = true;
                                                }
                                            }
                                            let ev = crate::theme::searchable_model_popup(
                                                ctx,
                                                p,
                                                egui::Id::new("reader_ask_ai_model_picker"),
                                                trig_rect,
                                                &mut self.model_picker_open,
                                                opened_now,
                                                opened_now,
                                                &mut self.model_search,
                                                data.ai_model,
                                                data.ai_models,
                                                data.ai_reasoning_effort,
                                                true,
                                                is_zh,
                                            );
                                            if let Some(picked) = ev.selected {
                                                action.select_ai_model = Some(picked);
                                            }
                                            if let Some(eff) = ev.reasoning_effort {
                                                action.select_reasoning_effort = Some(eff);
                                            }
                                            if ev.refresh {
                                                action.refresh_ai_models = true;
                                            }
                                            if ev.open_manage {
                                                action.open_ai_settings = true;
                                            }

                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    let can_send = data.ai_ready
                                                        && !data.ai_busy
                                                        && (!self.ai_draft.trim().is_empty()
                                                            || self.ai_quote.is_some());
                                                    let (srect, sresp) = ui.allocate_exact_size(
                                                        egui::vec2(28.0, 28.0),
                                                        if can_send {
                                                            egui::Sense::click()
                                                        } else {
                                                            egui::Sense::hover()
                                                        },
                                                    );
                                                    let bg = if can_send {
                                                        if sresp.hovered() {
                                                            p.primary_hover
                                                        } else {
                                                            p.ink
                                                        }
                                                    } else {
                                                        p.disabled_bg
                                                    };
                                                    let fg = if can_send {
                                                        if data.dark_mode {
                                                            p.canvas
                                                        } else {
                                                            egui::Color32::WHITE
                                                        }
                                                    } else {
                                                        p.disabled_fg
                                                    };
                                                    ui.painter().circle_filled(
                                                        srect.center(),
                                                        14.0,
                                                        bg,
                                                    );
                                                    let c = srect.center();
                                                    let st = egui::Stroke::new(1.8_f32, fg);
                                                    ui.painter().line_segment(
                                                        [egui::pos2(c.x, c.y + 4.5), egui::pos2(c.x, c.y - 4.5)],
                                                        st,
                                                    );
                                                    ui.painter().line_segment(
                                                        [egui::pos2(c.x - 3.8, c.y - 0.8), egui::pos2(c.x, c.y - 4.5)],
                                                        st,
                                                    );
                                                    ui.painter().line_segment(
                                                        [egui::pos2(c.x + 3.8, c.y - 0.8), egui::pos2(c.x, c.y - 4.5)],
                                                        st,
                                                    );
                                                    if sresp.clicked() && can_send {
                                                        composer_send = true;
                                                    }
                                                },
                                            );
                                        });
                                    });
                                let _ = card;
                                if clear_quote {
                                    self.ai_quote = None;
                                }
                                let can_send = data.ai_ready
                                    && !data.ai_busy
                                    && (!self.ai_draft.trim().is_empty()
                                        || self.ai_quote.is_some());
                                if composer_send && can_send {
                                    let draft = std::mem::take(&mut self.ai_draft);
                                    let draft_trimmed = draft.trim();
                                    let composed = if let Some((q_page, q_text)) =
                                        self.ai_quote.take()
                                    {
                                        if draft_trimmed.is_empty() {
                                            format!(
                                                "【引用 p.{}】\n“{}”\n\n请解读并说明这段论文原文。",
                                                q_page + 1,
                                                q_text
                                            )
                                        } else {
                                            format!(
                                                "【引用 p.{}】\n“{}”\n\n{}",
                                                q_page + 1,
                                                q_text,
                                                draft_trimmed
                                            )
                                        }
                                    } else {
                                        draft_trimmed.to_owned()
                                    };
                                    action.ask_ai_question = Some(composed);
                                }
                            });

                        egui::ScrollArea::vertical()
                            .id_salt("reader_ai_messages_scroll")
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                if data.ai_messages.is_empty() {
                                    ui.add_space(10.0);
                                    ui.label(
                                        egui::RichText::new(if is_zh {
                                            "在这里可以边看 PDF 边向 AI 提问；划词后按 Ctrl+Q 可将片段引用到下方输入框再自由追问。"
                                        } else {
                                            "Ask AI while reading — press Ctrl+Q on selected text to quote it into the prompt box."
                                        })
                                        .size(12.0)
                                        .color(p.muted),
                                    );
                                }
                                for msg in data.ai_messages {
                                    let is_user = msg.role == "user";
                                    let is_err = msg.role == "error";
                                    egui::Frame::NONE
                                        .fill(if is_err {
                                            p.error_tint
                                        } else if is_user {
                                            p.primary_tint
                                        } else {
                                            p.surface_input
                                        })
                                        .stroke(egui::Stroke::new(
                                            1.0_f32,
                                            if is_err {
                                                p.error
                                            } else if is_user {
                                                p.primary
                                            } else {
                                                p.hairline
                                            },
                                        ))
                                        .corner_radius(egui::CornerRadius::same(9))
                                        .inner_margin(egui::Margin::same(8))
                                        .show(ui, |ui| {
                                            ui.set_width((ui.available_width() - 4.0).max(140.0));
                                            ui.label(
                                                egui::RichText::new(if is_err {
                                                    if is_zh { "请求失败" } else { "Error" }
                                                } else if is_user {
                                                    if is_zh { "我" } else { "You" }
                                                } else {
                                                    "AI"
                                                })
                                                .size(11.0)
                                                .strong()
                                                .color(if is_err {
                                                    p.error
                                                } else if is_user {
                                                    p.primary_active
                                                } else {
                                                    p.muted
                                                }),
                                            );
                                            ui.add_space(2.0);
                                            if msg.role == "assistant" && msg.trace.is_some() {
                                                if let Some(link)=crate::evidence::ui::answer(ui,p,is_zh,&msg.content,msg.trace.as_ref(),12.5) {
                                                    action.source_link=Some(link);
                                                }
                                            } else {
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(&msg.content)
                                                            .size(12.5)
                                                            .color(if is_err { p.error } else { p.ink }),
                                                    )
                                                    .wrap()
                                                    .selectable(true),
                                                );
                                            }
                                        });
                                    ui.add_space(5.0);
                                }
                                if data.ai_busy {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(
                                            egui::RichText::new(if is_zh {
                                                "AI 正在思考…"
                                            } else {
                                                "AI is thinking…"
                                            })
                                            .size(12.0)
                                            .color(p.muted),
                                        );
                                    });
                                }
                            });
                    }
                    ReaderRightTab::Chat => {
                        let room_members:Vec<_>=online_members.iter().filter(|m|m.active_paper_id==self.room_id).collect();
                        // Online members strip
                        section_header(
                            ui,
                            p,
                            &if is_zh {
                                format!("正在共读（{}）", room_members.len())
                            } else {
                                format!("IN ROOM ({})", room_members.len())
                            },
                        );
                        ui.horizontal_wrapped(|ui| {
                            for m in room_members {
                                egui::Frame::NONE
                                    .fill(p.surface_card)
                                    .corner_radius(egui::CornerRadius::same(10))
                                    .inner_margin(egui::Margin::symmetric(7, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(format!("{} · p.{}",m.user_name,m.active_page.unwrap_or(0)+1))
                                                .size(11.5)
                                                .color(hex_to_color32(&m.user_color, 255)),
                                        );
                                    });
                            }
                        });
                        ui.separator();

                        // Chat input pinned at bottom
                        egui::TopBottomPanel::bottom("reader_chat_input")
                            .frame(egui::Frame::NONE.fill(p.sidebar))
                            .show_inside(ui, |ui| {
                                ui.separator();
                                if self.chat_ref_page.is_none() && ui.small_button(if is_zh {"引用当前页"} else {"Quote current page"}).clicked(){
                                    self.chat_ref_page=Some(self.current_page);
                                }
                                if let Some(rp) = self.chat_ref_page {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "引用 p.{}",
                                                rp + 1
                                            ))
                                            .size(11.0)
                                            .color(p.primary),
                                        );
                                        if ui.small_button("×").clicked() {
                                            self.chat_ref_page = None;
                                            self.chat_ref_ann_id = None;
                                        }
                                    });
                                }
                                ui.horizontal(|ui| {
                                    let input_w = (ui.available_width() - 95.0).max(120.0);
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.chat_draft).char_limit(4000)
                                            .desired_width(input_w)
                                            .hint_text(if is_zh {
                                                "输入讨论内容，按 Enter 发送…"
                                            } else {
                                                "Type a message…"
                                            }),
                                    );
                                    let enter_send = resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    let can_send = !self.chat_draft.trim().is_empty();
                                    if primary_button_state(
                                        ui,
                                        p,
                                        if is_zh { "发送" } else { "Send" },
                                        can_send,
                                        None,
                                        Some(56.0),
                                    )
                                    .clicked()
                                        || (enter_send && can_send)
                                    {
                                        action.send_chat = Some((
                                            self.chat_draft.trim().to_owned(),
                                            self.chat_ref_page,
                                            self.chat_ref_ann_id.clone(),
                                        ));

                                    }
                                });
                            });

                        egui::ScrollArea::vertical()
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                for msg in chat_messages {
                                    egui::Frame::NONE
                                        .fill(p.surface_input)
                                        .stroke(egui::Stroke::new(1.0_f32, p.hairline_soft))
                                        .corner_radius(egui::CornerRadius::same(8))
                                        .inner_margin(egui::Margin::same(8))
                                        .show(ui, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    egui::RichText::new(&msg.author_name)
                                                        .strong()
                                                        .size(12.0)
                                                        .color(hex_to_color32(
                                                            &msg.author_color,
                                                            255,
                                                        )),
                                                );
                                                if let Some(page) = msg.ref_page {
                                                    let reference = msg.ref_annotation_id.as_ref()
                                                        .and_then(|id| annotations.iter().find(|a| &a.id == id));
                                                    let mut text = format!("p.{}", page + 1);
                                                    if let Some(a) = reference {
                                                        let snippet = quoted_snippet(a);
                                                        if !snippet.is_empty() {
                                                            text.push_str(&format!(" · “{snippet}”"));
                                                        }
                                                    } else if msg.ref_annotation_id.is_some() {
                                                        text.push_str(if is_zh { " · 批注已删除" } else { " · Deleted note" });
                                                    }
                                                    if ui.small_button(text).clicked() {
                                                        self.jump_to_message(msg);
                                                    }
                                                }
                                            });
                                            ui.label(
                                                egui::RichText::new(&msg.content)
                                                    .size(12.5)
                                                    .color(p.body),
                                            );
                                        });
                                    ui.add_space(4.0);
                                }
                            });
                    }
                }
            });
        // Invite group members popup
        if self.show_invite_popup {
            let mut open = self.show_invite_popup;
            egui::Window::new(if is_zh {
                "邀请群组成员共读此论文"
            } else {
                "Invite Members to Co-Read"
            })
            .open(&mut open)
            .frame(crate::theme::styled_dialog_frame(p))
            .fade_in(false)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                let others: Vec<&OnlineMember> = online_members
                    .iter()
                    .filter(|m| m.user_id != identity.user_id)
                    .collect();
                if others.is_empty() {
                    ui.label(
                        egui::RichText::new(if is_zh {
                            "当前群组暂无其他在线成员。"
                        } else {
                            "No other online members in this group."
                        })
                        .color(p.muted),
                    );
                } else {
                    for m in others {
                        let mut checked = self.invite_selected_users.contains(&m.user_id);
                        if ui.checkbox(&mut checked, &m.user_name).changed() {
                            if checked {
                                self.invite_selected_users.push(m.user_id.clone());
                            } else {
                                self.invite_selected_users.retain(|id| id != &m.user_id);
                            }
                        }
                    }
                    ui.add_space(6.0);
                    self.invite_selected_users
                        .retain(|id| online_members.iter().any(|m| &m.user_id == id));
                    let can_invite = !self.invite_selected_users.is_empty();
                    if primary_button_state(
                        ui,
                        p,
                        if is_zh {
                            "发送共读邀请"
                        } else {
                            "Send Invite"
                        },
                        can_invite,
                        None,
                        None,
                    )
                    .clicked()
                    {
                        action.invite_members = std::mem::take(&mut self.invite_selected_users);
                        self.show_invite_popup = false;
                    }
                }
            });
            self.show_invite_popup = open && action.invite_members.is_empty();
        }
    }
}
