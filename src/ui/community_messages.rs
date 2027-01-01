//! Bilibili (Image #8/#9) + WeChat (Image #4) style 3-pane Message Center & Direct Messaging.
//! Supports: 我的消息 (1-on-1 DM chat with emoji/image/GIF), 回复我的, @我的, 收到的赞, 系统通知, 消息设置.

use super::*;
use super::community_overlays::PreviewTarget;
use crate::community::{attachment_input_with_ctrl_enter, attachment_previews};
use crate::community::{format_short_time, MessageCategory};
use std::collections::BTreeMap;

impl PaperApp {
    pub(super) fn community_messages_view(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        is_zh: bool,
    ) {
        crate::theme::row_centered(ui, 34.0, |ui| {
            ui.label(
                egui::RichText::new(if is_zh { "消息中心" } else { "Message Center" })
                    .size(TEXT_LG)
                    .strong()
                    .color(p.ink),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(ui, p, "全部已读").clicked() {
                    let uid = self.identity.user_id.clone();
                    self.community.mark_all_notifications_read(&uid);
                }
            });
        });
        ui.add_space(10.0);

        let avail_w = ui.available_width();
        let avail_h = ui.available_height();
        let cat_w = self
            .community
            .msg_nav_width
            .clamp(120.0, (avail_w * 0.32).max(160.0));
        let body_w = (avail_w - cat_w - 20.0).max(260.0);

