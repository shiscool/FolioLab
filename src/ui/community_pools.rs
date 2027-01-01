//! Public library pools, contributed papers and discussion.
use super::*;
use crate::collab::community_proto::{PoolMemberInfo, PublicPool, PublicPoolPaper};
use crate::community::{
    attachment_input_with_ctrl_enter, attachment_previews, clean_pool_journal, compute_crop_uv,
    format_authors_first_and_corr, format_short_time, paint_pool_emblem,
    paint_university_background, pool_card_wallpaper, pool_image_wallpaper, remaining_time_label,
    BlogSubTab, CommunitySettingsTab, CommunityTab, FilePickTarget, LightboxTarget, MessageCategory,
    PoolFilter, PoolSort,
};
use crate::theme::{
    aligned_dropdown, apply_context_menu_style, compact_button_state, ctx_menu_danger,
    ctx_menu_item, ctx_menu_sep, ctx_submenu, dialog_escape, field_label_fixed, form_enter,
    modal_window, row_centered, status_pill,
};

enum MemberAction {
    Message(String),
    Mention(String),
    Poke(String),
    ToggleFollow(String, String),
    ViewProfile(String, String),
    EditProfile,
    CopyName(String),
}

fn member_context_menu(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    is_zh: bool,
    member: &PoolMemberInfo,
    is_self: bool,
    following: bool,
    action: &mut Option<MemberAction>,
) {
    apply_context_menu_style(ui, p);
    let name = member.display_name.clone();
    if !is_self {
        if ctx_menu_item(
            ui,
            p,
            if is_zh { "发消息" } else { "Message" },
            None,
            true,
        )
        .clicked()
        {
            *action = Some(MemberAction::Message(name.clone()));
            ui.close_menu();
        }
        if ctx_menu_item(ui, p, if is_zh { "@TA" } else { "@Mention" }, None, true).clicked() {
            *action = Some(MemberAction::Mention(name.clone()));
            ui.close_menu();
        }
        if ctx_menu_item(ui, p, if is_zh { "戳一戳" } else { "Poke" }, None, true).clicked() {
            *action = Some(MemberAction::Poke(name.clone()));
            ui.close_menu();
        }
        if ctx_menu_item(
            ui,
            p,
            if following {
                if is_zh { "取消关注" } else { "Unfollow" }
            } else if is_zh {
                "关注"
            } else {
                "Follow"
            },
            None,
            true,
        )
        .clicked()
        {
            *action = Some(MemberAction::ToggleFollow(
                member.user_id.clone(),
                name.clone(),
            ));
            ui.close_menu();
        }
        ctx_menu_sep(ui, p);
    }
    if ctx_menu_item(
        ui,
        p,
        if is_zh { "查看资料" } else { "View profile" },
        None,
        true,
    )
    .clicked()
    {
        *action = Some(MemberAction::ViewProfile(
            member.user_id.clone(),
            name.clone(),
        ));
        ui.close_menu();
    }
    if is_self
        && ctx_menu_item(
            ui,
            p,
            if is_zh { "编辑资料与主页" } else { "Edit profile" },
            None,
            true,
        )
        .clicked()
    {
        *action = Some(MemberAction::EditProfile);
        ui.close_menu();
    }
    if ctx_menu_item(
        ui,
        p,
        if is_zh { "复制用户名" } else { "Copy username" },
        None,
        true,
    )
    .clicked()
    {
        *action = Some(MemberAction::CopyName(name));
        ui.close_menu();
    }
}

fn card_divider(ui: &mut egui::Ui, p: &ThemePalette) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 9.0),
        egui::Sense::hover(),
    );
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        egui::Stroke::new(1.0_f32, p.hairline_soft),
    );
}

fn card_info_row(ui: &mut egui::Ui, p: &ThemePalette, label: &str, value: &str) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_sized(
            [58.0, 18.0],
            egui::Label::new(
                egui::RichText::new(label)
                    .size(11.5)
                    .color(p.muted_soft),
            )
            .selectable(false),
        );
        ui.vertical(|ui| {
            ui.set_width(ui.available_width().max(40.0));
            ui.add(
                egui::Label::new(
                    egui::RichText::new(value)
                        .size(TEXT_SM)
                        .color(p.body),
                )
                .wrap()
                .selectable(false),
            );
        });
    });
}

fn card_action_button(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    label: &str,
    primary: bool,
    width: f32,
) -> egui::Response {
    let (fill, text, stroke) = if primary {
        (p.primary, p.on_primary, egui::Stroke::NONE)
    } else {
        (
            p.surface_input,
            p.ink,
            egui::Stroke::new(1.0_f32, p.hairline),
        )
    };
    ui.add_sized(
        [width, 30.0],
        egui::Button::new(
            egui::RichText::new(label)
                .size(TEXT_SM)
                .color(text),
        )
        .fill(fill)
        .stroke(stroke)
        .corner_radius(egui::CornerRadius::same(7)),
    )
}

fn show_member_card(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    is_zh: bool,
    member: &PoolMemberInfo,
    is_self: bool,
    avatar: Option<egui::TextureId>,
    profile: &crate::collab::community_proto::VerificationProfile,
) -> Option<MemberAction> {
    let card_p = p.opaque();
    let mut action = None;
    egui::Frame::NONE
        .fill(card_p.canvas)
        .stroke(egui::Stroke::new(1.0_f32, card_p.hairline))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(16, 14))
        .shadow(egui::epaint::Shadow {
            offset: [0, 10],
            blur: 26,
            spread: 0,
            color: egui::Color32::from_black_alpha(52),
        })
        .show(ui, |ui| {
            ui.set_width(296.0);
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            row_centered(ui, 56.0, |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let (av, _) = ui.allocate_exact_size(
                    egui::vec2(50.0, 50.0),
                    egui::Sense::hover(),
                );
                let color = if member.user_color.is_empty() {
                    card_p.accent_teal
                } else {
                    parse_hex_color(&member.user_color)
                };
                if let Some(texture) = avatar {
                    ui.painter().add(
                        egui::epaint::RectShape::filled(
                            av,
                            egui::CornerRadius::same(25),
                            egui::Color32::WHITE,
                        )
                        .with_texture(
                            texture,
                            egui::Rect::from_min_max(
                                egui::pos2(0.0, 0.0),
                                egui::pos2(1.0, 1.0),
                            ),
                        ),
                    );
                } else {
                    ui.painter().circle_filled(av.center(), 25.0, color);
                    let initial = member
                        .display_name
                        .chars()
                        .next()
                        .unwrap_or('U')
                        .to_uppercase()
                        .to_string();
                    ui.painter().text(
                        av.center(),
                        egui::Align2::CENTER_CENTER,
                        initial,
                        egui::FontId::proportional(19.0),
                        egui::Color32::WHITE,
                    );
                }
                if member.online {
                    let dot = egui::pos2(av.right() - 3.0, av.bottom() - 3.0);
                    ui.painter().circle_filled(dot, 6.5, card_p.canvas);
                    ui.painter().circle_filled(dot, 4.2, card_p.success);
                }
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        ui.label(
                            egui::RichText::new(&member.display_name)
                                .size(16.0)
                                .strong()
                                .color(card_p.ink),
                        );
                        if member.is_owner {
                            status_pill(
                                ui,
                                if is_zh { "创建者" } else { "Owner" },
                                card_p.warning,
                                card_p.warning_tint,
                                card_p.warning_tint,
                            );
                        } else if member.is_admin {
                            status_pill(
                                ui,
                                if is_zh { "管理员" } else { "Admin" },
                                card_p.accent_teal,
                                card_p.accent_teal_tint,
                                card_p.accent_teal_tint,
                            );
                        }
                        if !member.academic_role.is_empty() {
                            crate::theme::paint_role_badge(ui, &card_p, &member.academic_role);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let (dot, _) = ui.allocate_exact_size(
                            egui::vec2(7.0, 7.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().circle_filled(
                            dot.center(),
                            3.0,
                            if member.online {
                                card_p.success
                            } else {
                                card_p.muted_soft
                            },
                        );
                        ui.label(
                            egui::RichText::new(if member.online {
                                if is_zh { "在线" } else { "Online" }
                            } else if is_zh {
                                "离线"
                            } else {
                                "Offline"
                            })
                            .size(TEXT_XS)
                            .color(if member.online {
                                card_p.success
                            } else {
                                card_p.muted
                            }),
                        );
                    });
                });
            });

            card_divider(ui, &card_p);
            let primary_role = if !profile.academic_role.trim().is_empty() {
                profile.academic_role.trim().to_owned()
            } else {
                member.academic_role.trim().to_owned()
            };
            let mut any_info = false;
            let info_fields: [(&str, String); 7] = [
                (if is_zh { "身份" } else { "Role" }, primary_role),
                (
                    if is_zh { "学校" } else { "School" },
                    profile.display_university().trim().to_owned(),
                ),
                (
                    if is_zh { "院系" } else { "Dept." },
                    profile.self_department.trim().to_owned(),
                ),
                (
                    if is_zh { "实验室" } else { "Lab" },
                    profile.lab_name.trim().to_owned(),
                ),
                (
                    if is_zh { "所在地" } else { "Location" },
                    profile.location.trim().to_owned(),
                ),
                (
                    if is_zh { "签名" } else { "Bio" },
                    profile.bio.trim().to_owned(),
                ),
                (
                    if is_zh { "方向" } else { "Interests" },
                    profile
                        .research_interests
                        .split([',', '，', ';', '；', '、', '|'])
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · "),
                ),
            ];
            for (label, value) in info_fields {
                if !value.is_empty() {
                    any_info = true;
                    card_info_row(ui, &card_p, label, &value);
                }
            }
            if !any_info {
                ui.label(
                    egui::RichText::new(if is_zh {
                        "暂无更多公开资料"
                    } else {
                        "No extra public details"
                    })
                    .size(TEXT_XS)
                    .color(card_p.muted),
                );
            }

            card_divider(ui, &card_p);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let btn_w = ((ui.available_width() - 8.0) * 0.5).max(80.0);
                if is_self {
                    if card_action_button(
                        ui,
                        &card_p,
                        if is_zh { "编辑资料" } else { "Edit" },
                        true,
                        btn_w,
                    )
                    .clicked()
                    {
                        action = Some(MemberAction::EditProfile);
                    }
                    if card_action_button(
                        ui,
                        &card_p,
                        if is_zh { "查看主页" } else { "Profile" },
                        false,
                        btn_w,
                    )
                    .clicked()
                    {
                        action = Some(MemberAction::ViewProfile(
                            member.user_id.clone(),
                            member.display_name.clone(),
                        ));
                    }
                } else {
                    if card_action_button(
                        ui,
                        &card_p,
                        if is_zh { "发消息" } else { "Message" },
                        true,
                        btn_w,
                    )
                    .clicked()
                    {
                        action = Some(MemberAction::Message(member.display_name.clone()));
                    }
                    if card_action_button(
                        ui,
                        &card_p,
                        if is_zh { "查看资料" } else { "Profile" },
                        false,
                        btn_w,
                    )
                    .clicked()
                    {
                        action = Some(MemberAction::ViewProfile(
                            member.user_id.clone(),
                            member.display_name.clone(),
                        ));
                    }
                }
            });
        });
    action
}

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
        ui.memory_mut(|m| m.close_popup());
    }
    clicked
}

