use super::paper_list::centered_row;
use super::*;
use crate::app::lan::{Dialog, Download};
use crate::collab::protocol::SyncPayload;
use crate::models::{now, GroupFolder, GroupPaper};

struct DragPaper(GroupPaper);

pub(super) fn folder_label(folders: &[GroupFolder], id: Option<&str>) -> String {
    let mut path = Vec::new();
    let mut current = id;
    for _ in 0..32 {
        let Some(item) = folders.iter().find(|f| Some(f.id.as_str()) == current) else {
            break;
        };
        path.push(item.name.as_str());
        current = item.parent_id.as_deref();
    }
    path.reverse();
    if path.is_empty() {
        "根目录".into()
    } else {
        path.join(" / ")
    }
}

fn shortened(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        format!(
            "{}…",
            text.chars().take(max.saturating_sub(1)).collect::<String>()
        )
    } else {
        text.to_owned()
    }
}

impl PaperApp {
    fn root_folder_button(&mut self, ui: &mut egui::Ui, group: &str, zh: bool) {
        if ui
            .button(if zh {
                "新建一级文件夹"
            } else {
                "New top-level folder"
            })
            .clicked()
        {
            self.lan.dialog = Some(Dialog::Folder {
                group: group.into(),
                id: None,
                parent: None,
                name: String::new(),
            });
            ui.close_menu();
        }
    }

