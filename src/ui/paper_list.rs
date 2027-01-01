use super::*;

// Bound the row height so centering never consumes the remaining panel.
pub(super) fn centered_row<R>(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    let size = egui::vec2(ui.available_width(), 28.);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().interact_size.y = 28.;
        content(ui)
    })
}

mod selection;
use selection::SelectionArea;
enum ListRow {
    Header(GroupHeader),
    Paper(i64, usize),
}

struct GroupHeader {
    key: (i64, i64),
    name: String,
    count: usize,
    collapsed: bool,
    depth: usize,
}

pub(crate) fn folder_depth_color(depth: usize, p: &ThemePalette) -> egui::Color32 {
    match depth {
        0 => p.primary,
        1 => egui::Color32::from_rgb(56, 132, 212),
        2 => egui::Color32::from_rgb(204, 132, 36),
        3 => egui::Color32::from_rgb(138, 92, 210),
        _ => egui::Color32::from_rgb(196, 82, 118),
    }
}

impl GroupHeader {
    fn show(&self, ui: &mut egui::Ui, height: f32, p: &ThemePalette) -> egui::Response {
        let indent = (self.depth as f32 * 18.0).min(90.0);
        let accent = folder_depth_color(self.depth, p);
        let (full_rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height),
            egui::Sense::click(),
        );
        let rect = egui::Rect::from_min_max(
            egui::pos2(full_rect.left() + indent, full_rect.top()),
            full_rect.max,
        );
        let painter = ui.painter();
        let bg = egui::Color32::from_rgba_unmultiplied(
            accent.r(),
            accent.g(),
            accent.b(),
            if response.hovered() { 34 } else { 22 },
        );
        painter.rect_filled(rect, 6.0, bg);
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left(), rect.top() + 5.0),
                egui::pos2(rect.left() + 3.0, rect.bottom() - 5.0),
            ),
            2.0,
            accent,
        );
        let center = rect.left_center();
        let chevron = center + egui::vec2(15., 0.);
        let points = if self.collapsed {
            [(-2., -4.), (2., 0.), (-2., 4.)]
        } else {
            [(-4., -2.), (0., 2.), (4., -2.)]
        };
        painter.add(egui::Shape::line(
            points
                .into_iter()
                .map(|(x, y)| chevron + egui::vec2(x, y))
                .collect(),
            egui::Stroke::new(1.5_f32, accent),
        ));
        paint_icon(
            painter,
            egui::Rect::from_center_size(center + egui::vec2(37., 0.), egui::vec2(16., 16.)),
            Icon::Folder,
            accent,
        );
        let font = egui::FontId::proportional(14.0);
        let count_rect = painter.text(
            rect.right_center() - egui::vec2(12., 0.),
            egui::Align2::RIGHT_CENTER,
            self.count,
            font.clone(),
            p.muted,
        );
        let mut clip = rect;
        clip.max.x = count_rect.left() - 8.;
        painter.with_clip_rect(clip).text(
            center + egui::vec2(53., 0.),
            egui::Align2::LEFT_CENTER,
            &self.name,
            font,
            p.ink,
        );
        response
    }
}

impl PaperApp {
    fn inline_paper_title(&mut self,ui:&mut egui::Ui,id:i64,width:f32) {
        let te=ui.add(egui::TextEdit::singleline(&mut self.rename_paper_title)
            .desired_width((width-12.).max(1.)));
        if std::mem::take(&mut self.rename_paper_focus_pending) {
            super::select_rename_text(&te,self.rename_paper_title.chars().count());
        }
        if crate::win_hooks::is_ime_composing(){return;}
        if ui.input(|i|i.key_pressed(egui::Key::Escape)){
            self.rename_paper_id=None;
            self.rename_paper_title.clear();
        } else if te.lost_focus() || (te.has_focus() && ui.input(|i|i.key_pressed(egui::Key::Enter))) {
            let title=self.rename_paper_title.clone();
            if let Err(err)=self.rename_paper(id,&title){
                self.set_notice(NoticeKind::Error,err);
                te.request_focus();
            }
        }
    }

    fn subtree_collection_ids(&self, root_id: i64) -> HashSet<i64> {
        let mut ids = HashSet::new();
        ids.insert(root_id);
        for (_, col) in self.collection_tree(Some(root_id)) {
            ids.insert(col.id);
        }
        ids
    }

    fn push_collection_group_rows(
        &self,
        scope: i64,
        col_id: i64,
        depth: usize,
        rows: &mut Vec<ListRow>,
    ) {
        let Some(col) = self.collections.iter().find(|c| c.id == col_id) else {
            return;
        };
        let subtree_ids = self.subtree_collection_ids(col_id);
        let total_count = self
            .papers
            .iter()
            .filter(|p| p.collection_ids.iter().any(|id| subtree_ids.contains(id)))
            .count();
        let key = (scope, col_id);
        let collapsed = self.collapsed_paper_groups.contains(&key);
        rows.push(ListRow::Header(GroupHeader {
            key,
            name: self.collection_display_name(col),
            count: total_count,
            collapsed,
            depth,
        }));
        if collapsed {
            return;
        }
        let mut children: Vec<&Collection> = self
            .collections
            .iter()
            .filter(|c| c.parent_id == Some(col_id))
            .collect();
        children.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        for child in children {
            self.push_collection_group_rows(scope, child.id, depth + 1, rows);
        }
        // Directly assigned papers in this folder appear right below its subfolders (no virtual "直接归属" folder).
        for (index, paper) in self.papers.iter().enumerate() {
            if paper.collection_ids.contains(&col_id) {
                rows.push(ListRow::Paper(col_id, index));
            }
        }
    }

    fn grouped_paper_rows(&self, _is_zh: bool) -> Option<Vec<ListRow>> {
        if self.show_recent
            || self.show_duplicates
            || self.show_trash
            || self.status_filter.is_some()
            || self.tag_filter.is_some()
        {
            return None;
        }
        // Library Root (全部文献): Windows-Explorer-style recursive folders + unfiled papers directly below
        let Some(parent) = self.selected_collection else {
            if !self.library_root_folders_view
                || !self.search.trim().is_empty()
                || self.collections.is_empty()
            {
                return None;
            }
            let mut rows = Vec::new();
            let mut roots: Vec<&Collection> = self
                .collections
                .iter()
                .filter(|c| c.parent_id.is_none())
                .collect();
            roots.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            for col in roots {
                self.push_collection_group_rows(0, col.id, 0, &mut rows);
            }
            for (index, paper) in self.papers.iter().enumerate() {
                if paper.collection_ids.is_empty() {
                    rows.push(ListRow::Paper(0, index));
                }
            }
            return Some(rows);
        };
        if !self.collections.iter().any(|c| c.parent_id == Some(parent)) {
            return None;
        }
        let mut rows = Vec::new();
        let mut children: Vec<&Collection> = self
            .collections
            .iter()
            .filter(|c| c.parent_id == Some(parent))
            .collect();
        children.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        for child in children {
            self.push_collection_group_rows(parent, child.id, 0, &mut rows);
        }
        // Show papers directly assigned to `parent` right below its subfolders (no virtual "直接归属" folder).
        for (index, paper) in self.papers.iter().enumerate() {
            if paper.collection_ids.contains(&parent) {
                rows.push(ListRow::Paper(parent, index));
            }
        }
        Some(rows)
    }

