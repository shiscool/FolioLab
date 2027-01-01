//! GitHub + Weibo/Douyin inspired Academic Profile page, Universal Bookmarks view, and Browsing History view.
//! - Verification badge (`edu.cn 已认证` / `校友认证`) is revealed ONLY here and inside Settings.
//! - Ownership strictly matches by immutable `user_id` so renaming NEVER hides your own pools/blogs.
//! - Supports multi-tag Research Directions, split ORCID & Public Email, click-to-copy / Ctrl+click-to-open links,
//!   fixed 3-role icon selector (老师/学生/校友), GitHub profile + local README.md import,
//!   Word/Markdown cursor-aware README editor with inline image/GIF preview, and detached OS windows for other users.

use super::*;
use super::community_overlays::{full_uv, paint_initial, show_lightbox, PreviewTarget};
use crate::community::{
    paint_pool_emblem, pool_card_wallpaper, pool_image_wallpaper, FilePickTarget, LightboxTarget,
};
use crate::collab::community_proto::VerificationProfile;
use crate::community::{
    format_short_time, BlogSubTab, BookmarkFilter, CommunitySettingsTab, CommunityTab,
    MessageCategory, ProfileTab,
};

pub(super) fn github_avatar_url(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw).ok()?;
    if !matches!(url.host_str(), Some("github.com" | "www.github.com")) {
        return None;
    }
    let mut segments = url.path_segments()?.filter(|segment| !segment.is_empty());
    let user = segments.next()?;
    if segments.next().is_some() || !user.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return None;
    }
    Some(format!("https://github.com/{user}.png?size=512"))
}

fn profile_field(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    label: &str,
    required: bool,
    value: &mut String,
) {
    crate::theme::row_centered(ui, 28.0, |ui| {
        crate::theme::field_label_fixed(ui, p, 88.0, label, required);
        ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY));
    });
}

fn open_external_url(raw: &str) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    let url = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_owned()
    } else if trimmed.contains('@') && !trimmed.contains('/') {
        format!("mailto:{trimmed}")
    } else if trimmed
        .chars()
        .all(|c| c.is_ascii_digit() || c == '-' || c == 'X' || c == 'x')
        && trimmed.contains('-')
    {
        format!("https://orcid.org/{trimmed}")
    } else {
        format!("https://{trimmed}")
    };
    let _ = open::that(url);
}

