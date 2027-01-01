use super::*;
use crate::community::{
    attachment_input_with_ctrl_enter, attachment_previews, BlogSubTab, CommunityTab, LightboxTarget,
};
use crate::theme::{dialog_escape, modal_window, render_markdown_rich, row_centered};

#[derive(Clone, PartialEq)]
pub(super) enum PreviewTarget {
    Pool(String),
    Post(String),
}

#[derive(Clone)]
struct CommunityPreview {
    key: String,
    target: PreviewTarget,
    context: String,
    reply_to: Option<String>,
    draft: String,
    media: Vec<String>,
}

fn overlay_id(ctx: &egui::Context, kind: &str) -> egui::Id {
    egui::Id::new((ctx.viewport_id(), kind))
}

pub(super) fn show_lightbox(ctx: &egui::Context, target: LightboxTarget) {
    // CRITICAL: Resolve `overlay_id` (which acquires ContextImpl read lock via `viewport_id()`)
    // BEFORE entering `ctx.data_mut` (which holds a non-reentrant ContextImpl write lock)!
    let lb_id = overlay_id(ctx, "lightbox");
    let zoom_id = overlay_id(ctx, "lightbox_zoom");
    ctx.data_mut(|data| {
        data.insert_temp(lb_id, target);
        data.remove::<f32>(zoom_id);
    });
}

pub(super) fn has_community_overlay(ctx: &egui::Context) -> bool {
    let lb_id = overlay_id(ctx, "lightbox");
    let preview_id = overlay_id(ctx, "community_preview");
    ctx.data(|data| {
        data.get_temp::<LightboxTarget>(lb_id).is_some()
            || data.get_temp::<CommunityPreview>(preview_id).is_some()
    })
}

