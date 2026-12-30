use super::*;
use crate::models::Collection;

enum Folder<'a> {
    All,
    Unfiled(&'a [&'a ReaderLibraryEntry]),
    Collection(&'a Collection, usize),
}

struct LibraryTree<'a> {
    data: &'a ReaderContent<'a>,
    by_folder: std::collections::HashMap<i64, Vec<&'a ReaderLibraryEntry>>,
    action: &'a mut ReaderAction,
    zh: bool,
    p: &'a ThemePalette,
}
impl LibraryTree<'_> {
    fn branch(&mut self, ui: &mut egui::Ui, folder: Folder<'_>) {
        let (id, name, count) = match folder {
            Folder::All => (
                (0, 0),
                if self.zh {
                    "全部文献"
                } else {
                    "All papers"
                },
                self.data.library_entries.len(),
            ),
            Folder::Unfiled(rows) => (
                (1, 0),
                if self.zh { "未分类" } else { "Unfiled" },
                rows.len(),
            ),
            Folder::Collection(c, _) => (
                (2, c.id),
                c.name.as_str(),
                self.data.collection_counts.get(&c.id).copied().unwrap_or(0),
            ),
        };
        let state = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            ui.id().with(("reader_folder", ui.ctx().viewport_id(), id)),
            matches!(folder, Folder::All) && self.data.collections.is_empty(),
        );
        let name = name.rsplit(" / ").next().unwrap_or(name);
        let mut clicked = false;
        let mut header = state.show_header(ui, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 25.), egui::Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(rect, 4., self.p.primary_tint);
            }
            crate::icons::paint_icon(
                ui.painter(),
                egui::Rect::from_center_size(
                    rect.left_center() + egui::vec2(9., 0.),
                    egui::vec2(15., 15.),
                ),
                crate::icons::Icon::Folder,
                self.p.primary,
            );
            let label = egui::Rect::from_min_max(
                rect.min + egui::vec2(22., 0.),
                rect.max - egui::vec2(30., 0.),
            );
            ui.painter()
                .with_clip_rect(label.intersect(ui.clip_rect()))
                .text(
                    label.left_center(),
                    egui::Align2::LEFT_CENTER,
                    name,
                    egui::FontId::proportional(13.),
                    self.p.ink,
                );
            ui.painter().text(
                rect.right_center(),
                egui::Align2::RIGHT_CENTER,
                count.to_string(),
                egui::FontId::proportional(12.),
                self.p.muted,
            );
            clicked = response.on_hover_text(name).clicked();
        });
        if clicked {
            header.toggle();
        }
        header.body_unindented(|ui| {
            if ui.available_width() < 210. {
                ui.spacing_mut().indent = 5.;
            }
            ui.indent(("folder_contents", id), |ui| match folder {
                Folder::All => {
                    for e in self.data.library_entries {
                        library_row(ui, e, self.p, self.zh, self.action);
                    }
                }
                Folder::Unfiled(rows) => {
                    for e in rows {
                        library_row(ui, e, self.p, self.zh, self.action);
                    }
                }
                Folder::Collection(c, depth) => {
                    if depth < 64 {
                        for child in self
                            .data
                            .collections
                            .iter()
                            .filter(|child| child.parent_id == Some(c.id))
                        {
                            self.branch(ui, Folder::Collection(child, depth + 1));
                        }
                    }
                    if let Some(entries) = self.by_folder.get(&c.id) {
                        for e in entries {
                            library_row(ui, e, self.p, self.zh, self.action);
                        }
                    }
                }
            });
        });
    }
}
fn library_row(
    ui: &mut egui::Ui,
    entry: &ReaderLibraryEntry,
    p: &ThemePalette,
    is_zh: bool,
    action: &mut ReaderAction,
) {
    let fill = if entry.is_active {
        p.primary_tint
    } else {
        p.surface_input
    };
    let stroke = if entry.is_active {
        egui::Stroke::new(1.2_f32, p.primary)
    } else {
        egui::Stroke::new(1.0_f32, p.hairline_soft)
    };
    let frame = egui::Frame::NONE
        .fill(fill)
        .stroke(stroke)
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width((ui.available_width() - 4.0).max(120.0));
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&entry.title)
                        .size(12.0)
                        .strong()
                        .color(if entry.has_pdf { p.ink } else { p.muted_soft }),
                )
                .wrap(),
            );
            ui.horizontal(|ui| {
                if !entry.year.trim().is_empty() {
                    ui.label(egui::RichText::new(&entry.year).size(10.5).color(p.muted));
                }
                if entry.is_active {
                    ui.label(
                        egui::RichText::new(if is_zh { "当前阅读" } else { "Active" })
                            .size(10.5)
                            .color(p.primary_active),
                    );
                } else if entry.is_open {
                    ui.label(
                        egui::RichText::new(if is_zh { "已打开" } else { "Open" })
                            .size(10.5)
                            .color(p.success),
                    );
                } else if !entry.has_pdf {
                    ui.label(
                        egui::RichText::new(if is_zh { "无 PDF" } else { "No PDF" })
                            .size(10.5)
                            .color(p.muted_soft),
                    );
                }
            });
        });
    let resp = ui.interact(
        frame.response.rect,
        ui.id().with(("reader_lib_item", entry.id)),
        egui::Sense::click(),
    );
    if resp.clicked() && entry.has_pdf {
        action.open_library_paper_id = Some(entry.id);
    }
    ui.add_space(4.);
}

