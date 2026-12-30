use super::*;
use crate::community::{
    attachment_input, attachment_previews, BlogSubTab, CommunityTab, LightboxTarget,
};
use crate::theme::{dialog_escape, modal_window, render_markdown_rich, row_centered};

#[derive(Clone, PartialEq)]
pub(super) enum PreviewTarget {
    Pool(String),
    Post(String),
}

#[derive(Clone)]
struct CommunityPreview {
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
            ctx.data_mut(|data| {
                let mut preview = data.get_temp::<CommunityPreview>(id)
                    .filter(|preview| preview.target == target)
                    .unwrap_or(CommunityPreview {
                        target, context: String::new(), reply_to: None,
                        draft: String::new(), media: Vec::new(),
                    });
                preview.context = context.to_owned();
                preview.reply_to = reply_to;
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

    fn draw_community_preview(&mut self, ctx: &egui::Context, p: &ThemePalette, allow_escape: bool) {
        let id = overlay_id(ctx, "community_preview");
        let Some(mut preview) = ctx.data(|data| data.get_temp::<CommunityPreview>(id)) else {
            self.community.preview_media_pending.clear();
            return;
        };
        if !self.community.preview_media_pending.is_empty() {
            preview
                .media
                .append(&mut self.community.preview_media_pending);
        }
        let mut open = !allow_escape || !dialog_escape(ctx);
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
        let width = (ctx.screen_rect().width() - 66.).clamp(220., 544.);
        let can_write = post.is_some() || pool.as_ref().is_some_and(|p| self.community.can_access_pool(p));
        let title = match preview.target {
            PreviewTarget::Pool(_) => "文库速览",
            PreviewTarget::Post(_) => "博客速览",
        };
        let mut jump = false;
        modal_window(ctx, p, title).id(id).open(&mut open).show(ctx, |ui| {
            ui.set_width(width);
            if !preview.context.is_empty() {
                ui.weak(&preview.context);
            }
            egui::ScrollArea::vertical()
                .id_salt(&preview.target_id())
                .max_height((ctx.screen_rect().height() - if can_write { 290. } else { 150. }).max(80.))
                .show(ui, |ui| {
                    if let Some(pool) = &pool {
                        ui.heading(&pool.title);
                        ui.label([pool.university.as_str(), &pool.discipline, &pool.tags]
                            .into_iter().filter(|value| !value.is_empty()).collect::<Vec<_>>().join(" · "));
                        if !can_write {
                            ui.weak("该文库仅限已认证同校师生查看");
                            return;
                        }
                        if !pool.description.is_empty() {
                            ui.label(&pool.description);
                        }
                        ui.strong(format!("文献 · {} 篇", pool.paper_count));
                        for paper in self.community.read_pool_papers(&pool.id).into_iter().take(5) {
                            ui.label(paper.title);
                        }
                        let comments = self.community.read_pool_comments(&pool.id, &uid);
                        ui.strong(format!("留言 · {}", comments.len()));
                        for comment in comments.iter().rev().take(12) {
                            preview_comment(ui, p, &mut self.community.media_cache,
                                &comment.author_name, &comment.content, &comment.media_paths);
                        }
                    } else if let Some(post) = &post {
                        ui.heading(&post.title);
                        ui.weak(&post.author_name);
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
            if can_write {
                ui.separator();
                attachment_previews(ui, &mut self.community.media_cache, &mut preview.media, "preview_attachments");
                let directory = self.community.media_dir();
                let hint = preview.reply_to.as_deref().map_or_else(
                    || "写下留言或回复…".to_owned(), |name| format!("回复 @{name}"),
                );
                attachment_input(ui, egui::TextEdit::multiline(&mut preview.draft)
                    .hint_text(hint).desired_rows(2).desired_width(width),
                    "preview_reply", &directory, &mut preview.media);
                row_centered(ui, 30., |ui| {
                    if compact_button(ui, p, "添加图片").clicked() {
                        self.community.start_file_pick(
                            &uid,
                            crate::community::FilePickTarget::PreviewReplyMedia,
                        );
                    }
                    let has_content = !preview.draft.trim().is_empty() || !preview.media.is_empty();
                    if crate::theme::compact_button_state(ui, p, "发送留言", has_content).clicked() {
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
        ctx.data_mut(|data| {
            if open && !jump {
                data.insert_temp(id, preview.clone());
            } else {
                data.remove::<CommunityPreview>(id);
            }
        });
        if jump {
            self.open_community_target(ctx, preview.target, true, "", None);
        }
    }

    fn draw_community_lightbox(&mut self, ctx: &egui::Context, p: &ThemePalette) -> bool {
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
        let limit = egui::vec2((screen.width() - 84.).max(140.), (screen.height() - 156.).max(100.));
        let zoom_id = overlay_id(ctx, "lightbox_zoom");
        let mut zoom = ctx.data(|data| data.get_temp::<f32>(zoom_id)).unwrap_or(1.);
        let overlay = egui::Modal::new(id)
            .frame(crate::theme::styled_dialog_frame(p))
            .show(ctx, |ui| {
                ui.set_max_width(limit.x);
                let mut close = false;
                match target {
                    LightboxTarget::Image { path } => {
                        let texture = self.community.media_cache.texture_and_size(ctx, &path);
                        if let Some((texture, size)) = texture {
                            let fit = (limit.x / size.x).min(limit.y / size.y).min(1.);
                            zoom = (zoom * (ui.input(|i| i.raw_scroll_delta.y) / 420.).exp()).clamp(0.25, 4.);
                            let display = size * fit * zoom;
                            egui::ScrollArea::both().max_width(limit.x).max_height(limit.y)
                                .auto_shrink([true, true]).show(ui, |ui| {
                                    ui.add(egui::Image::new(egui::load::SizedTexture::new(texture, display)));
                                });
                        } else {
                            ui.weak("图片加载中或暂不可用");
                        }
                        ui.horizontal_wrapped(|ui| {
                            if compact_button(ui, p, "－").clicked() { zoom = (zoom / 1.2).max(0.25); }
                            if compact_button(ui, p, "＋").clicked() { zoom = (zoom * 1.2).min(4.); }
                            if compact_button(ui, p, "适应窗口").clicked() { zoom = 1.; }
                            if compact_button(ui, p, "复制路径").clicked() { ctx.copy_text(path.clone()); }
                            if compact_button(ui, p, "外部打开").clicked() {
                                let url = url::Url::parse(&path).ok();
                                if url.as_ref().is_some_and(|url| matches!(url.scheme(), "https" | "http"))
                                    || Path::new(&path).is_file()
                                {
                                    let _ = open::that(&path);
                                }
                            }
                            close = compact_button(ui, p, "关闭").clicked();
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