    fn folder_checkbox(&mut self, ui: &mut egui::Ui, p: &ThemePalette, zh: bool) {
        let scope = self.selected_collection;
        let direct = |paper: &&Paper| scope.is_none_or(|id| paper.collection_ids.contains(&id));
        let total = self.papers.iter().filter(direct).count();
        let marked = self
            .papers
            .iter()
            .filter(direct)
            .filter(|paper| self.selection_group == scope && self.selected_ids.contains(&paper.id))
            .count();
        let all = total > 0 && marked == total;
        if clean_checkbox(ui, p, all, marked > 0 && !all)
            .on_hover_text(if zh {
                "全选或取消当前文件夹（不含子文件夹）"
            } else {
                "Toggle current folder only"
            })
            .clicked()
        {
            self.selection_group = scope;
            self.selection_anchor = None;
            self.selected_ids.clear();
            if !all {
                self.selected_ids
                    .extend(self.papers.iter().filter(direct).map(|paper| paper.id));
            }
        }
    }
    pub(super) fn selection_menu(&mut self, ui: &mut egui::Ui, p: &ThemePalette, is_zh: bool) {
        use crate::theme::{ctx_menu_danger, ctx_menu_item, ctx_menu_sep};
        let label = format!(
            "{} {}",
            self.selected_ids.len(),
            tr(self.language, "selected")
        );
        ui.menu_button(egui::RichText::new(label).color(p.primary).strong(), |ui| {
            crate::theme::apply_context_menu_style(ui, p);
            let targets = self.papers_for_action();
            let ids: Vec<i64> = targets.iter().map(|paper| paper.id).collect();
            let source = self.selection_group.or(self.selected_collection);
            if ctx_menu_item(
                ui,
                p,
                if is_zh { "取消选择" } else { "Clear selection" },
                None,
                true,
            )
            .clicked()
            {
                self.selection_anchor = None;
                self.selected_ids.clear();
                ui.close_menu();
            }
            ctx_menu_sep(ui, p);
            if self.show_trash {
                if ctx_menu_item(ui, p, tr(self.language, "restore_item"), None, true).clicked() {
                    ui.close_menu();
                    for id in ids {
                        if let Err(error) = self.restore_from_trash(id) {
                            self.set_notice(NoticeKind::Error, error);
                        }
                    }
                    self.selected_ids.clear();
                }
                if ctx_menu_danger(ui, p, tr(self.language, "delete_forever"), None).clicked() {
                    ui.close_menu();
                    if let Err(error) = self.request_delete(None) {
                        self.set_notice(NoticeKind::Error, error);
                    }
                }
            } else {
                self.pool_menu(ui, p, &targets);
                if ctx_menu_item(
                    ui,
                    p,
                    if is_zh { "联网补全" } else { "Enrich" },
                    None,
                    self.batch_enrich.is_none() && !self.searching_online,
                )
                .clicked()
                {
                    ui.close_menu();
                    self.batch_enrich_skip_complete = true;
                    self.start_batch_online_enrich(BatchEnrichScope::Selected);
                }
                ui.menu_button(
                    egui::RichText::new(if is_zh { "设状态" } else { "Status" })
                        .size(TEXT_SM)
                        .color(p.ink),
                    |ui| {
                        for (status, key) in [
                            ("To read", "status_to_read"),
                            ("Reading", "status_reading"),
                            ("Read", "status_read"),
                        ] {
                            if ctx_menu_item(ui, p, tr(self.language, key), None, true).clicked() {
                                if let Err(error) = self.batch_set_status(status) {
                                    self.set_notice(NoticeKind::Error, error);
                                }
                                ui.close_menu();
                            }
                        }
                    },
                );
                ui.menu_button(
                    egui::RichText::new(if is_zh { "引用" } else { "Cite" })
                        .size(TEXT_SM)
                        .color(p.ink),
                    |ui| {
                        crate::theme::apply_context_menu_style(ui, p);
                        if ctx_menu_item(
                            ui,
                            p,
                            if is_zh {
                                "插入 WordCraft (.docx)"
                            } else {
                                "WordCraft (.docx)"
                            },
                            None,
                            !targets.is_empty(),
                        )
                        .clicked()
                        {
                            self.cite_in_wordcraft(&targets);
                            ui.close_menu();
                        }
                        if ctx_menu_item(
                            ui,
                            p,
                            if is_zh {
                                "插入 Microsoft Word"
                            } else {
                                "Microsoft Word"
                            },
                            None,
                            !targets.is_empty(),
                        )
                        .clicked()
                        {
                            self.cite_in_ms_word(&targets);
                            ui.close_menu();
                        }
                    },
                );
                for moving in [true, false] {
                    if let Some((drag, target)) = self.collection_transfer_menu(
                        ui,
                        p,
                        &targets,
                        &ids,
                        source,
                        moving,
                        is_zh,
                    ) {
                        if let Some(cid) = target {
                            self.transfer_papers(&drag, cid, false);
                        } else if let Err(error) = self.remove_membership(&drag) {
                            self.set_notice(NoticeKind::Error, error);
                        }
                    }
                }
                ui.menu_button(
                    egui::RichText::new(if is_zh { "导出" } else { "Export" })
                        .size(TEXT_SM)
                        .color(p.ink),
                    |ui| {
                        crate::theme::apply_context_menu_style(ui, p);
                        if ctx_menu_item(
                            ui,
                            p,
                            if is_zh {
                                "导出 EndNote (.enw)"
                            } else {
                                "Export .enw"
                            },
                            None,
                            !targets.is_empty(),
                        )
                        .clicked()
                        {
                            self.export_endnote_enw(&targets);
                            ui.close_menu();
                        }
                        if ctx_menu_item(
                            ui,
                            p,
                            if is_zh { "导出 CSV" } else { "Export CSV" },
                            None,
                            !ids.is_empty(),
                        )
                        .clicked()
                        {
                            self.export_selected_csv();
                            ui.close_menu();
                        }
                    },
                );
                ctx_menu_sep(ui, p);
                if ctx_menu_danger(ui, p, tr(self.language, "move_trash"), Some("Del")).clicked() {
                    ui.close_menu();
                    if let Err(error) = self.batch_trash() {
                        self.set_notice(NoticeKind::Error, error);
                    }
                }
            }
        })
        .response
        .on_hover_text(if is_zh {
            "批量操作"
        } else {
            "Batch actions"
        });
    }
    pub(crate) fn action_targets(&self, paper: &Paper, checked: bool) -> Vec<Paper> {
        if !checked || self.selected_ids.is_empty() {
            return vec![paper.clone()];
        }
        let mut targets: Vec<Paper> = self
            .papers
            .iter()
            .filter(|item| self.selected_ids.contains(&item.id))
            .cloned()
            .collect();
        if !targets.iter().any(|item| item.id == paper.id) {
            targets.push(paper.clone());
        }
        targets
    }

    fn collection_transfer_menu(
        &self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        papers: &[Paper],
        ids: &[i64],
        source: Option<i64>,
        moving: bool,
        is_zh: bool,
    ) -> Option<(DragPapers, Option<i64>)> {
        let mut action = None;
        let label = match (moving, is_zh) {
            (true, true) => "移动到合集",
            (true, false) => "Move to collection",
            (false, true) => "复制到合集",
            (false, false) => "Copy to collection",
        };
        ui.menu_button(label, |ui| {
            crate::theme::apply_context_menu_style(ui, p);
            if moving
                && source.is_some()
                && crate::theme::ctx_menu_item(
                    ui,
                    p,
                    if is_zh {
                        "移回根目录（移出当前合集）"
                    } else {
                        "Move to root (remove from collection)"
                    },
                    None,
                    true,
                )
                .clicked()
            {
                action = Some((
                    DragPapers {
                        paper_ids: ids.to_vec(),
                        source_collection: source,
                    },
                    None,
                ));
                ui.close_menu();
            }
            if self.collections.is_empty() {
                ui.weak(if is_zh { "暂无合集" } else { "No collections yet" });
            }
            for (cid, path) in self
                .collection_tree(None)
                .into_iter()
                .map(|(_, collection)| (collection.id, self.collection_full_path(collection.id)))
            {
                let all_in = !papers.is_empty()
                    && papers
                        .iter()
                        .all(|paper| paper.collection_ids.contains(&cid));
                if ui.selectable_label(all_in, path).clicked() {
                    action = Some((
                        DragPapers {
                            paper_ids: ids.to_vec(),
                            source_collection: if moving { source } else { None },
                        },
                        Some(cid),
                    ));
                    ui.close_menu();
                }
            }
        });
        action
    }

    pub(super) fn pool_menu(
        &mut self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        papers: &[Paper],
    ) {
        let zh = self.language == Language::Chinese;
        if papers.is_empty() {
            return;
        }
        let label = if papers.len() > 1 {
            if zh {
                format!("上传 {} 篇到公开文库…", papers.len())
            } else {
                format!("Share {} to public pool…", papers.len())
            }
        } else if zh {
            "上传到公开文库…".to_owned()
        } else {
            "Share to public pool…".to_owned()
        };
        ui.menu_button(label, |ui| {
            crate::theme::apply_context_menu_style(ui, p);
            let mut chosen = None;
            let mut empty = true;
            for pool in self
                .community
                .pools
                .iter()
                .filter(|pool| self.community.can_access_pool(pool))
            {
                empty = false;
                if ui.button(&pool.title).clicked() {
                    chosen = Some((pool.id.clone(), pool.title.clone()));
                }
            }
            if empty {
                ui.weak(if zh { "暂无可用文库" } else { "No accessible pools" });
            }
            if let Some((id, title)) = chosen {
                self.community.contribute_papers_to_pool(
                    &id,
                    papers,
                    &self.identity.user_id,
                    &self.identity.user_name,
                );
                match &self.community.feedback {
                    Some((true, message)) => {
                        self.set_notice(NoticeKind::Success, message.clone());
                    }
                    Some((false, reason)) => {
                        self.set_notice(NoticeKind::Error, reason.clone());
                    }
                    None => {
                        self.set_notice(
                            NoticeKind::Info,
                            if zh {
                                format!("已处理「{title}」上传请求")
                            } else {
                                format!("Processed upload to {title}")
                            },
                        );
                    }
                }
                ui.close_menu();
            }
        });
    }

    fn library_background_menu(&mut self, ui: &mut egui::Ui, p: &ThemePalette, zh: bool) {
        use crate::theme::ctx_menu_item;
        crate::theme::apply_context_menu_style(ui, p);
        if ctx_menu_item(ui, p, if zh { "导入 PDF" } else { "Import PDF" }, None, true).clicked() {
            self.import_pdfs();
            ui.close_menu();
        }
        let parent = self.selected_collection;
        let label = match (parent.is_some(), zh) {
            (true, true) => "新建子合集",
            (true, false) => "New sub-collection",
            (false, true) => "新建合集",
            (false, false) => "New collection",
        };
        if ctx_menu_item(ui, p, label, None, true).clicked() {
            self.sidebar_collapsed = false;
            self.sidebar_collections_open = true;
            self.new_subcollection_parent = parent;
            if let Some(id) = parent {
                self.new_subcollection_name.clear();
                let mut current = Some(id);
                for _ in 0..self.collections.len() {
                    let Some(cid) = current else { break };
                    self.expanded_collections.insert(cid);
                    current = self.collections.iter().find(|c| c.id == cid).and_then(|c| c.parent_id);
                }
            }
            ui.data_mut(|d| d.insert_temp(egui::Id::new("focus_new_collection"), parent));
            ui.close_menu();
        }
        ui.separator();
        let paste = if zh { "粘贴" } else { "Paste" };
        let can_paste = !self.clipboard_paper_ids.is_empty();
        if parent.is_none() && can_paste {
            ui.menu_button(format!("{paste}    Ctrl+V"), |ui| {
                crate::theme::apply_context_menu_style(ui, p);
                let targets: Vec<_> = self.collection_tree(None).into_iter()
                    .map(|(_, c)| (c.id, self.collection_full_path(c.id))).collect();
                if targets.is_empty() {
                    ui.weak(if zh { "请先新建合集" } else { "Create a collection first" });
                }
                for (id, name) in targets {
                    if ui.button(name).clicked() {
                        self.paste_papers_to(id);
                        ui.close_menu();
                    }
                }
            });
        } else if ctx_menu_item(ui, p, paste, Some("Ctrl+V"), can_paste).clicked() {
            if let Some(id) = parent {
                self.paste_papers_to(id);
            }
            ui.close_menu();
        }
        if ctx_menu_item(ui, p, if zh { "撤销" } else { "Undo" }, Some("Ctrl+Z"), !self.pending_moves.is_empty()).clicked() {
            if let Err(e) = self.undo_move() {
                self.set_notice(NoticeKind::Error, e);
            }
            ui.close_menu();
        }
    }

