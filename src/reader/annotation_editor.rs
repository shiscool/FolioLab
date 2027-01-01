use super::*;

impl ReaderState {
    pub(super) fn annotation_editor(
        &mut self,
        ctx: &egui::Context,
        p: &ThemePalette,
        is_zh: bool,
        data: &ReaderContent<'_>,
        action: &mut ReaderAction,
    ) {
        let identity = data.identity;
        let esc_pressed = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let ctrl_s_pressed = ctx.input(|i| (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::S));

        // Sticky note modal (Esc to cancel, Ctrl+S / Ctrl+Enter to save)
        if let Some((page, pos_rect)) = self.pending_note_pos {
            let mut open = !esc_pressed;
            let mut save_now = false;
            egui::Window::new(if is_zh {
                "添加便利贴批注"
            } else {
                "Add Sticky Note"
            })
            .open(&mut open)
            .frame(crate::theme::styled_dialog_frame(p))
            .fade_in(false)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                let te = ui.add(
                    egui::TextEdit::multiline(&mut self.note_draft)
                        .desired_rows(3)
                        .desired_width(280.0)
                        .hint_text(if is_zh {
                            "输入批注内容（Ctrl+S 保存，Esc 取消）…"
                        } else {
                            "Enter note (Ctrl+S save, Esc cancel)…"
                        }),
                );
                if self.focus_note_input {
                    te.request_focus();
                    self.focus_note_input = false;
                }
                let ctrl_enter = te.has_focus()
                    && ui.input(|i| (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::Enter));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let can_save = !self.note_draft.trim().is_empty();
                    if primary_button_state(
                        ui,
                        p,
                        if is_zh { "保存" } else { "Save" },
                        can_save,
                        None,
                        None,
                    )
                    .on_hover_text("Ctrl+S")
                    .clicked()
                        || (can_save && (ctrl_s_pressed || ctrl_enter))
                    {
                        save_now = true;
                    }
                    if secondary_button(ui, p, if is_zh { "取消" } else { "Cancel" })
                        .on_hover_text("Esc")
                        .clicked()
                    {
                        self.pending_note_pos = None;
                    }
                });
            });
            if save_now {
                action.new_annotation = Some(PdfAnnotation {
                    id: Uuid::new_v4().to_string(),
                    paper_sha256: self.paper_sha256.clone(),
                    group_id: self.group_id.clone(),
                    page_index: page,
                    kind: "note".to_owned(),
                    color: self.active_color.clone(),
                    rects: vec![pos_rect],
                    selected_text: String::new(),
                    comment: self.note_draft.trim().to_owned(),
                    author_id: identity.user_id.clone(),
                    author_name: identity.user_name.clone(),
                    author_color: identity.user_color.clone(),
                    version: 1,
                    updated_at: now(),
                    deleted_at: None,
                });
                self.pending_note_pos = None;
            } else if !open {
                self.pending_note_pos = None;
            }
        }

        // Annotation detail editor (Esc to exit, Ctrl+S to save, normal button sizing)
        if let Some(mut ann) = self.edit.take() {
            let mut open = !esc_pressed;
            let mut done = false;
            let own = ann.author_id == identity.user_id;
            let can_save = own && (ann.kind != "note" || !ann.comment.trim().is_empty());
            egui::Window::new(if is_zh { "批注详情" } else { "Annotation" })
                .open(&mut open)
                .frame(crate::theme::styled_dialog_frame(p))
                .fade_in(false)
                .collapsible(false)
                .default_width(360.)
                .show(ctx, |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "p.{} · {}",
                            ann.page_index + 1,
                            ann.author_name
                        ))
                        .color(p.primary),
                    );
                    if !ann.selected_text.is_empty() {
                        egui::ScrollArea::vertical()
                            .id_salt("quote")
                            .max_height(128.)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&ann.selected_text)
                                            .size(12.5)
                                            .color(p.body),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            });
                    }
                    ui.add_space(4.0);
                    ui.add_enabled_ui(own, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut ann.comment)
                                .desired_width(f32::INFINITY)
                                .desired_rows(4)
                                .hint_text(if is_zh {
                                    "添加批注笔记（Ctrl+S 保存，Esc 退出）…"
                                } else {
                                    "Add comment (Ctrl+S save, Esc close)…"
                                }),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            for (name, color) in ANNOTATION_COLORS {
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(24., 24.),
                                    egui::Sense::click(),
                                );
                                ui.painter().circle_filled(
                                    rect.center(),
                                    8.,
                                    hex_to_color32(color, 255),
                                );
                                if ann.color == color {
                                    ui.painter().circle_stroke(
                                        rect.center(),
                                        10.,
                                        egui::Stroke::new(1_f32, p.ink),
                                    );
                                }
                                if resp.on_hover_text(name).clicked() {
                                    ann.color = color.to_owned();
                                }
                            }
                        });
                    });
                    if !ann.selected_text.trim().is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .small_button(if is_zh { "翻译" } else { "Translate" })
                                .clicked()
                            {
                                action.ai_text = Some((
                                    crate::ai::clean_pdf_text(&ann.selected_text),
                                    true,
                                ));
                                done = true;
                            }
                            if ui
                                .small_button("AI")
                                .clicked()
                            {
                                let cleaned = crate::ai::clean_pdf_text(&ann.selected_text);
                                if !cleaned.is_empty() {
                                    self.ai_quote = Some((ann.page_index, cleaned));
                                    self.right_tab = ReaderRightTab::AskAi;
                                    self.focus_ai_input = true;
                                }
                                done = true;
                            }
                            if ui
                                .small_button(if is_zh { "AI 解释" } else { "AI explain" })
                                .clicked()
                            {
                                action.explain_text(&ann, true);
                                done = true;
                            }
                        });
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let save_clicked = own
                            && (primary_button_state(
                                ui,
                                p,
                                if is_zh { "保存" } else { "Save" },
                                can_save,
                                None,
                                None,
                            )
                            .on_hover_text("Ctrl+S")
                            .clicked()
                                || (can_save && ctrl_s_pressed));
                        if save_clicked {
                            ann.version += 1;
                            ann.updated_at = now();
                            ann.author_name = identity.user_name.clone();
                            ann.author_color = identity.user_color.clone();
                            action.new_annotation = Some(ann.clone());
                            done = true;
                        }
                        if (own || data.can_moderate)
                            && crate::theme::danger_button(
                                ui,
                                p,
                                if is_zh { "删除" } else { "Delete" },
                            )
                            .clicked()
                        {
                            action.delete_annotation_id = Some(ann.id.clone());
                            done = true;
                        }
                        if self.group_id.is_some()
                            && secondary_button(
                                ui,
                                p,
                                if is_zh {
                                    "发到聊天室讨论"
                                } else {
                                    "Discuss"
                                },
                            )
                            .clicked()
                        {
                            self.chat_ref_page = Some(ann.page_index);
                            self.chat_ref_ann_id = Some(ann.id.clone());
                            self.right_tab = ReaderRightTab::Chat;
                            done = true;
                        }
                    });
                });
            if open && !done {
                self.edit = Some(ann);
            }
        }
    }
}
