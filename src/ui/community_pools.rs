//! Public library pools, contributed papers and discussion.
use super::*;
use crate::collab::community_proto::{PublicPool, PublicPoolPaper};
use crate::community::{
    attachment_input, attachment_previews, clean_pool_journal, compute_crop_uv,
    format_authors_first_and_corr, format_short_time, paint_emoji_picker, paint_pool_emblem,
    paint_university_background, pool_card_wallpaper, pool_image_wallpaper, remaining_time_label,
    BlogSubTab, CommunitySettingsTab, CommunityTab, FilePickTarget, LightboxTarget, PoolFilter,
    PoolSort,
};
use crate::theme::{
    aligned_dropdown, apply_context_menu_style, compact_button_state, ctx_menu_danger,
    ctx_menu_item, ctx_submenu, dialog_escape, field_label_fixed, form_enter, modal_window,
    row_centered, status_pill,
};

fn shorten(text: &str, limit: usize) -> String {
    if text.chars().nth(limit).is_some() {
        format!("{}…", text.chars().take(limit - 1).collect::<String>())
    } else {
        text.to_owned()
    }
}

fn tags(text: &str) -> impl Iterator<Item = &str> {
    text.split([',', '，'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn card(p: &ThemePalette, active: bool) -> egui::Frame {
    egui::Frame::NONE
        .corner_radius(RADIUS_MD)
        .inner_margin(8)
        .fill(if active {
            p.primary_tint
        } else {
            p.surface_card
        })
        .stroke(egui::Stroke::new(
            1.0_f32,
            if active { p.primary } else { p.hairline_soft },
        ))
}

// Register the card behind its controls so a click on a link or checkbox stays local.
fn clickable_card(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    active: bool,
    sense: egui::Sense,
    body: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    ui.scope_builder(egui::UiBuilder::new().sense(sense), |ui| {
        card(p, active).show(ui, body);
    })
    .response
}

fn action(ui: &mut egui::Ui, p: &ThemePalette, label: &str) -> bool {
    let clicked = ctx_menu_item(ui, p, label, None, true).clicked();
    if clicked {
        ui.close_menu();
    }
    clicked
}

fn remove_action(ui: &mut egui::Ui, p: &ThemePalette, label: &str) -> bool {
    let clicked = ctx_menu_danger(ui, p, label, None).clicked();
    if clicked {
        ui.close_menu();
    }
    clicked
}

fn field(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    label: &str,
    required: bool,
    value: &mut String,
) -> bool {
    row_centered(ui, 28., |ui| {
        field_label_fixed(ui, p, 72., label, required);
        let input = ui.add(egui::TextEdit::singleline(value).desired_width(ui.available_width()));
        form_enter(ui, &input)
    })
}

/// Interactive photo-cropper with dimmed outer mask, direct mouse-drag panning,
/// mouse-wheel zooming, and a zoom slider below.
#[allow(clippy::too_many_arguments)]
fn interactive_bg_crop_widget(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    p: &ThemePalette,
    media_cache: &mut crate::community::MediaCache,
    path: &str,
    crop_aspect: f32,
    zoom: &mut f32,
    focus_x: &mut f32,
    focus_y: &mut f32,
) {
    let Some((tex_id, src_size)) = media_cache.texture_and_size(ctx, path) else {
        ui.weak("图片加载中或暂不可用");
        return;
    };
    if src_size.x <= 0.0 || src_size.y <= 0.0 {
        return;
    }
    let canvas_w = ui.available_width().clamp(240.0, 400.0);
    let canvas_h = if crop_aspect > 1.8 { 164.0 } else { 224.0 };
    let (canvas_rect, resp) =
        ui.allocate_exact_size(egui::vec2(canvas_w, canvas_h), egui::Sense::click_and_drag());

    // Compute centered crop frame inside canvas with margin so dimmed outer image stays visible
    let max_crop_w = (canvas_w - 36.0).max(80.0);
    let max_crop_h = (canvas_h - 32.0).max(52.0);
    let (crop_w, crop_h) = if max_crop_w / max_crop_h > crop_aspect {
        (max_crop_h * crop_aspect, max_crop_h)
    } else {
        (max_crop_w, max_crop_w / crop_aspect)
    };
    let crop_rect = egui::Rect::from_center_size(canvas_rect.center(), egui::vec2(crop_w, crop_h));

    // Wheel zoom when hovered (consume scroll delta so enclosing ScrollArea doesn't jump)
    if resp.hovered() {
        let scroll_y = ctx.input(|i| i.raw_scroll_delta.y);
        if scroll_y.abs() > 0.1 {
            *zoom = (*zoom * (scroll_y / 240.0).exp()).clamp(1.0, 4.0);
            ctx.input_mut(|i| {
                i.raw_scroll_delta.y = 0.0;
                i.smooth_scroll_delta.y = 0.0;
            });
        }
    }

    let z = (*zoom).clamp(1.0, 4.0);
    *zoom = z;
    let base_scale = (crop_w / src_size.x).max(crop_h / src_size.y);
    let disp_w = (src_size.x * base_scale * z).max(crop_w);
    let disp_h = (src_size.y * base_scale * z).max(crop_h);

    if resp.dragged() {
        let delta = resp.drag_delta();
        *focus_x -= delta.x / disp_w;
        *focus_y -= delta.y / disp_h;
    }

    let (_, fx, fy) = compute_crop_uv(src_size, crop_rect.size(), z, *focus_x, *focus_y);
    *focus_x = fx;
    *focus_y = fy;

    let img_min = crop_rect.center() - egui::vec2(fx * disp_w, fy * disp_h);
    let img_rect = egui::Rect::from_min_size(img_min, egui::vec2(disp_w, disp_h));

    // Paint canvas backdrop + full panned/zoomed image clipped to canvas
    let painter = ui.painter();
    painter.rect_filled(
        canvas_rect,
        RADIUS_MD,
        egui::Color32::from_rgb(24, 24, 24),
    );
    let clipped = painter.with_clip_rect(canvas_rect);
    clipped.image(
        tex_id,
        img_rect,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );

    // Dimmed overlay outside the visible crop frame
    let mask = egui::Color32::from_black_alpha(145);
    clipped.rect_filled(
        egui::Rect::from_min_max(canvas_rect.min, egui::pos2(canvas_rect.max.x, crop_rect.min.y)),
        0.0,
        mask,
    );
    clipped.rect_filled(
        egui::Rect::from_min_max(egui::pos2(canvas_rect.min.x, crop_rect.max.y), canvas_rect.max),
        0.0,
        mask,
    );
    clipped.rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(canvas_rect.min.x, crop_rect.min.y),
            egui::pos2(crop_rect.min.x, crop_rect.max.y),
        ),
        0.0,
        mask,
    );
    clipped.rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(crop_rect.max.x, crop_rect.min.y),
            egui::pos2(canvas_rect.max.x, crop_rect.max.y),
        ),
        0.0,
        mask,
    );

    // Subtle 3x3 rule-of-thirds grid inside crop_rect
    let grid_stroke = egui::Stroke::new(0.8_f32, egui::Color32::from_white_alpha(90));
    for i in 1..=2 {
        let frac = i as f32 / 3.0;
        let x = crop_rect.left() + crop_rect.width() * frac;
        let y = crop_rect.top() + crop_rect.height() * frac;
        clipped.vline(x, crop_rect.y_range(), grid_stroke);
        clipped.hline(crop_rect.x_range(), y, grid_stroke);
    }

    // Crisp crop frame border + corner brackets
    clipped.rect_stroke(
        crop_rect,
        2.0,
        egui::Stroke::new(1.5_f32, egui::Color32::WHITE),
        egui::StrokeKind::Inside,
    );
    let corner_len = 12.0;
    let c_stroke = egui::Stroke::new(2.5_f32, p.primary);
    for (cx, cy, dx, dy) in [
        (crop_rect.left(), crop_rect.top(), 1.0, 1.0),
        (crop_rect.right(), crop_rect.top(), -1.0, 1.0),
        (crop_rect.left(), crop_rect.bottom(), 1.0, -1.0),
        (crop_rect.right(), crop_rect.bottom(), -1.0, -1.0),
    ] {
        clipped.line_segment(
            [egui::pos2(cx, cy), egui::pos2(cx + dx * corner_len, cy)],
            c_stroke,
        );
        clipped.line_segment(
            [egui::pos2(cx, cy), egui::pos2(cx, cy + dy * corner_len)],
            c_stroke,
        );
    }
    painter.rect_stroke(
        canvas_rect,
        RADIUS_MD,
        egui::Stroke::new(1.0_f32, p.hairline),
        egui::StrokeKind::Inside,
    );

    if resp.hovered() {
        ctx.set_cursor_icon(if resp.dragged() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::Grab
        });
    }

    ui.add_space(4.0);
    row_centered(ui, 26.0, |ui| {
        ui.label(egui::RichText::new("缩放").size(TEXT_SM).color(p.body));
        ui.add(
            egui::Slider::new(zoom, 1.0..=4.0)
                .step_by(0.02)
                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
        );
        if compact_button(ui, p, "重置").clicked() {
            *zoom = 1.0;
            *focus_x = 0.5;
            *focus_y = 0.5;
        }
    });
    ui.label(
        egui::RichText::new("按住图片拖动调整显示区域 · 滚轮或滑块缩放（亮框内为最终显示区域）")
            .size(TEXT_XS)
            .color(p.muted),
    );
}