fn parse_research_tags(raw: &str) -> Vec<String> {
    raw.split([',', '，', ';', '；'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_owned())
        .collect()
}

fn join_research_tags(tags: &[String]) -> String {
    tags.join(", ")
}

impl PaperApp {
    pub(super) fn community_profile_view(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        is_zh: bool,
    ) {
        let viewing = self.community.viewing_user_name.clone();
        self.draw_profile_content(ctx, ui, p, is_zh, None, viewing.as_deref(), false);
    }

    /// Best-effort public profile snapshot for another user from local community data.
    pub(super) fn profile_snapshot_for_target(
        &self,
        target_user_id: Option<&str>,
        display_name: &str,
    ) -> VerificationProfile {
        let mut pr = VerificationProfile::default();
        if let Some(post) = self.community.posts.iter().find(|x| {
            target_user_id == Some(x.author_id.as_str()) || x.author_name == display_name
        }) {
            pr.edu_verified = post.author_edu_verified;
            pr.endorsed = post.author_endorsed;
            pr.academic_role = post.author_role.clone();
            if post.author_edu_verified {
                pr.edu_university = post.author_university.clone();
            } else if post.author_endorsed {
                pr.endorsed_university = post.author_university.clone();
            } else {
                pr.self_university = post.author_university.clone();
            }
            return pr;
        }
        if let Some(pool) = self.community.pools.iter().find(|x| {
            target_user_id == Some(x.owner_id.as_str()) || x.owner_name == display_name
        }) {
            pr.edu_verified = pool.owner_edu_verified;
            if pool.owner_edu_verified {
                pr.edu_university = pool.university.clone();
            } else {
                pr.self_university = pool.university.clone();
            }
            pr.self_department = pool.department.clone();
            return pr;
        }
        if let Some((_, university, role)) = self
            .community
            .known_community_users()
            .into_iter()
            .find(|(name, _, _)| name == display_name)
        {
            pr.academic_role = role;
            if !university.is_empty() {
                pr.self_university = university;
            }
        }
        pr
    }

    /// Reusable GitHub-style Academic Profile body (used both in main Community Profile tab
    /// and inside standalone Detached Other-User Profile OS Windows).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_profile_content(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        is_zh: bool,
        target_user_id: Option<&str>,
        target_user_name: Option<&str>,
        detached_window: bool,
    ) {
        let my_uid = self.identity.user_id.clone();
        let is_self = if detached_window {
            target_user_id.is_some_and(|u| u == my_uid)
        } else {
            target_user_name.is_none_or(|n| n == self.identity.user_name)
                && target_user_id.is_none_or(|u| u == my_uid)
        };

        let display_name = if is_self && self.community.profile_preview_mode && !detached_window {
            let draft = self.community.nickname_draft.trim();
            if draft.is_empty() {
                self.identity.user_name.clone()
            } else {
                draft.to_owned()
            }
        } else if is_self {
            self.identity.user_name.clone()
        } else {
            target_user_name
                .map(str::to_owned)
                .unwrap_or_else(|| "学术用户".to_owned())
        };

        let match_uid: Option<String> = if is_self {
            Some(my_uid.clone())
        } else {
            target_user_id.map(str::to_owned)
        };

        // Build profile snapshot (live unsaved drafts when previewing own profile)
        let view_profile: VerificationProfile =
            if is_self && self.community.profile_preview_mode && !detached_window {
                let mut pr = self.community.profile.clone();
                pr.self_department = self.community.self_dept_draft.trim().to_owned();
                pr.self_campus = self.community.self_campus_draft.trim().to_owned();
                pr.academic_role = self.community.academic_role_draft.trim().to_owned();
                pr.lab_name = self.community.lab_name_draft.trim().to_owned();
                pr.location = self.community.location_draft.trim().to_owned();
                pr.website_url = self.community.website_url_draft.trim().to_owned();
                pr.github_url = self.community.github_url_draft.trim().to_owned();
                pr.scholar_url = self.community.scholar_url_draft.trim().to_owned();
                pr.orcid = self.community.orcid_draft.trim().to_owned();
                pr.public_email = self.community.public_email_draft.trim().to_owned();
                pr.bio = self.community.bio_draft.trim().to_owned();
                pr.research_interests = self.community.interests_draft.trim().to_owned();
                pr.profile_readme = self.community.profile_readme_draft.clone();
                pr
            } else if is_self {
                self.community.profile.clone()
            } else {
                self.profile_snapshot_for_target(
                    target_user_id.or(match_uid.as_deref()),
                    &display_name,
                )
            };

        let acting_as_visitor = !is_self || self.community.profile_preview_mode || detached_window;
        let scroll_id = if detached_window {
            egui::Id::new(("detached_profile_scroll", &display_name))
        } else {
            egui::Id::new("community_profile_scroll")
        };

        egui::ScrollArea::vertical()
            .id_salt(scroll_id)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    if is_self && self.community.profile_preview_mode && !detached_window {
                        egui::Frame::NONE
                            .fill(p.primary_tint)
                            .stroke(egui::Stroke::new(1.0_f32, p.primary))
                            .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                            .inner_margin(egui::Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                crate::theme::row_centered(ui, 26.0, |ui| {
                                    ui.label(
                                        egui::RichText::new("访客视角预览模式（含当前未保存草稿）")
                                            .size(TEXT_SM)
                                            .color(p.ink),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if primary_button(ui, p, "返回编辑").clicked() {
                                                self.community.profile_preview_mode = false;
                                                self.community.profile_tab = ProfileTab::Edit;
                                            }
                                        },
                                    );
                                });
                            });
                        ui.add_space(10.0);
                    }

                    // GitHub-inspired Academic Profile Banner Card
                    egui::Frame::NONE
                        .fill(p.sidebar)
                        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                        .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                        .inner_margin(egui::Margin::symmetric(20, 18))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical(|ui| {
                                crate::theme::row_centered(ui, 52.0, |ui| {
                                    let (av, response) = ui.allocate_exact_size(
                                        egui::vec2(48.0, 48.0), egui::Sense::click(),
                                    );
                                    let image_url = if is_self {
                                        None
                                    } else {
                                        github_avatar_url(&view_profile.github_url)
                                    };
                                    let texture = if is_self {
                                        self.ensure_avatar_texture(ctx);
                                        self.avatar_texture.as_ref().map(|tex| tex.id())
                                    } else {
                                        image_url.as_deref()
                                            .and_then(|url| self.community.media_cache.texture_and_size(ctx, url))
                                            .map(|(texture, _)| texture)
                                    };
                                    if let Some(texture) = texture {
                                        ui.painter().add(egui::epaint::RectShape::filled(
                                            av, egui::CornerRadius::same(24), egui::Color32::WHITE,
                                        ).with_texture(texture, full_uv()));
                                    } else {
                                        paint_initial(ui, av, &display_name, &self.identity.user_color);
                                    }
                                    if response.on_hover_text("点击查看大图").clicked() {
                                        show_lightbox(ctx, LightboxTarget::Avatar {
                                            display_name: display_name.clone(),
                                            role: view_profile.academic_role.clone(),
                                            university: view_profile.display_university().to_owned(),
                                            edu_verified: view_profile.edu_verified,
                                            endorsed: view_profile.endorsed,
                                            is_self,
                                            color_hex: self.identity.user_color.clone(),
                                            image_url,
                                        });
                                    }
                                    ui.add_space(8.0);
                                    let info_w = (ui.available_width() - 280.0).max(180.0);
                                    ui.allocate_ui(egui::vec2(info_w, 52.0), |ui| {
                                        ui.vertical(|ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    egui::RichText::new(&display_name)
                                                        .size(19.0)
                                                        .strong()
                                                        .color(p.ink),
                                                );
                                                // Distinct vector role icon (老师 / 学生 / 校友; hidden if unset)
                                                crate::theme::paint_role_badge(
                                                    ui,
                                                    p,
                                                    &view_profile.academic_role,
                                                );
                                                if is_self && self.community.is_dev_admin {
                                                    let label = if view_profile.self_university.is_empty() {
                                                        "管理员认证 · 已认证".to_owned()
                                                    } else {
                                                        format!("{} · 已认证", view_profile.self_university)
                                                    };
                                                    crate::theme::status_pill(
                                                        ui,
                                                        &label,
                                                        p.success,
                                                        p.success_tint,
                                                        p.success,
                                                    );
                                                } else if view_profile.edu_verified {
                                                    crate::theme::status_pill(
                                                        ui,
                                                        &format!(
                                                            "edu.cn 已认证 · {}",
                                                            view_profile.edu_university
                                                        ),
                                                        p.success,
                                                        p.success_tint,
                                                        p.success,
                                                    );
                                                } else if view_profile.endorsed {
                                                    crate::theme::status_pill(
                                                        ui,
                                                        &format!(
                                                            "校友认证 · {}",
                                                            view_profile.endorsed_university
                                                        ),
                                                        p.accent_teal,
                                                        p.accent_teal_tint,
                                                        p.accent_teal,
                                                    );
                                                } else if !view_profile.self_university.is_empty() {
                                                    crate::theme::status_pill(
                                                        ui,
                                                        &format!(
                                                            "{} · 未认证",
                                                            view_profile.self_university
                                                        ),
                                                        p.muted,
                                                        p.surface_card,
                                                        p.hairline,
                                                    );
                                                }
                                            });
                                            let sub: Vec<&str> = [
                                                view_profile.self_department.as_str(),
                                                view_profile.self_campus.as_str(),
                                                view_profile.lab_name.as_str(),
                                                view_profile.location.as_str(),
                                            ]
                                            .into_iter()
                                            .filter(|s| !s.trim().is_empty())
                                            .collect();
                                            if !sub.is_empty() {
                                                ui.label(
                                                    egui::RichText::new(sub.join(" · "))
                                                        .size(TEXT_XS)
                                                        .color(p.muted),
                                                );
                                            }
                                        });
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if !acting_as_visitor {
                                                if secondary_button(ui, p, "高校认证").clicked() {
                                                    self.community.settings_tab =
                                                        CommunitySettingsTab::Verification;
                                                    self.community.show_settings_modal = true;
                                                }
                                                if secondary_button(ui, p, "编辑资料与主页")
                                                    .clicked()
                                                {
                                                    self.community.nickname_draft =
                                                        self.identity.user_name.clone();
                                                    self.community.sync_profile_drafts_from_loaded();
                                                    self.community.readme_editor_state.reset(
                                                        &self.community.profile_readme_draft,
                                                    );
                                                    self.community.profile_tab = ProfileTab::Edit;
                                                }
                                                if compact_button(ui, p, "预览主页").clicked() {
                                                    self.community.nickname_draft =
                                                        self.identity.user_name.clone();
                                                    self.community.sync_profile_drafts_from_loaded();
                                                    self.community.profile_preview_mode = true;
                                                    self.community.profile_tab =
                                                        ProfileTab::Overview;
                                                }
                                            } else if !is_self {
                                                if primary_button(ui, p, "发私信").clicked() {
                                                    self.community.tab = CommunityTab::Messages;
                                                    self.community.msg_category =
                                                        MessageCategory::DirectMessages;
                                                    self.community.pin_dm_peer(&display_name);
                                                }
                                                if !detached_window
                                                    && secondary_button(ui, p, "返回我的主页")
                                                        .clicked()
                                                {
                                                    self.community.viewing_user_name = None;
                                                    self.community.profile_tab =
                                                        ProfileTab::Overview;
                                                }
                                            }
                                        },
                                    );
                                });

                                if !view_profile.bio.is_empty() {
                                    ui.add_space(8.0);
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&view_profile.bio)
                                                .size(TEXT_SM)
                                                .color(p.body),
                                        )
                                        .wrap(),
                                    );
                                }

                                // Multi-tag Research Interests + External links (Left-click = Copy, Ctrl+Click = Open, Hover = Full URL)
                                let interest_tags = parse_research_tags(&view_profile.research_interests);
                                let links: Vec<(&str, &str)> = [
                                    ("主页", view_profile.website_url.as_str()),
                                    ("GitHub", view_profile.github_url.as_str()),
                                    ("Scholar", view_profile.scholar_url.as_str()),
                                    ("ORCID", view_profile.orcid.as_str()),
                                    ("邮箱", view_profile.public_email.as_str()),
                                ]
                                .into_iter()
                                .filter(|(_, v)| !v.trim().is_empty())
                                .collect();

                                if !interest_tags.is_empty() || !links.is_empty() {
                                    ui.add_space(8.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                                        for kw in &interest_tags {
                                            egui::Frame::NONE
                                                .fill(p.primary_tint)
                                                .corner_radius(egui::CornerRadius::same(RADIUS_PILL))
                                                .inner_margin(egui::Margin::symmetric(10, 4))
                                                .show(ui, |ui| {
                                                    ui.set_min_height(16.0);
                                                    ui.label(
                                                        egui::RichText::new(kw)
                                                            .size(TEXT_XS)
                                                            .color(p.primary),
                                                    );
                                                });
                                        }
                                        for (label, url) in links {
                                            let resp = ui
                                                .add(
                                                    egui::Button::new(
                                                        egui::RichText::new(format!("{label} ↗"))
                                                            .size(TEXT_XS)
                                                            .color(p.ink),
                                                    )
                                                    .fill(p.surface_card)
                                                    .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                                                    .corner_radius(egui::CornerRadius::same(RADIUS_PILL))
                                                    .min_size(egui::vec2(0.0, 24.0)),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text(format!(
                                                    "{url}\n左键单击复制 · Ctrl+左键打开"
                                                ));
                                            if resp.clicked() {
                                                let ctrl = ctx.input(|i| i.modifiers.command);
                                                if ctrl {
                                                    open_external_url(url);
                                                } else {
                                                    ctx.copy_text(url.to_owned());
                                                    self.community.set_feedback(
                                                        true,
                                                        format!("已复制 {label}：{url}"),
                                                    );
                                                }
                                            }
                                        }
                                    });
                                }

                                // Stats matched strictly by immutable user_id (fixes Image #9 rename bug!)
                                ui.add_space(10.0);
                                let owns_pool = |x: &crate::collab::community_proto::PublicPool| {
                                    if let Some(uid) = &match_uid {
                                        x.owner_id == *uid
                                    } else {
                                        x.owner_name == display_name
                                    }
                                };
                                let owns_post = |x: &crate::collab::community_proto::BlogPost| {
                                    if let Some(uid) = &match_uid {
                                        x.author_id == *uid
                                    } else {
                                        x.author_name == display_name
                                    }
                                };
                                let pool_count =
                                    self.community.pools.iter().filter(|x| owns_pool(x)).count();
                                let post_count = self
                                    .community
                                    .posts
                                    .iter()
                                    .filter(|x| owns_post(x) && x.visibility != "draft")
                                    .count();
                                let like_sum: usize = self
                                    .community
                                    .posts
                                    .iter()
                                    .filter(|x| owns_post(x))
                                    .map(|x| x.likes_count)
                                    .sum();
                                let bookmark_count = self.community.bookmarks.len();
                                crate::theme::row_centered(ui, 24.0, |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("{pool_count} 公开文库"))
                                            .size(TEXT_SM)
                                            .strong()
                                            .color(p.ink),
                                    );
                                    ui.add_space(14.0);
                                    ui.label(
                                        egui::RichText::new(format!("{post_count} 博客"))
                                            .size(TEXT_SM)
                                            .strong()
                                            .color(p.ink),
                                    );
                                    ui.add_space(14.0);
                                    ui.label(
                                        egui::RichText::new(format!("{like_sum} 获赞"))
                                            .size(TEXT_SM)
                                            .strong()
                                            .color(p.ink),
                                    );
                                    if !acting_as_visitor {
                                        ui.add_space(14.0);
                                        ui.label(
                                            egui::RichText::new(format!("{bookmark_count} 收藏"))
                                                .size(TEXT_SM)
                                                .strong()
                                                .color(p.ink),
                                        );
                                        ui.add_space(14.0);
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} 留言记录",
                                                self.community.my_comments.len()
                                            ))
                                            .size(TEXT_SM)
                                            .strong()
                                            .color(p.ink),
                                        );
                                    }
                                });
                            });
                        });

                    ui.add_space(12.0);

                    // Profile Navigation Tabs (detached window always uses Overview/Pools/Posts local tab)
                    let active_tab = if detached_window {
                        let tab_key = egui::Id::new(("detached_prof_tab", &display_name));
                        let mut dt: u8 = ctx.data(|d| d.get_temp(tab_key).unwrap_or(0));
                        crate::theme::row_centered(ui, 28.0, |ui| {
                            for (idx, lbl) in
                                [(0u8, "主页概览"), (1, "Ta 的公开文库"), (2, "Ta 发布的博客")]
                            {
                                if ui.selectable_label(dt == idx, lbl).clicked() {
                                    dt = idx;
                                    ctx.data_mut(|d| d.insert_temp(tab_key, dt));
                                }
                            }
                        });
                        match dt {
                            1 => ProfileTab::Pools,
                            2 => ProfileTab::Posts,
                            _ => ProfileTab::Overview,
                        }
                    } else {
                        crate::theme::row_centered(ui, 28.0, |ui| {
                            let tabs: Vec<(ProfileTab, &str)> = if !acting_as_visitor {
                                vec![
                                    (ProfileTab::Overview, "主页概览"),
                                    (ProfileTab::Pools, "公开文库"),
                                    (ProfileTab::Posts, "发布的博客"),
                                    (ProfileTab::Bookmarks, "收藏"),
                                    (ProfileTab::Comments, "留言记录"),
                                    (ProfileTab::Edit, "资料与主页编辑"),
                                ]
                            } else {
                                vec![
                                    (ProfileTab::Overview, "主页概览"),
                                    (ProfileTab::Pools, "Ta 的公开文库"),
                                    (ProfileTab::Posts, "Ta 发布的博客"),
                                ]
                            };
                            for (pt, lbl) in tabs {
                                if ui
                                    .selectable_label(self.community.profile_tab == pt, lbl)
                                    .clicked()
                                {
                                    if pt == ProfileTab::Edit {
                                        self.community.nickname_draft =
                                            self.identity.user_name.clone();
                                        self.community.sync_profile_drafts_from_loaded();
                                        self.community.readme_editor_state.reset(
                                            &self.community.profile_readme_draft,
                                        );
                                    }
                                    self.community.profile_tab = pt;
                                }
                            }
                        });
                        self.community.profile_tab
                    };
                    ui.separator();
                    ui.add_space(10.0);

                    match active_tab {
                        ProfileTab::Overview => {
                            // 1. GitHub-style Profile README (inline images/GIFs rendered!)
                            egui::Frame::NONE
                                .fill(p.surface_input)
                                .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                                .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                                .inner_margin(egui::Margin::symmetric(18, 14))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.vertical(|ui| {
                                        crate::theme::row_centered(ui, 22.0, |ui| {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{display_name} / README.md"
                                                ))
                                                .monospace()
                                                .size(TEXT_XS)
                                                .color(p.muted),
                                            );
                                            if !acting_as_visitor {
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        if compact_button(ui, p, "编辑 README")
                                                            .clicked()
                                                        {
                                                            self.community.nickname_draft =
                                                                self.identity.user_name.clone();
                                                            self.community
                                                                .sync_profile_drafts_from_loaded();
                                                            self.community
                                                                .readme_editor_state
                                                                .reset(
                                                                    &self
                                                                        .community
                                                                        .profile_readme_draft,
                                                                );
                                                            self.community.profile_tab =
                                                                ProfileTab::Edit;
                                                        }
                                                    },
                                                );
                                            }
                                        });
                                        ui.add_space(6.0);
                                        ui.separator();
                                        ui.add_space(8.0);
                                        if view_profile.profile_readme.trim().is_empty() {
                                            ui.weak(if is_self {
                                                "还没有个人主页介绍，点击「编辑 README」或插入本地 README.md"
                                            } else {
                                                "该用户尚未填写个人主页介绍"
                                            });
                                        } else {
                                            crate::theme::render_markdown_rich(
                                                ctx,
                                                ui,
                                                p,
                                                &view_profile.profile_readme,
                                                Some(&mut self.community.media_cache),
                                            );
                                        }
                                    });
                                });

                            ui.add_space(14.0);
                            ui.label(
                                egui::RichText::new("公开文库")
                                    .size(TEXT_MD)
                                    .strong()
                                    .color(p.ink),
                            );
                            ui.add_space(6.0);
                            self.profile_pools_grid(ui, p, match_uid.as_deref(), &display_name, 4);

                            ui.add_space(14.0);
                            ui.label(
                                egui::RichText::new("近期博客")
                                    .size(TEXT_MD)
                                    .strong()
                                    .color(p.ink),
                            );
                            ui.add_space(6.0);
                            self.profile_posts_list(
                                ui,
                                p,
                                match_uid.as_deref(),
                                &display_name,
                                Some(4),
                            );
                        }
                        ProfileTab::Pools => {
                            self.profile_pools_grid(ui, p, match_uid.as_deref(), &display_name, 50);
                        }
                        ProfileTab::Posts => {
                            self.profile_posts_list(
                                ui,
                                p,
                                match_uid.as_deref(),
                                &display_name,
                                None,
                            );
                        }
                        ProfileTab::Bookmarks => self.community_bookmarks_list(ui, p),
                        ProfileTab::Comments => self.community_my_comments_list(ui, p),
                        ProfileTab::Edit => {
                            self.community_profile_edit_form(ctx, ui, p);
                        }
                    }
                    let _ = is_zh;
                });
            });
    }

    fn profile_pools_grid(
        &mut self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        owner_id: Option<&str>,
        owner_name: &str,
        limit: usize,
    ) {
        let pools: Vec<_> = self
            .community
            .pools
            .iter()
            .filter(|x| {
                if let Some(uid) = owner_id {
                    x.owner_id == uid
                } else {
                    x.owner_name == owner_name
                }
            })
            .take(limit)
            .cloned()
            .collect();
        if pools.is_empty() {
            ui.weak("暂无公开文库");
            return;
        }
        let gap = 8.;
        let width = ui.available_width();
        let cols = (((width + gap) / (224. + gap)) as usize).clamp(1, 4);
        let card_width = ((width - gap * (cols - 1) as f32) / cols as f32).min(270.);
        for chunk in pools.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for pool in chunk {
                    ui.push_id(&pool.id, |ui| {
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(card_width, 88.), egui::Sense::click(),
                        );
                        ui.painter().rect(rect, RADIUS_MD, p.surface_card,
                            egui::Stroke::new(1.0_f32, p.hairline_soft), egui::StrokeKind::Inside);
                        let is_uni = !pool.university.trim().is_empty();
                        let theme = is_uni
                            .then(|| self.community.theme_for_university(&pool.university).cloned())
                            .flatten();
                        let wallpaper = if is_uni {
                            pool_card_wallpaper(
                                ui.ctx(), rect, theme.as_ref(), &mut self.community.media_cache,
                                p, self.dark_mode, response.hovered(),
                            )
                        } else {
                            pool_image_wallpaper(
                                ui.ctx(), rect, &pool.bg_image_path, &mut self.community.media_cache,
                                p, self.dark_mode, response.hovered(),
                            )
                        };
                        if let Some(wallpaper) = wallpaper {
                            ui.painter().add(wallpaper);
                        }
                        let uni_stats = is_uni.then(|| {
                            self.community.poll_university_member_stats(ui.ctx(), &pool.university)
                        });
                        ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(9.)), |ui| {
                            ui.set_clip_rect(ui.clip_rect().intersect(rect.shrink(5.)));
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                crate::theme::row_centered(ui, 22., |ui| {
                                    if is_uni {
                                        let (icon, _) = ui.allocate_exact_size(egui::Vec2::splat(20.), egui::Sense::hover());
                                        ui.painter().circle_filled(icon.center(), 10., p.surface_input);
                                        paint_pool_emblem(ui.ctx(), ui.painter(), icon.shrink(2.), theme.as_ref(),
                                            &mut self.community.media_cache, p.primary);
                                    }
                                    ui.add(egui::Label::new(egui::RichText::new(&pool.title)
                                        .size(TEXT_BASE).strong().color(p.ink)).truncate());
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let badge = if pool.visibility == "campus_verified" {
                                            "校内"
                                        } else if is_uni {
                                            "高校"
                                        } else {
                                            "公开"
                                        };
                                        crate::theme::status_pill(ui, badge, p.primary, p.primary_tint, p.primary_tint);
                                    });
                                });
                                // Row 2: Discipline & research tags
                                let mut tag_chips: Vec<&str> = Vec::new();
                                if !pool.discipline.trim().is_empty() {
                                    tag_chips.push(pool.discipline.trim());
                                }
                                for t in pool.tags.split(&[',', '，', ';', '；'][..]) {
                                    let t = t.trim();
                                    if !t.is_empty() && !tag_chips.contains(&t) {
                                        tag_chips.push(t);
                                    }
                                }
                                crate::theme::row_centered(ui, 20., |ui| {
                                    if tag_chips.is_empty() {
                                        ui.label(egui::RichText::new("未设置学科/方向").size(TEXT_XS).color(p.muted));
                                    } else {
                                        for chip in tag_chips.iter().take(3) {
                                            crate::theme::status_pill(ui, chip, p.muted, p.surface_input, p.hairline_soft);
                                        }
                                    }
                                });
                                // Row 3: Paper count + university members
                                crate::theme::row_centered(ui, 18., |ui| {
                                    let mut parts = vec![format!("{} 篇文献", pool.paper_count)];
                                    if let Some((online, total)) = uni_stats {
                                        parts.push(format!("{online}/{total} 成员"));
                                    }
                                    if is_uni && !pool.title.contains(pool.university.trim()) {
                                        parts.push(pool.university.clone());
                                    }
                                    ui.add(egui::Label::new(egui::RichText::new(parts.join(" · "))
                                        .size(TEXT_XS).color(p.muted)).truncate());
                                });
                            });
                        });
                        if response.on_hover_text("单击速览 · Ctrl+左键跳转").clicked() {
                            self.open_community_target(ui.ctx(), PreviewTarget::Pool(pool.id.clone()),
                                ui.input(|i| i.modifiers.ctrl), "", None);
                        }
                    });
                }
            });
            ui.add_space(gap);
        }
    }

    fn profile_posts_list(
        &mut self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        author_id: Option<&str>,
        author_name: &str,
        limit: Option<usize>,
    ) {
        let mut posts: Vec<_> = self
            .community
            .posts
            .iter()
            .filter(|x| {
                let is_owner = if let Some(uid) = author_id {
                    x.author_id == uid
                } else {
                    x.author_name == author_name
                };
                is_owner && x.visibility != "draft"
            })
            .cloned()
            .collect();
        if let Some(n) = limit {
            posts.truncate(n);
        }
        if posts.is_empty() {
            ui.weak("暂无发布博客");
            return;
        }
        for post in posts {
            let resp = ui
                .scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
                    egui::Frame::NONE
                        .fill(p.surface_input)
                        .stroke(egui::Stroke::new(1.0_f32, p.hairline_soft))
                        .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new(&post.title)
                                        .size(TEXT_BASE)
                                        .strong()
                                        .color(p.ink),
                                );
                                if !post.summary.is_empty() {
                                    ui.label(
                                        egui::RichText::new(&post.summary)
                                            .size(TEXT_XS)
                                            .color(p.muted),
                                    );
                                }
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} · {} 赞 · {} 评论",
                                        format_short_time(&post.created_at),
                                        post.likes_count,
                                        post.comment_count
                                    ))
                                    .size(10.5)
                                    .color(p.muted_soft),
                                );
                            });
                        });
                })
                .response;
            if resp.on_hover_text("单击速览 · Ctrl+左键跳转").clicked() {
                self.open_community_target(ui.ctx(), PreviewTarget::Post(post.id.clone()),
                    ui.input(|i| i.modifiers.ctrl), "", None);
            }
            ui.add_space(6.0);
        }
    }

    fn community_profile_edit_form(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &ThemePalette,
    ) {
        egui::Frame::NONE
            .fill(p.sidebar)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(RADIUS_LG))
            .inner_margin(egui::Margin::symmetric(18, 16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical(|ui| {
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        ui.label(
                            egui::RichText::new("基本与学术资料")
                                .size(TEXT_MD)
                                .strong()
                                .color(p.ink),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary_button(ui, p, "保存全部资料").clicked() {
                                let nick = self.community.nickname_draft.trim().to_owned();
                                let mut rename_err: Option<String> = None;
                                if !nick.is_empty() && nick != self.identity.user_name {
                                    let col = self.identity.user_color.clone();
                                    if let Err(err) = self.apply_identity(&nick, &col) {
                                        rename_err = Some(err);
                                    }
                                }
                                let uid = self.identity.user_id.clone();
                                self.community.save_self_affiliation(&uid);
                                if let Some(err) = rename_err {
                                    self.community.set_feedback(false, err);
                                }
                            }
                            if secondary_button(ui, p, "访客视角预览主页").clicked() {
                                self.community.profile_preview_mode = true;
                                self.community.profile_tab = ProfileTab::Overview;
                            }
                        });
                    });
                    ui.add_space(10.0);

                    ui.columns(2, |cols| {
                        let c = &mut self.community;
                        profile_field(&mut cols[0], p, "显示昵称", true, &mut c.nickname_draft);
                        cols[0].add_space(6.0);
                        profile_field(&mut cols[0], p, "学院 / 院系", false, &mut c.self_dept_draft);
                        cols[0].add_space(6.0);
                        profile_field(&mut cols[0], p, "校区", false, &mut c.self_campus_draft);
                        cols[0].add_space(6.0);

                        // Fixed 3-choice optional Role selector (默认不显示)
                        crate::theme::row_centered(&mut cols[0], 28.0, |ui| {
                            crate::theme::field_label_fixed(ui, p, 88.0, "身份", false);
                            for (val, lbl) in [
                                ("", "不显示"),
                                ("老师", "老师"),
                                ("学生", "学生"),
                                ("校友", "校友"),
                            ] {
                                let active = c.academic_role_draft == val;
                                if ui.selectable_label(active, lbl).clicked() {
                                    c.academic_role_draft = val.to_owned();
                                }
                                if !val.is_empty() {
                                    crate::theme::paint_role_badge(ui, p, val);
                                }
                            }
                        });
                        cols[0].add_space(6.0);
                        profile_field(&mut cols[0], p, "实验室/课题组", false, &mut c.lab_name_draft);
                        cols[0].add_space(6.0);
                        profile_field(&mut cols[0], p, "所在城市", false, &mut c.location_draft);
                        cols[0].add_space(6.0);
                        profile_field(&mut cols[0], p, "一句话简介", false, &mut c.bio_draft);

                        // Right column: multi-tag Research Directions + split ORCID & Public Email
                        crate::theme::row_centered(&mut cols[1], 28.0, |ui| {
                            crate::theme::field_label_fixed(ui, p, 88.0, "研究方向", false);
                            let te = ui.add(
                                egui::TextEdit::singleline(&mut c.research_tag_input)
                                    .desired_width((ui.available_width() - 62.0).max(90.0)),
                            );
                            let enter = te.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if compact_button(ui, p, "+ 添加").clicked() || enter {
                                let mut tags = parse_research_tags(&c.interests_draft);
                                for part in parse_research_tags(&c.research_tag_input) {
                                    if !tags.iter().any(|t| t == &part) && tags.len() < 12 {
                                        tags.push(part);
                                    }
                                }
                                c.interests_draft = join_research_tags(&tags);
                                c.research_tag_input.clear();
                            }
                        });
                        let mut tags = parse_research_tags(&c.interests_draft);
                        if !tags.is_empty() {
                            cols[1].add_space(4.0);
                            let mut rm_idx = None;
                            cols[1].horizontal_wrapped(|ui| {
                                ui.add_space(88.0);
                                for (idx, t) in tags.iter().enumerate() {
                                    crate::theme::status_pill(
                                        ui,
                                        t,
                                        p.primary,
                                        p.primary_tint,
                                        p.primary_tint,
                                    );
                                    if ui.small_button("×").clicked() {
                                        rm_idx = Some(idx);
                                    }
                                }
                            });
                            if let Some(i) = rm_idx {
                                tags.remove(i);
                                c.interests_draft = join_research_tags(&tags);
                            }
                        }
                        cols[1].add_space(6.0);
                        profile_field(&mut cols[1], p, "个人网站", false, &mut c.website_url_draft);
                        cols[1].add_space(6.0);
                        profile_field(&mut cols[1], p, "GitHub", false, &mut c.github_url_draft);
                        cols[1].add_space(6.0);
                        profile_field(&mut cols[1], p, "Google Scholar", false, &mut c.scholar_url_draft);
                        cols[1].add_space(6.0);
                        profile_field(&mut cols[1], p, "ORCID", false, &mut c.orcid_draft);
                        cols[1].add_space(6.0);
                        profile_field(&mut cols[1], p, "公开邮箱", false, &mut c.public_email_draft);
                    });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);

                    // Local README.md insertion only (GitHub remote README import removed)
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        ui.label(
                            egui::RichText::new("个人主页介绍")
                                .size(TEXT_MD)
                                .strong()
                                .color(p.ink),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if compact_button(ui, p, "插入 README.md").clicked() {
                                let uid = self.identity.user_id.clone();
                                self.community.start_file_pick(&uid, FilePickTarget::LocalReadme);
                            }
                        });
                    });
                    ui.add_space(6.0);

                    let total_w = ui.available_width().max(260.0);
                    let editor_h = 260.0;
                    let min_pane = (total_w * 0.30).clamp(140.0, 210.0);
                    let max_left = (total_w - min_pane - 16.0).max(min_pane);
                    let mut left_w =
                        (total_w * self.community.blog_editor_ratio).clamp(min_pane, max_left);
                    let right_w = (total_w - left_w - 16.0).max(120.0);
                    let media_dir = self.community.data_dir.join("community_media");

                    ui.horizontal_top(|ui| {
                        ui.allocate_ui(egui::vec2(left_w, editor_h + 36.0), |ui| {
                            ui.vertical(|ui| {
                                crate::markdown_editor::show_markdown_editor(
                                    ctx,
                                    ui,
                                    p,
                                    "profile_readme_editor",
                                    &mut self.community.profile_readme_draft,
                                    &mut self.community.readme_editor_state,
                                    &media_dir,
                                    "community_media",
                                    true,
                                    true,
                                    &[],
                                    editor_h,
                                );
                            });
                        });
                        let sp = crate::theme::vertical_splitter(
                            ui,
                            "readme_editor_vsplit",
                            p,
                            &mut left_w,
                            min_pane,
                            max_left,
                            editor_h + 36.0,
                        );
                        if sp.dragged() {
                            self.community.blog_editor_ratio =
                                (left_w / total_w.max(1.0)).clamp(0.25, 0.78);
                        }
                        if sp.drag_stopped() {
                            self.community.save_layout_prefs();
                        }
                        ui.add_space(6.0);
                        ui.allocate_ui(egui::vec2(right_w, editor_h + 36.0), |ui| {
                            egui::Frame::NONE
                                .fill(p.canvas)
                                .stroke(egui::Stroke::new(1.0_f32, p.hairline_soft))
                                .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                                .inner_margin(egui::Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    egui::ScrollArea::vertical()
                                        .id_salt("profile_readme_live_preview")
                                        .max_height(editor_h + 14.0)
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            ui.vertical(|ui| {
                                                if self
                                                    .community
                                                    .profile_readme_draft
                                                    .trim()
                                                    .is_empty()
                                                {
                                                    ui.weak("实时预览");
                                                } else {
                                                    let md_snap =
                                                        self.community.profile_readme_draft.clone();
                                                    crate::theme::render_markdown_rich(
                                                        ctx,
                                                        ui,
                                                        p,
                                                        &md_snap,
                                                        Some(&mut self.community.media_cache),
                                                    );
                                                }
                                            });
                                        });
                                });
                        });
                    });
                });
            });
    }

    pub(super) fn community_bookmarks_view(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        crate::theme::row_centered(ui, 34.0, |ui| {
            ui.label(
                egui::RichText::new("我的收藏")
                    .size(TEXT_LG)
                    .strong()
                    .color(p.ink),
            );
            ui.add_space(12.0);
            for (flt, lbl) in [
                (BookmarkFilter::All, "全部"),
                (BookmarkFilter::Paper, "文献"),
                (BookmarkFilter::Blog, "博客"),
                (BookmarkFilter::Pool, "文献库"),
            ] {
                if ui
                    .selectable_label(self.community.bookmark_filter == flt, lbl)
                    .clicked()
                {
                    self.community.bookmark_filter = flt;
                }
            }
        });
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(10.0);
        egui::ScrollArea::vertical()
            .id_salt("community_bookmarks_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.vertical(|ui| self.community_bookmarks_list(ui, p));
            });
    }

    fn community_bookmarks_list(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        let items: Vec<_> = self
            .community
            .bookmarks
            .iter()
            .filter(|b| match self.community.bookmark_filter {
                BookmarkFilter::All => true,
                BookmarkFilter::Paper => b.kind == "paper",
                BookmarkFilter::Blog => b.kind == "blog",
                BookmarkFilter::Pool => b.kind == "pool",
            })
            .cloned()
            .collect();
        if items.is_empty() {
            ui.weak("暂无收藏内容（右键论文、文库或点击博客星标即可收藏）");
            return;
        }
        for item in items {
            let (kind_lbl, fg, bg) = match item.kind.as_str() {
                "paper" => ("文献", p.accent_teal, p.accent_teal_tint),
                "pool" => ("文献库", p.warning, p.warning_tint),
                _ => ("博客", p.primary, p.primary_tint),
            };
            let mut open_clicked = false;
            let mut remove_clicked = false;
            let resp = ui
                .scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
                    egui::Frame::NONE
                        .fill(p.surface_input)
                        .stroke(egui::Stroke::new(1.0_f32, p.hairline_soft))
                        .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical(|ui| {
                                crate::theme::row_centered(ui, 24.0, |ui| {
                                    crate::theme::status_pill(ui, kind_lbl, fg, bg, bg);
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&item.title)
                                                .size(TEXT_BASE)
                                                .strong()
                                                .color(p.ink),
                                        )
                                        .truncate(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if icon_button(
                                                ui,
                                                Icon::Star,
                                                p.warning,
                                                p.surface_card,
                                                None,
                                                22.0,
                                            )
                                            .on_hover_text("取消收藏")
                                            .clicked()
                                            {
                                                remove_clicked = true;
                                            }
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
                                if !item.subtitle.is_empty() {
                                    ui.label(
                                        egui::RichText::new(&item.subtitle)
                                            .size(TEXT_XS)
                                            .color(p.muted),
                                    );
                                }
                            });
                        });
                })
                .response;
            if resp.clicked() && !remove_clicked {
                open_clicked = true;
            }
            if remove_clicked {
                let uid = self.identity.user_id.clone();
                self.community.toggle_universal_bookmark(
                    &item.kind,
                    &item.target_id,
                    &item.title,
                    &item.subtitle,
                    item.pool_id.as_deref(),
                    &uid,
                );
            } else if open_clicked {
                let uid = self.identity.user_id.clone();
                match item.kind.as_str() {
                    "blog" => {
                        self.community.tab = CommunityTab::Blog;
                        self.community.blog_sub_tab = BlogSubTab::Plaza;
                        self.community.selected_post_id = Some(item.target_id.clone());
                        self.community.load_post_comments(&item.target_id, &uid);
                    }
                    "pool" => {
                        self.community.tab = CommunityTab::Pools;
                        self.community.selected_pool_id = Some(item.target_id.clone());
                        self.community.selected_pool_folder_id = None;
                        self.community.load_pool_folders(&item.target_id);
                        self.community.load_pool_papers(&item.target_id);
                        self.community.load_pool_comments(&item.target_id, &uid);
                        self.community.sync_open_comments_for_pool(&item.target_id, &uid);
                    }
                    "paper" => {
                        if let Some(pid) = item.pool_id.clone() {
                            self.community.tab = CommunityTab::Pools;
                            self.community.selected_pool_id = Some(pid.clone());
                            self.community.selected_pool_folder_id = None;
                            self.community.selected_pool_paper_id = Some(item.target_id.clone());
                            self.community.load_pool_folders(&pid);
                            self.community.load_pool_papers(&pid);
                            self.community.load_pool_comments(&pid, &uid);
                            self.community.sync_open_comments_for_pool(&pid, &uid);
                        }
                    }
                    _ => {}
                }
            }
            ui.add_space(6.0);
        }
    }

    fn community_my_comments_list(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        if self.community.my_comments.is_empty() {
            ui.weak("暂无留言记录");
            return;
        }
        for entry in self.community.my_comments.clone() {
            let resp = ui
                .scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
                    egui::Frame::NONE
                        .fill(p.surface_input)
                        .stroke(egui::Stroke::new(1.0_f32, p.hairline_soft))
                        .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical(|ui| {
                                crate::theme::row_centered(ui, 22.0, |ui| {
                                    crate::theme::status_pill(
                                        ui,
                                        if entry.kind == "blog" { "博客" } else { "文库" },
                                        p.primary,
                                        p.primary_tint,
                                        p.primary,
                                    );
                                    ui.label(
                                        egui::RichText::new(format!("留言于：{}", entry.target_title))
                                            .size(TEXT_SM)
                                            .strong()
                                            .color(p.ink),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(format_short_time(
                                                    &entry.created_at,
                                                ))
                                                .size(TEXT_XS)
                                                .color(p.muted_soft),
                                            );
                                        },
                                    );
                                });
                                ui.add_space(4.0);
                                let body_text = if entry.content.trim().is_empty() {
                                    "[图片 / 表情留言]"
                                } else {
                                    entry.content.trim()
                                };
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(body_text).color(
                                            if entry.content.trim().is_empty() {
                                                p.muted
                                            } else {
                                                p.body
                                            },
                                        ),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                })
                .response;
            if resp.on_hover_text("单击查看留言 · Ctrl+左键跳转到所在页面").clicked() {
                let target = if entry.kind == "blog" {
                    PreviewTarget::Post(entry.target_id.clone())
                } else {
                    PreviewTarget::Pool(entry.target_id.clone())
                };
                let ctx_note = if entry.content.trim().is_empty() {
                    "__COMMENT__:[图片 / 表情留言]".to_owned()
                } else {
                    format!("__COMMENT__:{}", entry.content.trim())
                };
                let jump = ui.input(|i| i.modifiers.ctrl);
                if jump && entry.kind != "blog" {
                    self.community.pools_comments_collapsed = false;
                }
                self.open_community_target(ui.ctx(), target, jump, &ctx_note, None);
            }
            ui.add_space(6.0);
        }
    }

    pub(super) fn community_history_view(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        ui.label(
            egui::RichText::new("浏览历史")
                .size(TEXT_LG)
                .strong()
                .color(p.ink),
        );
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(10.0);
        egui::ScrollArea::vertical()
            .id_salt("community_history_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    if self.community.history.is_empty() {
                        ui.weak("暂无浏览记录");
                        return;
                    }
                    for h in self.community.history.clone() {
                        let resp = ui
                            .scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
                                egui::Frame::NONE
                                    .fill(p.surface_input)
                                    .stroke(egui::Stroke::new(1.0_f32, p.hairline_soft))
                                    .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                                    .inner_margin(egui::Margin::symmetric(14, 9))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        crate::theme::row_centered(ui, 22.0, |ui| {
                                            crate::theme::status_pill(
                                                ui,
                                                if h.kind == "blog" { "博客" } else { "文献" },
                                                p.primary,
                                                p.primary_tint,
                                                p.primary,
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&h.title)
                                                        .size(TEXT_SM)
                                                        .color(p.ink),
                                                )
                                                .truncate(),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        egui::RichText::new(format_short_time(
                                                            &h.visited_at,
                                                        ))
                                                        .size(TEXT_XS)
                                                        .color(p.muted_soft),
                                                    );
                                                },
                                            );
                                        });
                                    });
                            })
                            .response;
                        if resp.clicked() && h.kind == "blog" {
                            let uid = self.identity.user_id.clone();
                            self.community.tab = CommunityTab::Blog;
                            self.community.blog_sub_tab = BlogSubTab::Plaza;
                            self.community.selected_post_id = Some(h.target_id.clone());
                            self.community.load_post_comments(&h.target_id, &uid);
                        }
                        ui.add_space(5.0);
                    }
                });
            });
    }
}