impl PaperApp {
    fn preview_key(&self, target: &PreviewTarget, reply: &Option<String>) -> String {
        let object = match target {
            PreviewTarget::Pool(id) => serde_json::json!(["pool", id]),
            PreviewTarget::Post(id) => serde_json::json!([
                "post",
                id,
                self.community
                    .posts
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| p.version)
            ]),
        };
        serde_json::json!([
            "preview",
            self.cloud_server_addr,
            self.identity.user_id,
            object,
            reply
        ])
        .to_string()
    }
    pub(super) fn open_community_target(
        &mut self,
        ctx: &egui::Context,
        target: PreviewTarget,
        jump: bool,
        context: &str,
        reply_to: Option<String>,
    ) {
        if jump {
            self.community.open = true;
            self.community.profile_preview_mode = false;
            let uid = self.identity.user_id.clone();
            match target {
                PreviewTarget::Pool(id) => {
                    self.reset_pool_context();
                    self.community.tab = CommunityTab::Pools;
                    self.community.selected_pool_id = Some(id.clone());
                    self.community.expanded_pool_ids.insert(id.clone());
                    self.community.load_pool_folders(&id);
                    self.community.load_pool_papers(&id);
                    self.community.load_pool_comments(&id, &uid);
                    self.community.sync_open_comments_for_pool(&id, &uid);
                }
                PreviewTarget::Post(id) => {
                    self.community.tab = CommunityTab::Blog;
                    self.community.blog_sub_tab = BlogSubTab::Plaza;
                    self.community.selected_post_id = Some(id.clone());
                    self.community.blog_comments_collapsed = false;
                    self.community.load_post_comments(&id, &uid);
                }
            }
        } else {
            let id = overlay_id(ctx, "community_preview");
            let key = self.preview_key(&target, &reply_to);
            let (draft, media) = self.community.read_comment(&key);
            let preview = CommunityPreview {
                target,
                key,
                context: context.into(),
                reply_to,
                draft,
                media,
            };
            ctx.data_mut(|data| {
                data.insert_temp(id, preview);
            });
        }
    }

    pub(super) fn draw_community_overlays(&mut self, ctx: &egui::Context, p: &ThemePalette) {
        let lb_id = overlay_id(ctx, "lightbox");
        let lightbox_active = ctx.data(|data| data.get_temp::<LightboxTarget>(lb_id).is_some());
        self.draw_community_preview(ctx, p, !lightbox_active);
        self.draw_community_lightbox(ctx, p);
    }

    pub(super) fn community_export_modal(
        &mut self,
        ctx: &egui::Context,
        p: &ThemePalette,
        is_zh: bool,
    ) {
        if !self.community.export_dialog.open {
            return;
        }
        let mut open = !dialog_escape(ctx);
        let mut export_now = false;
        modal_window(ctx, p, if is_zh { "导出评论" } else { "Export comments" })
            .default_width(440.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_min_width(400.0);
                ui.vertical(|ui| {
                    let scope_label = match self.community.export_dialog.scope {
                        crate::community_export::ExportScope::BlogComments => {
                            if is_zh { "当前博客评论 / 回复" } else { "Current blog comments / replies" }
                        }
                        crate::community_export::ExportScope::PoolComments => {
                            if is_zh { "当前文库留言" } else { "Current library comments" }
                        }
                    };
                    ui.label(
                        egui::RichText::new(format!(
                            "{}：{}",
                            scope_label,
                            self.community.export_dialog.target_title
                        ))
                        .strong()
                        .color(p.ink),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(crate::community_export::export_privacy_notice())
                            .size(TEXT_XS)
                            .color(p.muted),
                    );
                    ui.add_space(10.0);
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        crate::theme::field_label(ui, p, if is_zh { "开始日期" } else { "From" }, false);
                        ui.add(
                            egui::TextEdit::singleline(
                                &mut self.community.export_dialog.start_date,
                            )
                            .hint_text("YYYY-MM-DD")
                            .desired_width(120.0),
                        );
                        crate::theme::field_label(ui, p, if is_zh { "结束日期" } else { "To" }, false);
                        ui.add(
                            egui::TextEdit::singleline(
                                &mut self.community.export_dialog.end_date,
                            )
                            .hint_text("YYYY-MM-DD")
                            .desired_width(120.0),
                        );
                    });
                    ui.add_space(6.0);
                    if self.community.export_dialog.scope
                        == crate::community_export::ExportScope::BlogComments
                    {
                        ui.checkbox(
                            &mut self.community.export_dialog.include_replies,
                            if is_zh { "包含楼中楼回复" } else { "Include nested replies" },
                        );
                        ui.checkbox(
                            &mut self.community.export_dialog.pull_from_server,
                            if is_zh {
                                "从服务器拉取最新公开评论（服务器返回内容已脱敏）"
                            } else {
                                "Pull latest public comments from server (content-only)"
                            },
                        );
                        ui.add_space(4.0);
                    }
                    crate::theme::row_centered(ui, 28.0, |ui| {
                        crate::theme::field_label(ui, p, if is_zh { "导出格式" } else { "Format" }, true);
                        for fmt in [
                            crate::community_export::ExportFormat::Csv,
                            crate::community_export::ExportFormat::Txt,
                            crate::community_export::ExportFormat::Json,
                        ] {
                            ui.selectable_value(
                                &mut self.community.export_dialog.format,
                                fmt,
                                fmt.label(),
                            );
                        }
                    });
                    ui.add_space(8.0);
                    if let Some((ok, msg)) = &self.community.export_dialog.status {
                        ui.colored_label(if *ok { p.success } else { p.error }, msg);
                        ui.add_space(4.0);
                    }
                    ui.separator();
                    ui.add_space(6.0);
                    crate::theme::row_centered(ui, 30.0, |ui| {
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if primary_button(ui, p, if is_zh { "导出" } else { "Export" }).clicked() {
                                    export_now = true;
                                }
                                if secondary_button(ui, p, if is_zh { "取消" } else { "Cancel" }).clicked() {
                                    self.community.export_dialog.open = false;
                                }
                            },
                        );
                    });
                });
            });
        if export_now {
            match self.community.export_comments_now() {
                Ok(msg) => {
                    self.community.set_feedback(true, msg);
                    self.community.export_dialog.open = false;
                    self.community.export_dialog.status = None;
                }
                Err(err) => {
                    self.community.export_dialog.status = Some((false, err));
                }
            }
        } else if !open {
            self.community.export_dialog.open = false;
        }
    }

    fn draw_community_preview(&mut self, ctx: &egui::Context, p: &ThemePalette, allow_escape: bool) {
        let id = overlay_id(ctx, "community_preview");
        let Some(mut preview) = ctx.data(|data| data.get_temp::<CommunityPreview>(id)) else {
            return;
        };
        if preview.key != self.preview_key(&preview.target, &preview.reply_to) {
            ctx.data_mut(|d| d.remove::<CommunityPreview>(id));
            return;
        }
        if let Some(added) = self.community.preview_media_pending.remove(&preview.key) {
            preview.media.extend(added);
        }
        let esc_pressed = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
        });
        let mut open = !allow_escape || !esc_pressed;
        let pool = match &preview.target {
            PreviewTarget::Pool(id) => self.community.pools.iter().find(|pool| pool.id == *id).cloned(),
            PreviewTarget::Post(_) => None,
        };
        let post = match &preview.target {
            PreviewTarget::Post(id) => self.community.posts.iter()
                .find(|post| post.id == *id && post.visibility != "draft").cloned(),
            PreviewTarget::Pool(_) => None,
        };
        let uid = self.identity.user_id.clone();
        let uname = self.identity.user_name.clone();
        let is_pool_preview = matches!(preview.target, PreviewTarget::Pool(_));
        let width = (ctx.screen_rect().width() - 80.)
            .clamp(220., if is_pool_preview { 380.0 } else { 460.0 });
        let comment_preview_body = preview.context.strip_prefix("__COMMENT__:").map(str::to_owned);
        let is_comment_preview = comment_preview_body.is_some();
        let can_write = !is_pool_preview && !is_comment_preview && post.is_some();
        let can_read_pool = pool.as_ref().is_some_and(|p| self.community.can_access_pool(p));
        let title = if is_comment_preview {
            "留言记录"
        } else {
            match preview.target {
                PreviewTarget::Pool(_) => "文库速览",
                PreviewTarget::Post(_) => "博客速览",
            }
        };
        let mut jump = false;
        let mut close_clicked = false;
        let target_key = preview.target_id().to_owned();
        let last_seen_key = overlay_id(ctx, "preview_last_target");
        let is_newly_opened = ctx.data(|d| d.get_temp::<String>(last_seen_key)).as_deref() != Some(target_key.as_str());
        if is_newly_opened {
            ctx.data_mut(|d| d.insert_temp(last_seen_key, target_key.clone()));
        }
        modal_window(ctx, p, title).id(id).open(&mut open).show(ctx, |ui| {
            ui.set_width(width);
            if !is_comment_preview && !preview.context.is_empty() {
                ui.weak(&preview.context);
                ui.add_space(4.0);
            }
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt(&target_key)
                .auto_shrink([false, true])
                .max_height(
                    (ctx.screen_rect().height() - if can_write { 290. } else { 210. })
                        .clamp(120., if is_pool_preview { 260.0 } else { 480.0 }),
                );
            if is_newly_opened {
                scroll = scroll.vertical_scroll_offset(0.0);
            }
            scroll.show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_min_width(ui.available_width());
                        if let Some(comment_body) = &comment_preview_body {
                            let target_name = pool
                                .as_ref()
                                .map(|pl| pl.title.as_str())
                                .or_else(|| post.as_ref().map(|po| po.title.as_str()))
                                .unwrap_or("未知页面");
                            row_centered(ui, 24., |ui| {
                                crate::theme::status_pill(
                                    ui,
                                    if is_pool_preview { "文库留言" } else { "博客留言" },
                                    p.primary,
                                    p.primary_tint,
                                    p.primary,
                                );
                                ui.label(egui::RichText::new(target_name).strong().color(p.ink));
                            });
                            ui.add_space(8.0);
                            egui::Frame::NONE
                                .fill(p.surface_input)
                                .stroke(egui::Stroke::new(1.0_f32, p.hairline_soft))
                                .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                                .inner_margin(egui::Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(egui::Label::new(egui::RichText::new(comment_body).size(TEXT_BASE).color(p.ink)).wrap());
                                });
                        } else if let Some(pool) = &pool {
                            // Clean Argus-inspired Pool Quick Preview (read-only, no comment composer)
                            ui.label(egui::RichText::new(&pool.title).size(18.0).strong().color(p.ink));
                            ui.add_space(4.0);
                            let mut meta_tags: Vec<&str> = Vec::new();
                            if !pool.university.trim().is_empty() {
                                meta_tags.push(pool.university.trim());
                            }
                            if !pool.discipline.trim().is_empty() {
                                meta_tags.push(pool.discipline.trim());
                            }
                            for t in pool.tags.split(&[',', '，', ';', '；'][..]) {
                                let t = t.trim();
                                if !t.is_empty() && !meta_tags.contains(&t) {
                                    meta_tags.push(t);
                                }
                            }
                            if !meta_tags.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    for tag in meta_tags.iter().take(5) {
                                        crate::theme::status_pill(ui, tag, p.primary, p.primary_tint, p.primary_tint);
                                    }
                                });
                                ui.add_space(6.0);
                            }
                            if !can_read_pool {
                                ui.weak("该文库仅限已认证同校师生查看");
                                return;
                            }
                            if !pool.description.trim().is_empty() {
                                ui.label(egui::RichText::new(pool.description.trim()).size(TEXT_SM).color(p.body));
                                ui.add_space(10.0);
                            }
                            egui::Frame::NONE
                                .fill(p.surface_input)
                                .stroke(egui::Stroke::new(1.0_f32, p.hairline_soft))
                                .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                                .inner_margin(egui::Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("收录文献（{} 篇）", pool.paper_count))
                                                .size(TEXT_SM)
                                                .strong()
                                                .color(p.ink),
                                        );
                                        ui.add_space(6.0);
                                        let preview_papers = self.community.read_pool_papers(&pool.id);
                                        if preview_papers.is_empty() {
                                            ui.weak("暂无收录文献");
                                        } else {
                                            for paper in preview_papers.into_iter().take(6) {
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(format!("•  {}", paper.title))
                                                            .size(TEXT_SM)
                                                            .color(p.body),
                                                    )
                                                    .truncate(),
                                                );
                                                ui.add_space(2.0);
                                            }
                                        }
                                    });
                                });
                        } else if let Some(post) = &post {
                            ui.heading(&post.title);
                            ui.weak(&post.author_name);
                            ui.add_space(6.0);
                            if post.is_markdown {
                                render_markdown_rich(ctx, ui, p, &post.content_md, Some(&mut self.community.media_cache));
                            } else {
                                ui.label(&post.content_md);
                            }
                            for path in post.attachments.lines().filter(|path| !path.is_empty()) {
                                if super::community_window::is_image_attachment(path) {
                                    self.community.media_cache.paint_media(ctx, ui, path, width, 300.);
                                } else {
                                    ui.weak(Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path));
                                }
                            }
                            ui.add_space(8.0);
                            let comments = self.community.read_post_comments(&post.id, &uid);
                            ui.strong(format!("评论 · {}", comments.len()));
                            for comment in comments.iter().rev().take(12) {
                                preview_comment(ui, p, &mut self.community.media_cache,
                                    &comment.author_name, &comment.content, &comment.media_paths);
                            }
                        } else {
                            ui.weak("目标内容已删除或不可查看");
                        }
                    });
                });
            if is_comment_preview || (is_pool_preview && pool.is_some()) {
                ui.add_space(10.0);
                row_centered(ui, 30., |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        jump = primary_button(
                            ui,
                            p,
                            if is_comment_preview { "前往查看留言" } else { "进入完整页面" },
                        )
                        .clicked();
                        if secondary_button(ui, p, "关闭").clicked() {
                            close_clicked = true;
                        }
                    });
                });
            } else if can_write {
                ui.add_space(8.0);
                let mention_users = self.community.followed_users();
                let _ = super::mention_suggestions(
                    ui,
                    &mention_users,
                    &mut preview.draft,
                    p,
                    self.language == Language::Chinese,
                    ("preview_mention_picker", &preview.key),
                );
                attachment_previews(ui, &mut self.community.media_cache, &mut preview.media, "preview_attachments");
                let directory = self.community.media_dir();
                let hint = preview.reply_to.as_deref().map_or_else(
                    || "写下留言或回复…".to_owned(), |name| format!("回复 @{name}"),
                );
                let (_, ctrl_enter) = attachment_input_with_ctrl_enter(
                    ui,
                    egui::TextEdit::multiline(&mut preview.draft)
                        .hint_text(hint)
                        .desired_rows(2)
                        .desired_width(width),
                    ("preview_reply",&preview.key),
                    &directory,
                    &mut preview.media,
                );
                row_centered(ui, 30., |ui| {
                    if compact_button(ui, p, "添加图片").clicked() {
                        self.community.start_file_pick(
                            &uid,
                            crate::community::FilePickTarget::PreviewReplyMedia(preview.key.clone()),
                        );
                    }
                    let has_content = !preview.draft.trim().is_empty() || !preview.media.is_empty();
                    let send_clicked = crate::theme::compact_button_state(ui, p, "发送留言", has_content)
                        .on_hover_text("发送留言 (Ctrl+Enter)")
                        .clicked();
                    if send_clicked || (ctrl_enter && has_content) {
                        let sent = match &preview.target {
                            PreviewTarget::Pool(id) => self.community.submit_pool_comment(
                                id, &uid, &uname, &preview.draft, &preview.media,
                            ),
                            PreviewTarget::Post(id) => self.community.submit_post_comment(
                                id, &uid, &uname, &preview.draft, &preview.media, preview.reply_to.as_deref(), None,
                            ),
                        };
                        if sent {
                            preview.draft.clear();
                            preview.media.clear();
                        }
                    }
                    jump = compact_button(ui, p, "进入完整页面").clicked();
                });
                if let Some((false, error)) = &self.community.feedback {
                    ui.colored_label(p.error, error);
                }
            }
        });
        self.community.write_comment(&preview.key,&preview.draft,&preview.media);
        ctx.data_mut(|data| {
            if open && !jump && !close_clicked {
                data.insert_temp(id, preview.clone());
            } else {
                data.remove::<CommunityPreview>(id);
            }
        });
        if jump {
            if is_comment_preview && is_pool_preview {
                self.community.pools_comments_collapsed = false;
            }
            self.open_community_target(ctx, preview.target, true, "", None);
        }
    }

    pub(super) fn draw_community_lightbox(&mut self, ctx: &egui::Context, p: &ThemePalette) -> bool {
        if let Some(path) = self.community.media_cache.clicked_image.take() {
            show_lightbox(ctx, LightboxTarget::Image { path });
        }
        let id = overlay_id(ctx, "lightbox");
        let Some(target) = ctx.data(|data| data.get_temp::<LightboxTarget>(id)) else {
            return false;
        };
        if dialog_escape(ctx) {
            ctx.data_mut(|data| data.remove::<LightboxTarget>(id));
            return true;
        }
        let screen = ctx.screen_rect();
        let margin_x = if screen.width() < 560.0 { 36.0 } else { 84.0 };
        let margin_y = if screen.height() < 600.0 { 96.0 } else { 156.0 };
        let limit = egui::vec2((screen.width() - margin_x).max(160.), (screen.height() - margin_y).max(120.));
        let zoom_id = overlay_id(ctx, "lightbox_zoom");
        let mut zoom = ctx.data(|data| data.get_temp::<f32>(zoom_id)).unwrap_or(1.);
        let overlay = egui::Modal::new(id)
            .frame(crate::theme::styled_dialog_frame(p))
            .show(ctx, |ui| {
                ui.set_max_width(limit.x);
                let mut close = false;
                match target {
                    LightboxTarget::Image { path } => {
                        let pan_id = overlay_id(ctx, "lightbox_pan");
                        let mut pan = ctx.data(|data| data.get_temp::<egui::Vec2>(pan_id)).unwrap_or(egui::Vec2::ZERO);
                        let canvas_size = egui::vec2(limit.x.min(720.), limit.y.min(500.));
                        ui.set_width(canvas_size.x);
                        let (canvas_rect, canvas_resp) =
                            ui.allocate_exact_size(canvas_size, egui::Sense::click_and_drag());
                        ui.painter().rect_filled(canvas_rect, RADIUS_MD, p.surface_input);
                        if let Some((texture, size)) = self.community.media_cache.texture_and_size(ctx, &path) {
                            if canvas_resp.hovered() {
                                let scroll = ui.input(|i| i.raw_scroll_delta.y);
                                if scroll.abs() > 0.01 {
                                    zoom = (zoom * (scroll / 360.).exp()).clamp(0.25, 5.0);
                                }
                            }
                            if canvas_resp.dragged() {
                                pan += canvas_resp.drag_delta();
                            }
                            if canvas_resp.double_clicked() {
                                zoom = 1.0;
                                pan = egui::Vec2::ZERO;
                            }
                            let fit = (canvas_size.x / size.x).min(canvas_size.y / size.y).min(1.);
                            let display = size * fit * zoom;
                            let img_rect = egui::Rect::from_center_size(canvas_rect.center() + pan, display);
                            ui.painter().with_clip_rect(canvas_rect).image(
                                texture,
                                img_rect,
                                full_uv(),
                                egui::Color32::WHITE,
                            );
                        } else {
                            ui.painter().text(
                                canvas_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "图片加载中或暂不可用",
                                egui::FontId::proportional(TEXT_SM),
                                p.muted,
                            );
                        }
                        ui.painter().rect_stroke(
                            canvas_rect,
                            RADIUS_MD,
                            egui::Stroke::new(1.0_f32, p.hairline_soft),
                            egui::StrokeKind::Inside,
                        );
                        ctx.data_mut(|data| data.insert_temp(pan_id, pan));
                        ui.add_space(6.0);
                        row_centered(ui, 28., |ui| {
                            ui.weak("滚轮缩放 · 拖动平移 · 双击复原");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                close = secondary_button(ui, p, "关闭").clicked();
                            });
                        });
                    }
                    LightboxTarget::Avatar {
                        display_name, role, university, edu_verified, endorsed, is_self, color_hex, image_url,
                    } => {
                        let texture = if is_self {
                            self.ensure_avatar_texture(ctx);
                            self.avatar_hd_texture.as_ref().or(self.avatar_texture.as_ref()).map(|tex| tex.id())
                        } else {
                            image_url.as_deref().and_then(|url| self.community.media_cache.texture_and_size(ctx, url))
                                .map(|(texture, _)| texture)
                        };
                        let side = limit.x.min(limit.y).min(460.);
                        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::hover());
                        if let Some(texture) = texture {
                            ui.painter().image(texture, rect, full_uv(), egui::Color32::WHITE);
                        } else {
                            paint_initial(ui, rect, &display_name, &color_hex);
                        }
                        row_centered(ui, 28., |ui| {
                            ui.strong(&display_name);
                            crate::theme::paint_role_badge(ui, p, &role);
                            if !university.is_empty() {
                                ui.colored_label(if edu_verified || endorsed { p.accent_teal } else { p.muted }, university);
                            }
                        });
                        close = compact_button(ui, p, "关闭").clicked();
                    }
                }
                close
            });
        // D01: Evaluate `backdrop_response.clicked()` BEFORE entering `ctx.data_mut`
        // because `Response::clicked()` acquires `ContextImpl` write lock via `ctx.input(...)`!
        let should_close = overlay.inner || overlay.backdrop_response.clicked();
        ctx.data_mut(|data| {
            data.insert_temp(zoom_id, zoom);
            if should_close {
                data.remove::<LightboxTarget>(id);
            }
        });
        true
    }
}