fn affiliation_switch(ui: &mut egui::Ui, p: &ThemePalette, university: &str, active: &mut bool) {
    row_centered(ui, 28., |ui| {
        crate::theme::toggle_switch(ui, p, active);
        ui.label(format!("关联我的已认证高校（{university}）"));
    });
}

fn left_text(ui: &mut egui::Ui, w: f32, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.allocate_ui_with_layout(
        egui::vec2(w.max(1.), 22.),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| ui.add(egui::Label::new(text).truncate()),
    )
    .inner
}
fn pool_tags(pool: &PublicPool) -> impl Iterator<Item = &str> {
    std::iter::once(pool.discipline.trim())
        .filter(|v| !v.is_empty())
        .chain(tags(&pool.tags))
}
fn theme_status(theme: Option<&crate::collab::community_proto::UniversityTheme>) -> String {
    let emblem = theme.is_some_and(|t| {
        !t.emblem_path.is_empty() || (t.mode == "emblem" && !t.image_path.is_empty())
    });
    let custom = theme.is_some_and(|t| t.mode == "custom_image" && !t.image_path.is_empty());
    format!(
        "{} · {}",
        if emblem {
            "已有校徽"
        } else {
            "未上传校徽"
        },
        if custom {
            "校园背景"
        } else if emblem {
            "校徽背景"
        } else {
            "默认背景"
        }
    )
}

fn citation_paper(paper: &PublicPoolPaper) -> Paper {
    Paper {
        title: paper.title.clone(),
        authors: paper.authors.clone(),
        year: paper.year.clone(),
        journal: clean_pool_journal(&paper.journal),
        doi: paper.doi.clone(),
        abstract_text: paper.abstract_text.clone(),
        ..Default::default()
    }
}

