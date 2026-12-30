//! Community discussion groups share the LAN/cloud library and its dialogs.
use super::*;
use crate::app::lan::Dialog;
use crate::collab::community_proto::DiscussionGroupMeta;
use crate::theme::{aligned_dropdown, ctx_menu_item, row_centered, status_pill, toggle_switch};

#[derive(Clone, Copy, PartialEq, Default)]
enum Filter {
    #[default]
    All,
    Joined,
    Public,
}
impl Filter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "全部讨论组",
            Self::Joined => "我的讨论组",
            Self::Public => "公开讨论组",
        }
    }
}

impl PaperApp {
    pub(super) fn community_discussions_view(
        &mut self,
        ctx: &egui::Context,
        p: &ThemePalette,
        _dark: bool,
        is_zh: bool,
    ) {
        // Keep a dialog opened here in this viewport. The main window also renders lan.dialog.
        let dialog = ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<std::sync::Arc<std::sync::Mutex<Option<Dialog>>>>(
                egui::Id::new("community_group_dialog"),
            )
            .clone()
        });
        let main_dialog = std::mem::replace(&mut self.lan.dialog, dialog.lock().unwrap().take());
        let key = egui::Id::new("community_discussion_filter");
        let mut filter = ctx.data(|d| d.get_temp::<Filter>(key).unwrap_or_default());
        // group_toolbar and group_library are viewport panels. Reserve the header and
        // list in the same panel layout so the library only occupies the space left over.
        egui::TopBottomPanel::top("discussions_header")
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(p.canvas)
                    .inner_margin(egui::Margin::symmetric(18, 10)),
            )
            .show(ctx, |ui| {
                let r = ui.max_rect().expand2(egui::vec2(18.0, 10.0));
                ui.painter().hline(
                    r.x_range(),
                    r.bottom(),
                    egui::Stroke::new(1.0_f32, p.hairline_soft),
                );
                row_centered(ui, 34., |ui| {
                    ui.label(
                        egui::RichText::new("讨论组")
                            .strong()
                            .size(TEXT_LG)
                            .color(p.ink),
                    );
                    aligned_dropdown(
                        ui,
                        p,
                        "discussion_filter_menu",
                        124.,
                        filter.label(),
                        |ui| {
                            for f in [Filter::All, Filter::Joined, Filter::Public] {
                                if ctx_menu_item(ui, p, f.label(), None, true).clicked() {
                                    filter = f;
                                    ui.memory_mut(|m| m.close_popup());
                                }
                            }
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if secondary_button(ui, p, "加入讨论组").clicked() {
                            self.lan.join_dialog(None, &self.cloud_server_addr);
                        }
                        if primary_button(ui, p, "+ 创建讨论组").clicked() {
                            self.lan.health_feedback = None;
                            self.lan.dialog = Some(Dialog::Create {
                                name: String::new(),
                                use_cloud: true,
                                server_addr: self.cloud_server_addr.clone(),
                                server_key: String::new(),
                            });
                        }
                    });
                });
            });
        ctx.data_mut(|d| d.insert_temp(key, filter));
        let left = self.community.discussions_left_width.clamp(185., 380.);
        egui::SidePanel::left("discussion_list")
            .resizable(false)
            .show_separator_line(false)
            .exact_width(left + 7.)
            .frame(egui::Frame::NONE.fill(p.canvas))
            .show(ctx, |ui| {
                let avail_h = ui.available_height();
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    ui.allocate_ui(egui::vec2(left, avail_h), |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.;
                            egui::ScrollArea::vertical()
                                .id_salt("discussion_cards")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        egui::Frame::NONE.inner_margin(8).show(ui, |ui| {
                                            self.discussion_list(ui, p, filter, is_zh);
                                        });
                                    });
                                });
                        });
                    });
                    ui.vertical(|ui| {
                        if crate::theme::vertical_splitter(
                            ui,
                            "discussions_vsplit",
                            p,
                            &mut self.community.discussions_left_width,
                            185.,
                            380.,
                            avail_h,
                        )
                        .drag_stopped()
                        {
                            self.community.save_layout_prefs();
                        }
                    });
                });
            });
        let active = self
            .lan
            .active
            .as_ref()
            .and_then(|id| self.community.discussion_metas.get(id))
            .cloned();
        if let Some(meta) = active {
            let joined = self.groups.iter().any(|g| g.id == meta.group_id);
            if joined || meta.is_public {
                egui::TopBottomPanel::top("discussion_papers")
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::NONE
                            .fill(p.canvas)
                            .inner_margin(egui::Margin::symmetric(14, 8)),
                    )
                    .show(ctx, |ui| {
                        self.discussion_workspace_header(ui, p, &meta, joined);
                    });
                if joined {
                    self.group_shortcuts(ctx);
                    self.group_toolbar(ctx, p, is_zh);
                    self.group_library(ctx, p, is_zh);
                } else {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE.fill(p.canvas).inner_margin(24))
                        .show(ctx, |ui| {
                            ui.weak("这是公开讨论组，点击上方「加入讨论组」后即可查看组内文献与讨论");
                        });
                }
            } else {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(p.canvas).inner_margin(24))
                    .show(ctx, |ui| {
                        ui.weak("该讨论组为私密状态");
                    });
            }
        } else {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(p.canvas).inner_margin(24))
                .show(ctx, |ui| {
                    ui.add_space(40.);
                    ui.weak("从左侧选择一个讨论组，或点击右上角「+ 创建讨论组」开始讨论论文");
                });
        }
        if self.lan.dialog.is_some() {
            self.group_dialogs(ctx, p, is_zh);
        }
        *dialog.lock().unwrap() = std::mem::replace(&mut self.lan.dialog, main_dialog);
    }

    fn discussion_list(
        &mut self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        filter: Filter,
        is_zh: bool,
    ) {
        let mut groups: Vec<_> = self
            .groups
            .iter()
            .filter_map(|g| self.community.discussion_metas.get(&g.id).cloned())
            .filter(|m| filter != Filter::Public || m.is_public)
            .collect();
        if filter != Filter::Joined {
            let mut others: Vec<_> = self
                .community
                .discussion_metas
                .values()
                .filter(|m| m.is_public && !self.groups.iter().any(|g| g.id == m.group_id))
                .cloned()
                .collect();
            others.sort_by(|a, b| a.group_name.cmp(&b.group_name));
            groups.extend(others);
        }
        if groups.is_empty() {
            ui.weak("暂无讨论组");
        }
        for meta in groups {
            ui.push_id(&meta.group_id, |ui| {
                if self.discussion_card(ui, p, &meta).clicked() {
                    self.select_group(&meta.group_id, None, false);
                }
            });
        }
        // Reuse folder drop targets and trash/management menus for joined groups.
        if !self.groups.is_empty() && filter != Filter::Public {
            ui.collapsing("群组目录与回收站", |ui| {
                self.group_sidebar(ui, p, is_zh)
            });
        }
    }

    fn discussion_card(
        &self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        meta: &DiscussionGroupMeta,
    ) -> egui::Response {
        let id = &meta.group_id;
        let selected = self.lan.active.as_ref() == Some(id);
        let online = self.lan.online.contains(id);
        ui.scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
            egui::Frame::NONE
                .inner_margin(8)
                .corner_radius(RADIUS_MD)
                .fill(if selected {
                    p.primary_tint
                } else {
                    p.surface_card
                })
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    if selected { p.primary } else { p.hairline_soft },
                ))
                .show(ui, |ui| {
                    row_centered(ui, 24., |ui| {
                        let (dot, resp) =
                            ui.allocate_exact_size(egui::vec2(9., 9.), egui::Sense::hover());
                        ui.painter().circle_filled(
                            dot.center(),
                            3.5,
                            if online { p.success } else { p.muted_soft },
                        );
                        resp.on_hover_text(if online { "在线" } else { "离线" });
                        ui.add(
                            egui::Label::new(egui::RichText::new(&meta.group_name).strong())
                                .truncate(),
                        )
                        .on_hover_text(&meta.group_name);
                    });
                    row_centered(ui, 24., |ui| {
                        if meta.is_public {
                            status_pill(ui, "公开", p.primary, p.primary_tint, p.primary_tint);
                        } else {
                            status_pill(ui, "私密", p.muted, p.surface_input, p.hairline_soft);
                        }
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!(
                                    "{} 篇 · {} 人",
                                    self.community.links_for_discussion(id).len(),
                                    meta.member_count
                                ))
                                .small()
                                .color(p.muted),
                            )
                            .truncate(),
                        );
                    });
                });
        })
        .response
    }

    fn discussion_workspace_header(
        &mut self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        meta: &DiscussionGroupMeta,
        joined: bool,
    ) {
        let gid = &meta.group_id;
        let uid = &self.identity.user_id;
        row_centered(ui, 32., |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2((ui.available_width() - 265.).max(24.), 28.),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&meta.group_name).strong().color(p.ink),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&meta.group_name);
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if joined {
                    if compact_button(ui, p, "管理成员与群组").clicked() {
                        let owner = self.groups.iter().any(|g| {
                            &g.id == gid && matches!(g.role.as_str(), "host" | "cloud_host")
                        });
                        self.lan.dialog = Some(if owner {
                            Dialog::Admins {
                                group: gid.clone(),
                                selected: None,
                                known: Default::default(),
                            }
                        } else {
                            Dialog::Info(gid.clone())
                        });
                    }
                    // toggle_switch paints left-to-right regardless of the surrounding layout.
                    let mut is_pub = meta.is_public;
                    if toggle_switch(ui, p, &mut is_pub).changed() {
                        self.community.set_discussion_public(
                            gid,
                            &meta.group_name,
                            &meta.owner_id,
                            meta.member_count,
                            is_pub,
                            uid,
                        );
                    }
                    ui.label("公开讨论");
                } else if primary_button(ui, p, "加入讨论组").clicked() {
                    self.lan.join_dialog(None, &self.cloud_server_addr);
                }
            });
        });
        row_centered(ui, 28., |ui| {
            ui.strong("正在讨论的论文");
            if joined {
                aligned_dropdown(
                    ui,
                    p,
                    ("bind_paper", gid),
                    148.,
                    "+ 关联讨论论文",
                    |ui| self.discussion_picker(ui, gid),
                );
            }
        });
        let links = self.community.links_for_discussion(gid);
        let mut remove = None;
        if !links.is_empty() {
            egui::ScrollArea::horizontal()
                .id_salt(("linked", gid))
                .max_height(40.)
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        row_centered(ui, 28., |ui| {
                            for link in links {
                                egui::Frame::NONE
                                    .corner_radius(RADIUS_PILL)
                                    .fill(p.primary_tint)
                                    .inner_margin(egui::Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        let title = &link.paper_title;
                                        let text = if title.chars().count() > 23 {
                                            format!(
                                                "{}…",
                                                title.chars().take(22).collect::<String>()
                                            )
                                        } else {
                                            title.clone()
                                        };
                                        ui.label(egui::RichText::new(text).color(p.primary))
                                            .on_hover_text(title);
                                        if joined
                                            && ui
                                                .small_button("×")
                                                .on_hover_text("解除关联")
                                                .clicked()
                                        {
                                            remove = Some(link.id.clone());
                                        }
                                    });
                            }
                        });
                    });
                });
        }
        if let Some(id) = remove {
            self.community
                .unbind_paper_from_discussion(&id, &self.identity.user_id);
        }
    }

    fn discussion_picker(&mut self, ui: &mut egui::Ui, gid: &str) {
        ui.set_width(328.);
        let key = ui.id().with("paper_source");
        let mut source = ui.data(|d| d.get_temp::<usize>(key).unwrap_or_default());
        row_centered(ui, 28., |ui| {
            for (idx, label) in ["本组论文", "我的文库", "当前文库"].iter().enumerate()
            {
                ui.selectable_value(&mut source, idx, *label);
            }
        });
        ui.data_mut(|d| d.insert_temp(key, source));
        let mut picked = None;
        egui::ScrollArea::vertical()
            .id_salt((gid, source))
            .max_height(260.)
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    let mut any = false;
                    let mut offer = |title: &str,
                                     doi: &str,
                                     hash: &str,
                                     pool: Option<&str>,
                                     paper: Option<&str>| {
                        if title.trim().is_empty() {
                            return;
                        }
                        any = true;
                        let resp = ui
                            .scope_builder(
                                egui::UiBuilder::new().sense(egui::Sense::click()),
                                |ui| {
                                    row_centered(ui, 24., |ui| {
                                        ui.add(egui::Label::new(title).truncate());
                                    });
                                },
                            )
                            .response
                            .on_hover_text(title);
                        if resp.clicked() {
                            picked = Some((
                                title.to_owned(),
                                doi.to_owned(),
                                hash.to_owned(),
                                pool.map(str::to_owned),
                                paper.map(str::to_owned),
                            ));
                        }
                    };
                    match source {
                        0 => {
                            for x in &self.lan.papers {
                                if x.group_id == gid && x.deleted_at.is_none() {
                                    offer(&x.title, &x.doi, &x.sha256, None, None);
                                }
                            }
                        }
                        1 => {
                            for x in &self.papers {
                                offer(&x.title, &x.doi, &x.file_hash, None, None);
                            }
                        }
                        _ => {
                            for x in &self.community.pool_papers {
                                if Some(&x.pool_id) == self.community.selected_pool_id.as_ref() {
                                    offer(
                                        &x.title,
                                        &x.doi,
                                        &x.sha256,
                                        Some(&x.pool_id),
                                        Some(&x.id),
                                    );
                                }
                            }
                        }
                    }
                    if !any {
                        ui.weak("暂无可关联的论文");
                    }
                });
            });
        if let Some((title, doi, hash, pool, paper)) = picked {
            self.community.bind_paper_to_discussion(
                gid,
                &title,
                &doi,
                &hash,
                pool.as_deref(),
                paper.as_deref(),
                &self.identity.user_id,
            );
            ui.memory_mut(|m| m.close_popup());
        }
    }
}
