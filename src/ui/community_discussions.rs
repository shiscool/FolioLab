//! Community discussion groups share the LAN/cloud library and its dialogs.
use super::*;
use crate::app::lan::Dialog;
use crate::collab::community_proto::DiscussionGroupMeta;
use crate::theme::{aligned_dropdown, row_centered, status_pill, toggle_switch};
use crate::wallpaper::WallpaperRegion;

#[derive(Clone, Copy, PartialEq, Default)]
enum Filter {
    #[default]
    All,
    Joined,
    Public,
}
impl Filter {
    fn label(self, is_zh: bool) -> &'static str {
        match self {
            Self::All => if is_zh { "全部" } else { "All" },
            Self::Joined => if is_zh { "我的" } else { "Mine" },
            Self::Public => if is_zh { "公开" } else { "Public" },
        }
    }
}

impl PaperApp {
    pub(super) fn community_discussions_view(
        &mut self,
        ctx: &egui::Context,
        p: &ThemePalette,
        dark: bool,
        is_zh: bool,
    ) {
        // Paint the same Center wallpaper or solid canvas behind Discussions panels so it never falls through to black.
        let avail_rect = ctx.available_rect();
        let bg_painter = ctx.layer_painter(egui::LayerId::background());
        let center_wp = self.wallpaper.is_active_on(WallpaperRegion::Center);
        // Always fill the theme canvas FIRST (warm paper in light mode, charcoal in dark mode),
        // then paint the semi-transparent wallpaper on top — identical to Pools/Blog CentralPanel!
        bg_painter.rect_filled(avail_rect, 0.0, p.canvas);
        let p = if center_wp {
            self.wallpaper.paint_on_region(
                ctx,
                &bg_painter,
                avail_rect,
                WallpaperRegion::Center,
                p,
                dark,
            );
            p.for_wallpaper(dark)
        } else {
            *p
        };
        let p = &p;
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
                    .fill(egui::Color32::TRANSPARENT)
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
                        egui::RichText::new(if is_zh { "讨论组" } else { "Discussions" })
                            .strong()
                            .size(TEXT_LG)
                            .color(p.ink),
                    );
                    ui.add_space(10.0);
                    for f in [Filter::All, Filter::Joined, Filter::Public] {
                        ui.selectable_value(&mut filter, f, f.label(is_zh));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if icon_button(
                            ui,
                            Icon::Link,
                            p.ink,
                            p.surface_card,
                            None,
                            28.0,
                        )
                        .on_hover_text(if is_zh { "加入讨论组" } else { "Join discussion group" })
                        .clicked()
                        {
                            self.lan.join_dialog(None, &self.cloud_server_addr);
                        }
                        if icon_button(
                            ui,
                            Icon::Plus,
                            p.on_primary,
                            p.primary_hover,
                            Some(p.primary),
                            28.0,
                        )
                        .on_hover_text(if is_zh { "创建讨论组" } else { "Create discussion group" })
                        .clicked()
                        {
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
            .frame(egui::Frame::NONE.fill(egui::Color32::TRANSPARENT))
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
                            .fill(egui::Color32::TRANSPARENT)
                            .inner_margin(egui::Margin::symmetric(14, 8)),
                    )
                    .show(ctx, |ui| {
                        self.discussion_workspace_header(ui, p, &meta, joined, is_zh);
                    });
                if joined {
                    self.group_shortcuts(ctx);
                    self.group_library(ctx, p, is_zh);
                } else {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE.fill(egui::Color32::TRANSPARENT).inner_margin(24))
                        .show(ctx, |ui| {
                            ui.weak(if is_zh {
                                "这是公开讨论组，点击上方「加入讨论组」后即可查看组内文献与讨论"
                            } else {
                                "Public discussion group. Click Join above to view papers and join."
                            });
                        });
                }
            } else {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(egui::Color32::TRANSPARENT).inner_margin(24))
                    .show(ctx, |ui| {
                        ui.weak(if is_zh { "该讨论组为私密状态" } else { "This discussion group is private." });
                    });
            }
        } else {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(egui::Color32::TRANSPARENT).inner_margin(24))
                .show(ctx, |ui| {
                    ui.add_space(40.);
                    ui.weak(if is_zh {
                        "从左侧选择一个讨论组，或点击右上角「+ 创建讨论组」开始讨论论文"
                    } else {
                        "Select a discussion group on the left or click + New group to get started."
                    });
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
        if filter != Filter::Public {
            if self.groups.is_empty() {
                ui.weak(if is_zh {
                    "暂无讨论组，点击右上角「+ 创建讨论组」或「加入讨论组」"
                } else {
                    "No groups yet. Click + New group or Join."
                });
            } else {
                ui.scope(|ui| {
                    ui.visuals_mut().indent_has_left_vline = false;
                    self.group_sidebar(ui, p, is_zh);
                });
            }
        } else {
            let mut others: Vec<_> = self
                .community
                .discussion_metas
                .values()
                .filter(|m| m.is_public)
                .cloned()
                .collect();
            others.sort_by(|a, b| a.group_name.cmp(&b.group_name));
            if others.is_empty() {
                ui.weak(if is_zh { "暂无公开讨论组" } else { "No public groups" });
            }
            for meta in others {
                ui.push_id(&meta.group_id, |ui| {
                    if self.discussion_card(ui, p, &meta, is_zh).clicked() {
                        self.select_group(&meta.group_id, None, false);
                    }
                });
            }
        }
    }

    fn discussion_card(
        &self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        meta: &DiscussionGroupMeta,
        is_zh: bool,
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
                        resp.on_hover_text(if online {
                            if is_zh { "在线" } else { "Online" }
                        } else {
                            if is_zh { "离线" } else { "Offline" }
                        });
                        ui.add(
                            egui::Label::new(egui::RichText::new(&meta.group_name).strong())
                                .truncate(),
                        )
                        .on_hover_text(&meta.group_name);
                    });
                    row_centered(ui, 24., |ui| {
                        if meta.is_public {
                            status_pill(ui, if is_zh { "公开" } else { "Public" }, p.primary, p.primary_tint, p.primary_tint);
                        } else {
                            status_pill(ui, if is_zh { "私密" } else { "Private" }, p.muted, p.surface_input, p.hairline_soft);
                        }
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(if is_zh {
                                    format!(
                                        "{} 篇 · {} 人",
                                        self.community.links_for_discussion(id).len(),
                                        meta.member_count
                                    )
                                } else {
                                    format!(
                                        "{} papers · {} members",
                                        self.community.links_for_discussion(id).len(),
                                        meta.member_count
                                    )
                                })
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
        is_zh: bool,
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
                    if compact_button(ui, p, if is_zh { "连接信息" } else { "Connection" }).clicked() {
                        self.lan.dialog = Some(Dialog::Info(gid.clone()));
                    }
                    if compact_button(ui, p, if is_zh { "管理成员" } else { "Members" }).clicked() {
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
                    ui.label(if is_zh { "公开讨论" } else { "Public" });
                } else if primary_button(ui, p, if is_zh { "加入讨论组" } else { "Join" }).clicked() {
                    self.lan.join_dialog(None, &self.cloud_server_addr);
                }
            });
        });
        row_centered(ui, 28., |ui| {
            ui.strong(if is_zh { "正在讨论的论文" } else { "Linked Papers" });
            if joined {
                aligned_dropdown(
                    ui,
                    p,
                    ("bind_paper", gid),
                    148.,
                    if is_zh { "+ 关联讨论论文" } else { "+ Link Paper" },
                    |ui| self.discussion_picker(ui, gid, is_zh),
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

    fn discussion_picker(&mut self, ui: &mut egui::Ui, gid: &str, is_zh: bool) {
        ui.set_width(380.);
        let key = ui.id().with("paper_source");
        let search_key = ui.id().with("paper_search");
        let coll_key = ui.id().with("paper_coll");
        let mut source = ui.data(|d| d.get_temp::<usize>(key).unwrap_or_default());
        let mut query = ui.data(|d| d.get_temp::<String>(search_key).unwrap_or_default());
        let mut coll_filter = ui.data(|d| d.get_temp::<Option<i64>>(coll_key).unwrap_or(None));
        row_centered(ui, 28., |ui| {
            let labels = if is_zh {
                ["本组论文", "我的文库", "当前文库"]
            } else {
                ["Group Papers", "My Library", "Current Pool"]
            };
            for (idx, label) in labels.iter().enumerate() {
                ui.selectable_value(&mut source, idx, *label);
            }
        });
        ui.add(
            egui::TextEdit::singleline(&mut query)
                .desired_width(f32::INFINITY)
                .hint_text(if is_zh { "搜索论文标题 / 作者…" } else { "Search title or author…" }),
        );
        if source == 1 && !self.collections.is_empty() {
            ui.add_space(4.);
            egui::ScrollArea::horizontal()
                .id_salt((gid, "picker_colls"))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut coll_filter, None, if is_zh { "全部合集" } else { "All" });
                        for col in &self.collections {
                            ui.selectable_value(&mut coll_filter, Some(col.id), &col.name);
                        }
                    });
                });
        }
        ui.data_mut(|d| {
            d.insert_temp(key, source);
            d.insert_temp(search_key, query.clone());
            d.insert_temp(coll_key, coll_filter);
        });
        let q = query.trim().to_lowercase();
        let mut picked = None;
        ui.add_space(4.);
        egui::ScrollArea::vertical()
            .id_salt((gid, source, coll_filter))
            .max_height(300.)
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    let mut any = false;
                    let mut offer = |title: &str,
                                     authors: &str,
                                     doi: &str,
                                     hash: &str,
                                     pool: Option<&str>,
                                     paper: Option<&str>| {
                        if title.trim().is_empty() {
                            return;
                        }
                        if !q.is_empty()
                            && !title.to_lowercase().contains(&q)
                            && !authors.to_lowercase().contains(&q)
                        {
                            return;
                        }
                        any = true;
                        let resp = ui
                            .scope_builder(
                                egui::UiBuilder::new().sense(egui::Sense::click()),
                                |ui| {
                                    row_centered(ui, 26., |ui| {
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
                                    offer(&x.title, &x.authors, &x.doi, &x.sha256, None, None);
                                }
                            }
                        }
                        1 => {
                            let allowed_ids: Option<std::collections::HashSet<i64>> = coll_filter.map(|cid| {
                                self.db
                                    .prepare("SELECT paper_id FROM paper_collections WHERE collection_id = ?1")
                                    .ok()
                                    .and_then(|mut s| {
                                        s.query_map([cid], |r| r.get::<_, i64>(0))
                                            .ok()
                                            .map(|rows| rows.flatten().collect())
                                    })
                                    .unwrap_or_default()
                            });
                            for x in &self.papers {
                                if allowed_ids.as_ref().is_none_or(|set| set.contains(&x.id)) {
                                    offer(&x.title, &x.authors, &x.doi, &x.file_hash, None, None);
                                }
                            }
                        }
                        _ => {
                            for x in &self.community.pool_papers {
                                if Some(&x.pool_id) == self.community.selected_pool_id.as_ref() {
                                    offer(
                                        &x.title,
                                        &x.authors,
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
                        ui.weak(if is_zh { "暂无可关联的论文" } else { "No matching papers" });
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
