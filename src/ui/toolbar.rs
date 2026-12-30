use super::*;

impl PaperApp {
    pub(super) fn toolbar(&mut self, ctx: &egui::Context, p: ThemePalette, is_zh: bool) {
        // Top unified frameless titlebar + Antigravity-style icon toolbar (strict 28px alignment)
        let top_wp = self
            .wallpaper
            .is_active_on(crate::wallpaper::WallpaperRegion::Top);
        egui::TopBottomPanel::top("toolbar")
            .exact_height(42.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(if top_wp { p.canvas } else { p.sidebar })
                    .inner_margin(egui::Margin::symmetric(12, 7)),
            )
            .show(ctx, |ui| {
                // Register background drag/double-click BEFORE child buttons so buttons always receive clicks!
                let bar_rect = ui.max_rect().expand2(egui::vec2(12.0, 7.0));
                let p = if top_wp {
                    self.wallpaper.paint_on_region(
                        ctx,
                        ui.painter(),
                        bar_rect,
                        crate::wallpaper::WallpaperRegion::Top,
                        &p,
                        self.dark_mode,
                    );
                    crate::theme::apply_wallpaper_panel_visuals(ui, &p, self.dark_mode)
                } else {
                    p
                };
                ui.painter().hline(
                    bar_rect.x_range(),
                    bar_rect.bottom(),
                    egui::Stroke::new(1.0_f32, p.hairline_soft),
                );
                crate::theme::titlebar_drag_behavior(ctx, bar_rect, ui);

                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_height(28.0);
                    ui.spacing_mut().item_spacing.x = 6.0;

                    self.workspace_buttons(ui, &p, is_zh);

                    // Compact icon-only mode switcher pill (hover shows full label)
                    egui::Frame::NONE
                        .fill(p.surface_card)
                        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(3, 1))
                        .show(ui, |ui| {
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_height(24.0);
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    let cite_active = self.app_mode == AppMode::InsertCitation
                                        && self.show_details_panel;
                                    if icon_button(
                                        ui,
                                        Icon::Quote,
                                        if cite_active { p.primary } else { p.muted },
                                        p.surface_input,
                                        cite_active.then_some(p.primary_tint),
                                        24.0,
                                    )
                                    .on_hover_text(if is_zh {
                                        "插入引用"
                                    } else {
                                        "Insert Citation"
                                    })
                                    .clicked()
                                    {
                                        self.app_mode = AppMode::InsertCitation;
                                        self.show_details_panel = true;
                                    }

                                    let details_active = self.app_mode == AppMode::Details
                                        && self.show_details_panel;
                                    if icon_button(
                                        ui,
                                        Icon::FileText,
                                        if details_active { p.primary } else { p.muted },
                                        p.surface_input,
                                        details_active.then_some(p.primary_tint),
                                        24.0,
                                    )
                                    .on_hover_text(if is_zh {
                                        "文献详情"
                                    } else {
                                        "Paper Details"
                                    })
                                    .clicked()
                                    {
                                        self.app_mode = AppMode::Details;
                                        self.show_details_panel = true;
                                    }

                                    let ai_active =
                                        self.app_mode == AppMode::AskAi && self.show_details_panel;
                                    if icon_button(
                                        ui,
                                        Icon::Sparkles,
                                        if ai_active { p.primary } else { p.muted },
                                        p.surface_input,
                                        ai_active.then_some(p.primary_tint),
                                        24.0,
                                    )
                                    .on_hover_text("AI")
                                    .clicked()
                                    {
                                        self.app_mode = AppMode::AskAi;
                                        self.show_details_panel = true;
                                    }
                                },
                            );
                        });

                    Self::search_field(
                        ui,
                        &p,
                        &mut self.search,
                        &mut self.search_open,
                        tr(self.language, "search"),
                    );

                    // Right-aligned icon controls + window controls (all strictly 28px high!)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.set_height(28.0);
                        ui.spacing_mut().item_spacing.x = 5.0;

                        // Unified frameless window controls (─, □, ×)
                        crate::theme::window_controls(ui, ctx, &p);
                        ui.separator();

                        // Right panel toggle
                        if icon_button(
                            ui,
                            Icon::PanelRight {
                                open: self.show_details_panel,
                            },
                            if self.show_details_panel {
                                p.primary_active
                            } else {
                                p.muted
                            },
                            p.surface_card,
                            self.show_details_panel.then_some(p.primary_tint),
                            28.0,
                        )
                        .on_hover_text(if is_zh {
                            "展开 / 收起右侧工作区"
                        } else {
                            "Toggle right panel"
                        })
                        .clicked()
                        {
                            self.show_details_panel = !self.show_details_panel;
                        }

