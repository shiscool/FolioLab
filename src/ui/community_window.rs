//! Standalone OS window (`egui::ViewportId`) for FolioLab's Public Library & Academic Community.
//! 100% visually unified with the Main Window:
//! - Frameless unified titlebar (drag, double-click maximize, custom `─ □ ×` window controls, edge resize)
//! - Shared `WallpaperEngine` + translucent glass `for_wallpaper` + light/dark `ThemePalette` (zero stark borders)
//! - Centered rounded two-column Settings Modal matching Main Window Image #5 (Appearance/Wallpaper, Locked Verification, Messages, SMTP)
//! - Zero jitter (`ViewportBuilder` receives static open snapshot, never live feedback loop)
//! - Left sidebar footer has Account & Settings on the SAME row; Toast floats strictly inside right content area.

use super::community_overlays::has_community_overlay;
use super::*;
use crate::collab::community_proto::BlogPost;
use crate::community::{
    attachment_input_with_ctrl_enter, attachment_previews, format_short_time, remaining_time_label,
    search_cn_schools, BlogCategoryFilter, BlogSubTab, CommunitySettingsTab, CommunityTab,
    FilePickTarget, MessageCategory, ProfileTab,
};
use crate::wallpaper::WallpaperRegion;

pub(super) fn is_image_attachment(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg"
            )
        })
}

fn paint_blog_category_pill(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    category: &str,
    expires_at: Option<&str>,
) {
    match category {
        "urgent" => {
            let (fr, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
            paint_icon(ui.painter(), fr, Icon::Flame, p.error);
            let lbl = match expires_at {
                Some(exp) => format!("加急 · {}", remaining_time_label(exp)),
                None => "加急".into(),
            };
            crate::theme::status_pill(ui, &lbl, p.error, p.error_tint, p.error);
        }
        "help" => {
            crate::theme::status_pill(ui, "求助", p.warning, p.warning_tint, p.warning);
        }
        "reading" => {
            crate::theme::status_pill(
                ui,
                "精读",
                p.accent_teal,
                p.accent_teal_tint,
                p.accent_teal,
            );
        }
        _ => {}
    }
}

fn trunc_chars(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        format!(
            "{}…",
            s.chars().take(max.saturating_sub(1)).collect::<String>()
        )
    } else {
        s.to_owned()
    }
}

fn mask_email(email: &str) -> String {
    let Some((user, domain)) = email.split_once('@') else {
        return email.to_owned();
    };
    let head: String = user.chars().take(2).collect();
    format!("{head}***@{domain}")
}

