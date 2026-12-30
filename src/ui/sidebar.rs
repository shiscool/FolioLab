use super::paper_list::centered_row;
use super::*;

fn focus_collection_input(response: &egui::Response, parent: Option<i64>) {
    let key = egui::Id::new("focus_new_collection");
    if response.ctx.data_mut(|d| d.get_temp::<Option<i64>>(key)) == Some(parent) {
        response.ctx.data_mut(|d| d.remove::<Option<i64>>(key));
        response.request_focus();
        response.scroll_to_me(Some(egui::Align::Center));
    }
}

impl PaperApp {
    pub(super) fn sidebar(&mut self, ctx: &egui::Context, p: ThemePalette, is_zh: bool) {
        // Left navigation rail: completely hides (0 px!) when collapsed, just like Antigravity
        if !self.sidebar_collapsed {
            let panel_resp = egui::SidePanel::left("collections")
                .resizable(false)
                .show_separator_line(false)
                .exact_width(self.left_sidebar_width.clamp(172.0, 360.0))
                .frame(
                    egui::Frame::NONE
                        .fill(p.sidebar)
                        .inner_margin(egui::Margin {
                            left: 10,
                            right: 10,
                            top: 12,
                            bottom: 0,
                        }),
                )
                .show(ctx, |ui| {
                    let panel_w = ui.available_width();
                    ui.set_max_width(panel_w);
                    ui.style_mut().spacing.scroll.floating = true;
                    self.wallpaper.paint_on_region(
                        ctx,
                        ui.painter(),
                        ui.max_rect().expand2(egui::vec2(10.0, 12.0)),
                        crate::wallpaper::WallpaperRegion::Left,
                        &p,
                        self.dark_mode,
                    );
                    let p = if self
                        .wallpaper
                        .is_active_on(crate::wallpaper::WallpaperRegion::Left)
                    {
                        crate::theme::apply_wallpaper_panel_visuals(ui, &p, self.dark_mode)
                    } else {
                        p
                    };
                    // Bottom pinned icon-only `⚙` Settings pill (Image #6 unified) + optional quiet update pill
                    egui::TopBottomPanel::bottom("sidebar_footer")
                        .show_separator_line(false)
                        .exact_height(32.0)
                        .frame(
                            egui::Frame::NONE
                                .fill(egui::Color32::TRANSPARENT)
                                .inner_margin(egui::Margin::ZERO),
                        )
                        .show_inside(ui, |ui| {
                            let update_tag = self
                                .available_update
                                .as_ref()
                                .map(|info| info.tag_name.clone());
                            centered_row(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let (gear_rect, gear_resp) = ui.allocate_exact_size(
                                    egui::vec2(28.0, 26.0),
                                    egui::Sense::click(),
                                );
                                if ui.is_rect_visible(gear_rect) {
                                    let bg = if self.show_settings_modal {
                                        p.primary_tint
                                    } else if gear_resp.hovered() {
                                        p.surface_card
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    };
                                    if bg != egui::Color32::TRANSPARENT {
                                        ui.painter().rect_filled(
                                            gear_rect,
                                            egui::CornerRadius::same(7),
                                            bg,
                                        );
                                    }
                                    paint_icon(
                                        ui.painter(),
                                        egui::Rect::from_center_size(
                                            gear_rect.center(),
                                            egui::vec2(16.0, 16.0),
                                        ),
                                        Icon::Settings,
                                        if self.show_settings_modal || gear_resp.hovered() {
                                            p.ink
                                        } else {
                                            p.muted
                                        },
                                    );
                                }
                                if gear_resp
                                    .on_hover_text(if is_zh {
                                        "设置 (Ctrl+,)"
                                    } else {
                                        "Settings (Ctrl+,)"
                                    })
                                    .clicked()
                                {
                                    self.show_settings_modal = true;
                                }

                                if let Some(tag) = update_tag {
                                    let badge_text = if is_zh { "有新版本" } else { "Update" };
                                    let badge_galley = ui.painter().layout_no_wrap(
                                        badge_text.to_owned(),
                                        egui::FontId::proportional(TEXT_XS),
                                        p.primary,
                                    );
                                    let badge_w = (badge_galley.size().x + 22.0).max(58.0);
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(badge_w, 22.0),
                                        egui::Sense::click(),
                                    );
                                    if ui.is_rect_visible(rect) {
                                        let bg = if resp.hovered() {
                                            p.primary_tint.gamma_multiply(1.15)
                                        } else {
                                            p.primary_tint
                                        };
                                        ui.painter().rect(
                                            rect,
                                            egui::CornerRadius::same(RADIUS_PILL),
                                            bg,
                                            egui::Stroke::new(1.0_f32, p.primary),
                                            egui::StrokeKind::Inside,
                                        );
                                        ui.painter().circle_filled(
                                            egui::pos2(rect.left() + 8.5, rect.center().y),
                                            3.0,
                                            p.primary,
                                        );
                                        ui.painter().text(
                                            egui::pos2(rect.left() + 15.0, rect.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            badge_text,
                                            egui::FontId::proportional(TEXT_XS),
                                            p.primary,
                                        );
                                    }
                                    if resp
                                        .on_hover_text(if is_zh {
                                            format!("发现新版本 {tag}，点击查看更新详情")
                                        } else {
                                            format!("New version {tag} available — click to view")
                                        })
                                        .clicked()
                                    {
                                        self.show_update_modal = true;
                                    }
                                }
                            });
                        });

                    let collapsible_header = |ui: &mut egui::Ui, label: &str, open: &mut bool| {
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 22.0),
                            egui::Sense::click(),
                        );
                        if ui.is_rect_visible(rect) {
                            let cx = rect.left() + 5.0;
                            let cy = rect.center().y;
                            let stroke = egui::Stroke::new(
                                1.3_f32,
                                if resp.hovered() { p.ink } else { p.muted_soft },
                            );
                            if *open {
                                ui.painter().line_segment(
                                    [egui::pos2(cx - 3.0, cy - 1.5), egui::pos2(cx, cy + 2.0)],
                                    stroke,
                                );
                                ui.painter().line_segment(
                                    [egui::pos2(cx, cy + 2.0), egui::pos2(cx + 3.0, cy - 1.5)],
                                    stroke,
                                );
                            } else {
                                ui.painter().line_segment(
                                    [egui::pos2(cx - 1.5, cy - 3.0), egui::pos2(cx + 2.0, cy)],
                                    stroke,
                                );
                                ui.painter().line_segment(
                                    [egui::pos2(cx + 2.0, cy), egui::pos2(cx - 1.5, cy + 3.0)],
                                    stroke,
                                );
                            }
                            ui.painter().text(
                                egui::pos2(rect.left() + 14.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                label,
                                egui::FontId::proportional(11.5),
                                if resp.hovered() { p.ink } else { p.muted },
                            );
                        }
                        if resp.clicked() {
                            *open = !*open;
                        }
                    };

                    egui::ScrollArea::vertical()
                        .id_salt("sidebar_nav_scroll")
                        .max_width(panel_w)
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.set_max_width(panel_w);
                            collapsible_header(
                                ui,
                                tr(self.language, "library"),
                                &mut self.sidebar_library_open,
                            );
                            if self.sidebar_library_open {
                                ui.add_space(4.0);
                                let all_active = self.selected_collection.is_none()
                                    && self.status_filter.is_none()
                                    && self.tag_filter.is_none()
                                    && !self.show_trash
                                    && !self.show_recent
                                    && !self.show_duplicates;
                                let all_item = sidebar_nav_item(
                                    ui,
                                    &p,
                                    Icon::Library,
                                    all_active,
                                    tr(self.language, "all"),
                                    (self.counts.all > 0).then_some(self.counts.all),
                                );
                                if let Some(payload) = all_item.dnd_release_payload::<DragPapers>()
                                {
                                    if let Err(e) = self.remove_membership(&payload) {
                                        self.set_notice(NoticeKind::Error, e);
                                    }
                                }
                                if all_item.clicked() {

                                    self.selected_collection = None;
                                    self.status_filter = None;
                                    self.tag_filter = None;
                                    self.show_trash = false;
                                    self.show_recent = false;
                                    self.show_duplicates = false;
                                }
                                ui.add_space(2.0);
                                for (key, icon, recent, duplicates, trash, count) in [
                                    (
                                        "recent",
                                        Icon::Clock,
                                        true,
                                        false,
                                        false,
                                        self.counts.recent,
                                    ),
                                    (
                                        "to_read",
                                        Icon::Bookmark,
                                        false,
                                        false,
                                        false,
                                        self.counts.to_read,
                                    ),
                                    (
                                        "reading",
                                        Icon::BookOpen,
                                        false,
                                        false,
                                        false,
                                        self.counts.reading,
                                    ),
                                    (
                                        "read",
                                        Icon::CheckCircle,
                                        false,
                                        false,
                                        false,
                                        self.counts.read,
                                    ),
                                    (
                                        "duplicates",
                                        Icon::Copy,
                                        false,
                                        true,
                                        false,
                                        self.counts.duplicates,
                                    ),
                                    ("trash", Icon::Trash, false, false, true, self.counts.trash),
                                ] {
                                    let status = match key {
                                        "to_read" => Some("To read"),
                                        "reading" => Some("Reading"),
                                        "read" => Some("Read"),
                                        _ => None,
                                    };
                                    let active = self.selected_collection.is_none()
                                        && self.tag_filter.is_none()
                                        && self.show_recent == recent
                                        && self.show_duplicates == duplicates
                                        && self.show_trash == trash
                                        && status
                                            .map(|value| {
                                                self.status_filter.as_deref() == Some(value)
                                            })
                                            .unwrap_or(self.status_filter.is_none())
                                        && (recent || duplicates || trash || status.is_some());
                                    if sidebar_nav_item(
                                        ui,
                                        &p,
                                        icon,
                                        active,
                                        tr(self.language, key),
                                        (count > 0).then_some(count),
                                    )
                                    .clicked()
                                    {

                                        self.selected_collection = None;
                                        self.tag_filter = None;
                                        self.show_recent = recent;
                                        self.show_duplicates = duplicates;
                                        self.show_trash = trash;
                                        self.status_filter = status.map(str::to_owned);
                                    }
                                }
                            }

                            ui.add_space(10.0);

                            ui.add_space(10.0);
                            let col_hdr_rect = {
                                let before = ui.cursor().min;
                                collapsible_header(
                                    ui,
                                    tr(self.language, "collections"),
                                    &mut self.sidebar_collections_open,
                                );
                                egui::Rect::from_min_size(
                                    before,
                                    egui::vec2(ui.available_width(), 22.0),
                                )
                            };
                            let col_hdr_resp = ui.interact(
                                col_hdr_rect,
                                ui.id().with("collections_root_drop"),
                                egui::Sense::hover(),
                            );
                            let mut move_col_action: Option<(i64, Option<i64>)> = None;
                            if let Some(dragged_id) = col_hdr_resp.dnd_hover_payload::<i64>() {
                                if self
                                    .collections
                                    .iter()
                                    .any(|c| c.id == *dragged_id && c.parent_id.is_some())
                                {
                                    ui.painter().rect_stroke(
                                        col_hdr_rect,
                                        egui::CornerRadius::same(RADIUS_SM),
                                        egui::Stroke::new(1.5_f32, p.primary),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                            }
                            if let Some(dragged_id) = col_hdr_resp.dnd_release_payload::<i64>() {
                                move_col_action = Some((*dragged_id, None));
                            }
                            if self.sidebar_collections_open {
                                ui.add_space(3.0);
                                self.ai_sidebar(ui, &p, is_zh);
                                ui.add_space(4.0);
                                // Render hierarchical tree of collections (大合集 -> 小合集)
                                let all_cols = self.collections.clone();
                                let roots: Vec<Collection> = all_cols
                                    .iter()
                                    .filter(|c| {
                                        c.parent_id.is_none()
                                            || !all_cols
                                                .iter()
                                                .any(|pcol| Some(pcol.id) == c.parent_id)
                                    })
                                    .cloned()
                                    .collect();
                                let mut stack: Vec<(Collection, usize)> =
                                    roots.into_iter().rev().map(|c| (c, 0)).collect();
                                let mut visited = HashSet::new();
                                while let Some((collection, depth)) = stack.pop() {
                                    if !visited.insert(collection.id) {
                                        continue;
                                    }
                                    let children: Vec<Collection> = all_cols
                                        .iter()
                                        .filter(|c| c.parent_id == Some(collection.id))
                                        .cloned()
                                        .collect();
                                    let has_children = !children.is_empty();
                                    let is_expanded =
                                        self.expanded_collections.contains(&collection.id);
                                    if has_children && is_expanded {
                                        for child in children.into_iter().rev() {
                                            stack.push((child, depth + 1));
                                        }
                                    }

                                    let c_count = self
                                        .counts
                                        .collections
                                        .get(&collection.id)
                                        .copied()
                                        .unwrap_or(0);
                                    let has_pending = self
                                        .ai
                                        .pending_ai_links
                                        .iter()
                                        .any(|&(_, cid)| cid == collection.id);
                                    let selected = self.selected_collection == Some(collection.id);
                                    let display_name = self.collection_display_name(&collection);

                                    let indent = (depth.min(4) as f32) * 14.0;
                                    let desired = egui::vec2(ui.available_width(), 29.0);
                                    let (rect, response) = ui.allocate_exact_size(
                                        desired,
                                        egui::Sense::click_and_drag(),
                                    );
                                    if response.drag_started() {
                                        response.dnd_set_drag_payload(collection.id);
                                    }
                                    let paper_hover =
                                        response.dnd_hover_payload::<DragPapers>().is_some();
                                    if paper_hover {
                                        if let Some(payload) =
                                            response.dnd_release_payload::<DragPapers>()
                                        {
                                            self.transfer_papers(&payload, collection.id, false);
                                        }
                                    }
                                    let is_drop_target = paper_hover
                                        || response
                                            .dnd_hover_payload::<i64>()
                                            .is_some_and(|id| *id != collection.id);
                                    if let Some(dragged_id) = response.dnd_release_payload::<i64>()
                                    {
                                        if *dragged_id != collection.id {
                                            move_col_action =
                                                Some((*dragged_id, Some(collection.id)));
                                        }
                                    }
                                    let chevron_rect = egui::Rect::from_min_size(
                                        egui::pos2(rect.left() + 4.0 + indent, rect.top()),
                                        egui::vec2(16.0, rect.height()),
                                    );
                                    let chevron_resp = if has_children {
                                        Some(ui.interact(
                                            chevron_rect,
                                            ui.id().with(("col_tree_toggle", collection.id)),
                                            egui::Sense::click(),
                                        ))
                                    } else {
                                        None
                                    };
                                    if ui.is_rect_visible(rect) {
                                        let bg = if is_drop_target {
                                            p.primary_tint
                                        } else if selected {
                                            p.primary_tint
                                        } else if response.hovered()
                                            || chevron_resp.as_ref().is_some_and(|r| r.hovered())
                                        {
                                            p.surface_card
                                        } else {
                                            egui::Color32::TRANSPARENT
                                        };
                                        ui.painter().rect_filled(
                                            rect,
                                            egui::CornerRadius::same(RADIUS_MD),
                                            bg,
                                        );
                                        if is_drop_target {
                                            ui.painter().rect_stroke(
                                                rect,
                                                egui::CornerRadius::same(RADIUS_MD),
                                                egui::Stroke::new(1.5_f32, p.primary),
                                                egui::StrokeKind::Inside,
                                            );
                                        }
                                        if selected {
                                            let accent = egui::Rect::from_min_size(
                                                egui::pos2(rect.left() + 2.0, rect.top() + 5.0),
                                                egui::vec2(3.0, rect.height() - 10.0),
                                            );
                                            ui.painter().rect_filled(
                                                accent,
                                                egui::CornerRadius::same(2),
                                                p.primary,
                                            );
                                        }
                                        if has_children {
                                            let cx = chevron_rect.center().x;
                                            let cy = rect.center().y;
                                            let cs = egui::Stroke::new(1.3_f32, p.muted);
                                            if is_expanded {
                                                ui.painter().line_segment(
                                                    [
                                                        egui::pos2(cx - 3.0, cy - 1.5),
                                                        egui::pos2(cx, cy + 2.0),
                                                    ],
                                                    cs,
                                                );
                                                ui.painter().line_segment(
                                                    [
                                                        egui::pos2(cx, cy + 2.0),
                                                        egui::pos2(cx + 3.0, cy - 1.5),
                                                    ],
                                                    cs,
                                                );
                                            } else {
                                                ui.painter().line_segment(
                                                    [
                                                        egui::pos2(cx - 1.5, cy - 3.0),
                                                        egui::pos2(cx + 2.0, cy),
                                                    ],
                                                    cs,
                                                );
                                                ui.painter().line_segment(
                                                    [
                                                        egui::pos2(cx + 2.0, cy),
                                                        egui::pos2(cx - 1.5, cy + 3.0),
                                                    ],
                                                    cs,
                                                );
                                            }
                                        }
                                        let icon_x = rect.left() + 24.0 + indent;
                                        let icon_color = super::paper_list::folder_depth_color(depth, &p);
                                        paint_icon(
                                            ui.painter(),
                                            egui::Rect::from_center_size(
                                                egui::pos2(icon_x, rect.center().y),
                                                egui::vec2(14.0, 14.0),
                                            ),
                                            Icon::Folder,
                                            icon_color,
                                        );
                                        let right_pad = if c_count > 0 { 32.0 } else { 14.0 };
                                        let text_clip = egui::Rect::from_min_max(
                                            egui::pos2(icon_x + 12.0, rect.top()),
                                            egui::pos2(rect.right() - right_pad, rect.bottom()),
                                        );
                                        let galley = ui.painter().layout_no_wrap(
                                            display_name,
                                            egui::FontId::proportional(13.0),
                                            if selected { p.ink } else { p.body },
                                        );
                                        ui.painter().with_clip_rect(text_clip).galley(
                                            egui::pos2(
                                                icon_x + 12.0,
                                                rect.center().y - galley.size().y * 0.5,
                                            ),
                                            galley,
                                            if selected { p.ink } else { p.body },
                                        );
                                        if has_pending {
                                            ui.painter().circle_filled(
                                                egui::pos2(rect.right() - 26.0, rect.center().y),
                                                3.2,
                                                p.primary,
                                            );
                                        }
                                        if c_count > 0 {
                                            ui.painter().text(
                                                egui::pos2(rect.right() - 10.0, rect.center().y),
                                                egui::Align2::RIGHT_CENTER,
                                                c_count.to_string(),
                                                egui::FontId::proportional(11.5),
                                                if selected { p.primary } else { p.muted },
                                            );
                                        }
                                    }
                                    if chevron_resp.as_ref().is_some_and(|r| r.clicked()) {
                                        if is_expanded {
                                            self.expanded_collections.remove(&collection.id);
                                        } else {
                                            self.expanded_collections.insert(collection.id);
                                        }
                                    } else if response.clicked() {

                                        self.selected_collection = Some(collection.id);
                                        self.f2_focus_collection = true;
                                        // Unified with Group folder interaction:
                                        // first click selects & expands; second click on already-selected expanded folder collapses.
                                        if has_children {
                                            if selected && is_expanded {
                                                self.expanded_collections.remove(&collection.id);
                                            } else {
                                                self.expanded_collections.insert(collection.id);
                                            }
                                        }
                                        self.status_filter = None;
                                        self.tag_filter = None;
                                        self.show_trash = false;
                                        self.show_recent = false;
                                        self.show_duplicates = false;
                                    }
                                    response.context_menu(|ui| {
                                        crate::theme::apply_context_menu_style(ui, &p);
                                        if crate::theme::ctx_menu_item(
                                            ui,
                                            &p,
                                            if is_zh {
                                                "新建子合集"
                                            } else {
                                                "New sub-collection"
                                            },
                                            None,
                                            true,
                                        )
                                        .clicked()
                                        {
                                            self.new_subcollection_parent = Some(collection.id);
                                            self.new_subcollection_name.clear();
                                            self.expanded_collections.insert(collection.id);
                                            ui.close_menu();
                                        }
                                        let clip_n = self.clipboard_paper_ids.len();
                                        let paste_label = if clip_n > 0 {
                                            if self.clipboard_cut_source.is_some() {
                                                if is_zh {
                                                    format!("移动粘贴到此处 ({clip_n})")
                                                } else {
                                                    format!("Move-paste here ({clip_n})")
                                                }
                                            } else if is_zh {
                                                format!("粘贴文献到此处 ({clip_n})")
                                            } else {
                                                format!("Paste papers here ({clip_n})")
                                            }
                                        } else if is_zh {
                                            "粘贴文献到此处".to_owned()
                                        } else {
                                            "Paste papers here".to_owned()
                                        };
                                        if crate::theme::ctx_menu_item(
                                            ui,
                                            &p,
                                            &paste_label,
                                            Some("Ctrl+V"),
                                            clip_n > 0,
                                        )
                                        .clicked()
                                        {
                                            self.paste_papers_to(collection.id);
                                            ui.close_menu();
                                        }
                                        crate::theme::ctx_menu_sep(ui, &p);
                                        if crate::theme::ctx_menu_item(
                                            ui,
                                            &p,
                                            tr(self.language, "rename"),
                                            Some("F2"),
                                            true,
                                        )
                                        .clicked()
                                        {
                                            self.rename_collection_id = Some(collection.id);
                                            self.rename_collection_focus_pending=true;
                                            self.new_collection_name =
                                                self.collection_display_name(&collection);
                                            ui.close_menu();
                                        }
                                        ui.menu_button(
                                            if is_zh {
                                                "移动到上级目录…"
                                            } else {
                                                "Move to parent…"
                                            },
                                            |ui| {
                                                crate::theme::apply_context_menu_style(ui, &p);
                                                if collection.parent_id.is_some()
                                                    && crate::theme::ctx_menu_item(
                                                        ui,
                                                        &p,
                                                        if is_zh {
                                                            "顶层根目录"
                                                        } else {
                                                            "Top-level root"
                                                        },
                                                        None,
                                                        true,
                                                    )
                                                    .clicked()
                                                {
                                                    move_col_action = Some((collection.id, None));
                                                    ui.close_menu();
                                                }
                                                let mut found = collection.parent_id.is_some();
                                                for target in &all_cols {
                                                    if target.id == collection.id
                                                        || collection.parent_id == Some(target.id)
                                                    {
                                                        continue;
                                                    }
                                                    let mut cur = target.parent_id;
                                                    let mut is_desc = false;
                                                    for _ in 0..32 {
                                                        let Some(pid) = cur else { break };
                                                        if pid == collection.id {
                                                            is_desc = true;
                                                            break;
                                                        }
                                                        cur = all_cols
                                                            .iter()
                                                            .find(|c| c.id == pid)
                                                            .and_then(|c| c.parent_id);
                                                    }
                                                    if is_desc {
                                                        continue;
                                                    }
                                                    found = true;
                                                    let path = self.collection_full_path(target.id);
                                                    if crate::theme::ctx_menu_item(
                                                        ui, &p, &path, None, true,
                                                    )
                                                    .clicked()
                                                    {
                                                        move_col_action =
                                                            Some((collection.id, Some(target.id)));
                                                        ui.close_menu();
                                                    }
                                                }
                                                if !found {
                                                    ui.weak(if is_zh {
                                                        "暂无其他可选目录"
                                                    } else {
                                                        "No other target folders"
                                                    });
                                                }
                                            },
                                        );
                                        if has_children {
                                            let toggle_lbl = if is_expanded {
                                                if is_zh {
                                                    "折叠子合集"
                                                } else {
                                                    "Collapse subfolders"
                                                }
                                            } else if is_zh {
                                                "展开子合集"
                                            } else {
                                                "Expand subfolders"
                                            };
                                            if crate::theme::ctx_menu_item(
                                                ui, &p, toggle_lbl, None, true,
                                            )
                                            .clicked()
                                            {
                                                if is_expanded {
                                                    self.expanded_collections.remove(&collection.id);
                                                } else {
                                                    self.expanded_collections.insert(collection.id);
                                                }
                                                ui.close_menu();
                                            }
                                        }
                                        crate::theme::ctx_menu_sep(ui, &p);
                                        if crate::theme::ctx_menu_danger(
                                            ui,
                                            &p,
                                            tr(self.language, "delete_collection"),
                                            None,
                                        )
                                        .clicked()
                                        {
                                            if let Err(error) =
                                                self.delete_collection(collection.id)
                                            {
                                                self.set_notice(NoticeKind::Error, error);
                                            }
                                            ui.close_menu();
                                        }
                                    });
                                    if self.rename_collection_id == Some(collection.id) {
                                        let panel_w = ui.available_width().min(panel_w);
                                        let row_indent = (indent + 8.0).min((panel_w - 110.0).max(0.0));
                                        let input_w = (panel_w - row_indent - 66.0).clamp(44.0, 220.0);
                                        ui.allocate_ui_with_layout(
                                            egui::vec2(panel_w, 28.0),
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.set_max_width(panel_w);
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                if row_indent > 0.0 {
                                                    ui.add_space(row_indent);
                                                }
                                                let te = ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.new_collection_name,
                                                    )
                                                    .desired_width(input_w),
                                                );
                                                if std::mem::take(&mut self.rename_collection_focus_pending) {
                                                    super::select_rename_text(&te,self.new_collection_name.chars().count());
                                                }
                                                let enter = !crate::win_hooks::is_ime_composing()
                                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                                    && (te.has_focus() || te.lost_focus());
                                                let esc = !crate::win_hooks::is_ime_composing()
                                                    && ui.input(|i| i.key_pressed(egui::Key::Escape));
                                                if ui.small_button("✓").clicked() || enter {
                                                    let name = self.new_collection_name.clone();
                                                    if let Err(error) =
                                                        self.rename_collection(collection.id, &name)
                                                    {
                                                        self.set_notice(NoticeKind::Error, error);
                                                    }
                                                }
                                                if ui.small_button("×").clicked() || esc {
                                                    self.rename_collection_id = None;
                                                }
                                            },
                                        );
                                    }
                                    if self.new_subcollection_parent == Some(collection.id) {
                                        let panel_w = ui.available_width().min(panel_w);
                                        let row_indent = (indent + 8.0).min((panel_w - 110.0).max(0.0));
                                        let input_w = (panel_w - row_indent - 66.0).clamp(44.0, 220.0);
                                        ui.allocate_ui_with_layout(
                                            egui::vec2(panel_w, 28.0),
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.set_max_width(panel_w);
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                if row_indent > 0.0 {
                                                    ui.add_space(row_indent);
                                                }
                                                let te = ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.new_subcollection_name,
                                                    )
                                                    .desired_width(input_w),
                                                );
                                                focus_collection_input(&te, Some(collection.id));
                                                let enter = !crate::win_hooks::is_ime_composing()
                                                    && te.lost_focus()
                                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                                let esc = !crate::win_hooks::is_ime_composing()
                                                    && ui.input(|i| i.key_pressed(egui::Key::Escape));
                                                if ui.small_button("+").clicked() || enter {
                                                    let name = self.new_subcollection_name.clone();
                                                    if let Err(err) = self
                                                        .add_subcollection(Some(collection.id), &name)
                                                    {
                                                        self.set_notice(NoticeKind::Error, err);
                                                    } else {
                                                        self.new_subcollection_parent = None;
                                                        self.new_subcollection_name.clear();
                                                    }
                                                }
                                                if ui.small_button("×").clicked() || esc {
                                                    self.new_subcollection_parent = None;
                                                    self.new_subcollection_name.clear();
                                                }
                                            },
                                        );
                                    }
                                }
                                ui.add_space(6.0);
                                centered_row(ui, |ui| {
                                    ui.label(if is_zh { "合集" } else { "New" });
                                    let te = ui
                                        .add(
                                            egui::TextEdit::singleline(&mut self.new_collection)
                                                .desired_width((panel_w - 96.0).max(60.0)),
                                        )
                                        .on_hover_text(if is_zh {
                                            "新建合集"
                                        } else {
                                            "New collection"
                                        });
                                    focus_collection_input(&te, None);
                                    let enter = te.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    if icon_button(
                                        ui,
                                        Icon::Plus,
                                        p.ink,
                                        p.surface_card,
                                        None,
                                        26.0,
                                    )
                                    .on_hover_text(if is_zh {
                                        "添加合集"
                                    } else {
                                        "Add collection"
                                    })
                                    .clicked()
                                        || enter
                                    {
                                        if let Err(e) = self.add_collection() {
                                            self.set_notice(NoticeKind::Error, e);
                                        }
                                    }
                                });
                            }
                            if let Some((cid, target_parent)) = move_col_action {
                                if let Err(err) = self.move_collection(cid, target_parent) {
                                    self.set_notice(NoticeKind::Error, err);
                                } else {
                                    self.set_notice(
                                        NoticeKind::Success,
                                        if target_parent.is_some() {
                                            if is_zh {
                                                "已移动到子合集。"
                                            } else {
                                                "Moved into sub-collection."
                                            }
                                        } else if is_zh {
                                            "已移回顶层合集。"
                                        } else {
                                            "Moved to top-level collection."
                                        },
                                    );
                                }
                            }

                            ui.add_space(10.0);
                            collapsible_header(
                                ui,
                                if is_zh { "标签" } else { "Tags" },
                                &mut self.sidebar_tags_open,
                            );
                            if self.sidebar_tags_open {
                                ui.add_space(4.0);
                                for tag in self.tags.clone() {
                                    let active = self.tag_filter.as_deref() == Some(&tag.name);
                                    let response = centered_row(ui, |ui| {
                                        let (dot, _) = ui.allocate_exact_size(
                                            egui::vec2(8.0, 8.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(
                                            dot.center(),
                                            3.5,
                                            parse_hex_color(&tag.color),
                                        );
                                        ui.selectable_label(
                                            active,
                                            egui::RichText::new(&tag.name).color(p.body).size(TEXT_BASE),
                                        )
                                    });
                                    let resp = response.inner;
                                    resp.context_menu(|ui| {
                                        ui.set_min_width(154.0);
                                        ui.label(
                                            egui::RichText::new(if is_zh {
                                                "标签颜色"
                                            } else {
                                                "Tag color"
                                            })
                                            .size(TEXT_XS)
                                            .color(p.muted),
                                        );
                                        ui.add_space(4.0);
                                        centered_row(ui, |ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            for (zh_name, en_name, hex) in [
                                                ("陶土红", "Terracotta", "#CC785C"),
                                                ("青碧", "Teal", "#3E8E7E"),
                                                ("森绿", "Green", "#3C8C52"),
                                                ("琥珀", "Amber", "#C88D28"),
                                                ("石板蓝", "Slate", "#5A6B8C"),
                                                ("梅紫", "Plum", "#8E5EA2"),
                                            ] {
                                                let swatch_col = parse_hex_color(hex);
                                                let is_cur = tag.color.eq_ignore_ascii_case(hex);
                                                let (rect, sw_resp) = ui.allocate_exact_size(
                                                    egui::vec2(18.0, 18.0),
                                                    egui::Sense::click(),
                                                );
                                                if ui.is_rect_visible(rect) {
                                                    let r =
                                                        if sw_resp.hovered() { 8.0 } else { 7.0 };
                                                    ui.painter().circle_filled(
                                                        rect.center(),
                                                        r,
                                                        swatch_col,
                                                    );
                                                    if is_cur {
                                                        ui.painter().circle_stroke(
                                                            rect.center(),
                                                            8.5,
                                                            egui::Stroke::new(1.5_f32, p.ink),
                                                        );
                                                    }
                                                }
                                                if sw_resp
                                                    .on_hover_text(if is_zh {
                                                        zh_name
                                                    } else {
                                                        en_name
                                                    })
                                                    .clicked()
                                                {
                                                    if let Err(error) =
                                                        self.set_tag_color(tag.id, hex)
                                                    {
                                                        self.set_notice(NoticeKind::Error, error);
                                                    }
                                                    ui.close_menu();
                                                }
                                            }
                                        });
                                        ui.add_space(2.0);
                                        ui.separator();
                                        if ui
                                            .button(if is_zh {
                                                "重命名…"
                                            } else {
                                                "Rename…"
                                            })
                                            .clicked()
                                        {
                                            self.rename_tag_id = Some(tag.id);
                                            self.rename_tag_name = tag.name.clone();
                                            ui.close_menu();
                                        }
                                        if ui
                                            .button(
                                                egui::RichText::new(if is_zh {
                                                    "删除标签"
                                                } else {
                                                    "Delete tag"
                                                })
                                                .color(p.error),
                                            )
                                            .clicked()
                                        {
                                            if let Err(error) = self.delete_tag(tag.id) {
                                                self.set_notice(NoticeKind::Error, error);
                                            }
                                            ui.close_menu();
                                        }
                                    });
                                    if resp.clicked() {
                                        self.tag_filter =
                                            if active { None } else { Some(tag.name.clone()) };

                                        self.selected_collection = None;
                                        self.status_filter = None;
                                        self.show_trash = false;
                                        self.show_recent = false;
                                        self.show_duplicates = false;
                                    }
                                    if self.rename_tag_id == Some(tag.id) {
                                        centered_row(ui, |ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut self.rename_tag_name,
                                                )
                                                .desired_width((panel_w - 72.0).max(50.0)),
                                            );
                                            if ui.small_button("OK").clicked() {
                                                let name = self.rename_tag_name.clone();
                                                if let Err(error) = self.rename_tag(tag.id, &name) {
                                                    self.set_notice(NoticeKind::Error, error);
                                                }
                                            }
                                            if ui.small_button("×").clicked() {
                                                self.rename_tag_id = None;
                                            }
                                        });
                                    }
                                }
                            }
                        });
                });
            // Smooth zero-gap custom drag-resize handle along the right edge of the left sidebar
            if !self.show_settings_modal && !self.show_update_modal {
                let edge_x = panel_resp.response.rect.right();
                let edge_rect = egui::Rect::from_min_max(
                    egui::pos2(edge_x - 3.0, panel_resp.response.rect.top()),
                    egui::pos2(edge_x + 3.0, panel_resp.response.rect.bottom()),
                );
                egui::Area::new(egui::Id::new("left_sidebar_resize_handle"))
                    .order(egui::Order::Middle)
                    .fixed_pos(edge_rect.min)
                    .show(ctx, |ui| {
                        let (_, resp) =
                            ui.allocate_exact_size(edge_rect.size(), egui::Sense::drag());
                        if resp.hovered() || resp.dragged() {
                            ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            ui.painter().vline(
                                edge_x,
                                edge_rect.y_range(),
                                egui::Stroke::new(2.0_f32, p.primary),
                            );
                        }
                        if resp.dragged() {
                            self.left_sidebar_width =
                                (self.left_sidebar_width + resp.drag_delta().x).clamp(172.0, 360.0);
                        }
                    });
            }
        }
    }
}