                        // Theme toggle (Sun / Moon)
                        if icon_button(
                            ui,
                            if self.dark_mode {
                                Icon::Sun
                            } else {
                                Icon::Moon
                            },
                            p.muted,
                            p.surface_card,
                            None,
                            28.0,
                        )
                        .on_hover_text(if is_zh {
                            "切换暖纸浅色 / 暖炭深色主题"
                        } else {
                            "Toggle light / dark theme"
                        })
                        .clicked()
                        {
                            self.dark_mode = !self.dark_mode;
                            self.save_prefs();
                        }

                        // Export & Backup icon menu
                        let export_btn =
                            icon_button(ui, Icon::Download, p.muted, p.surface_card, None, 28.0)
                                .on_hover_text(if is_zh {
                                    "导出与备份"
                                } else {
                                    "Export & Backup"
                                });
                        let export_menu_id = ui.make_persistent_id("toolbar_export_menu");
                        if export_btn.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(export_menu_id));
                        }
                        egui::popup_below_widget(
                            ui,
                            export_menu_id,
                            &export_btn,
                            egui::PopupCloseBehavior::CloseOnClick,
                            |ui| {
                                ui.set_min_width(175.0);
                                if ui.button(tr(self.language, "bibtex")).clicked() {
                                    self.export_bibliography(false);
                                }
                                if ui.button(tr(self.language, "ris")).clicked() {
                                    self.export_bibliography(true);
                                }
                                if ui
                                    .button(if is_zh {
                                        "导出 CSV 表格"
                                    } else {
                                        "Export CSV"
                                    })
                                    .clicked()
                                {
                                    self.export_csv();
                                }
                                ui.separator();
                                if ui
                                    .button(if is_zh {
                                        "EndNote / Sources.xml 设置…"
                                    } else {
                                        "EndNote / Sources.xml…"
                                    })
                                    .clicked()
                                {
                                    self.settings_tab = SettingsTab::EndNote;
                                    self.show_settings_modal = true;
                                }
                                ui.separator();
                                if ui.button(tr(self.language, "backup")).clicked() {
                                    if let Err(error) = self.backup_library() {
                                        self.notice = error;
                                    }
                                }
                                if ui.button(tr(self.language, "restore")).clicked() {
                                    self.restore_confirmation = true;
                                }
                            },
                        );

                        // New empty paper icon
                        if icon_button(ui, Icon::Plus, p.ink, p.surface_card, None, 28.0)
                            .on_hover_text(tr(self.language, "new"))
                            .clicked()
                        {
                            if let Err(error) = self.create_empty_paper() {
                                self.notice = error;
                            }
                        }

                        // Import PDF primary icon button (coral accent pill)
                        let (imp_rect, imp_resp) =
                            ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
                        if ui.is_rect_visible(imp_rect) {
                            let fill = if imp_resp.is_pointer_button_down_on() {
                                p.primary_active
                            } else if imp_resp.hovered() {
                                p.primary_hover
                            } else {
                                p.primary
                            };
                            ui.painter()
                                .rect_filled(imp_rect, egui::CornerRadius::same(RADIUS_MD), fill);
                            paint_icon(
                                ui.painter(),
                                egui::Rect::from_center_size(
                                    imp_rect.center(),
                                    egui::vec2(16.0, 16.0),
                                ),
                                Icon::Upload,
                                p.on_primary,
                            );
                        }
                        if imp_resp
                            .on_hover_text(tr(self.language, "import"))
                            .clicked()
                        {
                            self.import_pdfs();
                        }
                    });
                });
            });
    }

    pub(super) fn status_bar(&mut self, ctx: &egui::Context, p: ThemePalette, is_zh: bool) {
        // Unified bottom status / task bar (exact 32px height aligned with left sidebar Settings footer)
        let center_wp = self
            .wallpaper
            .is_active_on(crate::wallpaper::WallpaperRegion::Center);
        egui::TopBottomPanel::bottom("status_bar")
            .show_separator_line(!center_wp)
            .exact_height(32.0)
            .frame(
                egui::Frame::NONE
                    .fill(if center_wp { p.canvas } else { p.sidebar })
                    .inner_margin(egui::Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| {
                self.wallpaper.paint_on_region(
                    ctx,
                    ui.painter(),
                    ui.max_rect().expand2(egui::vec2(16.0, 0.0)),
                    crate::wallpaper::WallpaperRegion::Center,
                    &p,
                    self.dark_mode,
                );
                let p = if center_wp {
                    crate::theme::apply_wallpaper_panel_visuals(ui, &p, self.dark_mode)
                } else {
                    p
                };
                ui.horizontal_centered(|ui| {
                    if !self.selected_ids.is_empty() {
                        self.selection_menu(ui, &p, is_zh);
                    } else {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} {}",
                                self.papers.len(),
                                tr(self.language, "count")
                            ))
                            .size(TEXT_SM)
                            .strong()
                            .color(p.ink),
                        );
                    }
                    ui.separator();
                    let (engine_label, engine_color) = match self.target_engine {
                        TargetEngine::MsWord => (
                            if is_zh {
                                "● Word 就绪"
                            } else {
                                "● Word ready"
                            },
                            p.success,
                        ),
                        TargetEngine::WordCraft => {
                            let wc_ready = wordcraft_cli_path(&self.wordcraft_dir).exists();
                            if wc_ready {
                                (
                                    if is_zh {
                                        "● WordCraft 就绪"
                                    } else {
                                        "● WordCraft ready"
                                    },
                                    p.success,
                                )
                            } else {
                                (
                                    if is_zh {
                                        "○ 未检测到 WordCraft"
                                    } else {
                                        "○ WordCraft not found"
                                    },
                                    p.muted,
                                )
                            }
                        }
                    };
                    if ui
                        .add(
                            egui::Label::new(
                                egui::RichText::new(engine_label)
                                    .size(TEXT_SM)
                                    .color(engine_color),
                            )
                            .sense(egui::Sense::click()),
                        )
                        .on_hover_text(if is_zh {
                            "点击打开「Word 与引文」设置切换目标文档引擎"
                        } else {
                            "Click to configure Word / WordCraft citation engine"
                        })
                        .clicked()
                    {
                        self.settings_tab = SettingsTab::WordCraft;
                        self.show_settings_modal = true;
                    }
                    ui.separator();
                    if let Some(change) = self.pending_moves.last() {
                        let move_label = match change {
                            PendingMove::Local {
                                removed,
                                added,
                                target,
                            } => {
                                let target_name = self
                                    .collections
                                    .iter()
                                    .find(|c| Some(c.id) == *target)
                                    .map_or_else(|| "文库".to_owned(), |c| self.collection_display_name(c));
                                if !removed.is_empty() {
                                    format!("已移动 {} 篇 → {}", removed.len(), target_name)
                                } else {
                                    format!("已复制 {} 篇 → {}", added.len(), target_name)
                                }
                            }
                            PendingMove::CollectionMove { id, new_parent, .. } => {
                                let name = self
                                    .collections
                                    .iter()
                                    .find(|c| c.id == *id)
                                    .map_or_else(|| "合集".to_owned(), |c| self.collection_display_name(c));
                                let dst = new_parent
                                    .and_then(|pid| self.collections.iter().find(|c| c.id == pid))
                                    .map_or_else(|| "顶层根目录".to_owned(), |c| self.collection_display_name(c));
                                format!("已移动合集「{name}」→ {dst}")
                            }
                            PendingMove::CollectionRename {
                                old_name, new_name, ..
                            } => format!("已重命名合集「{old_name}」→「{new_name}」"),
                            PendingMove::Group(gp, _) => format!("群组移动 · {}", gp.title),
                            PendingMove::GroupFolderMove { .. } => "已调整群组文件夹层级".to_owned(),
                        };
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(move_label).size(TEXT_SM).color(p.muted),
                            )
                            .truncate(),
                        );
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(if is_zh { "撤销" } else { "Undo" })
                                        .size(TEXT_XS)
                                        .color(p.ink),
                                )
                                .fill(egui::Color32::TRANSPARENT)
                                .stroke(egui::Stroke::new(1.0_f32, p.hairline)),
                            )
                            .on_hover_text("Ctrl+Z")
                            .clicked()
                        {
                            if let Err(e) = self.undo_move() {
                                self.set_notice(NoticeKind::Error, e);
                            }
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(if is_zh { "确认" } else { "Keep" })
                                        .size(TEXT_XS)
                                        .color(p.muted),
                                )
                                .fill(egui::Color32::TRANSPARENT)
                                .stroke(egui::Stroke::NONE),
                            )
                            .clicked()
                        {
                            self.pending_moves.pop();
                        }
                        ui.separator();
                    }
                    let (msg_fg, msg_bg, dot_color) = match self.notice_kind {
                        NoticeKind::Success => (p.success, p.success_tint, p.success),
                        NoticeKind::Error => (p.error, p.error_tint, p.error),
                        NoticeKind::Info => (p.muted, egui::Color32::TRANSPARENT, p.muted_soft),
                    };
                    if let Some(batch) = &self.batch_enrich {
                        let ratio = if batch.total > 0 {
                            (batch.done as f32 / batch.total as f32).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        ui.spinner();
                        let status_text = if is_zh {
                            format!(
                                "联网补全 {}/{}（已更新 {}）· {}",
                                batch.done, batch.total, batch.updated, batch.current_title
                            )
                        } else {
                            format!(
                                "Enriching {}/{} ({} updated) · {}",
                                batch.done, batch.total, batch.updated, batch.current_title
                            )
                        };
                        let reserve = if self.available_update.is_some() {
                            220.0
                        } else {
                            110.0
                        };
                        let label_w = (ui.available_width() - reserve).max(90.0);
                        ui.allocate_ui_with_layout(
                            egui::vec2(label_w, 20.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_max_width(label_w);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(status_text).size(TEXT_SM).color(p.ink),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                        let (bar_rect, _) =
                            ui.allocate_exact_size(egui::vec2(64.0, 5.0), egui::Sense::hover());
                        ui.painter()
                            .rect_filled(bar_rect, egui::CornerRadius::same(3), p.hairline);
                        let fill_rect = egui::Rect::from_min_size(
                            bar_rect.min,
                            egui::vec2(bar_rect.width() * ratio, bar_rect.height()),
                        );
                        ui.painter()
                            .rect_filled(fill_rect, egui::CornerRadius::same(3), p.primary);
                        if compact_button(ui, &p, if is_zh { "停止" } else { "Stop" }).clicked() {
                            batch
                                .cancel
                                .store(true, std::sync::atomic::Ordering::Release);
                        }
                    } else if self.ai.job.is_some() {
                        self.ai_status(ui, &p, is_zh);
                    } else if let Some(job) = self.lan.current_job() {
                        let progress = job.progress.load(std::sync::atomic::Ordering::Relaxed);
                        ui.spinner();
                        let remaining = self
                            .lan
                            .jobs
                            .keys()
                            .filter(|k| k.starts_with("upload:"))
                            .count();
                        if remaining > 0 {
                            ui.label(format!("待上传完成 {remaining}"));
                        }
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(if progress > 0 {
                                    format!("{} {progress}%", job.label)
                                } else {
                                    job.label.clone()
                                })
                                .size(TEXT_SM)
                                .color(p.muted),
                            )
                            .truncate(),
                        );
                    } else if !self.notice.is_empty() {
                        let reserve_update = if self.available_update.is_some() {
                            130.0
                        } else {
                            0.0
                        };
                        let max_msg_w = (ui.available_width() - 16.0 - reserve_update).max(120.0);
                        egui::Frame::NONE
                            .fill(msg_bg)
                            .corner_radius(egui::CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.set_max_width(max_msg_w);
                                ui.horizontal(|ui| {
                                    let (dot, _) = ui.allocate_exact_size(
                                        egui::vec2(7.0, 7.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(dot.center(), 3.0, dot_color);
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&self.notice)
                                                .size(TEXT_SM)
                                                .color(msg_fg),
                                        )
                                        .truncate(),
                                    );
                                });
                            });
                    }
                    if let Some(info) = self.available_update.clone() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = if self.update_downloading {
                                if is_zh {
                                    "正在下载更新…".to_owned()
                                } else {
                                    "Updating…".to_owned()
                                }
                            } else if is_zh {
                                format!("↑ 新版本 {}", info.tag_name)
                            } else {
                                format!("↑ Update {}", info.tag_name)
                            };
                            let btn = egui::Button::new(
                                egui::RichText::new(label)
                                    .size(TEXT_XS)
                                    .strong()
                                    .color(p.primary_active),
                            )
                            .fill(p.primary_tint)
                            .stroke(egui::Stroke::new(1.0_f32, p.primary))
                            .corner_radius(egui::CornerRadius::same(RADIUS_PILL));
                            if ui
                                .add(btn)
                                .on_hover_text(if is_zh {
                                    "点击查看更新内容并一键程序内更新"
                                } else {
                                    "Click to view release notes and update in-app"
                                })
                                .clicked()
                            {
                                self.show_update_modal = true;
                            }
                        });
                    }
                });
            });
    }
}