impl PaperApp {
    pub(super) fn draw_community_window(
        &mut self,
        ctx: &egui::Context,
        p: &ThemePalette,
        is_zh: bool,
    ) {
        self.community.sync_verification(ctx,&self.cloud_server_addr,&self.cloud_auth_token,&self.identity.user_id);
        self.community.poll_community_presence();
        self.draw_detached_blog_windows(ctx, is_zh);
        self.draw_detached_profile_windows(ctx, is_zh);
        self.draw_pool_comments_viewport(ctx, is_zh);
        if self.community.open || !self.community.pools_comments_collapsed {
            self.community.poll_feedback_expiry();
            let uid_poll = self.identity.user_id.clone();
            self.community.poll_file_pick(ctx, &uid_poll);
        }
        if !self.community.open {
            self.community.open_frames = 0;
            self.community.viewport_visible = false;
            return;
        }
        {
            let uid_poll = self.identity.user_id.clone();
            self.community.poll_pool_enrich(&uid_poll);
            self.community.poll_and_settle_theme_proposals_throttled(&uid_poll);
            self.community.poll_expired_urgent_posts_throttled(&uid_poll);
        }

        let vp_id = egui::ViewportId::from_hash_of("foliolab_public_community_window");
        let title = if is_zh {
            "FolioLab · 公开文库与博客"
        } else {
            "FolioLab · Public Library & Blog"
        };
        let mut builder = egui::ViewportBuilder::default()
            .with_title(title)
            .with_decorations(false)
            .with_transparent(false)
            .with_visible(false)
            .with_inner_size(
                self.community
                    .open_initial_size
                    .map(|s| [s.x.max(860.0), s.y.max(560.0)])
                    .unwrap_or([1180.0, 780.0]),
            )
            .with_min_inner_size([860.0, 560.0]);
        if let Some(pos) = self.community.open_initial_pos {
            builder = builder.with_position(pos);
        }

        let dark = self.dark_mode;
        let accent = self.accent_preset;
        let _ = p;

        ctx.show_viewport_immediate(vp_id, builder, |child, _| {
            let theme_key = egui::Id::new("community_window_applied_theme");
            let prev_theme = child
                .data(|d| d.get_temp::<(bool, crate::theme::AccentPreset)>(theme_key));
            let cp = if prev_theme != Some((dark, accent)) {
                child.data_mut(|d| d.insert_temp(theme_key, (dark, accent)));
                apply_theme_with_accent(child, dark, accent)
            } else {
                ThemePalette::for_mode_with_accent(dark, accent)
            };
            child.layer_painter(egui::LayerId::background()).rect_filled(
                child.screen_rect(),
                0.0,
                cp.canvas,
            );
            if child.input(|i| i.viewport().close_requested()) {
                if let Some(pos) = self.community.last_pos {
                    self.set_pref("community_win_pos", &format!("{},{}", pos.x, pos.y));
                }
                if let Some(sz) = self.community.last_size {
                    self.set_pref("community_win_size", &format!("{},{}", sz.x, sz.y));
                }
                self.community.open = false;
                self.community.viewport_visible = false;
                self.community.show_settings_modal = false;
                self.community.open_frames = 0;
                return;
            }
            crate::win_hooks::sync_window_and_flush_emojis(child);
            crate::theme::handle_window_resize_edges(child);
            if child.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma)) {
                self.community.show_settings_modal = !self.community.show_settings_modal;
            }
            // Global customizable shortcuts inside Community Window
            if !child.wants_keyboard_input() {
                if crate::reader::prefs::shortcut_pressed(child, &self.reader_prefs.key_toggle_comments) {
                    if self.community.tab == CommunityTab::Blog {
                        self.community.blog_comments_collapsed = !self.community.blog_comments_collapsed;
                    } else {
                        let was_collapsed = self.community.pools_comments_collapsed;
                        self.community.pools_comments_collapsed = !was_collapsed;
                        if was_collapsed {
                            self.community.pools_comments_always_on_top = self
                                .get_pref("comments_always_on_top")
                                .as_deref()
                                != Some("0");
                            if let Some(pid) = self.community.selected_pool_id.clone() {
                                if !self.community.open_comment_pool_ids.contains(&pid) {
                                    self.community.open_comment_pool_ids.push(pid.clone());
                                }
                                self.community.active_comment_pool_id = Some(pid);
                            }
                        }
                    }
                }
                if crate::reader::prefs::shortcut_pressed(child, &self.reader_prefs.key_toggle_community) {
                    if let Some(pos) = self.community.last_pos {
                        self.set_pref("community_win_pos", &format!("{},{}", pos.x, pos.y));
                    }
                    if let Some(sz) = self.community.last_size {
                        self.set_pref("community_win_size", &format!("{},{}", sz.x, sz.y));
                    }
                    self.community.open = false;
                    self.community.viewport_visible = false;
                    self.community.open_frames = 0;
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                    crate::win_hooks::focus_main_window();
                }
                if crate::reader::prefs::shortcut_pressed(child, &self.reader_prefs.key_quick_blog) {
                    self.community.tab = CommunityTab::Blog;
                    self.community.blog_sub_tab = BlogSubTab::Compose;
                }
                if crate::reader::prefs::shortcut_pressed(child, &self.reader_prefs.key_quick_search) {
                    self.community.search_expanded = true;
                }
            }

            self.community.open_frames = self.community.open_frames.saturating_add(1);
            if !self.community.viewport_visible {
                if self.community.open_frames >= 2 {
                    child.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    child.send_viewport_cmd(egui::ViewportCommand::Focus);
                    self.community.viewport_visible = true;
                } else {
                    child.request_repaint();
                }
            }
            if self.community.open_frames >= 4 {
                child.input(|i| {
                    if let Some(outer) = i.viewport().outer_rect {
                        self.community.last_pos = Some(outer.min);
                    }
                    if let Some(inner) = i.viewport().inner_rect {
                        if inner.width() >= 400.0 && inner.height() >= 300.0 {
                            self.community.last_size = Some(inner.size());
                        }
                    }
                });
            }

            if self.community.enriching_pool_papers || self.community.file_picking {
                child.request_repaint_after(Duration::from_millis(120));
            }
            let uid_child = self.identity.user_id.clone();
            self.community.poll_file_pick(child, &uid_child);

            // 1. Unified Frameless Titlebar + Top Toolbar with Topbar Wallpaper support (Image #1)
            let top_wp = self.wallpaper.is_active_on(WallpaperRegion::Top);
            let mut search_anchor_rect: Option<egui::Rect> = None;
            egui::TopBottomPanel::top("community_topbar")
                .exact_height(42.0)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(if top_wp { cp.canvas } else { cp.sidebar })
                        .inner_margin(egui::Margin::symmetric(12, 7)),
                )
                .show(child, |ui| {
                    let bar_rect = ui.max_rect().expand2(egui::vec2(12.0, 7.0));
                    let tp = if top_wp {
                        self.wallpaper.paint_on_region(
                            child,
                            ui.painter(),
                            bar_rect,
                            WallpaperRegion::Top,
                            &cp,
                            dark,
                        );
                        crate::theme::apply_wallpaper_panel_visuals(ui, &cp, dark)
                    } else {
                        cp
                    };
                    crate::theme::titlebar_drag_behavior(child, bar_rect, ui);

                    ui.painter().hline(
                        bar_rect.x_range(),
                        bar_rect.bottom(),
                        egui::Stroke::new(1.0_f32, tp.hairline_soft),
                    );

                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_height(28.0);
                        ui.spacing_mut().item_spacing.x = 6.0;

                        // App Logo + Sidebar collapse toggle
                        let (logo_r, _) =
                            ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
                        paint_icon(
                            ui.painter(),
                            egui::Rect::from_center_size(logo_r.center(), egui::vec2(18.0, 18.0)),
                            Icon::Logo,
                            tp.primary,
                        );
                        if icon_button(
                            ui,
                            Icon::PanelLeft {
                                open: !self.community.sidebar_collapsed,
                            },
                            if self.community.sidebar_collapsed {
                                tp.muted
                            } else {
                                tp.ink
                            },
                            tp.surface_card,
                            None,
                            28.0,
                        )
                        .on_hover_text("展开 / 收起左侧栏")
                        .clicked()
                        {
                            self.community.sidebar_collapsed = !self.community.sidebar_collapsed;
                        }

                        // Return to local personal library window (icon button first per UI design rule)
                        if icon_button(
                            ui,
                            Icon::Library,
                            tp.ink,
                            tp.surface_card,
                            None,
                            28.0,
                        )
                        .on_hover_text(if is_zh {
                            format!("回到本地文库 ({})", self.reader_prefs.key_toggle_community)
                        } else {
                            format!("Return to local library ({})", self.reader_prefs.key_toggle_community)
                        })
                        .clicked()
                        {
                            if let Some(pos) = self.community.last_pos {
                                self.set_pref("community_win_pos", &format!("{},{}", pos.x, pos.y));
                            }
                            if let Some(sz) = self.community.last_size {
                                self.set_pref("community_win_size", &format!("{},{}", sz.x, sz.y));
                            }
                            self.community.open = false;
                            self.community.viewport_visible = false;
                            self.community.open_frames = 0;
                            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(false));
                            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                            crate::win_hooks::focus_main_window();
                        }

                        // Collapsible Search button + 3,240-school typeahead strictly during search
                        let before_search = ui.next_widget_position();
                        Self::search_field(
                            ui,
                            &tp,
                            &mut self.community.global_search,
                            &mut self.community.search_expanded,
                            if is_zh { "搜索文库、高校、文献或博客" } else { "Search" },
                        );
                        if self.community.search_expanded
                            && !self.community.global_search.trim().is_empty()
                        {
                            search_anchor_rect = Some(egui::Rect::from_min_size(
                                egui::pos2(before_search.x + 32.0, bar_rect.bottom() + 2.0),
                                egui::vec2(260.0, 28.0),
                            ));
                        }

                        // Right-aligned Bilibili shortcuts + Theme + Frameless Window Controls (NO duplicate Settings icon!)
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.set_height(28.0);
                            ui.spacing_mut().item_spacing.x = 5.0;

                            // Unified custom frameless window controls (`─`, `□`, `×`)
                            crate::theme::window_controls(ui, child, &cp);
                            ui.separator();

                            if icon_button(
                                ui,
                                if self.dark_mode {
                                    Icon::Sun
                                } else {
                                    Icon::Moon
                                },
                                cp.muted,
                                cp.surface_card,
                                None,
                                28.0,
                            )
                            .on_hover_text("切换暖纸浅色 / 暖炭深色主题")
                            .clicked()
                            {
                                self.dark_mode = !self.dark_mode;
                                self.save_prefs();
                            }

                            if icon_button(
                                ui,
                                Icon::Clock,
                                if self.community.tab == CommunityTab::History {
                                    cp.primary
                                } else {
                                    cp.muted
                                },
                                cp.surface_card,
                                (self.community.tab == CommunityTab::History)
                                    .then_some(cp.primary_tint),
                                28.0,
                            )
                            .on_hover_text("浏览历史")
                            .clicked()
                            {
                                self.community.tab = CommunityTab::History;
                            }

                            if icon_button(
                                ui,
                                Icon::Star,
                                if self.community.tab == CommunityTab::Bookmarks {
                                    cp.primary
                                } else {
                                    cp.muted
                                },
                                cp.surface_card,
                                (self.community.tab == CommunityTab::Bookmarks)
                                    .then_some(cp.primary_tint),
                                28.0,
                            )
                            .on_hover_text("收藏")
                            .clicked()
                            {
                                self.community.tab = CommunityTab::Bookmarks;
                            }

                            // Bilibili-style Messages dropdown button with red unread badge
                            let total_unread = self.community.total_unread_count();
                            let msg_btn = icon_button(
                                ui,
                                Icon::Bell,
                                if self.community.tab == CommunityTab::Messages {
                                    cp.primary
                                } else {
                                    cp.muted
                                },
                                cp.surface_card,
                                (self.community.tab == CommunityTab::Messages)
                                    .then_some(cp.primary_tint),
                                28.0,
                            )
                            .on_hover_text("消息");
                            if total_unread > 0 {
                                let badge_c = egui::pos2(
                                    msg_btn.rect.right() - 4.0,
                                    msg_btn.rect.top() + 5.0,
                                );
                                ui.painter().circle_filled(badge_c, 6.5, cp.error);
                                ui.painter().text(
                                    badge_c,
                                    egui::Align2::CENTER_CENTER,
                                    if total_unread > 99 {
                                        "99".to_owned()
                                    } else {
                                        total_unread.to_string()
                                    },
                                    egui::FontId::proportional(8.5),
                                    egui::Color32::WHITE,
                                );
                            }
                            let msg_menu_id = ui.make_persistent_id("bili_msg_dropdown");
                            if msg_btn.clicked() {
                                ui.memory_mut(|m| m.toggle_popup(msg_menu_id));
                            }
                            egui::popup_below_widget(
                                ui,
                                msg_menu_id,
                                &msg_btn,
                                egui::PopupCloseBehavior::CloseOnClick,
                                |ui| {
                                    crate::theme::apply_context_menu_style(ui, &cp);
                                    ui.set_min_width(170.0);
                                    let items = [
                                        (
                                            MessageCategory::Replies,
                                            "回复我的",
                                            self.community.unread_count_by_kind("reply"),
                                        ),
                                        (
                                            MessageCategory::Mentions,
                                            "@ 我的",
                                            self.community.unread_count_by_kind("mention"),
                                        ),
                                        (
                                            MessageCategory::Likes,
                                            "收到的赞",
                                            self.community.unread_count_by_kind("like"),
                                        ),
                                        (
                                            MessageCategory::System,
                                            "系统消息",
                                            self.community.unread_count_by_kind("system")
                                                + self.community.unread_count_by_kind("urgent"),
                                        ),
                                        (
                                            MessageCategory::DirectMessages,
                                            "我的消息",
                                            self.community.unread_dm_count(),
                                        ),
                                    ];
                                    for (cat, label, cnt) in items {
                                        let sc = (cnt > 0).then(|| cnt.to_string());
                                        if crate::theme::ctx_menu_item(
                                            ui,
                                            &cp,
                                            label,
                                            sc.as_deref(),
                                            true,
                                        )
                                        .clicked()
                                        {
                                            self.community.tab = CommunityTab::Messages;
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
                                            ui.memory_mut(|m| m.close_popup());
                                        }
                                    }
                                },
                            );
                        });
                    });
                });

            // 2. Unified 32px Main-Window-Style Bottom Bar (Image #6, #7, #8)
            // Left segment = compact 20px avatar + nickname + pure gear icon (NO text, NO top divider line!);
            // Right segment = subtle status dot pill toast (strictly inside content area, NEVER intruding into sidebar!).
            let left_rail_w = if self.community.sidebar_collapsed {
                0.0
            } else {
                self.community.rail_width.clamp(168.0, 320.0)
            };
            let bottom_wp = self.wallpaper.is_active_on(WallpaperRegion::Center)
                || self.wallpaper.is_active_on(WallpaperRegion::Left);
            egui::TopBottomPanel::bottom("community_unified_status_bar")
                .exact_height(32.0)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(if bottom_wp { cp.canvas } else { cp.sidebar })
                        .inner_margin(egui::Margin::ZERO),
                )
                .show(child, |ui| {
                    let full_r = ui.max_rect();
                    let cp = if bottom_wp {
                        self.wallpaper.paint_on_region(
                            child,
                            ui.painter(),
                            full_r,
                            WallpaperRegion::Center,
                            &cp,
                            dark,
                        );
                        crate::theme::apply_wallpaper_panel_visuals(ui, &cp, dark)
                    } else {
                        cp
                    };
                    ui.painter().hline(
                        full_r.x_range(),
                        full_r.top(),
                        egui::Stroke::new(1.0_f32, cp.hairline_soft),
                    );
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_height(32.0);
                        ui.spacing_mut().item_spacing.x = 0.0;

                        // Left segment: User avatar (20px) + nickname + icon-only Settings gear
                        let seg_w = if left_rail_w > 0.0 {
                            left_rail_w
                        } else {
                            152.0
                        };
                        ui.allocate_ui_with_layout(
                            egui::vec2(seg_w, 32.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.add_space(10.0);
                                let profile_active = self.community.tab == CommunityTab::Profile
                                    && self.community.viewing_user_name.is_none();
                                let acct_w = (seg_w - 50.0).max(70.0);
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(acct_w, 26.0),
                                    egui::Sense::click(),
                                );
                                if ui.is_rect_visible(rect) {
                                    let bg = if profile_active {
                                        cp.primary_tint
                                    } else if resp.hovered() {
                                        cp.surface_card
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    };
                                    if bg != egui::Color32::TRANSPARENT {
                                        ui.painter().rect_filled(
                                            rect,
                                            egui::CornerRadius::same(7),
                                            bg,
                                        );
                                    }
                                    let av = egui::Rect::from_center_size(
                                        egui::pos2(rect.left() + 13.0, rect.center().y),
                                        egui::vec2(20.0, 20.0),
                                    );
                                    self.ensure_avatar_texture(child);
                                    if let Some(tex) = &self.avatar_texture {
                                        ui.painter().image(
                                            tex.id(),
                                            av,
                                            egui::Rect::from_min_max(
                                                egui::pos2(0.0, 0.0),
                                                egui::pos2(1.0, 1.0),
                                            ),
                                            egui::Color32::WHITE,
                                        );
                                    } else {
                                        ui.painter().circle_filled(
                                            av.center(),
                                            9.5,
                                            parse_hex_color(&self.identity.user_color),
                                        );
                                        let ch = self
                                            .identity
                                            .user_name
                                            .chars()
                                            .next()
                                            .unwrap_or('U')
                                            .to_uppercase()
                                            .to_string();
                                        ui.painter().text(
                                            av.center(),
                                            egui::Align2::CENTER_CENTER,
                                            ch,
                                            egui::FontId::proportional(10.0),
                                            egui::Color32::WHITE,
                                        );
                                    }
                                    let name_clip = egui::Rect::from_min_max(
                                        egui::pos2(rect.left() + 28.0, rect.top()),
                                        egui::pos2(rect.right() - 4.0, rect.bottom()),
                                    );
                                    let galley = ui.painter().layout_no_wrap(
                                        self.identity.user_name.clone(),
                                        egui::FontId::proportional(TEXT_SM),
                                        if profile_active { cp.ink } else { cp.body },
                                    );
                                    ui.painter().with_clip_rect(name_clip).galley(
                                        egui::pos2(
                                            rect.left() + 28.0,
                                            rect.center().y - galley.size().y * 0.5,
                                        ),
                                        galley,
                                        if profile_active { cp.ink } else { cp.body },
                                    );
                                }
                                let profile_btn = resp.on_hover_text(if is_zh { "个人主页与资料" } else { "Profile" });
                                if profile_btn.clicked() {
                                    self.community.viewing_user_name = None;
                                    self.community.profile_preview_mode = false;
                                    self.community.profile_tab = ProfileTab::Overview;
                                    self.community.tab = CommunityTab::Profile;
                                }

                                // Pure icon-only Settings button (Image #6: gear icon only, no text!)
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.add_space(6.0);
                                        if icon_button(
                                            ui,
                                            Icon::Settings,
                                            if self.community.show_settings_modal {
                                                cp.primary
                                            } else {
                                                cp.muted
                                            },
                                            cp.surface_card,
                                            self.community
                                                .show_settings_modal
                                                .then_some(cp.primary_tint),
                                            26.0,
                                        )
                                        .on_hover_text("设置 (Ctrl+,)")
                                        .clicked()
                                        {
                                            self.community.show_settings_modal = true;
                                        }
                                    },
                                );
                            },
                        );

                        // Vertical hairline continuing the left rail seamlessly
                        let (sep_r, _) =
                            ui.allocate_exact_size(egui::vec2(1.0, 32.0), egui::Sense::hover());
                        ui.painter().line_segment(
                            [sep_r.center_top(), sep_r.center_bottom()],
                            egui::Stroke::new(1.0_f32, cp.hairline_soft),
                        );

                        // Fixed action slot on the right; status message uses the flexible middle area
                        // so temporary feedback never hides or shifts the comment toggle button.
                        let comments_visible = (self.community.tab == CommunityTab::Pools
                            && self.community.selected_pool_id.is_some())
                            || self.community.tab == CommunityTab::Blog;
                        let right_w = if comments_visible { 34.0 } else { 0.0 };
                        let status_w = (ui.available_width() - right_w).max(0.0);
                        ui.allocate_ui_with_layout(
                            egui::vec2(status_w, 32.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.add_space(12.0);
                                if let Some((ok, msg)) = self.community.feedback.clone() {
                                    let dot_col = if ok { cp.success } else { cp.error };
                                    let (dot, _) = ui.allocate_exact_size(
                                        egui::vec2(8.0, 8.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(dot.center(), 3.0, dot_col);
                                    ui.add_space(6.0);
                                    let max_msg_w = (ui.available_width() - 28.0).max(40.0);
                                    let label = ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&msg)
                                                .size(TEXT_SM)
                                                .color(if ok { cp.body } else { cp.error }),
                                        )
                                        .truncate(),
                                    );
                                    label.on_hover_text(&msg);
                                    if !ok && ui.small_button("×").clicked() {
                                        self.community.feedback = None;
                                        self.community.feedback_expires_at = None;
                                    }
                                    let _ = max_msg_w;
                                    child.request_repaint_after(Duration::from_millis(300));
                                }
                            },
                        );
                        if comments_visible {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let collapsed=if self.community.tab==CommunityTab::Blog {&mut self.community.blog_comments_collapsed} else {&mut self.community.pools_comments_collapsed};
                                        let open_comments = !*collapsed;
                                        if crate::icons::icon_button_state(
                                            ui,
                                            &cp,
                                            Icon::MessageSquare,
                                            open_comments,
                                            22.0,
                                        )
                                        .on_hover_text(if open_comments {
                                            "收起留言"
                                        } else {
                                            "打开留言"
                                        })
                                        .clicked()
                                        {
                                            let was_collapsed = *collapsed;
                                            *collapsed = !*collapsed;
                                            if was_collapsed && self.community.tab == CommunityTab::Pools {
                                                self.community.pools_comments_always_on_top = self
                                                    .get_pref("comments_always_on_top")
                                                    .as_deref()
                                                    != Some("0");
                                                if let Some(pid) = self.community.selected_pool_id.clone() {
                                                    if !self.community.open_comment_pool_ids.contains(&pid) {
                                                        self.community.open_comment_pool_ids.push(pid.clone());
                                                    }
                                                    self.community.active_comment_pool_id = Some(pid);
                                                }
                                                // Default to centered over the Community window; remember last closed position thereafter
                                                let saved_sz = self
                                                    .community
                                                    .comments_last_size
                                                    .or_else(|| {
                                                        self.get_pref("comments_win_size").and_then(|s| {
                                                            let (w, h) = s.split_once(',')?;
                                                            Some(egui::vec2(w.parse().ok()?, h.parse().ok()?))
                                                        })
                                                    })
                                                    .unwrap_or(egui::vec2(440.0, 520.0));
                                                let saved_pos = self
                                                    .community
                                                    .comments_last_pos
                                                    .or_else(|| {
                                                        self.get_pref("comments_win_pos").and_then(|s| {
                                                            let (x, y) = s.split_once(',')?;
                                                            Some(egui::pos2(x.parse().ok()?, y.parse().ok()?))
                                                        })
                                                    })
                                                    .or_else(|| {
                                                        let parent_pos = self.community.last_pos?;
                                                        let parent_sz = self.community.last_size.unwrap_or(egui::vec2(1180.0, 780.0));
                                                        Some(egui::pos2(
                                                            parent_pos.x + (parent_sz.x - saved_sz.x) * 0.5,
                                                            parent_pos.y + (parent_sz.y - saved_sz.y) * 0.5,
                                                        ))
                                                    });
                                                self.community.comments_open_initial_size = Some(saved_sz);
                                                self.community.comments_open_initial_pos = saved_pos;
                                                self.community.comments_open_frames = 0;
                                            }
                                        }
                                    },
                                );
                        }
                    });
                });

            // 3. Draggable Resizable Left Rail (Image #14) with 讨论组 integrated!
            if !self.community.sidebar_collapsed {
                let left_wp = self.wallpaper.is_active_on(WallpaperRegion::Left);
                let rail_resp = egui::SidePanel::left("community_rail")
                    .resizable(true)
                    .default_width(self.community.rail_width.clamp(168.0, 320.0))
                    .width_range(168.0..=320.0)
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::NONE
                            .fill(if left_wp { cp.canvas } else { cp.sidebar })
                            .inner_margin(egui::Margin::symmetric(12, 14)),
                    )
                    .show(child, |ui| {
                        let rail_rect = ui.max_rect().expand2(egui::vec2(12.0, 14.0));
                        let rp = if left_wp {
                            self.wallpaper.paint_on_region(
                                child,
                                ui.painter(),
                                rail_rect,
                                WallpaperRegion::Left,
                                &cp,
                                dark,
                            );
                            crate::theme::apply_wallpaper_panel_visuals(ui, &cp, dark)
                        } else {
                            cp
                        };
                        ui.painter().vline(
                            rail_rect.right(),
                            rail_rect.y_range(),
                            egui::Stroke::new(1.0_f32, rp.hairline_soft),
                        );

                        // Main nav items: 公开文库 / 讨论组 / 博客（消息中心由顶栏铃铛菜单直达）
                        let nav_items = [
                            (
                                CommunityTab::Pools,
                                Icon::Folder,
                                if is_zh { "公开文库" } else { "Public Pools" },
                                Some(self.community.pools.len()),
                            ),
                            (
                                CommunityTab::Discussions,
                                Icon::Group,
                                if is_zh { "讨论组" } else { "Discussions" },
                                Some(self.groups.len()),
                            ),
                            (
                                CommunityTab::Blog,
                                Icon::MessageSquare,
                                if is_zh { "博客" } else { "Blog" },
                                Some(
                                    self.community
                                        .posts
                                        .iter()
                                        .filter(|x| x.visibility != "draft")
                                        .count(),
                                ),
                            ),
                        ];
                        for (tab, icon, label, count) in nav_items {
                            if sidebar_nav_item(
                                ui,
                                &rp,
                                icon,
                                self.community.tab == tab,
                                label,
                                count.filter(|&c| c > 0),
                            )
                            .clicked()
                            {
                                self.community.tab = tab;
                            }
                            ui.add_space(4.0);
                        }
                    });
                let actual_w = rail_resp.response.rect.width().clamp(168.0, 320.0);
                if (actual_w - self.community.rail_width).abs() > 1.0 {
                    self.community.rail_width = actual_w;
                    self.community.save_layout_prefs();
                }
            } else {
                // Collapsed rail: keep a slim icon-only dock so navigation stays one click away.
                let collapsed_wp = self.wallpaper.is_active_on(WallpaperRegion::Left);
                egui::SidePanel::left("community_rail_collapsed")
                    .resizable(false)
                    .exact_width(52.0)
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::NONE
                            .fill(if collapsed_wp { cp.canvas } else { cp.sidebar })
                            .inner_margin(egui::Margin::symmetric(6, 10)),
                    )
                    .show(child, |ui| {
                        let bar_rect = ui.max_rect().expand2(egui::vec2(6.0, 10.0));
                        let rp = if collapsed_wp {
                            self.wallpaper.paint_on_region(
                                child,
                                ui.painter(),
                                bar_rect,
                                WallpaperRegion::Left,
                                &cp,
                                dark,
                            );
                            crate::theme::apply_wallpaper_panel_visuals(ui, &cp, dark)
                        } else {
                            cp
                        };
                        ui.painter().vline(
                            bar_rect.right(),
                            bar_rect.y_range(),
                            egui::Stroke::new(1.0_f32, rp.hairline_soft),
                        );
                        ui.vertical_centered(|ui| {
                            ui.spacing_mut().item_spacing.y = 6.0;
                            let items = [
                                (
                                    CommunityTab::Pools,
                                    Icon::Folder,
                                    if is_zh { "公开文库" } else { "Public Pools" },
                                ),
                                (
                                    CommunityTab::Discussions,
                                    Icon::Group,
                                    if is_zh { "讨论组" } else { "Discussions" },
                                ),
                                (
                                    CommunityTab::Blog,
                                    Icon::MessageSquare,
                                    if is_zh { "博客" } else { "Blog" },
                                ),
                            ];
                            for (tab, icon, label) in items {
                                let selected = self.community.tab == tab;
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(36.0, 36.0),
                                    egui::Sense::click(),
                                );
                                if ui.is_rect_visible(rect) {
                                    if selected {
                                        ui.painter().rect_filled(
                                            rect,
                                            egui::CornerRadius::same(10),
                                            rp.primary_tint,
                                        );
                                        ui.painter().rect_stroke(
                                            rect,
                                            egui::CornerRadius::same(10),
                                            egui::Stroke::new(1.0_f32, rp.primary),
                                            egui::StrokeKind::Inside,
                                        );
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            egui::CornerRadius::same(10),
                                            rp.surface_card,
                                        );
                                    }
                                    paint_icon(
                                        ui.painter(),
                                        rect.shrink(10.0),
                                        icon,
                                        if selected { rp.primary } else { rp.muted },
                                    );
                                }
                                if resp.on_hover_text(label).clicked() {
                                    self.community.tab = tab;
                                }
                                ui.add_space(2.0);
                            }
                        });
                    });
            }

            // 4. Main Content Area (Discussions uses viewport-level group panels directly; other tabs share CentralPanel)
            if self.community.tab == CommunityTab::Discussions {
                self.community_discussions_view(child, &cp, dark, is_zh);
            } else {
                let center_wp = self.wallpaper.is_active_on(WallpaperRegion::Center);
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::NONE
                            .fill(cp.canvas)
                            .inner_margin(egui::Margin::symmetric(22, 16)),
                    )
                    .show(child, |ui| {
                        let content_rect = ui.max_rect().expand2(egui::vec2(22.0, 16.0));
                        let mp = if center_wp {
                            self.wallpaper.paint_on_region(
                                child,
                                ui.painter(),
                                content_rect,
                                WallpaperRegion::Center,
                                &cp,
                                dark,
                            );
                            crate::theme::apply_wallpaper_panel_visuals(ui, &cp, dark)
                        } else {
                            cp
                        };

                        match self.community.tab {
                            CommunityTab::Pools => self.community_pools_view(child, ui, &mp, is_zh),
                            CommunityTab::Discussions => {}
                            CommunityTab::Blog => self.community_blog_view(child, ui, &mp, is_zh),
                            CommunityTab::Messages => {
                                self.community_messages_view(child, ui, &mp, is_zh)
                            }
                            CommunityTab::Profile => {
                                self.community_profile_view(child, ui, &mp, is_zh)
                            }
                            CommunityTab::Bookmarks => self.community_bookmarks_view(ui, &mp),
                            CommunityTab::History => self.community_history_view(ui, &mp),
                        }
                    });
            }

            // 5. Floating 3,240-school typeahead strictly while searching in topbar
            if let Some(anchor) = search_anchor_rect {
                let hits = search_cn_schools(&self.community.global_search, 6);
                let exact = hits
                    .iter()
                    .any(|(n, _)| *n == self.community.global_search.trim());
                if !hits.is_empty() && !exact {
                    egui::Area::new(egui::Id::new("community_search_school_popup"))
                        .order(egui::Order::Tooltip)
                        .fixed_pos(anchor.min)
                        .show(child, |ui| {
                            egui::Frame::popup(ui.style())
                                .fill(cp.canvas)
                                .stroke(egui::Stroke::new(1.0_f32, cp.hairline))
                                .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                                .inner_margin(egui::Margin::same(6))
                                .show(ui, |ui| {
                                    ui.set_min_width(250.0);
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new("匹配高校（点击筛选）")
                                                .size(10.5)
                                                .color(cp.muted_soft),
                                        );
                                        ui.add_space(3.0);
                                        for (school, city) in hits {
                                            if crate::theme::ctx_menu_item(
                                                ui,
                                                &cp,
                                                school,
                                                Some(city),
                                                true,
                                            )
                                            .clicked()
                                            {
                                                self.community.global_search = school.to_owned();
                                            }
                                        }
                                    });
                                });
                        });
                }
            }

            // 6. Unified Image #5 Centered Rounded Two-Column Settings Modal
            if self.community.show_settings_modal {
                self.draw_community_settings_modal(child, &cp, is_zh);
            }

            // 7. Publish Settings Modal for Blog
            if self.community.show_publish_modal {
                self.community_publish_modal(child, &cp);
            }

            // 8. University Theme Vote Modal (reachable from both Pools & Messages)
            if self.community.show_theme_vote_modal {
                self.pool_theme_vote_dialog(child, &cp);
            }

            // 9. Community Preview Popups & High-Res Lightbox (Image / Avatar)
            self.draw_community_overlays(child, &cp);
            if !self.community.export_dialog.from_comments_viewport {
                self.community_export_modal(child, &cp, is_zh);
            }
        });
    }

    /// Unified Image #5 Centered Rounded Two-Column Settings Modal inside Community Window
    /// (shares exact layout, cards, search, bottom account badge, and `settings_general` wallpaper engine!)
    fn draw_community_settings_modal(
        &mut self,
        ctx: &egui::Context,
        p: &ThemePalette,
        is_zh: bool,
    ) {
        let screen = ctx.screen_rect();
        let mut close_requested = ctx.input(|i| i.key_pressed(egui::Key::Escape));

        // Dimmed backdrop scrim
        egui::Area::new(egui::Id::new("comm_settings_scrim"))
            .order(egui::Order::Middle)
            .constrain(false)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let resp = ui.allocate_response(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(
                    screen,
                    egui::CornerRadius::ZERO,
                    egui::Color32::from_black_alpha(115),
                );
                if resp.clicked() {
                    close_requested = true;
                }
            });

        let modal_w = (screen.width() - 80.0).clamp(720.0, 920.0);
        let modal_h = (screen.height() - 72.0).clamp(480.0, 650.0);
        let rail_w = 212.0;
        let pos_key = egui::Id::new("comm_settings_modal_pos");
        let default_pos = egui::pos2(
            screen.center().x - modal_w * 0.5,
            screen.center().y - modal_h * 0.5,
        );
        let clamp_pos = |pos: egui::Pos2| {
            egui::pos2(
                pos.x.clamp(screen.left() - modal_w + 100.0, screen.right() - 100.0),
                pos.y.clamp(screen.top(), screen.bottom() - 90.0),
            )
        };
        let modal_pos = clamp_pos(
            ctx.data(|d| d.get_temp::<egui::Pos2>(pos_key))
                .unwrap_or(default_pos),
        );

        egui::Area::new(egui::Id::new("comm_settings_modal_card"))
            .order(egui::Order::Foreground)
            .fixed_pos(modal_pos)
            .show(ctx, |ui| {
                let (card_rect, card_resp) = ui.allocate_exact_size(
                    egui::vec2(modal_w, modal_h),
                    egui::Sense::click_and_drag(),
                );
                if card_resp.dragged() {
                    let next = clamp_pos(card_rect.min + card_resp.drag_delta());
                    ui.ctx().data_mut(|d| d.insert_temp(pos_key, next));
                    ui.ctx().request_repaint();
                }
                let rounding = egui::CornerRadius::same(16);

                let shadow = egui::epaint::Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 2,
                    color: egui::Color32::from_black_alpha(75),
                };
                ui.painter().add(shadow.as_shape(card_rect, rounding));
                ui.painter().rect_filled(card_rect, rounding, p.canvas);

                let rail_bg_rect = egui::Rect::from_min_max(
                    card_rect.min,
                    egui::pos2(card_rect.min.x + rail_w, card_rect.max.y),
                );
                ui.painter().rect_filled(
                    rail_bg_rect,
                    egui::CornerRadius {
                        nw: 16,
                        sw: 16,
                        ne: 0,
                        se: 0,
                    },
                    p.sidebar,
                );
                ui.painter().vline(
                    card_rect.min.x + rail_w,
                    card_rect.y_range(),
                    egui::Stroke::new(1.0_f32, p.hairline),
                );
                ui.painter().rect_stroke(
                    card_rect,
                    rounding,
                    egui::Stroke::new(1.0_f32, p.hairline),
                    egui::StrokeKind::Inside,
                );

                // Left rail
                let rail_inner = egui::Rect::from_min_max(
                    egui::pos2(card_rect.min.x + 12.0, card_rect.min.y + 14.0),
                    egui::pos2(card_rect.min.x + rail_w - 12.0, card_rect.max.y - 14.0),
                );
                let badge_h = 52.0;
                let nav_rect = egui::Rect::from_min_max(
                    rail_inner.min,
                    egui::pos2(rail_inner.max.x, rail_inner.max.y - badge_h - 6.0),
                );
                let q = self.community.settings_search.trim().to_lowercase();
                let matches_q = |kw: &str| q.is_empty() || kw.to_lowercase().contains(&q);

                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(nav_rect)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                    |ui| {
                        ui.set_clip_rect(nav_rect);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.community.settings_search)
                                .desired_width(nav_rect.width()),
                        );
                        ui.add_space(12.0);
                        section_header(ui, p, if is_zh { "偏好与社区" } else { "Preferences" });
                        ui.add_space(4.0);
                        let tabs = [
                            (
                                CommunitySettingsTab::Preferences,
                                Icon::Settings,
                                if is_zh { "社区偏好" } else { "Preferences" },
                                "偏好 默认 学科 标签 隐私 隐身 潜水 在线 主页 preferences discipline stealth",
                            ),
                            (
                                CommunitySettingsTab::Verification,
                                Icon::ShieldCheck,
                                if is_zh { "高校认证" } else { "Verification" },
                                "高校 认证 邮箱 edu 校友 邀请码 校区 更换 解除 verification",
                            ),
                            (
                                CommunitySettingsTab::Messages,
                                Icon::Bell,
                                if is_zh { "消息通知" } else { "Notifications" },
                                "消息 通知 回复 私信 点赞 本地 未读 notifications",
                            ),
                            (
                                CommunitySettingsTab::Cache,
                                Icon::Image,
                                if is_zh { "缓存与媒体" } else { "Cache & Media" },
                                "缓存 图片 清理 媒体 cache media",
                            ),
                        ];
                        for (st, icon, lbl, kw) in tabs {
                            if matches_q(kw)
                                && sidebar_nav_item(
                                    ui,
                                    p,
                                    icon,
                                    self.community.settings_tab == st,
                                    lbl,
                                    None,
                                )
                                .clicked()
                            {
                                self.community.settings_tab = st;
                            }
                            ui.add_space(2.0);
                        }
                    },
                );

                // Bottom account badge inside settings rail (matching Image #5!)
                let badge_rect = egui::Rect::from_min_max(
                    egui::pos2(rail_inner.min.x, rail_inner.max.y - badge_h),
                    rail_inner.max,
                );
                ui.painter().hline(
                    (card_rect.min.x + 12.0)..=(card_rect.min.x + rail_w - 12.0),
                    badge_rect.min.y,
                    egui::Stroke::new(1.0_f32, p.hairline),
                );
                let badge_click_rect = badge_rect.shrink2(egui::vec2(0.0, 4.0));
                let badge_resp = ui.interact(
                    badge_click_rect,
                    ui.id().with("comm_settings_account_badge"),
                    egui::Sense::click(),
                );
                if badge_resp.hovered() {
                    ui.painter().rect_filled(
                        badge_click_rect,
                        egui::CornerRadius::same(8),
                        p.surface_card,
                    );
                }
                if badge_resp.clicked() {
                    self.community.show_settings_modal = false;
                    self.community.viewing_user_name = None;
                    self.community.profile_tab = ProfileTab::Overview;
                    self.community.tab = CommunityTab::Profile;
                }
                self.ensure_avatar_texture(ctx);
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(badge_rect.shrink2(egui::vec2(6.0, 6.0)))
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        ui.set_clip_rect(badge_rect);
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let (av, _) =
                            ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                        if let Some(tex) = &self.avatar_texture {
                            ui.painter().image(
                                tex.id(),
                                av,
                                egui::Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                ),
                                egui::Color32::WHITE,
                            );
                        } else {
                            ui.painter().circle_filled(
                                av.center(),
                                14.0,
                                parse_hex_color(&self.identity.user_color),
                            );
                            let ch = self
                                .identity
                                .user_name
                                .chars()
                                .next()
                                .unwrap_or('U')
                                .to_uppercase()
                                .to_string();
                            ui.painter().text(
                                av.center(),
                                egui::Align2::CENTER_CENTER,
                                ch,
                                egui::FontId::proportional(13.0),
                                egui::Color32::WHITE,
                            );
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(
                                egui::RichText::new(&self.identity.user_name)
                                    .strong()
                                    .size(TEXT_SM)
                                    .color(p.ink),
                            );
                            let sub = if self.community.profile.edu_verified {
                                format!("已认证 · {}", self.community.profile.edu_university)
                            } else if self.community.profile.endorsed {
                                format!("校友 · {}", self.community.profile.endorsed_university)
                            } else {
                                "查看个人主页".to_owned()
                            };
                            ui.label(egui::RichText::new(sub).size(TEXT_XS).color(
                                if self.community.profile.edu_verified {
                                    p.success
                                } else {
                                    p.muted
                                },
                            ));
                        });
                    },
                );

                // Top-right close `×`
                let close_rect = egui::Rect::from_min_size(
                    egui::pos2(card_rect.max.x - 42.0, card_rect.min.y + 14.0),
                    egui::vec2(28.0, 28.0),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(close_rect)
                        .layout(egui::Layout::centered_and_justified(
                            egui::Direction::LeftToRight,
                        )),
                    |ui| {
                        let btn = egui::Button::new(
                            egui::RichText::new("×").size(19.0).color(p.muted),
                        )
                        .fill(egui::Color32::TRANSPARENT)
                        .stroke(egui::Stroke::NONE);
                        if ui.add(btn).clicked() {
                            close_requested = true;
                        }
                    },
                );

                // Right scrollable content area
                let content_inner = egui::Rect::from_min_max(
                    egui::pos2(card_rect.min.x + rail_w + 30.0, card_rect.min.y + 24.0),
                    egui::pos2(card_rect.max.x - 26.0, card_rect.max.y - 22.0),
                );
                let content_w = content_inner.width();
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(content_inner)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                    |ui| {
                        ui.set_clip_rect(content_inner);
                        egui::ScrollArea::vertical()
                            .id_salt("comm_settings_right_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_width((content_w - 10.0).max(320.0));
                                ui.vertical(|ui| match self.community.settings_tab {
                                    CommunitySettingsTab::Preferences => {
                                        self.community_preferences_view(ui, p);
                                    }
                                    CommunitySettingsTab::Verification => {
                                        ui.label(
                                            egui::RichText::new("高校认证")
                                                .size(TEXT_LG)
                                                .strong()
                                                .color(p.ink),
                                        );
                                        ui.add_space(10.0);
                                        self.community_verification_view(ui, p, is_zh);
                                    }
                                    CommunitySettingsTab::Messages => {
                                        ui.label(
                                            egui::RichText::new("消息通知")
                                                .size(TEXT_LG)
                                                .strong()
                                                .color(p.ink),
                                        );
                                        ui.add_space(10.0);
                                        self.community_message_settings_panel(ui, p);
                                    }
                                    CommunitySettingsTab::Cache => {
                                        self.community_cache_view(ui, p);
                                    }
                                });
                            });
                    },
                );
            });

        if close_requested {
            self.community.show_settings_modal = false;
            self.community.verification_change_unlocked = false;
            self.community.confirm_unbind_verification = false;
        }
    }

    fn community_preferences_view(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        ui.label(egui::RichText::new("社区偏好").size(TEXT_LG).strong().color(p.ink));
        ui.add_space(10.0);

        // Card 1: Default entry & pool filter
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical(|ui| {
                    section_header(ui, p, "默认视图");
                    ui.add_space(8.0);
                    let mut changed = false;
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        ui.label(egui::RichText::new("打开社区时默认进入").size(TEXT_SM).color(p.body));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            for (tab, lbl) in [
                                (CommunityTab::Blog, "博客"),
                                (CommunityTab::Discussions, "讨论组"),
                                (CommunityTab::Pools, "公开文库"),
                            ] {
                                if ui.selectable_label(self.community.pref_default_tab == tab, lbl).clicked() {
                                    self.community.pref_default_tab = tab;
                                    changed = true;
                                }
                            }
                        });
                    });
                    ui.add_space(4.0);
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        ui.label(egui::RichText::new("公开文库默认筛选").size(TEXT_SM).color(p.body));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            for (f, lbl) in [
                                (crate::community::PoolFilter::MySchoolOnly, "我的"),
                                (crate::community::PoolFilter::OtherOnly, "其他"),
                                (crate::community::PoolFilter::UniversityOnly, "学校"),
                                (crate::community::PoolFilter::All, "全部"),
                            ] {
                                if ui.selectable_label(self.community.pref_default_pool_filter == f, lbl).clicked() {
                                    self.community.pref_default_pool_filter = f;
                                    self.community.pool_filter = f;
                                    changed = true;
                                }
                            }
                        });
                    });
                    if changed {
                        self.community.save_layout_prefs();
                    }
                });
            });

        ui.add_space(12.0);
        // Card 2: Custom followed disciplines / research directions (shown inline in Public Pools filter bar)
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical(|ui| {
                    section_header(ui, p, "关注学科与研究方向");
                    ui.add_space(4.0);
                    ui.weak("添加后将作为快捷筛选标签显示在公开文库顶栏；默认不显示多余标签。");
                    ui.add_space(8.0);
                    let known = self.community.all_known_disciplines();
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.community.pref_discipline_search)
                                .desired_width((ui.available_width() - 96.0).max(160.0))
                                .hint_text("搜索或输入自定义学科 / 研究方向…"),
                        );
                        let q = self.community.pref_discipline_search.trim().to_owned();
                        if !q.is_empty() && !self.community.pref_followed_disciplines.iter().any(|x| x.eq_ignore_ascii_case(&q)) {
                            if compact_button(ui, p, "添加").clicked() {
                                self.community.pref_followed_disciplines.push(q);
                                self.community.pref_discipline_search.clear();
                                self.community.save_layout_prefs();
                            }
                        }
                    });
                    let q_trimmed = self.community.pref_discipline_search.trim().to_owned();
                    if !q_trimmed.is_empty() {
                        let q_low = q_trimmed.to_lowercase();
                        let matches: Vec<_> = known
                            .iter()
                            .filter(|d| {
                                d.to_lowercase().contains(&q_low)
                                    && !self.community.pref_followed_disciplines.iter().any(|x| x.eq_ignore_ascii_case(d))
                            })
                            .take(6)
                            .cloned()
                            .collect();
                        ui.add_space(6.0);
                        if !matches.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                for m in matches {
                                    if compact_button(ui, p, &format!("+ {m}")).clicked() {
                                        self.community.pref_followed_disciplines.push(m);
                                        self.community.pref_discipline_search.clear();
                                        self.community.save_layout_prefs();
                                    }
                                }
                            });
                        } else if !self.community.pref_followed_disciplines.iter().any(|x| x.eq_ignore_ascii_case(&q_trimmed)) {
                            crate::theme::row_centered(ui, 26.0, |ui| {
                                ui.weak(format!("未搜到「{q_trimmed}」，是否作为自定义学科添加？"));
                                if primary_button(ui, p, "自定义添加").clicked() {
                                    self.community.pref_followed_disciplines.push(q_trimmed.clone());
                                    self.community.pref_discipline_search.clear();
                                    self.community.save_layout_prefs();
                                }
                            });
                        }
                    }
                    if !self.community.pref_followed_disciplines.is_empty() {
                        ui.add_space(8.0);
                        let mut remove_idx = None;
                        ui.horizontal_wrapped(|ui| {
                            for (idx, tag) in self.community.pref_followed_disciplines.iter().enumerate() {
                                if compact_button(ui, p, &format!("{tag}  ×")).clicked() {
                                    remove_idx = Some(idx);
                                }
                            }
                        });
                        if let Some(idx) = remove_idx {
                            let removed = self.community.pref_followed_disciplines.remove(idx);
                            if self.community.pool_tag_filter.as_deref() == Some(removed.as_str()) {
                                self.community.pool_tag_filter = None;
                            }
                            self.community.save_layout_prefs();
                        }
                    }
                });
            });

        ui.add_space(12.0);
        // Card 3: Profile & online presence privacy switches (all toggle_switch)
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical(|ui| {
                    section_header(ui, p, "主页与隐身隐私");
                    ui.add_space(8.0);
                    let mut changed = false;
                    crate::theme::row_centered(ui, 30.0, |ui| {
                        ui.label(
                            egui::RichText::new("公开文库隐身模式（潜水）")
                                .size(TEXT_SM)
                                .color(p.body),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            changed |= crate::theme::toggle_switch(
                                ui,
                                p,
                                &mut self.community.pref_stealth_mode,
                            )
                            .changed();
                        });
                    });
                    ui.label(
                        egui::RichText::new(
                            "开启后不会出现在公开文库成员列表中，但仍计入总人数与在线人数；本地文库登录不算在线，仅打开公开文库窗口时在线。",
                        )
                        .size(TEXT_XS)
                        .color(p.muted),
                    );
                    ui.add_space(6.0);
                    crate::theme::row_centered(ui, 30.0, |ui| {
                        ui.label(egui::RichText::new("在个人主页公开展示「收藏」").size(TEXT_SM).color(p.body));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            changed |= crate::theme::toggle_switch(ui, p, &mut self.community.pref_show_profile_bookmarks).changed();
                        });
                    });
                    crate::theme::row_centered(ui, 30.0, |ui| {
                        ui.label(egui::RichText::new("在个人主页公开展示「留言记录」").size(TEXT_SM).color(p.body));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            changed |= crate::theme::toggle_switch(ui, p, &mut self.community.pref_show_profile_comments).changed();
                        });
                    });
                    if changed {
                        self.community.save_layout_prefs();
                    }
                });
            });
    }

    fn community_cache_view(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        ui.label(egui::RichText::new("缓存与媒体").size(TEXT_LG).strong().color(p.ink));
        ui.add_space(10.0);
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical(|ui| {
                    let bytes = self.community.remote_media_cache_bytes();
                    let size_label = if bytes >= 1024 * 1024 {
                        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
                    } else {
                        format!("{} KB", bytes / 1024)
                    };
                    crate::theme::row_centered(ui, 30.0, |ui| {
                        ui.label(egui::RichText::new(format!("社区远程图片缓存：{size_label}")).size(TEXT_SM).color(p.body));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if secondary_button(ui, p, "清理图片缓存").clicked() {
                                let n = self.community.clear_remote_media_cache();
                                self.community.set_feedback(true, format!("已清理 {n} 个缓存图片文件"));
                            }
                        });
                    });
                    ui.weak("仅清理从网络下载的预览图与头像缓存，不会影响本地文献、笔记或已保存数据。");
                });
            });
    }

    fn draw_detached_blog_windows(&mut self, ctx: &egui::Context, is_zh: bool) {
        if self.community.detached_post_ids.is_empty() {
            return;
        }
        let dark = self.dark_mode;
        let accent = self.accent_preset;
        let mut keep = Vec::new();
        for post_id in std::mem::take(&mut self.community.detached_post_ids) {
            let Some(post) = self.community.posts.iter().find(|p| p.id == post_id).cloned() else {
                continue;
            };
            let vp_id = egui::ViewportId::from_hash_of(("foliolab_blog_post", &post.id));
            let builder = egui::ViewportBuilder::default()
                .with_title(&post.title)
                .with_decorations(false)
                .with_inner_size([820.0, 680.0])
                .with_min_inner_size([560.0, 420.0]);
            let mut still_open = true;
            ctx.show_viewport_immediate(vp_id, builder, |child, _| {
                if child.input(|i| i.viewport().close_requested())
                    || (!child.wants_keyboard_input()
                        && !has_community_overlay(child)
                        && !crate::win_hooks::is_ime_composing()
                        && child.input(|i| i.key_pressed(egui::Key::Escape)))
                {
                    still_open = false;
                    return;
                }
                crate::win_hooks::sync_window_and_flush_emojis(child);
                crate::theme::handle_window_resize_edges(child);
                let theme_key = egui::Id::new(("detached_blog_theme", &post.id));
                let prev_theme = child
                    .data(|d| d.get_temp::<(bool, crate::theme::AccentPreset)>(theme_key));
                let cp = if prev_theme != Some((dark, accent)) {
                    child.data_mut(|d| d.insert_temp(theme_key, (dark, accent)));
                    apply_theme_with_accent(child, dark, accent)
                } else {
                    ThemePalette::for_mode_with_accent(dark, accent)
                };
                child
                    .layer_painter(egui::LayerId::background())
                    .rect_filled(child.screen_rect(), 0.0, cp.canvas);
                egui::TopBottomPanel::top(egui::Id::new(("detached_blog_tb", &post.id)))
                    .exact_height(40.0)
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::NONE
                            .fill(cp.sidebar)
                            .inner_margin(egui::Margin::symmetric(14, 6)),
                    )
                    .show(child, |ui| {
                        let bar_rect = ui.max_rect().expand2(egui::vec2(14.0, 6.0));
                        crate::theme::titlebar_drag_behavior(child, bar_rect, ui);
                        ui.painter().hline(
                            bar_rect.x_range(),
                            bar_rect.bottom(),
                            egui::Stroke::new(1.0_f32, cp.hairline_soft),
                        );
                        crate::theme::row_centered(ui, 28.0, |ui| {
                            ui.label(
                                egui::RichText::new(trunc_chars(&post.title, 46))
                                    .size(TEXT_SM)
                                    .strong()
                                    .color(cp.ink),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    crate::theme::window_controls(ui, child, &cp);
                                },
                            );
                        });
                    });
                if !self.community.blog_comments_collapsed {
                    egui::TopBottomPanel::bottom(egui::Id::new((
                        "detached_blog_composer",
                        &post.id,
                    )))
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::NONE
                            .fill(egui::Color32::TRANSPARENT)
                            .inner_margin(egui::Margin::symmetric(28, 8)),
                    )
                    .show(child, |ui| {
                        self.blog_comment_composer(ui, &cp, is_zh, &post);
                    });
                }
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::NONE
                            .fill(cp.canvas)
                            .inner_margin(egui::Margin {
                                left: 28,
                                right: 28,
                                top: 22,
                                bottom: 8,
                            }),
                    )
                    .show(child, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(("detached_post_scroll", &post.id))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    crate::theme::row_centered(ui, 28.0, |ui| {
                                        paint_blog_category_pill(
                                            ui,
                                            &cp,
                                            &post.category,
                                            post.expires_at.as_deref(),
                                        );
                                        ui.label(
                                            egui::RichText::new(&post.title)
                                                .size(21.0)
                                                .strong()
                                                .color(cp.ink),
                                        );
                                    });
                                    ui.add_space(6.0);
                                    crate::theme::row_centered(ui, 22.0, |ui| {
                                        ui.label(
                                            egui::RichText::new(&post.author_name)
                                                .size(TEXT_SM)
                                                .strong()
                                                .color(cp.body),
                                        );
                                        crate::theme::paint_role_badge(ui, &cp, &post.author_role);
                                        if !post.author_university.is_empty() {
                                            let ucol = if post.author_edu_verified {
                                                cp.primary
                                            } else {
                                                cp.muted_soft
                                            };
                                            ui.label(
                                                egui::RichText::new(&post.author_university)
                                                    .size(TEXT_XS)
                                                    .color(ucol),
                                            );
                                        }
                                        ui.label(
                                            egui::RichText::new(format_short_time(&post.created_at))
                                                .size(TEXT_XS)
                                                .color(cp.muted_soft),
                                        );
                                    });
                                    ui.add_space(10.0);
                                    ui.separator();
                                    ui.add_space(12.0);
                                    if post.is_markdown {
                                        crate::theme::render_markdown_rich(
                                            child,
                                            ui,
                                            &cp,
                                            &post.content_md,
                                            Some(&mut self.community.media_cache),
                                        );
                                    } else {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&post.content_md)
                                                    .size(TEXT_BASE)
                                                    .color(cp.body),
                                            )
                                            .wrap(),
                                        );
                                    }
                                    if !post.attachments.trim().is_empty() {
                                        ui.add_space(10.0);
                                        for att in post.attachments.lines().filter(|s| !s.is_empty())
                                        {
                                            if is_image_attachment(att) {
                                                let max_w = ui.available_width().clamp(160.0, 560.0);
                                                self.community.media_cache.paint_media(
                                                    child, ui, att, max_w, 340.0,
                                                );
                                                ui.add_space(6.0);
                                            } else {
                                                let name = Path::new(att)
                                                    .file_name()
                                                    .and_then(|s| s.to_str())
                                                    .unwrap_or(att);
                                                if compact_button(ui, &cp, name).clicked() {
                                                    let _ = open::that(att);
                                                }
                                            }
                                        }
                                    }
                                    let uid = self.identity.user_id.clone();
                                    let comments = self.community.read_post_comments(&post.id, &uid);
                                    if !comments.is_empty() {
                                        ui.add_space(16.0);
                                        ui.separator();
                                        ui.add_space(8.0);
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "评论（{}）",
                                                comments.len()
                                            ))
                                            .strong()
                                            .color(cp.ink),
                                        );
                                        ui.add_space(4.0);
                                        for c in comments {
                                            egui::Frame::NONE
                                                .fill(cp.surface_input)
                                                .corner_radius(egui::CornerRadius::same(8))
                                                .inner_margin(egui::Margin::symmetric(10, 7))
                                                .show(ui, |ui| {
                                                    ui.set_width(ui.available_width());
                                                    crate::theme::row_centered(ui, 20.0, |ui| {
                                                        ui.label(
                                                            egui::RichText::new(&c.author_name)
                                                                .size(TEXT_XS)
                                                                .strong()
                                                                .color(cp.body),
                                                        );
                                                        ui.label(
                                                            egui::RichText::new(
                                                                format_short_time(&c.created_at),
                                                            )
                                                            .size(TEXT_XS)
                                                            .color(cp.muted_soft),
                                                        );
                                                    });
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(&c.content)
                                                                .size(TEXT_SM)
                                                                .color(cp.ink),
                                                        )
                                                        .wrap(),
                                                    );
                                                });
                                            ui.add_space(4.0);
                                        }
                                    }
                                    let _ = is_zh;
                                });
                            });
                    });
                self.draw_community_overlays(child, &cp);
            });
            if still_open {
                keep.push(post_id);
            }
        }
        self.community.detached_post_ids = keep;
    }

    /// Standalone OS windows for viewing other users' profiles (Image #16: never disrupts current view; Esc closes fast!).
    fn draw_detached_profile_windows(&mut self, ctx: &egui::Context, is_zh: bool) {
        if self.community.detached_profile_users.is_empty() {
            return;
        }
        let dark = self.dark_mode;
        let accent = self.accent_preset;
        let mut keep = Vec::new();
        for mut target in std::mem::take(&mut self.community.detached_profile_users) {
            let vp_id = egui::ViewportId::from_hash_of((
                "foliolab_user_profile",
                target.user_id.as_deref().unwrap_or(""),
                &target.display_name,
            ));
            let builder = egui::ViewportBuilder::default()
                .with_title(format!("{} · 个人主页", target.display_name))
                .with_decorations(false)
                .with_inner_size([840.0, 680.0])
                .with_min_inner_size([560.0, 440.0]);
            let mut still_open = true;
            ctx.show_viewport_immediate(vp_id, builder, |child, _| {
                if child.input(|i| i.viewport().close_requested())
                    || (!has_community_overlay(child)
                        && !crate::win_hooks::is_ime_composing()
                        && child.input(|i| i.key_pressed(egui::Key::Escape)))
                {
                    still_open = false;
                    return;
                }
                crate::win_hooks::sync_window_and_flush_emojis(child);
                crate::theme::handle_window_resize_edges(child);
                let theme_key = egui::Id::new(("detached_profile_theme", &target.display_name));
                let prev_theme = child
                    .data(|d| d.get_temp::<(bool, crate::theme::AccentPreset)>(theme_key));
                let cp = if prev_theme != Some((dark, accent)) {
                    child.data_mut(|d| d.insert_temp(theme_key, (dark, accent)));
                    apply_theme_with_accent(child, dark, accent)
                } else {
                    ThemePalette::for_mode_with_accent(dark, accent)
                };
                child
                    .layer_painter(egui::LayerId::background())
                    .rect_filled(child.screen_rect(), 0.0, cp.canvas);
                target.open_frames = target.open_frames.saturating_add(1);

                let top_wp = self.wallpaper.is_active_on(WallpaperRegion::Top);
                egui::TopBottomPanel::top(egui::Id::new((
                    "detached_profile_tb",
                    &target.display_name,
                )))
                .exact_height(40.0)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(if top_wp { cp.canvas } else { cp.sidebar })
                        .inner_margin(egui::Margin::symmetric(14, 6)),
                )
                .show(child, |ui| {
                    let bar_rect = ui.max_rect().expand2(egui::vec2(14.0, 6.0));
                    let tp = if top_wp {
                        self.wallpaper.paint_on_region(
                            child,
                            ui.painter(),
                            bar_rect,
                            WallpaperRegion::Top,
                            &cp,
                            dark,
                        );
                        crate::theme::apply_wallpaper_panel_visuals(ui, &cp, dark)
                    } else {
                        cp
                    };
                    crate::theme::titlebar_drag_behavior(child, bar_rect, ui);
                    ui.painter().hline(
                        bar_rect.x_range(),
                        bar_rect.bottom(),
                        egui::Stroke::new(1.0_f32, tp.hairline_soft),
                    );
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        ui.label(
                            egui::RichText::new(format!("{} · 学术主页", target.display_name))
                                .size(TEXT_SM)
                                .strong()
                                .color(tp.ink),
                        );
                        ui.label(
                            egui::RichText::new("Esc 快速关闭")
                                .size(10.5)
                                .color(tp.muted_soft),
                        );
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                crate::theme::window_controls(ui, child, &tp);
                            },
                        );
                    });
                });

                let center_wp = self.wallpaper.is_active_on(WallpaperRegion::Center);
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::NONE
                            .fill(cp.canvas)
                            .inner_margin(egui::Margin::symmetric(22, 16)),
                    )
                    .show(child, |ui| {
                        let content_rect = ui.max_rect().expand2(egui::vec2(22.0, 16.0));
                        let mp = if center_wp {
                            self.wallpaper.paint_on_region(
                                child,
                                ui.painter(),
                                content_rect,
                                WallpaperRegion::Center,
                                &cp,
                                dark,
                            );
                            crate::theme::apply_wallpaper_panel_visuals(ui, &cp, dark)
                        } else {
                            cp
                        };
                        self.draw_profile_content(
                            child,
                            ui,
                            &mp,
                            is_zh,
                            target.user_id.as_deref(),
                            Some(&target.display_name),
                            true,
                        );
                    });
                self.draw_community_overlays(child, &cp);
            });
            if still_open {
                keep.push(target);
            }
        }
        self.community.detached_profile_users = keep;
    }

    /// Publish Settings Modal before finalizing a blog post:
    /// - Clean layout (NO redundant horizontal lines — Image #3)
    /// - Pixel-aligned `推荐` tags (`row_centered`)
    /// - Blog Categories (`普通 / 精读 / 求助 / 加急`) + Urgent Deadline (`1天 / 3天 / 7天 / 自定义 <= 15天`)
    /// - Pool + Subfolder secondary binding (`Image #13`).
    fn community_publish_modal(&mut self, ctx: &egui::Context, p: &ThemePalette) {
        let mut open = self.community.show_publish_modal && !crate::theme::dialog_escape(ctx);
        crate::theme::modal_window(
            ctx,
            p,
            egui::RichText::new("发布设置").size(15.0).strong().color(p.ink),
        )
        .id(egui::Id::new("blog_publish_settings_modal"))
        .open(&mut open)
        .show(ctx, |ui| {
                ui.set_width(488.0);
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(64.0, 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label("博客属性");
                            },
                        );
                        for (val, lbl) in [
                            ("normal", "普通"),
                            ("reading", "精读"),
                            ("help", "求助"),
                            ("urgent", "加急"),
                        ] {
                            if ui
                                .selectable_label(self.community.new_post_category == val, lbl)
                                .clicked()
                            {
                                self.community.new_post_category = val.to_owned();
                            }
                        }
                    });

                    if self.community.new_post_category == "urgent" {
                        ui.add_space(6.0);
                        crate::theme::row_centered(ui, 28.0, |ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(64.0, 22.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new("截止时间")
                                            .size(TEXT_SM)
                                            .color(p.error),
                                    );
                                },
                            );
                            for (idx, lbl) in [(0u8, "1天"), (1, "3天"), (2, "7天"), (3, "自定义")] {
                                if ui
                                    .selectable_label(
                                        self.community.new_post_deadline_preset == idx,
                                        lbl,
                                    )
                                    .clicked()
                                {
                                    self.community.new_post_deadline_preset = idx;
                                }
                            }
                        });
                        if self.community.new_post_deadline_preset == 3 {
                            ui.add_space(4.0);
                            crate::theme::row_centered(ui, 28.0, |ui| {
                                ui.add_space(64.0);
                                ui.add(
                                    egui::TextEdit::singleline(
                                        &mut self.community.new_post_custom_deadline_val,
                                    )
                                    .desired_width(72.0),
                                );
                                if ui
                                    .selectable_label(
                                        !self.community.new_post_custom_deadline_is_days,
                                        "小时",
                                    )
                                    .clicked()
                                {
                                    self.community.new_post_custom_deadline_is_days = false;
                                }
                                if ui
                                    .selectable_label(
                                        self.community.new_post_custom_deadline_is_days,
                                        "天",
                                    )
                                    .clicked()
                                {
                                    self.community.new_post_custom_deadline_is_days = true;
                                }
                                ui.label(
                                    egui::RichText::new("最长 15 天")
                                        .size(TEXT_XS)
                                        .color(p.muted_soft),
                                );
                            });
                        }
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.add_space(64.0);
                            ui.label(
                                egui::RichText::new("发布时将广播提醒所有开启通知的用户，到期自动删除")
                                    .size(TEXT_XS)
                                    .color(p.muted),
                            );
                        });
                    }

                    ui.add_space(8.0);
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(64.0, 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label("话题标签");
                            },
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.community.new_post_tags)
                                .desired_width(388.0),
                        );
                    });
                    ui.add_space(4.0);
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(64.0, 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label(egui::RichText::new("推荐").size(TEXT_XS).color(p.muted));
                            },
                        );
                        ui.spacing_mut().item_spacing.x = 5.0;
                        for tag in ["论文精读", "复现心得", "方法讨论", "工具分享", "组会笔记"] {
                            if compact_button(ui, p, &format!("#{tag}")).clicked() {
                                if !self.community.new_post_tags.contains(tag) {
                                    if !self.community.new_post_tags.trim().is_empty() {
                                        self.community.new_post_tags.push_str(", ");
                                    }
                                    self.community.new_post_tags.push_str(tag);
                                }
                            }
                        }
                    });
                    ui.add_space(8.0);
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(64.0, 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label("关联文库");
                            },
                        );
                        let selected_label = self
                            .community
                            .new_post_pool_id
                            .as_deref()
                            .and_then(|id| self.community.pools.iter().find(|pl| pl.id == id))
                            .map(|pl| pl.title.clone())
                            .unwrap_or_else(|| "不关联文库".to_owned());
                        let pools_snap = self.community.pools.clone();
                        crate::theme::aligned_dropdown(
                            ui,
                            p,
                            "publish_pool_bind",
                            190.0,
                            &selected_label,
                            |ui| {
                                if crate::theme::ctx_menu_item(ui, p, "不关联文库", None, true)
                                    .clicked()
                                {
                                    self.community.new_post_pool_id = None;
                                    self.community.new_post_folder_id = None;
                                    self.community.new_post_folder_name.clear();
                                    self.community.new_post_ref_paper_title.clear();
                                    ui.memory_mut(|m| m.close_popup());
                                }
                                for pl in pools_snap {
                                    if !self.community.can_access_pool(&pl) {
                                        continue;
                                    }
                                    if crate::theme::ctx_menu_item(ui, p, &pl.title, None, true)
                                        .clicked()
                                    {
                                        if self.community.new_post_pool_id.as_deref()
                                            != Some(&pl.id)
                                        {
                                            self.community.new_post_folder_id = None;
                                            self.community.new_post_folder_name.clear();
                                        }
                                        self.community.new_post_pool_id = Some(pl.id.clone());
                                        ui.memory_mut(|m| m.close_popup());
                                    }
                                }
                            },
                        );

                        if let Some(pid) = self.community.new_post_pool_id.clone() {
                            let folders: Vec<_> = self
                                .community
                                .all_pool_folders
                                .iter()
                                .filter(|f| f.pool_id == pid)
                                .cloned()
                                .collect();
                            if !folders.is_empty() {
                                let cur_folder_lbl = self
                                    .community
                                    .new_post_folder_id
                                    .as_deref()
                                    .and_then(|fid| folders.iter().find(|f| f.id == fid))
                                    .map(|f| f.name.clone())
                                    .unwrap_or_else(|| "根目录".to_owned());
                                crate::theme::aligned_dropdown(
                                    ui,
                                    p,
                                    "publish_folder_bind",
                                    186.0,
                                    &cur_folder_lbl,
                                    |ui| {
                                        if crate::theme::ctx_menu_item(ui, p, "根目录", None, true)
                                            .clicked()
                                        {
                                            self.community.new_post_folder_id = None;
                                            self.community.new_post_folder_name.clear();
                                            ui.memory_mut(|m| m.close_popup());
                                        }
                                        for f in folders {
                                            if crate::theme::ctx_menu_item(
                                                ui, p, &f.name, None, true,
                                            )
                                            .clicked()
                                            {
                                                self.community.new_post_folder_id =
                                                    Some(f.id.clone());
                                                self.community.new_post_folder_name =
                                                    f.name.clone();
                                                ui.memory_mut(|m| m.close_popup());
                                            }
                                        }
                                    },
                                );
                            }
                        }
                    });
                    ui.add_space(8.0);
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(64.0, 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label("简介摘要");
                            },
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.community.new_post_summary)
                                .desired_width(388.0),
                        );
                    });
                    ui.add_space(8.0);
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(64.0, 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label("可见范围");
                            },
                        );
                        for (val, lbl) in [
                            ("public", "全网公开"),
                            ("campus", "仅本校可见"),
                            ("draft", "存为草稿"),
                        ] {
                            if ui
                                .selectable_label(self.community.new_post_visibility == val, lbl)
                                .clicked()
                            {
                                self.community.new_post_visibility = val.to_owned();
                            }
                        }
                    });
                    ui.add_space(16.0);
                    crate::theme::row_centered(ui, 30.0, |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let btn_lbl = if self.community.new_post_visibility == "draft" {
                                "保存草稿"
                            } else {
                                "确认发布"
                            };
                            if primary_button(ui, p, btn_lbl).clicked() {
                                let uid = self.identity.user_id.clone();
                                let uname = self.identity.user_name.clone();
                                self.community.publish_post(&uid, &uname);
                            }
                            if secondary_button(ui, p, "返回编辑").clicked() {
                                self.community.show_publish_modal = false;
                            }
                        });
                    });
                });
            });
        if !open {
            self.community.show_publish_modal = false;
        }
    }

    fn community_blog_view(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        is_zh: bool,
    ) {
        crate::theme::row_centered(ui, 34.0, |ui| {
            ui.label(
                egui::RichText::new(if is_zh { "博客" } else { "Blog" })
                    .size(TEXT_LG)
                    .strong()
                    .color(p.ink),
            );
            ui.add_space(12.0);
            for (sub, lbl) in [
                (BlogSubTab::Plaza, if is_zh { "博客广场" } else { "Plaza" }),
                (BlogSubTab::MyPosts, if is_zh { "我的发布" } else { "My Posts" }),
                (BlogSubTab::Drafts, if is_zh { "草稿箱" } else { "Drafts" }),
                (BlogSubTab::Compose, if is_zh { "写博客" } else { "Write" }),
            ] {
                if ui
                    .selectable_label(self.community.blog_sub_tab == sub, lbl)
                    .clicked()
                {
                    if sub == BlogSubTab::Compose {
                        self.community
                            .blog_editor_state
                            .reset(&self.community.new_post_body);
                    }
                    self.community.blog_sub_tab = sub;
                }
            }
            if self.community.blog_sub_tab == BlogSubTab::Plaza {
                ui.add_space(16.0);
                for (cat, lbl) in [
                    (BlogCategoryFilter::All, if is_zh { "全部" } else { "All" }),
                    (BlogCategoryFilter::Reading, if is_zh { "精读" } else { "Deep Read" }),
                    (BlogCategoryFilter::Help, if is_zh { "求助" } else { "Help" }),
                    (BlogCategoryFilter::Urgent, if is_zh { "加急" } else { "Urgent" }),
                    (BlogCategoryFilter::Normal, if is_zh { "普通" } else { "General" }),
                ] {
                    if ui
                        .selectable_label(self.community.blog_category_filter == cat, lbl)
                        .clicked()
                    {
                        self.community.blog_category_filter = cat;
                    }
                }
            }
        });
        ui.add_space(10.0);

        if self.community.blog_sub_tab == BlogSubTab::Compose {
            // Anchor bottom action bar FIRST so Cancel/Draft/Publish are NEVER pushed off-screen or clipped at 860px/1180px (fixes D12!)
            egui::TopBottomPanel::bottom("blog_compose_action_bar")
                .show_separator_line(false)
                .exact_height(40.0)
                .frame(
                    egui::Frame::NONE
                        .fill(egui::Color32::TRANSPARENT)
                        .inner_margin(egui::Margin {
                            left: 0,
                            right: 0,
                            top: 8,
                            bottom: 2,
                        }),
                )
                .show_inside(ui, |ui| {
                    crate::theme::row_centered(ui, 30.0, |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary_button(ui, p, "发布…").clicked() {
                                if self.community.new_post_title.trim().is_empty()
                                    || self.community.new_post_body.trim().is_empty()
                                {
                                    self.community.set_feedback(false, "请先填写标题和正文");
                                } else {
                                    self.community.show_publish_modal = true;
                                }
                            }
                            if secondary_button(ui, p, "存草稿").clicked() {
                                self.community.new_post_visibility = "draft".into();
                                let uid = self.identity.user_id.clone();
                                let uname = self.identity.user_name.clone();
                                self.community.publish_post(&uid, &uname);
                            }
                            if secondary_button(ui, p, "取消").clicked() {
                                self.community.editing_post_id = None;
                                self.community.editing_post_base_version = None;
                                self.community.editing_post_attachments_loaded = false;
                                self.community.editing_post_conflict = None;
                                self.community.editing_post_orig_content = None;
                                self.community.blog_sub_tab = BlogSubTab::Plaza;
                            }
                        });
                    });
                });

            ui.vertical(|ui| {
                // D09: Conflict resolution banner preserving both remote & local versions
                if let Some((r_ver, r_title, r_body)) =
                    self.community.editing_post_conflict.clone()
                {
                    egui::Frame::NONE
                        .fill(p.error_tint)
                        .stroke(egui::Stroke::new(1.0_f32, p.error))
                        .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                crate::theme::row_centered(ui, 24.0, |ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "检测到保存冲突：另一窗口已更新至 v{r_ver}（「{r_title}」），当前内容已完整保留"
                                        ))
                                        .size(TEXT_SM)
                                        .color(p.error),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if compact_button(ui, p, "以当前版本覆盖").clicked() {
                                                self.community.editing_post_base_version =
                                                    Some(r_ver);
                                                self.community.editing_post_conflict = None;
                                            }
                                            if compact_button(ui, p, "合并远程内容到末尾").clicked()
                                            {
                                                self.community.new_post_body.push_str(&format!(
                                                    "\n\n---\n### 另一窗口版本 (v{r_ver})\n{r_body}"
                                                ));
                                                self.community
                                                    .blog_editor_state
                                                    .reset(&self.community.new_post_body);
                                                self.community.editing_post_base_version =
                                                    Some(r_ver);
                                                self.community.editing_post_conflict = None;
                                            }
                                        },
                                    );
                                });
                            });
                        });
                    ui.add_space(6.0);
                }

                crate::theme::row_centered(ui, 28.0, |ui| {
                    crate::theme::field_label(ui, p, "标题", true);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.community.new_post_title)
                            .desired_width((ui.available_width() - 68.0).max(160.0)),
                    );
                });
                ui.add_space(6.0);
                crate::theme::row_centered(ui, 28.0, |ui| {
                    if ui
                        .selectable_label(self.community.new_post_is_markdown, "Markdown")
                        .clicked()
                    {
                        self.community.new_post_is_markdown = true;
                    }
                    if ui
                        .selectable_label(!self.community.new_post_is_markdown, "普通文本")
                        .clicked()
                    {
                        self.community.new_post_is_markdown = false;
                        self.community.new_post_split_preview = false;
                    }
                    if self.community.new_post_is_markdown {
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new("实时预览").size(TEXT_SM).color(p.muted));
                        crate::theme::toggle_switch(
                            ui,
                            p,
                            &mut self.community.new_post_split_preview,
                        );
                    }
                    if let Some(pid) = &self.community.new_post_pool_id {
                        if let Some(pl) = self.community.pools.iter().find(|x| &x.id == pid) {
                            ui.add_space(8.0);
                            let lbl = if self.community.new_post_folder_name.is_empty() {
                                format!("关联：{}", trunc_chars(&pl.title, 14))
                            } else {
                                format!(
                                    "关联：{} / {}",
                                    trunc_chars(&pl.title, 12),
                                    trunc_chars(&self.community.new_post_folder_name, 10)
                                )
                            };
                            crate::theme::status_pill(
                                ui,
                                &lbl,
                                p.primary,
                                p.primary_tint,
                                p.primary,
                            );
                        }
                    }
                });

                // D02: Display existing attachments cleanly so editing preserves them and allows explicit removal
                if !self.community.new_post_attachments.is_empty() {
                    ui.add_space(4.0);
                    let mut remove_idx = None;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new("已附带：").size(TEXT_XS).color(p.muted));
                        for (idx, path) in self.community.new_post_attachments.iter().enumerate() {
                            let name = Path::new(path)
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or(path);
                            ui.label(egui::RichText::new(name).size(TEXT_XS).color(p.primary));
                            if ui.small_button("×").on_hover_text("移除附件").clicked() {
                                remove_idx = Some(idx);
                            }
                        }
                    });
                    if let Some(i) = remove_idx {
                        self.community.new_post_attachments.remove(i);
                        self.community.editing_post_attachments_loaded = true;
                    }
                }

                ui.add_space(6.0);
                let total_w = ui.available_width().max(260.0);
                let body_h = (ui.available_height() - 40.0).max(160.0);
                let media_dir = self.community.data_dir.join("community_media");
                if self.community.new_post_is_markdown && self.community.new_post_split_preview {
                    let min_pane = (total_w * 0.30).clamp(140.0, 210.0);
                    let max_left = (total_w - min_pane - 16.0).max(min_pane);
                    let mut left_w =
                        (total_w * self.community.blog_editor_ratio).clamp(min_pane, max_left);
                    let right_w = (total_w - left_w - 16.0).max(120.0);
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui(egui::vec2(left_w, body_h + 36.0), |ui| {
                            ui.vertical(|ui| {
                                crate::markdown_editor::show_markdown_editor(
                                    ctx,
                                    ui,
                                    p,
                                    "blog_compose_editor",
                                    &mut self.community.new_post_body,
                                    &mut self.community.blog_editor_state,
                                    &media_dir,
                                    "community_media",
                                    true,
                                    is_zh,
                                    &[],
                                    body_h,
                                );
                            });
                        });
                        let sp = crate::theme::vertical_splitter(
                            ui,
                            "blog_compose_vsplit",
                            p,
                            &mut left_w,
                            min_pane,
                            max_left,
                            body_h + 36.0,
                        );
                        if sp.dragged() {
                            self.community.blog_editor_ratio =
                                (left_w / total_w.max(1.0)).clamp(0.25, 0.75);
                        }
                        if sp.drag_stopped() {
                            self.community.save_layout_prefs();
                        }
                        ui.add_space(6.0);
                        ui.allocate_ui(egui::vec2(right_w, body_h + 36.0), |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("md_live_preview")
                                .max_height(body_h + 36.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        let body_snap = self.community.new_post_body.clone();
                                        crate::theme::render_markdown_rich(
                                            ctx,
                                            ui,
                                            p,
                                            &body_snap,
                                            Some(&mut self.community.media_cache),
                                        );
                                        // D02: Also preview existing/loaded attachments inline in Live Preview
                                        let atts = self.community.new_post_attachments.clone();
                                        if !atts.is_empty() {
                                            ui.add_space(8.0);
                                            for att in atts {
                                                if is_image_attachment(&att) {
                                                    let max_w =
                                                        ui.available_width().clamp(120.0, 420.0);
                                                    self.community.media_cache.paint_media(
                                                        ctx, ui, &att, max_w, 260.0,
                                                    );
                                                    ui.add_space(4.0);
                                                } else {
                                                    let name = Path::new(&att)
                                                        .file_name()
                                                        .and_then(|s| s.to_str())
                                                        .unwrap_or(&att);
                                                    let _ = compact_button(ui, p, name);
                                                }
                                            }
                                        }
                                    });
                                });
                        });
                    });
                } else {
                    crate::markdown_editor::show_markdown_editor(
                        ctx,
                        ui,
                        p,
                        "blog_compose_editor",
                        &mut self.community.new_post_body,
                        &mut self.community.blog_editor_state,
                        &media_dir,
                        "community_media",
                        self.community.new_post_is_markdown,
                        is_zh,
                        &[],
                        body_h,
                    );
                }
            });
            return;
        }

        // Plaza / MyPosts / Drafts list + reader
        let q = self.community.global_search.trim().to_lowercase();
        let my_uid = self.identity.user_id.clone();
        let cat_flt = self.community.blog_category_filter;
        let posts: Vec<BlogPost> = self
            .community
            .posts
            .iter()
            .filter(|post| match self.community.blog_sub_tab {
                BlogSubTab::Plaza => {
                    post.visibility != "draft"
                        && match cat_flt {
                            BlogCategoryFilter::All => true,
                            BlogCategoryFilter::Reading => post.category == "reading",
                            BlogCategoryFilter::Help => post.category == "help",
                            BlogCategoryFilter::Urgent => post.category == "urgent",
                            BlogCategoryFilter::Normal => post.category == "normal",
                        }
                }
                BlogSubTab::MyPosts => post.author_id == my_uid && post.visibility != "draft",
                BlogSubTab::Drafts => post.author_id == my_uid && post.visibility == "draft",
                BlogSubTab::Compose => false,
            })
            .filter(|post| {
                q.is_empty()
                    || post.title.to_lowercase().contains(&q)
                    || post.tags.to_lowercase().contains(&q)
                    || post.author_name.to_lowercase().contains(&q)
                    || post.author_university.to_lowercase().contains(&q)
            })
            .cloned()
            .collect();

        let active_post = self
            .community
            .selected_post_id
            .as_deref()
            .and_then(|id| posts.iter().find(|x| x.id == id))
            .cloned();
        if active_post.is_none() && self.community.selected_post_id.is_some() {
            self.community.selected_post_id = None;
            self.community.comments.clear();
        }

        let total_w = ui.available_width();
        let avail_h = ui.available_height();
        let left_w = self
            .community
            .blog_list_width
            .clamp(185.0, (total_w * 0.5).max(220.0));
        let right_w = (total_w - left_w - 20.0).max(240.0);

        ui.horizontal_top(|ui| {
            // Left: article cards
            ui.allocate_ui(egui::vec2(left_w, avail_h), |ui| {
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("community_blog_list")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                if posts.is_empty() {
                                    ui.add_space(28.0);
                                    ui.weak("暂无内容");
                                }
                                for post in &posts {
                                    let sel = self.community.selected_post_id.as_deref()
                                        == Some(&post.id);
                                    let resp = ui
                                        .scope_builder(
                                            egui::UiBuilder::new().sense(egui::Sense::click()),
                                            |ui| {
                                                egui::Frame::NONE
                                                    .fill(if sel {
                                                        p.primary_tint
                                                    } else {
                                                        p.surface_input
                                                    })
                                                    .stroke(egui::Stroke::new(
                                                        1.0_f32,
                                                        if sel {
                                                            p.primary
                                                        } else {
                                                            p.hairline_soft
                                                        },
                                                    ))
                                                    .corner_radius(egui::CornerRadius::same(
                                                        RADIUS_MD,
                                                    ))
                                                    .inner_margin(egui::Margin::symmetric(12, 10))
                                                    .show(ui, |ui| {
                                                        ui.set_width(ui.available_width());
                                                        ui.vertical(|ui| {
                                                            crate::theme::row_centered(
                                                                ui,
                                                                22.0,
                                                                |ui| {
                                                                    paint_blog_category_pill(
                                                                        ui,
                                                                        p,
                                                                        &post.category,
                                                                        post.expires_at.as_deref(),
                                                                    );
                                                                    ui.add(
                                                                        egui::Label::new(
                                                                            egui::RichText::new(
                                                                                &post.title,
                                                                            )
                                                                            .size(TEXT_BASE)
                                                                            .strong()
                                                                            .color(p.ink),
                                                                        )
                                                                        .truncate(),
                                                                    );
                                                                },
                                                            );
                                                            if !post.summary.is_empty() {
                                                                ui.add(
                                                                    egui::Label::new(
                                                                        egui::RichText::new(
                                                                            &post.summary,
                                                                        )
                                                                        .size(TEXT_XS)
                                                                        .color(p.muted),
                                                                    )
                                                                    .truncate(),
                                                                );
                                                            }
                                                            ui.add_space(4.0);
                                                            crate::theme::row_centered(
                                                                ui,
                                                                18.0,
                                                                |ui| {
                                                                    ui.label(
                                                                        egui::RichText::new(
                                                                            &post.author_name,
                                                                        )
                                                                        .size(TEXT_XS)
                                                                        .color(p.muted),
                                                                    );
                                                                    crate::theme::paint_role_badge(
                                                                        ui,
                                                                        p,
                                                                        &post.author_role,
                                                                    );
                                                                    let (hr, _) = ui
                                                                        .allocate_exact_size(
                                                                            egui::vec2(12.0, 12.0),
                                                                            egui::Sense::hover(),
                                                                        );
                                                                    paint_icon(
                                                                        ui.painter(),
                                                                        hr,
                                                                        Icon::Heart,
                                                                        if post.liked_by_me {
                                                                            p.error
                                                                        } else {
                                                                            p.muted_soft
                                                                        },
                                                                    );
                                                                    ui.label(
                                                                        egui::RichText::new(
                                                                            post.likes_count
                                                                                .to_string(),
                                                                        )
                                                                        .size(TEXT_XS)
                                                                        .color(p.muted_soft),
                                                                    );
                                                                    let (cr, _) = ui
                                                                        .allocate_exact_size(
                                                                            egui::vec2(12.0, 12.0),
                                                                            egui::Sense::hover(),
                                                                        );
                                                                    paint_icon(
                                                                        ui.painter(),
                                                                        cr,
                                                                        Icon::MessageSquare,
                                                                        p.muted_soft,
                                                                    );
                                                                    ui.label(
                                                                        egui::RichText::new(
                                                                            post.comment_count
                                                                                .to_string(),
                                                                        )
                                                                        .size(TEXT_XS)
                                                                        .color(p.muted_soft),
                                                                    );
                                                                },
                                                            );
                                                        });
                                                    });
                                            },
                                        )
                                        .response;
                                    if resp.clicked() {
                                        let uid = self.identity.user_id.clone();
                                        self.community.selected_post_id = Some(post.id.clone());
                                        self.community.load_post_comments(&post.id, &uid);
                                        self.community.record_history(
                                            "blog",
                                            &post.id,
                                            &post.title,
                                            &uid,
                                        );
                                    }
                                    ui.add_space(6.0);
                                }
                            });
                        });
                });
            });

            // Draggable vertical splitter (Image #14)
            let sp = crate::theme::vertical_splitter(
                ui,
                "blog_list_vsplit",
                p,
                &mut self.community.blog_list_width,
                185.0,
                (total_w * 0.52).max(220.0),
                avail_h,
            );
            if sp.drag_stopped() {
                self.community.save_layout_prefs();
            }
            ui.add_space(6.0);

            // Right: Article reader + inline images/GIFs + rich media comments
            ui.allocate_ui(egui::vec2(right_w, avail_h), |ui| {
                ui.vertical(|ui| {
                    let Some(post) = active_post else {
                        ui.add_space(48.0);
                        ui.weak(if posts.is_empty() {
                            "当前分组暂无文章"
                        } else {
                            "从左侧选择一篇文章"
                        });
                        return;
                    };
                    self.community.switch_blog(&self.identity.user_id,&post.id,post.version);
                    let is_author = post.author_id == self.identity.user_id;

                    if !self.community.blog_comments_collapsed {
                        egui::TopBottomPanel::bottom(egui::Id::new(("blog_comment_composer", &post.id)))
                            .resizable(false)
                            .show_separator_line(false)
                            .frame(
                                egui::Frame::NONE
                                    .fill(egui::Color32::TRANSPARENT)
                                    .inner_margin(egui::Margin { left: 0, right: 0, top: 6, bottom: 0 }),
                            )
                            .show_inside(ui, |ui| {
                                self.blog_comment_composer(ui, p, is_zh, &post);
                            });
                    }

                    egui::ScrollArea::vertical()
                        .id_salt(("blog_reader_scroll", &post.id))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width());
                                crate::theme::row_centered(ui, 30.0, |ui| {
                                    paint_blog_category_pill(
                                        ui,
                                        p,
                                        &post.category,
                                        post.expires_at.as_deref(),
                                    );
                                    ui.label(
                                        egui::RichText::new(&post.title)
                                            .size(20.0)
                                            .strong()
                                            .color(p.ink),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if compact_button(ui, p, if is_zh { "导出" } else { "Export" })
                                                .on_hover_text(if is_zh {
                                                    "导出评论（仅内容，不包含用户信息）"
                                                } else {
                                                    "Export comments (content only, no user info)"
                                                })
                                                .clicked()
                                            {
                                                self.community.begin_blog_comment_export(
                                                    &post.id,
                                                    &post.title,
                                                );
                                            }
                                            if let Err(e)=crate::markdown_editor::export_button(ui,p,&self.data_dir,&post.content_md,true){self.community.set_feedback(false,e);}
                                            if compact_button(ui, p, if is_zh { "独立窗口" } else { "Pop out" }).clicked()
                                                && !self
                                                    .community
                                                    .detached_post_ids
                                                    .contains(&post.id)
                                            {
                                                self.community
                                                    .detached_post_ids
                                                    .push(post.id.clone());
                                            }
                                            if is_author {
                                                if icon_button(
                                                    ui,
                                                    Icon::Trash,
                                                    p.error,
                                                    p.error_tint,
                                                    None,
                                                    26.0,
                                                )
                                                .on_hover_text("删除博客")
                                                .clicked()
                                                {
                                                    let uid = self.identity.user_id.clone();
                                                    self.community.delete_post(&post.id, &uid);
                                                }
                                                if icon_button(
                                                    ui,
                                                    Icon::Edit,
                                                    p.muted,
                                                    p.surface_card,
                                                    None,
                                                    26.0,
                                                )
                                                .on_hover_text("编辑博客")
                                                .clicked()
                                                {
                                                    self.community.begin_edit_post(&post);
                                                }
                                            }
                                        },
                                    );
                                });
                                ui.add_space(4.0);
                                crate::theme::row_centered(ui, 22.0, |ui| {
                                    if ui
                                        .link(
                                            egui::RichText::new(&post.author_name)
                                                .size(TEXT_SM)
                                                .strong()
                                                .color(p.ink),
                                        )
                                        .clicked()
                                    {
                                        let my_uid = self.identity.user_id.clone();
                                        let my_name = self.identity.user_name.clone();
                                        self.community.open_user_profile_window(
                                            Some(post.author_id.clone()),
                                            &post.author_name,
                                            &my_uid,
                                            &my_name,
                                        );
                                    }
                                    crate::theme::paint_role_badge(ui, p, &post.author_role);
                                    if !post.author_university.is_empty() {
                                        let ucol = if post.author_edu_verified {
                                            p.primary
                                        } else if post.author_endorsed {
                                            p.accent_teal
                                        } else {
                                            p.muted_soft
                                        };
                                        ui.label(
                                            egui::RichText::new(&post.author_university)
                                                .size(TEXT_XS)
                                                .color(ucol),
                                        );
                                    }
                                    ui.label(
                                        egui::RichText::new(format_short_time(&post.created_at))
                                            .size(TEXT_XS)
                                            .color(p.muted_soft),
                                    );
                                    if !post.tags.is_empty() {
                                        for t in post
                                            .tags
                                            .split([',', '，'])
                                            .filter(|s| !s.trim().is_empty())
                                        {
                                            ui.label(
                                                egui::RichText::new(format!("#{}", t.trim()))
                                                    .size(TEXT_XS)
                                                    .color(p.primary),
                                            );
                                        }
                                    }
                                });

                                if let Some(ref_pid) =
                                    post.pool_id.as_deref().filter(|s| !s.trim().is_empty())
                                {
                                    if let Some(linked_pool) =
                                        self.community.pools.iter().find(|pl| pl.id == ref_pid)
                                    {
                                        ui.add_space(6.0);
                                        let path_part = if post.folder_name.is_empty() {
                                            linked_pool.title.clone()
                                        } else {
                                            format!("{} / {}", linked_pool.title, post.folder_name)
                                        };
                                        let label = if post.ref_paper_title.is_empty() {
                                            format!("# 关联文库：{path_part}")
                                        } else {
                                            format!(
                                                "# 关联文献：{path_part} · {}",
                                                trunc_chars(&post.ref_paper_title, 28)
                                            )
                                        };
                                        if compact_button(ui, p, &label).clicked() {
                                            let uid = self.identity.user_id.clone();
                                            self.community.tab = CommunityTab::Pools;
                                            self.community.selected_pool_id =
                                                Some(ref_pid.to_owned());
                                            self.community
                                                .expanded_pool_ids
                                                .insert(ref_pid.to_owned());
                                            self.community.selected_pool_folder_id =
                                                post.folder_id.clone();
                                            self.community.load_pool_folders(ref_pid);
                                            self.community.load_pool_papers(ref_pid);
                                            self.community.load_pool_comments(ref_pid, &uid);
                                            self.community.sync_open_comments_for_pool(ref_pid, &uid);
                                        }
                                    }
                                }

                                ui.add_space(14.0);

                                if post.is_markdown {
                                    crate::theme::render_markdown_rich(
                                        ctx,
                                        ui,
                                        p,
                                        &post.content_md,
                                        Some(&mut self.community.media_cache),
                                    );
                                } else {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&post.content_md)
                                                .size(TEXT_BASE)
                                                .color(p.body),
                                        )
                                        .wrap(),
                                    );
                                }

                                if !post.attachments.trim().is_empty() {
                                    ui.add_space(10.0);
                                    let mut doc_atts = Vec::new();
                                    for att in post.attachments.lines().filter(|s| !s.is_empty()) {
                                        if is_image_attachment(att) {
                                            let max_w = ui.available_width().clamp(160.0, 540.0);
                                            self.community.media_cache.paint_media(
                                                ctx, ui, att, max_w, 340.0,
                                            );
                                            ui.add_space(6.0);
                                        } else {
                                            doc_atts.push(att.to_owned());
                                        }
                                    }
                                    if !doc_atts.is_empty() {
                                        ui.horizontal_wrapped(|ui| {
                                            for att in doc_atts {
                                                let raw_name = Path::new(&att)
                                                    .file_name()
                                                    .and_then(|s| s.to_str())
                                                    .unwrap_or(&att);
                                                let name = crate::theme::clean_attachment_display_name(raw_name);
                                                let btn = compact_button(ui, p, &name)
                                                    .on_hover_text("单击打开 · 右键下载或复制");
                                                if btn.clicked() {
                                                    let _ = open::that(&att);
                                                }
                                                btn.context_menu(|ui| {
                                                    crate::theme::apply_context_menu_style(ui, p);
                                                    if crate::theme::ctx_menu_item(ui, p, "打开文件", None, true).clicked() {
                                                        let _ = open::that(&att);
                                                        ui.close_menu();
                                                    }
                                                    if crate::theme::ctx_menu_item(ui, p, "下载（另存为）", None, true).clicked() {
                                                        if let Some(dest) = rfd::FileDialog::new()
                                                            .set_file_name(&name)
                                                            .save_file()
                                                        {
                                                            let _ = std::fs::copy(&att, &dest);
                                                        }
                                                        ui.close_menu();
                                                    }
                                                    if crate::theme::ctx_menu_item(ui, p, "复制文件名", None, true).clicked() {
                                                        ui.ctx().copy_text(name.clone());
                                                        ui.close_menu();
                                                    }
                                                });
                                            }
                                        });
                                    }
                                }

                                // Bottom icon action bar (unified aligned pills + collapsible comments)
                                ui.add_space(16.0);
                                crate::theme::row_centered(ui, 30.0, |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if icon_button(
                                        ui,
                                        Icon::Heart,
                                        if post.liked_by_me { p.error } else { p.muted },
                                        p.surface_card,
                                        post.liked_by_me.then_some(p.error_tint),
                                        28.0,
                                    )
                                    .on_hover_text("点赞")
                                    .clicked()
                                    {
                                        let uid = self.identity.user_id.clone();
                                        let uname = self.identity.user_name.clone();
                                        self.community.toggle_like(&post.id, &uid, &uname);
                                    }
                                    ui.label(
                                        egui::RichText::new(post.likes_count.to_string())
                                            .size(TEXT_SM)
                                            .color(if post.liked_by_me { p.error } else { p.muted }),
                                    );
                                    ui.add_space(8.0);
                                    if icon_button(
                                        ui,
                                        Icon::Star,
                                        if post.bookmarked_by_me {
                                            p.warning
                                        } else {
                                            p.muted
                                        },
                                        p.surface_card,
                                        post.bookmarked_by_me.then_some(p.warning_tint),
                                        28.0,
                                    )
                                    .on_hover_text(if post.bookmarked_by_me {
                                        "取消收藏"
                                    } else {
                                        "收藏"
                                    })
                                    .clicked()
                                    {
                                        let uid = self.identity.user_id.clone();
                                        self.community.toggle_bookmark(&post.id, &uid);
                                    }
                                    ui.add_space(8.0);
                                    let comments_open = !self.community.blog_comments_collapsed;
                                    if crate::icons::icon_button_state(
                                        ui,
                                        p,
                                        Icon::MessageSquare,
                                        comments_open,
                                        28.0,
                                    )
                                    .on_hover_text(if comments_open {
                                        "收起评论区"
                                    } else {
                                        "展开评论区"
                                    })
                                    .clicked()
                                    {
                                        self.community.blog_comments_collapsed =
                                            !self.community.blog_comments_collapsed;
                                    }
                                });

                                if !self.community.blog_comments_collapsed {
                                ui.add_space(12.0);

                                // Rich Media Comments
                                for c in self.community.comments.clone() {
                                    let is_reply = c.parent_comment_id.is_some();
                                    let can_del =
                                        c.author_id == self.identity.user_id || is_author;
                                    // Breathing pulse highlight when jumping from "回复我的" notification
                                    let pulse_alpha = self
                                        .community
                                        .highlight_reply_match
                                        .as_ref()
                                        .and_then(|(from, snippet, started)| {
                                            let elapsed = started.elapsed().as_secs_f32();
                                            if elapsed > 2.4 {
                                                return None;
                                            }
                                            let content_match = snippet.is_empty()
                                                || c.content == *snippet
                                                || snippet.starts_with(&c.content);
                                            if &c.author_name == from && content_match {
                                                ctx.request_repaint();
                                                let wave = ((elapsed * 6.0).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                                                Some((elapsed < 0.25, wave))
                                            } else {
                                                None
                                            }
                                        });
                                    let card_fill = if let Some((_, wave)) = pulse_alpha {
                                        egui::Color32::from_rgba_unmultiplied(
                                            p.primary.r(),
                                            p.primary.g(),
                                            p.primary.b(),
                                            (28.0 + wave * 42.0) as u8,
                                        )
                                    } else {
                                        p.surface_input
                                    };
                                    let card_stroke = if let Some((_, wave)) = pulse_alpha {
                                        egui::Stroke::new(1.5 + wave * 1.0, p.primary)
                                    } else {
                                        egui::Stroke::new(1.0_f32, p.hairline_soft)
                                    };
                                    ui.horizontal_top(|ui| {
                                        if is_reply {
                                            ui.add_space(20.0);
                                        }
                                        let card = ui
                                            .scope_builder(
                                                egui::UiBuilder::new().sense(egui::Sense::click()),
                                                |ui| {
                                                    egui::Frame::NONE
                                                        .fill(card_fill)
                                                        .stroke(card_stroke)
                                                        .corner_radius(egui::CornerRadius::same(
                                                            RADIUS_MD,
                                                        ))
                                                        .inner_margin(egui::Margin::symmetric(
                                                            12, 8,
                                                        ))
                                                        .show(ui, |ui| {
                                                            ui.set_width(ui.available_width());
                                                            ui.vertical(|ui| {
                                                                crate::theme::row_centered(
                                                                    ui,
                                                                    20.0,
                                                                    |ui| {
                                                                        if ui
                                                                            .link(
                                                                                egui::RichText::new(
                                                                                    &c.author_name,
                                                                                )
                                                                                .size(TEXT_SM)
                                                                                .strong()
                                                                                .color(p.ink),
                                                                            )
                                                                            .clicked()
                                                                        {
                                                                            let my_uid = self
                                                                                .identity
                                                                                .user_id
                                                                                .clone();
                                                                            let my_name = self
                                                                                .identity
                                                                                .user_name
                                                                                .clone();
                                                                            self.community
                                                                                .open_user_profile_window(
                                                                                    Some(
                                                                                        c.author_id
                                                                                            .clone(),
                                                                                    ),
                                                                                    &c.author_name,
                                                                                    &my_uid,
                                                                                    &my_name,
                                                                                );
                                                                        }
                                                                        crate::theme::paint_role_badge(
                                                                            ui,
                                                                            p,
                                                                            &c.author_role,
                                                                        );
                                                                        if !c
                                                                            .author_university
                                                                            .is_empty()
                                                                        {
                                                                            let ucol =
                                                                                if c.author_edu_verified {
                                                                                    p.primary
                                                                                } else {
                                                                                    p.muted_soft
                                                                                };
                                                                            ui.label(
                                                                                egui::RichText::new(
                                                                                    &c.author_university,
                                                                                )
                                                                                .size(TEXT_XS)
                                                                                .color(ucol),
                                                                            );
                                                                        }
                                                                        ui.label(
                                                                            egui::RichText::new(
                                                                                format_short_time(
                                                                                    &c.created_at,
                                                                                ),
                                                                            )
                                                                            .size(10.0)
                                                                            .color(p.muted_soft),
                                                                        );
                                                                    },
                                                                );
                                                                if !c.content.is_empty() {
                                                                    ui.add_space(4.0);
                                                                    ui.add(
                                                                        egui::Label::new(
                                                                            egui::RichText::new(
                                                                                &c.content,
                                                                            )
                                                                            .size(TEXT_SM)
                                                                            .color(p.body),
                                                                        )
                                                                        .wrap(),
                                                                    );
                                                                }
                                                                for mp in &c.media_paths {
                                                                    ui.add_space(4.0);
                                                                    self.community
                                                                        .media_cache
                                                                        .paint_media(
                                                                            ctx, ui, mp, 220.0,
                                                                            160.0,
                                                                        );
                                                                }
                                                                ui.add_space(4.0);
                                                                crate::theme::row_centered(
                                                                    ui,
                                                                    22.0,
                                                                    |ui| {
                                                                        if icon_button(
                                                                            ui,
                                                                            Icon::Heart,
                                                                            if c.liked_by_me {
                                                                                p.error
                                                                            } else {
                                                                                p.muted_soft
                                                                            },
                                                                            p.surface_card,
                                                                            None,
                                                                            20.0,
                                                                        )
                                                                        .on_hover_text("赞评论")
                                                                        .clicked()
                                                                        {
                                                                            let uid = self
                                                                                .identity
                                                                                .user_id
                                                                                .clone();
                                                                            let uname = self
                                                                                .identity
                                                                                .user_name
                                                                                .clone();
                                                                            self.community
                                                                                .toggle_comment_like(
                                                                                    &c.id,
                                                                                    &c.author_name,
                                                                                    &uid,
                                                                                    &uname,
                                                                                    Some(&post.id),
                                                                                    None,
                                                                                );
                                                                        }
                                                                        if c.likes_count > 0 {
                                                                            ui.label(
                                                                                egui::RichText::new(
                                                                                    c.likes_count
                                                                                        .to_string(
                                                                                        ),
                                                                                )
                                                                                .size(TEXT_XS)
                                                                                .color(p.muted_soft),
                                                                            );
                                                                        }
                                                                        ui.add_space(8.0);
                                                                        if ui
                                                                            .link(
                                                                                egui::RichText::new(
                                                                                    "回复",
                                                                                )
                                                                                .size(TEXT_XS)
                                                                                .color(p.muted),
                                                                            )
                                                                            .clicked()
                                                                        {
                                                                            self.community
                                                                                .reply_to_comment_id =
                                                                                Some(c.id.clone());
                                                                            self.community
                                                                                .reply_to_author =
                                                                                Some(
                                                                                    c.author_name
                                                                                        .clone(),
                                                                                );
                                                                            self.community
                                                                                .focus_comment_input =
                                                                                true;
                                                                        }
                                                                        if can_del {
                                                                            ui.add_space(8.0);
                                                                            if ui
                                                                                .link(
                                                                                    egui::RichText::new(
                                                                                        if is_zh { "删除" } else { "Delete" },
                                                                                    )
                                                                                    .size(TEXT_XS)
                                                                                    .color(p.error),
                                                                                )
                                                                                .clicked()
                                                                            {
                                                                                let uid = self.identity.user_id.clone();
                                                                                self.community.delete_blog_comment(&c.id, &uid);
                                                                            }
                                                                        }
                                                                    },
                                                                );
                                                            });
                                                        });
                                                },
                                            )
                                            .response;
                                        if pulse_alpha.is_some_and(|(scroll_now, _)| scroll_now) {
                                            ui.scroll_to_rect(card.rect, Some(egui::Align::Center));
                                        }
                                        card.context_menu(|ui| {
                                            crate::theme::apply_context_menu_style(ui, p);
                                            if crate::theme::ctx_menu_item(
                                                ui,
                                                p,
                                                "复制评论",
                                                None,
                                                !c.content.is_empty(),
                                            )
                                            .clicked()
                                            {
                                                ctx.copy_text(c.content.clone());
                                                self.community.set_feedback(true, "已复制评论");
                                                ui.close_menu();
                                            }
                                            if crate::theme::ctx_menu_item(
                                                ui, p, "回复", None, true,
                                            )
                                            .clicked()
                                            {
                                                self.community.reply_to_comment_id =
                                                    Some(c.id.clone());
                                                self.community.reply_to_author =
                                                    Some(c.author_name.clone());
                                                self.community.focus_comment_input = true;
                                                ui.close_menu();
                                            }
                                            if can_del {
                                                crate::theme::ctx_menu_sep(ui, p);
                                                if crate::theme::ctx_menu_danger(
                                                    ui, p, "删除评论", None,
                                                )
                                                .clicked()
                                                {
                                                    let uid = self.identity.user_id.clone();
                                                    self.community.delete_blog_comment(&c.id, &uid);
                                                    ui.close_menu();
                                                }
                                            }
                                        });
                                    });
                                    ui.add_space(6.0);
                                }

                                }
                            });
                        });
                });
            });
        });
    }


    fn blog_comment_composer(
        &mut self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        is_zh: bool,
        post: &BlogPost,
    ) {
        // Rich Comment Composer (Upgraded Categorized Emoji + Color Stickers + Image/GIF)
        ui.add_space(8.0);
        if let Some(target_author) = self.community.reply_to_author.clone() {
            crate::theme::row_centered(ui, 22.0, |ui| {
                ui.colored_label(
                    p.primary,
                    format!("回复 @{target_author}"),
                );
                if ui.small_button("×").clicked() {
                    self.community.reply_to_comment_id = None;
                    self.community.reply_to_author = None;
                }
            });
        }
        self.community.switch_blog(&self.identity.user_id,&post.id,post.version);
        let mention_users = self.community.followed_users();
        let _ = super::mention_suggestions(
            ui,
            &mention_users,
            &mut self.community.new_comment_draft,
            p,
            is_zh,
            ("blog_mention_picker", &post.id),
        );
        attachment_previews(
            ui,
            &mut self.community.media_cache,
            &mut self.community.new_comment_media,
            ("blog_comment_previews", &post.id),
        );
        let media_dir = self.community.media_dir();
        let resp = crate::theme::row_centered(ui, 44.0, |ui| {
            let total_w = ui.available_width();
            let right_w = 72.0;
            let input_w = (total_w - right_w).max(80.0);
            let (resp, ctrl_enter) = ui
                .allocate_ui(egui::vec2(input_w, 42.0), |ui| {
                    ui.set_max_width(input_w);
                    attachment_input_with_ctrl_enter(
                        ui,
                        egui::TextEdit::multiline(&mut self.community.new_comment_draft)
                            .margin(egui::Margin::symmetric(10, 6))
                            .desired_rows(2)
                            .desired_width(input_w - 4.0),
                        ("blog_comment_input", &self.community.blog_key),
                        &media_dir,
                        &mut self.community.new_comment_media,
                    )
                })
                .inner;
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let send_clicked = icon_button(
                        ui,
                        Icon::Send,
                        p.on_primary,
                        p.primary_hover,
                        Some(p.primary),
                        26.0,
                    )
                    .on_hover_text(if is_zh {
                        "发送留言 (Ctrl+Enter)"
                    } else {
                        "Send comment (Ctrl+Enter)"
                    })
                    .clicked();
                    if send_clicked || ctrl_enter {
                        let uid = self.identity.user_id.clone();
                        let uname = self.identity.user_name.clone();
                        self.community.post_comment(&post.id, &uid, &uname);
                    }
                    if icon_button(
                        ui,
                        Icon::Image,
                        p.muted,
                        p.surface_card,
                        None,
                        26.0,
                    )
                    .on_hover_text(if is_zh {
                        "添加图片 / GIF（支持 Ctrl+V 粘贴或拖拽）"
                    } else {
                        "Add image / GIF"
                    })
                    .clicked()
                    {
                        let uid = self.identity.user_id.clone();
                        self.community
                            .start_file_pick(&uid, FilePickTarget::BlogCommentMedia(self.community.blog_key.clone()));
                    }
                },
            );
            resp
        });
        if self.community.focus_comment_input {
            resp.request_focus();
            self.community.focus_comment_input = false;
        }
    }

    fn community_smtp_settings_view(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(RADIUS_LG))
            .inner_margin(egui::Margin::symmetric(18, 16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("SMTP 发信服务器（用于真实发送 .edu.cn 验证码）")
                            .size(TEXT_MD)
                            .strong()
                            .color(p.ink),
                    );
                    ui.add_space(10.0);
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        crate::theme::field_label(ui, p, "SMTP 主机", true);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.community.smtp_host)
                                .desired_width(220.0),
                        );
                        crate::theme::field_label(ui, p, "端口", true);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.community.smtp_port)
                                .desired_width(70.0),
                        );
                    });
                    ui.add_space(8.0);
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        crate::theme::field_label(ui, p, "发信账号", true);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.community.smtp_user)
                                .desired_width(220.0),
                        );
                        crate::theme::field_label(ui, p, "授权码", true);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.community.smtp_pass)
                                .password(true)
                                .desired_width(160.0),
                        );
                    });
                });
            });
    }

    /// Shared University Verification view (used inside both Community Settings Modal and Main Window Settings).
    /// Enforces locked protection once verified — changing or unbinding requires explicit confirmation!
    pub(super) fn community_verification_view(
        &mut self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        is_zh: bool,
    ) {
        let _ = is_zh;
        let is_dev_account = self.community.is_dev_admin;
        let is_dev_admin = self.community.dev_admin_active();
        let is_verified =
            self.community.profile.edu_verified || self.community.profile.endorsed;
        let locked = self.community.is_verified_locked();

        ui.vertical(|ui| {
            // Developer Mode secondary-password gate (prevents accidental privileged actions on shared/public PCs)
            if is_dev_account {
                egui::Frame::NONE
                    .fill(p.surface_input)
                    .stroke(egui::Stroke::new(1.0_f32, if is_dev_admin { p.primary } else { p.hairline }))
                    .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical(|ui| {
                            crate::theme::row_centered(ui, 28.0, |ui| {
                                ui.label(
                                    egui::RichText::new(if is_dev_admin {
                                        "开发者模式：已解锁"
                                    } else {
                                        "开发者模式：已锁定（需二次密码进入）"
                                    })
                                    .size(TEXT_SM)
                                    .strong()
                                    .color(if is_dev_admin { p.primary } else { p.ink }),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if is_dev_admin {
                                        if secondary_button(ui, p, "退出开发者模式").clicked() {
                                            self.community.dev_mode_unlocked = false;
                                            self.community.show_dev_mode_prompt = false;
                                        }
                                    } else if primary_button(ui, p, "进入开发者模式").clicked() {
                                        self.community.show_dev_mode_prompt = !self.community.show_dev_mode_prompt;
                                        self.community.dev_pin_draft.clear();
                                        self.community.dev_pin_confirm_draft.clear();
                                    }
                                });
                            });
                            if !is_dev_admin && self.community.show_dev_mode_prompt {
                                ui.add_space(6.0);
                                let first_setup = self.community.dev_pin_hash.is_empty();
                                crate::theme::row_centered(ui, 28.0, |ui| {
                                    crate::theme::field_label(
                                        ui,
                                        p,
                                        if first_setup { "设置二次密码" } else { "输入二次密码" },
                                        true,
                                    );
                                    let r1 = ui.add(
                                        egui::TextEdit::singleline(&mut self.community.dev_pin_draft)
                                            .password(true)
                                            .desired_width(150.0),
                                    );
                                    let mut enter = crate::theme::form_enter(ui, &r1);
                                    if first_setup {
                                        crate::theme::field_label(ui, p, "确认密码", true);
                                        let r2 = ui.add(
                                            egui::TextEdit::singleline(&mut self.community.dev_pin_confirm_draft)
                                                .password(true)
                                                .desired_width(150.0),
                                        );
                                        enter |= crate::theme::form_enter(ui, &r2);
                                    }
                                    if primary_button(ui, p, if first_setup { "设置并解锁" } else { "解锁" }).clicked() || enter {
                                        self.community.submit_dev_mode_pin();
                                    }
                                });
                            }
                            if is_dev_admin {
                                ui.add_space(6.0);
                                crate::theme::row_centered(ui, 28.0, |ui| {
                                    crate::theme::field_label(ui, p, "绑定高校", false);
                                    let r = ui.add(
                                        egui::TextEdit::singleline(
                                            &mut self.community.dev_bind_uni_draft,
                                        )
                                        .desired_width((ui.available_width() - 180.0).max(140.0)),
                                    );
                                    let enter = crate::theme::form_enter(ui, &r);
                                    if primary_button(ui, p, "加入并认证").clicked() || enter {
                                        self.community.request_verification("dev_bind");
                                    }
                                });
                            }
                        });
                    });
                ui.add_space(10.0);
            }
            // Locked Verified Identity Banner (Developer Admin / .edu.cn / Alumni Endorsed)
            if is_verified {
                egui::Frame::NONE
                    .fill(if is_dev_admin || self.community.profile.edu_verified {
                        p.success_tint
                    } else {
                        p.accent_teal_tint
                    })
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if is_dev_admin || self.community.profile.edu_verified {
                            p.success
                        } else {
                            p.accent_teal
                        },
                    ))
                    .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                    .inner_margin(egui::Margin::symmetric(16, 14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical(|ui| {
                            crate::theme::row_centered(ui, 26.0, |ui| {
                                let verified_uni = if self.community.profile.edu_verified
                                    && !self.community.profile.edu_university.is_empty()
                                {
                                    self.community.profile.edu_university.as_str()
                                } else if self.community.profile.endorsed
                                    && !self.community.profile.endorsed_university.is_empty()
                                {
                                    self.community.profile.endorsed_university.as_str()
                                } else {
                                    ""
                                };
                                ui.label(
                                    egui::RichText::new(if is_dev_admin {
                                        if verified_uni.is_empty() {
                                            "当前已认证：管理员认证（开发者权限）".to_owned()
                                        } else {
                                            format!("当前已认证：{verified_uni}（开发者权限）")
                                        }
                                    } else if self.community.profile.edu_verified {
                                        format!(
                                            "当前已认证：{}（.edu.cn 教育邮箱）",
                                            self.community.profile.edu_university
                                        )
                                    } else {
                                        format!(
                                            "当前已认证：{}（邀请码认证）",
                                            self.community.profile.endorsed_university
                                        )
                                    })
                                    .size(TEXT_MD)
                                    .strong()
                                    .color(p.ink),
                                );
                                if !is_dev_admin {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if locked {
                                                if secondary_button(ui, p, "更换认证 / 解除").clicked()
                                                {
                                                    self.community.confirm_unbind_verification = true;
                                                }
                                            } else if compact_button(ui, p, "取消变更").clicked() {
                                                self.community.verification_change_unlocked = false;
                                            }
                                        },
                                    );
                                }
                            });
                            ui.add_space(4.0);
                            let detail = if is_dev_admin {
                                "开发者特权账号 · 可签发跨校邀请码、审核游客认证申请".to_owned()
                            } else if self.community.profile.edu_verified {
                                format!(
                                    "已绑定邮箱：{} · 已解锁校内私密文库、邀请码签发与本校背景投票权限（已锁定，防止误覆盖）",
                                    mask_email(&self.community.profile.edu_email)
                                )
                            } else {
                                format!(
                                    "邀请人：{} · 已解锁本校背景投票与认证标识（已锁定，防止误覆盖）",
                                    self.community.profile.endorsed_by
                                )
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(detail).size(TEXT_XS).color(p.body),
                                )
                                .wrap(),
                            );
                            if self.community.confirm_unbind_verification {
                                ui.add_space(8.0);
                                crate::theme::row_centered(ui, 28.0, |ui| {
                                    ui.label(
                                        egui::RichText::new(
                                            "更换或解除高校认证后，原校内私密池权限将同步失效，确认继续？",
                                        )
                                        .size(TEXT_XS)
                                        .color(p.error),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if danger_button(ui, p, "直接解除认证").clicked() {
                                                self.community.request_verification("clear");
                                            }
                                            if primary_button(ui, p, "解锁更换认证").clicked() {
                                                self.community.verification_change_unlocked = true;
                                                self.community.confirm_unbind_verification = false;
                                            }
                                            if compact_button(ui, p, "取消").clicked() {
                                                self.community.confirm_unbind_verification = false;
                                            }
                                        },
                                    );
                                });
                            }
                        });
                    });
                ui.add_space(12.0);
            }

            // Channel 1: .edu.cn (shown when not yet verified OR explicitly unlocked for change)
            if !locked {
                egui::Frame::NONE
                    .fill(p.surface_input)
                    .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                    .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                    .inner_margin(egui::Margin::symmetric(16, 14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(".edu.cn 教育邮箱认证")
                                    .size(TEXT_MD)
                                    .strong()
                                    .color(p.ink),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(
                                    "输入国内高校 .edu.cn（或中科院 ucas.ac.cn）邮箱收取 6 位数字验证码。",
                                )
                                .size(TEXT_SM)
                                .color(p.muted),
                            );
                            ui.add_space(10.0);
                            crate::theme::row_centered(ui, 28.0, |ui| {
                                crate::theme::field_label(ui, p, "教育邮箱", true);
                                ui.add(
                                    egui::TextEdit::singleline(
                                        &mut self.community.edu_email_draft,
                                    )
                                    .desired_width(240.0),
                                );
                                if secondary_button(ui, p, "发送验证码").clicked() {
                                    self.community.request_verification("send");
                                }
                            });
                            if !self.community.edu_sent_hint.is_empty() {
                                ui.add_space(4.0);
                                ui.colored_label(p.primary, &self.community.edu_sent_hint);
                            }
                            ui.add_space(8.0);
                            crate::theme::row_centered(ui, 28.0, |ui| {
                                crate::theme::field_label(ui, p, "验证码", true);
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.community.edu_code_draft)
                                        .char_limit(6)
                                        .desired_width(140.0),
                                );
                                if primary_button(ui, p, "验证绑定").clicked() {
                                    self.community.request_verification("verify");
                                }
                            });
                        });
                    });
                ui.add_space(12.0);
            }

            // Channel 2: Invite Code (all verified users; recipient chooses any university)
            egui::Frame::NONE
                .fill(p.surface_input)
                .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                .inner_margin(egui::Margin::symmetric(16, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(if is_dev_admin {
                                "邀请码管理（开发者模式）"
                            } else {
                                "邀请码"
                            })
                            .size(TEXT_MD)
                            .strong()
                            .color(p.ink),
                        );
                        if !is_dev_admin && is_verified {
                            ui.weak(
                                "每个已认证用户同一时间可保留 1 个有效邀请码（12 小时有效），可邀请任意高校用户；对方兑换时填写自己的高校。",
                            );
                        }
                        if !locked {
                            ui.add_space(8.0);
                            crate::theme::row_centered(ui, 28.0, |ui| {
                                crate::theme::field_label(ui, p, "邀请码", true);
                                ui.add(
                                    egui::TextEdit::singleline(
                                        &mut self.community.endorse_redeem_draft,
                                    )
                                    .desired_width(170.0),
                                );
                                crate::theme::field_label(ui, p, "高校（通用码必填）", false);
                                ui.add(
                                    egui::TextEdit::singleline(
                                        &mut self.community.redeem_uni_draft,
                                    )
                                    .desired_width(150.0),
                                )
                                .on_hover_text("使用指定高校的邀请码时可留空；使用跨校通用码时必须填写目标高校");
                                if primary_button(ui, p, "兑换").clicked() {
                                    self.community.request_verification("redeem");
                                }
                            });
                        }
                        ui.add_space(8.0);
                        crate::theme::row_centered(ui, 28.0, |ui| {
                            if is_dev_admin {
                                // 开发者权限：可指定高校或留空生成跨校通用码，且可自定义次数并生成多个
                                ui.label("目标高校");
                                ui.add(
                                    egui::TextEdit::singleline(
                                        &mut self.community.endorse_target_uni_draft,
                                    )
                                    .desired_width(150.0),
                                )
                                .on_hover_text("留空表示不限高校（受邀者兑换时自选学校）");
                                ui.label("次数");
                                ui.add(
                                    egui::DragValue::new(&mut self.community.endorse_max_uses_draft)
                                        .range(1..=100),
                                );
                            }
                            let mut has_active_code = false;
                            for rec in &self.community.endorse_codes {
                                let expired = chrono::DateTime::parse_from_rfc3339(rec.expires_at.trim())
                                    .map(|dt| chrono::Utc::now() >= dt.with_timezone(&chrono::Utc))
                                    .or_else(|_| {
                                        chrono::DateTime::parse_from_rfc3339(rec.created_at.trim())
                                            .map(|dt| chrono::Utc::now() >= dt.with_timezone(&chrono::Utc) + chrono::Duration::hours(12))
                                    })
                                    .unwrap_or(false);
                                if rec.used_count == 0 && !rec.revoked && !expired {
                                    has_active_code = true;
                                }
                            }
                            let has_own_uni = (self.community.profile.edu_verified
                                && !self.community.profile.edu_university.trim().is_empty())
                                || (self.community.profile.endorsed
                                    && !self.community.profile.endorsed_university.trim().is_empty());
                            let can_issue = is_dev_admin || (has_own_uni && !has_active_code);
                            if primary_button_state(
                                ui,
                                p,
                                if is_dev_admin {
                                    "生成邀请码（开发者）"
                                } else {
                                    "生成邀请码（12 小时有效）"
                                },
                                can_issue,
                                Some(if !has_own_uni {
                                    if is_dev_account {
                                        "请先完成本校高校认证，或先解锁开发者模式"
                                    } else {
                                        "需先完成 .edu.cn 教育邮箱或本校认证"
                                    }
                                } else {
                                    "您当前已有 1 个有效邀请码，需等待 12 小时过期、收回或清空后才能重新生成"
                                }),
                                None,
                            )
                            .clicked()
                            {
                                self.community.request_verification("create");
                            }
                        });
                        if compact_button(ui,p,"刷新认证状态").clicked(){self.community.request_verification("status");}
                        if !self.community.endorse_codes.is_empty()
                            && danger_button(ui, p, "清空邀请码记录")
                                .on_hover_text("删除当前账号的全部邀请码记录；未使用的邀请码会立即失效")
                                .clicked()
                        {
                            self.community.request_verification("clear_codes");
                        }
                        if !self.community.endorse_codes.is_empty() {
                            ui.add_space(8.0);
                            for rec in self.community.endorse_codes.clone() {
                                let expires_dt = chrono::DateTime::parse_from_rfc3339(rec.expires_at.trim())
                                    .map(|dt| dt.with_timezone(&chrono::Utc))
                                    .or_else(|_| {
                                        chrono::DateTime::parse_from_rfc3339(rec.created_at.trim())
                                            .map(|dt| dt.with_timezone(&chrono::Utc) + chrono::Duration::hours(12))
                                    })
                                    .ok();
                                let expired = expires_dt.is_some_and(|dt| chrono::Utc::now() >= dt);
                                let used_up = rec.used_count >= rec.max_uses;
                                let inactive = rec.revoked || used_up || expired;
                                crate::theme::row_centered(ui, 26.0, |ui| {
                                    ui.label(
                                        egui::RichText::new(&rec.code)
                                            .monospace()
                                            .strong()
                                            .color(if inactive { p.muted_soft } else { p.primary }),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} · {}/{}",
                                            rec.university, rec.used_count, rec.max_uses
                                        ))
                                        .size(TEXT_XS)
                                        .color(p.muted),
                                    );
                                    if rec.revoked {
                                        crate::theme::status_pill(ui, "已收回", p.muted, p.surface_input, p.hairline_soft);
                                    } else if used_up {
                                        crate::theme::status_pill(ui, "已使用", p.muted, p.surface_input, p.hairline_soft);
                                    } else if expired {
                                        crate::theme::status_pill(ui, "已过期（自动收回）", p.muted, p.surface_input, p.hairline_soft);
                                    } else {
                                        if let Some(dt) = expires_dt {
                                            let rem = (dt - chrono::Utc::now()).num_minutes().max(1);
                                            let rem_txt = if rem >= 60 {
                                                format!("剩余 {}h{}m", rem / 60, rem % 60)
                                            } else {
                                                format!("剩余 {rem}m")
                                            };
                                            ui.label(egui::RichText::new(rem_txt).size(TEXT_XS).color(p.muted_soft));
                                        }
                                        if compact_button(ui, p, "复制").clicked() {
                                            ui.ctx().copy_text(rec.code.clone());
                                            self.community.set_feedback(true, "已复制邀请码");
                                        }
                                        if danger_button(ui, p, "收回").clicked() {
                                            self.community.request_verification(&format!("revoke:{}",rec.code));
                                        }
                                    }
                                });
                            }
                        }
                    });
                });

            // Channel 3: Unverified self-declared university (ONLY shown when NOT verified!)
            if !is_verified {
                ui.add_space(12.0);
                egui::Frame::NONE
                    .fill(p.surface_input)
                    .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                    .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                    .inner_margin(egui::Margin::symmetric(16, 14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new("游客模式 · 申请认证")
                                    .size(TEXT_MD)
                                    .strong()
                                    .color(p.ink),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(
                                    "当前处于游客模式，仅支持浏览公开文库与博客（不能评论、留言或发帖）。您可填写信息提交认证申请，由管理员（开发者）审核通过。",
                                )
                                .size(TEXT_SM)
                                .color(p.muted),
                            );
                            ui.add_space(8.0);
                            crate::theme::row_centered(ui, 28.0, |ui| {
                                crate::theme::field_label(ui, p, "申请高校", true);
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.community.apply_uni_draft)
                                        .desired_width(170.0),
                                );
                                crate::theme::field_label(ui, p, "说明", false);
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.community.apply_note_draft)
                                        .desired_width(160.0),
                                );
                                if self.community.verification_requests.iter().any(|r|r.status=="pending") {
                                    ui.weak("审核中");
                                } else if primary_button(ui, p, "申请认证").clicked() {
                                    self.community.request_verification("apply");
                                }
                            });
                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(6.0);
                            crate::theme::row_centered(ui, 28.0, |ui| {
                                crate::theme::field_label(ui, p, "高校", true);
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut self.community.self_uni_draft)
                                        .desired_width(210.0),
                                );
                                if te.changed() {
                                    self.community.show_school_popup = true;
                                }
                                crate::theme::field_label(ui, p, "校区", false);
                                ui.add(
                                    egui::TextEdit::singleline(
                                        &mut self.community.self_campus_draft,
                                    )
                                    .desired_width(130.0),
                                );
                            });
                            if self.community.show_school_popup
                                && !self.community.self_uni_draft.trim().is_empty()
                            {
                                let matches = search_cn_schools(&self.community.self_uni_draft, 8);
                                if !matches.is_empty()
                                    && !(matches.len() == 1
                                        && matches[0].0 == self.community.self_uni_draft.trim())
                                {
                                    ui.add_space(4.0);
                                    egui::Frame::NONE
                                        .fill(p.canvas)
                                        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                                        .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                                        .inner_margin(egui::Margin::symmetric(8, 6))
                                        .show(ui, |ui| {
                                            ui.set_width(340.0);
                                            ui.vertical(|ui| {
                                                for (name, city) in matches {
                                                    crate::theme::row_centered(ui, 24.0, |ui| {
                                                        if ui
                                                            .selectable_label(false, name)
                                                            .clicked()
                                                        {
                                                            self.community.self_uni_draft =
                                                                name.to_owned();
                                                            self.community.show_school_popup =
                                                                false;
                                                        }
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                ui.label(
                                                                    egui::RichText::new(city)
                                                                        .size(TEXT_XS)
                                                                        .color(p.muted_soft),
                                                                );
                                                            },
                                                        );
                                                    });
                                                }
                                            });
                                        });
                                }
                            }
                            ui.add_space(8.0);
                            crate::theme::row_centered(ui, 28.0, |ui| {
                                crate::theme::field_label(ui, p, "院系", false);
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.community.self_dept_draft)
                                        .desired_width(210.0),
                                );
                                if secondary_button(ui, p, "保存").clicked() {
                                    self.community.show_school_popup = false;
                                    let uid = self.identity.user_id.clone();
                                    self.community.save_self_affiliation(&uid);
                                }
                            });
                        });
                    });
            }

            // 开发者权限：管理员审核游客认证申请面板
            if is_dev_admin {
                ui.add_space(12.0);
                egui::Frame::NONE
                    .fill(p.surface_input)
                    .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                    .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                    .inner_margin(egui::Margin::symmetric(16, 14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new("游客认证申请审核（开发者权限）")
                                    .size(TEXT_MD)
                                    .strong()
                                    .color(p.ink),
                            );
                            ui.add_space(6.0);
                            let pending: Vec<_> = self
                                .community
                                .verification_requests
                                .iter()
                                .filter(|r| r.status == "pending")
                                .cloned()
                                .collect();
                            if pending.is_empty() {
                                ui.label(
                                    egui::RichText::new("暂无待审核的认证申请")
                                        .size(TEXT_SM)
                                        .color(p.muted),
                                );
                            } else {
                                for req in pending {
                                    crate::theme::row_centered(ui, 28.0, |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} · {}",
                                                req.user_name, req.university
                                            ))
                                            .size(TEXT_SM)
                                            .strong()
                                            .color(p.ink),
                                        );
                                        if !req.note.is_empty() {
                                            ui.label(
                                                egui::RichText::new(&req.note)
                                                    .size(TEXT_XS)
                                                    .color(p.muted),
                                            );
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if danger_button(ui, p, "驳回").clicked() {
                                                    self.community.request_verification(&format!("reject:{}",req.id));
                                                }
                                                if primary_button(ui, p, "通过").clicked() {
                                                    self.community.request_verification(&format!("approve:{}",req.id));
                                                }
                                            },
                                        );
                                    });
                                }
                            }
                        });
                    });
            }
        });
    }
}