fn remove_action(ui: &mut egui::Ui, p: &ThemePalette, label: &str) -> bool {
    let clicked = ctx_menu_danger(ui, p, label, None).clicked();
    if clicked {
        ui.close_menu();
        ui.memory_mut(|m| m.close_popup());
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
    let base_scale = (crop_w / src_size.x).max(crop_h / src_size.y);
    let fit_scale = (crop_w / src_size.x).min(crop_h / src_size.y);
    let min_zoom = (fit_scale / base_scale).clamp(0.30, 1.0);
    if resp.hovered() {
        let scroll_y = ctx.input(|i| i.raw_scroll_delta.y);
        if scroll_y.abs() > 0.1 {
            *zoom = (*zoom * (scroll_y / 240.0).exp()).clamp(min_zoom, 4.0);
            ctx.input_mut(|i| {
                i.raw_scroll_delta.y = 0.0;
                i.smooth_scroll_delta.y = 0.0;
            });
        }
    }

    let z = (*zoom).clamp(min_zoom, 4.0);
    *zoom = z;
    let disp_w = (src_size.x * base_scale * z).max(16.0);
    let disp_h = (src_size.y * base_scale * z).max(16.0);

    if resp.dragged() {
        let delta = resp.drag_delta();
        *focus_x -= delta.x / disp_w;
        *focus_y -= delta.y / disp_h;
    }

    let (fx, fy) = if z >= 1.0 {
        let (_, fx, fy) = compute_crop_uv(src_size, crop_rect.size(), z, *focus_x, *focus_y);
        (fx, fy)
    } else {
        ((*focus_x).clamp(0.0, 1.0), (*focus_y).clamp(0.0, 1.0))
    };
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
            egui::Slider::new(zoom, min_zoom..=4.0)
                .step_by(0.02)
                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
        );
        if compact_button(ui, p, "铺满裁切").on_hover_text("默认推荐：铺满长条无黑边断层").clicked() {
            *zoom = 1.0;
            *focus_x = 0.5;
            *focus_y = 0.5;
        }
        if compact_button(ui, p, "羽化完整图").on_hover_text("Steam 风格：完整画面 + 边缘模糊羽化融合").clicked() {
            *zoom = min_zoom;
            *focus_x = 0.5;
            *focus_y = 0.5;
        }
    });
    ui.label(
        egui::RichText::new("拖动调整构图 · 滚轮缩放（默认铺满无断层，缩小可启用 Steam 风边缘羽化）")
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
        |ui| ui.add(egui::Label::new(text).truncate().selectable(false)),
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
                let btn = ui
                    .add_enabled_ui(can_create, |ui| {
                        icon_button(
                            ui,
                            Icon::Plus,
                            if can_create { p.on_primary } else { p.muted_soft },
                            p.primary_hover,
                            Some(if can_create { p.primary } else { p.surface_input }),
                            28.0,
                        )
                    })
                    .inner
                    .on_hover_text(if is_zh { "新建文库" } else { "New library" })
                    .on_disabled_hover_text(if is_zh {
                        "游客仅可浏览，请先申请认证"
                    } else {
                        "Guests can only browse; verify to create"
                    });
                if btn.clicked() {
                    self.community.show_create_pool ^= true;
                }
            });
        });
        self.pool_filters(ui, p, is_zh);
        ui.add_space(8.0);
        let width = ui.available_width();
        let height = ui.available_height().max(1.);
        let left = self
            .community
            .pools_left_width
            .clamp(196., (width * 0.34).clamp(210., 280.));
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
                196.,
                (width * 0.34).clamp(210., 280.),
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
                        self.pool_detail(ctx, ui, p, &pool, is_zh);
                    } else {
                        ui.weak(if is_zh {
                            "选择左侧文库以查看文献和留言"
                        } else {
                            "Select a library on the left to browse papers and comments"
                        });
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
        c.new_pool_folder_note.clear();
        c.editing_folder_id = None;
        c.editing_paper_id = None;
        c.show_pool_emoji = false;
    }

    fn pool_filters(&mut self, ui: &mut egui::Ui, p: &ThemePalette, is_zh: bool) {
        let c = &mut self.community;
        row_centered(ui, 28., |ui| {
            for (filter, name) in [
                (PoolFilter::All, if is_zh { "全部" } else { "All" }),
                (PoolFilter::UniversityOnly, if is_zh { "学校" } else { "Schools" }),
                (PoolFilter::OtherOnly, if is_zh { "其他" } else { "Other" }),
                (PoolFilter::MySchoolOnly, if is_zh { "我的" } else { "Mine" }),
            ] {
                ui.selectable_value(&mut c.pool_filter, filter, name);
            }
            let sorts = [
                (PoolSort::ModifiedNewest, if is_zh { "最新修改" } else { "Recently Updated" }),
                (PoolSort::Title, if is_zh { "标题" } else { "Title" }),
                (PoolSort::YearNewest, if is_zh { "发表年份" } else { "Year" }),
                (PoolSort::Uploader, if is_zh { "上传者" } else { "Uploader" }),
            ];
            ui.label(if is_zh { "排序" } else { "Sort" });
            let current_sort_label = sorts.iter().find(|(s, _)| *s == c.pool_sort).unwrap().1;
            aligned_dropdown(ui, p, "pool_sort", 112.0, current_sort_label, |ui| {
                for (sort, label) in sorts {
                    if ctx_menu_item(ui, p, label, None, true).clicked() {
                        c.pool_sort = sort;
                        ui.memory_mut(|m| m.close_popup());
                    }
                }
            });
            // Only show user-configured followed disciplines from Community Preferences inline
            if !c.pref_followed_disciplines.is_empty() {
                ui.add_space(6.0);
                for tag in c.pref_followed_disciplines.clone() {
                    let selected = c.pool_tag_filter.as_deref() == Some(tag.as_str());
                    if ui
                        .add(
                            egui::Button::new(shorten(&tag, 10))
                                .corner_radius(RADIUS_PILL)
                                .selected(selected),
                        )
                        .on_hover_text(&tag)
                        .clicked()
                    {
                        c.pool_tag_filter = (!selected).then_some(tag);
                    }
                }
            }
        });
    }

    fn pool_list(&mut self, ui: &mut egui::Ui, p: &ThemePalette) {
        let c = &self.community;
        let q = c.global_search.trim().to_lowercase();
        let my_uni = c.pool_affiliation().map(str::to_owned);
        let mut pools: Vec<_> = c
            .pools
            .iter()
            .filter(|pool| {
                let is_uni = !pool.university.trim().is_empty();
                let is_my_school = is_uni
                    && (c.can_vote_university_theme(&pool.university)
                        || my_uni.as_deref() == Some(pool.university.trim()));
                let visible = match c.pool_filter {
                    PoolFilter::All => true,
                    PoolFilter::UniversityOnly => is_uni,
                    PoolFilter::OtherOnly => !is_uni,
                    PoolFilter::MySchoolOnly => is_my_school,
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
                        .is_none_or(|t| pool_tags(pool).any(|x| x.eq_ignore_ascii_case(t)))
                    && matches_pool
            })
            .cloned()
            .collect();
        // Sort: University pools ALWAYS first, then higher activity first, then newest
        pools.sort_by(|a, b| {
            let a_uni = !a.university.trim().is_empty();
            let b_uni = !b.university.trim().is_empty();
            b_uni
                .cmp(&a_uni)
                .then_with(|| c.pool_activity_score(b).cmp(&c.pool_activity_score(a)))
                .then_with(|| b.created_at.cmp(&a.created_at))
        });
        if pools.is_empty() {
            ui.weak("暂无匹配的文库");
        }
        let uid = self.identity.user_id.clone();
        ui.spacing_mut().item_spacing.y = 4.0;
        for pool in pools {
            ui.push_id(&pool.id, |ui| {
                let selected = self.community.selected_pool_id.as_ref() == Some(&pool.id);
                let allowed = self.community.can_access_pool(&pool);
                let is_uni = !pool.university.trim().is_empty();
                let is_host = is_uni && self.community.can_vote_university_theme(&pool.university);
                let theme = is_uni
                    .then(|| self.community.theme_for_university(&pool.university).cloned())
                    .flatten();
                let custom_icon = (!is_uni)
                    .then(|| self.community.pool_icon_for(&pool.id))
                    .flatten();
                let resp = clickable_card(ui, p, selected, egui::Sense::click(), |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.x = 8.;
                    let wallpaper_slot = ui.painter().add(egui::Shape::Noop);
                    let card_hovered = ui.rect_contains_pointer(ui.max_rect());
                    row_centered(ui, 52., |ui| {
                        let (icon, _) = ui.allocate_exact_size(egui::vec2(42.,42.), egui::Sense::hover());
                        if is_uni {
                            ui.painter().circle_filled(icon.center(),21.,p.surface_input);
                            paint_pool_emblem(ui.ctx(),ui.painter(),icon.shrink(3.),theme.as_ref(),&mut self.community.media_cache,p.primary);
                        } else if let Some(icon_path) = custom_icon.as_deref() {
                            ui.painter().circle_filled(icon.center(), 21., p.surface_input);
                            if let Some((tex, sz)) = self.community.media_cache.texture_and_size(ui.ctx(), icon_path) {
                                let uv = crate::community::cover_uv(egui::vec2(38., 38.), sz);
                                ui.painter().image(tex, icon.shrink(2.), uv, egui::Color32::WHITE);
                            } else {
                                paint_icon(ui.painter(), icon.shrink(11.), Icon::Library, p.primary);
                            }
                        } else {
                            ui.painter().circle_filled(icon.center(),21.,p.primary_tint);
                            paint_icon(ui.painter(), icon.shrink(11.), Icon::Library, p.primary);
                        }
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width());
                            // Top row: Title (official university gets distinct brand-ink color + verified shield + smooth hover marquee!)
                            row_centered(ui, 24., |ui| {
                                let shield_reserve = if is_uni { 20.0 } else { 0.0 };
                                let max_w = (ui.available_width() - shield_reserve).max(40.0);
                                let title_color = if is_uni { p.primary_active } else { p.ink };
                                let font_id = egui::FontId::proportional(TEXT_MD);
                                let galley = ui.painter().layout_no_wrap(pool.title.clone(), font_id, title_color);
                                let overflow = (galley.size().x - max_w).max(0.0);
                                let (t_rect, _) = ui.allocate_exact_size(egui::vec2(max_w, 22.0), egui::Sense::hover());
                                let offset_x = if overflow > 1.0 && card_hovered {
                                    ui.ctx().request_repaint();
                                    let speed = 26.0_f32;
                                    let travel = overflow + 12.0;
                                    let period = (travel / speed) + 1.6;
                                    let t = (ui.ctx().input(|i| i.time) as f32) % (period * 2.0);
                                    let phase = if t < period { t } else { period * 2.0 - t };
                                    ((phase - 0.6).max(0.0) * speed).min(travel)
                                } else {
                                    0.0
                                };
                                ui.painter().with_clip_rect(t_rect).galley(
                                    egui::pos2(t_rect.left() - offset_x, t_rect.center().y - galley.size().y * 0.5),
                                    galley,
                                    title_color,
                                );
                                if is_uni {
                                    let (sr, sresp) = ui.allocate_exact_size(egui::vec2(15.0, 15.0), egui::Sense::hover());
                                    paint_icon(ui.painter(), sr, Icon::ShieldCheck, p.accent_teal);
                                    sresp.on_hover_text("官方认证高校文库");
                                }
                            });
                            // Bottom row: member counts (online/total) on left + 「本校 / 访客」 pill cleanly in bottom-right corner
                            let (online_cnt, total_cnt) = self.community.pool_member_counts(
                                ui.ctx(),
                                &pool,
                                &self.identity.user_id,
                                &self.identity.user_name,
                                &self.identity.user_color,
                            );
                            let campus_prefix = if pool.visibility == "campus_verified" {
                                "校内 · "
                            } else {
                                ""
                            };
                            let member_text = format!("{campus_prefix}{online_cnt}/{total_cnt} 成员");
                            row_centered(ui, 20., |ui| {
                                let badge_w = if is_uni { 42.0 } else { 0.0 };
                                let (dot_r, _) = ui.allocate_exact_size(
                                    egui::vec2(7.0, 7.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().circle_filled(
                                    dot_r.center(),
                                    3.0,
                                    if online_cnt > 0 { p.success } else { p.muted_soft },
                                );
                                left_text(
                                    ui,
                                    (ui.available_width() - badge_w - 10.0).max(36.0),
                                    egui::RichText::new(&member_text).small().color(p.body),
                                );
                                if is_uni {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if is_host {
                                            status_pill(ui, "我的", p.primary, p.primary_tint, p.primary_tint);
                                        } else {
                                            status_pill(ui, "访客", p.muted, p.surface_input, p.hairline_soft);
                                        }
                                    });
                                }
                            });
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
                let resp = if is_uni {
                    resp.on_hover_text(&pool.university)
                } else {
                    resp.on_hover_text(&pool.title)
                };
                if selected && allowed {
                    self.pool_drop_target(ui, p, &resp, None);
                    let c = &mut self.community;
                    if resp.clicked() && c.selected_pool_folder_id.is_some() {
                        c.selected_pool_folder_id = None;
                        c.selected_pool_paper_id = None;
                        c.selected_pool_paper_ids.clear();
                        c.sync_open_comments_for_pool(&pool.id, &uid);
                    } else if resp.clicked() {
                        if !c.expanded_pool_ids.remove(&pool.id) {
                            c.expanded_pool_ids.insert(pool.id.clone());
                        }
                        c.sync_open_comments_for_pool(&pool.id, &uid);
                    }
                }
                if !selected && (resp.clicked() || resp.secondary_clicked()) {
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
                        c.sync_open_comments_for_pool(&pool.id, &uid);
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
                        let src = self
                            .community
                            .pool_bg_source_for(&pool.id)
                            .unwrap_or_else(|| pool.bg_image_path.clone());
                        let c = &mut self.community;
                        c.pool_bg_modal_pool_id = Some(pool.id.clone());
                        c.pool_bg_image_draft = src;
                        c.pool_bg_zoom = 1.0;
                        c.pool_bg_focus_x = 0.5;
                        c.pool_bg_focus_y = 0.5;
                    }
                    if !self.community.is_guest_readonly()
                        && (pool.owner_id == uid || self.community.dev_admin_active())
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
            });
        }
    }

    fn pool_folder_tree(&mut self, ui: &mut egui::Ui, p: &ThemePalette, pool: &PublicPool) {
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
                                    ui.spacing_mut().item_spacing.x = 5.;
                                    let indent = 14.0
                                        + (depth as f32 * 14.).min(ui.available_width() * 0.25);
                                    ui.add_space(indent);
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(16., 16.),
                                        egui::Sense::hover(),
                                    );
                                    paint_icon(
                                        ui.painter(),
                                        rect,
                                        Icon::Folder,
                                        [p.primary, p.accent_teal, p.warning, p.muted][depth % 4],
                                    );
                                    let blogs =
                                        self.community.blog_count_for_folder(&pool.id, &folder.id);
                                    let hover_tip = if folder.note.trim().is_empty() {
                                        folder.name.clone()
                                    } else {
                                        format!("{}\n备注：{}", folder.name, folder.note.trim())
                                    };
                                    left_text(
                                        ui,
                                        ui.available_width() - if blogs > 0 { 68. } else { 4. },
                                        egui::RichText::new(&folder.name)
                                            .color(if active { p.primary_active } else { p.ink }),
                                    )
                                    .on_hover_text(hover_tip);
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
                    self.community.selected_pool_folder_id = Some(folder.id.clone());
                }
                stack.extend(children.into_iter().rev().map(|child| (child, depth + 1)));
                let can_contribute = self.community.can_contribute_to_pool(pool);
                if can_contribute {
                    self.pool_drop_target(ui, p, &row, Some(folder.id.clone()));
                    row.context_menu(|ui| {
                        apply_context_menu_style(ui, p);
                        if action(ui, p, "编辑名称 / 备注") {
                            self.community.editing_folder_id = Some(folder.id.clone());
                            self.community.edit_folder_name = folder.name.clone();
                            self.community.edit_folder_note = folder.note.clone();
                        }
                        if action(ui, p, "新建子目录") {
                            self.community.selected_pool_folder_id = Some(folder.id.clone());
                            self.community.new_pool_folder_open = true;
                            self.community.new_pool_folder_name.clear();
                            self.community.new_pool_folder_note.clear();
                        }
                        if remove_action(ui, p, "删除子目录") {
                            let mut rm_ids = std::collections::HashSet::new();
                            rm_ids.insert(folder.id.clone());
                            loop {
                                let before = rm_ids.len();
                                for f in &folders {
                                    if f.parent_id
                                        .as_deref()
                                        .is_some_and(|pid| rm_ids.contains(pid))
                                    {
                                        rm_ids.insert(f.id.clone());
                                    }
                                }
                                if rm_ids.len() == before {
                                    break;
                                }
                            }
                            let paper_count = self
                                .community
                                .pool_papers
                                .iter()
                                .filter(|x| {
                                    x.pool_id == pool.id
                                        && x.folder_id
                                            .as_deref()
                                            .is_some_and(|fid| rm_ids.contains(fid))
                                })
                                .count();
                            self.community.pending_delete_pool_folder = Some((
                                pool.id.clone(),
                                folder.id.clone(),
                                folder.name.clone(),
                                paper_count,
                            ));
                            self.community.delete_folder_remove_papers = false;
                            self.community.delete_folder_target_id = None;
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
        is_zh: bool,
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
        let cur_folder = self
            .community
            .pool_folders
            .iter()
            .find(|f| Some(&f.id) == folder.as_ref())
            .cloned();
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
            .find(|x| Some(&x.id) == self.community.selected_pool_paper_id.as_ref())
            .cloned();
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
        let is_guest = self.community.is_guest_readonly();
        let can_contribute = self.community.can_contribute_to_pool(pool);
        let denied_reason =
            (!can_contribute).then(|| self.community.pool_contribute_denied_reason(pool));
        let can_edit_normal_bg = self.community.can_edit_pool_background(pool, &uid);

        let full_w = ui.available_width();
        let full_h = ui.available_height().max(1.);
        let show_right_panel = self.community.pools_right_panel_open && full_w >= 460.0;
        let right_panel_w = if show_right_panel {
            self.community
                .pools_right_width
                .clamp(180.0, (full_w * 0.36).clamp(190.0, 290.0))
        } else {
            0.0
        };
        let middle_w = if show_right_panel {
            (full_w - right_panel_w - 14.0).max(240.0)
        } else {
            full_w
        };

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            // Middle column: toolbar + subfolder header + subfolders & papers
            ui.allocate_ui(egui::vec2(middle_w, full_h), |ui| {
                ui.vertical(|ui| {
                    ui.set_min_width(middle_w);
                    ui.set_height(full_h);

                    // Compact icon-first toolbar (all text buttons converted to icons)
                    row_centered(ui, 32., |ui| {
                        ui.spacing_mut().item_spacing.x = 5.;
                        let ids = &mut self.community.selected_pool_paper_ids;
                        let all = !papers.is_empty() && ids.len() == papers.len();
                        let checkbox = clean_checkbox(ui, p, all, !all && !ids.is_empty())
                            .on_hover_text(if is_zh {
                                "全选 (Ctrl+A)"
                            } else {
                                "Select all (Ctrl+A)"
                            });
                        if select_all || checkbox.clicked() {
                            if all && !select_all {
                                ids.clear();
                            } else {
                                ids.extend(papers.iter().map(|x| x.id.clone()));
                            }
                        }
                        if !ids.is_empty() {
                            ui.label(
                                egui::RichText::new(format!("{}", ids.len()))
                                    .size(TEXT_SM)
                                    .color(p.primary),
                            );
                            if ui
                                .small_button("×")
                                .on_hover_text(if is_zh {
                                    "取消选择"
                                } else {
                                    "Clear selection"
                                })
                                .clicked()
                            {
                                ids.clear();
                            }
                        }
                        let saved = self.community.is_bookmarked("pool", &pool.id);
                        if icon_button(
                            ui,
                            Icon::Star,
                            if saved { p.warning } else { p.muted },
                            p.surface_card,
                            saved.then_some(p.warning_tint),
                            28.0,
                        )
                        .on_hover_text(if saved {
                            if is_zh { "取消收藏" } else { "Remove bookmark" }
                        } else if is_zh {
                            "收藏文库"
                        } else {
                            "Bookmark library"
                        })
                        .clicked()
                        {
                            self.bookmark_pool(pool);
                        }
                        if self.community.pool_owner_is_current(pool, &uid, &uname) {
                            status_pill(
                                ui,
                                if is_zh { "创建者" } else { "Owner" },
                                p.warning,
                                p.warning_tint,
                                p.warning_tint,
                            );
                        } else {
                            let joined = self.community.is_pool_member(&pool.id, &uid);
                            let eligible = self.community.pool_join_eligible(pool);
                            let block_reason = self.community.pool_join_block_reason(pool);
                            if joined {
                                let leave_btn = compact_button(
                                    ui,
                                    p,
                                    if is_zh { "已加入 ✓" } else { "Joined ✓" },
                                )
                                .on_hover_text(if is_zh {
                                    "点击退出文库（退出后仍可浏览和留言）"
                                } else {
                                    "Leave library (you can still browse and comment)"
                                });
                                if leave_btn.clicked() {
                                    self.community.toggle_pool_member(&pool.id, &uid, &uname);
                                }
                            } else if eligible {
                                if compact_button(ui, p, if is_zh { "加入文库" } else { "Join" })
                                    .on_hover_text(if is_zh {
                                        "加入文库后将显示在成员列表"
                                    } else {
                                        "Join this library to appear in the member list"
                                    })
                                    .clicked()
                                {
                                    self.community.toggle_pool_member(&pool.id, &uid, &uname);
                                }
                            } else {
                                ui.add_enabled(
                                    false,
                                    egui::Button::new(if is_zh {
                                        "仅限本校师生/校友"
                                    } else {
                                        "School members only"
                                    })
                                    .small(),
                                )
                                .on_disabled_hover_text(block_reason);
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.;
                            // Toggle lives in a fixed right-edge slot. When the sidebar is open
                            // the same button is drawn at the top-right of that sidebar at the
                            // identical screen coordinate, so toggling never shifts the button.
                            if !show_right_panel
                                && crate::icons::icon_button_state(
                                    ui,
                                    p,
                                    Icon::PanelRight {
                                        open: self.community.pools_right_panel_open,
                                    },
                                    self.community.pools_right_panel_open,
                                    28.0,
                                )
                                .on_hover_text(if is_zh {
                                    "展开 / 收起公告与成员"
                                } else {
                                    "Toggle announcement & members"
                                })
                                .clicked()
                            {
                                self.community.pools_right_panel_open =
                                    !self.community.pools_right_panel_open;
                                self.community.save_layout_prefs();
                            }

                            // Upload PDF (primary icon button)
                            let upload_btn = ui
                                .add_enabled_ui(can_contribute, |ui| {
                                    icon_button(
                                        ui,
                                        Icon::Upload,
                                        if can_contribute {
                                            p.on_primary
                                        } else {
                                            p.muted_soft
                                        },
                                        p.primary_hover,
                                        Some(if can_contribute {
                                            p.primary
                                        } else {
                                            p.surface_input
                                        }),
                                        28.0,
                                    )
                                })
                                .inner
                                .on_hover_text(if is_zh {
                                    "上传 PDF"
                                } else {
                                    "Upload PDF"
                                });
                            let upload_btn = if let Some(msg) = denied_reason.as_deref() {
                                upload_btn.on_disabled_hover_text(msg)
                            } else {
                                upload_btn
                            };
                            if upload_btn.clicked() {
                                self.community.upload_pdfs_to_pool(&pool.id, &uid, &uname);
                            }

                            // Write Blog icon button
                            let blog_enabled = !is_guest && selected.is_some();
                            let blog_btn = ui
                                .add_enabled_ui(blog_enabled, |ui| {
                                    icon_button(
                                        ui,
                                        Icon::Edit,
                                        if blog_enabled { p.ink } else { p.muted_soft },
                                        p.surface_card,
                                        None,
                                        28.0,
                                    )
                                })
                                .inner
                                .on_hover_text(if is_zh {
                                    "写博客讨论选中文献"
                                } else {
                                    "Write blog about selected paper"
                                })
                                .on_disabled_hover_text(if is_guest {
                                    if is_zh {
                                        "游客仅可浏览，请先申请认证"
                                    } else {
                                        "Guests can only browse; verify to post"
                                    }
                                } else if is_zh {
                                    "请先选中一篇文献"
                                } else {
                                    "Select a paper first"
                                });
                            if blog_btn.clicked() {
                                if let Some(paper) = selected.as_ref() {
                                    self.pool_blog(paper);
                                }
                            }

                            // New Subfolder icon button
                            let folder_btn = ui
                                .add_enabled_ui(can_contribute, |ui| {
                                    icon_button(
                                        ui,
                                        Icon::FolderPlus,
                                        if can_contribute { p.ink } else { p.muted_soft },
                                        p.surface_card,
                                        None,
                                        28.0,
                                    )
                                })
                                .inner
                                .on_hover_text(if is_zh {
                                    "新建子目录"
                                } else {
                                    "New folder"
                                });
                            let folder_btn = if let Some(msg) = denied_reason.as_deref() {
                                folder_btn.on_disabled_hover_text(msg)
                            } else {
                                folder_btn
                            };
                            if folder_btn.clicked() {
                                self.community.new_pool_folder_open = true;
                                self.community.new_pool_folder_name.clear();
                                self.community.new_pool_folder_note.clear();
                            }

                            // School Theme / Pool Background icon button
                            if !uni.is_empty() {
                                if icon_button(
                                    ui,
                                    Icon::Image,
                                    if active_vote { p.primary } else { p.muted },
                                    p.surface_card,
                                    active_vote.then_some(p.primary_tint),
                                    28.0,
                                )
                                .on_hover_text(if active_vote {
                                    if is_zh {
                                        "学校背景（投票进行中）"
                                    } else {
                                        "School Theme (Voting Active)"
                                    }
                                } else if is_zh {
                                    "学校背景与校徽"
                                } else {
                                    "School Theme & Emblem"
                                })
                                .clicked()
                                {
                                    show_vote = true;
                                }
                            } else if can_edit_normal_bg
                                && icon_button(
                                    ui,
                                    Icon::Image,
                                    p.muted,
                                    p.surface_card,
                                    None,
                                    28.0,
                                )
                                .on_hover_text(if is_zh {
                                    "自定义文库外观"
                                } else {
                                    "Customize library appearance"
                                })
                                .clicked()
                            {
                                let src = self
                                    .community
                                    .pool_bg_source_for(&pool.id)
                                    .unwrap_or_else(|| pool.bg_image_path.clone());
                                let c = &mut self.community;
                                c.pool_bg_modal_pool_id = Some(pool.id.clone());
                                c.pool_bg_image_draft = src;
                                c.pool_bg_zoom = 1.0;
                                c.pool_bg_focus_x = 0.5;
                                c.pool_bg_focus_y = 0.5;
                            }
                        });
                    });

                    // Subfolder breadcrumb bar (Image #4: return icon button + larger folder title + remark + edit icon)
                    if let Some(cf) = &cur_folder {
                        ui.add_space(2.0);
                        row_centered(ui, 30., |ui| {
                            ui.spacing_mut().item_spacing.x = 8.;
                            if icon_button(
                                ui,
                                Icon::ArrowLeft,
                                p.ink,
                                p.surface_card,
                                None,
                                28.0,
                            )
                            .on_hover_text(if is_zh {
                                "返回上一级 (Backspace)"
                            } else {
                                "Back (Backspace)"
                            })
                            .clicked()
                                || (!ctx.wants_keyboard_input()
                                    && ctx.input_mut(|i| {
                                        i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
                                    }))
                            {
                                self.community.selected_pool_folder_id = cf.parent_id.clone();
                                self.community.selected_pool_paper_id = None;
                                self.community.selected_pool_paper_ids.clear();
                            }
                            ui.label(
                                egui::RichText::new(&cf.name)
                                    .size(TEXT_LG)
                                    .strong()
                                    .color(p.ink),
                            );
                            if !cf.note.trim().is_empty() {
                                let edit_reserve = if can_contribute { 34.0 } else { 8.0 };
                                left_text(
                                    ui,
                                    (ui.available_width() - edit_reserve).max(40.0),
                                    egui::RichText::new(cf.note.trim())
                                        .size(TEXT_SM)
                                        .color(p.muted),
                                )
                                .on_hover_text(cf.note.trim());
                            }
                            if can_contribute {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_button(
                                            ui,
                                            Icon::Edit,
                                            p.muted,
                                            p.surface_card,
                                            None,
                                            24.0,
                                        )
                                        .on_hover_text(if is_zh {
                                            "编辑子目录名称与备注"
                                        } else {
                                            "Edit folder name & note"
                                        })
                                        .clicked()
                                        {
                                            self.community.editing_folder_id =
                                                Some(cf.id.clone());
                                            self.community.edit_folder_name = cf.name.clone();
                                            self.community.edit_folder_note = cf.note.clone();
                                        }
                                    },
                                );
                            }
                        });
                    }

                    ui.add_space(4.0);
                    let list_h = ui.available_height().max(1.0);
                    ui.allocate_ui(egui::vec2(ui.available_width(), list_h), |ui| {
                        ui.vertical(|ui| {
                            ui.set_height(list_h);
                            let bg = ui.interact(
                                ui.available_rect_before_wrap(),
                                ui.id().with("papers_bg"),
                                egui::Sense::click(),
                            );
                            bg.context_menu(|ui| {
                                apply_context_menu_style(ui, p);
                                if can_contribute {
                                    if action(ui, p, "上传 PDF") {
                                        self.community
                                            .upload_pdfs_to_pool(&pool.id, &uid, &uname);
                                    }
                                    if action(ui, p, "新建子目录") {
                                        self.community.new_pool_folder_open = true;
                                        self.community.new_pool_folder_name.clear();
                                        self.community.new_pool_folder_note.clear();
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
                                        ui.set_min_width(ui.available_width());
                                        if !pool.description.is_empty() {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&pool.description)
                                                        .color(p.muted),
                                                )
                                                .wrap(),
                                            );
                                            ui.add_space(4.0);
                                        }
                                        let children = self
                                            .community
                                            .pool_folders
                                            .iter()
                                            .filter(|f| f.parent_id == folder)
                                            .cloned()
                                            .collect::<Vec<_>>();
                                        let empty = children.is_empty() && papers.is_empty();
                                        for child in children {
                                            let mut subtree = std::collections::HashSet::new();
                                            subtree.insert(child.id.clone());
                                            loop {
                                                let before = subtree.len();
                                                for f in &self.community.pool_folders {
                                                    if f.parent_id.as_deref().is_some_and(|pid| {
                                                        subtree.contains(pid)
                                                    }) {
                                                        subtree.insert(f.id.clone());
                                                    }
                                                }
                                                if subtree.len() == before {
                                                    break;
                                                }
                                            }
                                            let count = self
                                                .community
                                                .pool_papers
                                                .iter()
                                                .filter(|x| {
                                                    x.pool_id == pool.id
                                                        && x.folder_id
                                                            .as_deref()
                                                            .is_some_and(|fid| subtree.contains(fid))
                                                })
                                                .count();
                                            let mut open_edit_folder = false;
                                            let row = clickable_card(
                                                ui,
                                                p,
                                                false,
                                                egui::Sense::click(),
                                                |ui| {
                                                    ui.set_min_width(ui.available_width());
                                                    row_centered(ui, 28., |ui| {
                                                        ui.spacing_mut().item_spacing.x = 8.;
                                                        let (rect, _) = ui.allocate_exact_size(
                                                            egui::vec2(16., 16.),
                                                            egui::Sense::hover(),
                                                        );
                                                        paint_icon(
                                                            ui.painter(),
                                                            rect,
                                                            Icon::Folder,
                                                            p.primary,
                                                        );
                                                        ui.add(
                                                            egui::Label::new(
                                                                egui::RichText::new(&child.name)
                                                                    .size(TEXT_BASE)
                                                                    .strong()
                                                                    .color(p.ink),
                                                            )
                                                            .selectable(false),
                                                        );
                                                        // Display subfolder remark directly in the blank space (Image #5)
                                                        let right_reserve =
                                                            if can_contribute { 86.0 } else { 56.0 };
                                                        let note_w =
                                                            (ui.available_width() - right_reserve)
                                                                .max(0.0);
                                                        if !child.note.trim().is_empty()
                                                            && note_w >= 24.0
                                                        {
                                                            left_text(
                                                                ui,
                                                                note_w,
                                                                egui::RichText::new(
                                                                    child.note.trim(),
                                                                )
                                                                .size(TEXT_SM)
                                                                .color(p.muted),
                                                            )
                                                            .on_hover_text(child.note.trim());
                                                        }
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                ui.spacing_mut().item_spacing.x =
                                                                    4.0;
                                                                if can_contribute
                                                                    && icon_button(
                                                                        ui,
                                                                        Icon::Edit,
                                                                        p.muted_soft,
                                                                        p.surface_input,
                                                                        None,
                                                                        22.0,
                                                                    )
                                                                    .on_hover_text(if is_zh {
                                                                        "编辑名称与备注"
                                                                    } else {
                                                                        "Edit name & note"
                                                                    })
                                                                    .clicked()
                                                                {
                                                                    open_edit_folder = true;
                                                                }
                                                                if count > 0 {
                                                                    ui.add(
                                                                        egui::Label::new(
                                                                            egui::RichText::new(
                                                                                format!("{count} 篇"),
                                                                            )
                                                                            .size(TEXT_XS)
                                                                            .color(p.muted_soft),
                                                                        )
                                                                        .selectable(false),
                                                                    );
                                                                }
                                                            },
                                                        );
                                                    });
                                                },
                                            );
                                            if can_contribute {
                                                self.pool_drop_target(
                                                    ui,
                                                    p,
                                                    &row,
                                                    Some(child.id.clone()),
                                                );
                                                let all_f = self.community.pool_folders.clone();
                                                row.context_menu(|ui| {
                                                    apply_context_menu_style(ui, p);
                                                    if action(ui, p, "编辑名称 / 备注") {
                                                        open_edit_folder = true;
                                                    }
                                                    if action(ui, p, "新建子目录") {
                                                        self.community.selected_pool_folder_id =
                                                            Some(child.id.clone());
                                                        self.community.new_pool_folder_open = true;
                                                        self.community
                                                            .new_pool_folder_name
                                                            .clear();
                                                        self.community
                                                            .new_pool_folder_note
                                                            .clear();
                                                    }
                                                    if remove_action(ui, p, "删除子目录") {
                                                        let mut rm_ids =
                                                            std::collections::HashSet::new();
                                                        rm_ids.insert(child.id.clone());
                                                        loop {
                                                            let before = rm_ids.len();
                                                            for f in &all_f {
                                                                if f.parent_id
                                                                    .as_deref()
                                                                    .is_some_and(|pid| {
                                                                        rm_ids.contains(pid)
                                                                    })
                                                                {
                                                                    rm_ids.insert(f.id.clone());
                                                                }
                                                            }
                                                            if rm_ids.len() == before {
                                                                break;
                                                            }
                                                        }
                                                        let paper_count = self
                                                            .community
                                                            .pool_papers
                                                            .iter()
                                                            .filter(|x| {
                                                                x.pool_id == pool.id
                                                                    && x.folder_id
                                                                        .as_deref()
                                                                        .is_some_and(|fid| {
                                                                            rm_ids.contains(fid)
                                                                        })
                                                            })
                                                            .count();
                                                        self.community.pending_delete_pool_folder =
                                                            Some((
                                                                pool.id.clone(),
                                                                child.id.clone(),
                                                                child.name.clone(),
                                                                paper_count,
                                                            ));
                                                        self.community.delete_folder_remove_papers =
                                                            false;
                                                        self.community.delete_folder_target_id =
                                                            None;
                                                    }
                                                });
                                            }
                                            if open_edit_folder {
                                                self.community.editing_folder_id =
                                                    Some(child.id.clone());
                                                self.community.edit_folder_name =
                                                    child.name.clone();
                                                self.community.edit_folder_note =
                                                    child.note.clone();
                                            } else if row.clicked() {
                                                self.community.selected_pool_folder_id =
                                                    Some(child.id);
                                                self.community.selected_pool_paper_ids.clear();
                                                self.community.selected_pool_paper_id = None;
                                                self.community
                                                    .expanded_pool_ids
                                                    .insert(pool.id.clone());
                                            }
                                            ui.add_space(4.);
                                        }
                                        if empty {
                                            ui.weak(if can_contribute {
                                                if is_zh {
                                                    "暂无文献，可拖入 PDF 文件上传"
                                                } else {
                                                    "No papers yet. Drop PDF files to upload."
                                                }
                                            } else if is_zh {
                                                "暂无文献"
                                            } else {
                                                "No papers yet"
                                            });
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
                });
            });

            // QQ-style Right Sidebar: Top = 公告, Bottom = 成员 (Image #3)
            if show_right_panel {
                let mut left_proxy = middle_w;
                let max_mid = (full_w - 180.0 - 14.0).max(240.0);
                let min_mid = (full_w - (full_w * 0.36).clamp(190.0, 290.0) - 14.0).max(240.0);
                let sp = crate::theme::vertical_splitter(
                    ui,
                    "pools_right_vsplit",
                    p,
                    &mut left_proxy,
                    min_mid,
                    max_mid,
                    full_h,
                );
                if sp.dragged() {
                    self.community.pools_right_width =
                        (full_w - left_proxy - 14.0).clamp(180.0, 290.0);
                }
                if sp.drag_stopped() {
                    self.community.save_layout_prefs();
                }
                let panel_w = ui.available_width().max(160.0);
                ui.allocate_ui(egui::vec2(panel_w, full_h), |ui| {
                    ui.vertical(|ui| {
                        ui.set_min_width(panel_w);
                        ui.set_height(full_h);
                        row_centered(ui, 32.0, |ui| {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if crate::icons::icon_button_state(
                                        ui,
                                        p,
                                        Icon::PanelRight {
                                            open: self.community.pools_right_panel_open,
                                        },
                                        self.community.pools_right_panel_open,
                                        28.0,
                                    )
                                    .on_hover_text(if is_zh {
                                        "收起公告与成员"
                                    } else {
                                        "Collapse announcement & members"
                                    })
                                    .clicked()
                                    {
                                        self.community.pools_right_panel_open = false;
                                        self.community.save_layout_prefs();
                                    }
                                },
                            );
                        });
                        self.pool_right_info_sidebar(
                            ctx,
                            ui,
                            p,
                            pool,
                            is_zh,
                            (full_h - 32.0).max(1.0),
                        );
                    });
                });
            }
        });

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
    }

    /// QQ-group-style Right Info Sidebar for Public Libraries (Image #3):
    /// Top section: 公告 (Announcement) with `>` viewer/editor trigger
    /// Bottom section: 成员 (Members) with online/total counter, search icon, and live member list
    /// (stealth users are omitted from the list while online/total counts stay unchanged).
    fn pool_right_info_sidebar(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        pool: &PublicPool,
        is_zh: bool,
        total_h: f32,
    ) {
        let uid = self.identity.user_id.clone();
        let uname = self.identity.user_name.clone();
        let ucolor = self.identity.user_color.clone();
        let can_edit_ann = self.community.can_edit_pool_announcement(pool, &uid);
        let ann_h = (total_h * 0.28).clamp(108.0, 180.0);

        // Top section: Announcement (公告)
        let mut open_ann = false;
        ui.allocate_ui(egui::vec2(ui.available_width(), ann_h), |ui| {
            ui.vertical(|ui| {
                ui.set_min_width(ui.available_width());
                row_centered(ui, 26.0, |ui| {
                    ui.label(
                        egui::RichText::new(if is_zh { "公告" } else { "Announcement" })
                            .size(TEXT_BASE)
                            .strong()
                            .color(p.ink),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !pool.announcement.trim().is_empty()
                            && icon_button(
                                ui,
                                Icon::Copy,
                                p.muted,
                                p.surface_card,
                                None,
                                22.0,
                            )
                            .on_hover_text(if is_zh { "复制公告" } else { "Copy announcement" })
                            .clicked()
                        {
                            ctx.copy_text(pool.announcement.trim().to_owned());
                            self.community
                                .set_feedback(true, if is_zh { "已复制公告" } else { "Announcement copied" });
                        }
                        if icon_button(
                            ui,
                            Icon::ChevronRight,
                            p.muted,
                            p.surface_card,
                            None,
                            22.0,
                        )
                        .on_hover_text(if can_edit_ann {
                            if is_zh { "查看 / 编辑公告" } else { "View / Edit announcement" }
                        } else if is_zh {
                            "查看完整公告"
                        } else {
                            "View full announcement"
                        })
                        .clicked()
                        {
                            open_ann = true;
                        }
                    });
                });
                ui.add_space(4.0);
                let body_h = (ann_h - 34.0).max(48.0);
                ui.scope(|ui| {
                    ui.set_min_height(body_h);
                    ui.set_min_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt(("pool_ann_preview", &pool.id))
                        .max_height(body_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_min_width(ui.available_width());
                                if pool.announcement.trim().is_empty() {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(if is_zh {
                                                "暂无公告"
                                            } else {
                                                "No announcement"
                                            })
                                            .size(TEXT_SM)
                                            .color(p.muted_soft),
                                        )
                                        .wrap()
                                        .selectable(true),
                                    );
                                } else {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(pool.announcement.trim())
                                                .size(TEXT_SM)
                                                .color(p.body),
                                        )
                                        .wrap()
                                        .selectable(true),
                                    );
                                }
                            });
                        });
                });
            });
        });

        if open_ann {
            self.community.show_pool_announcement_modal = true;
            self.community.pool_announcement_pool_id = Some(pool.id.clone());
            self.community.pool_announcement_draft = pool.announcement.clone();
        }

        // Clean horizontal divider matching QQ group right panel
        let (sep_r, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 9.0), egui::Sense::hover());
        ui.painter().hline(
            sep_r.x_range(),
            sep_r.center().y,
            egui::Stroke::new(1.0_f32, p.hairline_soft),
        );

        // Bottom section: Members (成员)
        let members_snap = self
            .community
            .poll_pool_members(ctx, pool, &uid, &uname, &ucolor);
        row_centered(ui, 26.0, |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(
                egui::RichText::new(if is_zh { "成员" } else { "Members" })
                    .size(TEXT_BASE)
                    .strong()
                    .color(p.ink),
            );
            let (dot_r, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
            ui.painter().circle_filled(
                dot_r.center(),
                3.0,
                if members_snap.online > 0 {
                    p.success
                } else {
                    p.muted_soft
                },
            );
            ui.label(
                egui::RichText::new(format!("{}/{}", members_snap.online, members_snap.total))
                    .size(TEXT_SM)
                    .color(if members_snap.online > 0 {
                        p.success
                    } else {
                        p.muted
                    }),
            )
            .on_hover_text(if is_zh {
                format!(
                    "在线 {} 人 / 共 {} 人\n隐身成员不显示在列表中，但计入总人数与在线人数\n仅打开公开文库窗口时计为在线",
                    members_snap.online, members_snap.total
                )
            } else {
                format!(
                    "{} online / {} total members",
                    members_snap.online, members_snap.total
                )
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(
                    ui,
                    Icon::Search,
                    if self.community.pool_member_search_open {
                        p.primary
                    } else {
                        p.muted
                    },
                    p.surface_card,
                    self.community
                        .pool_member_search_open
                        .then_some(p.primary_tint),
                    22.0,
                )
                .on_hover_text(if is_zh { "搜索成员" } else { "Search members" })
                .clicked()
                {
                    self.community.pool_member_search_open =
                        !self.community.pool_member_search_open;
                    if !self.community.pool_member_search_open {
                        self.community.pool_member_search.clear();
                    }
                }
            });
        });

        if self.community.pool_member_search_open {
            ui.add_space(4.0);
            row_centered(ui, 26.0, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.community.pool_member_search)
                        .desired_width(ui.available_width()),
                );
            });
        }
        ui.add_space(4.0);

        let mq = self.community.pool_member_search.trim().to_lowercase();
        let filtered: Vec<_> = members_snap
            .members
            .iter()
            .filter(|m| mq.is_empty() || m.display_name.to_lowercase().contains(&mq))
            .cloned()
            .collect();

        self.ensure_avatar_texture(ctx);
        let my_avatar_id = self.avatar_texture.as_ref().map(|t| t.id());
        let mut hovered_member: Option<(PoolMemberInfo, egui::Rect)> = None;
        let mut member_action: Option<MemberAction> = None;

        egui::ScrollArea::vertical()
            .id_salt(("pool_members_list", &pool.id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if filtered.is_empty() {
                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new(if !mq.is_empty() {
                                if is_zh { "未找到匹配成员" } else { "No matching members" }
                            } else if members_snap.total > 0 {
                                if is_zh {
                                    "当前成员已开启隐身"
                                } else {
                                    "Members are hidden"
                                }
                            } else if is_zh {
                                "暂无成员"
                            } else {
                                "No members"
                            })
                            .size(TEXT_XS)
                            .color(p.muted_soft),
                        );
                    }
                    for m in &filtered {
                        let row = ui
                            .scope_builder(
                                egui::UiBuilder::new().sense(egui::Sense::click()),
                                |ui| {
                                    let row_r = egui::Frame::NONE
                                        .corner_radius(RADIUS_MD)
                                        .inner_margin(egui::Margin::symmetric(4, 2))
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            row_centered(ui, 26.0, |ui| {
                                                ui.spacing_mut().item_spacing.x = 7.0;
                                                let (av, _) = ui.allocate_exact_size(
                                                    egui::vec2(22.0, 22.0),
                                                    egui::Sense::hover(),
                                                );
                                                if m.user_id == uid {
                                                    if let Some(tex_id) = my_avatar_id {
                                                        ui.painter().image(
                                                            tex_id,
                                                            av,
                                                            egui::Rect::from_min_max(
                                                                egui::pos2(0.0, 0.0),
                                                                egui::pos2(1.0, 1.0),
                                                            ),
                                                            egui::Color32::WHITE,
                                                        );
                                                    } else {
                                                        let col = if m.user_color.is_empty() {
                                                            p.primary
                                                        } else {
                                                            parse_hex_color(&m.user_color)
                                                        };
                                                        ui.painter()
                                                            .circle_filled(av.center(), 10.5, col);
                                                        let ch = m
                                                            .display_name
                                                            .chars()
                                                            .next()
                                                            .unwrap_or('U')
                                                            .to_uppercase()
                                                            .to_string();
                                                        ui.painter().text(
                                                            av.center(),
                                                            egui::Align2::CENTER_CENTER,
                                                            ch,
                                                            egui::FontId::proportional(10.5),
                                                            egui::Color32::WHITE,
                                                        );
                                                    }
                                                } else {
                                                    let col = if m.user_color.is_empty() {
                                                        p.accent_teal
                                                    } else {
                                                        parse_hex_color(&m.user_color)
                                                    };
                                                    ui.painter()
                                                        .circle_filled(av.center(), 10.5, col);
                                                    let ch = m
                                                        .display_name
                                                        .chars()
                                                        .next()
                                                        .unwrap_or('U')
                                                        .to_uppercase()
                                                        .to_string();
                                                    ui.painter().text(
                                                        av.center(),
                                                        egui::Align2::CENTER_CENTER,
                                                        ch,
                                                        egui::FontId::proportional(10.5),
                                                        egui::Color32::WHITE,
                                                    );
                                                }
                                                // Green online status dot at bottom-right of avatar
                                                if m.online {
                                                    let dot_c = egui::pos2(
                                                        av.right() - 2.5,
                                                        av.bottom() - 2.5,
                                                    );
                                                    ui.painter()
                                                        .circle_filled(dot_c, 4.2, p.canvas);
                                                    ui.painter()
                                                        .circle_filled(dot_c, 3.0, p.success);
                                                }
                                                let badge_reserve = if m.is_owner || m.is_admin {
                                                    46.0
                                                } else if !m.academic_role.is_empty() {
                                                    24.0
                                                } else {
                                                    4.0
                                                };
                                                left_text(
                                                    ui,
                                                    (ui.available_width() - badge_reserve)
                                                        .max(40.0),
                                                    egui::RichText::new(&m.display_name)
                                                        .size(TEXT_SM)
                                                        .color(if m.online {
                                                            p.ink
                                                        } else {
                                                            p.muted
                                                        }),
                                                )
                                                .on_hover_text(&m.display_name);
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        if m.is_owner {
                                                            status_pill(
                                                                ui,
                                                                if is_zh { "创建者" } else { "Owner" },
                                                                p.warning,
                                                                p.warning_tint,
                                                                p.warning_tint,
                                                            );
                                                        } else if m.is_admin {
                                                            status_pill(
                                                                ui,
                                                                if is_zh { "管理员" } else { "Admin" },
                                                                p.accent_teal,
                                                                p.accent_teal_tint,
                                                                p.accent_teal_tint,
                                                            );
                                                        } else if !m.academic_role.is_empty() {
                                                            crate::theme::paint_role_badge(
                                                                ui,
                                                                p,
                                                                &m.academic_role,
                                                            );
                                                        }
                                                    },
                                                );
                                            });
                                        })
                                        .response;
                                    if row_r.hovered() {
                                        ui.painter().rect_filled(
                                            row_r.rect,
                                            RADIUS_MD,
                                            p.surface_card.gamma_multiply(0.55),
                                        );
                                    }
                                },
                            )
                            .response;
                        if row.hovered() || row.contains_pointer() {
                            hovered_member = Some((m.clone(), row.rect));
                        }
                        row.context_menu(|ui| {
                            let is_self = m.user_id == uid;
                            let following = !is_self
                                && self.community.is_following(&uid, &m.user_id);
                            member_context_menu(
                                ui,
                                p,
                                is_zh,
                                m,
                                is_self,
                                following,
                                &mut member_action,
                            );
                        });
                    }
                });
            });

        let card_key = egui::Id::new(("pool_member_hover_card", &pool.id));
        let timer_key = egui::Id::new(("pool_member_hover_timer", &pool.id));
        let area_id = egui::Id::new(("pool_member_card_area", &pool.id));
        if let Some(action) = self.show_member_hover_for(
            ctx,
            p,
            is_zh,
            area_id,
            card_key,
            timer_key,
            hovered_member,
            &filtered,
            member_action.is_some(),
            my_avatar_id,
        ) {
            member_action = Some(action);
        }

        if let Some(action) = member_action {
            ctx.data_mut(|d| d.remove::<(String, egui::Rect, egui::Rect, egui::Pos2)>(card_key));
            self.apply_member_action(ctx, action, &uid, &uname);
        }
    }

    fn apply_member_action(
        &mut self,
        ctx: &egui::Context,
        action: MemberAction,
        uid: &str,
        uname: &str,
    ) {
            match action {
                MemberAction::Message(name) => {
                    self.community.tab = CommunityTab::Messages;
                    self.community.msg_category = MessageCategory::DirectMessages;
                    self.community.pin_dm_peer(&name);
                }
                MemberAction::Mention(name) => {
                    ctx.copy_text(format!("@{name} "));
                    self.community
                        .set_feedback(true, format!("已复制 @{name}"));
                }
                MemberAction::Poke(name) => {
                    let from = self.identity.user_name.clone();
                    self.community.poke_user(&name, &from, &uid);
                }
                MemberAction::ToggleFollow(target_id, target_name) => {
                    self.community
                        .toggle_follow(&uid, &target_id, &target_name);
                }
                MemberAction::ViewProfile(target_uid, target_name) => {
                    self.community.open_user_profile_window(
                        Some(target_uid),
                        &target_name,
                        &uid,
                        &uname,
                    );
                }
                MemberAction::EditProfile => {
                    self.community.nickname_draft = self.identity.user_name.clone();
                    self.community.sync_profile_drafts_from_loaded();
                    self.community
                        .readme_editor_state
                        .reset(&self.community.profile_readme_draft);
                    self.community.viewing_user_name = None;
                    self.community.profile_preview_mode = false;
                    self.community.profile_tab = crate::community::ProfileTab::Edit;
                    self.community.tab = CommunityTab::Profile;
                }
                MemberAction::CopyName(name) => {
                    ctx.copy_text(name.clone());
                    self.community
                        .set_feedback(true, format!("已复制用户名：{name}"));
                }
            }
    }

    #[allow(clippy::too_many_arguments)]
    fn show_member_hover_for(
        &mut self,
        ctx: &egui::Context,
        p: &ThemePalette,
        is_zh: bool,
        area_id: egui::Id,
        card_key: egui::Id,
        timer_key: egui::Id,
        hovered_member: Option<(PoolMemberInfo, egui::Rect)>,
        lookup_members: &[PoolMemberInfo],
        suppress_card: bool,
        my_avatar_id: Option<egui::TextureId>,
    ) -> Option<MemberAction> {
        type CardState = (String, egui::Rect, egui::Rect, egui::Pos2);
        type HoverTimer = (String, f64);
        let prev_card = ctx.data(|d| d.get_temp::<CardState>(card_key));
        let pointer = ctx.pointer_latest_pos();
        let now = ctx.input(|i| i.time);
        const HOVER_DELAY_SECS: f64 = 0.55;
        let pointer_on_prev = prev_card.as_ref().is_some_and(|(_, row_rect, card_rect, _)| {
            pointer.is_some_and(|p| {
                let row = row_rect.expand(2.0);
                let card = card_rect.expand(2.0);
                if row.contains(p) || card.contains(p) {
                    return true;
                }
                if p.y >= row_rect.top() - 4.0 && p.y <= row_rect.bottom() + 4.0 {
                    if card_rect.right() <= row_rect.left() + 2.0
                        && p.x >= card_rect.right() - 4.0
                        && p.x <= row_rect.left() + 4.0
                    {
                        return true;
                    }
                    if card_rect.left() >= row_rect.right() - 2.0
                        && p.x >= row_rect.right() - 4.0
                        && p.x <= card_rect.left() + 4.0
                    {
                        return true;
                    }
                }
                false
            })
        });
        let mut active_card: Option<(PoolMemberInfo, egui::Rect, Option<egui::Pos2>)> = None;
        if !suppress_card {
            if let Some((member, row_rect)) = hovered_member {
                let already_showing = prev_card.as_ref().is_some_and(|(prev_uid, _, _, _)| {
                    *prev_uid == member.user_id && pointer_on_prev
                });
                if already_showing {
                    let pos = prev_card.as_ref().map(|(_, _, _, pos)| *pos);
                    active_card = Some((member, row_rect, pos));
                } else {
                    let timer = ctx.data(|d| d.get_temp::<HoverTimer>(timer_key));
                    let started = match timer {
                        Some((uid_prev, started)) if uid_prev == member.user_id => started,
                        _ => {
                            ctx.data_mut(|d| {
                                d.insert_temp(timer_key, (member.user_id.clone(), now))
                            });
                            now
                        }
                    };
                    let elapsed = (now - started).max(0.0);
                    if elapsed >= HOVER_DELAY_SECS {
                        active_card = Some((member, row_rect, None));
                    } else {
                        let wait_ms = ((HOVER_DELAY_SECS - elapsed) * 1000.0).ceil() as u64;
                        ctx.request_repaint_after(std::time::Duration::from_millis(wait_ms.max(16)));
                    }
                }
            } else if let Some((prev_uid, row_rect, _card_rect, pos)) = prev_card.clone() {
                if pointer_on_prev {
                    if let Some(member) = lookup_members.iter().find(|m| m.user_id == prev_uid) {
                        active_card = Some((member.clone(), row_rect, Some(pos)));
                    }
                } else {
                    ctx.data_mut(|d| d.remove::<HoverTimer>(timer_key));
                }
            } else {
                ctx.data_mut(|d| d.remove::<HoverTimer>(timer_key));
            }
        } else {
            ctx.data_mut(|d| d.remove::<HoverTimer>(timer_key));
        }

        let mut card_action = None;
        if let Some((member, row_rect, prev_pos)) = active_card {
            let screen = ctx.screen_rect();
            let pos = prev_pos.unwrap_or_else(|| {
                let card_w = 330.0;
                let mut x = row_rect.right() + 8.0;
                if x + card_w > screen.right() - 8.0 {
                    x = (row_rect.left() - card_w - 8.0).max(screen.left() + 8.0);
                }
                let y = row_rect.top().clamp(screen.top() + 8.0, (screen.bottom() - 280.0).max(screen.top() + 8.0));
                egui::pos2(x, y)
            });
            let is_self = member.user_id == self.identity.user_id;
            let profile = if is_self {
                self.community.profile.clone()
            } else {
                self.profile_snapshot_for_target(Some(&member.user_id), &member.display_name)
            };
            let avatar_texture = if is_self {
                my_avatar_id
            } else {
                super::community_profile::github_avatar_url(&profile.github_url).and_then(
                    |url| {
                        self.community
                            .media_cache
                            .texture_and_size(ctx, &url)
                            .map(|(texture, _)| texture)
                    },
                )
            };
            let area_resp = egui::Area::new(area_id)
                .order(egui::Order::Tooltip)
                .fixed_pos(pos)
                .constrain(true)
                .fade_in(false)
                .show(ctx, |ui| {
                    card_action = show_member_card(
                        ui,
                        p,
                        is_zh,
                        &member,
                        is_self,
                        avatar_texture,
                        &profile,
                    );
                });
            let card_rect = area_resp.response.rect;
            ctx.data_mut(|d| {
                d.insert_temp(
                    card_key,
                    (member.user_id.clone(), row_rect, card_rect, pos),
                )
            });
        } else {
            ctx.data_mut(|d| d.remove::<CardState>(card_key));
        }
        card_action
    }

    /// Direct detachable, draggable, resizable independent OS viewport for Public Library Comments.
    /// Zero-flicker via hidden 2-frame warm-up + hide-on-close reuse, with a 48px left vertical icon rail
    /// supporting multiple simultaneously open library comment tabs!
    pub(super) fn draw_pool_comments_viewport(&mut self, ctx: &egui::Context, is_zh: bool) {
        if self.community.pools_comments_collapsed {
            self.community.comments_open_frames = 0;
            self.community.comments_viewport_visible = false;
            return;
        }
        // Keep open_comment_pool_ids synced with existing pools
        self.community.open_comment_pool_ids.retain(|id| {
            self.community.pools.iter().any(|p| &p.id == id)
        });
        if self.community.open_comment_pool_ids.is_empty() {
            if let Some(pid) = self.community.selected_pool_id.clone() {
                self.community.open_comment_pool_ids.push(pid.clone());
                self.community.active_comment_pool_id = Some(pid);
            }
        }
        if self
            .community
            .active_comment_pool_id
            .as_ref()
            .is_none_or(|id| !self.community.open_comment_pool_ids.contains(id))
        {
            self.community.active_comment_pool_id =
                self.community.open_comment_pool_ids.first().cloned();
        }
        let Some(pool) = self
            .community
            .active_comment_pool_id
            .as_ref()
            .and_then(|id| self.community.pools.iter().find(|x| &x.id == id))
            .cloned()
        else {
            return;
        };

        let dark = self.dark_mode;
        let accent = self.accent_preset;
        let vp_id = egui::ViewportId::from_hash_of("foliolab_pool_comments_viewport");
        let win_size = self
            .community
            .comments_open_initial_size
            .unwrap_or(egui::vec2(440.0, 520.0));
        let mut builder = egui::ViewportBuilder::default()
            .with_title(if is_zh { "FolioLab · 公开文库留言" } else { "FolioLab · Comments" })
            .with_decorations(false)
            .with_transparent(false)
            .with_visible(false)
            .with_inner_size([win_size.x.max(340.0), win_size.y.max(340.0)])
            .with_min_inner_size([340.0, 340.0]);
        if self.community.pools_comments_always_on_top {
            builder = builder.with_always_on_top();
        }
        if let Some(pos) = self.community.comments_open_initial_pos {
            builder = builder.with_position(pos);
        }

        ctx.show_viewport_immediate(vp_id, builder, |child, _| {
            let theme_key = egui::Id::new("pool_comments_vp_applied_theme");
            let prev_theme = child.data(|d| d.get_temp::<(bool, crate::theme::AccentPreset)>(theme_key));
            let cp = if prev_theme != Some((dark, accent)) {
                child.data_mut(|d| d.insert_temp(theme_key, (dark, accent)));
                apply_theme_with_accent(child, dark, accent)
            } else {
                ThemePalette::for_mode_with_accent(dark, accent)
            };
            let full_rect = child.screen_rect();
            let bg_painter = child.layer_painter(egui::LayerId::background());
            bg_painter.rect_filled(full_rect, 0.0, cp.canvas);

            let close_via_shortcut = !child.wants_keyboard_input()
                && crate::reader::prefs::shortcut_pressed(child, &self.reader_prefs.key_toggle_comments);
            let close_via_esc = !child.wants_keyboard_input()
                && child.input_mut(|i| {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                });
            if child.input(|i| i.viewport().close_requested()) || close_via_shortcut || close_via_esc {
                if let Some(pos) = self.community.comments_last_pos {
                    self.set_pref("comments_win_pos", &format!("{},{}", pos.x, pos.y));
                }
                if let Some(sz) = self.community.comments_last_size {
                    self.set_pref("comments_win_size", &format!("{},{}", sz.x, sz.y));
                }
                self.community.pools_comments_collapsed = true;
                self.community.comments_viewport_visible = false;
                self.community.comments_open_frames = 0;
                return;
            }
            crate::win_hooks::sync_window_and_flush_emojis(child);
            crate::theme::handle_window_resize_edges(child);
            self.community.comments_open_frames = self.community.comments_open_frames.saturating_add(1);
            if !self.community.comments_viewport_visible {
                if self.community.comments_open_frames >= 2 {
                    child.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    child.send_viewport_cmd(egui::ViewportCommand::Focus);
                    if self.community.pools_comments_always_on_top {
                        child.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                            egui::WindowLevel::AlwaysOnTop,
                        ));
                    }
                    self.community.comments_applied_always_on_top =
                        self.community.pools_comments_always_on_top;
                    self.community.comments_viewport_visible = true;
                } else {
                    child.request_repaint();
                }
            } else if self.community.comments_applied_always_on_top
                != self.community.pools_comments_always_on_top
            {
                let level = if self.community.pools_comments_always_on_top {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                };
                child.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
                self.community.comments_applied_always_on_top =
                    self.community.pools_comments_always_on_top;
            }
            if self.community.comments_open_frames >= 4 {
                child.input(|i| {
                    if let Some(outer) = i.viewport().outer_rect {
                        self.community.comments_last_pos = Some(outer.min);
                    }
                    if let Some(inner) = i.viewport().inner_rect {
                        if inner.width() >= 300.0 && inner.height() >= 260.0 {
                            self.community.comments_last_size = Some(inner.size());
                        }
                    }
                });
            }
            let wp_active = self.wallpaper.is_active_on(crate::wallpaper::WallpaperRegion::Center);
            let eff_p = if wp_active {
                self.wallpaper.paint_on_region(
                    child,
                    &bg_painter,
                    full_rect,
                    crate::wallpaper::WallpaperRegion::Center,
                    &cp,
                    dark,
                );
                cp.for_wallpaper(dark)
            } else {
                cp
            };

            let title = if is_zh {
                format!("{} · 留言", shorten(&pool.title, 16))
            } else {
                format!("{} · Comments", shorten(&pool.title, 18))
            };

            // Unified frameless titlebar
            egui::TopBottomPanel::top("pool_comments_vp_topbar")
                .exact_height(40.0)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(egui::Color32::TRANSPARENT)
                        .inner_margin(egui::Margin::symmetric(12, 6)),
                )
                .show(child, |ui| {
                    let bar_rect = ui.max_rect().expand2(egui::vec2(12.0, 6.0));
                    crate::theme::titlebar_drag_behavior(child, bar_rect, ui);
                    ui.painter().hline(
                        bar_rect.x_range(),
                        bar_rect.bottom(),
                        egui::Stroke::new(1.0_f32, eff_p.hairline_soft),
                    );
                    row_centered(ui, 28.0, |ui| {
                        let (ic_r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                        paint_icon(ui.painter(), ic_r, Icon::MessageSquare, eff_p.primary);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&title)
                                    .size(TEXT_BASE)
                                    .strong()
                                    .color(eff_p.ink),
                            )
                            .truncate(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            crate::theme::window_controls(ui, child, &eff_p);
                            if compact_button(ui, &eff_p, if is_zh { "导出" } else { "Export" })
                                .on_hover_text(if is_zh {
                                    "导出留言（仅内容，不包含用户信息）"
                                } else {
                                    "Export comments (content only, no user info)"
                                })
                                .clicked()
                            {
                                self.community.begin_pool_comment_export(
                                    &pool.id,
                                    &pool.title,
                                    true,
                                );
                            }
                        });
                    });
                });

            // Image #3 style 52px vertical left icon rail for switching multiple open library chats!
            let mut switch_to: Option<String> = None;
            let mut close_tab: Option<String> = None;
            let open_ids = self.community.open_comment_pool_ids.clone();
            egui::SidePanel::left("pool_comments_vp_rail")
                .exact_width(52.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(egui::Color32::TRANSPARENT)
                        .inner_margin(egui::Margin {
                            left: 6,
                            right: 6,
                            top: 8,
                            bottom: 10,
                        }),
                )
                .show(child, |ui| {
                    let rail_rect = ui.max_rect().expand2(egui::vec2(6.0, 8.0));
                    ui.painter().vline(
                        rail_rect.right(),
                        rail_rect.y_range(),
                        egui::Stroke::new(1.0_f32, eff_p.hairline_soft),
                    );
                    let rail_scroll_h = (ui.available_height() - 40.0).max(60.0);
                    egui::ScrollArea::vertical()
                        .id_salt("pool_comments_rail_scroll")
                        .max_height(rail_scroll_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.spacing_mut().item_spacing.y = 8.0;
                                for pid in &open_ids {
                                    let Some(pl) = self.community.pools.iter().find(|x| &x.id == pid).cloned() else {
                                        continue;
                                    };
                                    let is_active = self.community.active_comment_pool_id.as_deref() == Some(pid.as_str());
                                    let is_uni = !pl.university.trim().is_empty();
                                    let theme = is_uni
                                        .then(|| self.community.theme_for_university(&pl.university).cloned())
                                        .flatten();
                                    let custom_icon = (!is_uni)
                                        .then(|| self.community.pool_icon_for(&pl.id))
                                        .flatten();
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(38.0, 38.0),
                                        egui::Sense::click(),
                                    );
                                    if ui.is_rect_visible(rect) {
                                        if is_active {
                                            ui.painter().rect_filled(
                                                rect,
                                                egui::CornerRadius::same(10),
                                                eff_p.primary_tint,
                                            );
                                            ui.painter().rect_stroke(
                                                rect,
                                                egui::CornerRadius::same(10),
                                                egui::Stroke::new(1.5_f32, eff_p.primary),
                                                egui::StrokeKind::Inside,
                                            );
                                        } else if resp.hovered() {
                                            ui.painter().rect_filled(
                                                rect,
                                                egui::CornerRadius::same(10),
                                                eff_p.surface_card,
                                            );
                                        }
                                        let icon_rect = rect.shrink(5.0);
                                        if is_uni {
                                            ui.painter().circle_filled(icon_rect.center(), 14.0, eff_p.surface_input);
                                            paint_pool_emblem(child, ui.painter(), icon_rect.shrink(1.0), theme.as_ref(), &mut self.community.media_cache, eff_p.primary);
                                        } else if let Some(ip) = custom_icon.as_deref() {
                                            if let Some((tex, sz)) = self.community.media_cache.texture_and_size(child, ip) {
                                                let uv = crate::community::cover_uv(egui::vec2(28.0, 28.0), sz);
                                                ui.painter().image(tex, icon_rect, uv, egui::Color32::WHITE);
                                            } else {
                                                paint_icon(ui.painter(), icon_rect.shrink(3.0), Icon::Library, eff_p.primary);
                                            }
                                        } else {
                                            paint_icon(ui.painter(), icon_rect.shrink(3.0), Icon::Library, eff_p.primary);
                                        }
                                    }
                                    let resp = resp.on_hover_text(&pl.title);
                                    if resp.clicked() {
                                        switch_to = Some(pid.clone());
                                    }
                                    resp.context_menu(|ui| {
                                        apply_context_menu_style(ui, &eff_p);
                                        if remove_action(ui, &eff_p, if is_zh { "关闭此会话" } else { "Close tab" }) {
                                            close_tab = Some(pid.clone());
                                        }
                                    });
                                }
                            });
                        });
                    // Bottom-left Pin (Always-on-Top) toggle button
                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                        ui.add_space(1.0);
                        row_centered(ui, 34.0, |ui| {
                            let pinned = self.community.pools_comments_always_on_top;
                            if icon_button(
                                ui,
                                Icon::Pin,
                                if pinned { eff_p.primary } else { eff_p.muted },
                                if pinned { eff_p.primary_tint } else { eff_p.surface_card },
                                if pinned { Some(eff_p.primary_tint) } else { None },
                                26.0,
                            )
                            .on_hover_text(if is_zh {
                                if pinned {
                                    "取消置顶"
                                } else {
                                    "窗口置顶（切换文库不隐藏）"
                                }
                            } else if pinned {
                                "Unpin window"
                            } else {
                                "Always on top"
                            })
                            .clicked()
                            {
                                self.community.pools_comments_always_on_top = !pinned;
                                self.set_pref(
                                    "comments_always_on_top",
                                    if self.community.pools_comments_always_on_top {
                                        "1"
                                    } else {
                                        "0"
                                    },
                                );
                            }
                        });
                    });
                });
            if let Some(target_id) = switch_to {
                let uid = self.identity.user_id.clone();
                self.community.active_comment_pool_id = Some(target_id.clone());
                self.community.load_pool_comments(&target_id, &uid);
            }
            if let Some(rm_id) = close_tab {
                self.community.open_comment_pool_ids.retain(|x| x != &rm_id);
                if self.community.open_comment_pool_ids.is_empty() {
                    self.community.pools_comments_collapsed = true;
                    self.community.active_comment_pool_id = None;
                } else if self.community.active_comment_pool_id.as_deref() == Some(rm_id.as_str()) {
                    let next = self.community.open_comment_pool_ids[0].clone();
                    let uid = self.identity.user_id.clone();
                    self.community.active_comment_pool_id = Some(next.clone());
                    self.community.load_pool_comments(&next, &uid);
                }
            }

            // Unified CentralPanel (transparent over continuous background — zero seam!)
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::NONE
                        .fill(egui::Color32::TRANSPARENT)
                        .inner_margin(egui::Margin::symmetric(12, 10)),
                )
                .show(child, |ui| {
                    let preview_extra = if self.community.pool_comment_media.is_empty() {
                        0.0
                    } else {
                        68.0
                    };
                    let body_h = (ui.available_height() - 42.0 - preview_extra).max(120.0);
                    self.pool_discussion_floating(child, ui, &eff_p, &pool, is_zh, body_h);
                });
            // Render clicked images / avatars directly inside the comments viewport so Esc works immediately
            // and viewing works even when the main Public Library window is minimized or closed.
            self.draw_community_lightbox(child, &eff_p);
            if self.community.export_dialog.from_comments_viewport {
                self.community_export_modal(child, &eff_p, is_zh);
            }
        });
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
        let target_label = collection
            .and_then(|cid| self.collections.iter().find(|c| c.id == cid).map(|c| c.name.clone()))
            .unwrap_or_else(|| "全部文献".to_owned());
        match result
            .map_err(|err| err.to_string())
            .and_then(|_| self.reload())
        {
            Ok(()) => self.community.set_feedback(
                true,
                format!("已收入「{target_label}」，共 {} 篇", papers.len()),
            ),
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
        let is_zh = self.language == Language::Chinese;
        let selected = self.community.selected_pool_paper_id.as_ref() == Some(&paper.id);
        let read = false;
        let uid = self.identity.user_id.clone();
        let uname = self.identity.user_name.clone();
        let author_member = PoolMemberInfo {
            user_id: paper.contributor_id.clone(),
            display_name: paper.contributor_name.clone(),
            user_color: String::new(),
            academic_role: paper.contributor_role.clone(),
            is_owner: pool.owner_id == paper.contributor_id,
            is_admin: paper.contributor_id == uid && self.community.is_dev_admin,
            online: self.community.open && paper.contributor_id == uid,
        };
        let mut author_hovered: Option<(PoolMemberInfo, egui::Rect)> = None;
        let mut author_action: Option<MemberAction> = None;
        self.ensure_avatar_texture(ctx);
        let my_avatar_id = self.avatar_texture.as_ref().map(|t| t.id());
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
                    (ui.available_width() - 8.).max(60.),
                    egui::RichText::new(&paper.title).strong().color(p.ink),
                )
                .on_hover_text(&paper.title);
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
                let author_resp = ui.link(&paper.contributor_name);
                if author_resp.hovered() || author_resp.contains_pointer() {
                    author_hovered = Some((author_member.clone(), author_resp.rect));
                }
                author_resp.context_menu(|ui| {
                    let is_self = paper.contributor_id == uid;
                    let following =
                        !is_self && self.community.is_following(&uid, &paper.contributor_id);
                    member_context_menu(
                        ui,
                        p,
                        is_zh,
                        &author_member,
                        is_self,
                        following,
                        &mut author_action,
                    );
                });
                if author_resp.clicked() {
                    self.community.open_user_profile_window(
                        Some(paper.contributor_id.clone()),
                        &paper.contributor_name,
                        &uid,
                        &uname,
                    );
                }
                crate::theme::paint_role_badge(ui, p, &paper.contributor_role);
                let solid_bg = p.opaque().surface_input;
                let (uni_count, holdings) = self.community.cross_pool_holdings_for_paper(paper);
                if uni_count > 0 || holdings.len() > 1 {
                    let hold_label = if uni_count > 0 && holdings.len() > uni_count {
                        format!("{uni_count} 校 · {} 库收录", holdings.len())
                    } else if uni_count > 0 {
                        format!("{uni_count} 校收录")
                    } else {
                        format!("{} 库收录", holdings.len())
                    };
                    let hover_list = holdings
                        .iter()
                        .map(|(_, t, u)| {
                            if u.trim().is_empty() {
                                t.clone()
                            } else {
                                format!("{u}（{t}）")
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    let hold_popup = ui.make_persistent_id(("paper_holdings", &paper.id));
                    let hold_btn = ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(hold_label)
                                    .size(TEXT_XS)
                                    .color(p.accent_teal),
                            )
                            .corner_radius(RADIUS_PILL)
                            .fill(p.accent_teal_tint)
                            .stroke(egui::Stroke::NONE),
                        )
                        .on_hover_text(hover_list);
                    if hold_btn.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(hold_popup));
                    }
                    egui::popup_below_widget(
                        ui,
                        hold_popup,
                        &hold_btn,
                        egui::PopupCloseBehavior::CloseOnClickOutside,
                        |ui| {
                            egui::Frame::NONE
                                .fill(solid_bg)
                                .corner_radius(RADIUS_MD)
                                .inner_margin(egui::Margin::same(8))
                                .show(ui, |ui| {
                                    ui.set_width(276.);
                                    egui::ScrollArea::vertical()
                                        .max_height(210.)
                                        .show(ui, |ui| {
                                            ui.vertical(|ui| {
                                                ui.set_min_width(ui.available_width());
                                                for (h_pid, h_title, h_uni) in &holdings {
                                                    let is_cur = h_pid == &pool.id;
                                                    let target_pool = self
                                                        .community
                                                        .pools
                                                        .iter()
                                                        .find(|x| &x.id == h_pid)
                                                        .cloned();
                                                    let can_open = target_pool
                                                        .as_ref()
                                                        .is_some_and(|tp| self.community.can_access_pool(tp));
                                                    row_centered(ui, 26., |ui| {
                                                        let name = if h_uni.trim().is_empty() {
                                                            h_title.clone()
                                                        } else {
                                                            h_uni.clone()
                                                        };
                                                        left_text(
                                                            ui,
                                                            (ui.available_width() - 62.).max(80.),
                                                            egui::RichText::new(&name)
                                                                .size(TEXT_SM)
                                                                .color(if is_cur { p.primary } else { p.ink }),
                                                        )
                                                        .on_hover_text(h_title);
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(egui::Align::Center),
                                                            |ui| {
                                                                if is_cur {
                                                                    ui.weak("当前");
                                                                } else if can_open
                                                                    && compact_button(ui, p, "查看").clicked()
                                                                {
                                                                    let uid = self.identity.user_id.clone();
                                                                    self.reset_pool_context();
                                                                    self.community.selected_pool_id =
                                                                        Some(h_pid.clone());
                                                                    self.community
                                                                        .expanded_pool_ids
                                                                        .insert(h_pid.clone());
                                                                    self.community.load_pool_folders(h_pid);
                                                                    self.community.load_pool_papers(h_pid);
                                                                    self.community
                                                                        .load_pool_comments(h_pid, &uid);
                                                                    self.community
                                                                        .sync_open_comments_for_pool(h_pid, &uid);
                                                                    ui.memory_mut(|m| m.close_popup());
                                                                }
                                                            },
                                                        );
                                                    });
                                                }
                                            });
                                        });
                                });
                        },
                    );
                }
                let linked_blogs = self.community.linked_blogs_for_paper(paper);
                if !linked_blogs.is_empty() {
                    let blog_popup = ui.make_persistent_id(("paper_blogs", &paper.id));
                    let blog_btn = ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(format!("{} 篇博客", linked_blogs.len()))
                                    .size(TEXT_XS)
                                    .color(p.primary),
                            )
                            .corner_radius(RADIUS_PILL)
                            .fill(p.primary_tint)
                            .stroke(egui::Stroke::NONE),
                        )
                        .on_hover_text("查看关联博客");
                    if blog_btn.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(blog_popup));
                    }
                    egui::popup_below_widget(
                        ui,
                        blog_popup,
                        &blog_btn,
                        egui::PopupCloseBehavior::CloseOnClickOutside,
                        |ui| {
                            egui::Frame::NONE
                                .fill(solid_bg)
                                .corner_radius(RADIUS_MD)
                                .inner_margin(egui::Margin::same(8))
                                .show(ui, |ui| {
                                    ui.set_width(296.);
                                    egui::ScrollArea::vertical()
                                        .max_height(210.)
                                        .show(ui, |ui| {
                                            ui.vertical(|ui| {
                                                ui.set_min_width(ui.available_width());
                                                for (b_id, b_title, b_author) in &linked_blogs {
                                                    row_centered(ui, 26., |ui| {
                                                        left_text(
                                                            ui,
                                                            (ui.available_width() - 62.).max(80.),
                                                            egui::RichText::new(b_title)
                                                                .size(TEXT_SM)
                                                                .color(p.ink),
                                                        )
                                                        .on_hover_text(format!("{b_title}\n作者：{b_author}"));
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(egui::Align::Center),
                                                            |ui| {
                                                                if compact_button(ui, p, "阅读").clicked() {
                                                                    let uid = self.identity.user_id.clone();
                                                                    self.community.tab = CommunityTab::Blog;
                                                                    self.community.blog_sub_tab =
                                                                        BlogSubTab::Plaza;
                                                                    self.community.selected_post_id =
                                                                        Some(b_id.clone());
                                                                    self.community
                                                                        .load_post_comments(b_id, &uid);
                                                                    ui.memory_mut(|m| m.close_popup());
                                                                }
                                                            },
                                                        );
                                                    });
                                                }
                                            });
                                        });
                                });
                        },
                    );
                }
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
            let default_cid = self
                .community
                .pref_default_import_collection_id
                .filter(|cid| self.collections.iter().any(|c| c.id == *cid));
            ctx_submenu(
                ui,
                p,
                ("pool_import", &paper.id),
                &format!("收入指定合集{suffix}"),
                |ui| {
                    if action(ui, p, "全部文献（设为默认）") {
                        self.community.pref_default_import_collection_id = None;
                        self.import_pool_papers(&target_papers, None);
                    }
                    egui::ScrollArea::vertical()
                        .max_height(280.)
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                for collection in self.collections.clone() {
                                    let is_def = default_cid == Some(collection.id);
                                    let lbl = if is_def {
                                        format!("{}（默认）", collection.name)
                                    } else {
                                        collection.name.clone()
                                    };
                                    if action(ui, p, &lbl) {
                                        self.community.pref_default_import_collection_id = Some(collection.id);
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
            if self.groups.is_empty() {
                ctx_menu_item(
                    ui,
                    p,
                    &format!("关联到讨论组{suffix}"),
                    None,
                    false,
                )
                .on_hover_text(if is_zh {
                    "暂无讨论组，请先创建或加入讨论组"
                } else {
                    "No discussion groups yet"
                });
            } else {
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
            }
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
                let current_folder = self.community.selected_pool_folder_id.clone();
                let mut move_options: Vec<(Option<String>, String)> = Vec::new();
                if current_folder.is_some() {
                    move_options.push((None, "根目录".to_owned()));
                }
                for folder in self.community.pool_folders.clone() {
                    if Some(&folder.id) != current_folder.as_ref() {
                        move_options.push((Some(folder.id), folder.name));
                    }
                }
                if move_options.is_empty() {
                    ctx_menu_item(
                        ui,
                        p,
                        &format!("移动到子目录{suffix}"),
                        None,
                        false,
                    )
                    .on_hover_text(if is_zh {
                        "没有其他可移动的目录"
                    } else {
                        "No other folders"
                    });
                } else {
                    ctx_submenu(
                        ui,
                        p,
                        ("pool_move", &paper.id),
                        &format!("移动到子目录{suffix}"),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(280.)
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        for (folder_id, name) in move_options {
                                            if action(ui, p, &name) {
                                                self.community.move_pool_papers(
                                                    &ids,
                                                    folder_id.clone(),
                                                    &uid,
                                                );
                                            }
                                        }
                                    });
                                });
                        },
                    );
                }
            }
            if action(ui, p, &format!("复制引用 (GB/T 7714){suffix}")) {
                ctx.copy_text(
                    target_papers
                        .iter()
                        .map(|x| format_reference(&citation_paper(x), CitationStyle::GbT7714))
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                self.community
                    .set_feedback(true, if is_zh { "已复制引用" } else { "Citation copied" });
            }
            if action(ui, p, &format!("复制 BibTeX{suffix}")) {
                ctx.copy_text(
                    target_papers
                        .iter()
                        .map(|x| bibtex_for(&citation_paper(x)))
                        .collect::<Vec<_>>()
                        .join("\n\n"),
                );
                self.community
                    .set_feedback(true, if is_zh { "已复制 BibTeX" } else { "BibTeX copied" });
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
        let card_key = egui::Id::new(("pool_author_hover_card", &paper.id));
        let timer_key = egui::Id::new(("pool_author_hover_timer", &paper.id));
        let area_id = egui::Id::new(("pool_author_card_area", &paper.id));
        let lookup = [author_member];
        if let Some(action) = self.show_member_hover_for(
            ctx,
            p,
            is_zh,
            area_id,
            card_key,
            timer_key,
            author_hovered,
            &lookup,
            author_action.is_some(),
            my_avatar_id,
        ) {
            author_action = Some(action);
        }
        if let Some(action) = author_action {
            ctx.data_mut(|d| d.remove::<(String, egui::Rect, egui::Rect, egui::Pos2)>(card_key));
            self.apply_member_action(ctx, action, &uid, &uname);
        }
    }

    fn pool_discussion_floating(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        pool: &PublicPool,
        is_zh: bool,
        body_h: f32,
    ) {
        let uid = self.identity.user_id.clone();
        let uname = self.identity.user_name.clone();
        egui::ScrollArea::vertical()
            .id_salt(("pool_comments_float", &pool.id))
            .max_height(body_h)
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    let mut any = false;
                    for c in self.community.pool_comments.clone() {
                        if c.pool_id != pool.id {
                            continue;
                        }
                        any = true;
                        ui.push_id(&c.id, |ui| {
                            let mut reply = false;
                            let resp = clickable_card(ui, p, false, egui::Sense::click(), |ui| {
                                ui.set_min_width(ui.available_width());
                                row_centered(ui, 22., |ui| {
                                    self.pool_author(ui, &c.author_id, &c.author_name);
                                    crate::theme::paint_role_badge(ui, p, &c.author_role);
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.weak(format_short_time(&c.created_at));
                                    });
                                });
                                if !c.content.is_empty() {
                                    ui.add(egui::Label::new(&c.content).wrap());
                                }
                                for path in &c.media_paths {
                                    self.community
                                        .media_cache
                                        .paint_media(ctx, ui, path, 220., 160.);
                                }
                                row_centered(ui, 22., |ui| {
                                    let color = if c.liked_by_me { p.error } else { p.muted };
                                    if icon_button(ui, Icon::Heart, color, p.surface_card, None, 20.)
                                        .on_hover_text(if is_zh { "点赞" } else { "Like" })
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
                                    reply = ui.link(if is_zh { "回复" } else { "Reply" }).clicked();
                                });
                            });
                            resp.context_menu(|ui| {
                                apply_context_menu_style(ui, p);
                                if action(ui, p, if is_zh { "复制留言" } else { "Copy comment" }) {
                                    ctx.copy_text(c.content.clone());
                                }
                                reply |= action(ui, p, if is_zh { "回复" } else { "Reply" });
                                if (c.author_id == uid || pool.owner_id == uid)
                                    && remove_action(ui, p, if is_zh { "删除留言" } else { "Delete comment" })
                                {
                                    self.community.delete_pool_comment(&c.id, &uid);
                                }
                            });
                            if reply {
                                let mention = format!("@{} ", c.author_name);
                                if !self.community.pool_comment_draft.starts_with(&mention) {
                                    self.community.pool_comment_draft.insert_str(0, &mention);
                                }
                            }
                        });
                        ui.add_space(4.0);
                    }
                    if !any {
                        ui.add_space(32.0);
                        ui.vertical_centered(|ui| {
                            ui.weak(if is_zh { "暂无留言，发一条开启讨论吧" } else { "No comments yet" });
                        });
                    }
                });
        });
        ui.add_space(6.0);
        let mention_users = self.community.followed_users();
        let c = &mut self.community;
        let is_guest = c.is_guest_readonly();
        attachment_previews(ui, &mut c.media_cache, &mut c.pool_comment_media, ("pool_attachments", &pool.id));
        let _ = super::mention_suggestions(
            ui,
            &mention_users,
            &mut c.pool_comment_draft,
            p,
            is_zh,
            ("pool_mention_picker", &pool.id),
        );
        row_centered(ui, 36., |ui| {
            let directory = c.media_dir();
            let total_w = ui.available_width();
            let right_w = 72.0;
            let input_w = (total_w - right_w).max(80.0);
            let mut ctrl_enter = false;
            ui.allocate_ui(egui::vec2(input_w, 34.0), |ui| {
                ui.set_max_width(input_w);
                ui.add_enabled_ui(!is_guest, |ui| {
                    let (_, submitted) = attachment_input_with_ctrl_enter(
                        ui,
                        egui::TextEdit::multiline(&mut c.pool_comment_draft)
                            .margin(egui::Margin::symmetric(8, 5))
                            .desired_rows(1)
                            .desired_width(input_w - 4.0),
                        ("pool_comment", &pool.id),
                        &directory,
                        &mut c.pool_comment_media,
                    );
                    ctrl_enter = submitted;
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let send_btn = ui.add_enabled_ui(!is_guest, |ui| {
                    icon_button(
                        ui,
                        Icon::Send,
                        p.on_primary,
                        p.primary_hover,
                        Some(p.primary),
                        26.,
                    )
                }).inner
                .on_hover_text(if is_zh { "发送留言 (Ctrl+Enter)" } else { "Send comment (Ctrl+Enter)" })
                .on_disabled_hover_text(if is_zh { "游客仅可浏览，请先申请认证" } else { "Guests can only browse; verify to comment" });
                if send_btn.clicked() || (!is_guest && ctrl_enter) {
                    c.add_pool_comment(&pool.id, &uid, &uname);
                }
                let img_btn = ui.add_enabled_ui(!is_guest, |ui| {
                    icon_button(ui, Icon::Image, p.muted, p.surface_card, None, 26.)
                }).inner
                .on_hover_text(if is_zh { "添加图片或 GIF" } else { "Add image / GIF" });
                if img_btn.clicked() {
                    c.start_file_pick(
                        &uid,
                        FilePickTarget::PoolCommentMedia {
                            pool_id: pool.id.clone(),
                        },
                    );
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
        modal_window(ctx, p, "学校文库背景 · 校内投票")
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
        let zh = self.language == Language::Chinese;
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
                modal_window(ctx, p, "自定义文库外观")
                    .open(&mut open)
                    .default_width(width)
                    .show(ctx, |ui| {
                        ui.set_width(width);
                        ui.vertical(|ui| {
                            ui.strong(&pool.title);
                            ui.add_space(6.0);
                            // Custom circular icon for ordinary pools
                            row_centered(ui, 28.0, |ui| {
                                ui.label(egui::RichText::new("文库图标").size(TEXT_SM).color(p.body));
                                if compact_button(ui, p, "更换图标…").clicked() {
                                    if let Some(src) = rfd::FileDialog::new()
                                        .add_filter("Image", &["png", "jpg", "jpeg", "webp"])
                                        .pick_file()
                                    {
                                        let dir = c.media_dir();
                                        let dst = dir.join(format!("pool_icon_{}_{}.png", pool.id, uuid::Uuid::new_v4()));
                                        match crate::community::CommunityState::save_circular_icon_png(&src, &dst) {
                                            Ok(()) => {
                                                c.save_pool_icon(&pool.id, &dst.to_string_lossy());
                                                c.set_feedback(true, "已更新圆形文库图标");
                                            }
                                            Err(e) => c.set_feedback(false, e),
                                        }
                                    }
                                }
                                if c.pool_icon_for(&pool.id).is_some()
                                    && compact_button(ui, p, "恢复默认图标").clicked()
                                {
                                    c.save_pool_icon(&pool.id, "");
                                    c.set_feedback(true, "已恢复默认图标");
                                }
                            });
                            ui.add_space(6.0);
                            row_centered(ui, 28.0, |ui| {
                                ui.label(egui::RichText::new("文库背景").size(TEXT_SM).color(p.body));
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
                                                    let raw_src = c.pool_bg_image_draft.clone();
                                                    if c.set_pool_background(&pool.id, &cropped, uid) {
                                                        c.save_pool_bg_source(&pool.id, &raw_src);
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
                let uni_opt = c.pool_affiliation().map(str::to_owned);
                row_centered(ui, 28., |ui| {
                    ui.label(egui::RichText::new("文库类型").size(TEXT_SM).color(p.body));
                    if ui.selectable_label(!c.new_pool_bind_uni && !c.new_pool_campus_only, "其他").clicked() {
                        c.new_pool_bind_uni = false;
                        c.new_pool_campus_only = false;
                    }
                    let uni_btn = ui.add_enabled(
                        uni_opt.is_some(),
                        egui::Button::new("高校").selected(c.new_pool_bind_uni || c.new_pool_campus_only),
                    );
                    if uni_btn
                        .on_disabled_hover_text("需先通过高校认证后才可创建高校文库")
                        .clicked()
                    {
                        c.new_pool_bind_uni = true;
                    }
                });
                let mut enter = field(ui, p, "名称", true, &mut c.new_pool_title);
                enter |= field(ui, p, "学科类别", false, &mut c.new_pool_discipline);
                enter |= field(ui, p, "研究方向", false, &mut c.new_pool_tags);
                enter |= field(ui, p, "简介", false, &mut c.new_pool_desc);
                if (c.new_pool_bind_uni || c.new_pool_campus_only) && c.profile.edu_verified {
                    row_centered(ui, 28., |ui| {
                        crate::theme::toggle_switch(ui, p, &mut c.new_pool_campus_only);
                        ui.label("仅限本校师生可见");
                    });
                } else {
                    c.new_pool_campus_only = false;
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
                let mut enter = field(ui, p, "名称", true, &mut c.new_pool_folder_name);
                enter |= field(ui, p, "备注", false, &mut c.new_pool_folder_note);
                row_centered(ui, 30., |ui| {
                    if primary_button(ui, p, "创建").clicked() || enter {
                        let name = c.new_pool_folder_name.clone();
                        let note = c.new_pool_folder_note.clone();
                        c.create_pool_folder_with_note(
                            &pool_id,
                            c.selected_pool_folder_id.clone(),
                            &name,
                            &note,
                            uid,
                        );
                    }
                    if secondary_button(ui, p, "取消").clicked() {
                        c.new_pool_folder_open = false;
                        c.new_pool_folder_name.clear();
                        c.new_pool_folder_note.clear();
                    }
                });
            });
            if !open {
                c.new_pool_folder_open = false;
                c.new_pool_folder_name.clear();
                c.new_pool_folder_note.clear();
            }
        }
        if let Some(edit_fid) = c.editing_folder_id.clone() {
            let mut open = !dialog_escape(ctx);
            window("编辑子目录").open(&mut open).show(ctx, |ui| {
                let mut enter = field(ui, p, "名称", true, &mut c.edit_folder_name);
                enter |= field(ui, p, "备注", false, &mut c.edit_folder_note);
                row_centered(ui, 30., |ui| {
                    if primary_button(ui, p, "保存").clicked() || enter {
                        let name = c.edit_folder_name.clone();
                        let note = c.edit_folder_note.clone();
                        c.update_pool_folder(&edit_fid, &name, &note, uid);
                    }
                    if secondary_button(ui, p, "取消").clicked() {
                        c.editing_folder_id = None;
                        c.edit_folder_name.clear();
                        c.edit_folder_note.clear();
                    }
                });
            });
            if !open {
                c.editing_folder_id = None;
                c.edit_folder_name.clear();
                c.edit_folder_note.clear();
            }
        }
        if c.show_pool_announcement_modal {
            let target_pool = c
                .pool_announcement_pool_id
                .as_ref()
                .and_then(|pid| c.pools.iter().find(|pl| &pl.id == pid))
                .cloned();
            let mut open = target_pool.is_some() && !dialog_escape(ctx);
            if let Some(pl) = target_pool {
                let can_edit = c.can_edit_pool_announcement(&pl, uid);
                modal_window(ctx, p, "文库公告")
                    .open(&mut open)
                    .default_width(420.0)
                    .show(ctx, |ui| {
                        ui.set_min_width(380.0);
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(&pl.title)
                                    .size(TEXT_BASE)
                                    .strong()
                                    .color(p.ink),
                            );
                            ui.add_space(6.0);
                            if can_edit {
                                ui.add(
                                    egui::TextEdit::multiline(&mut c.pool_announcement_draft)
                                        .margin(egui::Margin::symmetric(10, 6))
                                        .desired_rows(6)
                                        .desired_width(ui.available_width()),
                                );
                                ui.add_space(10.0);
                                row_centered(ui, 30.0, |ui| {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if primary_button(ui, p, "保存公告").clicked() {
                                                let draft = c.pool_announcement_draft.clone();
                                                c.update_pool_announcement(&pl.id, &draft, uid);
                                            }
                                            if secondary_button(ui, p, "取消").clicked() {
                                                c.show_pool_announcement_modal = false;
                                            }
                                        },
                                    );
                                });
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt(("pool_ann_modal_scroll", &pl.id))
                                    .max_height(260.0)
                                    .show(ui, |ui| {
                                        ui.vertical(|ui| {
                                            ui.set_min_width(ui.available_width());
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(
                                                        if pl.announcement.trim().is_empty() {
                                                            "暂无公告"
                                                        } else {
                                                            pl.announcement.trim()
                                                        },
                                                    )
                                                    .size(TEXT_SM)
                                                    .color(p.body),
                                                )
                                                .wrap()
                                                .selectable(true),
                                            );
                                        });
                                    });
                                if !pl.announcement.trim().is_empty() {
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        if secondary_button(
                                            ui,
                                            p,
                                            if zh { "复制公告" } else { "Copy announcement" },
                                        )
                                        .clicked()
                                        {
                                            ctx.copy_text(pl.announcement.trim().to_owned());
                                            c.set_feedback(
                                                true,
                                                if zh { "已复制公告" } else { "Announcement copied" },
                                            );
                                        }
                                    });
                                }
                            }
                        });
                    });
            }
            if !open {
                c.show_pool_announcement_modal = false;
                c.pool_announcement_pool_id = None;
            }
        }
        if let Some((del_pool_id, del_folder_id, del_folder_name, paper_count)) =
            c.pending_delete_pool_folder.clone()
        {
            let mut open = !dialog_escape(ctx);
            let mut confirm = false;
            let mut cancel = false;
            // Collect non-deleted folders in the same pool for migration target
            let mut rm_ids = std::collections::HashSet::new();
            rm_ids.insert(del_folder_id.clone());
            loop {
                let before = rm_ids.len();
                for f in &c.pool_folders {
                    if f.pool_id == del_pool_id
                        && f.parent_id.as_deref().is_some_and(|pid| rm_ids.contains(pid))
                    {
                        rm_ids.insert(f.id.clone());
                    }
                }
                if rm_ids.len() == before {
                    break;
                }
            }
            let target_folders: Vec<(Option<String>, String)> =
                std::iter::once((None, "根目录（默认）".to_owned()))
                    .chain(
                        c.pool_folders
                            .iter()
                            .filter(|f| f.pool_id == del_pool_id && !rm_ids.contains(&f.id))
                            .map(|f| (Some(f.id.clone()), f.name.clone())),
                    )
                    .collect();
            let current_target_label = target_folders
                .iter()
                .find(|(id, _)| *id == c.delete_folder_target_id)
                .map(|(_, name)| name.as_str())
                .unwrap_or("根目录（默认）")
                .to_owned();
            window("删除子目录").open(&mut open).show(ctx, |ui| {
                ui.set_min_width(340.0);
                ui.label(
                    egui::RichText::new(format!("确定要删除子目录「{del_folder_name}」吗？"))
                        .strong()
                        .color(p.ink),
                );
                if paper_count > 0 {
                    ui.add_space(6.0);
                    ui.weak(format!("该目录（含下级子目录）内共有 {paper_count} 篇文献，请选择处理方式："));
                    ui.add_space(6.0);
                    row_centered(ui, 28.0, |ui| {
                        ui.radio_value(&mut c.delete_folder_remove_papers, false, "移动文献到");
                        aligned_dropdown(
                            ui,
                            p,
                            "del_folder_move_target",
                            150.0,
                            &current_target_label,
                            |ui| {
                                for (tid, tname) in &target_folders {
                                    if ctx_menu_item(ui, p, tname, None, true).clicked() {
                                        c.delete_folder_target_id = tid.clone();
                                        c.delete_folder_remove_papers = false;
                                        ui.memory_mut(|m| m.close_popup());
                                    }
                                }
                            },
                        );
                    });
                    row_centered(ui, 26.0, |ui| {
                        ui.radio_value(
                            &mut c.delete_folder_remove_papers,
                            true,
                            egui::RichText::new("连同目录内文献一并永久删除").color(p.error),
                        );
                    });
                } else {
                    ui.add_space(4.0);
                    ui.weak("该目录为空，删除后不可撤销。");
                }
                ui.add_space(10.0);
                row_centered(ui, 30.0, |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let enter = !ctx.wants_keyboard_input()
                            && ctx.input(|i| i.key_pressed(egui::Key::Enter));
                        if primary_button(
                            ui,
                            p,
                            if c.delete_folder_remove_papers { "确认删除" } else { "确定" },
                        )
                        .clicked()
                            || enter
                        {
                            confirm = true;
                        }
                        if secondary_button(ui, p, "取消").clicked() {
                            cancel = true;
                        }
                    });
                });
            });
            if confirm {
                let remove_papers = c.delete_folder_remove_papers;
                let target_id = c.delete_folder_target_id.clone();
                c.pending_delete_pool_folder = None;
                c.delete_pool_folder_with_action(
                    &del_folder_id,
                    uid,
                    remove_papers,
                    target_id.as_deref(),
                );
            } else if !open || cancel {
                c.pending_delete_pool_folder = None;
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