impl ReaderState {
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        p: &ThemePalette,
        is_zh: bool,
        data: ReaderContent<'_>,
        reference: Option<Reference<'_>>,
    ) -> ReaderAction {
        let mut action = ReaderAction::default();
        let original_page = self.current_page;
        let leading = self.is_presenter;
        self.engine.poll(ctx);
        if self.page_count == 0 && self.engine.count > 0 {
            self.page_count = self.engine.count;
            let offset = self.restore_offset;
            let mark = self.source.take();
            let focus = self.focus_rect;
            self.go_to(self.current_page, self.selected_annotation_id.clone());
            self.restore_offset = offset;
            self.focus_rect = focus;
            self.source = mark.filter(|s| s.page == self.current_page);
        }
        if !data.block_reader_keys && !crate::win_hooks::is_ime_composing() {
            if self.source.is_some()
                && !self.find.open
                && !ctx.wants_keyboard_input()
                && self.edit.is_none()
                && self.pending_note_pos.is_none()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                self.source = None;
            }
            self.find_key(ctx, data.prefs);
            self.bookmark_key(ctx, is_zh, data.prefs, &mut action);
        }
        self.toolbar(ctx, p, is_zh, &data, &mut action);
        self.find_strip(ctx, p, is_zh, &data);
        self.source_strip(ctx, p, is_zh);
        if self.show_outline {
            egui::SidePanel::left("pdf_outline")
                .default_width(248.)
                .width_range(190.0..=360.0)
                .frame(egui::Frame::NONE.fill(p.sidebar).inner_margin(12))
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        ui.spacing_mut().button_padding.x = 4.;
                        if ui
                            .selectable_label(
                                self.left_tab == ReaderLeftTab::Library,
                                if is_zh {
                                    format!("文库 ({})", data.library_entries.len())
                                } else if ui.available_width() < 240. {
                                    "Library".into()
                                } else {
                                    format!("Library ({})", data.library_entries.len())
                                },
                            )
                            .clicked()
                        {
                            self.left_tab = ReaderLeftTab::Library;
                        }
                        if ui
                            .selectable_label(
                                self.left_tab == ReaderLeftTab::Outline,
                                if is_zh { "文档大纲" } else { "Outline" },
                            )
                            .clicked()
                        {
                            self.left_tab = ReaderLeftTab::Outline;
                        }
                        if ui
                            .selectable_label(
                                self.left_tab == ReaderLeftTab::Bookmarks,
                                if is_zh { "书签" } else { "Bookmarks" },
                            )
                            .clicked()
                        {
                            self.left_tab = ReaderLeftTab::Bookmarks;
                        }
                    });
                    ui.separator();
                    ui.add_space(4.);

                    match self.left_tab {
                        ReaderLeftTab::Library => {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.library_search)
                                    .desired_width(ui.available_width())
                                    .hint_text(if is_zh {
                                        "搜索文库论文…"
                                    } else {
                                        "Search library…"
                                    }),
                            );
                            ui.add_space(6.);
                            let q = self.library_search.trim().to_ascii_lowercase();
                            egui::ScrollArea::vertical()
                                .id_salt(("reader_library_drawer", ctx.viewport_id()))
                                .show(ui, |ui| {
                                    if q.is_empty() {
                                        let mut by_folder = std::collections::HashMap::<
                                            i64,
                                            Vec<&ReaderLibraryEntry>,
                                        >::new(
                                        );
                                        let mut unfiled = Vec::new();
                                        for entry in data.library_entries {
                                            if entry.collection_ids.is_empty() {
                                                unfiled.push(entry);
                                            }
                                            for id in &entry.collection_ids {
                                                by_folder.entry(*id).or_default().push(entry);
                                            }
                                        }
                                        let mut tree = LibraryTree {
                                            data: &data,
                                            by_folder,
                                            action: &mut action,
                                            zh: is_zh,
                                            p,
                                        };
                                        tree.branch(ui, Folder::All);
                                        for c in data
                                            .collections
                                            .iter()
                                            .filter(|c| c.parent_id.is_none())
                                        {
                                            tree.branch(ui, Folder::Collection(c, 0));
                                        }
                                        if !unfiled.is_empty() && !data.collections.is_empty() {
                                            tree.branch(ui, Folder::Unfiled(&unfiled));
                                        }
                                    } else {
                                        for entry in data.library_entries.iter().filter(|entry| {
                                            entry.title.to_ascii_lowercase().contains(&q)
                                                || entry.year.contains(&q)
                                        }) {
                                            library_row(ui, entry, p, is_zh, &mut action);
                                        }
                                    }
                                });
                        }
                        ReaderLeftTab::Bookmarks => self.bookmark_drawer(ui, p, is_zh, &mut action),
                        ReaderLeftTab::Outline => {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                if self.engine.outline.is_empty() {
                                    ui.weak(if is_zh {
                                        "此文档没有大纲，按页浏览"
                                    } else {
                                        "No outline. Browse by page."
                                    });
                                    egui::ScrollArea::vertical()
                                        .id_salt("page_numbers")
                                        .max_height(ui.ctx().screen_rect().height() - 180.)
                                        .show_rows(ui, 24., self.page_count, |ui, range| {
                                            for page in range {
                                                if ui
                                                    .selectable_label(
                                                        page == self.current_page,
                                                        format!("p.{}", page + 1),
                                                    )
                                                    .clicked()
                                                {
                                                    self.go_to(page, None);
                                                }
                                            }
                                        });
                                } else {
                                    let mut jump = None;
                                    for (label, page) in &self.engine.outline {
                                        if ui
                                            .selectable_label(
                                                *page == self.current_page,
                                                format!("{}  ·  {}", page + 1, label),
                                            )
                                            .clicked()
                                        {
                                            jump = Some(*page);
                                        }
                                    }
                                    if let Some(page) = jump {
                                        self.go_to(page, None);
                                    }
                                }
                            });
                        }
                    }
                });
        }
        if self.follow_presenter && self.room_id.is_some() {
            egui::TopBottomPanel::top("reader_follow")
                .frame(
                    egui::Frame::NONE
                        .fill(p.surface_card)
                        .inner_margin(egui::Margin::symmetric(12, 4)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(if is_zh { "跟随成员" } else { "Follow" });
                        let active = |m: &&OnlineMember| {
                            m.user_id != data.identity.user_id && m.active_paper_id == self.room_id
                        };
                        let current = data
                            .online_members
                            .iter()
                            .filter(active)
                            .find(|m| Some(&m.user_id) == self.follow_user_id.as_ref());
                        let mut target = self.follow_user_id.clone();
                        egui::ComboBox::from_id_salt("follow_member")
                            .selected_text(current.map_or(
                                if target.is_some() {
                                    "等待成员上线"
                                } else {
                                    "下一位带读者"
                                },
                                |m| &m.user_name,
                            ))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut target, None, "下一位带读者");
                                for m in data.online_members.iter().filter(active) {
                                    ui.selectable_value(
                                        &mut target,
                                        Some(m.user_id.clone()),
                                        &m.user_name,
                                    );
                                }
                            });
                        if target != self.follow_user_id {
                            self.follow_member(target, data.online_members);
                        }
                        ui.weak(if is_zh {
                            "带读者翻页时同步，取消勾选即可独立阅读。"
                        } else {
                            "Uncheck Follow to read independently."
                        });
                    });
                });
        }
        if let Some(reference) = reference {
            reference.show(ctx, p, is_zh, &mut action);
        } else {
            self.side_panel(ctx, p, is_zh, &data, &mut action);
        }
        self.canvas(ctx, p, is_zh, &data, &mut action);
        self.annotation_editor(ctx, p, is_zh, &data, &mut action);
        if original_page != self.current_page {
            action.page_changed = Some(self.current_page);
        }
        if self.is_presenter && (!leading || action.page_changed.is_some()) {
            action.broadcast_follow_page = Some(self.current_page);
        }
        action
    }

    pub(super) fn adjust_zoom(&mut self, amount: f32) {
        let old_zoom = self.zoom;
        self.fit_width = false;
        self.zoom = (self.zoom + amount).clamp(0.45, 2.5);
        if (self.zoom - old_zoom).abs() > 0.0005 && old_zoom > 0.01 {
            let next_y = (self.last_orig_scroll_y * (self.zoom / old_zoom)).max(0.0);
            self.sync_orig_scroll_y = Some(next_y);
            if self.show_bilingual_split {
                self.sync_trans_scroll_y = Some(next_y);
            }
        }
    }

    fn toolbar(
        &mut self,
        ctx: &egui::Context,
        p: &ThemePalette,
        is_zh: bool,
        data: &ReaderContent<'_>,
        action: &mut ReaderAction,
    ) {
        let prefs = data.prefs;
        egui::TopBottomPanel::top("reader_toolbar")
            .frame(
                egui::Frame::NONE
                    .fill(p.sidebar)
                    .inner_margin(egui::Margin::symmetric(12, 7)),
            )
            .show(ctx, |ui| {
                // Register background drag/double-click BEFORE child widgets so every button is clickable!
                let bar_rect = egui::Rect::from_min_size(
                    ui.max_rect().min - egui::vec2(12.0, 7.0),
                    egui::vec2(ui.max_rect().width() + 24.0, 38.0),
                );
                crate::theme::titlebar_drag_behavior(ctx, bar_rect, ui);
                // Row 1: Navigation + Multi-document Tabs + External actions + Window Controls
                ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    if ctx.viewport_id() == egui::ViewportId::ROOT {
                        use crate::theme::Workspace;
                        match crate::theme::workspace_buttons(ui, p, is_zh, None) {
                            Some(Workspace::Library) => action.to_library = true,
                            Some(Workspace::Groups) => action.to_group = true,
                            None => {}
                        }
                        if secondary_button(ui, p, if is_zh { "独立窗口" } else { "Pop out" })
                            .clicked()
                        {
                            action.detach = true;
                        }
                    }
                    ui.menu_button(if is_zh { "分屏" } else { "Split" }, |ui| {
                        ui.set_max_width(350.);
                        ui.weak(if is_zh {
                            "选择另一篇文献并排阅读"
                        } else {
                            "Choose a paper to compare"
                        });
                        egui::ScrollArea::vertical()
                            .max_height(320.)
                            .show(ui, |ui| {
                                for (idx, tab) in
                                    data.open_tabs.iter().enumerate().filter(|(_, t)| !t.active)
                                {
                                    if ui
                                        .add(egui::Button::new(&tab.title).truncate())
                                        .on_hover_text(&tab.title)
                                        .clicked()
                                    {
                                        action.split_tab = Some(idx);
                                        ui.close_menu();
                                    }
                                }
                                let mut first = true;
                                for entry in data
                                    .library_entries
                                    .iter()
                                    .filter(|e| e.has_pdf && !e.is_open)
                                {
                                    if first {
                                        ui.separator();
                                        ui.weak(if is_zh { "全部文献" } else { "Library" });
                                        first = false;
                                    }
                                    if ui
                                        .add(egui::Button::new(&entry.title).truncate())
                                        .on_hover_text(&entry.title)
                                        .clicked()
                                    {
                                        action.split_with = Some(entry.id);
                                        ui.close_menu();
                                    }
                                }
                                if first && data.open_tabs.len() < 2 {
                                    ui.label(if is_zh {
                                        "请先从文库或群组再打开一篇 PDF"
                                    } else {
                                        "Open another PDF in a tab first."
                                    });
                                }
                            });
                    });
                    if ui
                        .selectable_label(
                            self.show_outline,
                            if is_zh { "文库目录" } else { "Library" },
                        )
                        .on_hover_text(if is_zh {
                            "直接浏览本地文库并多标签打开论文，或查看文档大纲"
                        } else {
                            "Browse library papers or PDF outline"
                        })
                        .clicked()
                    {
                        self.show_outline = !self.show_outline;
                    }
                    self.find_button(ui, p, is_zh);
                    self.bookmark_button(ui, p, is_zh);
                    ui.separator();

                    // Multi-document tab strip (pixel-aligned 28px fixed height tabs)
                    let reserve = if self.group_id.is_some() { 515. } else { 265. };
                    let tab_area_w = (ui.available_width() - reserve).max(78.);
                    ui.allocate_ui_with_layout(
                        egui::vec2(tab_area_w, 28.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            egui::ScrollArea::horizontal()
                                .id_salt(("reader_open_tabs", ctx.viewport_id()))
                                .max_height(28.0)
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| {
                                    ui.with_layout(
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.set_height(28.0);
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            for (idx, tab) in data.open_tabs.iter().enumerate() {
                                                let short: String =
                                                    tab.title.chars().take(24).collect();
                                                let display = if tab.title.chars().count() > 24 {
                                                    format!("{short}…")
                                                } else {
                                                    short
                                                };
                                                let text_color =
                                                    if tab.active { p.ink } else { p.muted };
                                                let galley = ui.painter().layout_no_wrap(
                                                    display,
                                                    egui::FontId::proportional(12.0),
                                                    text_color,
                                                );
                                                let tab_w =
                                                    (galley.size().x + 36.0).clamp(96.0, 215.0);
                                                let (rect, resp) = ui.allocate_exact_size(
                                                    egui::vec2(tab_w, 28.0),
                                                    egui::Sense::click_and_drag(),
                                                );
                                                let close_rect = egui::Rect::from_center_size(
                                                    egui::pos2(
                                                        rect.right() - 13.0,
                                                        rect.center().y,
                                                    ),
                                                    egui::vec2(18.0, 18.0),
                                                );
                                                let close_resp = ui.interact(
                                                    close_rect,
                                                    ui.id().with(("reader_tab_close", idx)),
                                                    egui::Sense::click(),
                                                );
                                                let fill = if tab.active {
                                                    p.canvas
                                                } else if resp.hovered() {
                                                    p.surface_input
                                                } else {
                                                    p.surface_card
                                                };
                                                let stroke = egui::Stroke::new(
                                                    1.0_f32,
                                                    if tab.active { p.primary } else { p.hairline },
                                                );
                                                ui.painter().rect(
                                                    rect,
                                                    egui::CornerRadius::same(7),
                                                    fill,
                                                    stroke,
                                                    egui::StrokeKind::Inside,
                                                );
                                                let text_clip = egui::Rect::from_min_max(
                                                    egui::pos2(rect.left() + 9.0, rect.top()),
                                                    egui::pos2(rect.right() - 24.0, rect.bottom()),
                                                );
                                                ui.painter().with_clip_rect(text_clip).galley(
                                                    egui::pos2(
                                                        rect.left() + 9.0,
                                                        rect.center().y - galley.size().y * 0.5,
                                                    ),
                                                    galley,
                                                    text_color,
                                                );
                                                if close_resp.hovered() {
                                                    ui.painter().circle_filled(
                                                        close_rect.center(),
                                                        8.0,
                                                        p.surface_card,
                                                    );
                                                }
                                                ui.painter().text(
                                                    close_rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    "×",
                                                    egui::FontId::proportional(12.5),
                                                    if close_resp.hovered() {
                                                        p.ink
                                                    } else {
                                                        p.muted_soft
                                                    },
                                                );
                                                if tab.active
                                                    && ctx.viewport_id() == egui::ViewportId::ROOT
                                                    && resp.dragged()
                                                    && resp.drag_delta().y.abs() > 24.
                                                {
                                                    action.detach = true;
                                                }
                                                if close_resp.clicked() {
                                                    action.close_tab = Some(idx);
                                                } else if resp.on_hover_text(&tab.title).clicked()
                                                    && !tab.active
                                                {
                                                    action.switch_tab = Some(idx);
                                                }
                                            }
                                        },
                                    );
                                });
                        },
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ctx.viewport_id() == egui::ViewportId::ROOT {
                            crate::theme::window_controls(ui, ctx, p);
                        }
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(2.0);
                        if secondary_button(
                            ui,
                            p,
                            if is_zh {
                                "用外部程序打开"
                            } else {
                                "Open externally"
                            },
                        )
                        .clicked()
                        {
                            action.open_external = true;
                        }
                        if self.room_id.is_some() {
                            if secondary_button(ui, p, if is_zh { "邀请共读" } else { "Invite" })
                                .clicked()
                            {
                                self.show_invite_popup = !self.show_invite_popup;
                            }
                            if ui
                                .checkbox(
                                    &mut self.is_presenter,
                                    if is_zh { "带读翻页" } else { "Lead" },
                                )
                                .changed()
                                && self.is_presenter
                            {
                                self.follow_presenter = false;
                                self.follow_user_id = None;
                            }
                            if ui
                                .checkbox(
                                    &mut self.follow_presenter,
                                    if is_zh { "跟随翻页" } else { "Follow" },
                                )
                                .changed()
                                && self.follow_presenter
                            {
                                self.is_presenter = false;
                            }
                        }
                    });
                });
                ui.add_space(5.);
                ui.horizontal_wrapped(|ui| {
                    if secondary_button_state(ui, p, "<", self.current_page > 0, None).clicked() {
                        self.go_to(self.current_page - 1, None);
                    }
                    let jump = ui.add(
                        egui::TextEdit::singleline(&mut self.page_jump_input).desired_width(44.),
                    );
                    if jump.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let page = self
                            .page_jump_input
                            .trim()
                            .parse::<usize>()
                            .unwrap_or(self.current_page + 1);
                        self.go_to(page.saturating_sub(1), None);
                    }
                    ui.label(
                        egui::RichText::new(format!("/ {}", self.page_count))
                            .size(12.5)
                            .color(p.muted),
                    );
                    if secondary_button_state(
                        ui,
                        p,
                        ">",
                        self.current_page + 1 < self.page_count,
                        None,
                    )
                    .clicked()
                    {
                        self.go_to(self.current_page + 1, None);
                    }
                    ui.separator();
                    if secondary_button(ui, p, "-").clicked() {
                        self.adjust_zoom(-0.25);
                    }
                    ui.label(
                        egui::RichText::new(format!("{:.0}%", self.zoom * 100.))
                            .size(12.)
                            .color(p.muted),
                    );
                    if secondary_button(ui, p, "+").clicked() {
                        self.adjust_zoom(0.25);
                    }
                    if ui
                        .selectable_label(
                            self.fit_width,
                            if is_zh { "适应宽度" } else { "Fit width" },
                        )
                        .clicked()
                    {
                        self.fit_width = !self.fit_width;
                    }
                    ui.separator();
                    for (tool, zh, en, key) in [
                        (ReaderTool::Pan, "浏览", "View", prefs.key_pan.as_str()),
                        (
                            ReaderTool::Highlight,
                            "高亮",
                            "Highlight",
                            prefs.key_highlight.as_str(),
                        ),
                        (
                            ReaderTool::Underline,
                            "下划线",
                            "Underline",
                            prefs.key_underline.as_str(),
                        ),
                        (
                            ReaderTool::Strikeout,
                            "删除线",
                            "Strike",
                            prefs.key_strikeout.as_str(),
                        ),
                        (ReaderTool::Area, "框选", "Area", prefs.key_area.as_str()),
                        (ReaderTool::Note, "便利贴", "Note", prefs.key_note.as_str()),
                    ] {
                        let base = if is_zh { zh } else { en };
                        if ui
                            .selectable_label(self.tool == tool, base)
                            .on_hover_text(if is_zh {
                                format!("快捷键：{key}（可在「设置 -> 阅读与快捷键」自定义）")
                            } else {
                                format!("Shortcut: {key}")
                            })
                            .clicked()
                        {
                            self.tool = tool;
                            self.drag_start = None;
                            self.trans_drag_start = None;
                        }
                    }
                    for (name, hex) in ANNOTATION_COLORS {
                        let (r, resp) =
                            ui.allocate_exact_size(egui::vec2(18., 18.), egui::Sense::click());
                        ui.painter()
                            .circle_filled(r.center(), 7., hex_to_color32(hex, 255));
                        if self.active_color == hex {
                            ui.painter().circle_stroke(
                                r.center(),
                                8.5,
                                egui::Stroke::new(1.5_f32, p.ink),
                            );
                        }
                        if resp.on_hover_text(name).clicked() {
                            self.active_color = hex.to_owned();
                        }
                    }
                });
            });
        if !ctx.wants_keyboard_input() && !data.block_reader_keys {
            if prefs::shortcut_pressed(ctx, &prefs.key_undo) {
                action.undo_annotation = true;
            } else if prefs::shortcut_pressed(ctx, &prefs.key_redo)
                || prefs::shortcut_pressed(ctx, "Ctrl+Shift+Z")
            {
                action.redo_annotation = true;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape))
                && self.edit.is_none()
                && self.pending_note_pos.is_none()
            {
                if self.model_picker_open {
                    self.model_picker_open = false;
                } else if self.show_invite_popup {
                    self.show_invite_popup = false;
                } else if self.selection.is_some() {
                    self.selection = None;
                } else if self.tool != ReaderTool::Pan {
                    self.tool = ReaderTool::Pan;
                    self.drag_start = None;
                    self.drag_page = None;
                    self.trans_drag_start = None;
                    self.trans_drag_page = None;
                } else if self.selected_annotation_id.is_some() {
                    self.selected_annotation_id = None;
                }
            }
            if ctx
                .input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
                && self.edit.is_none()
                && self.pending_note_pos.is_none()
            {
                if let Some(sel_id) = self.selected_annotation_id.clone() {
                    let allowed = data.annotations.iter().any(|a| {
                        a.id == sel_id
                            && a.deleted_at.is_none()
                            && (a.author_id == data.identity.user_id || data.can_moderate)
                    });
                    if allowed {
                        action.delete_annotation_id = Some(sel_id);
                        self.selected_annotation_id = None;
                    }
                }
            }
            if ctx
                .input(|i| i.key_pressed(egui::Key::PageUp) || i.key_pressed(egui::Key::ArrowLeft))
            {
                self.go_to(self.current_page.saturating_sub(1), None);
            }
            if ctx.input(|i| {
                i.key_pressed(egui::Key::PageDown) || i.key_pressed(egui::Key::ArrowRight)
            }) {
                self.go_to(self.current_page + 1, None);
            }

            // Selection-first shortcuts (when text is currently selected on the page)
            let has_sel = self
                .selection
                .as_ref()
                .is_some_and(|s| !s.selected_text.trim().is_empty());
            if has_sel {
                if prefs::shortcut_pressed(ctx, &prefs.key_copy) {
                    if let Some(sel) = &self.selection {
                        ctx.copy_text(crate::ai::clean_pdf_text(&sel.selected_text));
                    }
                } else if prefs::shortcut_pressed(ctx, &prefs.key_translate) {
                    if let Some(sel) = &self.selection {
                        action.ai_text =
                            Some((crate::ai::clean_pdf_text(&sel.selected_text), true));
                    }
                } else if prefs::shortcut_pressed(ctx, &prefs.key_ask_ai) {
                    if let Some(sel) = self.selection.take() {
                        let cleaned = crate::ai::clean_pdf_text(&sel.selected_text);
                        if !cleaned.is_empty() {
                            self.ai_quote = Some((sel.page_index, cleaned));
                            self.right_tab = ReaderRightTab::AskAi;
                            self.focus_ai_input = true;
                        }
                    }
                } else if prefs::shortcut_pressed(ctx, &prefs.key_explain) {
                    if let Some(sel) = &self.selection {
                        action.explain_text(sel, !self.selection_on_translated);
                    }
                } else if prefs::shortcut_pressed(ctx, &prefs.key_highlight) {
                    if let Some(mut sel) = self.selection.take() {
                        sel.kind = ReaderTool::Highlight.kind_str().to_owned();
                        action.new_annotation = Some(sel);
                    }
                } else if prefs::shortcut_pressed(ctx, &prefs.key_underline) {
                    if let Some(mut sel) = self.selection.take() {
                        sel.kind = ReaderTool::Underline.kind_str().to_owned();
                        action.new_annotation = Some(sel);
                    }
                } else if prefs::shortcut_pressed(ctx, &prefs.key_strikeout) {
                    if let Some(mut sel) = self.selection.take() {
                        sel.kind = ReaderTool::Strikeout.kind_str().to_owned();
                        action.new_annotation = Some(sel);
                    }
                } else if prefs::shortcut_pressed(ctx, &prefs.key_note) {
                    if let Some(sel) = self.selection.take() {
                        if let Some(first) = sel.rects.first().copied() {
                            self.pending_note_pos = Some((sel.page_index, first));
                            self.note_draft = sel.selected_text;
                        }
                    }
                }
            } else {
                // Tool-switching shortcuts
                for (key, tool) in [
                    (prefs.key_pan.as_str(), ReaderTool::Pan),
                    (prefs.key_select.as_str(), ReaderTool::Select),
                    (prefs.key_highlight.as_str(), ReaderTool::Highlight),
                    (prefs.key_underline.as_str(), ReaderTool::Underline),
                    (prefs.key_strikeout.as_str(), ReaderTool::Strikeout),
                    (prefs.key_area.as_str(), ReaderTool::Area),
                    (prefs.key_note.as_str(), ReaderTool::Note),
                ] {
                    if prefs::shortcut_pressed(ctx, key) {
                        self.tool = tool;
                        self.drag_start = None;
                        break;
                    }
                }
            }
        }
    }
}