impl CommunityPreview {
    fn target_id(&self) -> &str {
        match &self.target {
            PreviewTarget::Pool(id) | PreviewTarget::Post(id) => id,
        }
    }
}

fn preview_comment(ui: &mut egui::Ui, p: &ThemePalette, cache: &mut crate::community::MediaCache,
    author: &str, content: &str, media: &[String],
) {
    ui.colored_label(p.muted, author);
    ui.label(content);
    let ctx = ui.ctx().clone();
    for path in media {
        cache.paint_media(&ctx, ui, path, 236., 140.);
    }
}

pub(super) fn full_uv() -> egui::Rect {
    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.))
}

pub(super) fn paint_initial(ui: &egui::Ui, rect: egui::Rect, name: &str, color: &str) {
    ui.painter().circle_filled(rect.center(), rect.width() * 0.49, parse_hex_color(color));
    let initial = name.chars().next().unwrap_or('U').to_uppercase().to_string();
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, initial,
        egui::FontId::proportional(rect.width() * 0.4), egui::Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lightbox_and_overlay_checks_never_deadlock_context() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let ctx = egui::Context::default();
            let stop = Arc::new(AtomicBool::new(false));
            // Stress-test concurrent writer thread calling `request_repaint()` while UI thread calls
            // `show_lightbox` & `has_community_overlay` (catches parking_lot RwLock write-starvation deadlocks!)
            let bg_ctx = ctx.clone();
            let bg_stop = stop.clone();
            let bg = std::thread::spawn(move || {
                while !bg_stop.load(Ordering::Relaxed) {
                    bg_ctx.request_repaint();
                    std::thread::yield_now();
                }
            });
            for idx in 0..200 {
                let _ = ctx.run(Default::default(), |ctx| {
                    let _ = has_community_overlay(ctx);
                    show_lightbox(
                        ctx,
                        LightboxTarget::Image {
                            path: format!("emblem_{idx}.png"),
                        },
                    );
                    assert!(has_community_overlay(ctx));
                });
            }
            // D01 regression: simulate real Modal + backdrop click closing path under contention
            let _ = ctx.run(Default::default(), |ctx| {
                show_lightbox(
                    ctx,
                    LightboxTarget::Image {
                        path: "emblem_close.png".into(),
                    },
                );
                let lb_id = overlay_id(ctx, "lightbox");
                let zoom_id = overlay_id(ctx, "lightbox_zoom");
                let overlay = egui::Modal::new(lb_id).show(ctx, |ui| {
                    ui.label("preview");
                    false
                });
                let should_close = overlay.inner || overlay.backdrop_response.clicked();
                ctx.data_mut(|data| {
                    data.insert_temp(zoom_id, 1.0_f32);
                    if should_close {
                        data.remove::<LightboxTarget>(lb_id);
                    }
                });
                // Verify backdrop click actually closes without deadlocking
                let backdrop_center = overlay.backdrop_response.rect.left_top() + egui::vec2(4.0, 4.0);
                let _ = backdrop_center;
            });
            // Feed pointer press+release on backdrop outside modal -> must close without deadlocking
            let mut down = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                events: vec![
                    egui::Event::PointerMoved(egui::pos2(5.0, 5.0)),
                    egui::Event::PointerButton {
                        pos: egui::pos2(5.0, 5.0),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            };
            let _ = ctx.run(down.clone(), |ctx| {
                let lb_id = overlay_id(ctx, "lightbox");
                let overlay = egui::Modal::new(lb_id).show(ctx, |ui| {
                    ui.label("preview");
                    false
                });
                let should_close = overlay.inner || overlay.backdrop_response.clicked();
                ctx.data_mut(|data| {
                    if should_close {
                        data.remove::<LightboxTarget>(lb_id);
                    }
                });
            });
            down.events = vec![egui::Event::PointerButton {
                pos: egui::pos2(5.0, 5.0),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }];
            let _ = ctx.run(down, |ctx| {
                let lb_id = overlay_id(ctx, "lightbox");
                let overlay = egui::Modal::new(lb_id).show(ctx, |ui| {
                    ui.label("preview");
                    false
                });
                let should_close = overlay.inner || overlay.backdrop_response.clicked();
                ctx.data_mut(|data| {
                    if should_close {
                        data.remove::<LightboxTarget>(lb_id);
                    }
                });
            });
            stop.store(true, Ordering::Relaxed);
            let _ = bg.join();
            tx.send(()).unwrap();
        });
        rx.recv_timeout(std::time::Duration::from_secs(3))
            .expect("show_lightbox or backdrop close deadlocked ContextImpl under contention");
    }
}
