use super::*;

fn setting_card(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    width: f32,
    title: &str,
    subtitle: &str,
    right: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::NONE
        .fill(p.surface_input)
        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(16, 13))
        .show(ui, |ui| {
            ui.set_width((width - 32.0).max(200.0));
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width((width - 210.0).max(140.0));
                    ui.label(
                        egui::RichText::new(title)
                            .size(TEXT_BASE)
                            .strong()
                            .color(p.ink),
                    );
                    if !subtitle.is_empty() {
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(subtitle)
                                    .size(TEXT_XS)
                                    .color(p.muted),
                            )
                            .wrap(),
                        );
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
            });
        });
}

fn segmented_pill(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    left_label: &str,
    right_label: &str,
    right_active: bool,
) -> Option<bool> {
    let mut changed = None;
    egui::Frame::NONE
        .fill(p.surface_card)
        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
        .corner_radius(egui::CornerRadius::same(16))
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (is_right, label) in [(false, left_label), (true, right_label)] {
                    let active = right_active == is_right;
                    let btn = egui::Button::new(
                        egui::RichText::new(label)
                            .size(TEXT_SM)
                            .color(if active { p.ink } else { p.muted }),
                    )
                    .fill(if active {
                        p.surface_input
                    } else {
                        egui::Color32::TRANSPARENT
                    })
                    .stroke(if active {
                        egui::Stroke::new(1.0_f32, p.hairline)
                    } else {
                        egui::Stroke::NONE
                    })
                    .corner_radius(egui::CornerRadius::same(RADIUS_PILL));
                    if ui.add(btn).clicked() && !active {
                        changed = Some(is_right);
                    }
                }
            });
        });
    changed
}

fn segmented_pill_2<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    current: T,
    options: [(T, &str); 2],
) -> Option<T> {
    let mut changed = None;
    egui::Frame::NONE
        .fill(p.surface_card)
        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
        .corner_radius(egui::CornerRadius::same(16))
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (val, label) in options {
                    let active = current == val;
                    let btn = egui::Button::new(
                        egui::RichText::new(label)
                            .size(TEXT_SM)
                            .color(if active { p.ink } else { p.muted }),
                    )
                    .fill(if active {
                        p.surface_input
                    } else {
                        egui::Color32::TRANSPARENT
                    })
                    .stroke(if active {
                        egui::Stroke::new(1.0_f32, p.hairline)
                    } else {
                        egui::Stroke::NONE
                    })
                    .corner_radius(egui::CornerRadius::same(RADIUS_PILL));
                    if ui.add(btn).clicked() && !active {
                        changed = Some(val);
                    }
                }
            });
        });
    changed
}

fn theme_choice_card(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    icon: Icon,
    selected: bool,
    title: &str,
    desc: &str,
    width: f32,
) -> egui::Response {
    let fill = if selected {
        p.primary_tint
    } else {
        p.surface_input
    };
    let stroke = if selected {
        egui::Stroke::new(1.6_f32, p.primary)
    } else {
        egui::Stroke::new(1.0_f32, p.hairline)
    };
    let inner_w = (width - 28.0).max(120.0);
    let frame = egui::Frame::NONE
        .fill(fill)
        .stroke(stroke)
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.set_min_height(78.0);
            ui.vertical(|ui| {
                let (ir, _) =
                    ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                paint_icon(
                    ui.painter(),
                    ir,
                    icon,
                    if selected { p.primary_active } else { p.muted },
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(title)
                        .size(TEXT_BASE)
                        .strong()
                        .color(p.ink),
                );
                ui.add_space(3.0);
                ui.add(
                    egui::Label::new(egui::RichText::new(desc).size(TEXT_XS).color(p.muted)).wrap(),
                );
            });
        });
    ui.interact(
        frame.response.rect,
        ui.id().with(("theme_card", title)),
        egui::Sense::click(),
    )
}