    pub(super) fn paper_list(&mut self, ctx: &egui::Context, p: ThemePalette, is_zh: bool) {
        // Central warm-ivory paper table
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(p.canvas)
                    .inner_margin(egui::Margin::symmetric(16, 14)),
            )
            .show(ctx, |ui| {
                self.wallpaper.paint_on_region(
                    ctx,
                    ui.painter(),
                    ui.max_rect().expand2(egui::vec2(16.0, 14.0)),
                    crate::wallpaper::WallpaperRegion::Center,
                    &p,
                    self.dark_mode,
                );
                let p = if self
                    .wallpaper
                    .is_active_on(crate::wallpaper::WallpaperRegion::Center)
                {
                    crate::theme::apply_wallpaper_panel_visuals(ui, &p, self.dark_mode)
                } else {
                    p
                };
                ui.style_mut().spacing.scroll.floating = true;
                let compact=ui.available_width()<560.;
                centered_row(ui, |ui| {
                    ui.vertical(|ui| {
                        let collection_title;
                        let view_title = if self.show_trash {
                            tr(self.language, "trash")
                        } else if self.show_duplicates {
                            tr(self.language, "duplicates")
                        } else if self.show_recent {
                            tr(self.language, "recent")
                        } else if let Some(cid) = self.selected_collection {
                            collection_title = self.collections
                                .iter()
                                .find(|c| c.id == cid)
                                .map(|c| self.collection_display_name(c));
                            collection_title.as_deref().unwrap_or(tr(self.language, "all"))
                        } else {
                            match self.status_filter.as_deref() {
                                Some("To read") => tr(self.language, "to_read"),
                                Some("Reading") => tr(self.language, "reading"),
                                Some("Read") => tr(self.language, "read"),
                                _ => tr(self.language, "all"),
                            }
                        };
                        ui.add(egui::Label::new(
                            egui::RichText::new(view_title)
                                .size(TEXT_LG)
                                .strong()
                                .color(p.ink),
                        ).truncate());
                        // Windows-Explorer-style "Up one level" button ONLY when inside a sub-collection (never jump from parent collection to All Papers!)
                        if let Some(cid) = self.selected_collection {
                            if let Some(parent_id) = self
                                .collections
                                .iter()
                                .find(|c| c.id == cid)
                                .and_then(|c| c.parent_id)
                            {
                                let full_path = self.collection_full_path(cid);
                                centered_row(ui, |ui| {
                                    if compact_button(
                                        ui,
                                        &p,
                                        if is_zh { "↑ 上一级" } else { "↑ Up" },
                                    )
                                    .on_hover_text(format!("{full_path} (Backspace)"))
                                    .clicked()
                                    {
                                        self.selected_collection = Some(parent_id);
                                    }
                                });
                            }
                        }
                        let active_cid = self.selected_collection;
                        let pending_in_col = active_cid.map_or(0, |cid| {
                            self.papers
                                .iter()
                                .filter(|paper| self.ai.pending_ai_links.contains(&(paper.id, cid)))
                                .count()
                        });
                        ui.horizontal_wrapped(|ui| {
                            if compact {self.folder_checkbox(ui,&p,is_zh);}
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} {}",
                                    self.papers.len(),
                                    tr(self.language, "count")
                                ))
                                .size(TEXT_SM)
                                .color(p.muted),
                            );
                            // Explorer quick actions: folder view toggle, paste, undo/redo
                            let is_plain_root = self.selected_collection.is_none()
                                && !self.show_trash
                                && !self.show_recent
                                && !self.show_duplicates
                                && self.status_filter.is_none()
                                && self.tag_filter.is_none()
                                && !self.collections.is_empty();
                            if is_plain_root {
                                ui.add_space(6.0);
                                let toggle_lbl = if self.library_root_folders_view {
                                    if is_zh { "文件夹视图" } else { "Folder view" }
                                } else if is_zh {
                                    "平铺视图"
                                } else {
                                    "Flat view"
                                };
                                if compact_button(ui, &p, toggle_lbl)
                                    .on_hover_text(if is_zh {
                                        "切换文库根目录的文件夹分组 / 平铺列表视图"
                                    } else {
                                        "Toggle folder tree / flat list view"
                                    })
                                    .clicked()
                                {
                                    self.library_root_folders_view = !self.library_root_folders_view;
                                }
                            }
                            if let Some(cid) = active_cid {
                                if !self.clipboard_paper_ids.is_empty() {
                                    ui.add_space(4.0);
                                    let clip_n = self.clipboard_paper_ids.len();
                                    let plbl = if self.clipboard_cut_source.is_some() {
                                        if is_zh { format!("移动粘贴 ({clip_n})") } else { format!("Move-paste ({clip_n})") }
                                    } else if is_zh {
                                        format!("粘贴 ({clip_n})")
                                    } else {
                                        format!("Paste ({clip_n})")
                                    };
                                    if compact_button(ui, &p, &plbl).clicked() {
                                        self.paste_papers_to(cid);
                                    }
                                }
                            }
                            if !self.pending_moves.is_empty() {
                                if icon_button(ui, Icon::Undo, p.muted, p.surface_card, None, 22.0)
                                    .on_hover_text(if is_zh { "撤销 (Ctrl+Z)" } else { "Undo (Ctrl+Z)" })
                                    .clicked()
                                {
                                    if let Err(e) = self.undo_move() {
                                        self.set_notice(NoticeKind::Error, e);
                                    }
                                }
                            }
                            if !self.redo_moves.is_empty() {
                                if icon_button(ui, Icon::Redo, p.muted, p.surface_card, None, 22.0)
                                    .on_hover_text(if is_zh { "重做 (Ctrl+Y)" } else { "Redo (Ctrl+Y)" })
                                    .clicked()
                                {
                                    if let Err(e) = self.redo_move() {
                                        self.set_notice(NoticeKind::Error, e);
                                    }
                                }
                            }
                            if let Some(cid) = active_cid.filter(|_| pending_in_col > 0) {
                                ui.add_space(6.0);
                                ui.label(
                                    egui::RichText::new(if is_zh {
                                        format!("{pending_in_col} 篇待确认 AI 归类")
                                    } else {
                                        format!("{pending_in_col} pending AI review")
                                    })
                                    .size(TEXT_SM)
                                    .color(p.primary_active),
                                );
                                if compact_button(
                                    ui,
                                    &p,
                                    if is_zh { "全部接受" } else { "Accept all" },
                                )
                                .clicked()
                                {
                                    if let Err(err) = self.accept_all_ai_in_collection(cid) {
                                        self.set_notice(NoticeKind::Error, err);
                                    }
                                }
                            }
                        });
                    });
                });
                ui.add_space(10.0);

                let avail_w = ui.available_width();
                let active_cid = self.selected_collection;
                let any_pending_in_view = active_cid.is_some_and(|cid| {
                    self.papers
                        .iter()
                        .any(|paper| self.ai.pending_ai_links.contains(&(paper.id, cid)))
                });
                let review_w = if any_pending_in_view { 62.0 } else { 0.0 };
                let cols = self.table_columns.clone();
                let manage_w = 28.0;
                let item_gap = ui.spacing().item_spacing.x;

                // Build active non-title columns with their clamped widths
                let mut other_cols: Vec<(&'static str, f32, bool)> = Vec::new();
                if cols.show_authors {
                    other_cols.push(("authors", cols.authors_w.clamp(60.0, 360.0), false));
                }
                if cols.show_year {
                    other_cols.push(("year", cols.year_w.clamp(38.0, 90.0), true));
                }
                if cols.show_journal {
                    other_cols.push(("journal", cols.journal_w.clamp(70.0, 360.0), false));
                }
                if cols.show_status {
                    other_cols.push(("status", cols.status_w.clamp(58.0, 110.0), true));
                }
                if cols.show_rating {
                    other_cols.push(("rating", cols.rating_w.clamp(54.0, 110.0), true));
                }

                let num_items = 3 + other_cols.len();
                let overhead = 16.0 + 18.0 + manage_w + review_w + (num_items - 1) as f32 * item_gap;
                let other_sum: f32 = other_cols.iter().map(|(_, w, _)| *w).sum();
                let min_title_w = 140.0;
                if avail_w - overhead - other_sum < min_title_w && other_sum > 1.0 {
                    let scale = ((avail_w - overhead - min_title_w).max(80.0) / other_sum).min(1.0);
                    for (_, w, _) in &mut other_cols {
                        *w = (*w * scale).max(36.0);
                    }
                }
                let final_other_sum: f32 = other_cols.iter().map(|(_, w, _)| *w).sum();
                let title_w = (avail_w - overhead - final_other_sum).max(120.0);

                let author_w = other_cols
                    .iter()
                    .find(|(k, _, _)| *k == "authors")
                    .map(|(_, w, _)| *w)
                    .unwrap_or(0.0);
                let year_w = other_cols
                    .iter()
                    .find(|(k, _, _)| *k == "year")
                    .map(|(_, w, _)| *w)
                    .unwrap_or(0.0);
                let journal_w = other_cols
                    .iter()
                    .find(|(k, _, _)| *k == "journal")
                    .map(|(_, w, _)| *w)
                    .unwrap_or(0.0);
                let status_w = other_cols
                    .iter()
                    .find(|(k, _, _)| *k == "status")
                    .map(|(_, w, _)| *w)
                    .unwrap_or(0.0);
                let rating_w = other_cols
                    .iter()
                    .find(|(k, _, _)| *k == "rating")
                    .map(|(_, w, _)| *w)
                    .unwrap_or(0.0);

                let scope=self.selected_collection;
                let direct=|paper:&&Paper|scope.is_none_or(|id|paper.collection_ids.contains(&id));
                let shortcuts = !ctx.wants_keyboard_input() && !ctx.memory(|m|m.any_popup_open())
                    && !self.show_settings_modal && !self.show_batch_enrich_modal && self.lan.dialog.is_none();
                let select_all=shortcuts && ctx.input(|i|(i.modifiers.command||i.modifiers.ctrl) && i.key_pressed(egui::Key::A));
                if select_all {
                    self.selection_anchor=None;
                    self.selection_group=scope;
                    self.selected_ids=self.papers.iter().filter(direct).map(|p|p.id).collect();
                }
                if !compact {
                    let mut prefs_dirty = false;
                    let mut col_rects: Vec<(&'static str, egui::Rect)> = Vec::new();
                    let mut manage_btn_rect = egui::Rect::NOTHING;
                    let mut manage_btn_clicked = false;
                    let hdr = egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_min_width((avail_w - 16.).max(0.));
                            centered_row(ui, |ui| {
                                self.folder_checkbox(ui,&p,is_zh);

                                let mut header_cols: Vec<(&'static str, f32, bool)> =
                                    Vec::with_capacity(1 + other_cols.len());
                                header_cols.push(("title", title_w, false));
                                header_cols.extend(other_cols.iter().copied());

                                for (key, w, center) in header_cols {
                                    use SortOrder::*;
                                    let (first,second)=match key {
                                        "authors"=>(Authors,AuthorsDesc),"year"=>(YearNewest,YearOldest),
                                        "journal"=>(Journal,JournalDesc),"status"=>(Status,StatusDesc),
                                        "rating"=>(Rating,RatingAsc),_=>(Title,TitleDesc)
                                    };
                                    let desc=matches!(self.sort_order,AuthorsDesc|YearNewest|JournalDesc|StatusDesc|TitleDesc|Rating);
                                    let arrow=if [first,second].contains(&self.sort_order){if desc {" ↓"}else{" ↑"}}else{""};
                                    let layout = if center {
                                        egui::Layout::left_to_right(egui::Align::Center)
                                            .with_main_align(egui::Align::Center)
                                    } else {
                                        egui::Layout::left_to_right(egui::Align::Center)
                                    };
                                    let cell = ui.allocate_ui_with_layout(
                                        egui::vec2(w, 20.),
                                        layout,
                                        |ui| {
                                            ui.set_min_size(egui::vec2(w, 20.));
                                            ui.set_max_width(w);
                                            ui.add(
                                                egui::Label::new(
                                                egui::RichText::new(format!("{}{arrow}",tr(self.language,key)))
                                                        .size(TEXT_SM)
                                                        .strong()
                                                        .color(p.muted),
                                                )
                                            .selectable(false).truncate(),
                                            );
                                        },
                                    );
                                    if ui.interact(cell.response.rect,ui.id().with(("sort",key)),egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){
                                        self.sort_order=if self.sort_order==first {second}else{first};
                                    }
                                    col_rects.push((key, cell.response.rect));
                                }

                                // Column manager button on the far right (replaces the old Rating slot)
                                let (mrect, mresp) = ui.allocate_exact_size(
                                    egui::vec2(manage_w, 20.0),
                                    egui::Sense::click(),
                                );
                                if ui.is_rect_visible(mrect) {
                                    if mresp.hovered() {
                                        ui.painter().rect_filled(
                                            mrect,
                                            egui::CornerRadius::same(RADIUS_SM),
                                            p.surface_card,
                                        );
                                    }
                                    let fg = if mresp.hovered() { p.ink } else { p.muted };
                                    let c = mrect.center();
                                    let stroke = egui::Stroke::new(1.3_f32, fg);
                                    // Crisp 3-bar sliders / columns icon
                                    for (dy, knob_dx) in [(-4.0_f32, -2.5_f32), (0.0, 2.5), (4.0, -1.0)] {
                                        ui.painter().line_segment(
                                            [
                                                egui::pos2(c.x - 6.0, c.y + dy),
                                                egui::pos2(c.x + 6.0, c.y + dy),
                                            ],
                                            stroke,
                                        );
                                        ui.painter().circle_filled(
                                            egui::pos2(c.x + knob_dx, c.y + dy),
                                            1.8,
                                            fg,
                                        );
                                    }
                                }
                                let mresp = mresp.on_hover_text(if is_zh {
                                    "管理显示列"
                                } else {
                                    "Manage columns"
                                });
                                manage_btn_rect = mrect;
                                manage_btn_clicked = mresp.clicked();
                            });
                        });

                    // Column drag-resize dividers between every pair of adjacent visible columns
                    for i in 0..col_rects.len().saturating_sub(1) {
                        let (left_key, left_rect) = col_rects[i];
                        let (right_key, right_rect) = col_rects[i + 1];
                        let mid_x = (left_rect.right() + right_rect.left()) * 0.5;
                        let div_rect = egui::Rect::from_min_max(
                            egui::pos2(mid_x - 4.0, left_rect.top()),
                            egui::pos2(mid_x + 4.0, left_rect.bottom()),
                        );
                        let div_resp = ui.interact(
                            div_rect,
                            ui.id().with(("col_resize", left_key, right_key)),
                            egui::Sense::drag(),
                        );
                        if div_resp.hovered() || div_resp.dragged() {
                            ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            ui.painter().vline(
                                mid_x,
                                left_rect.y_range(),
                                egui::Stroke::new(1.5_f32, p.primary),
                            );
                        } else {
                            ui.painter().vline(
                                mid_x,
                                (left_rect.top() + 4.0)..=(left_rect.bottom() - 4.0),
                                egui::Stroke::new(0.8_f32, p.hairline),
                            );
                        }
                        if div_resp.dragged() {
                            let dx = div_resp.drag_delta().x;
                            if left_key == "title" {
                                // Dragging Title's right border adjusts the column immediately to its right
                                match right_key {
                                    "authors" => {
                                        self.table_columns.authors_w =
                                            (self.table_columns.authors_w - dx).clamp(60.0, 360.0);
                                    }
                                    "year" => {
                                        self.table_columns.year_w =
                                            (self.table_columns.year_w - dx).clamp(38.0, 90.0);
                                    }
                                    "journal" => {
                                        self.table_columns.journal_w =
                                            (self.table_columns.journal_w - dx).clamp(70.0, 360.0);
                                    }
                                    "status" => {
                                        self.table_columns.status_w =
                                            (self.table_columns.status_w - dx).clamp(58.0, 110.0);
                                    }
                                    "rating" => {
                                        self.table_columns.rating_w =
                                            (self.table_columns.rating_w - dx).clamp(54.0, 110.0);
                                    }
                                    _ => {}
                                }
                            } else {
                                match left_key {
                                    "authors" => {
                                        self.table_columns.authors_w =
                                            (self.table_columns.authors_w + dx).clamp(60.0, 360.0);
                                    }
                                    "year" => {
                                        self.table_columns.year_w =
                                            (self.table_columns.year_w + dx).clamp(38.0, 90.0);
                                    }
                                    "journal" => {
                                        self.table_columns.journal_w =
                                            (self.table_columns.journal_w + dx).clamp(70.0, 360.0);
                                    }
                                    "status" => {
                                        self.table_columns.status_w =
                                            (self.table_columns.status_w + dx).clamp(58.0, 110.0);
                                    }
                                    "rating" => {
                                        self.table_columns.rating_w =
                                            (self.table_columns.rating_w + dx).clamp(54.0, 110.0);
                                    }
                                    _ => {}
                                }
                            }
                        }
                        if div_resp.drag_stopped() {
                            prefs_dirty = true;
                        }
                    }

                    // Column visibility manager popup (right-aligned under the manage button)
                    let col_popup_id = ui.make_persistent_id("paper_columns_manager_popup");
                    if manage_btn_clicked {
                        ui.memory_mut(|m| m.toggle_popup(col_popup_id));
                    }
                    if ui.memory(|m| m.is_popup_open(col_popup_id)) {
                        let area_resp = egui::Area::new(col_popup_id)
                            .order(egui::Order::Foreground)
                            .pivot(egui::Align2::RIGHT_TOP)
                            .fixed_pos(egui::pos2(
                                manage_btn_rect.right(),
                                manage_btn_rect.bottom() + 6.0,
                            ))
                            .show(ctx, |ui| {
                                egui::Frame::popup(ui.style()).show(ui, |ui| {
                                    ui.set_min_width(142.0);
                                    ui.label(
                                        egui::RichText::new(if is_zh {
                                            "显示列"
                                        } else {
                                            "Visible columns"
                                        })
                                        .size(TEXT_XS)
                                        .strong()
                                        .color(p.muted),
                                    );
                                    ui.add_space(4.0);
                                    for (key, flag) in [
                                        ("authors", &mut self.table_columns.show_authors),
                                        ("year", &mut self.table_columns.show_year),
                                        ("journal", &mut self.table_columns.show_journal),
                                        ("status", &mut self.table_columns.show_status),
                                        ("rating", &mut self.table_columns.show_rating),
                                    ] {
                                        centered_row(ui, |ui| {
                                            let cb = clean_checkbox(ui, &p, *flag, false);
                                            let lbl = ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(tr(self.language, key))
                                                        .size(TEXT_SM)
                                                        .color(p.ink),
                                                )
                                                .sense(egui::Sense::click()),
                                            );
                                            if cb.clicked() || lbl.clicked() {
                                                *flag = !*flag;
                                                prefs_dirty = true;
                                            }
                                        });
                                    }
                                    ui.separator();
                                    if ui
                                        .button(if is_zh {
                                            "恢复默认列"
                                        } else {
                                            "Reset defaults"
                                        })
                                        .clicked()
                                    {
                                        self.table_columns = PaperTableColumns::default();
                                        prefs_dirty = true;
                                        ui.memory_mut(|m| m.close_popup());
                                    }
                                });
                            });
                        if ui.input(|i| i.key_pressed(egui::Key::Escape))
                            || (!manage_btn_clicked && area_resp.response.clicked_elsewhere())
                        {
                            ui.memory_mut(|m| m.close_popup());
                        }
                    }

                    if prefs_dirty {
                        self.save_prefs();
                    }

                    ui.painter().hline(
                        hdr.response.rect.x_range(),
                        hdr.response.rect.bottom(),
                        egui::Stroke::new(1.0_f32, p.hairline),
                    );
                    ui.add_space(4.);
                }
                // Register first so row and header interactions take precedence.
                if !self.show_trash && !self.show_duplicates && !self.show_recent {
                    ui.interact(ui.available_rect_before_wrap(), ui.id().with("library_background"), egui::Sense::click())
                        .context_menu(|ui| self.library_background_menu(ui, &p, is_zh));
                }
                let groups = self.grouped_paper_rows(is_zh);
                if self.papers.is_empty() && groups.is_none() {
                    ui.add_space(48.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            egui::RichText::new(tr(self.language, "empty"))
                                .size(TEXT_LG)
                                .strong()
                                .color(p.ink),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(if is_zh {
                                "拖入 PDF 或导入 EndNote / RIS 文件，开始整理你的科研文献。"
                            } else {
                                "Drop PDFs or import EndNote / RIS files to build your library."
                            })
                            .color(p.muted),
                        );
                        ui.add_space(12.0);
                        centered_row(ui, |ui| {
                            ui.add_space((ui.available_width() - 260.0).max(0.0) * 0.5);
                            if primary_button(ui, &p, &format!("+ {}", tr(self.language, "import")))
                                .clicked()
                            {
                                self.import_pdfs();
                            }
                            if secondary_button(
                                ui,
                                &p,
                                if is_zh {
                                    "导入 EndNote / RIS"
                                } else {
                                    "Import EndNote / RIS"
                                },
                            )
                            .clicked()
                            {
                                self.import_endnote_or_ris_dialog();
                            }
                        });
                    });
                    return;
                }
                let row_height = if compact { 62.0 } else { 42.0 };
                let mut accept_action: Option<(i64, i64)> = None;
                let mut reject_action: Option<(i64, i64)> = None;
                let mut status_change_action: Option<(i64, &'static str)> = None;
                let mut transfer_action = None;
                let mut group_drop = None;
                let mut header_drop_root: Option<DragPapers> = None;
                let mut header_open: Option<i64> = None;
                let mut header_new_sub: Option<i64> = None;
                let mut header_paste: Option<i64> = None;
                let mut header_rename: Option<i64> = None;
                let has_clipboard = !self.clipboard_paper_ids.is_empty();
                let rename_lbl = tr(self.language, "rename");
                let mut open_summary_action: Option<i64> = None;
                let pending_summary_id = self.ai.pending_summary.as_ref().map(|item| item.paper_id);
                let row_count = groups.as_ref().map_or(self.papers.len(), Vec::len);
                let mut toggle_group = None;
                let mut selection_area=SelectionArea::default();
                let modifiers=ui.input(|i|i.modifiers);
                let modified=modifiers.ctrl || modifiers.command || modifiers.shift;
                let mut scroll = egui::ScrollArea::vertical().auto_shrink([false,false]).drag_to_scroll(false).id_salt("personal_papers");
                if let Some(id) = self.scroll_to_paper_id {
                    let position = match &groups {
                        Some(rows) => rows.iter().position(|row| matches!(row,ListRow::Paper(_,i) if self.papers[*i].id == id)),
                        None => self.papers.iter().position(|paper| paper.id == id),
                    };
                    if let Some(index) = position {
                        let offset = index as f32 * (row_height + ui.spacing().item_spacing.y);
                        scroll = scroll.vertical_scroll_offset((offset - ui.available_height() * 0.5).max(0.));
                    } else { self.scroll_to_paper_id = None; }
                }
                let scrolled=scroll
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                    )
                    .show_rows(ui, row_height, row_count, |ui, range| {
                        // Snapshot only the visible papers before any row action can reload them.
                        enum VisibleRow<'a> {
                            Header(&'a GroupHeader),
                            Paper(Option<i64>, Paper),
                        }
                        let visible: Vec<_> = range.map(|i| {
                            match groups.as_ref().map(|rows| &rows[i]) {
                                Some(ListRow::Header(header)) => VisibleRow::Header(header),
                                Some(ListRow::Paper(group, index)) => {
                                    VisibleRow::Paper(Some(*group), self.papers[*index].clone())
                                }
                                None => VisibleRow::Paper(None, self.papers[i].clone()),
                            }
                        }).collect();
                        let mut render_paper = |ui: &mut egui::Ui, paper: Paper, group: Option<i64>, selection_area:&mut SelectionArea| {
                            let source = group.filter(|&id| id > 0).or(self.selected_collection);
                            let is_selected =
                                self.selected.as_ref().is_some_and(|sel| sel.id == paper.id);
                            let checked = self.selected_ids.contains(&paper.id);
                            let pending_cid = active_cid.filter(|&cid| {
                                self.ai.pending_ai_links.contains(&(paper.id, cid))
                            });

                            let row_bg = if checked {
                                p.primary_tint
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            let row_stroke = if is_selected && self.selected_ids.is_empty() {
                                egui::Stroke::new(1.0_f32, p.primary)
                            } else {
                                egui::Stroke::NONE
                            };

                            let mut title_rect=egui::Rect::NOTHING;
                            let mut row_clicked = false;
                            let mut row_double_clicked = false;
                            let mut badge_rect = egui::Rect::NOTHING;
                            let mut md_badge_rect = egui::Rect::NOTHING;
                            let is_pending_md = pending_summary_id == Some(paper.id);
                            let has_saved_md = self.ai.summary_paper_ids.contains(&paper.id);
                            let (row_rect, _) = ui.allocate_exact_size(
                                egui::vec2(avail_w, row_height),
                                egui::Sense::hover(),
                            );
                            if ui.is_rect_visible(row_rect) {
                                ui.painter().rect(
                                    row_rect,
                                    egui::CornerRadius::same(RADIUS_MD),
                                    row_bg,
                                    row_stroke,
                                    egui::StrokeKind::Inside,
                                );
                            }
                            let inner_rect = row_rect.shrink2(egui::vec2(8.0, 4.0));
                            let row_resp = ui
                                .allocate_new_ui(
                                    egui::UiBuilder::new()
                                        .max_rect(inner_rect)
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                    |ui| {
                                        ui.set_min_size(inner_rect.size());
                                        // Keep checkbox OUTSIDE the row click-interact area so it always toggles cleanly!
                                        let checkbox=clean_checkbox(ui, &p, checked, false);
                                        selection_area.exclude(checkbox.rect);
                                        if checkbox.clicked(){
                                            self.click_paper(paper.id,source,groups.as_deref(),modifiers,true);
                                        }
                                        let cells = centered_row(ui, |ui| {
                                            let status = match paper.reading_status.as_str() {
                                                "To read" => "status_to_read",
                                                "Reading" => "status_reading",
                                                _ => "status_read",
                                            };
                                            let stars =
                                                "★".repeat(paper.rating.clamp(0, 5) as usize);
                                            if compact {
                                                let w = (ui.available_width() - 90. - review_w)
                                                    .max(105.);
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(w, 44.),
                                                    egui::Layout::top_down(egui::Align::Min),
                                                    |ui| {
                                                        ui.set_width(w);
                                                        ui.spacing_mut().item_spacing.y = 2.;
                                                        if self.rename_paper_id == Some(paper.id) {
                                                            self.inline_paper_title(ui,paper.id,w);
                                                        } else {
                                                            ui.add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(&paper.title)
                                                                        .strong()
                                                                        .size(TEXT_BASE)
                                                                        .color(p.ink),
                                                                )
                                                                .truncate()
                                                                .selectable(false),
                                                            );
                                                        }
                                                        let metadata = [
                                                            paper.authors.as_str(),
                                                            paper.year.as_str(),
                                                            paper.journal.as_str(),
                                                        ]
                                                        .into_iter()
                                                        .filter(|text| !text.is_empty())
                                                        .collect::<Vec<_>>()
                                                        .join("  ·  ");
                                                        ui.add(
                                                            egui::Label::new(
                                                                egui::RichText::new(metadata)
                                                                    .size(TEXT_XS)
                                                                    .color(p.muted),
                                                            )
                                                            .truncate()
                                                            .selectable(false),
                                                        );
                                                    },
                                                );
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(75., 44.),
                                                    egui::Layout::top_down(egui::Align::Center),
                                                    |ui| {
                                                        ui.spacing_mut().item_spacing.y = 1.;
                                                        badge_rect = status_badge(
                                                            ui,
                                                            &p,
                                                            &paper.reading_status,
                                                            tr(self.language, status),
                                                        );
                                                        if !stars.is_empty() {
                                                            ui.label(
                                                                egui::RichText::new(stars)
                                                                    .size(10.)
                                                                    .color(p.warning),
                                                            );
                                                        }
                                                    },
                                                );
                                            } else {
                                                // Title (always visible)
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(title_w, 24.),
                                                    egui::Layout::left_to_right(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.set_min_size(egui::vec2(title_w, 24.));
                                                        ui.set_max_width(title_w);
                                                        if self.rename_paper_id == Some(paper.id) {
                                                            self.inline_paper_title(ui,paper.id,title_w);
                                                        } else {
                                                            ui.add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(&paper.title)
                                                                        .strong()
                                                                        .size(TEXT_BASE)
                                                                        .color(p.ink),
                                                                )
                                                                .truncate()
                                                                .selectable(false),
                                                            );
                                                        }
                                                    },
                                                );
                                                for (enabled, text, width, center) in [
                                                    (cols.show_authors, &paper.authors, author_w, false),
                                                    (cols.show_year, &paper.year, year_w, true),
                                                    (cols.show_journal, &paper.journal, journal_w, false),
                                                ] {
                                                    if !enabled {
                                                        continue;
                                                    }
                                                    let layout = if center {
                                                        egui::Layout::left_to_right(
                                                            egui::Align::Center,
                                                        )
                                                        .with_main_align(egui::Align::Center)
                                                    } else {
                                                        egui::Layout::left_to_right(
                                                            egui::Align::Center,
                                                        )
                                                    };
                                                    ui.allocate_ui_with_layout(
                                                        egui::vec2(width, 24.),
                                                        layout,
                                                        |ui| {
                                                            ui.set_min_size(egui::vec2(width, 24.));
                                                            ui.set_max_width(width);
                                                            ui.add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(text)
                                                                        .size(TEXT_SM)
                                                                        .color(p.muted),
                                                                )
                                                                .truncate()
                                                                .selectable(false),
                                                            );
                                                        },
                                                    );
                                                }
                                                if cols.show_status {
                                                    ui.allocate_ui_with_layout(
                                                        egui::vec2(status_w, 24.),
                                                        egui::Layout::left_to_right(
                                                            egui::Align::Center,
                                                        )
                                                        .with_main_align(egui::Align::Center),
                                                        |ui| {
                                                            ui.set_min_size(egui::vec2(
                                                                status_w, 24.,
                                                            ));
                                                            ui.set_max_width(status_w);
                                                            badge_rect = status_badge(
                                                                ui,
                                                                &p,
                                                                &paper.reading_status,
                                                                tr(self.language, status),
                                                            );
                                                        },
                                                    );
                                                }
                                                if cols.show_rating {
                                                    ui.allocate_ui_with_layout(
                                                        egui::vec2(rating_w, 24.),
                                                        egui::Layout::left_to_right(
                                                            egui::Align::Center,
                                                        )
                                                        .with_main_align(egui::Align::Center),
                                                        |ui| {
                                                            ui.set_min_size(egui::vec2(
                                                                rating_w, 24.,
                                                            ));
                                                            ui.set_max_width(rating_w);
                                                            ui.add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(stars)
                                                                        .color(p.warning)
                                                                        .size(TEXT_SM),
                                                                )
                                                                .truncate()
                                                                .selectable(false),
                                                            );
                                                        },
                                                    );
                                                }
                                                // Right-side slot directly below column-manager icon: clickable AI Markdown summary pill
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(manage_w, 24.),
                                                    egui::Layout::left_to_right(
                                                        egui::Align::Center,
                                                    )
                                                    .with_main_align(egui::Align::Center),
                                                    |ui| {
                                                        ui.set_min_size(egui::vec2(manage_w, 24.));
                                                        ui.set_max_width(manage_w);
                                                        if is_pending_md || has_saved_md {
                                                            let (fg, bg) = if is_pending_md {
                                                                (p.primary, p.primary_tint)
                                                            } else {
                                                                (p.accent_teal, p.accent_teal_tint)
                                                            };
                                                            let pill = egui::Frame::NONE
                                                                .fill(bg)
                                                                .stroke(egui::Stroke::new(
                                                                    0.9_f32, fg,
                                                                ))
                                                                .corner_radius(
                                                                    egui::CornerRadius::same(RADIUS_SM),
                                                                )
                                                                .inner_margin(
                                                                    egui::Margin::symmetric(4, 1),
                                                                )
                                                                .show(ui, |ui| {
                                                                    ui.add(
                                                                        egui::Label::new(
                                                                            egui::RichText::new(
                                                                                "MD",
                                                                            )
                                                                            .size(10.0)
                                                                            .strong()
                                                                            .color(fg),
                                                                        )
                                                                        .selectable(false),
                                                                    );
                                                                })
                                                                .response;
                                                            md_badge_rect = pill.rect;
                                                        } else {
                                                            let (slot_r, _) =
                                                                ui.allocate_exact_size(
                                                                    egui::vec2(26.0, 18.0),
                                                                    egui::Sense::hover(),
                                                                );
                                                            if ui.rect_contains_pointer(slot_r)
                                                                || is_selected
                                                            {
                                                                let hovered = ui
                                                                    .rect_contains_pointer(slot_r);
                                                                ui.painter().rect(
                                                                    slot_r,
                                                                    egui::CornerRadius::same(RADIUS_SM),
                                                                    if hovered {
                                                                        p.surface_card
                                                                    } else {
                                                                        egui::Color32::TRANSPARENT
                                                                    },
                                                                    egui::Stroke::new(
                                                                        0.8_f32,
                                                                        if hovered {
                                                                            p.primary
                                                                        } else {
                                                                            p.hairline
                                                                        },
                                                                    ),
                                                                    egui::StrokeKind::Inside,
                                                                );
                                                                ui.painter().text(
                                                                    slot_r.center(),
                                                                    egui::Align2::CENTER_CENTER,
                                                                    "+MD",
                                                                    egui::FontId::proportional(9.5),
                                                                    if hovered {
                                                                        p.primary
                                                                    } else {
                                                                        p.muted_soft
                                                                    },
                                                                );
                                                            }
                                                            md_badge_rect = slot_r;
                                                        }
                                                    },
                                                );
                                            }
                                        });
                                        let mut handle=cells.response.rect;
                                        if compact {handle.max.y=handle.min.y+21.;} else {handle.max.x=handle.min.x+title_w;}
                                        title_rect=handle;
                                        let row_resp = ui.interact(
                                            cells.response.rect,
                                            ui.id().with(("paper_row_click", paper.id)),
                                            egui::Sense::click_and_drag(),
                                        );
                                        // Interactive AI Markdown summary badge (takes click priority over row_resp)
                                        if md_badge_rect.is_positive() && !modified {
                                            selection_area.exclude(md_badge_rect);
                                            let md_resp = ui
                                                .interact(
                                                    md_badge_rect,
                                                    ui.id().with(("md_badge_click", paper.id)),
                                                    egui::Sense::click(),
                                                )
                                                .on_hover_text(if is_pending_md {
                                                    if is_zh {
                                                        "待确认的 AI Markdown 总结（点击预览/确认/撤销）"
                                                    } else {
                                                        "Pending AI Markdown summary (click to review)"
                                                    }
                                                } else if has_saved_md {
                                                    if is_zh {
                                                        "点击查看 / 编辑 AI Markdown 总结文档"
                                                    } else {
                                                        "Click to view / edit AI Markdown summary"
                                                    }
                                                } else if is_zh {
                                                    "点击新建或 AI 生成该文献的 Markdown 总结"
                                                } else {
                                                    "Click to create or AI-generate Markdown summary"
                                                });
                                            if md_resp.clicked() {
                                                open_summary_action = Some(paper.id);
                                            }
                                        }
                                        // Interactive status pill registered AFTER row_resp so clicks on it take priority.
                                        if badge_rect.is_positive() && !modified {
                                            selection_area.exclude(badge_rect);
                                            let badge_resp = ui
                                                .interact(
                                                    badge_rect,
                                                    ui.id().with(("status_badge_click", paper.id)),
                                                    egui::Sense::click(),
                                                )
                                                .on_hover_text(if is_zh {
                                                    "点击切换阅读状态"
                                                } else {
                                                    "Click to change reading status"
                                                });
                                            let popup_id =
                                                ui.make_persistent_id(("status_popup", paper.id));
                                            if badge_resp.clicked() {
                                                ui.memory_mut(|m| m.toggle_popup(popup_id));
                                            }
                                            egui::popup::popup_below_widget(
                                                ui,
                                                popup_id,
                                                &badge_resp,
                                                egui::popup::PopupCloseBehavior::CloseOnClickOutside,
                                                |ui| {
                                                    ui.set_min_width(84.0);
                                                    for (raw, key) in [
                                                        ("To read", "status_to_read"),
                                                        ("Reading", "status_reading"),
                                                        ("Read", "status_read"),
                                                    ] {
                                                        let active = paper.reading_status == raw;
                                                        let label = egui::RichText::new(tr(
                                                            self.language,
                                                            key,
                                                        ))
                                                        .color(if active {
                                                            p.primary
                                                        } else {
                                                            p.ink
                                                        });
                                                        if ui
                                                            .selectable_label(active, label)
                                                            .clicked()
                                                        {
                                                            status_change_action =
                                                                Some((paper.id, raw));
                                                            ui.memory_mut(|m| m.close_popup());
                                                        }
                                                    }
                                                },
                                            );
                                        }
                                        // Per-paper AI Organize review buttons: ✓ (accept) & × (reject back to previous place)
                                        if let Some(cid) = pending_cid {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            let (ok_rect, ok_resp) = ui.allocate_exact_size(
                                                egui::vec2(24.0, 24.0),
                                                egui::Sense::click(),
                                            );
                                            ui.painter().rect(
                                                ok_rect,
                                                egui::CornerRadius::same(6),
                                                if ok_resp.hovered() {
                                                    p.success_tint
                                                } else {
                                                    p.surface_card
                                                },
                                                egui::Stroke::new(
                                                    1.0_f32,
                                                    if ok_resp.hovered() {
                                                        p.success
                                                    } else {
                                                        p.hairline
                                                    },
                                                ),
                                                egui::StrokeKind::Inside,
                                            );
                                            let c = ok_rect.center();
                                            let s = egui::Stroke::new(1.8_f32, p.success);
                                            ui.painter().line_segment(
                                                [egui::pos2(c.x - 4.5, c.y + 0.5), egui::pos2(c.x - 1.2, c.y + 3.8)],
                                                s,
                                            );
                                            ui.painter().line_segment(
                                                [egui::pos2(c.x - 1.2, c.y + 3.8), egui::pos2(c.x + 5.0, c.y - 3.5)],
                                                s,
                                            );
                                            if ok_resp
                                                .on_hover_text(if is_zh {
                                                    "接受 AI 归类"
                                                } else {
                                                    "Accept AI classification"
                                                })
                                                .clicked()
                                            {
                                                accept_action = Some((paper.id, cid));
                                            }

                                            let (no_rect, no_resp) = ui.allocate_exact_size(
                                                egui::vec2(24.0, 24.0),
                                                egui::Sense::click(),
                                            );
                                            ui.painter().rect(
                                                no_rect,
                                                egui::CornerRadius::same(6),
                                                if no_resp.hovered() {
                                                    p.error_tint
                                                } else {
                                                    p.surface_card
                                                },
                                                egui::Stroke::new(
                                                    1.0_f32,
                                                    if no_resp.hovered() {
                                                        p.error
                                                    } else {
                                                        p.hairline
                                                    },
                                                ),
                                                egui::StrokeKind::Inside,
                                            );
                                            let c = no_rect.center();
                                            let s = egui::Stroke::new(1.8_f32, p.error);
                                            ui.painter().line_segment(
                                                [egui::pos2(c.x - 3.8, c.y - 3.8), egui::pos2(c.x + 3.8, c.y + 3.8)],
                                                s,
                                            );
                                            ui.painter().line_segment(
                                                [egui::pos2(c.x + 3.8, c.y - 3.8), egui::pos2(c.x - 3.8, c.y + 3.8)],
                                                s,
                                            );
                                            if no_resp
                                                .on_hover_text(if is_zh {
                                                    "拒绝 AI 归类，退回原位置"
                                                } else {
                                                    "Reject & return to previous state"
                                                })
                                                .clicked()
                                            {
                                                reject_action = Some((paper.id, cid));
                                            }
                                        }
                                        row_resp
                                    },
                                )
                                .inner;
                            // Subtle hover highlight & clean editorial hairline divider
                            if !is_selected {
                                if row_resp.hovered() {
                                    ui.painter().rect_filled(
                                        row_rect,
                                        egui::CornerRadius::same(RADIUS_MD),
                                        p.surface_card.gamma_multiply_u8(120),
                                    );
                                }
                                ui.painter().hline(
                                    (row_rect.left() + 8.0)..=(row_rect.right() - 8.0),
                                    row_rect.bottom(),
                                    egui::Stroke::new(0.75_f32, p.hairline_soft),
                                );
                            }

                            let response = row_resp.on_hover_text(format!(
                                "{}\n{} · {} · {}",
                                paper.title, paper.authors, paper.journal, paper.year
                            ));
                            if self.scroll_to_paper_id == Some(paper.id) {
                                response.scroll_to_me(Some(egui::Align::Center));
                                self.scroll_to_paper_id = None;
                            }
                            selection_area.row(row_rect,paper.id,source);
                            selection_area.exclude(title_rect);
                            let from_title=ui.input(|i|i.pointer.press_origin()).is_some_and(|pos|title_rect.contains(pos));
                            if response.drag_started() && from_title && !self.show_trash {
                                let paper_ids = if checked {
                                    self.selected_ids.iter().copied().collect()
                                } else {vec![paper.id]};
                                response.dnd_set_drag_payload(DragPapers {paper_ids,source_collection:source});
                            }
                            response.context_menu(|ui| {
                                use crate::theme::{ctx_menu_danger, ctx_menu_item, ctx_menu_sep};
                                crate::theme::apply_context_menu_style(ui, &p);
                                let targets = self.action_targets(&paper, checked);
                                let target_ids: Vec<i64> =
                                    targets.iter().map(|item| item.id).collect();
                                let multi = targets.len() > 1;
                                let pdf_ready = !paper.pdf_path.trim().is_empty()
                                    && std::path::Path::new(paper.pdf_path.trim()).is_file();
                                let reveal_ready = [paper.source_path.trim(), paper.pdf_path.trim()]
                                    .iter()
                                    .any(|raw| {
                                        if raw.is_empty() {
                                            return false;
                                        }
                                        let path = std::path::Path::new(raw);
                                        path.exists()
                                            || path
                                                .parent()
                                                .is_some_and(|parent| !parent.as_os_str().is_empty() && parent.exists())
                                    });
                                let multi_hint = if is_zh {
                                    "多选时不可用，请只选择一篇文献"
                                } else {
                                    "Select a single paper to use this action"
                                };
                                let pdf_hint = if is_zh {
                                    "该文献没有可用的本地 PDF"
                                } else {
                                    "No local PDF is available"
                                };
                                if !self.show_trash {
                                    self.pool_menu(ui, &p, &targets);
                                }
                                let open_enabled = !multi && pdf_ready;
                                let open = ctx_menu_item(
                                    ui,
                                    &p,
                                    tr(self.language, "open_pdf"),
                                    Some("Enter"),
                                    open_enabled,
                                );
                                let open = if open_enabled {
                                    open
                                } else {
                                    open.on_hover_text(if multi { multi_hint } else { pdf_hint })
                                };
                                if open.clicked() {
                                    if let Err(error) = self.open_paper_detached(&paper) {
                                        self.set_notice(NoticeKind::Error, error);
                                    }
                                    ui.close_menu();
                                }
                                let external_enabled = !multi && pdf_ready;
                                let external = ctx_menu_item(
                                    ui,
                                    &p,
                                    if is_zh {
                                        "用外部程序打开"
                                    } else {
                                        "Open externally"
                                    },
                                    None,
                                    external_enabled,
                                );
                                let external = if external_enabled {
                                    external
                                } else {
                                    external.on_hover_text(if multi { multi_hint } else { pdf_hint })
                                };
                                if external.clicked() {
                                    if let Err(err) = self.open_external(&paper) {
                                        self.set_notice(NoticeKind::Error, err);
                                    }
                                    ui.close_menu();
                                }
                                let reveal_enabled = !multi && reveal_ready;
                                let reveal = ctx_menu_item(
                                    ui,
                                    &p,
                                    if is_zh {
                                        "打开所在文件夹"
                                    } else {
                                        "Reveal in folder"
                                    },
                                    None,
                                    reveal_enabled,
                                );
                                let reveal = if reveal_enabled {
                                    reveal
                                } else {
                                    reveal.on_hover_text(if multi {
                                        multi_hint
                                    } else if is_zh {
                                        "找不到原始文件或其所在文件夹"
                                    } else {
                                        "Original file and folder are unavailable"
                                    })
                                };
                                if reveal.clicked() {
                                    Self::reveal_paper_location(&paper);
                                    ui.close_menu();
                                }
                                ctx_menu_sep(ui, &p);
                                if !self.show_trash {
                                    if ctx_menu_item(
                                        ui,
                                        &p,
                                        if is_zh { "剪切" } else { "Cut" },
                                        Some("Ctrl+X"),
                                        source.is_some() && !target_ids.is_empty(),
                                    )
                                    .clicked()
                                    {
                                        self.copy_papers_to_clipboard(
                                            ctx,
                                            target_ids.clone(),
                                            source,
                                        );
                                        ui.close_menu();
                                    }
                                    if ctx_menu_item(
                                        ui,
                                        &p,
                                        if is_zh { "复制" } else { "Copy" },
                                        Some("Ctrl+C"),
                                        !target_ids.is_empty(),
                                    )
                                    .clicked()
                                    {
                                        self.copy_papers_to_clipboard(
                                            ctx,
                                            target_ids.clone(),
                                            None,
                                        );
                                        ui.close_menu();
                                    }
                                    if let Some(target_col) = self.selected_collection {
                                        if !self.clipboard_paper_ids.is_empty()
                                            && ctx_menu_item(
                                                ui,
                                                &p,
                                                if is_zh {
                                                    "粘贴到当前合集"
                                                } else {
                                                    "Paste here"
                                                },
                                                Some("Ctrl+V"),
                                                true,
                                            )
                                            .clicked()
                                        {
                                            self.paste_papers_to(target_col);
                                            ui.close_menu();
                                        }
                                    }
                                }
                                let rename_enabled = !multi;
                                let rename = ctx_menu_item(
                                    ui,
                                    &p,
                                    if is_zh { "重命名…" } else { "Rename…" },
                                    Some("F2"),
                                    rename_enabled,
                                );
                                let rename = if rename_enabled {
                                    rename
                                } else {
                                    rename.on_hover_text(multi_hint)
                                };
                                if rename.clicked() {
                                    self.rename_paper_id = Some(paper.id);
                                    self.rename_paper_title = paper.title.clone();
                                    self.rename_paper_focus_pending = true;
                                    ui.close_menu();
                                }
                                if !self.show_trash {
                                    for moving in [true, false] {
                                        if let Some(action) = self.collection_transfer_menu(
                                            ui,
                                            &p,
                                            &targets,
                                            &target_ids,
                                            source,
                                            moving,
                                            is_zh,
                                        ) {
                                            transfer_action = Some(action);
                                        }
                                    }
                                }
                                if !self.show_trash {
                                    ctx_menu_sep(ui, &p);
                                    if ctx_menu_item(
                                        ui,
                                        &p,
                                        if is_zh {
                                            "插入到 WordCraft (.docx)"
                                        } else {
                                            "Insert into WordCraft (.docx)"
                                        },
                                        None,
                                        !targets.is_empty(),
                                    )
                                    .clicked()
                                    {
                                        self.cite_in_wordcraft(&targets);
                                        ui.close_menu();
                                    }
                                    if ctx_menu_item(
                                        ui,
                                        &p,
                                        if is_zh {
                                            "插入到当前 Microsoft Word"
                                        } else {
                                            "Insert into active Microsoft Word"
                                        },
                                        None,
                                        !targets.is_empty(),
                                    )
                                    .clicked()
                                    {
                                        self.cite_in_ms_word(&targets);
                                        ui.close_menu();
                                    }
                                    if ctx_menu_item(
                                        ui,
                                        &p,
                                        if is_zh {
                                            "复制 EndNote 临时标记"
                                        } else {
                                            "Copy EndNote temporary tag"
                                        },
                                        None,
                                        !targets.is_empty(),
                                    )
                                    .clicked()
                                    {
                                        let txt = targets
                                            .iter()
                                            .map(endnote_temp_citation)
                                            .collect::<Vec<_>>()
                                            .join("\n");
                                        ctx.copy_text(txt.clone());
                                        self.set_notice(
                                            NoticeKind::Success,
                                            if is_zh {
                                                if targets.len() > 1 {
                                                    format!("已复制 {} 条 EndNote 临时标记", targets.len())
                                                } else {
                                                    format!("已复制 EndNote 临时标记：{txt}")
                                                }
                                            } else if targets.len() > 1 {
                                                format!("Copied {} EndNote tags", targets.len())
                                            } else {
                                                format!("Copied EndNote tag: {txt}")
                                            },
                                        );
                                        ui.close_menu();
                                    }
                                    if ctx_menu_item(
                                        ui,
                                        &p,
                                        if is_zh {
                                            "复制格式化参考文献"
                                        } else {
                                            "Copy formatted reference"
                                        },
                                        None,
                                        !targets.is_empty(),
                                    )
                                    .clicked()
                                    {
                                        let txt = targets
                                            .iter()
                                            .map(|item| format_reference(item, self.citation_style))
                                            .collect::<Vec<_>>()
                                            .join("\n");
                                        ctx.copy_text(txt);
                                        self.set_notice(
                                            NoticeKind::Success,
                                            if is_zh {
                                                if targets.len() > 1 {
                                                    format!("已复制 {} 条格式化参考文献", targets.len())
                                                } else {
                                                    "已复制格式化参考文献文本。".to_owned()
                                                }
                                            } else if targets.len() > 1 {
                                                format!("Copied {} formatted references", targets.len())
                                            } else {
                                                "Copied formatted reference.".to_owned()
                                            },
                                        );
                                        ui.close_menu();
                                    }
                                }
                                ctx_menu_sep(ui, &p);
                                if self.show_trash {
                                    if ctx_menu_item(
                                        ui,
                                        &p,
                                        tr(self.language, "restore_item"),
                                        None,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        for id in &target_ids {
                                            if let Err(error) = self.restore_from_trash(*id) {
                                                self.set_notice(NoticeKind::Error, error);
                                            }
                                        }
                                        self.selected_ids.retain(|id| !target_ids.contains(id));
                                        ui.close_menu();
                                    }
                                    if ctx_menu_danger(
                                        ui,
                                        &p,
                                        tr(self.language, "delete_forever"),
                                        None,
                                    )
                                    .clicked()
                                    {
                                        let single = if checked { None } else { Some(paper.id) };
                                        if let Err(error) = self.request_delete(single) {
                                            self.set_notice(NoticeKind::Error, error);
                                        }
                                        ui.close_menu();
                                    }
                                } else {
                                    if ctx_menu_danger(
                                        ui,
                                        &p,
                                        tr(self.language, "move_trash"),
                                        Some("Del"),
                                    )
                                    .clicked()
                                    {
                                        let result = if checked {
                                            self.batch_trash()
                                        } else {
                                            self.remove_to_trash(paper.id)
                                        };
                                        if let Err(error) = result {
                                            self.set_notice(NoticeKind::Error, error);
                                        }
                                        ui.close_menu();
                                    }
                                }
                            });
                            let on_title=response.interact_pointer_pos().is_some_and(|pos|title_rect.contains(pos));
                            if response.clicked() && (on_title || modified) {
                                self.click_paper(paper.id,source,groups.as_deref(),modifiers,false);
                                row_clicked = !modified;
                            }
                            if row_clicked {
                                // egui's click count also includes clicks on the toolbar and other papers.
                                let key=egui::Id::new("library_title_click");
                                let now=ui.input(|i|i.time);
                                let limit=ctx.options(|o|o.input_options.max_double_click_delay);
                                let pos=response.interact_pointer_pos().unwrap();
                                let previous=ui.data_mut(|d|d.remove_temp::<(Option<i64>,i64,egui::Pos2,f64)>(key));
                                row_double_clicked=previous.is_some_and(|(folder,id,prev,t)|{
                                    folder==source && id==paper.id && now-t<=limit && prev.distance(pos)<8.
                                });
                                if !row_double_clicked{
                                    ui.data_mut(|d|d.insert_temp(key,(source,paper.id,pos,now)));
                                }
                            }
                            if row_clicked { self.show_details_panel = true; }
                            if row_clicked && !is_selected {
                                if let Err(error) = self.select_for_edit(Some(paper.clone())) {
                                    self.set_notice(NoticeKind::Error, error);
                                    return;
                                }
                            }
                            if row_double_clicked {
                                if paper.pdf_path.trim().is_empty() {
                                    self.set_notice(
                                        NoticeKind::Error,
                                        if is_zh {
                                            "该文献尚未关联 PDF 附件。"
                                        } else {
                                            "No PDF attached to this paper."
                                        },
                                    );
                                } else if let Err(error) = self.open_paper_detached(&paper) {
                                    self.set_notice(NoticeKind::Error, error);
                                }
                            }
                        };
                        for row in visible {
                            match row {
                                VisibleRow::Header(header) => {
                                    let response = header.show(ui, row_height, &p);
                                    selection_area.exclude(response.rect);
                                    let target_cid = header.key.1;
                                    if response.dnd_hover_payload::<DragPapers>().is_some() {
                                        ui.painter().rect_stroke(response.rect, 6., egui::Stroke::new(2.0_f32, p.primary), egui::StrokeKind::Inside);
                                        if let Some(payload) = response.dnd_release_payload::<DragPapers>() {
                                            if target_cid > 0 {
                                                group_drop = Some((payload, target_cid));
                                            } else {
                                                header_drop_root = Some((*payload).clone());
                                            }
                                        }
                                    }
                                    if response.clicked() {
                                        toggle_group = Some(header.key);
                                    }
                                    if target_cid > 0 {
                                        response.context_menu(|ui| {
                                            crate::theme::apply_context_menu_style(ui, &p);
                                            if crate::theme::ctx_menu_item(
                                                ui,
                                                &p,
                                                if is_zh { "打开合集" } else { "Open collection" },
                                                None,
                                                true,
                                            )
                                            .clicked()
                                            {
                                                header_open = Some(target_cid);
                                                ui.close_menu();
                                            }
                                            if crate::theme::ctx_menu_item(
                                                ui,
                                                &p,
                                                if is_zh { "新建子合集" } else { "New sub-collection" },
                                                None,
                                                true,
                                            )
                                            .clicked()
                                            {
                                                header_new_sub = Some(target_cid);
                                                ui.close_menu();
                                            }
                                            if has_clipboard
                                                && crate::theme::ctx_menu_item(
                                                    ui,
                                                    &p,
                                                    if is_zh { "粘贴文献到此处" } else { "Paste papers here" },
                                                    Some("Ctrl+V"),
                                                    true,
                                                )
                                                .clicked()
                                            {
                                                header_paste = Some(target_cid);
                                                ui.close_menu();
                                            }
                                            crate::theme::ctx_menu_sep(ui, &p);
                                            if crate::theme::ctx_menu_item(
                                                ui,
                                                &p,
                                                rename_lbl,
                                                Some("F2"),
                                                true,
                                            )
                                            .clicked()
                                            {
                                                header_rename = Some(target_cid);
                                                ui.close_menu();
                                            }
                                        });
                                    }
                                }
                                VisibleRow::Paper(Some(group), paper) => {
                                    ui.push_id((group, paper.id), |ui| render_paper(ui, paper, Some(group),&mut selection_area));
                                }
                                VisibleRow::Paper(None, paper) => render_paper(ui, paper, None,&mut selection_area),
                            }
                        }
                    });
                selection_area.update(self,ui,&p,groups.as_deref(),row_height,scrolled,shortcuts);
                if let Some(key) = toggle_group {
                    if !self.collapsed_paper_groups.remove(&key) {
                        self.collapsed_paper_groups.insert(key);
                    }
                }
                if let Some(pid) = open_summary_action {
                    self.open_summary_viewer(pid);
                }
                if let Some((pid, status)) = status_change_action {
                    if let Err(err) = self.set_paper_status(pid, status) {
                        self.set_notice(NoticeKind::Error, err);
                    }
                }
                if let Some((papers, target)) = transfer_action {
                    if let Some(id)=target {self.transfer_papers(&papers,id,false);}
                    else if let Err(e)=self.remove_membership(&papers){self.set_notice(NoticeKind::Error,e);}
                }
                if let Some((papers, target)) = group_drop {
                    self.transfer_papers(&papers, target, false);
                }
                if let Some(papers) = header_drop_root {
                    if let Err(e) = self.remove_membership(&papers) {
                        self.set_notice(NoticeKind::Error, e);
                    }
                }
                if let Some(cid) = header_open {
                    self.selected_collection = Some(cid);
                    self.expanded_collections.insert(cid);
                }
                if let Some(cid) = header_new_sub {
                    self.new_subcollection_parent = Some(cid);
                    self.new_subcollection_name.clear();
                    self.expanded_collections.insert(cid);
                }
                if let Some(cid) = header_paste {
                    self.paste_papers_to(cid);
                }
                if let Some(cid) = header_rename {
                    if let Some(col) = self.collections.iter().find(|c| c.id == cid).cloned() {
                        self.rename_collection_id = Some(cid);
                        self.new_collection_name = self.collection_display_name(&col);
                    }
                }
                if let Some((pid, cid)) = accept_action {
                    if let Err(err) = self.accept_ai_link(pid, cid) {
                        self.set_notice(NoticeKind::Error, err);
                    }
                }
                if let Some((pid, cid)) = reject_action {
                    if let Err(err) = self.reject_ai_link(pid, cid) {
                        self.set_notice(NoticeKind::Error, err);
                    }
                }
            });
    }
}
