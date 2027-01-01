use super::*;
use crate::ai::Provider;
use crate::theme::{model_trigger_button, searchable_model_popup};

impl PaperApp {
    pub(super) fn ai_status(&mut self, ui: &mut egui::Ui, p: &ThemePalette, zh: bool) {
        if let Some(job) = &self.ai.job {
            ui.spinner();
            let message = job.progress.map_or_else(
                || {
                    job.source_stage
                        .as_ref()
                        .map(|s| s.label(zh))
                        .unwrap_or_else(|| job.label.clone())
                },
                |(n, total)| {
                    if zh {
                        format!("正在分析 {n}/{total} 篇文献…")
                    } else {
                        format!("Analyzing {n}/{total}…")
                    }
                },
            );
            ui.label(egui::RichText::new(message).size(TEXT_SM).color(p.ink));
            if ui
                .small_button(if zh { "取消" } else { "Cancel" })
                .clicked()
            {
                self.ai.cancel();
                self.set_notice(NoticeKind::Info, self.ai.feedback.clone());
            }
        }
    }

    pub(super) fn ai_settings(&mut self, ui: &mut egui::Ui, p: &ThemePalette, zh: bool) {
        section_header(
            ui,
            p,
            if zh {
                "自定义 API 接口（OpenAI 兼容格式）"
            } else {
                "CUSTOM API (OPENAI-COMPATIBLE)"
            },
        );
        ui.add_space(6.);
        let running = self.ai.job.is_some();
        ui.add_enabled_ui(!running, |ui| {
            const ROW_H: f32 = 28.0;
            let mut trigger_list_models = false;
            let mut ai_prefs_dirty = false;
            let config = &mut self.ai.client.config;
            let field_w = ui.available_width().clamp(260., 460.);

            crate::theme::field_label_strong(
                ui,
                p,
                if zh {
                    "API Base URL（接口地址）"
                } else {
                    "API Base URL"
                },
                true,
            );
            let response = ui.add_sized(
                [field_w, ROW_H],
                egui::TextEdit::singleline(&mut config.base_url)
                    .vertical_align(egui::Align::Center),
            );
            if response.changed() {
                config.provider = Provider::Custom;
                self.ai.models.clear();
                self.ai.feedback.clear();
            }

            ui.add_space(6.);
            crate::theme::field_label_strong(
                ui,
                p,
                if zh {
                    "模型名称（Model ID）"
                } else {
                    "Model ID"
                },
                true,
            );
            ui.allocate_ui_with_layout(
                egui::vec2(field_w, ROW_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.spacing_mut().interact_size.y = ROW_H;
                    let btn_w = 160.0;
                    let model_w = (field_w - btn_w - 8.0).max(150.0);
                    let input_resp = ui.add_sized(
                        [model_w, ROW_H],
                        egui::TextEdit::singleline(&mut config.model)
                            .vertical_align(egui::Align::Center)
                            .hint_text("输入任意字符搜索或填写模型名…"),
                    );
                    let mut opened_now = false;
                    let mut focus_popup_search = false;
                    if input_resp.changed() {
                        config.provider = Provider::Custom;
                        if !self.ai.models.is_empty() {
                            self.ai.model_search = config.model.clone();
                            if !self.ai.settings_model_popup {
                                self.ai.settings_model_popup = true;
                                opened_now = true;
                            }
                        }
                    }
                    let btn_label = if self.ai.models.is_empty() {
                        if zh {
                            "选择模型".to_owned()
                        } else {
                            "Models".to_owned()
                        }
                    } else if zh {
                        format!("选择模型 ({})", self.ai.models.len())
                    } else {
                        format!("Models ({})", self.ai.models.len())
                    };
                    let btn_resp = model_trigger_button(ui, p, &btn_label, btn_w, ROW_H);
                    if btn_resp.clicked() {
                        self.ai.settings_model_popup = !self.ai.settings_model_popup;
                        if self.ai.settings_model_popup {
                            self.ai.model_search.clear();
                            opened_now = true;
                            focus_popup_search = true;
                        }
                    }
                    let anchor_rect = input_resp.rect.union(btn_resp.rect);
                    let ev = searchable_model_popup(
                        ui.ctx(),
                        p,
                        egui::Id::new("settings_model_picker_popup"),
                        anchor_rect,
                        &mut self.ai.settings_model_popup,
                        opened_now,
                        focus_popup_search,
                        &mut self.ai.model_search,
                        &config.model,
                        &self.ai.models,
                        &config.reasoning_effort,
                        true,
                        zh,
                    );
                    if let Some(picked) = ev.selected {
                        config.model = picked;
                        config.provider = Provider::Custom;
                    }
                    if let Some(eff) = ev.reasoning_effort {
                        config.reasoning_effort = eff;
                    }
                    if ev.refresh {
                        config.provider = Provider::Custom;
                        trigger_list_models = true;
                    }
                },
            );

            ui.add_space(6.);
            crate::theme::field_label_strong(ui, p, "API Key", true);
            if ui
                .add_sized(
                    [field_w, ROW_H],
                    egui::TextEdit::singleline(&mut config.api_key)
                        .password(true)
                        .vertical_align(egui::Align::Center),
                )
                .changed()
            {
                config.provider = Provider::Custom;
            }
            if cfg!(windows) {
                ui.add_space(4.);
                ui.checkbox(
                    &mut self.ai.remember,
                    if zh {
                        "在此 Windows 用户下加密记住 API Key"
                    } else {
                        "Remember API key encrypted for this Windows user"
                    },
                );
            }
            ui.add_space(4.);
            ui.label(
                egui::RichText::new(if zh {
                    "问答默认只发送问题和选段。每次可另选全文、笔记、批注及最近 10 条消息。独立总结可能分批发送全文。"
                } else {
                    "Questions send only your prompt and quote by default. Extra context is opt-in per request. Standalone summaries may send the entire paper."
                })
                .size(TEXT_XS)
                .color(p.muted),
            );

            // Visible / Pinned models selector (curate which models show in the quick switcher)
            if !self.ai.models.is_empty() {
                ui.add_space(10.);
                ui.separator();
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    section_header(
                        ui,
                        p,
                        &if zh {
                            if self.ai.visible_models.is_empty() {
                                format!("快捷切换显示模型（当前全部 {} 个）", self.ai.models.len())
                            } else {
                                format!(
                                    "快捷切换显示模型（已选 {} / {}）",
                                    self.ai.visible_models.len(),
                                    self.ai.models.len()
                                )
                            }
                        } else if self.ai.visible_models.is_empty() {
                            format!("Visible models (all {})", self.ai.models.len())
                        } else {
                            format!(
                                "Visible models ({} / {})",
                                self.ai.visible_models.len(),
                                self.ai.models.len()
                            )
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.ai.visible_models.is_empty()
                            && compact_button(ui, p, if zh { "显示全部" } else { "Show all" })
                                .clicked()
                        {
                            self.ai.visible_models.clear();
                        }
                    });
                });
                ui.add_space(4.);
                ui.add(
                    egui::TextEdit::singleline(&mut self.ai.visible_models_search)
                        .desired_width(field_w)
                        .hint_text(if zh {
                            "输入关键词筛选并勾选常用模型（未勾选任何项时默认显示全部）…"
                        } else {
                            "Filter and check models to show in quick switcher…"
                        }),
                );
                ui.add_space(4.);
                egui::Frame::NONE
                    .fill(p.canvas)
                    .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width((field_w - 16.0).max(200.0));
                        let q = self.ai.visible_models_search.clone();
                        egui::ScrollArea::vertical()
                            .id_salt("settings_visible_models_scroll")
                            .max_height(145.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for m in &self.ai.models {
                                    if !crate::theme::matches_model_query(m, &q) {
                                        continue;
                                    }
                                    let mut checked = self.ai.visible_models.iter().any(|v| v == m);
                                    if ui.checkbox(&mut checked, m).changed() {
                                        if checked {
                                            if !self.ai.visible_models.iter().any(|v| v == m) {
                                                self.ai.visible_models.push(m.clone());
                                            }
                                        } else {
                                            self.ai.visible_models.retain(|v| v != m);
                                        }
                                        ai_prefs_dirty = true;
                                    }
                                }
                            });
                    });
            }
            ui.add_space(14.);
            section_header(
                ui,
                p,
                if zh {
                    "自定义提示词（Prompt）"
                } else {
                    "Custom prompts"
                },
            );
            ui.add_space(4.);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(if zh {
                        "「AI 总结全文」提示词"
                    } else {
                        "Full-Paper Summary Prompt"
                    })
                    .size(TEXT_SM)
                    .strong()
                    .color(p.ink),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button(if zh { "恢复默认" } else { "Reset" })
                        .clicked()
                    {
                        self.ai.client.config.summary_prompt =
                            crate::ai::DEFAULT_SUMMARY_PROMPT.to_owned();
                        ai_prefs_dirty = true;
                    }
                });
            });
            if ui
                .add(
                    egui::TextEdit::multiline(&mut self.ai.client.config.summary_prompt)
                        .desired_width(field_w)
                        .desired_rows(3)
                        .hint_text(if zh {
                            "留空则使用默认全文总结提示词…"
                        } else {
                            "Leave empty to use default summary prompt…"
                        }),
                )
                .lost_focus()
            {
                ai_prefs_dirty = true;
            }
            ui.add_space(6.);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(if zh {
                        "「AI」系统提示词"
                    } else {
                        "AI System Prompt"
                    })
                    .size(TEXT_SM)
                    .strong()
                    .color(p.ink),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button(if zh { "恢复默认" } else { "Reset" })
                        .clicked()
                    {
                        self.ai.client.config.ask_prompt =
                            crate::ai::DEFAULT_ASK_PROMPT.to_owned();
                        ai_prefs_dirty = true;
                    }
                });
            });
            if ui
                .add(
                    egui::TextEdit::multiline(&mut self.ai.client.config.ask_prompt)
                        .desired_width(field_w)
                        .desired_rows(3)
                        .hint_text(if zh {
                            "留空则使用默认科研问答提示词…"
                        } else {
                            "Leave empty to use default Ask AI prompt…"
                        }),
                )
                .lost_focus()
            {
                ai_prefs_dirty = true;
            }
            ui.add_space(6.);
            let mut history_enabled = self.ai.history.enabled;
            if ui.checkbox(&mut history_enabled, if zh { "将 AI 问答历史保存在本机文库" }
                else { "Save AI chats in this local library" }).changed() {
                self.set_history_enabled(history_enabled);
            }
            ui.label(egui::RichText::new(if zh { "本机历史随文库备份。关闭后不再保存新问答，旧记录可在「历史」中清空。" }
                else { "Local history is included in backups. Turn this off to stop saving new chats. Clear existing chats in History." }).size(11.5).color(p.muted));
            if ai_prefs_dirty {
                self.save_ai_prefs_only();
            }
            ui.add_space(8.);
            if trigger_list_models {
                self.ai.list_models();
            }
            ui.horizontal_wrapped(|ui| {
                if secondary_button(
                    ui,
                    p,
                    if zh {
                        "测试连接 / 获取模型列表"
                    } else {
                        "Test & list models"
                    },
                )
                .clicked()
                {
                    self.ai.client.config.provider = Provider::Custom;
                    self.ai.list_models();
                }
                if primary_button(
                    ui,
                    p,
                    if zh {
                        "保存 API 设置"
                    } else {
                        "Save API settings"
                    },
                )
                .clicked()
                {
                    self.ai.client.config.provider = Provider::Custom;
                    self.ai.feedback = match self.save_ai() {
                        Ok(_) => "已保存 API 设置。".into(),
                        Err(e) => e,
                    };
                }
            });
        });
        if running {
            ui.add_space(6.);
            ui.horizontal(|ui| self.ai_status(ui, p, zh));
        } else if !self.ai.feedback.is_empty() {
            ui.add_space(6.);
            ui.label(
                egui::RichText::new(&self.ai.feedback)
                    .size(TEXT_SM)
                    .color(p.muted),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn ask_ai_panel(
        &mut self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        zh: bool,
        paper_key: &str,
        paper_title: &str,
        paper_context: &str,
        pdf_path: Option<PathBuf>,
    ) {
        self.activate_saved_chat(paper_key);
        let ready = !self.ai.client.config.model.trim().is_empty()
            && self.ai.client.config.endpoint().is_ok();
        let busy = self.ai.job.is_some();
        let mut send_question: Option<String> = None;
        let mut source_link = None;

        // Minimal paper context title bar (no cluttered dropdowns or buttons at top!)
        if !paper_title.trim().is_empty() || !self.ai.chat_history.is_empty() {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !self.ai.chat_history.is_empty()
                        && ui.small_button(if zh { "清空" } else { "Clear" }).clicked()
                    {
                        self.show_history(paper_key, true);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let title_text = if paper_title.trim().is_empty() {
                            if zh {
                                "科研问答"
                            } else {
                                "Research Q&A"
                            }
                        } else {
                            paper_title
                        };
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(title_text).size(TEXT_SM).color(p.muted),
                            )
                            .truncate(),
                        );
                    });
                });
            });
            ui.add_space(4.0);
        }

        if !ready {
            egui::Frame::NONE
                .fill(p.primary_tint)
                .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(if zh {
                            "尚未配置 AI API，请先填写接口地址、模型与 Key。"
                        } else {
                            "Configure your AI API in Settings first."
                        })
                        .size(TEXT_SM)
                        .color(p.ink),
                    );
                    ui.add_space(6.);
                    if primary_button(ui, p, if zh { "配置 AI API" } else { "Configure AI" })
                        .clicked()
                    {
                        self.settings_tab = SettingsTab::Ai;
                        self.show_settings_modal = true;
                    }
                });
            ui.add_space(6.0);
        }

        // Fig 5 Antigravity-style floating rounded AI composer pinned at bottom
        egui::TopBottomPanel::bottom("main_ask_ai_input")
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
                let target=serde_json::json!([paper_key,self.identity.user_id,self.ai.client.config.base_url]).to_string();
                if target!=self.ai.scope_target{self.ai.scope_target=target;self.ai.scope=Default::default();}
                self.ai.scope.controls(ui,&self.ai.client.config.base_url,zh);
                let mut composer_send = false;
                let display_models = self.ai.display_models();
                let card = egui::Frame::NONE
                    .fill(p.surface_input)
                    .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                    .corner_radius(egui::CornerRadius::same(16))
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        let resp = ui.add_enabled(
                            ready && !busy,
                            egui::TextEdit::multiline(&mut self.ai.chat_draft)
                                .frame(false)
                                .desired_rows(2)
                                .desired_width(ui.available_width())
                                .hint_text(if zh {
                                    "描述任务或提出问题…"
                                } else {
                                    "Ask anything about this paper…"
                                }),
                        );
                        if resp.has_focus()
                            && ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter))
                        {
                            composer_send = true;
                        }
                        ui.add_space(6.0);
                        // Bottom bar inside composer: [+] [✦ Model ⌄] ... [↑]
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.menu_button(
                                egui::RichText::new("+")
                                    .size(TEXT_MD)
                                    .strong()
                                    .color(p.muted),
                                |ui| {
                                    if !paper_title.trim().is_empty() {
                                        for (label, prompt) in [
                                            (
                                                if zh { "总结核心贡献" } else { "Key contributions" },
                                                "请用简洁中文总结这篇论文的研究问题、核心方法和主要贡献。",
                                            ),
                                            (
                                                if zh { "解读方法" } else { "Methodology" },
                                                "请结合整篇论文详细解读这篇论文的技术方法、模型结构与关键创新点。",
                                            ),
                                            (
                                                if zh { "梳理实验与结论" } else { "Experiments" },
                                                "请基于整篇论文梳理主要实验设置、核心对比数据与关键结论。",
                                            ),
                                        ] {
                                            if ui
                                                .add_enabled(
                                                    ready && !busy,
                                                    egui::Button::new(label),
                                                )
                                                .clicked()
                                            {
                                                send_question = Some(prompt.to_owned());
                                                ui.close_menu();
                                            }
                                        }
                                        ui.separator();
                                    }
                                    if !self.ai.chat_history.is_empty()
                                        && ui
                                            .button(if zh { "清空对话" } else { "Clear chat" })
                                            .clicked()
                                    {
                                        self.show_history(paper_key, true);
                                        ui.close_menu();
                                    }
                                    if ui
                                        .button(if zh { "AI 与模型设置…" } else { "AI Settings…" })
                                        .clicked()
                                    {
                                        self.settings_tab = SettingsTab::Ai;
                                        self.show_settings_modal = true;
                                        ui.close_menu();
                                    }
                                },
                            );

                            let pill_max = (ui.available_width() - 38.0).max(96.0);
                            let trig = crate::theme::model_pill_button(
                                ui,
                                p,
                                &self.ai.client.config.model,
                                &self.ai.client.config.reasoning_effort,
                                pill_max,
                                zh,
                            );
                            let mut opened_now = false;
                            if trig.clicked() {
                                self.ai.ask_model_popup = !self.ai.ask_model_popup;
                                if self.ai.ask_model_popup {
                                    self.ai.model_search.clear();
                                    opened_now = true;
                                }
                            }
                            let ev = searchable_model_popup(
                                ui.ctx(),
                                p,
                                egui::Id::new("main_ask_ai_model_picker"),
                                trig.rect,
                                &mut self.ai.ask_model_popup,
                                opened_now,
                                opened_now,
                                &mut self.ai.model_search,
                                &self.ai.client.config.model,
                                &display_models,
                                &self.ai.client.config.reasoning_effort,
                                true,
                                zh,
                            );
                            if let Some(picked) = ev.selected {
                                self.ai.client.config.model = picked;
                                let _ = self.save_ai();
                            }
                            if let Some(eff) = ev.reasoning_effort {
                                self.ai.client.config.reasoning_effort = eff;
                                let _ = self.save_ai();
                            }
                            if ev.refresh {
                                self.ai.list_models();
                            }
                            if ev.open_manage {
                                self.settings_tab = SettingsTab::Ai;
                                self.show_settings_modal = true;
                            }

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let can_send =
                                        ready && !busy && !self.ai.chat_draft.trim().is_empty();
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
                                        if self.dark_mode {
                                            p.canvas
                                        } else {
                                            egui::Color32::WHITE
                                        }
                                    } else {
                                        p.disabled_fg
                                    };
                                    ui.painter().circle_filled(srect.center(), 14.0, bg);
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
                let can_send = ready && !busy && !self.ai.chat_draft.trim().is_empty();
                if composer_send && can_send {
                    send_question = Some(std::mem::take(&mut self.ai.chat_draft));
                }
            });

        egui::ScrollArea::vertical()
            .id_salt(("ask_ai_scroll", paper_key))
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if self.ai.chat_history.is_empty() {
                    ui.add_space(28.);
                    ui.vertical_centered(|ui| {
                        let (sr, _) =
                            ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
                        crate::theme::paint_model_sparkle(
                            ui.painter(),
                            sr.center(),
                            11.0,
                            &self.ai.client.config.model,
                        );
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(if zh {
                                "基于整篇论文与笔记向 AI 提问"
                            } else {
                                "Ask AI with full paper context"
                            })
                            .size(TEXT_BASE)
                            .strong()
                            .color(p.ink),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(if zh {
                                "点下方 + 可快速总结贡献、解读方法或梳理实验"
                            } else {
                                "Click + below for quick prompts"
                            })
                            .size(TEXT_XS)
                            .color(p.muted),
                        );
                    });
                }
                for msg in &self.ai.chat_history {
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
                        .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                        .inner_margin(egui::Margin::same(9))
                        .show(ui, |ui| {
                            ui.set_width((ui.available_width() - 4.0).max(140.0));
                            ui.label(
                                egui::RichText::new(if is_err {
                                    if zh {
                                        "请求失败"
                                    } else {
                                        "Error"
                                    }
                                } else if is_user {
                                    if zh {
                                        "我"
                                    } else {
                                        "You"
                                    }
                                } else {
                                    "AI"
                                })
                                .size(TEXT_XS)
                                .strong()
                                .color(if is_err {
                                    p.error
                                } else if is_user {
                                    p.primary_active
                                } else {
                                    p.muted
                                }),
                            );
                            ui.add_space(2.);
                            if msg.role == "assistant" && msg.trace.is_some() {
                                if let Some(link) = crate::evidence::ui::answer(
                                    ui,
                                    p,
                                    zh,
                                    &msg.content,
                                    msg.trace.as_ref(),
                                    TEXT_SM,
                                ) {
                                    source_link = Some(link);
                                }
                            } else {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&msg.content)
                                            .size(TEXT_SM)
                                            .color(if is_err { p.error } else { p.ink }),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            }
                        });
                    ui.add_space(6.);
                }
                if busy {
                    ui.horizontal(|ui| self.ai_status(ui, p, zh));
                }
            });

        if let Some(link) = source_link {
            self.follow_source_detached(paper_key, link);
        }
        if let Some(q) = send_question {
            let scope = std::mem::take(&mut self.ai.scope);
            let mut context = if scope.notes {
                paper_context.to_owned()
            } else {
                String::new()
            };
            if scope.annotations {
                if let Some(paper) = &self.selected {
                    if let Ok(rows) = crate::database::annotations(&self.db, &paper.file_hash, None)
                    {
                        for a in rows.into_iter().take(12) {
                            context.push_str(&format!(
                                "\n[p.{}] {} {}",
                                a.page_index + 1,
                                a.selected_text,
                                a.comment
                            ));
                        }
                    }
                }
            }
            self.ai.scope.history = scope.history;
            self.ask_with_history(
                paper_key.to_owned(),
                context,
                pdf_path.filter(|_| scope.pdf),
                q,
            );
        }
    }

    pub(super) fn ai_sidebar(&mut self, ui: &mut egui::Ui, p: &ThemePalette, zh: bool) {
        let label = if zh { "AI 一键整理" } else { "AI organize" };
        if sidebar_nav_item(ui, p, Icon::Sparkles, false, label, None)
            .on_hover_text("先预览分组，确认后添加到个人集合；进入集合可逐篇接受或拒绝。")
            .clicked()
            && self.ai.preview.is_none()
            && self.ai.job.is_none()
        {
            self.ai.choose_scope = true;
        }
    }

    pub(super) fn ai_windows(&mut self, ctx: &egui::Context, p: &ThemePalette, zh: bool) {
        self.history_window(ctx, p, zh);
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if self.ai.choose_scope {
            let mut open = !esc;
            egui::Window::new(if zh { "AI 一键整理" } else { "AI organize" })
                .open(&mut open)
                .frame(crate::theme::styled_dialog_frame(p))
                .fade_in(false)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.set_width(470.);
                    let cfg = &self.ai.client.config;
                    ui.label(
                        egui::RichText::new(format!("{} · {}", cfg.model, cfg.base_url))
                            .color(p.muted)
                            .size(TEXT_SM),
                    );
                    ui.add_space(6.);
                    ui.label(
                        egui::RichText::new(if zh { "整理策略（支持树状合集）" } else { "Organization mode" })
                            .size(TEXT_SM)
                            .strong()
                            .color(p.ink),
                    );
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(
                            &mut self.ai.organize_mode,
                            crate::ai::OrganizeMode::AutoTree,
                            if zh { "智能二级树状合集" } else { "Auto 2-level tree" },
                        );
                        ui.selectable_value(
                            &mut self.ai.organize_mode,
                            crate::ai::OrganizeMode::ReuseExisting,
                            if zh { "仅归入已有合集" } else { "Existing only" },
                        );
                        ui.selectable_value(
                            &mut self.ai.organize_mode,
                            crate::ai::OrganizeMode::CustomTree,
                            if zh { "指定树状合集" } else { "Custom tree" },
                        );
                    });
                    if self.ai.organize_mode == crate::ai::OrganizeMode::CustomTree {
                        ui.add_space(6.);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(if zh {
                                    "每行一个路径，用 / 分隔大合集与小合集："
                                } else {
                                    "One path per line (Parent / Child):"
                                })
                                .size(TEXT_XS)
                                .color(p.muted),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if !self.collections.is_empty()
                                    && ui
                                        .small_button(if zh { "填入已有合集" } else { "Load existing" })
                                        .clicked()
                                {
                                    self.ai.custom_tree_spec = self
                                        .collections
                                        .iter()
                                        .map(|c| self.collection_full_path(c.id))
                                        .collect::<Vec<_>>()
                                        .join("\n");
                                }
                            });
                        });
                        ui.add(
                            egui::TextEdit::multiline(&mut self.ai.custom_tree_spec)
                                .desired_width(454.)
                                .desired_rows(4)
                                .hint_text("视觉骨干网络 / 大核卷积\n视觉骨干网络 / Transformer\n图像传感器 / 高动态范围\n生成模型 / 扩散模型"),
                        );
                    } else {
                        ui.add_space(4.);
                        ui.label(
                            egui::RichText::new(match self.ai.organize_mode {
                                crate::ai::OrganizeMode::ReuseExisting => {
                                    "严格复用你当前已创建的合集与子合集，不随意新建，结果稳定一致。"
                                }
                                _ => {
                                    "自动按「大合集 / 小合集」树状分类并优先复用已有合集；进入合集后可逐篇 ✓ 接受或 × 退回。"
                                }
                            })
                            .size(TEXT_XS)
                            .color(p.muted),
                        );
                    }
                    ui.add_space(10.);
                    let ready = !self.ai.client.config.model.trim().is_empty()
                        && self.ai.client.config.endpoint().is_ok();
                    ui.horizontal_wrapped(|ui| {
                        if primary_button_state(
                            ui,
                            p,
                            "整理全部未分类文献",
                            ready,
                            Some("请检查模型设置"),
                            None,
                        )
                        .clicked()
                        {
                            self.organize(false);
                        }
                        let label = format!("整理当前勾选（{}）", self.selected_ids.len());
                        if secondary_button_state(
                            ui,
                            p,
                            &label,
                            ready && !self.selected_ids.is_empty() && !self.show_trash,
                            Some("请勾选文献并设置模型"),
                        )
                        .clicked()
                        {
                            self.organize(true);
                        }
                    });
                    if ui
                        .link(if zh {
                            "打开 AI 模型设置"
                        } else {
                            "AI settings"
                        })
                        .clicked()
                    {
                        self.settings_tab = SettingsTab::Ai;
                        self.show_settings_modal = true;
                        self.ai.choose_scope = false;
                    }
                });
            if !open {
                self.ai.choose_scope = false;
            }
        }

        let mut confirm = false;
        let mut cancel = false;
        let mut open = !esc;
        if let Some(preview) = &mut self.ai.preview {
            egui::Window::new(if zh {
                "AI 分类预览"
            } else {
                "AI classification preview"
            })
            .open(&mut open)
            .frame(crate::theme::styled_dialog_frame(p))
            .fade_in(false)
            .collapsible(false)
            .default_width(610.)
            .min_width(435.)
            .show(ctx, |ui| {
                let n: usize = preview
                    .groups
                    .iter()
                    .filter(|g| g.enabled)
                    .map(|g| {
                        g.paper_ids
                            .iter()
                            .filter(|id| preview.selected.contains(id))
                            .count()
                    })
                    .sum();
                ui.label(
                    egui::RichText::new(format!("将归类 {n} / {} 篇", preview.candidates.len()))
                        .size(17.)
                        .color(p.ink),
                );
                ui.weak("可以改名，或取消勾选整个集合和单篇论文。已有同名集合会合并使用。");
                let skipped = preview.candidates.len().saturating_sub(
                    preview
                        .groups
                        .iter()
                        .map(|g| g.paper_ids.len())
                        .sum::<usize>(),
                );
                if skipped > 0 {
                    ui.colored_label(
                        p.warning,
                        format!("模型未覆盖 {skipped} 篇，未覆盖的论文保持原状。"),
                    );
                }
                ui.add_space(6.);
                egui::ScrollArea::vertical()
                    .max_height((ctx.screen_rect().height() * 0.55).max(160.))
                    .id_salt("organize_groups")
                    .show(ui, |ui| {
                        for (index, g) in preview.groups.iter_mut().enumerate() {
                            ui.push_id(index, |ui| {
                                egui::Frame::NONE
                                    .fill(p.sidebar)
                                    .corner_radius(9)
                                    .stroke(egui::Stroke::new(1_f32, p.hairline))
                                    .inner_margin(10)
                                    .show(ui, |ui| {
                                        ui.set_min_width((ui.available_width() - 4.).max(320.));
                                        ui.horizontal(|ui| {
                                            ui.checkbox(&mut g.enabled, "");
                                            let (r, _) = ui.allocate_exact_size(
                                                egui::vec2(15., 15.),
                                                egui::Sense::hover(),
                                            );
                                            paint_icon(ui.painter(), r, Icon::Folder, p.primary);
                                            ui.add(
                                                egui::TextEdit::singleline(&mut g.folder)
                                                    .char_limit(100)
                                                    .desired_width(280.),
                                            );
                                            ui.weak(format!("{} 篇", g.paper_ids.len()));
                                        });
                                        if !g.reason.is_empty() {
                                            ui.label(
                                                egui::RichText::new(&g.reason)
                                                    .size(TEXT_SM)
                                                    .color(p.muted),
                                            );
                                        }
                                        ui.add_enabled_ui(g.enabled, |ui| {
                                            for id in &g.paper_ids {
                                                if let Some(candidate) = preview.candidates.get(id)
                                                {
                                                    let mut chosen = preview.selected.contains(id);
                                                    if ui
                                                        .checkbox(
                                                            &mut chosen,
                                                            &candidate.paper.title,
                                                        )
                                                        .changed()
                                                    {
                                                        if chosen {
                                                            preview.selected.insert(*id);
                                                        } else {
                                                            preview.selected.remove(id);
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                    });
                                ui.add_space(8.);
                            });
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    let valid = n > 0
                        && preview
                            .groups
                            .iter()
                            .filter(|g| g.enabled)
                            .all(|g| !g.folder.trim().is_empty());
                    if primary_button_state(
                        ui,
                        p,
                        if zh { "确认归类" } else { "Apply" },
                        valid,
                        Some("请检查集合名和勾选项"),
                        None,
                    )
                    .clicked()
                    {
                        confirm = true;
                    }
                    if secondary_button(ui, p, if zh { "取消" } else { "Cancel" }).clicked() {
                        cancel = true;
                    }
                });
                if self.notice_kind == NoticeKind::Error {
                    ui.colored_label(p.error, &self.notice);
                }
            });
        }
        if !open || cancel {
            self.ai.preview = None;
        } else if confirm {
            if let Err(e) = self.apply_preview() {
                self.set_notice(NoticeKind::Error, e);
            }
        }

        if let Some((text, translate)) = &self.ai.explanation {
            let mut open = !esc;
            egui::Window::new(if *translate { "AI 译文" } else { "AI 解释" })
                .open(&mut open)
                .frame(crate::theme::styled_dialog_frame(p))
                .fade_in(false)
                .default_width(460.)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(380.)
                        .show(ui, |ui| {
                            ui.label(text);
                        });
                    if secondary_button(ui, p, if zh { "复制" } else { "Copy" }).clicked() {
                        ctx.copy_text(text.clone());
                    }
                });
            if !open {
                self.ai.explanation = None;
            }
        }
    }
}