impl PaperApp {
    pub(super) fn modals(&mut self, ctx: &egui::Context, p: ThemePalette, is_zh: bool) {
        if let Some(mut report) = self.import_report.take() {
            let mut close = false;
            let mut restore = None;
            let modal = egui::Modal::new(egui::Id::new("import_report")).show(ctx, |ui| {
                ui.set_width(460.);
                ui.heading(if is_zh {
                    "导入结果"
                } else {
                    "Import results"
                });
                egui::ScrollArea::vertical()
                    .max_height(350.)
                    .show(ui, |ui| {
                        for err in &report.errors {
                            ui.colored_label(p.error, err);
                        }
                        for (id, hash, name) in &report.trash {
                            ui.label(name);
                            if ui
                                .button(if is_zh {
                                    "从回收站恢复原文献及批注"
                                } else {
                                    "Restore paper and annotations from Trash"
                                })
                                .clicked()
                            {
                                restore = Some((*id, hash.clone()));
                            }
                        }
                    });
                close = ui.button(if is_zh { "关闭" } else { "Close" }).clicked();
            });
            if let Some((id, hash)) = restore {
                match self.restore_import_hit(id, &hash, report.collection) {
                    Ok(()) => report.trash.retain(|i| i.0 != id),
                    Err(e) => report.errors.push(e),
                }
            }
            if !close
                && !modal.should_close()
                && (!report.errors.is_empty() || !report.trash.is_empty())
            {
                self.import_report = Some(report);
            }
            return;
        }
        if let Some(plan) = &mut self.dedup_plan {
            let count: usize = plan.groups.iter().map(|g| g.recycle.len()).sum();
            let mut confirm = false;
            let mut cancel = false;
            let modal = egui::Modal::new(egui::Id::new("scope_dedup")).show(ctx, |ui| {
                ui.set_width(480.);
                ui.heading(if is_zh {"文献去重"} else {"Remove duplicates"});
                ui.label(&plan.scope);
                ui.separator();
                ui.label(if is_zh {
                    format!("{} 组重复文献，{} 篇将移入回收站",plan.groups.len(),count)
                } else {format!("{} groups · {} papers to recycle",plan.groups.len(),count)});
                ui.label(if is_zh {"只合并合集归属。笔记、标签、批注和引文留在原记录，可从回收站逐条恢复。"}else{"Only collections merge. Restore individual records with their own notes, tags, annotations and citations from Trash."});
                egui::ScrollArea::vertical().max_height(360.).show(ui,|ui|{
                    for group in &mut plan.groups{
                        ui.separator();ui.strong(&group.reason);
                        for &id in &group.ids{
                            ui.horizontal(|ui|{
                                if ui.radio_value(&mut group.keep,id,if is_zh{"保留"}else{"Keep"}).changed(){group.recycle.remove(&id);}
                                if id!=group.keep {
                                    let mut checked=group.recycle.contains(&id);
                                    if ui.checkbox(&mut checked,if is_zh{"回收"}else{"Recycle"}).changed(){
                                        if checked{group.recycle.insert(id);}else{group.recycle.remove(&id);}
                                    }
                                }
                            });
                            ui.label(&plan.details[&id]);
                        }
                    }
                });
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    cancel = ui.button(if is_zh {"取消"} else {"Cancel"}).clicked();
                    confirm = ui.add_enabled(count>0,egui::Button::new(if is_zh {"确认去重"} else {"Remove duplicates"})).clicked();
                });
            });
            if confirm {
                if let Err(err) = self.confirm_dedup() {
                    self.set_notice(NoticeKind::Error, err);
                }
            } else if cancel || modal.should_close() {
                self.dedup_plan = None;
            }
        }
        if self.show_settings_modal {
            let screen = ctx.screen_rect();
            let mut close_requested = ctx.input(|i| i.key_pressed(egui::Key::Escape));

            // 1. Dimmed full-screen backdrop scrim strictly below the modal card (Middle < Foreground)
            egui::Area::new(egui::Id::new("settings_scrim"))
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

            // 2. Unified borderless rounded two-column modal card
            let modal_w = (screen.width() - 96.0).clamp(740.0, 940.0);
            let modal_h = (screen.height() - 84.0).clamp(500.0, 660.0);
            let rail_w = 216.0;
            let pos_key = egui::Id::new("settings_modal_pos");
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

            egui::Area::new(egui::Id::new("settings_modal_card"))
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

                    // Outer elevation shadow + unified rounded card surfaces
                    let shadow = egui::epaint::Shadow {
                        offset: [0, 12],
                        blur: 32,
                        spread: 2,
                        color: egui::Color32::from_black_alpha(75),
                    };
                    ui.painter().add(shadow.as_shape(card_rect, rounding));
                    ui.painter().rect_filled(card_rect, rounding, p.canvas);

                    // Left rail warm oatmeal background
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

                    // Crisp 1px vertical divider between rail and content
                    ui.painter().vline(
                        card_rect.min.x + rail_w,
                        card_rect.y_range(),
                        egui::Stroke::new(1.0_f32, p.hairline),
                    );

                    // Unified crisp outer border around the entire modal card
                    ui.painter().rect_stroke(
                        card_rect,
                        rounding,
                        egui::Stroke::new(1.0_f32, p.hairline),
                        egui::StrokeKind::Inside,
                    );

                    // LEFT RAIL (strictly top-down vertical layout, clipped to rail bounds)
                    let rail_inner = egui::Rect::from_min_max(
                        egui::pos2(card_rect.min.x + 12.0, card_rect.min.y + 14.0),
                        egui::pos2(card_rect.min.x + rail_w - 12.0, card_rect.max.y - 14.0),
                    );
                    let rail_w_inner = rail_inner.width();
                    let badge_h = 48.0;
                    let rail_nav_rect = egui::Rect::from_min_max(
                        rail_inner.min,
                        egui::pos2(rail_inner.max.x, rail_inner.max.y - badge_h),
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(rail_nav_rect)
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                        |ui| {
                            ui.set_clip_rect(rail_nav_rect);
                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 5.0);

                            // Search input pill
                            egui::Frame::NONE
                                .fill(p.surface_input)
                                .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                                .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                                .inner_margin(egui::Margin::symmetric(9, 6))
                                .show(ui, |ui| {
                                    ui.set_width((rail_w_inner - 18.0).max(120.0));
                                    ui.horizontal(|ui| {
                                        let (sr, _) = ui.allocate_exact_size(
                                            egui::vec2(13.0, 13.0),
                                            egui::Sense::hover(),
                                        );
                                        paint_icon(ui.painter(), sr, Icon::Search, p.muted_soft);
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.settings_search)
                                                .frame(false)
                                                .desired_width((rail_w_inner - 44.0).max(90.0))
                                                .hint_text(if is_zh {
                                                    "搜索设置…"
                                                } else {
                                                    "Search settings"
                                                }),
                                        );
                                    });
                                });

                            ui.add_space(10.0);
                            let query = self.settings_search.trim().to_ascii_lowercase();
                            let matches_q = |zh: &str, en: &str| {
                                query.is_empty()
                                    || zh.to_ascii_lowercase().contains(&query)
                                    || en.to_ascii_lowercase().contains(&query)
                            };

                            egui::ScrollArea::vertical()
                                .id_salt("settings_rail_scroll")
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width(rail_w_inner);
                                    section_header(
                                        ui,
                                        &p,
                                        if is_zh { "偏好设置" } else { "Preferences" },
                                    );
                                    ui.add_space(2.0);
                                    if matches_q(
                                        "常规 外观 主题 语言",
                                        "general appearance theme language",
                                    ) && sidebar_nav_item(
                                        ui,
                                        &p,
                                        Icon::Settings,
                                        self.settings_tab == SettingsTab::General,
                                        if is_zh { "常规与外观" } else { "General" },
                                        None,
                                    )
                                    .clicked()
                                    {
                                        self.settings_tab = SettingsTab::General;
                                    }
                                    if matches_q(
                                        "阅读 快捷键 右键 菜单 翻译 高亮",
                                        "reader shortcuts context menu translate highlight",
                                    ) && sidebar_nav_item(
                                        ui,
                                        &p,
                                        Icon::BookOpen,
                                        self.settings_tab == SettingsTab::Reader,
                                        if is_zh { "阅读与快捷键" } else { "Reader & Keys" },
                                        None,
                                    )
                                    .clicked()
                                    {
                                        self.settings_tab = SettingsTab::Reader;
                                    }
                                    if matches_q(
                                        "账号 登录 注册 云端 共读 身份 昵称 用户名 颜色 讨论组",
                                        "account login register cloud profile identity nickname color discussion",
                                    ) && sidebar_nav_item(
                                        ui,
                                        &p,
                                        Icon::Bookmark,
                                        self.settings_tab == SettingsTab::Profile,
                                        if is_zh { "账号与讨论组身份" } else { "Account & Profile" },
                                        None,
                                    )
                                    .clicked()
                                    {
                                        self.settings_tab = SettingsTab::Profile;
                                    }

                                    ui.add_space(10.0);
                                    section_header(
                                        ui,
                                        &p,
                                        if is_zh {
                                            "工具与集成"
                                        } else {
                                            "Integrations"
                                        },
                                    );
                                    ui.add_space(2.0);
                                    if matches_q(
                                        "word wordcraft 引文 文献 微软",
                                        "word wordcraft citation microsoft",
                                    ) && sidebar_nav_item(
                                        ui,
                                        &p,
                                        Icon::Quote,
                                        self.settings_tab == SettingsTab::WordCraft,
                                        if is_zh { "Word 与引文" } else { "Word & Cite" },
                                        None,
                                    )
                                    .clicked()
                                    {
                                        self.settings_tab = SettingsTab::WordCraft;
                                    }
                                    if matches_q(
                                        "endnote 导入 导出 ris enw xml sources",
                                        "endnote import export ris enw xml",
                                    ) && sidebar_nav_item(
                                        ui,
                                        &p,
                                        Icon::Library,
                                        self.settings_tab == SettingsTab::EndNote,
                                        if is_zh { "EndNote 互通" } else { "EndNote" },
                                        None,
                                    )
                                    .clicked()
                                    {
                                        self.settings_tab = SettingsTab::EndNote;
                                    }
                                    if matches_q(
                                        "ai api 模型 deepseek openai 问答",
                                        "ai api model openai chat",
                                    ) && sidebar_nav_item(
                                        ui,
                                        &p,
                                        Icon::BookOpen,
                                        self.settings_tab == SettingsTab::Ai,
                                        if is_zh { "AI 模型与 API" } else { "AI & API" },
                                        None,
                                    )
                                    .clicked()
                                    {
                                        self.settings_tab = SettingsTab::Ai;
                                    }

                                    ui.add_space(10.0);
                                    section_header(
                                        ui,
                                        &p,
                                        if is_zh { "数据与系统" } else { "System" },
                                    );
                                    ui.add_space(2.0);
                                    if matches_q(
                                        "数据 备份 恢复 目录 版本",
                                        "storage backup restore version",
                                    ) && sidebar_nav_item(
                                        ui,
                                        &p,
                                        Icon::Folder,
                                        self.settings_tab == SettingsTab::Storage,
                                        if is_zh { "本地数据与备份" } else { "Storage" },
                                        None,
                                    )
                                    .clicked()
                                    {
                                        self.settings_tab = SettingsTab::Storage;
                                    }
                                });
                        },
                    );

                    // Bottom profile & cloud account badge (clickable, Antigravity bottom-left style)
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
                        ui.id().with("settings_bottom_account_badge"),
                        egui::Sense::click(),
                    );
                    if badge_resp.hovered() || self.settings_tab == SettingsTab::Profile {
                        ui.painter().rect_filled(
                            badge_click_rect,
                            egui::CornerRadius::same(8),
                            if self.settings_tab == SettingsTab::Profile {
                                p.surface_card
                            } else {
                                p.surface_card.gamma_multiply(0.6)
                            },
                        );
                    }
                    if badge_resp.clicked() {
                        self.settings_tab = SettingsTab::Profile;
                    }
                    self.ensure_avatar_texture(ctx);
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(badge_rect.shrink2(egui::vec2(6.0, 6.0)))
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        |ui| {
                            ui.set_clip_rect(badge_rect);
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let (av, _) = ui.allocate_exact_size(
                                egui::vec2(28.0, 28.0),
                                egui::Sense::hover(),
                            );
                            if let Some(tex) = &self.avatar_texture {
                                ui.painter().image(
                                    tex.id(),
                                    av,
                                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                    egui::Color32::WHITE,
                                );
                            } else {
                                let av_col = parse_hex_color(&self.identity.user_color);
                                ui.painter().circle_filled(av.center(), 14.0, av_col);
                                let initial_src = if !self.cloud_auth_token.is_empty()
                                    && !self.cloud_username.is_empty()
                                {
                                    self.cloud_username.as_str()
                                } else {
                                    self.identity.user_name.as_str()
                                };
                                let initial: String = initial_src
                                    .chars()
                                    .next()
                                    .map(|c| c.to_uppercase().to_string())
                                    .unwrap_or_else(|| "U".to_owned());
                                ui.painter().text(
                                    av.center(),
                                    egui::Align2::CENTER_CENTER,
                                    initial,
                                    egui::FontId::proportional(13.0),
                                    egui::Color32::WHITE,
                                );
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                let top_name = if !self.cloud_auth_token.is_empty() {
                                    self.cloud_username.as_str()
                                } else {
                                    self.identity.user_name.as_str()
                                };
                                ui.label(
                                    egui::RichText::new(top_name)
                                        .strong()
                                        .size(TEXT_SM)
                                        .color(p.ink),
                                );
                                if !self.cloud_auth_token.is_empty() {
                                    ui.label(
                                        egui::RichText::new(if is_zh {
                                            "已登录 · 云端账号"
                                        } else {
                                            "Signed in · Cloud"
                                        })
                                        .size(TEXT_XS)
                                        .color(p.success),
                                    );
                                } else {
                                    ui.label(
                                        egui::RichText::new(if is_zh {
                                            "点击登录云端账号"
                                        } else {
                                            "Sign in to cloud"
                                        })
                                        .size(TEXT_XS)
                                        .color(p.primary),
                                    );
                                }
                            });
                        },
                    );

                    // Top-right minimal close button (×) like Antigravity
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
                            let close_btn = egui::Button::new(
                                egui::RichText::new("×").size(19.0).color(p.muted),
                            )
                            .fill(egui::Color32::TRANSPARENT)
                            .stroke(egui::Stroke::NONE);
                            if ui.add(close_btn).clicked() {
                                close_requested = true;
                            }
                        },
                    );

                    // RIGHT CONTENT AREA (strictly top-down vertical layout, clipped to content bounds)
                    let content_inner = egui::Rect::from_min_max(
                        egui::pos2(card_rect.min.x + rail_w + 34.0, card_rect.min.y + 26.0),
                        egui::pos2(card_rect.max.x - 28.0, card_rect.max.y - 22.0),
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(content_inner)
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                        |ui| {
                            ui.set_clip_rect(content_inner);
                            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                            egui::ScrollArea::vertical()
                                .id_salt("settings_content_scroll")
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let inner_w = (ui.available_width() - 8.0).max(320.0);
                                    ui.set_width(inner_w);
                                    match self.settings_tab {
                                        SettingsTab::General => {
                                            self.settings_general(ui, &p, is_zh, inner_w)
                                        }
                                        SettingsTab::Reader => {
                                            self.settings_reader(ui, &p, is_zh, inner_w)
                                        }
                                        SettingsTab::Profile => {
                                            self.settings_profile(ui, &p, is_zh, inner_w)
                                        }
                                        SettingsTab::Verification => {
                                            self.community_verification_view(ui, &p, is_zh)
                                        }
                                        SettingsTab::WordCraft => {
                                            self.settings_wordcraft(ui, &p, is_zh, inner_w)
                                        }
                                        SettingsTab::EndNote => {
                                            self.settings_endnote(ui, &p, is_zh, inner_w)
                                        }
                                        SettingsTab::Ai => {
                                            self.settings_ai(ui, &p, is_zh, inner_w)
                                        }
                                        SettingsTab::Storage => {
                                            self.settings_storage(ui, &p, is_zh, inner_w)
                                        }
                                    }
                                });
                        },
                    );
                });

            if close_requested {
                self.show_settings_modal = false;
                self.save_prefs();
                if self.save_ai().is_err() {
                    self.save_ai_prefs_only();
                }
                self.identity_draft = None;
            }
        }

        let esc = !crate::win_hooks::is_ime_composing()
            && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if self.show_update_modal {
            if let Some(info) = self.available_update.clone() {
                let screen = ctx.screen_rect();
                let mut close_update = esc && !self.update_downloading;
                if !self.show_settings_modal {
                    egui::Area::new(egui::Id::new("update_scrim"))
                        .order(egui::Order::Middle)
                        .constrain(false)
                        .fixed_pos(screen.min)
                        .show(ctx, |ui| {
                            let resp = ui.allocate_response(screen.size(), egui::Sense::click());
                            ui.painter().rect_filled(
                                screen,
                                egui::CornerRadius::ZERO,
                                egui::Color32::from_black_alpha(105),
                            );
                            if resp.clicked() && !self.update_downloading {
                                close_update = true;
                            }
                        });
                }
                let card_w = (screen.width() - 64.0).clamp(480.0, 580.0);
                let pos_key = egui::Id::new("update_modal_card_pos");
                let default_pos = egui::pos2(
                    screen.center().x - card_w * 0.5,
                    (screen.center().y - 220.0).max(screen.top() + 12.0),
                );
                let clamp_pos = |pos: egui::Pos2| {
                    egui::pos2(
                        pos.x.clamp(screen.left() - card_w + 80.0, screen.right() - 80.0),
                        pos.y.clamp(screen.top(), screen.bottom() - 80.0),
                    )
                };
                let card_pos = clamp_pos(
                    ctx.data(|d| d.get_temp::<egui::Pos2>(pos_key))
                        .unwrap_or(default_pos),
                );
                egui::Area::new(egui::Id::new("update_modal_card"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(card_pos)
                    .show(ctx, |ui| {
                        let scope = ui.scope_builder(
                            egui::UiBuilder::new().sense(egui::Sense::click_and_drag()),
                            |ui| {
                        let shadow = egui::epaint::Shadow {
                            offset: [0, 14],
                            blur: 36,
                            spread: 2,
                            color: egui::Color32::from_black_alpha(78),
                        };
                        let solid_bg = p.opaque().canvas;
                        egui::Frame::NONE
                            .fill(solid_bg)
                            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                            .corner_radius(egui::CornerRadius::same(16))
                            .shadow(shadow)
                            .inner_margin(egui::Margin::same(22))
                            .show(ui, |ui| {
                                ui.set_width(card_w - 44.0);
                                // Argus-inspired editorial release header: icon badge + bold title + version subtitle
                                ui.horizontal(|ui| {
                                    let (ir, _) = ui.allocate_exact_size(egui::vec2(38.0, 38.0), egui::Sense::hover());
                                    ui.painter().rect_filled(ir, egui::CornerRadius::same(10), p.primary_tint);
                                    crate::icons::paint_icon(ui.painter(), ir.shrink(8.0), Icon::BookOpen, p.primary);
                                    ui.add_space(6.0);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.label(
                                            egui::RichText::new(if is_zh {
                                                format!("FolioLab {} 的更新内容", info.tag_name)
                                            } else {
                                                format!("What's New in FolioLab {}", info.tag_name)
                                            })
                                            .size(18.0)
                                            .strong()
                                            .color(p.ink),
                                        );
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "v{} → v{}",
                                                env!("CARGO_PKG_VERSION"),
                                                info.version
                                            ))
                                            .size(TEXT_XS)
                                            .color(p.muted),
                                        );
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Min),
                                        |ui| {
                                            if !self.update_downloading {
                                                let (cr, cresp) = ui.allocate_exact_size(
                                                    egui::vec2(26.0, 26.0),
                                                    egui::Sense::click(),
                                                );
                                                if cresp.hovered() {
                                                    ui.painter().rect_filled(
                                                        cr,
                                                        egui::CornerRadius::same(8),
                                                        p.surface_card,
                                                    );
                                                }
                                                ui.painter().text(
                                                    cr.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    "×",
                                                    egui::FontId::proportional(17.0),
                                                    if cresp.hovered() { p.ink } else { p.muted },
                                                );
                                                if cresp.clicked() {
                                                    close_update = true;
                                                }
                                            }
                                        },
                                    );
                                });
                                ui.add_space(12.0);
                                egui::ScrollArea::vertical()
                                    .id_salt("update_notes_scroll")
                                    .max_height((screen.height() - 260.0).clamp(200.0, 380.0))
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        let body = if info.notes.is_empty() {
                                            if is_zh {
                                                "作者未填写更新说明，可前往 GitHub 发布页查看详情。"
                                            } else {
                                                "No release notes provided."
                                            }
                                        } else {
                                            info.notes.as_str()
                                        };
                                        // Argus-style categorized release notes renderer (colored dot pills + crisp items)
                                        let mut section_color = p.accent_teal;
                                        for raw in body.lines() {
                                            let line = raw.trim();
                                            if line.is_empty() {
                                                ui.add_space(6.0);
                                                continue;
                                            }
                                            if let Some(heading) = line.strip_prefix("### ").or_else(|| line.strip_prefix("## ")) {
                                                let h = heading.trim();
                                                let (fg, bg) = if h.contains("修复") || h.to_lowercase().contains("fix") {
                                                    (p.warning, p.warning_tint)
                                                } else if h.contains("新功能") || h.contains("新增") || h.to_lowercase().contains("feat") {
                                                    (p.success, p.success_tint)
                                                } else if h.contains("提示") || h.contains("破坏") {
                                                    (p.primary, p.primary_tint)
                                                } else {
                                                    (p.accent_teal, p.accent_teal_tint)
                                                };
                                                section_color = fg;
                                                ui.add_space(8.0);
                                                crate::theme::status_pill(ui, &format!("●  {h}"), fg, bg, bg);
                                                ui.add_space(6.0);
                                            } else if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
                                                ui.horizontal_top(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 8.0;
                                                    ui.label(egui::RichText::new("•").strong().color(section_color));
                                                    let clean = item.replace("**", "");
                                                    ui.add(egui::Label::new(egui::RichText::new(clean).size(TEXT_SM).color(p.body)).wrap());
                                                });
                                                ui.add_space(4.0);
                                            } else {
                                                let clean = line.replace("**", "");
                                                ui.add(egui::Label::new(egui::RichText::new(clean).size(TEXT_SM).color(p.body)).wrap());
                                                ui.add_space(4.0);
                                            }
                                        }
                                    });
                                ui.add_space(14.0);
                                if self.update_downloading {
                                    let (done, total) = self.update_dl_progress;
                                    let done_mb = done as f64 / (1024.0 * 1024.0);
                                    let (frac, label) = if let Some(tot) = total.filter(|&t| t > 0)
                                    {
                                        let tot_mb = tot as f64 / (1024.0 * 1024.0);
                                        let pct = (done as f32 / tot as f32).clamp(0.0, 1.0);
                                        (
                                            pct,
                                            if is_zh {
                                                format!(
                                                    "正在下载更新… {done_mb:.1} / {tot_mb:.1} MB ({:.0}%)",
                                                    pct * 100.0
                                                )
                                            } else {
                                                format!(
                                                    "Downloading… {done_mb:.1} / {tot_mb:.1} MB ({:.0}%)",
                                                    pct * 100.0
                                                )
                                            },
                                        )
                                    } else {
                                        (
                                            0.0,
                                            if is_zh {
                                                format!("正在下载更新… {done_mb:.1} MB")
                                            } else {
                                                format!("Downloading… {done_mb:.1} MB")
                                            },
                                        )
                                    };
                                    ui.add(
                                        egui::ProgressBar::new(frac)
                                            .text(label)
                                            .corner_radius(egui::CornerRadius::same(8))
                                            .animate(true),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        egui::RichText::new(if is_zh {
                                            "下载完成后将自动替换程序并重启，请稍候…"
                                        } else {
                                            "FolioLab will automatically apply the update and restart…"
                                        })
                                        .size(TEXT_XS)
                                        .color(p.muted),
                                    );
                                } else {
                                    if let Some(err) = &self.update_dl_error {
                                        ui.label(
                                            egui::RichText::new(err)
                                                .size(TEXT_XS)
                                                .color(p.error),
                                        );
                                        ui.add_space(6.0);
                                    }
                                    if info.asset.is_none(){
                                        ui.colored_label(p.warning, if is_zh {"缺少可信的更新文件或 SHA-256，已停用自动安装。"}else{"No verified update asset or SHA-256 available. Automatic installation disabled."});
                                    }
                                    ui.horizontal(|ui| {
                                        if info.asset.is_some() && primary_button(
                                            ui,
                                            &p,
                                            if is_zh {
                                                "立即更新并重启"
                                            } else {
                                                "Update & Restart"
                                            },
                                        )
                                        .clicked()
                                        {
                                            self.start_in_app_update(&info);
                                        }
                                        if secondary_button(
                                            ui,
                                            &p,
                                            if is_zh { "发布页" } else { "Release Page" },
                                        )
                                        .clicked()
                                        {
                                            let _ = open::that(&info.html_url);
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .small_button(if is_zh {
                                                        "忽略此版本"
                                                    } else {
                                                        "Skip"
                                                    })
                                                    .clicked()
                                                {
                                                    self.dismissed_update_tag =
                                                        info.tag_name.clone();
                                                    self.save_prefs();
                                                    close_update = true;
                                                }
                                            },
                                        );
                                    });
                                }
                            });
                            });
                        if scope.response.dragged() {
                            let next = clamp_pos(card_pos + scope.response.drag_delta());
                            ui.ctx().data_mut(|d| d.insert_temp(pos_key, next));
                            ui.ctx().request_repaint();
                        }
                    });
                if close_update {
                    self.show_update_modal = false;
                }
            } else {
                self.show_update_modal = false;
            }
        }
        if self.restore_confirmation {
            if esc {
                self.restore_confirmation = false;
            }
            crate::theme::modal_window(
                ctx,
                &p,
                egui::RichText::new(tr(self.language, "restore_title")).size(15.0).strong().color(p.ink),
            )
                .show(ctx, |ui| {
                    ui.set_min_width(380.0);
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(10.0);
                    ui.label(tr(self.language, "restore_warning"));
                    ui.label(if is_zh {"如备份含社区数据，恢复也会替换本机社区数据。"}else{"Included community data will replace local community data."});
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary_button(ui, &p, tr(self.language, "choose_backup")).clicked() {
                                self.restore_confirmation = false;
                                if let Err(error) = self.restore_library() {
                                    self.notice = error;
                                }
                            }
                            if secondary_button(ui, &p, tr(self.language, "cancel")).clicked() {
                                self.restore_confirmation = false;
                            }
                        });
                    });
                });
        }
        if self.show_batch_enrich_modal {
            if esc {
                self.show_batch_enrich_modal = false;
            } else {
                let mut open = true;
                let mut start_now = false;
                let mut cancel = false;
                crate::theme::modal_window(
                    ctx,
                    &p,
                    if is_zh {
                        "批量联网补全信息"
                    } else {
                        "Batch Online Metadata Enrichment"
                    },
                )
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_min_width(380.0);
                    ui.label(
                        egui::RichText::new(if is_zh {
                            "选择要联网补全标题、作者、期刊、DOI 与摘要的文献范围："
                        } else {
                            "Choose which papers to enrich from online scholarly sources:"
                        })
                        .size(TEXT_SM)
                        .color(p.muted),
                    );
                    ui.add_space(8.0);
                    let all_active = matches!(self.batch_enrich_scope, BatchEnrichScope::All);
                    if ui
                        .radio(
                            all_active,
                            if is_zh {
                                format!("全部文献（共 {} 篇）", self.counts.all)
                            } else {
                                format!("All papers ({})", self.counts.all)
                            },
                        )
                        .clicked()
                    {
                        self.batch_enrich_scope = BatchEnrichScope::All;
                    }
                    let sel_count = self.selected_ids.len();
                    let sel_active = matches!(self.batch_enrich_scope, BatchEnrichScope::Selected);
                    ui.add_enabled_ui(sel_count > 0, |ui| {
                        if ui
                            .radio(
                                sel_active,
                                if is_zh {
                                    format!("当前已勾选文献（{sel_count} 篇）")
                                } else {
                                    format!("Selected papers ({sel_count})")
                                },
                            )
                            .clicked()
                        {
                            self.batch_enrich_scope = BatchEnrichScope::Selected;
                        }
                    });
                    if !self.collections.is_empty() {
                        let col_active =
                            matches!(self.batch_enrich_scope, BatchEnrichScope::Collection(_));
                        let current_cid = match self.batch_enrich_scope {
                            BatchEnrichScope::Collection(cid) => cid,
                            _ => self
                                .selected_collection
                                .unwrap_or(self.collections[0].id),
                        };
                        ui.horizontal(|ui| {
                            if ui
                                .radio(
                                    col_active,
                                    if is_zh { "指定合集：" } else { "Collection:" },
                                )
                                .clicked()
                            {
                                self.batch_enrich_scope =
                                    BatchEnrichScope::Collection(current_cid);
                            }
                            let selected_label = self.collection_full_path(current_cid);
                            egui::ComboBox::from_id_salt("batch_enrich_col_picker")
                                .selected_text(selected_label)
                                .width(200.0)
                                .show_ui(ui, |ui| {
                                    let cols = self.collections.clone();
                                    for col in cols {
                                        let label = self.collection_full_path(col.id);
                                        if ui
                                            .selectable_label(
                                                self.batch_enrich_scope
                                                    == BatchEnrichScope::Collection(col.id),
                                                label,
                                            )
                                            .clicked()
                                        {
                                            self.batch_enrich_scope =
                                                BatchEnrichScope::Collection(col.id);
                                        }
                                    }
                                });
                        });
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let cb = clean_checkbox(ui, &p, self.batch_enrich_skip_complete, false);
                        let lbl = ui.add(
                            egui::Label::new(
                                egui::RichText::new(if is_zh {
                                    "跳过已有 DOI、作者、摘要且标题正常的文献"
                                } else {
                                    "Skip papers that already have DOI, authors, abstract & clean title"
                                })
                                .size(TEXT_SM)
                                .color(p.body),
                            )
                            .sense(egui::Sense::click()),
                        );
                        if cb.clicked() || lbl.clicked() {
                            self.batch_enrich_skip_complete = !self.batch_enrich_skip_complete;
                        }
                    });
                    ui.add_space(6.0);
                    let target_count = self
                        .papers_for_batch_enrich(&self.batch_enrich_scope)
                        .len();
                    ui.label(
                        egui::RichText::new(if is_zh {
                            format!("预计处理 {target_count} 篇文献，补全进度将在底部状态栏实时显示。")
                        } else {
                            format!("Will process {target_count} papers; progress is shown in the bottom status bar.")
                        })
                        .size(TEXT_XS)
                        .color(p.muted),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if primary_button_state(
                            ui,
                            &p,
                            if is_zh { "开始补全" } else { "Start" },
                            target_count > 0 && self.batch_enrich.is_none(),
                            Some(if is_zh {
                                "当前范围内没有可处理的文献"
                            } else {
                                "No papers to enrich"
                            }),
                            None,
                        )
                        .clicked()
                        {
                            start_now = true;
                        }
                        if secondary_button(ui, &p, tr(self.language, "cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
                if start_now {
                    let scope = self.batch_enrich_scope.clone();
                    self.show_batch_enrich_modal = false;
                    self.start_batch_online_enrich(scope);
                } else if cancel || !open {
                    self.show_batch_enrich_modal = false;
                }
            }
        }
        if let Some(paper_id) = self.ai.summary_viewer_paper_id {
            if esc {
                self.ai.summary_viewer_paper_id = None;
                self.ai.summary_viewer_edit_mode = false;
            } else {
                let is_pending = self
                    .ai
                    .pending_summary
                    .as_ref()
                    .is_some_and(|item| item.paper_id == paper_id);
                let paper_title = self
                    .papers
                    .iter()
                    .find(|item| item.id == paper_id)
                    .or_else(|| self.selected.as_ref().filter(|item| item.id == paper_id))
                    .map(|item| item.title.clone())
                    .unwrap_or_else(|| format!("Paper #{paper_id}"));
                let md_path = self.summary_path(paper_id);
                let can_undo_md = self.ai.last_summary_undo.is_some();
                let mut open = true;
                let mut summary_link = None;
                let mut do_append = false;
                let mut do_confirm = false;
                let mut do_discard = false;
                let mut do_save_edit = false;
                let mut do_delete = false;
                let mut do_undo = false;
                let mut do_open_external = false;
                let mut do_import = false;
                let mut do_ai_generate = false;
                let target_paper = self
                    .papers
                    .iter()
                    .find(|item| item.id == paper_id)
                    .or_else(|| self.selected.as_ref().filter(|item| item.id == paper_id))
                    .cloned();
                crate::theme::modal_window(
                    ctx,
                    &p,
                    if is_zh {
                        if is_pending {
                            "AI Markdown 总结预览（待确认）"
                        } else {
                            "AI Markdown 总结文档"
                        }
                    } else if is_pending {
                        "AI Markdown Summary (Pending)"
                    } else {
                        "AI Markdown Summary"
                    },
                )
                .resizable(true)
                .default_width(720.0)
                .default_height(560.0)
                .min_width(540.0)
                .min_height(420.0)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_width(ui.available_width());
                    egui::Frame::NONE
                        .fill(p.surface_card)
                        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                        .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                        .inner_margin(egui::Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_max_width((ui.available_width() - 92.0).max(180.0));
                                    ui.label(
                                        egui::RichText::new(if is_zh {
                                            "AI 文献总结"
                                        } else {
                                            "AI PAPER SUMMARY"
                                        })
                                        .size(TEXT_XS)
                                        .strong()
                                        .color(p.primary),
                                    );
                                    ui.add_space(2.0);
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&paper_title)
                                                .size(14.5)
                                                .strong()
                                                .color(p.ink),
                                        )
                                        .wrap(),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if is_pending {
                                            crate::theme::status_pill(
                                                ui,
                                                if is_zh { "待确认" } else { "Draft" },
                                                p.warning,
                                                p.warning_tint,
                                                p.warning,
                                            );
                                        } else {
                                            crate::theme::status_pill(
                                                ui,
                                                if is_zh { "已保存" } else { "Saved" },
                                                p.success,
                                                p.success_tint,
                                                p.success,
                                            );
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(10.0);
                    egui::Frame::NONE
                        .fill(p.surface_input)
                        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                        .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                        .inner_margin(egui::Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            egui::ScrollArea::vertical()
                                .id_salt(("summary_viewer_scroll", paper_id))
                                .max_height(310.0)
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    if self.ai.summary_viewer_edit_mode && !is_pending {
                                        if ui
                                            .add(
                                                egui::TextEdit::multiline(
                                                    &mut self.ai.summary_viewer_draft,
                                                )
                                                .frame(false)
                                                .desired_width(ui.available_width())
                                                .desired_rows(18),
                                            )
                                            .changed()
                                        {
                                            // Editing prose can leave every page label at the
                                            // same byte offset. A valid label alone is not proof.
                                            self.ai.summary_viewer_trace = None;
                                        }
                                    } else {
                                        crate::theme::render_markdown_notes(
                                            ui,
                                            &p,
                                            &self.ai.summary_viewer_draft,
                                        );
                                        if let Some(trace) =
                                            self.ai.summary_viewer_trace.as_ref().filter(|t| {
                                                t.validate(&self.ai.summary_viewer_draft)
                                            })
                                        {
                                            summary_link = crate::evidence::ui::notes(
                                                ui,
                                                &p,
                                                is_zh,
                                                std::slice::from_ref(trace),
                                            );
                                        }
                                    }
                                });
                        });
                    ui.add_space(10.0);
                    if is_pending {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                            if primary_button(
                                ui,
                                &p,
                                if is_zh {
                                    "确认保存为 MD"
                                } else {
                                    "Confirm & Save MD"
                                },
                            )
                            .clicked()
                            {
                                do_confirm = true;
                            }
                            if secondary_button(
                                ui,
                                &p,
                                if is_zh {
                                    "插入笔记"
                                } else {
                                    "Insert into notes"
                                },
                            )
                            .clicked()
                            {
                                do_append = true;
                            }
                            if secondary_button(ui, &p, if is_zh { "撤销放弃" } else { "Discard" })
                                .clicked()
                            {
                                do_discard = true;
                            }
                        });
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                            if primary_button(
                                ui,
                                &p,
                                if is_zh { "导入" } else { "Import" },
                            )
                            .on_hover_text(if is_zh {
                                "从本地导入 Markdown (.md) 文件并替换当前总结"
                            } else {
                                "Import a local Markdown (.md) file to replace this summary"
                            })
                            .clicked()
                            {
                                do_import = true;
                            }
                            if secondary_button(
                                ui,
                                &p,
                                if self.ai.summary_viewer_edit_mode {
                                    if is_zh { "预览排版" } else { "Preview" }
                                } else if is_zh {
                                    "编辑源码"
                                } else {
                                    "Edit Markdown"
                                },
                            )
                            .clicked()
                            {
                                self.ai.summary_viewer_edit_mode =
                                    !self.ai.summary_viewer_edit_mode;
                            }
                            if self.ai.summary_viewer_edit_mode
                                && secondary_button(
                                    ui,
                                    &p,
                                    if is_zh { "保存修改" } else { "Save" },
                                )
                                .clicked()
                            {
                                do_save_edit = true;
                            }
                            if self.ai.job.is_none() && target_paper.is_some() {
                                if secondary_button(
                                    ui,
                                    &p,
                                    if is_zh {
                                        "AI 生成总结"
                                    } else {
                                        "AI Summarize"
                                    },
                                )
                                .on_hover_text(if is_zh {
                                    "长论文会自动分段读取并筛选原文，最终只生成一份总结"
                                } else {
                                    "Long papers are read in parts for source selection; only one summary is produced"
                                })
                                .clicked()
                                {
                                    do_ai_generate = true;
                                }
                            }
                            if md_path.exists() {
                                if secondary_button(
                                    ui,
                                    &p,
                                    if is_zh { "外部打开 .md" } else { "Open .md" },
                                )
                                .clicked()
                                {
                                    do_open_external = true;
                                }
                            }
                            if can_undo_md {
                                if secondary_button(
                                    ui,
                                    &p,
                                    if is_zh { "撤销上次改动" } else { "Undo" },
                                )
                                .clicked()
                                {
                                    do_undo = true;
                                }
                            }
                        });
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if danger_button(
                                    ui,
                                    &p,
                                    if is_zh { "删除总结" } else { "Delete" },
                                )
                                .clicked()
                                {
                                    do_delete = true;
                                }
                            });
                        });
                    }
                });
                if do_import {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title(if is_zh {
                            "导入本地 Markdown"
                        } else {
                            "Import local Markdown"
                        })
                        .add_filter("Markdown", &["md", "markdown"])
                        .pick_file()
                    {
                        if let Err(err) = self.import_summary_markdown_file(paper_id, &path) {
                            self.set_notice(NoticeKind::Error, err);
                        }
                    }
                }
                if do_open_external {
                    if let Err(err) = open::that(&md_path) {
                        self.set_notice(NoticeKind::Error, format!("打开 .md 文件失败：{err}"));
                    }
                }
                if do_ai_generate {
                    if let Some(paper) = target_paper {
                        self.ai.summary_viewer_paper_id = None;
                        self.ai.summary_viewer_edit_mode = false;
                        self.summarize(paper);
                    }
                }
                if let Some(link) = summary_link {
                    self.ai.summary_viewer_paper_id = None;
                    self.follow_source_detached(&format!("paper:{paper_id}"), link);
                }
                if do_append {
                    match self.append_pending_summary() {
                        Ok(()) => self.ai.summary_viewer_paper_id = None,
                        Err(err) => self.set_notice(NoticeKind::Error, err),
                    }
                } else if do_confirm {
                    if let Err(err) = self.confirm_pending_summary() {
                        self.set_notice(NoticeKind::Error, err);
                    }
                } else if do_discard {
                    self.discard_pending_summary();
                    self.ai.summary_viewer_paper_id = None;
                } else if do_save_edit {
                    let text = self.ai.summary_viewer_draft.clone();
                    match self.save_paper_summary(paper_id, &text) {
                        Ok(_) => {
                            self.ai.summary_viewer_edit_mode = false;
                            self.set_notice(
                                NoticeKind::Success,
                                if is_zh {
                                    "已保存 Markdown 总结修改。"
                                } else {
                                    "Saved Markdown summary."
                                },
                            );
                        }
                        Err(err) => self.set_notice(NoticeKind::Error, err),
                    }
                } else if do_delete {
                    if let Err(err) = self.delete_paper_summary(paper_id) {
                        self.set_notice(NoticeKind::Error, err);
                    }
                } else if do_undo {
                    if let Err(err) = self.undo_last_summary() {
                        self.set_notice(NoticeKind::Error, err);
                    }
                } else if !open {
                    self.ai.summary_viewer_paper_id = None;
                    self.ai.summary_viewer_edit_mode = false;
                }
            }
        }
        if let Some(request) = self.pending_delete.take() {
            if esc || !self.show_trash || self.lan.active.is_some() {
                return;
            }
            let mut confirm = false;
            let mut cancel = false;
            crate::theme::modal_window(
                ctx,
                &p,
                egui::RichText::new(tr(self.language, "delete_title"))
                    .size(15.0)
                    .strong()
                    .color(p.ink),
            )
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(10.0);
                ui.label(tr(self.language, "delete_warning"))
                    .on_hover_text(&request.summary);
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        confirm = danger_button(ui, &p, tr(self.language, "delete_done")).clicked();
                        cancel = secondary_button(ui, &p, tr(self.language, "cancel")).clicked();
                    });
                });
            });
            if confirm {
                if let Err(error) = self.delete_forever(request) {
                    self.set_notice(NoticeKind::Error, error);
                }
            } else if !cancel {
                self.pending_delete = Some(request);
            }
        }
    }

    pub(super) fn settings_general(
        &mut self,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        is_zh: bool,
        w: f32,
    ) {
        ui.label(
            egui::RichText::new(if is_zh { "常规与外观" } else { "General" })
                .size(TEXT_LG)
                .strong()
                .color(p.ink),
        );
        ui.label(
            egui::RichText::new(if is_zh {
                "配置界面主题、显示语言与桌面工作台偏好。"
            } else {
                "Configure visual theme, interface language, and workspace defaults."
            })
            .size(TEXT_SM)
            .color(p.muted),
        );
        ui.add_space(16.0);
        ui.label(
            egui::RichText::new(if is_zh { "界面主题" } else { "Appearance" })
                .size(TEXT_BASE)
                .strong()
                .color(p.ink),
        );
        ui.add_space(6.0);
        let card_w = ((w - 12.0) * 0.5).max(160.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if theme_choice_card(
                ui,
                p,
                Icon::Sun,
                !self.dark_mode,
                if is_zh { "暖纸浅色" } else { "Warm Paper Light" },
                if is_zh {
                    "暖象牙纸底配燕麦侧栏，长时间读论文更护眼。"
                } else {
                    "Warm ivory canvas designed for comfortable long reading."
                },
                card_w,
            )
            .clicked()
            {
                self.dark_mode = false;
                self.save_prefs();
            }
            if theme_choice_card(
                ui,
                p,
                Icon::Moon,
                self.dark_mode,
                if is_zh { "暖炭深色" } else { "Warm Charcoal Dark" },
                if is_zh {
                    "低眩光暖炭深色面板，适合夜间科研与写作。"
                } else {
                    "Low-glare warm dark surfaces for night work."
                },
                card_w,
            )
            .clicked()
            {
                self.dark_mode = true;
                self.save_prefs();
            }
        });
        ui.add_space(12.0);
        setting_card(
            ui,
            p,
            w,
            if is_zh { "主题颜色" } else { "Theme Color" },
            if is_zh {
                "选择按钮、选中态与焦点边框的主题强调色"
            } else {
                "Choose the theme color for buttons, selections, and focus rings"
            },
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for preset in AccentPreset::ALL {
                        let active = self.accent_preset == preset;
                        let swatch = preset.swatch(self.dark_mode);
                        let label = preset.label(is_zh);
                        let galley = ui.painter().layout_no_wrap(
                            label.to_owned(),
                            egui::FontId::proportional(TEXT_SM),
                            if active { p.ink } else { p.muted },
                        );
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(galley.size().x + 28.0, 26.0),
                            egui::Sense::click(),
                        );
                        if ui.is_rect_visible(rect) {
                            let bg = if active {
                                p.primary_tint
                            } else if resp.hovered() {
                                p.surface_card
                            } else {
                                p.surface_input
                            };
                            let stroke = if active {
                                egui::Stroke::new(1.2_f32, p.primary)
                            } else {
                                egui::Stroke::new(1.0_f32, p.hairline)
                            };
                            ui.painter().rect(
                                rect,
                                egui::CornerRadius::same(RADIUS_PILL),
                                bg,
                                stroke,
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().circle_filled(
                                egui::pos2(rect.left() + 12.0, rect.center().y),
                                4.5,
                                swatch,
                            );
                            ui.painter().text(
                                egui::pos2(rect.left() + 21.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                label,
                                egui::FontId::proportional(TEXT_SM),
                                if active { p.ink } else { p.body },
                            );
                        }
                        if resp.clicked() && !active {
                            self.accent_preset = preset;
                            self.save_prefs();
                        }
                    }
                });
            },
        );
        ui.add_space(12.0);
        // Interface Font card (System + 6 free open-source Chinese fonts + local custom font)
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(w - 32.0);
                ui.vertical(|ui| {
                    crate::theme::row_centered(ui, 26.0, |ui| {
                        ui.label(
                            egui::RichText::new(if is_zh { "界面字体与字号" } else { "Font & Size" })
                                .size(TEXT_BASE)
                                .strong()
                                .color(p.ink),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if compact_button(
                                ui,
                                p,
                                if is_zh { "选择本地字体…" } else { "Browse .ttf/.otf…" },
                            )
                            .clicked()
                            {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("Font", &["ttf", "otf", "ttc"])
                                    .pick_file()
                                {
                                    if crate::fonts::validate_font_file(&path) {
                                        self.custom_font_path = path.to_string_lossy().into_owned();
                                        self.ui_font_preset = crate::fonts::UiFontPreset::Custom;
                                        self.font_needs_reload = true;
                                        self.save_prefs();
                                        self.set_notice(
                                            NoticeKind::Success,
                                            if is_zh {
                                                "已切换为本地自定义字体"
                                            } else {
                                                "Applied custom local font"
                                            },
                                        );
                                    } else {
                                        self.set_notice(
                                            NoticeKind::Error,
                                            if is_zh {
                                                "所选字体文件无效或已损坏，未更改当前字体"
                                            } else {
                                                "Selected font file is invalid or corrupted; keeping current font"
                                            },
                                        );
                                    }
                                }
                            }
                            if self.ui_font_preset != crate::fonts::UiFontPreset::System
                                && compact_button(
                                    ui,
                                    p,
                                    if is_zh { "恢复系统默认" } else { "Reset to System" },
                                )
                                .clicked()
                            {
                                self.custom_font_path.clear();
                                self.ui_font_preset = crate::fonts::UiFontPreset::System;
                                self.font_needs_reload = true;
                                self.save_prefs();
                                self.set_notice(
                                    NoticeKind::Success,
                                    if is_zh {
                                        "已恢复为系统默认字体"
                                    } else {
                                        "Restored system default font"
                                    },
                                );
                            }
                        });
                    });
                    ui.add_space(6.0);
                    let font_display = if self.ui_font_preset == crate::fonts::UiFontPreset::Custom
                        && !self.custom_font_path.trim().is_empty()
                    {
                        std::path::Path::new(&self.custom_font_path)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&self.custom_font_path)
                            .to_owned()
                    } else if is_zh {
                        "系统默认（微软雅黑）".to_owned()
                    } else {
                        "System Default".to_owned()
                    };
                    crate::theme::row_centered(ui, 24.0, |ui| {
                        ui.label(
                            egui::RichText::new(if is_zh { "当前字体" } else { "Current Font" })
                                .size(TEXT_SM)
                                .color(p.body),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(font_display)
                                    .size(TEXT_SM)
                                    .color(p.muted),
                            );
                        });
                    });
                    ui.add_space(6.0);
                    // Global font / UI scale selector
                    crate::theme::row_centered(ui, 26.0, |ui| {
                        ui.label(
                            egui::RichText::new(if is_zh { "字号大小" } else { "Font Size" })
                                .size(TEXT_SM)
                                .color(p.body),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            for (scale, lbl) in [
                                (1.20_f32, if is_zh { "大 120%" } else { "120%" }),
                                (1.10_f32, if is_zh { "偏大 110%" } else { "110%" }),
                                (1.00_f32, if is_zh { "标准 100%" } else { "100%" }),
                                (0.90_f32, if is_zh { "小 90%" } else { "90%" }),
                            ] {
                                let selected = (self.ui_font_scale - scale).abs() < 0.02;
                                if ui.selectable_label(selected, lbl).clicked() {
                                    self.ui_font_scale = scale;
                                    self.save_prefs();
                                }
                            }
                        });
                    });
                });
            });

        ui.add_space(16.0);
        ui.label(
            egui::RichText::new(if is_zh { "语言与地区" } else { "Language" })
                .size(TEXT_BASE)
                .strong()
                .color(p.ink),
        );
        ui.add_space(6.0);
        setting_card(
            ui,
            p,
            w,
            if is_zh { "界面语言" } else { "Display Language" },
            if is_zh {
                "切换简体中文或英文界面显示"
            } else {
                "Switch between Simplified Chinese and English UI"
            },
            |ui| {
                if let Some(is_en) = segmented_pill(
                    ui,
                    p,
                    "简体中文",
                    "English",
                    self.language == Language::English,
                ) {
                    self.language = if is_en {
                        Language::English
                    } else {
                        Language::Chinese
                    };
                    self.save_prefs();
                }
            },
        );

        ui.add_space(16.0);
        ui.label(
            egui::RichText::new(if is_zh {
                "系统托盘与开机自启动"
            } else {
                "System Tray & Startup"
            })
            .size(TEXT_BASE)
            .strong()
            .color(p.ink),
        );
        ui.add_space(6.0);
        setting_card(
            ui,
            p,
            w,
            if is_zh {
                "关闭窗口时最小化到托盘"
            } else {
                "Minimize to System Tray on Close"
            },
            if is_zh {
                "开启后点击关闭按钮将隐藏到任务栏托盘，右键托盘图标可完全退出"
            } else {
                "Hide to system tray when closing the main window; right-click tray icon to quit"
            },
            |ui| {
                if crate::theme::toggle_switch(ui, p, &mut self.minimize_to_tray).changed() {
                    crate::win_hooks::sync_tray_icon(self.minimize_to_tray);
                    self.save_prefs();
                }
            },
        );
        ui.add_space(8.0);
        setting_card(
            ui,
            p,
            w,
            if is_zh {
                "开机自动启动"
            } else {
                "Launch at Startup"
            },
            if is_zh {
                "登录 Windows 时自动在后台启动 FolioLab"
            } else {
                "Automatically launch FolioLab when signing in to Windows"
            },
            |ui| {
                let prev = self.auto_start;
                if crate::theme::toggle_switch(ui, p, &mut self.auto_start).changed() {
                    match crate::win_hooks::set_auto_start_enabled(self.auto_start) {
                        Ok(()) => {
                            self.set_notice(
                                NoticeKind::Success,
                                if self.auto_start {
                                    "已开启开机自启动。"
                                } else {
                                    "已关闭开机自启动。"
                                },
                            );
                        }
                        Err(err) => {
                            self.auto_start = prev;
                            self.set_notice(NoticeKind::Error, err);
                        }
                    }
                }
            },
        );

        ui.add_space(16.0);
        ui.label(
            egui::RichText::new(if is_zh {
                "壁纸与动态背景引擎"
            } else {
                "Wallpaper & Ambient Engine"
            })
            .size(TEXT_BASE)
            .strong()
            .color(p.ink),
        );
        ui.add_space(6.0);
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::symmetric(16, 13))
            .show(ui, |ui| {
                ui.set_width((w - 32.0).max(200.0));
                ui.label(
                    egui::RichText::new(if is_zh {
                        "背景模式（原生 GPU 粒子/极光动态背景或导入本地壁纸图片）"
                    } else {
                        "Background mode (native GPU aurora/starfield or custom local wallpaper)"
                    })
                    .size(TEXT_SM)
                    .color(p.muted),
                );
                ui.add_space(8.0);
                let mut changed = false;
                ui.horizontal_wrapped(|ui| {
                    for (mode, label) in [
                        (crate::wallpaper::WallpaperMode::None, if is_zh { "纯净无动态" } else { "Off" }),
                        (crate::wallpaper::WallpaperMode::Aurora, if is_zh { "极光粒子" } else { "Aurora" }),
                        (crate::wallpaper::WallpaperMode::Starfield, if is_zh { "静谧星尘" } else { "Starfield" }),
                        (crate::wallpaper::WallpaperMode::CustomImage, if is_zh { "本地壁纸" } else { "Custom Image" }),
                    ] {
                        if ui.selectable_value(&mut self.wallpaper.mode, mode, label).changed() {
                            changed = true;
                        }
                    }
                });
                if self.wallpaper.mode == crate::wallpaper::WallpaperMode::CustomImage {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if secondary_button(
                            ui,
                            p,
                            if is_zh { "选择本地壁纸…" } else { "Choose image…" },
                        )
                        .clicked()
                            && self.wallpaper_pick_rx.is_none()
                        {
                            let title = if is_zh {
                                "选择背景壁纸图片"
                            } else {
                                "Choose Wallpaper Image"
                            };
                            let (tx, rx) = std::sync::mpsc::channel();
                            self.wallpaper_pick_rx = Some(rx);
                            std::thread::spawn(move || {
                                let picked = rfd::FileDialog::new()
                                    .set_title(title)
                                    .add_filter("Image", &["png", "jpg", "jpeg", "webp"])
                                    .pick_file();
                                let _ = tx.send(picked);
                            });
                        }
                        if !self.wallpaper.image_path.is_empty()
                            && ui.small_button(if is_zh { "清除" } else { "Clear" }).clicked()
                        {
                            self.wallpaper.clear_image();
                            changed = true;
                        }
                    });
                    if !self.wallpaper.image_path.is_empty() {
                        ui.add_space(4.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&self.wallpaper.image_path)
                                    .size(TEXT_XS)
                                    .color(p.muted_soft),
                            )
                            .truncate(),
                        );
                    }
                    if let Some(err) = self.wallpaper.error_text() {
                        ui.colored_label(p.error, err);
                    }
                }
                if self.wallpaper.mode != crate::wallpaper::WallpaperMode::None {
                    ui.add_space(10.0);
                    crate::theme::row_centered(ui, 26.0, |ui| {
                        ui.label(
                            egui::RichText::new(if is_zh {
                                "生效区域与独立透明度"
                            } else {
                                "Regions & Independent Transparency"
                            })
                            .size(TEXT_SM)
                            .strong()
                            .color(p.ink),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if compact_button(ui, p, if is_zh { "恢复默认 (50%)" } else { "Reset 50%" })
                                .clicked()
                            {
                                self.wallpaper.opacity_top = 0.50;
                                self.wallpaper.opacity_left = 0.50;
                                self.wallpaper.opacity_center = 0.50;
                                self.wallpaper.opacity_right = 0.50;
                                changed = true;
                            }
                            if compact_button(ui, p, if is_zh { "全部开启" } else { "Enable All" })
                                .clicked()
                            {
                                self.wallpaper.apply_top = true;
                                self.wallpaper.apply_left = true;
                                self.wallpaper.apply_center = true;
                                self.wallpaper.apply_right = true;
                                changed = true;
                            }
                        });
                    });
                    ui.add_space(6.0);

                    let regions = [
                        (
                            crate::wallpaper::WallpaperRegion::Top,
                            if is_zh { "顶部" } else { "Top" },
                        ),
                        (
                            crate::wallpaper::WallpaperRegion::Left,
                            if is_zh { "左侧" } else { "Left" },
                        ),
                        (
                            crate::wallpaper::WallpaperRegion::Right,
                            if is_zh { "右侧" } else { "Right" },
                        ),
                        (
                            crate::wallpaper::WallpaperRegion::Center,
                            if is_zh { "中间" } else { "Center" },
                        ),
                    ];
                    for (region, label) in regions {
                        let mut enabled = match region {
                            crate::wallpaper::WallpaperRegion::Top => self.wallpaper.apply_top,
                            crate::wallpaper::WallpaperRegion::Left => self.wallpaper.apply_left,
                            crate::wallpaper::WallpaperRegion::Center => {
                                self.wallpaper.apply_center
                            }
                            crate::wallpaper::WallpaperRegion::Right => self.wallpaper.apply_right,
                        };
                        crate::theme::row_centered(ui, 28.0, |ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            ui.allocate_ui_with_layout(
                                egui::vec2(44.0, 22.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(label)
                                            .size(TEXT_SM)
                                            .color(p.body),
                                    );
                                },
                            );
                            if crate::theme::toggle_switch(ui, p, &mut enabled).changed() {
                                match region {
                                    crate::wallpaper::WallpaperRegion::Top => {
                                        self.wallpaper.apply_top = enabled;
                                    }
                                    crate::wallpaper::WallpaperRegion::Left => {
                                        self.wallpaper.apply_left = enabled;
                                    }
                                    crate::wallpaper::WallpaperRegion::Center => {
                                        self.wallpaper.apply_center = enabled;
                                    }
                                    crate::wallpaper::WallpaperRegion::Right => {
                                        self.wallpaper.apply_right = enabled;
                                    }
                                }
                                changed = true;
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if enabled {
                                        let mut tr_pct = self.wallpaper.transparency_for(region);
                                        ui.spacing_mut().slider_width = 180.0;
                                        if ui
                                            .add(egui::Slider::new(&mut tr_pct, 0..=100).suffix("%"))
                                            .on_hover_text(if is_zh {
                                                "0% 完全显示壁纸，100% 完全隐藏"
                                            } else {
                                                "0% fully visible, 100% hidden"
                                            })
                                            .changed()
                                        {
                                            self.wallpaper.set_transparency_for(region, tr_pct);
                                            changed = true;
                                        }
                                    } else {
                                        ui.label(
                                            egui::RichText::new(if is_zh { "已关闭" } else { "Off" })
                                                .size(TEXT_XS)
                                                .color(p.muted_soft),
                                        );
                                    }
                                },
                            );
                        });
                        ui.add_space(2.0);
                    }
                }
                if changed {
                    self.save_prefs();
                }
            });
    }

    fn settings_reader(&mut self, ui: &mut egui::Ui, p: &ThemePalette, is_zh: bool, w: f32) {
        ui.label(
            egui::RichText::new(if is_zh {
                "阅读与快捷键"
            } else {
                "Reader & Shortcuts"
            })
            .size(TEXT_LG)
            .strong()
            .color(p.ink),
        );
        ui.label(
            egui::RichText::new(if is_zh {
                "自定义 PDF 阅读器的工具快捷键，以及划词右键菜单 / 悬浮菜单中显示的功能项。"
            } else {
                "Customize PDF reader keyboard shortcuts and right-click selection menu items."
            })
            .size(TEXT_SM)
            .color(p.muted),
        );
        ui.add_space(14.0);

        let mut changed = false;
        setting_card(
            ui,
            p,
            w,
            if is_zh {
                "恢复上次阅读工作区"
            } else {
                "Restore reading workspace"
            },
            if is_zh {
                "启动时恢复标签、阅读位置和缩放。只打开本机已有的 PDF。"
            } else {
                "Restore tabs, position and zoom using local PDFs only."
            },
            |ui| {
                changed |= ui
                    .checkbox(
                        &mut self.reader_prefs.restore_workspace,
                        if is_zh {
                            "自动恢复"
                        } else {
                            "Restore on start"
                        },
                    )
                    .changed();
            },
        );
        ui.add_space(8.);
        // Card 0: Translation engine & split-screen bilingual layout
        setting_card(
            ui,
            p,
            w,
            if is_zh {
                "默认翻译引擎"
            } else {
                "Default Translation Engine"
            },
            if is_zh {
                "划词翻译与全文翻译默认调用 Google 翻译或已配置的 AI 模型"
            } else {
                "Choose Google Translate or your configured AI model for translations"
            },
            |ui| {
                if let Some(use_ai) = segmented_pill(
                    ui,
                    p,
                    if is_zh { "Google 翻译" } else { "Google" },
                    if is_zh { "AI 模型" } else { "AI Model" },
                    self.reader_prefs.translate_engine == crate::reader::TranslateEngine::Ai,
                ) {
                    self.reader_prefs.translate_engine = if use_ai {
                        crate::reader::TranslateEngine::Ai
                    } else {
                        crate::reader::TranslateEngine::Google
                    };
                    changed = true;
                }
            },
        );
        ui.add_space(8.0);
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::symmetric(16, 13))
            .show(ui, |ui| {
                ui.set_width((w - 32.0).max(200.0));
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width((w - 270.0).max(140.0));
                        ui.label(
                            egui::RichText::new(if is_zh {
                                "全文翻译双语对照布局"
                            } else {
                                "Full-Document Bilingual Layout"
                            })
                            .size(TEXT_BASE)
                            .strong()
                            .color(p.ink),
                        );
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(if is_zh {
                                    "设置全文翻译时原文与译文的排列方式：左右分屏或上下分屏"
                                } else {
                                    "Choose side-by-side or top-bottom layout for full-page translation"
                                })
                                .size(TEXT_XS)
                                .color(p.muted),
                            )
                            .wrap(),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let cur_split = match self.reader_prefs.translate_split {
                            crate::reader::TranslateSplitLayout::TopBottom => {
                                crate::reader::TranslateSplitLayout::TopBottom
                            }
                            _ => crate::reader::TranslateSplitLayout::SideBySide,
                        };
                        if let Some(next) = segmented_pill_2(
                            ui,
                            p,
                            cur_split,
                            [
                                (
                                    crate::reader::TranslateSplitLayout::SideBySide,
                                    if is_zh { "左右分屏" } else { "Left / Right" },
                                ),
                                (
                                    crate::reader::TranslateSplitLayout::TopBottom,
                                    if is_zh { "上下分屏" } else { "Top / Bottom" },
                                ),
                            ],
                        ) {
                            self.reader_prefs.translate_split = next;
                            changed = true;
                        }
                    });
                });
            });
        ui.add_space(10.0);

        // Card 1: Right-click & floating selection menu items
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width((w - 32.0).max(200.0));
                ui.label(
                    egui::RichText::new(if is_zh {
                        "划词右键 / 悬浮菜单项（可勾选增减）"
                    } else {
                        "Selection & Context Menu Items"
                    })
                    .size(TEXT_BASE)
                    .strong()
                    .color(p.ink),
                );
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(if is_zh {
                        "在 PDF 浏览模式下划词选中文本后，右键或通过悬浮栏快捷触发已勾选的功能。"
                    } else {
                        "Toggle which actions appear in the PDF selection bar and right-click menu."
                    })
                    .size(TEXT_XS)
                    .color(p.muted),
                );
                ui.add_space(8.0);
                let rp = &mut self.reader_prefs;
                let mut toggle_cell = |ui: &mut egui::Ui, label: &str, val: &mut bool| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if crate::theme::toggle_switch(ui, p, val).changed() {
                            changed = true;
                        }
                        ui.label(egui::RichText::new(label).size(TEXT_SM).color(p.body));
                    });
                };
                egui::Grid::new("reader_menu_toggles")
                    .num_columns(2)
                    .spacing([28.0, 8.0])
                    .show(ui, |ui| {
                        toggle_cell(ui, if is_zh { "复制选中文本" } else { "Copy" }, &mut rp.menu_copy);
                        toggle_cell(
                            ui,
                            if is_zh {
                                "翻译（按上方默认引擎）"
                            } else {
                                "Translate (default engine)"
                            },
                            &mut rp.menu_translate,
                        );
                        ui.end_row();

                        toggle_cell(ui, if is_zh { "引用到 AI" } else { "Quote to AI" }, &mut rp.menu_ask_ai);
                        toggle_cell(ui, if is_zh { "AI 解释" } else { "AI Explain" }, &mut rp.menu_explain);
                        ui.end_row();

                        toggle_cell(ui, if is_zh { "高亮" } else { "Highlight" }, &mut rp.menu_highlight);
                        toggle_cell(ui, if is_zh { "下划线" } else { "Underline" }, &mut rp.menu_underline);
                        ui.end_row();

                        toggle_cell(ui, if is_zh { "删除线" } else { "Strikeout" }, &mut rp.menu_strikeout);
                        toggle_cell(ui, if is_zh { "便利贴批注" } else { "Sticky Note" }, &mut rp.menu_note);
                        ui.end_row();
                    });
            });

        ui.add_space(10.0);

        // Card 2: Customizable shortcuts
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width((w - 32.0).max(200.0));
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(if is_zh {
                            "快捷键配置"
                        } else {
                            "Keyboard Shortcuts"
                        })
                        .size(TEXT_BASE)
                        .strong()
                        .color(p.ink),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if secondary_button(
                            ui,
                            p,
                            if is_zh { "恢复默认" } else { "Reset defaults" },
                        )
                        .clicked()
                        {
                            self.reader_prefs = crate::reader::ReaderPrefs::default();
                            changed = true;
                        }
                    });
                });
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(if is_zh {
                        "支持单键（如 H、T、Q、1）或组合键（如 Ctrl+C、Alt+T）。留空则禁用该快捷键。"
                    } else {
                        "Supports single keys (H, T, Q, 1) or combos (Ctrl+C, Alt+T). Leave empty to disable."
                    })
                    .size(TEXT_XS)
                    .color(p.muted),
                );
                ui.add_space(8.0);
                let rp = &mut self.reader_prefs;
                let mut row = |ui: &mut egui::Ui, label: &str, val: &mut String| {
                    ui.label(egui::RichText::new(label).size(TEXT_SM).color(p.body));
                    if ui
                        .add_sized(
                            [104.0, 26.0],
                            egui::TextEdit::singleline(val)
                                .vertical_align(egui::Align::Center)
                                .hint_text("如 Ctrl+T / H"),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                };
                ui.label(egui::RichText::new(if is_zh {
                    "Ctrl+F 查找全文，Ctrl+B 添加书签。若与自定义快捷键冲突，优先使用自定义设置。"
                } else {
                    "Ctrl+F finds text and Ctrl+B bookmarks the page. Custom assignments take precedence."
                }).size(12.).color(p.muted));
                ui.add_space(6.);
                egui::Grid::new("reader_shortcuts_grid")
                    .num_columns(4)
                    .min_col_width(82.0)
                    .spacing([18.0, 8.0])
                    .show(ui, |ui| {
                        row(ui, if is_zh { "浏览（划词）" } else { "Browse" }, &mut rp.key_pan);
                        row(ui, if is_zh { "高亮" } else { "Highlight" }, &mut rp.key_highlight);
                        ui.end_row();

                        row(ui, if is_zh { "下划线" } else { "Underline" }, &mut rp.key_underline);
                        row(ui, if is_zh { "删除线" } else { "Strikeout" }, &mut rp.key_strikeout);
                        ui.end_row();

                        row(ui, if is_zh { "框选" } else { "Area" }, &mut rp.key_area);
                        row(ui, if is_zh { "便利贴" } else { "Note" }, &mut rp.key_note);
                        ui.end_row();

                        row(ui, if is_zh { "复制选中" } else { "Copy" }, &mut rp.key_copy);
                        row(ui, if is_zh { "翻译选中" } else { "Translate" }, &mut rp.key_translate);
                        ui.end_row();

                        row(ui, if is_zh { "引用到 AI" } else { "Quote to AI" }, &mut rp.key_ask_ai);
                        row(ui, if is_zh { "AI 解释" } else { "Explain" }, &mut rp.key_explain);
                        ui.end_row();

                        row(ui, if is_zh { "撤销批注" } else { "Undo" }, &mut rp.key_undo);
                        row(ui, if is_zh { "反撤销批注" } else { "Redo" }, &mut rp.key_redo);
                        ui.end_row();
                    });
                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new(if is_zh {
                        "全局与公开文库快捷键"
                    } else {
                        "Global & Community Shortcuts"
                    })
                    .size(TEXT_SM)
                    .strong()
                    .color(p.ink),
                );
                ui.add_space(6.0);
                egui::Grid::new("community_shortcuts_grid")
                    .num_columns(4)
                    .min_col_width(82.0)
                    .spacing([18.0, 8.0])
                    .show(ui, |ui| {
                        row(
                            ui,
                            if is_zh { "打开/收起留言" } else { "Toggle Comments" },
                            &mut rp.key_toggle_comments,
                        );
                        row(
                            ui,
                            if is_zh { "切换公开/本地文库" } else { "Switch Library" },
                            &mut rp.key_toggle_community,
                        );
                        ui.end_row();

                        row(
                            ui,
                            if is_zh { "快速写博客" } else { "Quick Blog" },
                            &mut rp.key_quick_blog,
                        );
                        row(
                            ui,
                            if is_zh { "快速搜索" } else { "Quick Search" },
                            &mut rp.key_quick_search,
                        );
                        ui.end_row();
                    });
            });

        if changed {
            self.save_prefs();
        }
    }

    fn settings_profile(&mut self, ui: &mut egui::Ui, p: &ThemePalette, is_zh: bool, w: f32) {
        ui.label(
            egui::RichText::new(if is_zh {
                "账号与讨论组身份"
            } else {
                "Account & Discussion Profile"
            })
            .size(TEXT_LG)
            .strong()
            .color(p.ink),
        );
        ui.label(
            egui::RichText::new(if is_zh {
                "管理云端登录账号（换电脑自动恢复讨论组）以及默认显示用户名与批注颜色。"
            } else {
                "Manage your cloud login account and default display name."
            })
            .size(TEXT_SM)
            .color(p.muted),
        );
        ui.add_space(14.0);

        // Card 1: Cloud Account (账号用户名 / 登录 / 注册 / 同步)
        if !self.cloud_auth_draft.initialized {
            self.cloud_auth_draft.server_addr = if self.cloud_server_addr.trim().is_empty() {
                "47.100.225.6:19876".to_owned()
            } else {
                self.cloud_server_addr.clone()
            };
            self.cloud_auth_draft.editing_server_addr = false;
            self.cloud_auth_draft.show_server_addr = false;
            self.cloud_auth_draft.username = self.cloud_username.clone();
            self.cloud_auth_draft.display_name = self.identity.user_name.clone();
            self.cloud_auth_draft.initialized = true;
        }
        if self.cloud_auth_draft.server_addr.trim().is_empty() && !self.cloud_auth_draft.editing_server_addr {
            self.cloud_auth_draft.server_addr = "47.100.225.6:19876".to_owned();
        }
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width((w - 32.0).max(200.0));
                section_header(
                    ui,
                    p,
                    if is_zh {
                        "云端账号（账号用户名）"
                    } else {
                        "Cloud account"
                    },
                );
                ui.add_space(8.0);
                let logged_in = !self.cloud_auth_token.is_empty();
                if logged_in {
                    let cloud_count = self
                        .groups
                        .iter()
                        .filter(|g| g.host_addr.contains("/g/"))
                        .count();
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("账号用户名：{}", self.cloud_username))
                                .strong()
                                .size(TEXT_BASE)
                                .color(p.ink),
                        );
                        ui.colored_label(p.success, "已登录");
                    });
                    ui.label(
                        egui::RichText::new(format!(
                            "已同步云端讨论组：{cloud_count} 个"
                        ))
                        .size(TEXT_SM)
                        .color(p.muted),
                    );
                    ui.add_space(4.0);
                    ui.weak("换电脑或重装软件后，使用同一账号用户名登录即可自动恢复所有云端讨论组与批注。");
                    if let Some(res) = &self.lan.auth_feedback {
                        ui.add_space(6.0);
                        match res {
                            Ok(ok) => ui.colored_label(p.success, ok),
                            Err(err) => ui.colored_label(p.error, err),
                        };
                    }
                    ui.add_space(10.0);
                    let syncing = self.lan.jobs.contains_key("auth_sync");
                    ui.horizontal(|ui| {
                        if primary_button_state(
                            ui,
                            p,
                            if syncing {
                                "正在同步…"
                            } else {
                                "同步云端讨论组"
                            },
                            !syncing,
                            None,
                            None,
                        )
                        .clicked()
                        {
                            self.sync_cloud_account_groups(false);
                        }
                        if secondary_button(ui, p, "退出登录").clicked() {
                            self.cloud_logout();
                            self.cloud_auth_draft.password.clear();
                            self.cloud_auth_draft.confirm_password.clear();
                        }
                        if danger_button(ui, p, "注销账号").clicked() {
                            self.confirm_delete_account = !self.confirm_delete_account;
                            self.delete_account_password.clear();
                        }
                    });
                    if self.confirm_delete_account {
                        ui.add_space(10.0);
                        egui::Frame::NONE
                            .fill(p.error_tint)
                            .stroke(egui::Stroke::new(1.0_f32, p.error))
                            .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                            .inner_margin(egui::Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        egui::RichText::new(
                                            "注销账号将永久删除云端账号、高校认证、公开文库及博客数据，且不可恢复。",
                                        )
                                        .size(TEXT_SM)
                                        .color(p.error),
                                    );
                                    ui.add_space(6.0);
                                    crate::theme::row_centered(ui, 28.0, |ui| {
                                        crate::theme::field_label(ui, p, "登录密码", true);
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut self.delete_account_password,
                                            )
                                            .password(true)
                                            .char_limit(128)
                                            .desired_width(200.0),
                                        );
                                        let deleting = self.lan.jobs.contains_key("auth_delete");
                                        if danger_button(
                                            ui,
                                            p,
                                            if deleting {
                                                "注销中…"
                                            } else {
                                                "确认永久注销"
                                            },
                                        )
                                        .clicked()
                                            && !deleting
                                        {
                                            let pw = self.delete_account_password.clone();
                                            if let Err(err) = self.cloud_delete_account(&pw) {
                                                self.lan.auth_feedback = Some(Err(err));
                                            }
                                        }
                                        if secondary_button(ui, p, "取消").clicked() {
                                            self.confirm_delete_account = false;
                                            self.delete_account_password.clear();
                                        }
                                    });
                                });
                            });
                    }
                } else {
                    ui.horizontal(|ui| {
                        if ui
                            .radio(!self.cloud_auth_draft.mode_register, "登录已有账号")
                            .clicked()
                        {
                            self.cloud_auth_draft.mode_register = false;
                            self.lan.auth_feedback = None;
                        }
                        if ui
                            .radio(self.cloud_auth_draft.mode_register, "注册新账号")
                            .clicked()
                        {
                            self.cloud_auth_draft.mode_register = true;
                            self.lan.auth_feedback = None;
                        }
                    });
                    ui.add_space(8.0);
                    let mode_reg = self.cloud_auth_draft.mode_register;
                    if !self.cloud_auth_draft.editing_server_addr {
                        crate::theme::row_centered(ui, 26.0, |ui| {
                            let is_default = self.cloud_auth_draft.server_addr.trim()
                                == "47.100.225.6:19876"
                                || self.cloud_auth_draft.server_addr.trim().is_empty();
                            ui.label(
                                egui::RichText::new(if is_default {
                                    "服务器：官方默认服务器（已隐藏）"
                                } else {
                                    "服务器：自定义服务器（已配置）"
                                })
                                .size(TEXT_SM)
                                .color(p.muted),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if compact_button(ui, p, "使用其他服务器").clicked() {
                                    if self.cloud_auth_draft.server_addr.trim() == "47.100.225.6:19876" {
                                        self.cloud_auth_draft.server_addr.clear();
                                    }
                                    self.cloud_auth_draft.editing_server_addr = true;
                                    self.cloud_auth_draft.show_server_addr = true;
                                }
                            });
                        });
                    } else {
                        crate::theme::row_centered(ui, 26.0, |ui| {
                            crate::theme::field_label(ui, p, "自定义服务器地址（IP:端口）", true);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if compact_button(ui, p, "收起").clicked() {
                                    if self.cloud_auth_draft.server_addr.trim().is_empty() {
                                        self.cloud_auth_draft.server_addr =
                                            "47.100.225.6:19876".to_owned();
                                    }
                                    self.cloud_auth_draft.editing_server_addr = false;
                                }
                                if compact_button(ui, p, "恢复默认").clicked() {
                                    self.cloud_auth_draft.server_addr =
                                        "47.100.225.6:19876".to_owned();
                                    self.cloud_auth_draft.editing_server_addr = false;
                                    self.cloud_auth_draft.show_server_addr = false;
                                }
                            });
                        });
                        ui.add(
                            egui::TextEdit::singleline(&mut self.cloud_auth_draft.server_addr)
                                .desired_width(f32::INFINITY),
                        );
                    }
                    ui.add_space(6.0);
                    crate::theme::field_label(
                        ui,
                        p,
                        "账号用户名（用于登录，3–32 位字母、数字或中文，不能含空格）",
                        true,
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.cloud_auth_draft.username)
                            .char_limit(32)
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(6.0);
                    crate::theme::field_label(ui, p, "密码（至少 6 位）", true);
                    let pw_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.cloud_auth_draft.password)
                            .password(true)
                            .char_limit(128)
                            .desired_width(f32::INFINITY),
                    );
                    let mut enter_submit = !mode_reg
                        && pw_resp.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if mode_reg {
                        ui.add_space(6.0);
                        crate::theme::field_label(ui, p, "确认密码", true);
                        let cpw_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.cloud_auth_draft.confirm_password)
                                .password(true)
                                .char_limit(128)
                                .desired_width(f32::INFINITY),
                        );
                        if cpw_resp.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            enter_submit = true;
                        }
                    }
                    if let Some(res) = &self.lan.auth_feedback {
                        ui.add_space(6.0);
                        match res {
                            Ok(ok) => ui.colored_label(p.success, ok),
                            Err(err) => ui.colored_label(p.error, err),
                        };
                    }
                    ui.add_space(6.0);
                    ui.weak(if mode_reg {
                        "注册后会自动绑定本机已创建的云端讨论组；账号用户名仅用于登录，讨论组里显示的用户名可在各讨论组内分别设置。"
                    } else {
                        "登录后将自动恢复你在该服务器上创建和加入过的所有云端讨论组。"
                    });
                    ui.add_space(10.0);
                    let busy = self.lan.jobs.contains_key("auth");
                    let effective_addr = if self.cloud_auth_draft.editing_server_addr {
                        self.cloud_auth_draft.server_addr.trim().to_owned()
                    } else if self.cloud_auth_draft.server_addr.trim().is_empty() {
                        "47.100.225.6:19876".to_owned()
                    } else {
                        self.cloud_auth_draft.server_addr.trim().to_owned()
                    };
                    let can_submit = !busy
                        && !effective_addr.is_empty()
                        && !self.cloud_auth_draft.username.trim().is_empty()
                        && !self.cloud_auth_draft.password.is_empty()
                        && (!mode_reg || !self.cloud_auth_draft.confirm_password.is_empty());
                    let btn_text = if busy {
                        if mode_reg { "正在注册…" } else { "正在登录…" }
                    } else if mode_reg {
                        "注册并登录"
                    } else {
                        "登录并同步讨论组"
                    };
                    if primary_button_state(ui, p, btn_text, can_submit, None, None).clicked()
                        || (enter_submit && can_submit)
                    {
                        let addr = effective_addr;
                        let uname = self.cloud_auth_draft.username.clone();
                        let pw = self.cloud_auth_draft.password.clone();
                        let cpw = self.cloud_auth_draft.confirm_password.clone();
                        let dname = self.identity.user_name.clone();
                        let res = if mode_reg {
                            self.cloud_register(&addr, &uname, &pw, &cpw, &dname)
                        } else {
                            self.cloud_login(&addr, &uname, &pw)
                        };
                        if let Err(err) = res {
                            self.lan.auth_feedback = Some(Err(err));
                        }
                    }
                }
            });

        ui.add_space(12.0);
        // Card 2: Default Discussion Display Name & Color (讨论组默认用户名)
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width((w - 32.0).max(200.0));
                self.identity_settings(ui, p, is_zh);
            });
    }

    fn settings_wordcraft(&mut self, ui: &mut egui::Ui, p: &ThemePalette, is_zh: bool, w: f32) {
        ui.label(
            egui::RichText::new(if is_zh {
                "Word 与 WordCraft 引文"
            } else {
                "Word & WordCraft Citations"
            })
            .size(TEXT_LG)
            .strong()
            .color(p.ink),
        );
        ui.label(
            egui::RichText::new(if is_zh {
                "支持直接向正在打开的 Microsoft Word 光标处插入引用，或与本地 WordCraft 联动。"
            } else {
                "Insert live citations into Microsoft Word or local WordCraft documents."
            })
            .size(TEXT_SM)
            .color(p.muted),
        );
        ui.add_space(16.0);

        setting_card(
            ui,
            p,
            w,
            if is_zh {
                "默认插引软件"
            } else {
                "Default Writing App"
            },
            if is_zh {
                "选择点击“插入引用”时默认对接 Microsoft Word 实时光标还是 WordCraft"
            } else {
                "Choose whether citations default to Microsoft Word or WordCraft"
            },
            |ui| {
                if let Some(is_wc) = segmented_pill(
                    ui,
                    p,
                    "Microsoft Word",
                    "WordCraft",
                    self.target_engine == TargetEngine::WordCraft,
                ) {
                    self.target_engine = if is_wc {
                        TargetEngine::WordCraft
                    } else {
                        TargetEngine::MsWord
                    };
                    self.save_prefs();
                }
            },
        );
        ui.add_space(8.0);
        setting_card(
            ui,
            p,
            w,
            if is_zh { "默认引文格式" } else { "Default Style" },
            if is_zh {
                "用于 Microsoft Word 与 WordCraft 的默认参考文献排版标准"
            } else {
                "Default bibliography style for Word and WordCraft"
            },
            |ui| {
                let prev = self.citation_style;
                egui::ComboBox::from_id_salt("settings_style_cb")
                    .selected_text(self.citation_style.display_label())
                    .show_ui(ui, |ui| {
                        for style in CitationStyle::ALL {
                            ui.selectable_value(
                                &mut self.citation_style,
                                style,
                                style.display_label(),
                            );
                        }
                    });
                if self.citation_style != prev {
                    self.save_prefs();
                }
            },
        );
        ui.add_space(8.0);
        setting_card(
            ui,
            p,
            w,
            if is_zh {
                "正文引用样式"
            } else {
                "In-text Citation Style"
            },
            if is_zh {
                "控制插入 Word / WordCraft 正文时是否默认使用上标格式"
            } else {
                "Use superscript or normal text for inserted citation numbers"
            },
            |ui| {
                if let Some(sup) = segmented_pill(
                    ui,
                    p,
                    if is_zh { "非上标 [1]" } else { "Normal" },
                    if is_zh { "上标 ^[1]" } else { "Superscript" },
                    self.citation_superscript,
                ) {
                    self.citation_superscript = sup;
                    self.save_prefs();
                }
            },
        );
        ui.add_space(8.0);
        setting_card(
            ui,
            p,
            w,
            if is_zh {
                "自动维护文末参考文献表"
            } else {
                "Auto Bibliography"
            },
            if is_zh {
                "插入正文引用时自动去重编号，并在文末同步更新参考文献列表"
            } else {
                "Automatically update and deduplicate the end-of-document reference list"
            },
            |ui| {
                if crate::theme::toggle_switch(ui, p, &mut self.wordcraft_include_bib).changed() {
                    self.save_prefs();
                }
            },
        );
        ui.add_space(10.0);
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width((w - 32.0).max(200.0));
                ui.label(
                    egui::RichText::new(if is_zh {
                        "WordCraft 安装目录（可选）"
                    } else {
                        "WordCraft folder (optional)"
                    })
                    .strong()
                    .size(TEXT_BASE)
                    .color(p.ink),
                );
                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.wordcraft_dir)
                        .desired_width((w - 40.0).max(200.0)),
                );
                ui.add_space(6.0);
                let ok = wordcraft_cli_path(&self.wordcraft_dir).exists();
                ui.label(
                    egui::RichText::new(if ok {
                        if is_zh {
                            "已检测到 wordcraft-cli.exe；使用 Microsoft Word 时无需配置此项。"
                        } else {
                            "wordcraft-cli.exe detected. Not needed when using Microsoft Word."
                        }
                    } else if is_zh {
                        "未找到 wordcraft-cli.exe（如果只用 Microsoft Word，可忽略此提示）。"
                    } else {
                        "wordcraft-cli.exe not found (safe to ignore if using Microsoft Word)."
                    })
                    .size(TEXT_XS)
                    .color(if ok { p.success } else { p.muted }),
                );
            });
    }

    fn settings_endnote(&mut self, ui: &mut egui::Ui, p: &ThemePalette, is_zh: bool, w: f32) {
        ui.label(
            egui::RichText::new(if is_zh { "EndNote 互通" } else { "EndNote Interop" })
                .size(TEXT_LG)
                .strong()
                .color(p.ink),
        );
        ui.label(
            egui::RichText::new(if is_zh {
                "从 EndNote / RIS 一次性迁移文献库，或导出为 EndNote 与 Word 原生格式。"
            } else {
                "Import from EndNote/RIS libraries or export to EndNote & Word Sources.xml."
            })
            .size(TEXT_SM)
            .color(p.muted),
        );
        ui.add_space(16.0);
        let export_targets = {
            let sel = self.papers_for_action();
            if sel.is_empty() {
                self.papers.clone()
            } else {
                sel
            }
        };
        setting_card(
            ui,
            p,
            w,
            if is_zh {
                "导入 EndNote / RIS 文献"
            } else {
                "Import EndNote / RIS"
            },
            if is_zh {
                "支持 .enw、.ris 和 EndNote XML (.xml) 批量导入本地库"
            } else {
                "Import .enw, .ris, or EndNote XML (.xml) files"
            },
            |ui| {
                if primary_button(ui, p, if is_zh { "选择文件导入" } else { "Import" }).clicked()
                {
                    self.import_endnote_or_ris_dialog();
                }
            },
        );
        ui.add_space(8.0);
        setting_card(
            ui,
            p,
            w,
            if is_zh {
                "导出 EndNote Tagged (.enw)"
            } else {
                "Export EndNote Tagged (.enw)"
            },
            &if is_zh {
                format!("导出 {} 篇文献供 EndNote 直接双击导入", export_targets.len())
            } else {
                format!("Export {} paper(s) as .enw", export_targets.len())
            },
            |ui| {
                if secondary_button(ui, p, if is_zh { "导出 .enw" } else { "Export .enw" })
                    .clicked()
                {
                    self.export_endnote_enw(&export_targets);
                }
            },
        );
        ui.add_space(8.0);
        setting_card(
            ui,
            p,
            w,
            if is_zh {
                "导出 EndNote XML (.xml)"
            } else {
                "Export EndNote XML (.xml)"
            },
            if is_zh {
                "包含完整作者、摘要与关键词的 EndNote 原生 XML 格式"
            } else {
                "Full metadata EndNote XML library export"
            },
            |ui| {
                if secondary_button(ui, p, if is_zh { "导出 XML" } else { "Export XML" })
                    .clicked()
                {
                    self.export_endnote_xml(&export_targets);
                }
            },
        );
        ui.add_space(8.0);
        setting_card(
            ui,
            p,
            w,
            if is_zh {
                "导出 Word / WordCraft 原生 Sources.xml"
            } else {
                "Export Word Sources.xml"
            },
            if is_zh {
                "可在 Microsoft Word「引用 -> 管理源」或 WordCraft 中直接导入"
            } else {
                "Native OOXML bibliography sources file for Word & WordCraft"
            },
            |ui| {
                if secondary_button(
                    ui,
                    p,
                    if is_zh {
                        "导出 Sources.xml"
                    } else {
                        "Export Sources.xml"
                    },
                )
                .clicked()
                {
                    self.export_word_sources_xml(&export_targets);
                }
            },
        );
    }

    fn settings_ai(&mut self, ui: &mut egui::Ui, p: &ThemePalette, is_zh: bool, w: f32) {
        ui.label(
            egui::RichText::new(if is_zh {
                "AI 模型与 API"
            } else {
                "AI Model & API"
            })
            .size(TEXT_LG)
            .strong()
            .color(p.ink),
        );
        ui.label(
            egui::RichText::new(if is_zh {
                "接入任意兼容 OpenAI 格式的 API（如 DeepSeek、OpenAI、通义千问、硅基流动、中转站等），用于论文问答、速读与一键整理。"
            } else {
                "Connect any OpenAI-compatible API for paper Q&A, summaries, and organization."
            })
            .size(TEXT_SM)
            .color(p.muted),
        );
        ui.add_space(16.0);
        egui::Frame::NONE
            .fill(p.surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width((w - 32.0).max(200.0));
                self.ai_settings(ui, p, is_zh);
            });
    }

    fn settings_storage(&mut self, ui: &mut egui::Ui, p: &ThemePalette, is_zh: bool, w: f32) {
        ui.label(
            egui::RichText::new(if is_zh {
                "本地数据与备份"
            } else {
                "Local Storage & Backup"
            })
            .size(TEXT_LG)
            .strong()
            .color(p.ink),
        );
        ui.label(
            egui::RichText::new(if is_zh {
                "所有文献元数据与 PDF 附件均优先存储在你的本地电脑上。"
            } else {
                "All library metadata and PDF files are stored locally on your machine."
            })
            .size(TEXT_SM)
            .color(p.muted),
        );
        ui.add_space(16.0);
        setting_card(
            ui,
            p,
            w,
            if is_zh { "本地数据库目录" } else { "Data Directory" },
            &self.data_dir.display().to_string(),
            |ui| {
                if secondary_button(ui, p, if is_zh { "打开目录" } else { "Open" }).clicked() {
                    if let Err(err) = open::that(&self.data_dir) {
                        self.set_notice(NoticeKind::Error, format!("无法打开目录：{err}"));
                    }
                }
            },
        );
        ui.add_space(8.0);
        ui.checkbox(
            &mut self.backup_community,
            if is_zh {
                "备份时包含社区数据库、媒体和 PDF（含私人内容）"
            } else {
                "Include community database, media and PDFs (private data)"
            },
        );
        setting_card(
            ui,
            p,
            w,
            if is_zh { "备份与恢复文库" } else { "Backup & Restore" },
            if is_zh {
                "本地文库、托管群组、PDF 和独立总结。恢复会替换备份包含的数据。"
            } else {
                "Library, hosted groups, PDFs and summaries. Restore replaces included data."
            },
            |ui| {
                if secondary_button(ui, p, tr(self.language, "restore")).clicked() {
                    self.restore_confirmation = true;
                }
                if secondary_button(ui, p, tr(self.language, "backup")).clicked() {
                    if let Err(error) = self.backup_library() {
                        self.set_notice(NoticeKind::Error, error);
                    }
                }
            },
        );
        ui.add_space(12.0);
        setting_card(
            ui,
            p,
            w,
            if is_zh { "软件版本与更新" } else { "Version & Updates" },
            &if let Some(info) = &self.available_update {
                if is_zh {
                    format!(
                        "FolioLab v{}  ·  发现新版本 {}",
                        env!("CARGO_PKG_VERSION"),
                        info.tag_name
                    )
                } else {
                    format!(
                        "FolioLab v{}  ·  New release {}",
                        env!("CARGO_PKG_VERSION"),
                        info.tag_name
                    )
                }
            } else {
                format!("FolioLab v{}", env!("CARGO_PKG_VERSION"))
            },
            |ui| {
                if self.available_update.is_some()
                    && primary_button(ui, p, if is_zh { "查看更新" } else { "View update" })
                        .clicked()
                {
                    self.show_update_modal = true;
                }
                if secondary_button_state(
                    ui,
                    p,
                    if self.update_checking {
                        if is_zh { "检查中…" } else { "Checking…" }
                    } else if is_zh {
                        "检查更新"
                    } else {
                        "Check updates"
                    },
                    !self.update_checking,
                    None,
                )
                .clicked()
                {
                    self.check_for_updates(true);
                }
            },
        );
    }

    fn identity_settings(&mut self, ui: &mut egui::Ui, p: &ThemePalette, zh: bool) {
        self.ensure_avatar_texture(ui.ctx());
        section_header(
            ui,
            p,
            if zh {
                "账号头像与默认讨论组用户名"
            } else {
                "Avatar & default discussion nickname"
            },
        );
        ui.add_space(8.0);
        // Avatar picker row (shared across account & all groups)
        let mut pick_avatar = false;
        let mut reset_avatar = false;
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 44.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let (av, _) = ui.allocate_exact_size(egui::vec2(42.0, 42.0), egui::Sense::hover());
                if let Some(tex) = &self.avatar_texture {
                    ui.painter().image(
                        tex.id(),
                        av,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                } else {
                    let av_col = parse_hex_color(&self.identity.user_color);
                    ui.painter().circle_filled(av.center(), 21.0, av_col);
                    let initial: String = self
                        .identity
                        .user_name
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_else(|| "U".to_owned());
                    ui.painter().text(
                        av.center(),
                        egui::Align2::CENTER_CENTER,
                        initial,
                        egui::FontId::proportional(17.0),
                        egui::Color32::WHITE,
                    );
                }
                ui.add_space(6.0);
                if secondary_button(ui, p, if zh { "更换头像…" } else { "Change avatar…" }).clicked()
                {
                    pick_avatar = true;
                }
                if self.avatar_texture.is_some()
                    && secondary_button(ui, p, if zh { "恢复默认" } else { "Reset" }).clicked()
                {
                    reset_avatar = true;
                }
                ui.weak(if zh {
                    "所有讨论组共用此头像"
                } else {
                    "Shared across all discussions"
                });
            },
        );
        if pick_avatar {
            self.pick_and_save_avatar(ui.ctx());
        }
        if reset_avatar {
            self.clear_avatar();
        }
        ui.add_space(10.0);

        let draft = self
            .identity_draft
            .get_or_insert_with(|| self.identity.clone());
        let mut apply = false;
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 30.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                crate::theme::field_label(
                    ui,
                    p,
                    if zh { "讨论组用户名" } else { "Discussion name" },
                    true,
                );
                ui.add(
                    egui::TextEdit::singleline(&mut draft.user_name)
                        .char_limit(40)
                        .desired_width(180.),
                );
                ui.label(if zh { "颜色" } else { "Color" });
                let mut color = parse_hex_color(&draft.user_color);
                if ui.color_edit_button_srgba(&mut color).changed() {
                    draft.user_color =
                        format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b());
                }
                apply = secondary_button_state(
                    ui,
                    p,
                    if zh { "保存" } else { "Apply" },
                    !draft.user_name.trim().is_empty()
                        && (self.identity.user_name != draft.user_name
                            || self.identity.user_color != draft.user_color),
                    None,
                )
                .clicked();
            },
        );
        if apply {
            let edited = draft.clone();
            match self.apply_identity(&edited.user_name, &edited.user_color) {
                Ok(()) => {
                    self.identity_draft = None;
                    self.set_notice(NoticeKind::Success, "默认讨论组用户名已保存。");
                }
                Err(e) => self.set_notice(NoticeKind::Error, e),
            }
        }
    }
}
