use super::*;
use crate::database::bookmarks::{Bookmark, Change};
use crate::icons::{icon_button, Icon};

#[derive(Default)]
pub(super) struct Editor {
    edit: Option<Bookmark>,
    confirm: Option<usize>,
    focus: bool,
    reveal: Option<usize>,
}

impl ReaderState {
    fn has_bookmark(&self) -> bool {
        self.bookmarks.iter().any(|b| b.page == self.current_page)
    }

    fn add_bookmark(&mut self, zh: bool, action: &mut ReaderAction) {
        if self.page_count == 0 || self.current_page >= self.page_count {
            return;
        }
        self.show_outline = true;
        self.left_tab = ReaderLeftTab::Bookmarks;
        let page = self.current_page;
        self.bookmark_editor = Editor {
            reveal: Some(page),
            ..Default::default()
        };
        if self.has_bookmark() {
            return;
        }
        let title = self
            .selection
            .as_ref()
            .filter(|s| s.page_index == page)
            .map(|s| s.selected_text.as_str())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                self.engine
                    .outline
                    .iter()
                    .find(|(t, n)| *n == page && !t.trim().is_empty())
                    .map(|(t, _)| t.as_str())
            })
            .map(|s| {
                s.split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(90)
                    .collect()
            })
            .unwrap_or_else(|| {
                if zh {
                    format!("第 {} 页", page + 1)
                } else {
                    format!("Page {}", page + 1)
                }
            });
        action.bookmark = Some(Change::Add(Bookmark { page, title }));
    }

    pub(super) fn bookmark_key(
        &mut self,
        ctx: &egui::Context,
        zh: bool,
        prefs: &ReaderPrefs,
        action: &mut ReaderAction,
    ) {
        if (!ctx.wants_keyboard_input() || ctx.memory(|m| m.has_focus(self.find_id())))
            && self.edit.is_none()
            && self.pending_note_pos.is_none()
            && prefs::shortcut_pressed(ctx, "Ctrl+B")
            && !prefs.uses_pressed_key(ctx)
        {
            self.add_bookmark(zh, action);
        }
    }

    pub(super) fn bookmark_button(&mut self, ui: &mut egui::Ui, p: &ThemePalette, zh: bool) {
        let active = self.show_outline && self.left_tab == ReaderLeftTab::Bookmarks;
        let color = if self.has_bookmark() {
            p.primary_active
        } else {
            p.ink
        };
        if icon_button(
            ui,
            Icon::Bookmark,
            color,
            p.surface_card,
            active.then_some(p.primary_tint),
            26.,
        )
        .on_hover_text(if zh {
            "个人书签 · Ctrl+B 收藏当前页"
        } else {
            "Personal bookmarks · Ctrl+B to add this page"
        })
        .clicked()
        {
            self.show_outline = !active;
            self.left_tab = ReaderLeftTab::Bookmarks;
        }
    }

    pub(super) fn bookmark_drawer(
        &mut self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        zh: bool,
        action: &mut ReaderAction,
    ) {
        let marked = self.has_bookmark();
        let label = match (zh, marked) {
            (true, true) => "已收藏当前页",
            (true, false) => "添加当前页书签",
            (false, true) => "Page bookmarked",
            (false, false) => "Bookmark this page",
        };
        if marked {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(16., 16.), egui::Sense::hover());
                crate::icons::paint_icon(ui.painter(), rect, Icon::Bookmark, p.primary_active);
                ui.label(egui::RichText::new(label).strong().color(p.ink));
            });
        } else if secondary_button_state(ui, p, label, self.page_count > 0, None)
            .on_hover_text("Ctrl+B")
            .clicked()
        {
            self.add_bookmark(zh, action);
        }
        ui.add_space(3.);
        ui.label(
            egui::RichText::new(if zh {
                "仅自己可见，保存在本机文库"
            } else {
                "Private to this local library"
            })
            .size(11.5)
            .color(p.muted),
        );
        ui.add_space(7.);
        let mut jump = None;
        let editor = &mut self.bookmark_editor;
        egui::ScrollArea::vertical()
            .id_salt(("personal-bookmarks", &self.paper_sha256, &self.group_id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.bookmarks.is_empty() {
                    ui.weak(if zh {
                        "按 Ctrl+B 收藏当前页。选中一段文字再添加，可用它作为书签名。"
                    } else {
                        "Press Ctrl+B to save a page. Select text first to use it as the title."
                    });
                }
                for bookmark in &self.bookmarks {
                    let page = bookmark.page;
                    let current = page == self.current_page;
                    let fill = if current {
                        p.primary_tint
                    } else {
                        p.surface_input
                    };
                    let item = egui::Frame::NONE
                        .fill(fill)
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .stroke(egui::Stroke::new(
                            1_f32,
                            if current { p.primary } else { p.hairline_soft },
                        ))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width().max(110.));
                            ui.push_id(page, |ui| {
                                if let Some(edit) = editor.edit.as_mut().filter(|e| e.page == page)
                                {
                                    let mut out = egui::TextEdit::singleline(&mut edit.title)
                                        .char_limit(120)
                                        .desired_width(ui.available_width())
                                        .show(ui);
                                    if std::mem::take(&mut editor.focus) {
                                        out.response.request_focus();
                                        out.state.cursor.set_char_range(Some(
                                            egui::text::CCursorRange::two(
                                                egui::text::CCursor::new(0),
                                                egui::text::CCursor::new(
                                                    edit.title.chars().count(),
                                                ),
                                            ),
                                        ));
                                        out.state.store(ui.ctx(), out.response.id);
                                    }
                                    let composing = crate::win_hooks::is_ime_composing();
                                    let mut save = !composing && out.response.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    let mut cancel = !composing
                                        && ui.input(|i| i.key_pressed(egui::Key::Escape));
                                    let valid = !edit.title.trim().is_empty();
                                    ui.horizontal(|ui| {
                                        save |= ui
                                            .add_enabled(
                                                valid,
                                                egui::Button::new(if zh {
                                                    "保存"
                                                } else {
                                                    "Save"
                                                })
                                                .small(),
                                            )
                                            .clicked();
                                        cancel |= ui
                                            .small_button(if zh { "取消" } else { "Cancel" })
                                            .clicked();
                                    });
                                    if save && valid {
                                        action.bookmark = Some(Change::Rename(Bookmark {
                                            page,
                                            title: edit.title.trim().to_owned(),
                                        }));
                                        editor.edit = None;
                                    } else if cancel {
                                        editor.edit = None;
                                    }
                                } else {
                                    ui.horizontal(|ui| {
                                        if ui
                                            .add(
                                                egui::Label::new(
                                                    egui::RichText::new(format!("p.{}", page + 1))
                                                        .size(11.5)
                                                        .color(p.primary_active),
                                                )
                                                .sense(egui::Sense::click()),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            jump = Some(page);
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if icon_button(
                                                    ui,
                                                    Icon::Trash,
                                                    p.muted,
                                                    p.surface_card,
                                                    None,
                                                    22.,
                                                )
                                                .on_hover_text(if zh {
                                                    "删除书签"
                                                } else {
                                                    "Remove bookmark"
                                                })
                                                .clicked()
                                                {
                                                    editor.confirm = Some(page);
                                                    editor.edit = None;
                                                }
                                                if ui
                                                    .small_button(if zh {
                                                        "改名"
                                                    } else {
                                                        "Rename"
                                                    })
                                                    .clicked()
                                                {
                                                    editor.edit = Some(Bookmark {
                                                        page,
                                                        title: bookmark.title.clone(),
                                                    });
                                                    editor.focus = true;
                                                    editor.confirm = None;
                                                }
                                            },
                                        );
                                    });
                                    if ui
                                        .add(
                                            egui::Label::new(
                                                egui::RichText::new(&bookmark.title)
                                                    .size(13.)
                                                    .color(p.ink),
                                            )
                                            .wrap()
                                            .sense(egui::Sense::click()),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(if zh {
                                            "跳到这一页"
                                        } else {
                                            "Go to this page"
                                        })
                                        .clicked()
                                    {
                                        jump = Some(page);
                                    }
                                    if editor.confirm == Some(page) {
                                        ui.horizontal_wrapped(|ui| {
                                            if ui
                                                .small_button(if zh {
                                                    "确认删除"
                                                } else {
                                                    "Remove"
                                                })
                                                .clicked()
                                            {
                                                action.bookmark = Some(Change::Remove(page));
                                                editor.confirm = None;
                                            }
                                            if ui
                                                .small_button(if zh { "取消" } else { "Cancel" })
                                                .clicked()
                                            {
                                                editor.confirm = None;
                                            }
                                        });
                                    }
                                }
                            });
                        });
                    if editor.reveal == Some(page) {
                        item.response.scroll_to_me(Some(egui::Align::Center));
                        editor.reveal = None;
                    }
                    ui.add_space(3.);
                }
            });
        if let Some(page) = jump {
            self.go_to(page, None);
        }
    }
}