    fn admin_button(&mut self, ui: &mut egui::Ui, g: &crate::models::GroupInfo, zh: bool) {
        if matches!(g.role.as_str(), "host" | "cloud_host")
            && ui
                .button(if zh {
                    "管理员权限"
                } else {
                    "Administrators"
                })
                .clicked()
        {
            // A sidebar menu may belong to a group other than the visible library.
            let mut known = std::collections::BTreeMap::new();
            if self.lan.active.as_ref() != Some(&g.id) {
                match crate::database::shared::papers(&self.db, &g.id) {
                    Ok(papers) => {
                        for paper in papers {
                            known.entry(paper.uploaded_by_id).or_insert(paper.uploaded_by_name);
                        }
                    }
                    Err(e) => self.set_notice(NoticeKind::Error, e),
                }
            }
            self.lan.dialog = Some(Dialog::Admins {
                known,
                group: g.id.clone(),
                selected: None,
            });
            ui.close_menu();
        }
    }
    pub(super) fn group_sidebar(&mut self, ui: &mut egui::Ui, p: &ThemePalette, zh: bool) {
        centered_row(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.scope(|ui| {
                    let v = ui.visuals_mut();
                    v.widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                    v.widgets.inactive.bg_fill = egui::Color32::TRANSPARENT;
                    v.widgets.inactive.bg_stroke = egui::Stroke::NONE;
                    ui.menu_button(
                        egui::RichText::new("+").size(14.0).strong().color(p.muted),
                        |ui| {
                            if ui
                                .button(if zh { "创建群组" } else { "Create group" })
                                .clicked()
                            {
                                self.lan.health_feedback = None;
                                self.lan.dialog = Some(Dialog::Create {
                                    name: String::new(),
                                    use_cloud: true,
                                    server_addr: self.cloud_server_addr.clone(),
                                    server_key: String::new(),
                                });
                                ui.close_menu();
                            }
                            if ui
                                .button(if zh { "加入群组" } else { "Join group" })
                                .clicked()
                            {
                                self.lan.join_dialog(None, &self.cloud_server_addr);
                                ui.close_menu();
                            }
                        },
                    )
                    .response
                    .on_hover_text(if zh {
                        "创建或加入云端/局域网共读群组"
                    } else {
                        "Create or join a cloud or LAN reading group"
                    });
                });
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
                    if self.sidebar_groups_open {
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
                        if zh { "群组" } else { "Groups" },
                        egui::FontId::proportional(11.5),
                        if resp.hovered() { p.ink } else { p.muted },
                    );
                }
                if resp.clicked() {
                    self.sidebar_groups_open = !self.sidebar_groups_open;
                }
            });
        });
        if !self.sidebar_groups_open {
            return;
        }
        ui.add_space(3.);
        if self.groups.is_empty() {
            ui.label(
                egui::RichText::new(if zh {
                    "点右侧 + 创建或加入群组"
                } else {
                    "Click + to create or join"
                })
                .size(TEXT_XS)
                .color(p.muted_soft),
            );
            return;
        }
        for g in self.groups.clone() {
            let selected = self.lan.active.as_ref() == Some(&g.id);
            let connected = self.lan.online.contains(&g.id);
            let count_key = ui.id().with(("group_paper_count", &g.id));
            let count=ui.data(|data|data.get_temp::<(i64,usize)>(count_key))
                .filter(|(seq,_)|*seq==g.last_seq).map(|(_,n)|n).unwrap_or_else(||{
                    let n=self.db.query_row("SELECT count(*) FROM group_papers WHERE group_id=?1 AND deleted_at IS NULL",[&g.id],|r|r.get::<_,usize>(0)).unwrap_or(0);
                    ui.data_mut(|data|data.insert_temp(count_key,(g.last_seq,n)));
                    n
                });
            let chars = ((ui.available_width() - 123.) / 14.).clamp(2., 12.) as usize;
            let response = sidebar_nav_item(
                ui,
                p,
                if selected {
                    Icon::Disclosure {
                        open: !self.lan.tree_collapsed,
                    }
                } else {
                    Icon::Group
                },
                selected,
                &shortened(&g.name, chars),
                None,
            );
            ui.painter().text(
                response.rect.right_center() - egui::vec2(50., 0.),
                egui::Align2::RIGHT_CENTER,
                format!("{count}篇"),
                egui::FontId::proportional(11.5),
                p.muted,
            );
            if let Some(members) = self.lan.members.get(&g.id) {
                ui.painter().text(
                    response.rect.right_center() - egui::vec2(10., 0.),
                    egui::Align2::RIGHT_CENTER,
                    members.len(),
                    egui::FontId::proportional(12.),
                    p.accent_teal,
                );
            }
            ui.painter().circle_filled(
                egui::pos2(response.rect.right() - 35., response.rect.center().y),
                3.5,
                if connected { p.success } else { p.muted_soft },
            );
            if response.clicked() {
                if selected {
                    self.lan.tree_collapsed = !self.lan.tree_collapsed;
                } else {
                    self.select_group(&g.id, None, false);
                }
            }
            response.clone().on_hover_text(format!(
                "{} · {}",
                g.name,
                self.lan.status.get(&g.id).map_or("在线", String::as_str)
            ));
            response.context_menu(|ui| {
                self.root_folder_button(ui, &g.id, zh);
                self.admin_button(ui, &g, zh);
                if ui.button("连接信息").clicked() {
                    self.lan.dialog = Some(Dialog::Info(g.id.clone()));
                    ui.close_menu();
                }
                if ui.button("修改本群用户名…").clicked() {
                    let current = self.group_nicknames.get(&g.id).cloned().unwrap_or_default();
                    self.lan.dialog = Some(Dialog::GroupNickname {
                        group_id: g.id.clone(),
                        name: current,
                    });
                    ui.close_menu();
                }
                if matches!(g.role.as_str(), "member" | "cloud_host")
                    && ui.button("更新地址并重连").clicked()
                {
                    self.lan.join_dialog(Some(&g), &self.cloud_server_addr);
                    ui.close_menu();
                }
                ui.separator();
                let is_owner = matches!(g.role.as_str(), "host" | "cloud_host");
                let label = if is_owner {
                    "解散群组…"
                } else {
                    "退出群组…"
                };
                if ui
                    .button(egui::RichText::new(label).color(p.error))
                    .clicked()
                {
                    self.lan.dialog = Some(Dialog::Dissolve(g.id.clone()));
                    ui.close_menu();
                }
            });
            if selected && !self.lan.tree_collapsed {
                ui.indent(("group_tree", &g.id), |ui| {
                    let folded = self.lan.collapsed_roots.contains(&g.id);
                    let root = sidebar_nav_item(
                        ui,
                        p,
                        Icon::Disclosure { open: !folded },
                        !self.lan.trash && self.lan.folder.is_none(),
                        if zh {
                            "全部群组文献"
                        } else {
                            "All papers"
                        },
                        Some(
                            self.lan
                                .papers
                                .iter()
                                .filter(|p| p.deleted_at.is_none())
                                .count(),
                        ),
                    );
                    if root.clicked() {
                        let arrow = root
                            .interact_pointer_pos()
                            .is_some_and(|pos| pos.x < root.rect.left() + 32.);
                        if folded {
                            self.lan.collapsed_roots.remove(&g.id);
                        } else {
                            self.lan.collapsed_roots.insert(g.id.clone());
                        }
                        if !arrow {
                            self.select_group(&g.id, None, false);
                        }
                    }
                    root.context_menu(|ui| self.root_folder_button(ui, &g.id, zh));
                    self.drop_paper(&root, &g.id, None);
                    if !self.lan.collapsed_roots.contains(&g.id) {
                        let mut nodes: Vec<_> = self
                            .lan
                            .folders
                            .iter()
                            .filter(|f| f.parent_id.is_none())
                            .rev()
                            .map(|f| (f.clone(), 0usize))
                            .collect();
                        let mut shown = HashSet::new();
                        while let Some((folder, depth)) = nodes.pop() {
                            if !shown.insert(folder.id.clone()) {
                                continue;
                            }
                            let key = (g.id.clone(), folder.id.clone());
                            let has_children = self
                                .lan
                                .folders
                                .iter()
                                .any(|f| f.parent_id.as_ref() == Some(&folder.id));
                            let collapsed = self.lan.collapsed_folders.contains(&key);
                            centered_row(ui, |ui| {
                                if depth > 0 {
                                    ui.add_space((depth.min(5) * 10) as f32);
                                }
                                if has_children {
                                    if icon_button(
                                        ui,
                                        Icon::Disclosure { open: !collapsed },
                                        p.ink,
                                        p.surface_card,
                                        None,
                                        20.,
                                    )
                                    .clicked()
                                    {
                                        if collapsed {
                                            self.lan.collapsed_folders.remove(&key);
                                        } else {
                                            self.lan.collapsed_folders.insert(key.clone());
                                        }
                                    }
                                } else {
                                    ui.add_space(20. + ui.spacing().item_spacing.x);
                                }
                                let resp = sidebar_nav_item(
                                    ui,
                                    p,
                                    Icon::Folder,
                                    self.lan.folder.as_ref() == Some(&folder.id) && !self.lan.trash,
                                    &shortened(
                                        &folder.name,
                                        ((ui.available_width() - 66.) / 14.).clamp(2., 12.)
                                            as usize,
                                    ),
                                    Some(
                                        self.lan
                                            .papers
                                            .iter()
                                            .filter(|p| {
                                                p.deleted_at.is_none()
                                                    && p.folder_id.as_ref() == Some(&folder.id)
                                            })
                                            .count(),
                                    ),
                                );
                                if resp.clicked() {
                                    if has_children {
                                        if self.lan.folder.as_ref() == Some(&folder.id)
                                            && !collapsed
                                        {
                                            self.lan.collapsed_folders.insert(key.clone());
                                        } else {
                                            self.lan.collapsed_folders.remove(&key);
                                        }
                                    }
                                    self.select_group(&g.id, Some(folder.id.clone()), false);
                                }
                                self.drop_paper(&resp, &g.id, Some(folder.id.clone()));
                                resp.clone().on_hover_text(folder_label(
                                    &self.lan.folders,
                                    Some(&folder.id),
                                ));
                                resp.context_menu(|ui| {
                                    crate::theme::apply_context_menu_style(ui, p);
                                    if crate::theme::ctx_menu_item(ui, p, "新建子文件夹", None, true).clicked() {
                                        self.lan.collapsed_folders.remove(&key);
                                        self.lan.dialog = Some(Dialog::Folder {
                                            group: g.id.clone(),
                                            id: None,
                                            parent: Some(folder.id.clone()),
                                            name: String::new(),
                                        });
                                        ui.close_menu();
                                    }
                                    if let Some((cg, cpapers, _)) = self.group_clipboard.clone() {
                                        if cg == g.id && !cpapers.is_empty()
                                            && crate::theme::ctx_menu_item(
                                                ui,
                                                p,
                                                &format!("粘贴文献到此处 ({})", cpapers.len()),
                                                Some("Ctrl+V"),
                                                true,
                                            )
                                            .clicked()
                                        {
                                            self.paste_group_papers(&g.id, Some(folder.id.clone()));
                                            ui.close_menu();
                                        }
                                    }
                                    if !self.group_rights(&g.id).folders {
                                        return;
                                    }
                                    crate::theme::ctx_menu_sep(ui, p);
                                    if crate::theme::ctx_menu_item(ui, p, "重命名", Some("F2"), true).clicked() {
                                        self.lan.dialog = Some(Dialog::Folder {
                                            group: g.id.clone(),
                                            id: Some(folder.id.clone()),
                                            parent: folder.parent_id.clone(),
                                            name: folder.name.clone(),
                                        });
                                        ui.close_menu();
                                    }
                                    ui.menu_button("更改上级目录…", |ui| {
                                        crate::theme::apply_context_menu_style(ui, p);
                                        ui.weak("整个文件夹及其内容一起移动");
                                        let mut found = false;
                                        for dest in std::iter::once(None).chain(
                                            self.lan
                                                .folders
                                                .clone()
                                                .into_iter()
                                                .map(|f| Some(f.id)),
                                        ) {
                                            let mut ancestor = dest.as_ref();
                                            let mut cycle = false;
                                            while let Some(id) = ancestor {
                                                if id == &folder.id {
                                                    cycle = true;
                                                    break;
                                                }
                                                ancestor = self
                                                    .lan
                                                    .folders
                                                    .iter()
                                                    .find(|f| &f.id == id)
                                                    .and_then(|f| f.parent_id.as_ref());
                                            }
                                            if cycle || dest == folder.parent_id {
                                                continue;
                                            }
                                            found = true;
                                            if crate::theme::ctx_menu_item(
                                                ui,
                                                p,
                                                &folder_label(&self.lan.folders, dest.as_deref()),
                                                None,
                                                true,
                                            )
                                            .clicked()
                                            {
                                                let old_parent = folder.parent_id.clone();
                                                let mut moved = folder.clone();
                                                moved.parent_id = dest.clone();
                                                self.submit_notice(
                                                    &g.id,
                                                    SyncPayload::FolderUpsert { folder: moved },
                                                );
                                                self.pending_moves.push(PendingMove::GroupFolderMove {
                                                    group_id: g.id.clone(),
                                                    folder_id: folder.id.clone(),
                                                    old_parent,
                                                    new_parent: dest,
                                                });
                                                self.redo_moves.clear();
                                                ui.close_menu();
                                            }
                                        }
                                        if !found {
                                            ui.weak("暂无其他可选目录");
                                        }
                                    });
                                    crate::theme::ctx_menu_sep(ui, p);
                                    if crate::theme::ctx_menu_danger(ui, p, "删除文件夹…", None).clicked() {
                                        self.lan.dialog =
                                            Some(Dialog::DeleteFolder(folder.clone()));
                                        ui.close_menu();
                                    }
                                });
                            });
                            if !has_children || self.lan.collapsed_folders.contains(&key) {
                                continue;
                            }
                            nodes.extend(
                                self.lan
                                    .folders
                                    .iter()
                                    .filter(|f| f.parent_id.as_ref() == Some(&folder.id))
                                    .rev()
                                    .map(|f| (f.clone(), depth + 1)),
                            );
                        }
                    }
                    if sidebar_nav_item(
                        ui,
                        p,
                        Icon::Trash,
                        self.lan.trash,
                        if zh { "群组回收站" } else { "Group trash" },
                        Some(
                            self.lan
                                .papers
                                .iter()
                                .filter(|p| p.deleted_at.is_some())
                                .count(),
                        ),
                    )
                    .clicked()
                    {
                        self.select_group(&g.id, None, true);
                    }
                });
            }
        }
    }

    fn drop_paper(&mut self, target: &egui::Response, group: &str, folder: Option<String>) {
        if let Some(dragged) = target.dnd_release_payload::<DragPaper>() {
            if dragged.0.group_id == group {
                self.move_group_paper(&dragged.0, folder);
            }
        }
    }

    fn paper_rights(&self, paper: &GroupPaper) -> crate::collab::protocol::Permissions {
        let mut rights = self.group_rights(&paper.group_id);
        if paper.uploaded_by_id == self.identity.user_id {
            rights.edit = true;
            rights.trash = true;
            rights.purge = true;
        }
        rights
    }
    pub(super) fn group_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() || self.lan.dialog.is_some() {
            return;
        }
        let (undo, redo, paste) = ctx.input(|i| {
            let cmd = i.modifiers.ctrl || i.modifiers.command;
            let shift = i.modifiers.shift;
            (
                cmd && !shift && i.key_pressed(egui::Key::Z),
                (cmd && i.key_pressed(egui::Key::Y))
                    || (cmd && shift && i.key_pressed(egui::Key::Z)),
                cmd && i.key_pressed(egui::Key::V),
            )
        });
        if undo {
            if let Err(e) = self.undo_move() {
                self.set_notice(NoticeKind::Error, e);
            }
        } else if redo {
            if let Err(e) = self.redo_move() {
                self.set_notice(NoticeKind::Error, e);
            }
        } else if paste {
            if let Some(gid) = self.lan.active.clone() {
                if !self.lan.trash {
                    let target = self.lan.folder.clone();
                    self.paste_group_papers(&gid, target);
                }
            }
        }
    }

    fn paste_group_papers(&mut self, group_id: &str, target: Option<String>) {
        let Some((src_group, papers, is_cut)) = self.group_clipboard.clone() else {
            return;
        };
        if src_group != group_id || papers.is_empty() {
            return;
        }
        let mut moved_count = 0usize;
        for paper in &papers {
            if paper.folder_id != target && self.paper_rights(paper).edit {
                self.move_group_paper(paper, target.clone());
                moved_count += 1;
            }
        }
        if is_cut {
            self.group_clipboard = None;
        }
        if moved_count > 0 {
            self.set_notice(
                NoticeKind::Success,
                format!(
                    "已将 {moved_count} 篇群组文献移动至「{}」",
                    folder_label(&self.lan.folders, target.as_deref())
                ),
            );
        }
    }

    fn move_group_paper(&mut self, paper: &GroupPaper, target: Option<String>) {
        if paper.folder_id == target || !self.paper_rights(paper).edit {
            return;
        }
        let mut moved = paper.clone();
        moved.folder_id = target.clone();
        if let Err(e) =
            self.submit_group(&paper.group_id, SyncPayload::PaperUpsert { paper: moved })
        {
            self.set_notice(NoticeKind::Error, e);
        } else {
            self.pending_moves
                .push(PendingMove::Group(Box::new(paper.clone()), target));
            self.redo_moves.clear();
        }
    }

    pub(super) fn group_toolbar(&mut self, ctx: &egui::Context, p: &ThemePalette, zh: bool) {
        egui::TopBottomPanel::top("group_toolbar")
            .exact_height(42.)
            .frame(
                egui::Frame::NONE
                    .fill(p.sidebar)
                    .inner_margin(egui::Margin::symmetric(12, 7)),
            )
            .show(ctx, |ui| {
                let bar_rect = ui.max_rect().expand2(egui::vec2(12.0, 7.0));
                crate::theme::titlebar_drag_behavior(ctx, bar_rect, ui);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_height(28.);
                    self.workspace_buttons(ui, p, zh);
                    Self::search_field(
                        ui,
                        p,
                        &mut self.lan.search,
                        &mut self.lan.search_open,
                        if zh {
                            "搜索群组论文…"
                        } else {
                            "Search group…"
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        crate::theme::window_controls(ui, ctx, p);
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(2.0);
                        if icon_button(ui, Icon::Settings, p.muted, p.surface_card, None, 28.)
                            .clicked()
                        {
                            self.show_settings_modal = true;
                        }
                        if icon_button(
                            ui,
                            if self.dark_mode {
                                Icon::Sun
                            } else {
                                Icon::Moon
                            },
                            p.muted,
                            p.surface_card,
                            None,
                            28.,
                        )
                        .clicked()
                        {
                            self.dark_mode = !self.dark_mode;
                            self.save_prefs();
                        }
                        if let Some(id) = &self.lan.active {
                            if secondary_button(ui, p, if zh { "连接信息" } else { "Connection" })
                                .clicked()
                            {
                                self.lan.dialog = Some(Dialog::Info(id.clone()));
                            }
                        }
                    });
                });
            });
    }

    pub(super) fn pick_group_files(&mut self) {
        let Some(g) = self.lan.active.clone() else {
            return;
        };
        if self.lan.trash || self.lan.group_pick_rx.is_some() {
            return;
        }
        let folder = self.lan.folder.clone();
        let epoch = self.lan.auth_epoch;
        let (tx, rx) = std::sync::mpsc::channel();
        self.lan.group_pick_rx = Some(rx);
        std::thread::spawn(move || {
            let files = rfd::FileDialog::new()
                .set_title("上传到群组公共论文库")
                .add_filter("PDF", &["pdf"])
                .pick_files()
                .unwrap_or_default();
            let _ = tx.send((g, folder, epoch, files));
        });
    }

    fn group_background_menu(&mut self, ui: &mut egui::Ui, p: &ThemePalette, group: &str, zh: bool) {
        use crate::theme::ctx_menu_item;
        crate::theme::apply_context_menu_style(ui, p);
        let online = self.lan.online.contains(group);
        if ctx_menu_item(ui, p, if zh { "上传 PDF" } else { "Upload PDF" }, None, online).clicked() {
            self.pick_group_files();
            ui.close_menu();
        }
        if ctx_menu_item(ui, p, if zh { "新建文件夹" } else { "New folder" }, None, online).clicked() {
            self.lan.dialog = Some(Dialog::Folder {
                group: group.into(),
                id: None,
                parent: self.lan.folder.clone(),
                name: String::new(),
            });
            ui.close_menu();
        }
        ui.separator();
        let can_paste = online && self.group_clipboard.as_ref()
            .is_some_and(|(id, papers, _)| id == group && !papers.is_empty());
        if ctx_menu_item(ui, p, if zh { "粘贴" } else { "Paste" }, Some("Ctrl+V"), can_paste).clicked() {
            self.paste_group_papers(group, self.lan.folder.clone());
            ui.close_menu();
        }
        if ctx_menu_item(ui, p, if zh { "撤销" } else { "Undo" }, Some("Ctrl+Z"), !self.pending_moves.is_empty()).clicked() {
            if let Err(e) = self.undo_move() {
                self.set_notice(NoticeKind::Error, e);
            }
            ui.close_menu();
        }
    }

    pub(super) fn group_library(&mut self, ctx: &egui::Context, p: &ThemePalette, zh: bool) {
        let Some(g) = self
            .groups
            .iter()
            .find(|g| Some(&g.id) == self.lan.active.as_ref())
            .cloned()
        else {
            return;
        };
        let online = self.lan.online.contains(&g.id);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(p.canvas)
                    .inner_margin(egui::Margin::symmetric(24, 18)),
            )
            .show(ctx, |ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 36.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.label(
                            egui::RichText::new(shortened(
                                &g.name,
                                ((ui.available_width() - 405.) / 24.).clamp(3., 18.) as usize,
                            ))
                            .size(24.)
                            .color(p.ink)
                            .strong(),
                        )
                        .on_hover_text(&g.name);
                        if online {
                            ui.colored_label(p.success, if zh { "已连接" } else { "Online" });
                        } else {
                            ui.add(egui::Label::new(
                                egui::RichText::new("离线").color(p.warning),
                            ))
                            .on_hover_text(
                                self.lan.status.get(&g.id).map_or("离线", String::as_str),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !self.lan.trash {
                                if primary_button_state(
                                    ui,
                                    p,
                                    if zh { "上传 PDF" } else { "Upload PDF" },
                                    online,
                                    Some("连接成功后可上传"),
                                    None,
                                )
                                .clicked()
                                {
                                    self.pick_group_files();
                                }
                            }
                            self.admin_button(ui, &g, zh);
                        });
                    },
                );
                ui.add_space(4.);
                let members = self.lan.members.get(&g.id).cloned().unwrap_or_default();
                let total = self.community.discussion_metas.get(&g.id)
                    .map_or(0,|m|m.member_count).max(members.len());
                ui.push_id(("online",&g.id),|ui|{
                    ui.collapsing(format!("在线 {}/{}",members.len(),total), |ui|{
                        for member in members {
                            if ui.link(&member.user_name).clicked(){
                                self.community.open_user_profile_window(Some(member.user_id),&member.user_name,
                                    &self.identity.user_id,&self.identity.user_name);
                            }
                        }
                    });
                });
                ui.add_space(8.);
                ui.separator();
                let q = self.lan.search.trim().to_lowercase();
                let display: Vec<_> = self
                    .lan
                    .papers
                    .iter()
                    .enumerate()
                    .filter(|(_, paper)| {
                        paper.deleted_at.is_some() == self.lan.trash
                            && (self.lan.folder.is_none() || paper.folder_id == self.lan.folder)
                            && (q.is_empty()
                                || [
                                    &paper.title,
                                    &paper.authors,
                                    &paper.year,
                                    &paper.journal,
                                    &paper.doi,
                                ]
                                .iter()
                                .any(|s| s.to_lowercase().contains(&q)))
                    })
                    .map(|(index, _)| index)
                    .collect();
                ui.colored_label(p.muted, format!("{} 篇文献", display.len()));
                if !self.lan.trash {
                    ui.interact(ui.available_rect_before_wrap(), ui.id().with(("group_background", &g.id)), egui::Sense::click())
                        .context_menu(|ui| self.group_background_menu(ui, p, &g.id, zh));
                }
                if display.is_empty() {
                    ui.add_space(56.);
                    ui.vertical_centered(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(36., 36.), egui::Sense::hover());
                        paint_icon(
                            ui.painter(),
                            rect,
                            if self.lan.trash {
                                Icon::Trash
                            } else {
                                Icon::Upload
                            },
                            p.primary,
                        );
                        ui.add_space(12.);
                        ui.label(
                            egui::RichText::new(if !q.is_empty() {
                                "没有符合搜索条件的论文"
                            } else if self.lan.trash {
                                "回收站为空"
                            } else {
                                "此处还没有共享论文"
                            })
                            .size(18.)
                            .color(p.ink),
                        );
                        if !self.lan.trash {
                            ui.weak("所有成员都可以上传 PDF，或从个人文库右键分享到群组。");
                        }
                    });
                }
                egui::ScrollArea::vertical()
                    .id_salt(("shelf", &g.id, &self.lan.folder, self.lan.trash))
                    .auto_shrink([false, false])
                    .show_rows(ui, 76., display.len(), |ui, range| {
                        for index in range {
                            let paper = &self.lan.papers[display[index]].clone();
                            ui.push_id(&paper.id, |ui| {
                                self.group_row(ui, p, paper, self.paper_rights(paper));
                            });
                        }
                    });
            });
    }

    fn group_row(
        &mut self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        paper: &GroupPaper,
        rights: crate::collab::protocol::Permissions,
    ) {
        let cached = Path::new(&paper.local_cached_path).is_file();
        let busy = self.lan.jobs.contains_key(&format!("pdf:{}", paper.id));
        let trash = self.lan.trash;
        let mine = paper.uploaded_by_id == self.identity.user_id;
        let role = self.lan.member_roles.get(&(paper.group_id.clone(), paper.uploaded_by_id.clone())).cloned();
        let accent = role.as_ref().map(|(_, hex)| parse_hex_color(hex)).or_else(|| mine.then_some(p.primary));
        let zh = self.language == Language::Chinese;
        let card = egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1_f32, p.hairline_soft))
            .corner_radius(8)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 48.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let (icon, hover) =
                            ui.allocate_exact_size(egui::vec2(20., 20.), egui::Sense::hover());
                        paint_icon(
                            ui.painter(),
                            icon,
                            Icon::BookOpen,
                            if cached { p.accent_teal } else { p.muted_soft },
                        );
                        hover.on_hover_text(if cached {
                            "已下载，单击标题阅读"
                        } else {
                            "尚未下载"
                        });
                        let width = (ui.available_width() - if cached || trash { 4. } else { 85. })
                            .max(60.);
                        let info = ui.allocate_ui(egui::vec2(width, 48.), |ui| {
                            ui.vertical(|ui| {
                                ui.set_max_width(width);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&paper.title)
                                            .strong()
                                            .size(TEXT_MD)
                                            .color(p.ink),
                                    )
                                    .truncate()
                                    .selectable(false),
                                );
                                let folder =
                                    folder_label(&self.lan.folders, paper.folder_id.as_deref());
                                let caption = [
                                    paper.authors.as_str(),
                                    &paper.year,
                                    &paper.journal,
                                    &folder,
                                ]
                                .into_iter()
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join("  ·  ");
                                ui.allocate_ui_with_layout(egui::vec2(width, 20.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 5.;
                                    let pill = |ui: &mut egui::Ui, text: &str, color: egui::Color32| {
                                        crate::theme::status_pill(ui, text, color, color.gamma_multiply(0.10), color.gamma_multiply(0.25));
                                    };
                                    if mine {
                                        pill(ui, if zh { "我上传" } else { "My upload" }, p.primary);
                                    }
                                    let name = if paper.uploaded_by_name.trim().is_empty() { &paper.uploaded_by_id } else { &paper.uploaded_by_name };
                                    let limit = if width < 340. { 5 } else { 10 };
                                    let uploader = if zh { format!("上传者 {}", shortened(name, limit)) } else { format!("By {}", shortened(name, limit)) };
                                    ui.add(egui::Label::new(egui::RichText::new(uploader).size(TEXT_SM).color(p.ink)).selectable(false).extend());
                                    if let Some((title, hex)) = &role {
                                        pill(ui, &shortened(title, limit), parse_hex_color(hex));
                                    }
                                    ui.add(egui::Label::new(egui::RichText::new(caption).size(TEXT_SM).color(p.muted)).truncate().selectable(false));
                                });
                            });
                        });
                        let response = ui.interact(
                            info.response.rect,
                            ui.id().with("group_row"),
                            egui::Sense::click_and_drag(),
                        );
                        if !trash {
                            if rights.edit {
                                response.dnd_set_drag_payload(DragPaper(paper.clone()));
                            }
                            if cached && response.clicked() && !busy {
                                self.download_pdf(paper.clone(), Download::Read);
                            }
                        }
                        response.clone().on_hover_text(format!("{}\n{} · {}", paper.title, paper.uploaded_by_name, paper.uploaded_by_id));
                        response.context_menu(|ui| {
                            crate::theme::apply_context_menu_style(ui, p);
                            if self.paper_actions(ui, p, paper, rights) {
                                ui.close_menu();
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if busy {
                                ui.spinner();
                            } else if !trash && !cached && secondary_button(ui, p, "下载").clicked()
                            {
                                self.download_pdf(paper.clone(), Download::Cache);
                            }
                        });
                    },
                );
            });
        if let Some(color) = accent {
            let rect = card.response.rect;
            ui.painter().vline(rect.left() + 2., rect.top() + 7. ..=rect.bottom() - 7.,
                egui::Stroke::new(3_f32, color.gamma_multiply(0.78)));
        }
    }

    fn group_trash(&mut self, paper: &GroupPaper, deleted: bool) {
        let mut moved = paper.clone();
        if !deleted
            && moved
                .folder_id
                .as_ref()
                .is_some_and(|id| !self.lan.folders.iter().any(|f| &f.id == id))
        {
            moved.folder_id = None;
        }
        moved.deleted_at = deleted.then(now);
        self.submit_notice(&paper.group_id, SyncPayload::PaperUpsert { paper: moved });
    }

    fn paper_actions(
        &mut self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        paper: &GroupPaper,
        rights: crate::collab::protocol::Permissions,
    ) -> bool {
        let mut acted = false;
        if paper.deleted_at.is_some() {
            if rights.trash {
                if crate::theme::ctx_menu_item(ui, p, "恢复到原文件夹", None, true).clicked() {
                    self.group_trash(paper, false);
                    acted = true;
                }
            }
            if rights.purge {
                if crate::theme::ctx_menu_danger(ui, p, "彻底删除…", None).clicked() {
                    self.lan.dialog = Some(Dialog::Purge(Box::new(paper.clone())));
                    acted = true;
                }
            }
            if !rights.trash && !rights.purge {
                ui.weak("没有回收站管理权限");
            }
            return acted;
        }
        if Path::new(&paper.local_cached_path).is_file()
            && crate::theme::ctx_menu_item(ui, p, "用外部程序打开", None, true).clicked()
        {
            self.download_pdf(paper.clone(), Download::External);
            acted = true;
        }
        self.pool_menu(ui, p, &Paper {
            title: paper.title.clone(),
            authors: paper.authors.clone(),
            year: paper.year.clone(),
            journal: paper.journal.clone(),
            doi: paper.doi.clone(),
            abstract_text: paper.abstract_text.clone(),
            ..Paper::default()
        });
        ui.menu_button("复制到我的文库", |ui| {
            crate::theme::apply_context_menu_style(ui, p);
            if crate::theme::ctx_menu_item(ui, p, "仅加入文库", None, true).clicked() {
                self.download_pdf(paper.clone(), Download::Collect);
                acted = true;
            }
            let targets: Vec<_> = self
                .collection_tree(None)
                .into_iter()
                .map(|(_, c)| (c.id, self.collection_full_path(c.id)))
                .collect();
            for (id, name) in targets {
                if crate::theme::ctx_menu_item(ui, p, &name, None, true).clicked() {
                    self.download_pdf(paper.clone(), Download::CollectInto(id));
                    acted = true;
                }
            }
        });
        if rights.edit {
            crate::theme::ctx_menu_sep(ui, p);
            if crate::theme::ctx_menu_item(ui, p, "剪切（移动到其他目录）", Some("Ctrl+X"), true)
                .clicked()
            {
                self.group_clipboard = Some((paper.group_id.clone(), vec![paper.clone()], true));
                self.set_notice(
                    NoticeKind::Success,
                    format!("已剪切「{}」，进入目标文件夹按 Ctrl+V 或右键粘贴", paper.title),
                );
                acted = true;
            }
            if crate::theme::ctx_menu_item(ui, p, "修改文献标题…", Some("F2"), true).clicked() {
                self.lan.dialog = Some(Dialog::RenamePaper(
                    Box::new(paper.clone()),
                    paper.title.clone(),
                ));
                acted = true;
            }
            ui.menu_button("移动到…", |ui| {
                crate::theme::apply_context_menu_style(ui, p);
                if crate::theme::ctx_menu_item(ui, p, "根目录", None, true).clicked() {
                    self.move_group_paper(paper, None);
                    acted = true;
                }
                for folder in self.lan.folders.clone() {
                    if crate::theme::ctx_menu_item(
                        ui,
                        p,
                        &folder_label(&self.lan.folders, Some(&folder.id)),
                        None,
                        true,
                    )
                    .clicked()
                    {
                        self.move_group_paper(paper, Some(folder.id));
                        acted = true;
                    }
                }
            });
        }
        if rights.trash {
            crate::theme::ctx_menu_sep(ui, p);
            if crate::theme::ctx_menu_danger(ui, p, "移到群组回收站", Some("Del")).clicked() {
                self.group_trash(paper, true);
                acted = true;
            }
        }
        acted
    }
}