        ui.horizontal_top(|ui| {
            // Pane 1: Bilibili Image #9 left category rail
            ui.allocate_ui(egui::vec2(cat_w, avail_h), |ui| {
                ui.vertical(|ui| {
                    let dm_unread = self.community.unread_dm_count();
                    let reply_unread = self.community.unread_count_by_kind("reply");
                    let mention_unread = self.community.unread_count_by_kind("mention");
                    let like_unread = self.community.unread_count_by_kind("like");
                    let sys_unread = self.community.unread_count_by_kind("system")
                        + self.community.unread_count_by_kind("urgent");
                    let cats = [
                        (MessageCategory::DirectMessages, Icon::Send, "我的消息", dm_unread),
                        (MessageCategory::Replies, Icon::MessageSquare, "回复我的", reply_unread),
                        (MessageCategory::Mentions, Icon::User, "@ 我的", mention_unread),
                        (MessageCategory::Likes, Icon::Heart, "收到的赞", like_unread),
                        (MessageCategory::System, Icon::Bell, "系统通知", sys_unread),
                        (MessageCategory::Settings, Icon::Settings, "消息设置", 0),
                    ];
                    for (cat, icon, label, cnt) in cats {
                        if sidebar_nav_item(
                            ui,
                            p,
                            icon,
                            self.community.msg_category == cat,
                            label,
                            (cnt > 0).then_some(cnt),
                        )
                        .clicked()
                        {
                            self.community.msg_category = cat;
                            let uid = self.identity.user_id.clone();
                            match cat {
                                MessageCategory::Replies => {
                                    self.community.mark_kind_notifications_read("reply", &uid)
                                }
                                MessageCategory::Mentions => {
                                    self.community.mark_kind_notifications_read("mention", &uid)
                                }
                                MessageCategory::Likes => {
                                    self.community.mark_kind_notifications_read("like", &uid)
                                }
                                MessageCategory::System => {
                                    self.community.mark_kind_notifications_read("system", &uid);
                                    self.community.mark_kind_notifications_read("urgent", &uid);
                                }
                                _ => {}
                            }
                        }
                        ui.add_space(3.0);
                    }
                });
            });

            // Draggable vertical splitter (Image #14)
            let sp1 = crate::theme::vertical_splitter(
                ui,
                "msg_nav_vsplit",
                p,
                &mut self.community.msg_nav_width,
                120.0,
                (avail_w * 0.34).max(180.0),
                avail_h,
            );
            if sp1.drag_stopped() {
                self.community.save_layout_prefs();
            }
            ui.add_space(6.0);

            // Pane 2 + 3: Category content
            ui.allocate_ui(egui::vec2(body_w, avail_h), |ui| {
                ui.vertical(|ui| match self.community.msg_category {
                    MessageCategory::DirectMessages => {
                        self.community_dm_panes(ctx, ui, p, body_w, avail_h)
                    }
                    MessageCategory::Replies => {
                        self.community_notification_list(ctx, ui, p, "reply", "暂无回复消息")
                    }
                    MessageCategory::Mentions => {
                        self.community_notification_list(ctx, ui, p, "mention", "暂无 @ 我的消息")
                    }
                    MessageCategory::Likes => {
                        self.community_notification_list(ctx, ui, p, "like", "暂无收到的赞")
                    }
                    MessageCategory::System => {
                        self.community_notification_list(ctx, ui, p, "system", "暂无系统通知")
                    }
                    MessageCategory::Settings => self.community_message_settings_panel(ui, p),
                });
            });
        });
    }

    /// Bilibili Image #9 / WeChat Image #4 two-pane Direct Message chat.
    fn community_dm_panes(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        total_w: f32,
        avail_h: f32,
    ) {
        // Group messages by peer_name, keeping pinned/drafted chats intact!
        let mut peers: BTreeMap<String, (String, String, usize)> = BTreeMap::new();
        for m in &self.community.direct_messages {
            let entry = peers
                .entry(m.peer_name.clone())
                .or_insert_with(|| (String::new(), String::new(), 0));
            let preview = if !m.content.is_empty() {
                m.content.clone()
            } else if !m.media_paths.is_empty() {
                "[图片]".into()
            } else {
                String::new()
            };
            entry.0 = preview;
            entry.1 = m.created_at.clone();
            if !m.read {
                entry.2 += 1;
            }
        }
        for pinned in &self.community.dm_pinned_peers {
            peers
                .entry(pinned.clone())
                .or_insert_with(|| (String::new(), String::new(), 0));
        }
        for (peer_name, draft) in &self.community.dm_drafts_by_peer {
            if !draft.trim().is_empty() {
                let entry = peers
                    .entry(peer_name.clone())
                    .or_insert_with(|| (String::new(), String::new(), 0));
                entry.0 = format!("[草稿] {}", draft.trim());
            }
        }
        if let Some(active) = &self.community.active_dm_peer {
            peers
                .entry(active.clone())
                .or_insert_with(|| (String::new(), String::new(), 0));
        }

        let known_users = self.community.known_community_users();

        let list_w = self
            .community
            .msg_peer_width
            .clamp(135.0, (total_w * 0.45).max(170.0));
        let chat_w = (total_w - list_w - 20.0).max(180.0);

        ui.horizontal_top(|ui| {
            // Left: Recent DM conversations + Search registered users (by username or school)
            ui.allocate_ui(egui::vec2(list_w, avail_h), |ui| {
                ui.vertical(|ui| {
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.community.new_dm_peer_draft)
                                .desired_width((list_w - 64.0).max(80.0)),
                        );
                        if compact_button(ui, p, "发私信").clicked() {
                            let q = self.community.new_dm_peer_draft.trim().to_owned();
                            if !q.is_empty() {
                                if let Some((matched, _, _)) = known_users
                                    .iter()
                                    .find(|(u, _, _)| u.eq_ignore_ascii_case(&q))
                                {
                                    self.community.pin_dm_peer(matched);
                                    self.community.new_dm_peer_draft.clear();
                                } else {
                                    self.community.set_feedback(
                                        false,
                                        format!("未找到已注册用户「{q}」，请从下方候选列表选择"),
                                    );
                                }
                            }
                        }
                    });
                    // Candidate search dropdown (matches registered username OR university!)
                    let search_q = self.community.new_dm_peer_draft.trim().to_lowercase();
                    if !search_q.is_empty() {
                        let candidates: Vec<_> = known_users
                            .iter()
                            .filter(|(u, uni, _)| {
                                u.to_lowercase().contains(&search_q)
                                    || uni.to_lowercase().contains(&search_q)
                            })
                            .take(6)
                            .cloned()
                            .collect();
                        ui.add_space(4.0);
                        let solid_p = ThemePalette::for_mode_with_accent(self.dark_mode, self.accent_preset);
                        egui::Frame::NONE
                            .fill(solid_p.canvas)
                            .stroke(egui::Stroke::new(1.0_f32, solid_p.hairline))
                            .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                            .inner_margin(egui::Margin::same(6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.vertical(|ui| {
                                    if candidates.is_empty() {
                                        ui.weak("未找到匹配的已注册用户或学校成员");
                                    } else {
                                        for (u, uni, _) in candidates {
                                            let row_w = ui.available_width().max(80.0);
                                            let (rect, resp) = ui.allocate_exact_size(
                                                egui::vec2(row_w, 26.0),
                                                egui::Sense::click(),
                                            );
                                            if ui.is_rect_visible(rect) {
                                                if resp.hovered() {
                                                    ui.painter().rect_filled(
                                                        rect,
                                                        egui::CornerRadius::same(RADIUS_SM),
                                                        solid_p.primary_tint,
                                                    );
                                                }
                                                let galley = ui.painter().layout_no_wrap(
                                                    u.clone(),
                                                    egui::FontId::proportional(TEXT_SM),
                                                    solid_p.ink,
                                                );
                                                let name_w = galley.size().x;
                                                ui.painter().galley(
                                                    egui::pos2(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5),
                                                    galley,
                                                    solid_p.ink,
                                                );
                                                if !uni.is_empty() {
                                                    ui.painter().text(
                                                        egui::pos2(rect.left() + 14.0 + name_w, rect.center().y),
                                                        egui::Align2::LEFT_CENTER,
                                                        &uni,
                                                        egui::FontId::proportional(TEXT_XS),
                                                        solid_p.accent_teal,
                                                    );
                                                }
                                            }
                                            if resp.clicked() {
                                                self.community.pin_dm_peer(&u);
                                                self.community.new_dm_peer_draft.clear();
                                            }
                                        }
                                    }
                                });
                            });
                    }
                    ui.add_space(6.0);
                    let mut delete_peer: Option<String> = None;
                    egui::ScrollArea::vertical()
                        .id_salt("dm_peer_list")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_min_width(ui.available_width());
                                if peers.is_empty() {
                                    ui.add_space(20.0);
                                    ui.weak("暂无私信会话");
                                }
                                for (peer, (preview, ts, unread)) in &peers {
                                    let active =
                                        self.community.active_dm_peer.as_deref() == Some(peer.as_str());
                                    let resp = ui
                                        .scope_builder(
                                            egui::UiBuilder::new().sense(egui::Sense::click()),
                                            |ui| {
                                                egui::Frame::NONE
                                                    .fill(if active { p.primary_tint } else { p.surface_input })
                                                    .stroke(egui::Stroke::new(
                                                        1.0_f32,
                                                        if active { p.primary } else { p.hairline_soft },
                                                    ))
                                                    .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                                    .show(ui, |ui| {
                                                        ui.set_width(ui.available_width());
                                                        ui.vertical(|ui| {
                                                            crate::theme::row_centered(ui, 20.0, |ui| {
                                                                ui.label(
                                                                    egui::RichText::new(peer)
                                                                        .size(TEXT_SM)
                                                                        .strong()
                                                                        .color(p.ink),
                                                                );
                                                                ui.with_layout(
                                                                    egui::Layout::right_to_left(
                                                                        egui::Align::Center,
                                                                    ),
                                                                    |ui| {
                                                                        if *unread > 0 {
                                                                            crate::theme::status_pill(
                                                                                ui,
                                                                                &unread.to_string(),
                                                                                p.on_primary,
                                                                                p.error,
                                                                                p.error,
                                                                            );
                                                                        }
                                                                    },
                                                                );
                                                            });
                                                            if !preview.is_empty() {
                                                                ui.add(
                                                                    egui::Label::new(
                                                                        egui::RichText::new(preview)
                                                                            .size(TEXT_XS)
                                                                            .color(if preview.starts_with("[草稿]") {
                                                                                p.primary
                                                                            } else {
                                                                                p.muted
                                                                            }),
                                                                    )
                                                                    .truncate(),
                                                                );
                                                            }
                                                            if !ts.is_empty() {
                                                                ui.label(
                                                                    egui::RichText::new(format_short_time(ts))
                                                                        .size(10.0)
                                                                        .color(p.muted_soft),
                                                                );
                                                            }
                                                        });
                                                    });
                                            },
                                        )
                                        .response;
                                    if resp.clicked() {
                                        self.community.pin_dm_peer(peer);
                                        let uid = self.identity.user_id.clone();
                                        self.community.mark_dm_peer_read(peer, &uid);
                                    }
                                    resp.context_menu(|ui| {
                                        crate::theme::apply_context_menu_style(ui, p);
                                        if crate::theme::ctx_menu_danger(ui, p, "删除对话", None).clicked() {
                                            delete_peer = Some(peer.clone());
                                            ui.close_menu();
                                        }
                                    });
                                    ui.add_space(5.0);
                                }
                            });
                        });
                    if let Some(target_peer) = delete_peer {
                        let uid = self.identity.user_id.clone();
                        self.community.delete_dm_conversation(&target_peer, &uid);
                    }
                });
            });

            let sp2 = crate::theme::vertical_splitter(
                ui,
                "msg_peer_vsplit",
                p,
                &mut self.community.msg_peer_width,
                135.0,
                (total_w * 0.48).max(180.0),
                avail_h,
            );
            if sp2.drag_stopped() {
                self.community.save_layout_prefs();
            }
            ui.add_space(6.0);

            // Right: Active DM conversation window
            ui.allocate_ui(egui::vec2(chat_w, avail_h), |ui| {
                ui.vertical(|ui| {
                    let Some(peer) = self.community.active_dm_peer.clone() else {
                        ui.add_space(64.0);
                        ui.vertical_centered(|ui| {
                            ui.weak("选择一个会话或输入对方用户名发起私信");
                        });
                        return;
                    };
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        let resp = ui
                            .link(
                                egui::RichText::new(&peer)
                                    .size(TEXT_MD)
                                    .strong()
                                    .color(p.ink),
                            )
                            .on_hover_text("在独立窗口查看个人主页");
                        if resp.clicked() {
                            let my_uid = self.identity.user_id.clone();
                            let my_name = self.identity.user_name.clone();
                            self.community
                                .open_user_profile_window(None, &peer, &my_uid, &my_name);
                        }
                    });
                    ui.add_space(8.0);

                    let composer_h = 74.0;
                    let msgs_h = (ui.available_height() - composer_h).max(120.0);
                    let my_name = self.identity.user_name.clone();
                    let msgs: Vec<_> = self
                        .community
                        .direct_messages
                        .iter()
                        .filter(|m| m.peer_name == peer)
                        .cloned()
                        .collect();

                    egui::ScrollArea::vertical()
                        .id_salt(("dm_chat_scroll", &peer))
                        .max_height(msgs_h)
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                for m in &msgs {
                                    let is_me = m.from_name == my_name;
                                    ui.with_layout(
                                        if is_me {
                                            egui::Layout::top_down(egui::Align::Max)
                                        } else {
                                            egui::Layout::top_down(egui::Align::Min)
                                        },
                                        |ui| {
                                            let bubble = ui
                                                .scope_builder(
                                                    egui::UiBuilder::new()
                                                        .sense(egui::Sense::click()),
                                                    |ui| {
                                                        egui::Frame::NONE
                                                            .fill(if is_me {
                                                                p.primary_tint
                                                            } else {
                                                                p.surface_input
                                                            })
                                                            .stroke(egui::Stroke::new(
                                                                1.0_f32,
                                                                if is_me {
                                                                    p.primary
                                                                } else {
                                                                    p.hairline_soft
                                                                },
                                                            ))
                                                            .corner_radius(
                                                                egui::CornerRadius::same(RADIUS_MD),
                                                            )
                                                            .inner_margin(egui::Margin::symmetric(
                                                                10, 7,
                                                            ))
                                                            .show(ui, |ui| {
                                                                ui.set_max_width(
                                                                    (chat_w * 0.72).max(160.0),
                                                                );
                                                                ui.vertical(|ui| {
                                                                    if !m.content.is_empty() {
                                                                        ui.add(
                                                                            egui::Label::new(
                                                                                egui::RichText::new(
                                                                                    &m.content,
                                                                                )
                                                                                .size(TEXT_SM)
                                                                                .color(p.ink),
                                                                            )
                                                                            .wrap(),
                                                                        );
                                                                    }
                                                                    for mp in &m.media_paths {
                                                                        ui.add_space(4.0);
                                                                        self.community
                                                                            .media_cache
                                                                            .paint_media(
                                                                                ctx, ui, mp, 180.0,
                                                                                140.0,
                                                                            );
                                                                    }
                                                                    ui.label(
                                                                        egui::RichText::new(
                                                                            format_short_time(
                                                                                &m.created_at,
                                                                            ),
                                                                        )
                                                                        .size(10.0)
                                                                        .color(p.muted_soft),
                                                                    );
                                                                });
                                                            });
                                                    },
                                                )
                                                .response;
                                            bubble.context_menu(|ui| {
                                                crate::theme::apply_context_menu_style(ui, p);
                                                if crate::theme::ctx_menu_item(
                                                    ui,
                                                    p,
                                                    "复制消息",
                                                    None,
                                                    !m.content.is_empty(),
                                                )
                                                .clicked()
                                                {
                                                    ctx.copy_text(m.content.clone());
                                                    ui.close_menu();
                                                }
                                            });
                                        },
                                    );
                                    ui.add_space(6.0);
                                }
                            });
                        });

                    ui.add_space(6.0);
                    attachment_previews(ui, &mut self.community.media_cache,
                        &mut self.community.dm_media_draft, ("dm_attachments", &peer));
                    crate::theme::row_centered(ui, 34.0, |ui| {
                        let directory = self.community.media_dir();
                        let total_w = ui.available_width();
                        let right_w = 88.0;
                        let input_w = (total_w - right_w).max(60.0);
                        let draft_ref = self
                            .community
                            .dm_drafts_by_peer
                            .entry(peer.clone())
                            .or_default();
                        let (_, ctrl_enter) = ui
                            .allocate_ui(egui::vec2(input_w, 34.0), |ui| {
                                ui.set_max_width(input_w);
                                attachment_input_with_ctrl_enter(
                                    ui,
                                    egui::TextEdit::multiline(draft_ref)
                                        .margin(egui::Margin::symmetric(10, 5))
                                        .desired_rows(1)
                                        .desired_width((input_w - 6.0).max(40.0)),
                                    ("dm_input", &peer),
                                    &directory,
                                    &mut self.community.dm_media_draft,
                                )
                            })
                            .inner;
                        let mut send_clicked = false;
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(8.0);
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if icon_button(
                                ui,
                                Icon::Send,
                                p.on_primary,
                                p.primary_hover,
                                Some(p.primary),
                                26.0,
                            )
                            .on_hover_text("发送私信 (Ctrl+Enter)")
                            .clicked()
                            {
                                send_clicked = true;
                            }
                            if icon_button(ui, Icon::Image, p.muted, p.surface_card, None, 26.0)
                                .on_hover_text("发送图片 / GIF")
                                .clicked()
                            {
                                let uid = self.identity.user_id.clone();
                                self.community
                                    .start_file_pick(&uid, crate::community::FilePickTarget::DmMedia);
                            }
                        });
                        if send_clicked || ctrl_enter {
                            let uid = self.identity.user_id.clone();
                            let from = self.identity.user_name.clone();
                            self.community.send_direct_message(&peer, &from, &uid);
                        }
                    });
                });
            });
        });
    }

    fn community_notification_list(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        kind: &str,
        empty_label: &str,
    ) {
        let allow_urgent = self.community.msg_settings.notify_urgent_broadcast;
        let items: Vec<_> = self
            .community
            .notifications
            .iter()
            .filter(|n| {
                if kind == "system" {
                    n.kind == "system" || (n.kind == "urgent" && allow_urgent)
                } else {
                    n.kind == kind
                }
            })
            .cloned()
            .collect();
        let uid = self.identity.user_id.clone();
        let mut clear_current = false;
        let mut mark_all_read = false;
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("{} 条", items.len()))
                    .size(TEXT_SM)
                    .color(p.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if !items.is_empty() {
                    if compact_button(ui, p, if self.language == Language::Chinese { "清空本页" } else { "Clear" })
                        .on_hover_text(if self.language == Language::Chinese {
                            "清空当前分类的通知记录"
                        } else {
                            "Clear notifications in this category"
                        })
                        .clicked()
                    {
                        clear_current = true;
                    }
                    if compact_button(ui, p, if self.language == Language::Chinese { "全部已读" } else { "Read all" })
                        .clicked()
                    {
                        mark_all_read = true;
                    }
                }
            });
        });
        if mark_all_read {
            match kind {
                "system" => {
                    self.community.mark_kind_notifications_read("system", &uid);
                    self.community.mark_kind_notifications_read("urgent", &uid);
                }
                other => self.community.mark_kind_notifications_read(other, &uid),
            }
        }
        if clear_current {
            self.community.clear_notifications(kind, &uid);
            return;
        }
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt(("msg_notif_list", kind))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    if items.is_empty() {
                        ui.add_space(32.0);
                        ui.weak(empty_label);
                        return;
                    }
                    for item in items {
                        egui::Frame::NONE
                            .fill(if item.read {
                                p.surface_input
                            } else {
                                p.primary_tint
                            })
                            .stroke(egui::Stroke::new(
                                1.0_f32,
                                if item.read { p.hairline_soft } else { p.primary },
                            ))
                            .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                            .inner_margin(egui::Margin::symmetric(14, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.vertical(|ui| {
                                    let is_blog = item.ref_post_id.is_some();
                                    let is_pool = item.ref_pool_id.is_some();
                                    let target_title = if let Some(pid) = &item.ref_pool_id {
                                        self.community
                                            .pools
                                            .iter()
                                            .find(|pl| &pl.id == pid)
                                            .map(|pl| pl.title.clone())
                                    } else if let Some(pid) = &item.ref_post_id {
                                        self.community
                                            .posts
                                            .iter()
                                            .find(|po| &po.id == pid)
                                            .map(|po| po.title.clone())
                                    } else {
                                        None
                                    };
                                    let sender = item.from_user_name.trim();
                                    let clean_title = item.title.trim();
                                    let remainder = clean_title
                                        .strip_prefix(sender)
                                        .map(str::trim_start)
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or(clean_title);
                                    crate::theme::row_centered(ui, 22.0, |ui| {
                                        // Color-coded target type pill
                                        if is_blog {
                                            crate::theme::status_pill(ui, "博客", p.primary, p.primary_tint, p.primary_tint);
                                        } else if is_pool {
                                            crate::theme::status_pill(ui, "文库", p.accent_teal, p.accent_teal_tint, p.accent_teal_tint);
                                        } else {
                                            crate::theme::status_pill(ui, "系统", p.warning, p.warning_tint, p.warning_tint);
                                        }
                                        // Clickable sender link with profile hover info
                                        if !sender.is_empty() && sender != "系统" {
                                            ui.label(
                                                egui::RichText::new(if self.language == Language::Chinese { "来自" } else { "From" })
                                                    .size(TEXT_XS)
                                                    .color(p.muted),
                                            );
                                            let sender_info = self
                                                .community
                                                .known_community_users()
                                                .into_iter()
                                                .find(|(u, _, _)| u == sender)
                                                .map(|(_, uni, _)| {
                                                    if uni.is_empty() {
                                                        format!("点击查看 {} 的个人主页", sender)
                                                    } else {
                                                        format!("{} · {uni}（点击查看个人主页）", sender)
                                                    }
                                                })
                                                .unwrap_or_else(|| format!("点击查看 {} 的个人主页", sender));
                                            if ui
                                                .link(
                                                    egui::RichText::new(sender)
                                                        .size(TEXT_SM)
                                                        .strong()
                                                        .color(p.ink),
                                                )
                                                .on_hover_text(sender_info)
                                                .clicked()
                                            {
                                                let my_uid = self.identity.user_id.clone();
                                                let my_name = self.identity.user_name.clone();
                                                self.community.open_user_profile_window(
                                                    None,
                                                    sender,
                                                    &my_uid,
                                                    &my_name,
                                                );
                                            }
                                        } else {
                                            ui.label(
                                                egui::RichText::new(if self.language == Language::Chinese { "系统通知" } else { "System" })
                                                    .size(TEXT_SM)
                                                    .strong()
                                                    .color(p.ink),
                                            );
                                        }
                                        if item.kind == "mention" {
                                            ui.label(egui::RichText::new(if self.language == Language::Chinese { "在" } else { "in" }).size(TEXT_SM).color(p.muted));
                                            if let Some(title) = &target_title {
                                                ui.label(
                                                    egui::RichText::new(format!("「{title}」"))
                                                        .size(TEXT_SM)
                                                        .strong()
                                                        .color(if is_blog { p.primary } else { p.accent_teal }),
                                                )
                                                .on_hover_text(title);
                                            }
                                            ui.label(
                                                egui::RichText::new(if is_pool {
                                                    if self.language == Language::Chinese { "的留言中 @了你" } else { "'s comment mentioned you" }
                                                } else if is_blog {
                                                    if self.language == Language::Chinese { "的博客中 @了你" } else { "'s blog mentioned you" }
                                                } else if self.language == Language::Chinese {
                                                    " @了你"
                                                } else {
                                                    " mentioned you"
                                                })
                                                .size(TEXT_SM)
                                                .color(p.muted),
                                            );
                                        } else {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(remainder)
                                                        .size(TEXT_SM)
                                                        .color(p.muted),
                                                )
                                                .truncate(),
                                            );
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(format_short_time(
                                                        &item.created_at,
                                                    ))
                                                    .size(TEXT_XS)
                                                    .color(p.muted_soft),
                                                );
                                            },
                                        );
                                    });
                                    let display_content = if !item.content.trim().is_empty() {
                                        item.content.clone()
                                    } else if kind == "reply" {
                                        "[图片回复]".to_owned()
                                    } else {
                                        String::new()
                                    };
                                    if !display_content.is_empty() {
                                        ui.add_space(4.0);
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&display_content)
                                                    .size(TEXT_SM)
                                                    .color(if display_content == "[图片回复]" { p.primary } else { p.body }),
                                            )
                                            .wrap(),
                                        );
                                    }
                                    ui.add_space(6.0);
                                    crate::theme::row_centered(ui, 24.0, |ui| {
                                        let ctrl = ui.input(|i| i.modifiers.ctrl);
                                        let vote_uni = if item.title.contains("背景") && item.title.contains("投票") {
                                            item.title.strip_prefix('【').and_then(|title| title.split_once('】'))
                                                .map(|(uni, _)| uni)
                                        } else { None };
                                        if let Some(uni) = vote_uni {
                                            if compact_button(ui, p, "就地投票")
                                                .on_hover_text("单击弹窗投票 · Ctrl+左键跳转文库").clicked()
                                            {
                                                let uid = self.identity.user_id.clone();
                                                self.community.mark_notification_read(&item.id, &uid);
                                                if ctrl {
                                                    if let Some(pool_id) = &item.ref_pool_id {
                                                        self.open_community_target(ctx, PreviewTarget::Pool(pool_id.clone()), true, "", None);
                                                    }
                                                }
                                                if self.community.theme_vote_uni != uni {
                                                    self.community.theme_vote_uni = uni.to_owned();
                                                    self.community.theme_vote_desc_draft.clear();
                                                    self.community.theme_vote_image_draft.clear();
                                                }
                                                self.community.show_theme_vote_modal = true;
                                            }
                                        } else if let Some(post_id) = &item.ref_post_id {
                                            if compact_button(ui, p, "查看原文")
                                                .on_hover_text("单击弹窗速览 · Ctrl+左键跳转").clicked()
                                            {
                                                let uid = self.identity.user_id.clone();
                                                self.community.mark_notification_read(&item.id, &uid);
                                                self.community.highlight_reply_match = Some((
                                                    item.from_user_name.clone(),
                                                    item.content.clone(),
                                                    Instant::now(),
                                                ));
                                                self.open_community_target(ctx, PreviewTarget::Post(post_id.clone()),
                                                    ctrl, &item.content, None);
                                            }
                                            if matches!(kind, "reply" | "mention")
                                                && compact_button(ui, p, "快捷回复").clicked()
                                            {
                                                let uid = self.identity.user_id.clone();
                                                self.community.mark_notification_read(&item.id, &uid);
                                                self.open_community_target(ctx, PreviewTarget::Post(post_id.clone()),
                                                    false, &item.content, Some(item.from_user_name.clone()));
                                            }
                                        } else if let Some(pool_id) = &item.ref_pool_id {
                                            if compact_button(ui, p, "查看")
                                                .on_hover_text("单击弹窗速览 · Ctrl+左键跳转").clicked()
                                            {
                                                let uid = self.identity.user_id.clone();
                                                self.community.mark_notification_read(&item.id, &uid);
                                                self.open_community_target(ctx, PreviewTarget::Pool(pool_id.clone()),
                                                    ctrl, &item.content, None);
                                            }
                                        }
                                        if item.from_user_name != "系统"
                                            && item.from_user_name != self.identity.user_name
                                            && compact_button(ui, p, "发私信").clicked()
                                        {
                                            self.community.msg_category =
                                                MessageCategory::DirectMessages;
                                            self.community.pin_dm_peer(&item.from_user_name);
                                        }
                                    });
                                });
                            });
                        ui.add_space(6.0);
                    }
                });
            });
    }

    pub(super) fn community_message_settings_panel(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        egui::Frame::NONE
            .fill(p.sidebar)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(RADIUS_LG))
            .inner_margin(egui::Margin::symmetric(18, 16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("消息通知设置")
                            .size(TEXT_MD)
                            .strong()
                            .color(p.ink),
                    );
                    ui.add_space(12.0);
                    let mut toggled: Vec<(&'static str, bool)> = Vec::new();
                    let mut row = |ui: &mut egui::Ui, label: &str, key: &'static str, val: &mut bool| {
                        crate::theme::row_centered(ui, 30.0, |ui| {
                            ui.label(egui::RichText::new(label).size(TEXT_SM).color(p.body));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if crate::theme::toggle_switch(ui, p, val).changed() {
                                        toggled.push((key, *val));
                                    }
                                },
                            );
                        });
                        ui.add_space(4.0);
                    };
                    row(
                        ui,
                        "在本地文库顶栏显示社区未读提示（关闭时仅在社区窗口内通知）",
                        "pref_notify_in_main_window",
                        &mut self.community.pref_notify_in_main_window,
                    );
                    row(
                        ui,
                        "接收「回复我的」通知",
                        "msg_notify_reply",
                        &mut self.community.msg_settings.notify_reply,
                    );
                    row(
                        ui,
                        "接收「@ 我的」提醒",
                        "msg_notify_mention",
                        &mut self.community.msg_settings.notify_mention,
                    );
                    row(
                        ui,
                        "接收「收到的赞」提醒",
                        "msg_notify_like",
                        &mut self.community.msg_settings.notify_like,
                    );
                    row(
                        ui,
                        "接收「加急博客」全员广播提醒",
                        "msg_notify_urgent_broadcast",
                        &mut self.community.msg_settings.notify_urgent_broadcast,
                    );
                    row(
                        ui,
                        "允许所有用户向我发送私信",
                        "msg_allow_stranger_dm",
                        &mut self.community.msg_settings.allow_stranger_dm,
                    );
                    for (k, v) in toggled {
                        let _ = self.community.save_message_setting_key(k, v);
                    }
                    if let Some((false, err_msg)) = &self.community.feedback {
                        ui.add_space(6.0);
                        egui::Frame::NONE
                            .fill(p.error_tint)
                            .stroke(egui::Stroke::new(1.0_f32, p.error))
                            .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(err_msg)
                                        .size(TEXT_SM)
                                        .color(p.error),
                                );
                            });
                    }
                });
            });
    }
}
