use super::*;
use crate::database::ai_history::{Turn, PAGE_SIZE};

fn turn(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    zh: bool,
    row: &Turn,
) -> Option<crate::evidence::Link> {
    let mut source = None;
    let scope = if row.thread.starts_with("reader:group:") {
        if zh {
            "群组 PDF"
        } else {
            "Group PDF"
        }
    } else if row.thread.starts_with("reader:community:") {
        if zh {
            "社区 PDF"
        } else {
            "Community PDF"
        }
    } else if row.thread.starts_with("reader:personal:") {
        if zh {
            "个人 PDF"
        } else {
            "Personal PDF"
        }
    } else if row.thread.starts_with("paper:") {
        if zh {
            "文库"
        } else {
            "Library"
        }
    } else if zh {
        "科研问答"
    } else {
        "General"
    };
    egui::Frame::NONE
        .fill(p.surface_input)
        .inner_margin(12)
        .stroke(egui::Stroke::new(1_f32, p.hairline_soft))
        .corner_radius(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(scope)
                        .size(11.5)
                        .color(p.primary_active),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Copy, p.muted, p.surface_card, None, 23.)
                        .on_hover_text(if zh { "复制问答" } else { "Copy exchange" })
                        .clicked()
                    {
                        ui.ctx().copy_text(format!(
                            "{}\n\n{}",
                            row.question,
                            row.answer.as_deref().unwrap_or("")
                        ));
                    }
                    ui.label(egui::RichText::new(&row.time).size(11.5).color(p.muted));
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&row.title).size(12.).color(p.muted),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&row.title);
                    });
                });
            });
            ui.add_space(2.);
            ui.add(
                egui::Label::new(egui::RichText::new(&row.question).strong().color(p.ink))
                    .wrap()
                    .selectable(true),
            );
            ui.add_space(5.);
            ui.label(
                egui::RichText::new(&row.model)
                    .size(11.5)
                    .color(p.primary_active),
            );
            if let Some(answer) = &row.answer {
                source = crate::evidence::ui::answer(ui, p, zh, answer, row.trace.as_ref(), 13.);
            } else {
                ui.weak(if zh {
                    "暂无已保存的回复"
                } else {
                    "No saved answer yet"
                });
            }
        });
    ui.add_space(3.);
    source
}

impl PaperApp {
    pub(super) fn history_window(&mut self, ctx: &egui::Context, p: &ThemePalette, zh: bool) {
        let h = &mut self.ai.history;
        if !h.open {
            return;
        }
        // Never transfer a pending clear confirmation to a newly selected tab.
        if h.key != self.ai.chat_paper_key {
            h.key.clone_from(&self.ai.chat_paper_key);
            h.offset = 0;
            h.confirm = false;
            h.refresh();
        }
        let mut open = !crate::theme::dialog_escape(ctx);
        let mut clear = None;
        let mut jump = None;
        let mut enabled = h.enabled;
        let mut copied_query = h.query.clone();
        let title = if zh { "AI 历史记录" } else { "AI history" };
        crate::theme::modal_window(ctx, p, title)
            .id(egui::Id::new("personal_ai_history"))
            .resizable(true).open(&mut open)
            .default_width(630.).min_width(460.)
            .constrain_to(ctx.screen_rect().shrink(12.))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let previous = h.all;
                    ui.selectable_value(&mut h.all,false,if zh { "当前对话" } else { "This conversation" });
                    ui.selectable_value(&mut h.all,true,if zh { "全部记录" } else { "All history" });
                    if h.all != previous {
                        h.offset = 0;
                        h.confirm = false;
                        h.refresh();
                    }
                    let edit = ui.add(egui::TextEdit::singleline(&mut copied_query).char_limit(200)
                        .desired_width(ui.available_width())
                        .hint_text(if zh { "搜索标题、提问或回复…" } else { "Search titles, questions or answers…" }));
                    if edit.changed() {
                        h.query = copied_query;
                        h.offset = 0;
                        h.confirm = false;
                        h.due = Some(Instant::now()+Duration::from_millis(170));
                    }
                });
                if let Some(due) = h.due {
                    if due <= Instant::now() {
                        h.load_page(&self.db, &self.identity.user_id);
                    } else {
                        ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
                    }
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut enabled, if zh { "保存新问答到本机" } else { "Save new chats locally" });
                    ui.label(egui::RichText::new(if zh {
                        "历史随文库备份。关闭记录会保留已有内容。"
                    } else {
                        "History is part of library backups. Turning this off keeps existing records."
                    }).size(11.5).color(p.muted));
                });
                if !h.error.is_empty() {
                    ui.colored_label(p.error, &h.error);
                }
                egui::ScrollArea::vertical()
                    .id_salt(("ai_history_list", &h.key, h.all, &h.query,h.offset))
                    .auto_shrink([false,false])
                    .max_height((ctx.screen_rect().height()-294.).clamp(195.,470.))
                    .show(ui, |ui| {
                        if h.rows.is_empty() {
                            ui.add_space(36.);
                            ui.vertical_centered(|ui| {
                                ui.weak(if h.query.trim().is_empty() {
                                    if zh { "暂无已保存的问答" } else { "No saved conversations" }
                                } else if zh { "没有找到匹配的问答" } else { "No matching conversations" });
                            });
                        }
                        for row in &h.rows {
                            if let Some(link)=turn(ui,p,zh,row) {jump=Some((row.thread.clone(),link));}
                        }
                    });
                ui.separator();
                if h.confirm {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(p.error, match (h.all,zh) {
                            (true,true) => "清空本机全部 AI 对话？包含未匹配搜索的记录。",
                            (true,false) => "Clear all local AI chats, including non-matching results?",
                            (false,true) => "清空整个当前对话？此操作无法撤销。",
                            (false,false) => "Clear this entire conversation? This cannot be undone.",
                        });
                        if secondary_button(ui,p,if zh { "取消" } else { "Cancel" }).clicked() { h.confirm=false; }
                        if danger_button(ui,p,if zh { "确认清空" } else { "Confirm" }).clicked() {
                            clear=Some(h.all);
                        }
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        if secondary_button_state(ui,p,if zh { "上一页" } else { "Previous" },h.offset>0,None).clicked() {
                            h.offset=h.offset.saturating_sub(PAGE_SIZE);
                            h.refresh();
                        }
                        ui.weak(format!("{}",h.offset/PAGE_SIZE+1));
                        if secondary_button_state(ui,p,if zh { "下一页" } else { "Next" },h.more,None).clicked() {
                            h.offset+=PAGE_SIZE;
                            h.refresh();
                        }
                        if !h.rows.is_empty() || !self.ai.chat_history.is_empty() {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui| {
                                let label = match (h.all,zh) {
                                    (true,true)=>"清空全部记录", (false,true)=>"清空当前对话",
                                    (true,false)=>"Clear all history", (false,false)=>"Clear conversation",
                                };
                                if danger_button(ui,p,label).clicked() { h.confirm=true; }
                            });
                        }
                    });
                }
            });
        h.open = open;
        if !open {
            h.rows.clear();
            h.query.clear();
            h.confirm = false;
        }
        if enabled != h.enabled {
            self.set_history_enabled(enabled);
        }
        if let Some((key, link)) = jump {
            self.follow_source_detached(&key, link);
            return;
        }
        if let Some(all) = clear {
            if let Err(e) = self.clear_saved_chat(all) {
                self.ai.history.error = e;
            } else {
                self.ai.history.open = false;
            }
        }
    }
}