impl PaperApp {
    pub(super) fn community_pools_view(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        is_zh: bool,
    ) {
        row_centered(ui, 34., |ui| {
            ui.label(
                egui::RichText::new(if is_zh {
                    "公开文库"
                } else {
                    "Public Libraries"
                })
                .size(TEXT_LG)
                .strong()
                .color(p.ink),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_create = !self.community.is_guest_readonly();
                if primary_button_state(
                    ui,
                    p,
                    if is_zh {
                        "+ 新建文库"
                    } else {
                        "+ New library"
                    },
                    can_create,
                    Some("游客仅可浏览，请先申请认证"),
                    None,
                )
                .clicked()
                {
                    self.community.show_create_pool ^= true;
                }
            });
        });
        self.pool_filters(ui, p);
        ui.separator();
        let width = ui.available_width();
        let height = ui.available_height().max(1.);
        let left = self
            .community
            .pools_left_width
            .clamp(185., (width * 0.48).max(220.));
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            ui.allocate_ui(egui::vec2(left, height), |ui| {
                ui.vertical(|ui| {
                    let bg = ui.interact(
                        ui.available_rect_before_wrap(),
                        ui.id().with("pool_bg"),
                        egui::Sense::click(),
                    );
                    bg.context_menu(|ui| {
                        apply_context_menu_style(ui, p);
                        if action(ui, p, "新建文库") {
                            self.community.show_create_pool = true;
                        }
                    });
                    egui::ScrollArea::vertical()
                        .id_salt("pool_list")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                self.pool_list(ui, p);
                            });
                        });
                });
            });
            if crate::theme::vertical_splitter(
                ui,
                "pools_vsplit",
                p,
                &mut self.community.pools_left_width,
                185.,
                (width * 0.48).max(220.),
                height,
            )
            .drag_stopped()
            {
                self.community.save_layout_prefs();
            }
            ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
                ui.vertical(|ui| {
                    let pool = self
                        .community
                        .pools
                        .iter()
                        .find(|x| Some(&x.id) == self.community.selected_pool_id.as_ref())
                        .cloned();
                    if let Some(pool) = pool {
                        self.pool_detail(ctx, ui, p, &pool);
                    } else {
                        ui.weak("选择左侧文库以查看文献和留言");
                    }
                });
            });
        });
        self.pool_dialogs(ctx, p);
        let dragging = &mut self.community.dragging_pool_paper_ids;
        if !dragging.is_empty() {
            if ctx.input(|i| {
                i.pointer.any_released()
                    || !i.pointer.primary_down()
                    || i.key_pressed(egui::Key::Escape)
            }) {
                dragging.clear();
            } else if let Some(pos) = ctx.pointer_latest_pos() {
                egui::Area::new(egui::Id::new("pool_drag_hint"))
                    .order(egui::Order::Tooltip)
                    .interactable(false)
                    .fixed_pos(pos + egui::vec2(14., 16.))
                    .show(ctx, |ui| {
                        status_pill(
                            ui,
                            &format!("拖放至左侧目录以移动 {} 篇文献", dragging.len()),
                            p.on_primary,
                            p.primary,
                            p.primary,
                        );
                    });
            }
        }
    }

    pub(super) fn reset_pool_context(&mut self) {
        let c = &mut self.community;
        c.selected_pool_folder_id = None;
        c.selected_pool_paper_id = None;
        c.selected_pool_paper_ids.clear();
        c.dragging_pool_paper_ids.clear();
        c.new_pool_folder_open = false;
        c.new_pool_folder_name.clear();
        c.editing_paper_id = None;
        c.pool_comment_draft.clear();
        c.pool_comment_media.clear();
        c.show_pool_emoji = false;
    }

    fn pool_filters(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        let c = &mut self.community;
        row_centered(ui, 28., |ui| {
            for (filter, name) in [
                (PoolFilter::All, "全部"),
                (PoolFilter::PublicOnly, "全网公开"),
                (PoolFilter::CampusVerifiedOnly, "校内私密"),
            ] {
                ui.selectable_value(&mut c.pool_filter, filter, name);
            }
            let sorts = [
                (PoolSort::ModifiedNewest, "最新修改"),
                (PoolSort::Title, "标题"),
                (PoolSort::YearNewest, "发表年份"),
                (PoolSort::Uploader, "上传者"),
            ];
            ui.label("排序");
            let current_sort_label = sorts.iter().find(|(s, _)| *s == c.pool_sort).unwrap().1;
            aligned_dropdown(ui, p, "pool_sort", 104.0, current_sort_label, |ui| {
                for (sort, label) in sorts {
                    if ctx_menu_item(ui, p, label, None, true).clicked() {
                        c.pool_sort = sort;
                        ui.memory_mut(|m| m.close_popup());
                    }
                }
            });
        });
        let choices: std::collections::BTreeSet<_> = c.pools.iter().flat_map(pool_tags).collect();
        if c.pool_tag_filter
            .as_deref()
            .is_some_and(|x| !choices.contains(x))
        {
            c.pool_tag_filter = None;
        }
        if !choices.is_empty() {
            egui::ScrollArea::horizontal()
                .id_salt("pool_tags")
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        row_centered(ui, 28., |ui| {
                            if ui
                                .selectable_label(c.pool_tag_filter.is_none(), "全部标签")
                                .clicked()
                            {
                                c.pool_tag_filter = None;
                            }
                            for tag in choices {
                                let selected = c.pool_tag_filter.as_deref() == Some(tag);
                                if ui
                                    .add(
                                        egui::Button::new(shorten(tag, 12))
                                            .corner_radius(RADIUS_PILL)
                                            .selected(selected),
                                    )
                                    .on_hover_text(tag)
                                    .clicked()
                                {
                                    c.pool_tag_filter = (!selected).then(|| tag.to_owned());
                                }
                            }
                        });
                    });
                });
        }
    }

    fn pool_list(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        let c = &self.community;
        let q = c.global_search.trim().to_lowercase();
        let pools: Vec<_> = c
            .pools
            .iter()
            .filter(|pool| {
                let campus = pool.visibility == "campus_verified";
                let visible = match c.pool_filter {
                    PoolFilter::All => true,
                    PoolFilter::PublicOnly => !campus,
                    PoolFilter::CampusVerifiedOnly => campus,
                };
                let matches_pool = q.is_empty()
                    || [
                        &pool.title,
                        &pool.discipline,
                        &pool.tags,
                        &pool.university,
                        &pool.description,
                        &pool.owner_name,
                    ]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&q))
                    || (c.selected_pool_id.as_ref() == Some(&pool.id)
                        && c.pool_papers.iter().any(|p| {
                            p.pool_id == pool.id
                                && [
                                    &p.title,
                                    &p.authors,
                                    &p.journal,
                                    &p.year,
                                    &p.contributor_name,
                                    &p.doi,
                                ]
                                .iter()
                                .any(|s| s.to_lowercase().contains(&q))
                        }));
                visible
                    && c.pool_tag_filter
                        .as_deref()
                        .is_none_or(|t| pool_tags(pool).any(|x| x == t))
                    && matches_pool
            })
            .cloned()
            .collect();
        if pools.is_empty() {
            ui.weak("暂无匹配的文库");
        }
        let uid = self.identity.user_id.clone();
        for pool in pools {
            ui.push_id(&pool.id, |ui| {
                let selected = self.community.selected_pool_id.as_ref() == Some(&pool.id);
                let allowed = self.community.can_access_pool(&pool);
                let has_folders = allowed
                    && self
                        .community
                        .all_pool_folders
                        .iter()
                        .chain(&self.community.pool_folders)
                        .any(|f| f.pool_id == pool.id);
                let expanded = self.community.expanded_pool_ids.contains(&pool.id);
                let mut toggle = false;
                let is_uni = !pool.university.trim().is_empty();
                let theme = is_uni
                    .then(|| self.community.theme_for_university(&pool.university).cloned())
                    .flatten();
                let resp = clickable_card(ui, p, selected, egui::Sense::click(), |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.x = 4.;
                    let wallpaper_slot = ui.painter().add(egui::Shape::Noop);
                    row_centered(ui, 54., |ui| {
                        if has_folders {
                            toggle = ui.small_button(if expanded {"▾"} else {"▸"}).clicked();
                        }
                        if is_uni {
                            let (icon, _) = ui.allocate_exact_size(egui::vec2(48.,48.), egui::Sense::hover());
                            ui.painter().circle_filled(icon.center(),24.,p.surface_input);
                            paint_pool_emblem(ui.ctx(),ui.painter(),icon.shrink(3.),theme.as_ref(),&mut self.community.media_cache,p.primary);
                        }
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width());
                            let title = egui::RichText::new(&pool.title).strong().color(p.ink);
                            ui.add(egui::Label::new(title).truncate()).on_hover_text(&pool.title);
                            let scope = if pool.visibility == "campus_verified" {"校内"} else {"公开"};
                            let detail = [format!("{scope} · {} 篇",pool.paper_count),pool.university.clone(),pool.discipline.clone(),pool.tags.clone()]
                                .into_iter().filter(|s| !s.trim().is_empty()).collect::<Vec<_>>().join(" · ");
                            ui.add(egui::Label::new(egui::RichText::new(&detail).small().color(p.muted)).truncate()).on_hover_text(detail);
                        });
                    });
                    let full_rect = ui.min_rect().expand(8.);
                    let wallpaper = if is_uni {
                        pool_card_wallpaper(
                            ui.ctx(), full_rect, theme.as_ref(), &mut self.community.media_cache, p,
                            self.dark_mode, selected,
                        )
                    } else {
                        pool_image_wallpaper(
                            ui.ctx(), full_rect, &pool.bg_image_path, &mut self.community.media_cache, p,
                            self.dark_mode, selected,
                        )
                    };
                    if let Some(wallpaper) = wallpaper {
                        ui.painter().set(wallpaper_slot, wallpaper);
                    }
                });
                if selected && allowed {
                    self.pool_drop_target(ui, p, &resp, None);
                    let c = &mut self.community;
                    if resp.clicked() && c.selected_pool_folder_id.is_some() {
                        c.selected_pool_folder_id = None;
                        c.selected_pool_paper_id = None;
                        c.selected_pool_paper_ids.clear();
                    } else if toggle || resp.clicked() {
                        if !c.expanded_pool_ids.remove(&pool.id) {
                            c.expanded_pool_ids.insert(pool.id.clone());
                        }
                    }
                }
                if !selected && (toggle || resp.clicked() || resp.secondary_clicked()) {
                    self.reset_pool_context();
                    let c = &mut self.community;
                    c.selected_pool_id = Some(pool.id.clone());
                    c.expanded_pool_ids.insert(pool.id.clone());
                    c.pool_folders.clear();
                    c.pool_papers.clear();
                    c.pool_comments.clear();
                    if allowed {
                        c.load_pool_folders(&pool.id);
                        c.load_pool_papers(&pool.id);
                        c.load_pool_comments(&pool.id, &uid);
                    }
                }
                resp.context_menu(|ui| {
                    apply_context_menu_style(ui, p);
                    if action(
                        ui,
                        p,
                        if self.community.is_bookmarked("pool", &pool.id) {
                            "取消收藏"
                        } else {
                            "收藏文库"
                        },
                    ) {
                        self.bookmark_pool(&pool);
                    }
                    let can_contribute = allowed && self.community.can_contribute_to_pool(&pool);
                    if can_contribute && action(ui, p, "新建子目录") {
                        self.community.new_pool_folder_open = true;
                    }
                    if self.community.can_edit_pool_background(&pool, &uid)
                        && action(ui, p, "自定义背景")
                    {
                        let c = &mut self.community;
                        c.pool_bg_modal_pool_id = Some(pool.id.clone());
                        c.pool_bg_image_draft = pool.bg_image_path.clone();
                        c.pool_bg_zoom = 1.0;
                        c.pool_bg_focus_x = 0.5;
                        c.pool_bg_focus_y = 0.5;
                    }
                    if !self.community.is_guest_readonly()
                        && (pool.owner_id == uid || self.community.is_dev_admin)
                    {
                        if action(ui, p, "编辑文库") {
                            let c = &mut self.community;
                            c.editing_pool_id = Some(pool.id.clone());
                            c.edit_pool_title = pool.title.clone();
                            c.edit_pool_desc = pool.description.clone();
                            c.edit_pool_discipline = pool.discipline.clone();
                            c.edit_pool_tags = pool.tags.clone();
                            c.edit_pool_bind_uni = c.pool_affiliation() == Some(pool.university.as_str());
                        }
                        if remove_action(ui, p, "删除文库") {
                            self.community.delete_pool(&pool.id, &uid);
                            self.reset_pool_context();
                        }
                    }
                });
                if allowed
                    && self.community.selected_pool_id.as_ref() == Some(&pool.id)
                    && self.community.expanded_pool_ids.contains(&pool.id)
                    && !self.community.pool_folders.is_empty()
                {
                    self.pool_folder_tree(ui, p, &pool);
                }
                ui.add_space(4.);
            });
        }
    }

    fn pool_folder_tree(&mut self, ui: &mut egui::Ui, p: &ThemePalette, pool: &PublicPool) {
        let uid = self.identity.user_id.clone();
        let previous = self.community.selected_pool_folder_id.clone();
        let folders = self.community.pool_folders.clone();
        let mut stack: Vec<_> = folders
            .iter()
            .rev()
            .filter(|f| f.parent_id.is_none())
            .map(|f| (f, 0usize))
            .collect();
        while let Some((folder, depth)) = stack.pop() {
            let children: Vec<_> = folders
                .iter()
                .filter(|f| f.parent_id.as_ref() == Some(&folder.id))
                .collect();
            ui.push_id(&folder.id, |ui| {
                let active = self.community.selected_pool_folder_id.as_ref() == Some(&folder.id);
                let key = ui.id().with("expanded");
                let mut expanded = ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false));
                let row = ui
                    .scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
                        egui::Frame::NONE
                            .fill(if active {
                                p.primary_tint
                            } else {
                                egui::Color32::TRANSPARENT
                            })
                            .corner_radius(RADIUS_MD)
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                row_centered(ui, 26., |ui| {
                                    ui.spacing_mut().item_spacing.x = 3.;
                                    if depth > 0 {
                                        ui.add_space(
                                            (depth as f32 * 12.).min(ui.available_width() * 0.2),
                                        );
                                    }
                                    if !children.is_empty()
                                        && ui
                                            .small_button(if expanded { "▾" } else { "▸" })
                                            .clicked()
                                    {
                                        expanded = !expanded;
                                    }
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(16., 16.),
                                        egui::Sense::hover(),
                                    );
                                    paint_icon(ui.painter(), rect, Icon::Folder, [p.primary,p.accent_teal,p.warning,p.muted][depth%4]);
                                    let blogs =
                                        self.community.blog_count_for_folder(&pool.id, &folder.id);
                                    left_text(
                                        ui,
                                        ui.available_width() - if blogs > 0 { 68. } else { 0. },
                                        &folder.name,
                                    )
                                    .on_hover_text(&folder.name);
                                    if blogs > 0 {
                                        status_pill(
                                            ui,
                                            &format!("{blogs} 博客"),
                                            p.accent_teal,
                                            p.surface_input,
                                            p.hairline_soft,
                                        );
                                    }
                                });
                            });
                    })
                    .response;
                if row.clicked() {
                    expanded = !active || !expanded;
                    self.community.selected_pool_folder_id = Some(folder.id.clone());
                }
                ui.data_mut(|d| d.insert_temp(key, expanded));
                if expanded {
                    stack.extend(children.into_iter().rev().map(|child| (child, depth + 1)));
                }
                let can_contribute = self.community.can_contribute_to_pool(pool);
                if can_contribute {
                    self.pool_drop_target(ui, p, &row, Some(folder.id.clone()));
                    row.context_menu(|ui| {
                        apply_context_menu_style(ui, p);
                        if action(ui,p,"新建子目录") {
                            self.community.selected_pool_folder_id=Some(folder.id.clone());
                            self.community.new_pool_folder_open=true;
                            ui.data_mut(|d| d.insert_temp(key,true));
                        }
                        if remove_action(ui, p, "删除子目录") {
                            self.community.delete_pool_folder(&folder.id, &uid);
                        }
                    });
                }
            });
        }
        let c = &mut self.community;
        if c.selected_pool_folder_id != previous {
            c.selected_pool_paper_ids.clear();
            c.selected_pool_paper_id = None;
        }
    }
    // move_pool_papers changes only folder_id, so drops belong to the source pool.
    fn pool_drop_target(
        &mut self,
        ui: &egui::Ui,
        p: &ThemePalette,
        row: &egui::Response,
        folder: Option<String>,
    ) {
        let c = &mut self.community;
        if c.dragging_pool_paper_ids.is_empty() || !row.contains_pointer() {
            return;
        }
        ui.painter().rect(
            row.rect,
            RADIUS_MD,
            p.primary_tint.gamma_multiply(0.48),
            egui::Stroke::new(1.0_f32, p.primary),
            egui::StrokeKind::Inside,
        );
        if ui.ctx().input(|i| i.pointer.any_released()) {
            let ids = std::mem::take(&mut c.dragging_pool_paper_ids);
            c.move_pool_papers(&ids, folder, &self.identity.user_id);
        }
    }

    fn pool_detail(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        pool: &PublicPool,
    ) {
        let uid = self.identity.user_id.clone();
        let uname = self.identity.user_name.clone();
        if !self.community.can_access_pool(pool) {
            ui.heading(&pool.title);
            ui.label(format!("仅限已通过 {} 高校认证的成员访问", pool.university));
            if primary_button(ui, p, "前往高校认证").clicked() {
                self.community.show_settings_modal = true;
                self.community.settings_tab = CommunitySettingsTab::Verification;
            }
            return;
        }
        // A deep link from a blog may change pools without visiting the folder list.
        if self
            .community
            .selected_pool_folder_id
            .as_ref()
            .is_some_and(|id| {
                !self
                    .community
                    .pool_folders
                    .iter()
                    .any(|f| f.pool_id == pool.id && &f.id == id)
            })
        {
            self.community.selected_pool_folder_id = None;
        }
        let pdfs: Vec<_> = ctx
            .input(|i| i.raw.dropped_files.clone())
            .into_iter()
            .filter_map(|f| f.path)
            .filter(|path| {
                path.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            })
            .collect();
        if !pdfs.is_empty() {
            self.community
                .upload_pdf_paths_to_pool(&pool.id, pdfs, &uid, &uname);
        }
        let folder = self.community.selected_pool_folder_id.clone();
        let folder_name = self
            .community
            .pool_folders
            .iter()
            .find(|f| Some(&f.id) == folder.as_ref())
            .map(|f| f.name.clone());
        let paper_q = self.community.global_search.trim().to_lowercase();
        let mut papers: Vec<_> = self
            .community
            .pool_papers
            .iter()
            .filter(|x| {
                x.pool_id == pool.id
                    && x.folder_id == folder
                    && (paper_q.is_empty()
                        || [
                            &x.title,
                            &x.authors,
                            &x.journal,
                            &x.year,
                            &x.contributor_name,
                            &x.doi,
                        ]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&paper_q)))
            })
            .cloned()
            .collect();
        match self.community.pool_sort {
            PoolSort::ModifiedNewest => papers.sort_by(|a, b| b.updated_at.cmp(&a.updated_at)),
            PoolSort::YearNewest => papers.sort_by(|a, b| b.year.cmp(&a.year)),
            PoolSort::Title => papers.sort_by_cached_key(|x| x.title.to_lowercase()),
            PoolSort::Uploader => papers.sort_by_cached_key(|x| x.contributor_name.to_lowercase()),
        }
        let visible: HashSet<_> = papers.iter().map(|x| &x.id).collect();
        self.community
            .selected_pool_paper_ids
            .retain(|id| visible.contains(id));
        let selected = papers
            .iter()
            .find(|x| Some(&x.id) == self.community.selected_pool_paper_id.as_ref());
        if selected.is_none() {
            self.community.selected_pool_paper_id = None;
        }
        if !ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
            let targets: Vec<String> = if !self.community.selected_pool_paper_ids.is_empty() {
                self.community
                    .selected_pool_paper_ids
                    .iter()
                    .cloned()
                    .collect()
            } else if let Some(sel_id) = self.community.selected_pool_paper_id.clone() {
                vec![sel_id]
            } else {
                Vec::new()
            };
            let allowed = !targets.is_empty()
                && (pool.owner_id == uid
                    || papers
                        .iter()
                        .filter(|x| targets.contains(&x.id))
                        .all(|x| x.contributor_id == uid));
            if allowed {
                self.community.delete_pool_papers(&targets, &uid);
            }
        }
        let uni = pool.university.trim();
        let active_vote = self
            .community
            .theme_proposals
            .iter()
            .any(|v| v.university == uni && v.status == "active");
        let select_all = !ctx.wants_keyboard_input()
            && ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::A));
        let mut show_vote = false;
        row_centered(ui, 32., |ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let ids = &mut self.community.selected_pool_paper_ids;
            let all = !papers.is_empty() && ids.len() == papers.len();
            let checkbox = clean_checkbox(ui, p, all, !all && !ids.is_empty());
            let label = ui.add(egui::Label::new("全选").sense(egui::Sense::click()));
            if select_all || checkbox.clicked() || label.clicked() {
                if all && !select_all {
                    ids.clear();
                } else {
                    ids.extend(papers.iter().map(|x| x.id.clone()));
                }
            }
            if !ids.is_empty() {
                ui.label(format!("已选 {} 篇", ids.len()));
                if ui.small_button("×").on_hover_text("取消选择").clicked() {
                    ids.clear();
                }
            }
            let saved = self.community.is_bookmarked("pool", &pool.id);
            if compact_button(ui, p, if saved { "★" } else { "☆" })
                .on_hover_text(if saved {
                    "取消收藏"
                } else {
                    "收藏文库"
                })
                .clicked()
            {
                self.bookmark_pool(pool);
            }
            let is_guest = self.community.is_guest_readonly();
            let can_contribute = self.community.can_contribute_to_pool(pool);
            let denied_reason = (!can_contribute)
                .then(|| self.community.pool_contribute_denied_reason(pool));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_button_state(
                    ui,
                    p,
                    "上传 PDF",
                    can_contribute,
                    denied_reason.as_deref(),
                    None,
                )
                .clicked()
                {
                    self.community.upload_pdfs_to_pool(&pool.id, &uid, &uname);
                }
                if compact_button_state(ui, p, "写博客", !is_guest && selected.is_some())
                    .on_disabled_hover_text(if is_guest {
                        "游客仅可浏览，请先申请认证"
                    } else {
                        "请先选中一篇文献"
                    })
                    .clicked()
                {
                    if let Some(paper) = selected {
                        self.pool_blog(paper);
                    }
                }
                let folder_btn = compact_button_state(ui, p, "新建子目录", can_contribute);
                let folder_btn = if let Some(msg) = denied_reason.as_deref() {
                    folder_btn.on_disabled_hover_text(msg)
                } else {
                    folder_btn
                };
                if folder_btn.clicked() {
                    self.community.new_pool_folder_open = true;
                }
            });
        });
        let can_edit_normal_bg = self.community.can_edit_pool_background(pool, &uid);
        if !uni.is_empty() || folder_name.is_some() || can_edit_normal_bg {
            row_centered(ui, 28., |ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                if let Some(name) = &folder_name {
                    if compact_button(ui, p, "返回").on_hover_text(name).clicked()
                        || (!ctx.wants_keyboard_input() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE,egui::Key::Backspace))) {
                        self.community.selected_pool_folder_id = self.community.pool_folders.iter().find(|f|Some(&f.id)==folder.as_ref()).and_then(|f|f.parent_id.clone());
                        self.community.selected_pool_paper_id = None;
                        self.community.selected_pool_paper_ids.clear();
                    }
                }
                let path = [folder_name.as_deref().unwrap_or(""), uni]
                    .into_iter()
                    .filter(|x| !x.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                if uni.is_empty() {
                    if !path.is_empty() {
                        left_text(
                            ui,
                            (ui.available_width() - if can_edit_normal_bg { 104. } else { 0. }).max(60.),
                            egui::RichText::new(&path).small().color(p.muted),
                        )
                        .on_hover_text(&path);
                    }
                    if can_edit_normal_bg {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if compact_button(ui, p, "文库背景").clicked() {
                                let c = &mut self.community;
                                c.pool_bg_modal_pool_id = Some(pool.id.clone());
                                c.pool_bg_image_draft = pool.bg_image_path.clone();
                                c.pool_bg_zoom = 1.0;
                                c.pool_bg_focus_x = 0.5;
                                c.pool_bg_focus_y = 0.5;
                            }
                        });
                    }
                    return;
                }
                let uni_theme = self.community.theme_for_university(uni).cloned();
                let emblem_path =
                    crate::community::university_emblem_path(uni_theme.as_ref()).map(str::to_owned);
                left_text(ui,ui.available_width()-260.,egui::RichText::new(&path).small().color(p.muted)).on_hover_text(&path);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    show_vote = compact_button(
                        ui,
                        p,
                        if active_vote {
                            "背景投票中"
                        } else {
                            "高校背景"
                        },
                    )
                    .clicked();
                    if compact_button_state(
                        ui,
                        p,
                        "上传校徽",
                        self.community.can_vote_university_theme(uni),
                    )
                    .clicked()
                    {
                        self.community
                            .upload_university_emblem(&pool.university, &uid);
                    }
                    if compact_button_state(ui, p, "预览校徽", emblem_path.is_some()).clicked() {
                        if let Some(ep) = emblem_path {
                            super::community_overlays::show_lightbox(
                                ctx,
                                LightboxTarget::Image { path: ep },
                            );
                        }
                    }
                });
            });
        }
        if show_vote {
            let c = &mut self.community;
            if c.theme_vote_uni != uni {
                c.theme_vote_uni = uni.to_owned();
                c.theme_vote_image_draft.clear();
                c.theme_vote_desc_draft.clear();
                c.theme_vote_target_mode = "custom_image".into();
                c.theme_vote_duration_hours = 72;
            }
            c.show_theme_vote_modal = true;
        }
        let avail_h = ui.available_height();
        let right_w = ui.available_width();
        let max_h = (avail_h * 0.55).max(160.);
        let collapsed = self.community.pools_comments_collapsed;
        let bottom = if collapsed {
            0.
        } else {
            self.community.pools_comments_height.clamp(100., max_h)
        };
        let paper_h = (avail_h - bottom - 7. - 2. * ui.spacing().item_spacing.y).max(1.);
        ui.allocate_ui(egui::vec2(right_w, paper_h), |ui| {
            ui.vertical(|ui| {
                ui.set_height(paper_h);
                let bg = ui.interact(
                    ui.available_rect_before_wrap(),
                    ui.id().with("papers_bg"),
                    egui::Sense::click(),
                );
                bg.context_menu(|ui| {
                    apply_context_menu_style(ui, p);
                    if self.community.can_contribute_to_pool(pool) {
                        if action(ui, p, "上传 PDF") {
                            self.community.upload_pdfs_to_pool(&pool.id, &uid, &uname);
                        }
                        if action(ui, p, "新建子目录") {
                            self.community.new_pool_folder_open = true;
                        }
                    }
                    if action(ui, p, "刷新") {
                        self.community.reload_local(&uid);
                    }
                });
                egui::ScrollArea::vertical()
                    .id_salt(("pool_detail", &pool.id, &folder))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            if !pool.description.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&pool.description).color(p.muted),
                                    )
                                    .wrap(),
                                );
                            }
                            let children=self.community.pool_folders.iter().filter(|f|f.parent_id==folder).cloned().collect::<Vec<_>>();
                            let empty=children.is_empty() && papers.is_empty();
                            for child in children {
                                let row=ui.add_sized([ui.available_width(),30.],egui::Button::new(format!("▸  {}",child.name)).frame(false));
                                self.pool_drop_target(ui,p,&row,Some(child.id.clone()));
                                if row.clicked(){
                                    self.community.selected_pool_folder_id=Some(child.id);
                                    self.community.selected_pool_paper_ids.clear();
                                    self.community.selected_pool_paper_id=None;
                                    self.community.expanded_pool_ids.insert(pool.id.clone());
                                }
                            }
                            if empty {
                                ui.weak("暂无文献，可拖入 PDF 文件上传");
                            }
                            for paper in papers {
                                ui.push_id(&paper.id, |ui| {
                                    self.pool_paper_card(ctx, ui, p, pool, &paper)
                                });
                            }
                        });
                    });
            });
        });
        if collapsed { return; }
        if crate::theme::horizontal_splitter(
            ui,
            "pools_hsplit",
            p,
            &mut self.community.pools_comments_height,
            100.,
            max_h,
            right_w,
        )
        .drag_stopped()
        {
            self.community.save_layout_prefs();
        }
        if !collapsed {
            egui::ScrollArea::vertical()
                .id_salt(("pool_comments", &pool.id))
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.vertical(|ui| self.pool_discussion(ctx, ui, p, pool));
                });
        }
    }

    fn pool_blog(&mut self, paper: &PublicPoolPaper) {
        let c = &mut self.community;
        c.tab = CommunityTab::Blog;
        c.blog_sub_tab = BlogSubTab::Compose;
        c.editing_post_id = None;
        c.editing_post_base_version = None;
        c.editing_post_attachments_loaded = true;
        c.editing_post_conflict = None;
        c.editing_post_orig_content = None;
        c.new_post_title = format!("《{}》阅读笔记", paper.title);
        c.new_post_pool_id = Some(paper.pool_id.clone());
        c.new_post_folder_id = paper
            .folder_id
            .clone()
            .or_else(|| c.selected_pool_folder_id.clone());
        c.new_post_folder_name = c
            .pool_folders
            .iter()
            .chain(&c.all_pool_folders)
            .find(|f| f.pool_id == paper.pool_id && Some(&f.id) == c.new_post_folder_id.as_ref())
            .map(|f| f.name.clone())
            .unwrap_or_default();
        c.blog_editor_state.reset(&c.new_post_body);
        c.new_post_ref_paper_title = paper.title.clone();
        c.new_post_notify_user = Some(paper.contributor_name.clone());
    }

    fn read_pool_pdf(&mut self, paper: &PublicPoolPaper) {
        match self.open_community_pdf(
            &paper.id,
            &paper.title,
            &paper.doi,
            &paper.sha256,
            &paper.pdf_path,
        ) {
            Ok(()) => self.community.record_history(
                "paper",
                &paper.id,
                &paper.title,
                &self.identity.user_id,
            ),
            Err(err) => self.community.set_feedback(false, err),
        }
    }

    fn import_pool_papers(&mut self, papers: &[PublicPoolPaper], collection: Option<i64>) {
        // Keep a matching local PDF and its annotations intact when adding it to another collection.
        let result = (|| -> rusqlite::Result<()> {
            let tx = self.db.transaction()?;
            for paper in papers {
                let id: i64 = tx.query_row(
                "INSERT INTO papers(title,authors,year,journal,doi,abstract_text,pdf_path,file_hash)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,NULLIF(?8,''))
                 ON CONFLICT(file_hash) DO UPDATE SET deleted_at=NULL,
                    pdf_path=CASE WHEN papers.pdf_path='' THEN excluded.pdf_path ELSE papers.pdf_path END
                 RETURNING id",
                params![
                    paper.title, paper.authors, paper.year, clean_pool_journal(&paper.journal), paper.doi,
                    paper.abstract_text, paper.pdf_path, paper.sha256
                ],
                |r| r.get(0),
            )?;
                if let Some(cid) = collection {
                    tx.execute(
                    "INSERT OR IGNORE INTO paper_collections(paper_id,collection_id) VALUES(?1,?2)",
                    params![id, cid],
                )?;
                }
            }
            tx.commit()
        })();
        match result
            .map_err(|err| err.to_string())
            .and_then(|_| self.reload())
        {
            Ok(()) => self
                .community
                .set_feedback(true, format!("已收入个人文库，共 {} 篇", papers.len())),
            Err(err) => self.community.set_feedback(false, err),
        }
    }

    fn bookmark_pool(&mut self, pool: &PublicPool) {
        self.community.toggle_universal_bookmark(
            "pool",
            &pool.id,
            &pool.title,
            &pool.university,
            Some(&pool.id),
            &self.identity.user_id,
        );
    }
    fn pool_author(&mut self, ui: &mut egui::Ui, id: &str, name: &str) {
        if ui.link(name).clicked() {
            self.community.open_user_profile_window(
                Some(id.to_owned()),
                name,
                &self.identity.user_id,
                &self.identity.user_name,
            );
        }
    }

    fn pool_paper_card(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        pool: &PublicPool,
        paper: &PublicPoolPaper,
    ) {
        let selected = self.community.selected_pool_paper_id.as_ref() == Some(&paper.id);
        let mut read = false;
        let resp = clickable_card(ui, p, selected, egui::Sense::click_and_drag(), |ui| {
            ui.set_min_width(ui.available_width());
            row_centered(ui, 28., |ui| {
                let ids = &mut self.community.selected_pool_paper_ids;
                let checked = ids.contains(&paper.id);
                if clean_checkbox(ui, p, checked, false).clicked() {
                    if checked {
                        ids.remove(&paper.id);
                    } else {
                        ids.insert(paper.id.clone());
                    }
                }
                left_text(
                    ui,
                    ui.available_width() - 144.,
                    egui::RichText::new(&paper.title).strong().color(p.ink),
                )
                .on_hover_text(&paper.title);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if compact_button(ui, p, "收入文库").clicked() {
                        self.import_pool_papers(std::slice::from_ref(paper), None);
                    }
                    read = compact_button(ui, p, "阅读").clicked();
                });
            });
            let meta = [
                format_authors_first_and_corr(&paper.authors),
                clean_pool_journal(&paper.journal),
                paper.year.clone(),
            ]
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            if !meta.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(meta).small().color(p.body)).wrap());
            }
            row_centered(ui, 21., |ui| {
                self.pool_author(ui, &paper.contributor_id, &paper.contributor_name);
                crate::theme::paint_role_badge(ui, p, &paper.contributor_role);
                let discs = self.community.public_discussions_for_paper(paper);
                if !discs.is_empty() {
                    let popup = ui.make_persistent_id(("paper_discussions", &paper.id));
                    let badge = ui.add(
                        egui::Button::new(
                            egui::RichText::new(format!("💬 {} 讨论组", discs.len()))
                                .small()
                                .color(p.primary),
                        )
                        .corner_radius(RADIUS_PILL)
                        .fill(p.primary_tint),
                    );
                    if badge.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(popup));
                    }
                    egui::popup_below_widget(
                        ui,
                        popup,
                        &badge,
                        egui::PopupCloseBehavior::CloseOnClickOutside,
                        |ui| {
                            ui.set_width(310.);
                            egui::ScrollArea::vertical()
                                .max_height(246.)
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        for meta in discs {
                                            row_centered(ui, 28., |ui| {
                                                left_text(
                                                    ui,
                                                    ui.available_width() - 184.,
                                                    &meta.group_name,
                                                )
                                                .on_hover_text(&meta.group_name);
                                                ui.weak(format!("{} 人", meta.member_count));
                                                status_pill(
                                                    ui,
                                                    "公开",
                                                    p.primary,
                                                    p.primary_tint,
                                                    p.primary_tint,
                                                );
                                                if compact_button(ui, p, "进入讨论").clicked() {
                                                    self.select_group(&meta.group_id, None, false);
                                                    self.community.tab = CommunityTab::Discussions;
                                                    ui.memory_mut(|m| m.close_popup());
                                                }
                                            });
                                        }
                                    });
                                });
                        },
                    );
                }
                ui.weak(format_short_time(if paper.updated_at.is_empty() {
                    &paper.created_at
                } else {
                    &paper.updated_at
                }));
            });
        });
        if resp.drag_started() {
            let c = &mut self.community;
            c.dragging_pool_paper_ids = if c.selected_pool_paper_ids.contains(&paper.id) {
                c.selected_pool_paper_ids.iter().cloned().collect()
            } else {
                vec![paper.id.clone()]
            };
        }
        if resp.clicked() || resp.secondary_clicked() || read {
            self.community.selected_pool_paper_id = Some(paper.id.clone());
        }
        if resp.double_clicked() || read {
            self.read_pool_pdf(paper);
        }
        resp.context_menu(|ui| {
            apply_context_menu_style(ui, p);
            let uid = self.identity.user_id.clone();
            if action(ui, p, "打开阅读 (PDF)") {
                self.read_pool_pdf(paper);
            }
            let checked = &self.community.selected_pool_paper_ids;
            let target_papers: Vec<PublicPoolPaper> =
                if checked.len() > 1 && checked.contains(&paper.id) {
                    self.community
                        .pool_papers
                        .iter()
                        .filter(|x| x.pool_id == pool.id && checked.contains(&x.id))
                        .cloned()
                        .collect()
                } else {
                    vec![paper.clone()]
                };
            let ids: Vec<_> = target_papers.iter().map(|x| x.id.clone()).collect();
            let suffix = if ids.len() > 1 {
                format!(" ({} 篇)", ids.len())
            } else {
                String::new()
            };
            if !suffix.is_empty() {
                ui.set_min_width(232.);
            }
            ctx_submenu(
                ui,
                p,
                ("pool_import", &paper.id),
                &format!("收入我的文库{suffix}"),
                |ui| {
                    if action(ui, p, "仅加入文库") {
                        self.import_pool_papers(&target_papers, None);
                    }
                    egui::ScrollArea::vertical()
                        .max_height(280.)
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                for collection in self.collections.clone() {
                                    if action(ui, p, &collection.name) {
                                        self.import_pool_papers(
                                            &target_papers,
                                            Some(collection.id),
                                        );
                                    }
                                }
                            });
                        });
                },
            );
            let saved = target_papers
                .iter()
                .all(|x| self.community.is_bookmarked("paper", &x.id));
            let label = if saved {
                "取消收藏"
            } else {
                "收藏文献"
            };
            if action(ui, p, &format!("{label}{suffix}")) {
                for x in &target_papers {
                    if self.community.is_bookmarked("paper", &x.id) == saved {
                        self.community.toggle_universal_bookmark(
                            "paper",
                            &x.id,
                            &x.title,
                            &x.authors,
                            Some(&pool.id),
                            &uid,
                        );
                    }
                }
            }
            ctx_submenu(
                ui,
                p,
                ("pool_bind", &paper.id),
                &format!("关联到讨论组{suffix}"),
                |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(280.)
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                if self.groups.is_empty() {
                                    ui.weak("暂无讨论组");
                                }
                                for group in &self.groups {
                                    if action(ui, p, &group.name) {
                                        for x in &target_papers {
                                            self.community.bind_paper_to_discussion(
                                                &group.id,
                                                &x.title,
                                                &x.doi,
                                                &x.sha256,
                                                Some(&pool.id),
                                                Some(&x.id),
                                                &uid,
                                            );
                                        }
                                    }
                                }
                            });
                        });
                },
            );
            if action(ui, p, "写博客讨论此文献") {
                self.pool_blog(paper);
            }
            let can_contribute = self.community.can_contribute_to_pool(pool);
            if can_contribute {
                if ctx_menu_item(
                    ui,
                    p,
                    &format!("联网补全元数据{suffix}"),
                    None,
                    !self.community.enriching_pool_papers,
                )
                .clicked()
                {
                    self.community
                        .start_batch_enrich_pool_papers(target_papers.clone());
                    ui.close_menu();
                }
                if action(ui, p, "编辑文献信息…") {
                    let c = &mut self.community;
                    c.editing_paper_id = Some(paper.id.clone());
                    c.edit_paper_title = paper.title.clone();
                    c.edit_paper_authors = paper.authors.clone();
                    c.edit_paper_year = paper.year.clone();
                    c.edit_paper_journal = paper.journal.clone();
                    c.edit_paper_doi = paper.doi.clone();
                }
                ctx_submenu(
                    ui,
                    p,
                    ("pool_move", &paper.id),
                    &format!("移动到子目录{suffix}"),
                    |ui| {
                        if action(ui, p, "根目录") {
                            self.community.move_pool_papers(&ids, None, &uid);
                        }
                        egui::ScrollArea::vertical()
                            .max_height(280.)
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    for f in self.community.pool_folders.clone() {
                                        if action(ui, p, &f.name) {
                                            self.community.move_pool_papers(&ids, Some(f.id), &uid);
                                        }
                                    }
                                });
                            });
                    },
                );
            }
            if action(ui, p, &format!("复制引用 (GB/T 7714){suffix}")) {
                ctx.copy_text(
                    target_papers
                        .iter()
                        .map(|x| format_reference(&citation_paper(x), CitationStyle::GbT7714))
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            if action(ui, p, &format!("复制 BibTeX{suffix}")) {
                ctx.copy_text(
                    target_papers
                        .iter()
                        .map(|x| bibtex_for(&citation_paper(x)))
                        .collect::<Vec<_>>()
                        .join("\n\n"),
                );
            }
            if can_contribute
                && (pool.owner_id == uid
                    || self.community.is_dev_admin
                    || target_papers.iter().all(|x| x.contributor_id == uid))
                && remove_action(ui, p, &format!("删除文献{suffix}"))
            {
                self.community.delete_pool_papers(&ids, &uid);
            }
        });
    }

    fn pool_discussion(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        pool: &PublicPool,
    ) {
        let uid = self.identity.user_id.clone();
        let uname = self.identity.user_name.clone();
        for c in self.community.pool_comments.clone() {
            if c.pool_id != pool.id {
                continue;
            }
            ui.push_id(&c.id, |ui| {
                let mut reply = false;
                let resp = clickable_card(ui, p, false, egui::Sense::click(), |ui| {
                    ui.set_min_width(ui.available_width());
                    row_centered(ui, 24., |ui| {
                        self.pool_author(ui, &c.author_id, &c.author_name);
                        crate::theme::paint_role_badge(ui, p, &c.author_role);
                        ui.colored_label(
                            if c.author_edu_verified {
                                p.accent_teal
                            } else {
                                p.muted
                            },
                            &c.author_university,
                        );
                        ui.weak(format_short_time(&c.created_at));
                    });
                    if !c.content.is_empty() {
                        ui.add(egui::Label::new(&c.content).wrap());
                    }
                    for path in &c.media_paths {
                        self.community
                            .media_cache
                            .paint_media(ctx, ui, path, 220., 160.);
                    }
                    row_centered(ui, 24., |ui| {
                        let color = if c.liked_by_me { p.error } else { p.muted };
                        if icon_button(ui, Icon::Heart, color, p.surface_card, None, 22.)
                            .on_hover_text("点赞")
                            .clicked()
                        {
                            self.community.toggle_comment_like(
                                &c.id,
                                &c.author_name,
                                &uid,
                                &uname,
                                None,
                                Some(&pool.id),
                            );
                        }
                        ui.colored_label(color, c.likes_count.to_string());
                        reply = ui.link("回复").clicked();
                    });
                });
                resp.context_menu(|ui| {
                    apply_context_menu_style(ui, p);
                    if action(ui, p, "复制留言") {
                        ctx.copy_text(c.content.clone());
                    }
                    reply |= action(ui, p, "回复");
                    if (c.author_id == uid || pool.owner_id == uid)
                        && remove_action(ui, p, "删除留言")
                    {
                        self.community.delete_pool_comment(&c.id, &uid);
                    }
                });
                if reply {
                    self.community
                        .pool_comment_draft
                        .insert_str(0, &format!("@{} ", c.author_name));
                }
            });
        }
        let c = &mut self.community;
        attachment_previews(ui, &mut c.media_cache, &mut c.pool_comment_media, ("pool_attachments", &pool.id));
        paint_emoji_picker(
            ctx,
            ui,
            p,
            &mut c.media_cache,
            &mut c.pool_comment_draft,
            &mut c.pool_comment_media,
            &mut c.show_pool_emoji,
            ("pool_emoji", &pool.id),
        );
        row_centered(ui, 52., |ui| {
            let directory = c.media_dir();
            let width = (ui.available_width() - 148.).max(60.);
            attachment_input(ui, egui::TextEdit::multiline(&mut c.pool_comment_draft)
                .desired_rows(2).desired_width(width), ("pool_comment", &pool.id),
                &directory, &mut c.pool_comment_media);
            if icon_button(
                ui,
                Icon::Smile,
                if c.show_pool_emoji {
                    p.primary
                } else {
                    p.muted
                },
                p.surface_card,
                None,
                24.,
            )
            .on_hover_text("表情")
            .clicked()
            {
                c.show_pool_emoji ^= true;
            }
            if icon_button(ui, Icon::Image, p.muted, p.surface_card, None, 24.)
                .on_hover_text("添加图片或 GIF")
                .clicked()
            {
                c.start_file_pick(&uid, FilePickTarget::PoolCommentMedia);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_button(ui, p, "发送").clicked() {
                    c.add_pool_comment(&pool.id, &uid, &uname);
                    c.show_pool_emoji = false;
                }
            });
        });
    }

    pub(super) fn pool_theme_vote_dialog(&mut self, ctx: &egui::Context, p: &ThemePalette) {
        let c = &mut self.community;
        let uni = c.theme_vote_uni.clone();
        let uid = &self.identity.user_id;
        let uname = &self.identity.user_name;
        let dark = self.dark_mode;
        let eligible = c.can_vote_university_theme(&uni);
        let mut open = !dialog_escape(ctx);
        let width = (ctx.screen_rect().width() - 60.).clamp(240., 476.);
        modal_window(ctx, p, "高校文库背景 · 校内投票")
            .open(&mut open)
            .default_width(width)
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.strong(&uni);
                egui::ScrollArea::vertical()
                    .id_salt(("theme_votes", &uni))
                    .max_height((ctx.screen_rect().height() - 168.).clamp(180., 660.))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            let theme = c.theme_for_university(&uni).cloned();
                            let preview = |ui: &mut egui::Ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width().min(320.), 60.),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect(
                                    rect,
                                    RADIUS_MD,
                                    p.surface_card,
                                    egui::Stroke::new(1.0_f32, p.hairline_soft),
                                    egui::StrokeKind::Inside,
                                );
                                rect
                            };
                            row_centered(ui, 28., |ui| {
                                let emblem_path =
                                    crate::community::university_emblem_path(theme.as_ref())
                                        .map(str::to_owned);
                                if let Some(path) = emblem_path.as_deref() {
                                    let (r,response)=ui.allocate_exact_size(egui::vec2(28.,28.),egui::Sense::click());
                                    paint_pool_emblem(ctx,ui.painter(),r,theme.as_ref(),&mut c.media_cache,p.primary);
                                    if response.on_hover_text("点击放大预览校徽").clicked(){
                                        super::community_overlays::show_lightbox(ctx,LightboxTarget::Image{path:path.into()});
                                    }
                                }
                                ui.weak(theme_status(theme.as_ref()));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if compact_button_state(ui, p, "上传校徽", eligible).clicked() {
                                        c.upload_university_emblem(&uni, uid);
                                    }
                                    if compact_button_state(ui, p, "预览", emblem_path.is_some()).clicked() {
                                        if let Some(path) = emblem_path {
                                            super::community_overlays::show_lightbox(
                                                ctx,
                                                LightboxTarget::Image { path },
                                            );
                                        }
                                    }
                                });
                            });
                            if !eligible {
                                ui.weak(format!("需通过{uni}认证才能上传校徽或参与背景投票"));
                            }
                            let rect = preview(ui);
                            paint_university_background(
                                ctx,
                                ui.painter(),
                                rect,
                                &uni,
                                theme.as_ref(),
                                &mut c.media_cache,
                                p,
                                dark,
                            );
                            let proposals: Vec<_> = c
                                .theme_proposals
                                .iter()
                                .filter(|prop| prop.university == uni && prop.status == "active")
                                .cloned()
                                .collect();
                            if !proposals.is_empty() {
                                ui.separator();
                                ui.strong("校内投票");
                            }
                            for prop in proposals {
                                ui.push_id(&prop.id, |ui| {
                                    card(p, false).show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        let active = prop.status == "active";
                                        let mode = if prop.target_mode == "custom_image" {
                                            "更换校园背景图"
                                        } else {
                                            "恢复默认校徽"
                                        };
                                        let state = match prop.status.as_str() {
                                            "active" => {
                                                ctx.request_repaint_after(
                                                    std::time::Duration::from_secs(1),
                                                );
                                                remaining_time_label(&prop.expires_at)
                                            }
                                            "approved" => "已通过".to_owned(),
                                            _ => "未通过".to_owned(),
                                        };
                                        row_centered(ui, 24., |ui| {
                                            ui.strong(mode);
                                            ui.label(shorten(&prop.proposer_name, 12))
                                                .on_hover_text(&prop.proposer_name);
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.colored_label(p.primary, state);
                                                },
                                            );
                                        });
                                        if !prop.description.trim().is_empty() {
                                            ui.add(egui::Label::new(&prop.description).wrap());
                                        }
                                        let rect = preview(ui);
                                        if prop.target_mode == "custom_image" {
                                            if !c.media_cache.paint_cover(
                                                ctx,
                                                ui.painter(),
                                                rect,
                                                &prop.image_path,
                                                255,
                                                dark,
                                            ) {
                                                ui.weak("图片暂不可用");
                                            }
                                        } else {
                                            paint_university_background(
                                                ctx,
                                                ui.painter(),
                                                rect,
                                                &uni,
                                                None,
                                                &mut c.media_cache,
                                                p,
                                                dark,
                                            );
                                        }
                                        let total = prop.yes_votes + prop.no_votes;
                                        ui.label(format!(
                                            "赞成 {} / 反对 {}",
                                            prop.yes_votes, prop.no_votes
                                        ));
                                        ui.add(
                                            egui::ProgressBar::new(
                                                prop.yes_votes as f32 / total.max(1) as f32,
                                            )
                                            .fill(p.primary)
                                            .desired_height(5.),
                                        );
                                        if active && eligible {
                                            row_centered(ui, 28., |ui| {
                                                for (approve, label) in
                                                    [(true, "赞成"), (false, "反对")]
                                                {
                                                    if ui
                                                        .selectable_label(
                                                            prop.my_vote == Some(approve),
                                                            label,
                                                        )
                                                        .clicked()
                                                    {
                                                        c.cast_theme_vote(&prop.id, approve, uid);
                                                    }
                                                }
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        if ui
                                                            .small_button(
                                                                egui::RichText::new(
                                                                    "立即模拟截止结算",
                                                                )
                                                                .color(p.muted),
                                                            )
                                                            .clicked()
                                                        {
                                                            c.force_settle_theme_proposal(
                                                                &prop.id, uid,
                                                            );
                                                        }
                                                    },
                                                );
                                            });
                                        }
                                    });
                                });
                            }
                            ui.separator();
                            if !eligible {
                                return;
                            }
                            ui.strong("发起新投票");
                            let mut custom = c.theme_vote_target_mode == "custom_image";
                            row_centered(ui, 28., |ui| {
                                crate::theme::toggle_switch(ui, p, &mut custom);
                                ui.label(if custom { "自定义校园背景图" } else { "仅保留校徽图标" });
                            });
                            c.theme_vote_target_mode = if custom { "custom_image" } else { "emblem" }.into();
                            if custom {
                                if compact_button(ui, p, "选择图片…").clicked() {
                                    c.start_file_pick(uid, FilePickTarget::UniversityThemeImage);
                                }
                                if !c.theme_vote_image_draft.is_empty() {
                                    ui.add_space(6.0);
                                    let path_snap = c.theme_vote_image_draft.clone();
                                    interactive_bg_crop_widget(
                                        ctx,
                                        ui,
                                        p,
                                        &mut c.media_cache,
                                        &path_snap,
                                        3.6,
                                        &mut c.theme_vote_zoom,
                                        &mut c.theme_vote_focus_x,
                                        &mut c.theme_vote_focus_y,
                                    );
                                }
                            }
                            field(ui, p, "说明", false, &mut c.theme_vote_desc_draft);
                            row_centered(ui, 28., |ui| {
                                ui.label("投票时长");
                                for (hours, label) in [(24, "24 小时"), (72, "3 天"), (168, "7 天")]
                                {
                                    ui.selectable_value(
                                        &mut c.theme_vote_duration_hours,
                                        hours,
                                        label,
                                    );
                                }
                            });
                            if primary_button_state(
                                ui,
                                p,
                                "发起校内限时投票",
                                !custom || !c.theme_vote_image_draft.is_empty(),
                                Some("请先选择背景图片"),
                                None,
                            )
                            .clicked()
                            {
                                let path = if custom {
                                    match c.crop_theme_draft(){
                                        Ok(path)=>path,
                                        Err(e)=>{ c.set_feedback(false,e);return; }
                                    }
                                } else {
                                    String::new()
                                };
                                c.create_theme_proposal(
                                    &uni,
                                    &c.theme_vote_target_mode.clone(),
                                    &path,
                                    &c.theme_vote_desc_draft.clone(),
                                    c.theme_vote_duration_hours,
                                    uid,
                                    uname,
                                );
                            }
                        });
                    });
            });
        c.show_theme_vote_modal = open;
    }

    fn pool_dialogs(&mut self, ctx: &egui::Context, p: &ThemePalette) {
        let uid = &self.identity.user_id;
        let c = &mut self.community;
        let window = |title: &'static str| modal_window(ctx, p, title).default_width(360.);
        if let Some(bg_pool_id) = c.pool_bg_modal_pool_id.clone() {
            let target_pool = c
                .pools
                .iter()
                .find(|pool| pool.id == bg_pool_id && c.can_edit_pool_background(pool, uid))
                .cloned();
            let mut open = target_pool.is_some() && !dialog_escape(ctx);
            if let Some(pool) = target_pool {
                let width = (ctx.screen_rect().width() - 60.).clamp(260., 460.);
                modal_window(ctx, p, "自定义文库背景")
                    .open(&mut open)
                    .default_width(width)
                    .show(ctx, |ui| {
                        ui.set_width(width);
                        ui.vertical(|ui| {
                            ui.strong(&pool.title);
                            ui.add_space(6.0);
                            row_centered(ui, 28.0, |ui| {
                                if compact_button(ui, p, "选择背景图片…").clicked() {
                                    c.start_file_pick(
                                        uid,
                                        FilePickTarget::PoolBackgroundImage {
                                            pool_id: pool.id.clone(),
                                        },
                                    );
                                }
                                if !pool.bg_image_path.is_empty()
                                    && compact_button(ui, p, "恢复默认背景").clicked()
                                {
                                    if c.set_pool_background(&pool.id, "", uid) {
                                        c.pool_bg_image_draft.clear();
                                        c.pool_bg_modal_pool_id = None;
                                    }
                                }
                            });
                            if !c.pool_bg_image_draft.is_empty() {
                                ui.add_space(8.0);
                                let path_snap = c.pool_bg_image_draft.clone();
                                interactive_bg_crop_widget(
                                    ctx,
                                    ui,
                                    p,
                                    &mut c.media_cache,
                                    &path_snap,
                                    3.6,
                                    &mut c.pool_bg_zoom,
                                    &mut c.pool_bg_focus_x,
                                    &mut c.pool_bg_focus_y,
                                );
                            } else {
                                ui.add_space(6.0);
                                ui.weak("尚未选择背景图片，选择后可拖动裁剪并缩放");
                            }
                            ui.add_space(10.0);
                            row_centered(ui, 30.0, |ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if primary_button_state(
                                            ui,
                                            p,
                                            "保存背景",
                                            !c.pool_bg_image_draft.is_empty(),
                                            Some("请先选择背景图片"),
                                            None,
                                        )
                                        .clicked()
                                        {
                                            match c.crop_pool_bg_draft() {
                                                Ok(cropped) => {
                                                    if c.set_pool_background(&pool.id, &cropped, uid) {
                                                        c.pool_bg_modal_pool_id = None;
                                                    }
                                                }
                                                Err(e) => c.set_feedback(false, e),
                                            }
                                        }
                                        if secondary_button(ui, p, "取消").clicked() {
                                            c.pool_bg_modal_pool_id = None;
                                        }
                                    },
                                );
                            });
                        });
                    });
            }
            if !open {
                c.pool_bg_modal_pool_id = None;
            }
        }
        if c.show_create_pool {
            let mut open = !dialog_escape(ctx);
            window("新建文库").open(&mut open).show(ctx, |ui| {
                let mut enter = field(ui, p, "名称", true, &mut c.new_pool_title);
                enter |= field(ui, p, "学科类别", false, &mut c.new_pool_discipline);
                enter |= field(ui, p, "研究方向", false, &mut c.new_pool_tags);
                enter |= field(ui, p, "简介", false, &mut c.new_pool_desc);
                if c.profile.edu_verified {
                    row_centered(ui, 28., |ui| {
                        crate::theme::toggle_switch(ui, p, &mut c.new_pool_campus_only);
                        ui.label("仅限本校师生可见");
                    });
                } else {
                    c.new_pool_campus_only = false;
                }
                if let Some(uni) = c.pool_affiliation().map(str::to_owned) {
                    if !c.new_pool_campus_only {
                        affiliation_switch(ui, p, &uni, &mut c.new_pool_bind_uni);
                    }
                }
                row_centered(ui, 30., |ui| {
                    if primary_button(ui, p, "创建").clicked() || enter {
                        c.create_pool(uid, &self.identity.user_name);
                        if !c.show_create_pool {
                            c.selected_pool_paper_id = None;
                            c.selected_pool_paper_ids.clear();
                        }
                    }
                    if secondary_button(ui, p, "取消").clicked() {
                        c.show_create_pool = false;
                    }
                });
            });
            c.show_create_pool &= open;
        }
        if let Some(id) = c.editing_pool_id.clone() {
            let pool = c.pools.iter().find(|pool| pool.id == id && pool.owner_id == *uid).cloned();
            let mut open = pool.is_some() && !dialog_escape(ctx);
            if let Some(pool) = pool {
                window("编辑文库").open(&mut open).show(ctx, |ui| {
                    let mut enter = field(ui, p, "名称", true, &mut c.edit_pool_title);
                    enter |= field(ui, p, "学科类别", false, &mut c.edit_pool_discipline);
                    enter |= field(ui, p, "研究方向", false, &mut c.edit_pool_tags);
                    enter |= field(ui, p, "简介", false, &mut c.edit_pool_desc);
                    let can_change_affiliation = pool.visibility != "campus_verified"
                        && c.pool_affiliation().is_some_and(|uni| pool.university.is_empty() || pool.university == uni);
                    let affiliation = if can_change_affiliation {
                        let uni = c.pool_affiliation().unwrap_or_default().to_owned();
                        affiliation_switch(ui, p, &uni, &mut c.edit_pool_bind_uni);
                        Some(if c.edit_pool_bind_uni { uni } else { String::new() })
                    } else {
                        None
                    };
                    row_centered(ui, 30., |ui| {
                        if primary_button(ui, p, "保存").clicked() || enter {
                            c.update_pool_full(
                                &id,
                                &c.edit_pool_title.clone(),
                                &c.edit_pool_desc.clone(),
                                &c.edit_pool_discipline.clone(),
                                &c.edit_pool_tags.clone(),
                                affiliation.as_deref(),
                                uid,
                            );
                        }
                        if secondary_button(ui, p, "取消").clicked() {
                            c.editing_pool_id = None;
                        }
                    });
                });
            }
            if !open {
                c.editing_pool_id = None;
            }
        }
        let Some(pool_id) = c
            .pools
            .iter()
            .find(|pool| Some(&pool.id) == c.selected_pool_id.as_ref() && c.can_access_pool(pool))
            .map(|pool| pool.id.clone())
        else {
            return;
        };
        if c.new_pool_folder_open {
            let mut open = !dialog_escape(ctx);
            window("新建子目录").open(&mut open).show(ctx, |ui| {
                let enter = field(ui, p, "名称", true, &mut c.new_pool_folder_name);
                row_centered(ui, 30., |ui| {
                    if primary_button(ui, p, "创建").clicked() || enter {
                        c.create_pool_folder(&pool_id, c.selected_pool_folder_id.clone(), &c.new_pool_folder_name.clone(), uid);
                    }
                    if secondary_button(ui, p, "取消").clicked() {
                        c.new_pool_folder_open = false;
                        c.new_pool_folder_name.clear();
                    }
                });
            });
            if !open {
                c.new_pool_folder_open = false;
                c.new_pool_folder_name.clear();
            }
        }
        if let Some(id) = c.editing_paper_id.clone() {
            if !c.pool_papers.iter().any(|x| x.id == id && x.pool_id == pool_id) {
                c.editing_paper_id = None;
                return;
            }
            let mut open = !dialog_escape(ctx);
            window("编辑文献信息").open(&mut open).show(ctx, |ui| {
                let mut enter = field(ui, p, "标题", true, &mut c.edit_paper_title);
                enter |= field(ui, p, "作者", false, &mut c.edit_paper_authors);
                enter |= field(ui, p, "年份", false, &mut c.edit_paper_year);
                enter |= field(ui, p, "期刊", false, &mut c.edit_paper_journal);
                enter |= field(ui, p, "DOI", false, &mut c.edit_paper_doi);
                row_centered(ui, 30., |ui| {
                    if primary_button(ui, p, "保存").clicked() || enter {
                        c.update_pool_paper(
                            &id,
                            &c.edit_paper_title.clone(),
                            &c.edit_paper_authors.clone(),
                            &c.edit_paper_year.clone(),
                            &c.edit_paper_journal.clone(),
                            &c.edit_paper_doi.clone(),
                            uid,
                        );
                    }
                    if secondary_button(ui, p, "取消").clicked() {
                        c.editing_paper_id = None;
                    }
                });
            });
            if !open {
                c.editing_paper_id = None;
            }
        }
    }
}
