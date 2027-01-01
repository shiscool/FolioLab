//! Frame orchestration. Each panel owns its widget layout and actions.
use super::*;

mod ai_tools;
mod citation_panel;
mod community_discussions;
mod community_messages;
mod community_overlays;
mod community_pools;
mod community_profile;
mod community_window;
mod details_panel;
mod group_dialogs;
mod group_library;
mod history;
mod invitations;
mod modals;
mod paper_list;
mod sidebar;
mod toolbar;

use crate::theme::parse_hex_color;

fn percent_encode_path(input: &str) -> String {
    let mut encoded = String::new();
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || b"/.-_()".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

impl eframe::App for PaperApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        ThemePalette::for_mode_with_accent(self.dark_mode, self.accent_preset)
            .canvas
            .to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_font_updates(ctx);
        if self.community.draft_server != self.cloud_server_addr {
            self.community.save_comments();
            self.community.draft_server = self.cloud_server_addr.clone();
            if let Some((_, pool)) = self.community.active_pool_comment_draft_key.clone() {
                self.community
                    .switch_pool_comment_draft(&self.identity.user_id, &pool);
            }
        }
        self.draw_frame(ctx);
        self.community.save_comments();
        self.checkpoint_frame(ctx);
        self.workspace_frame(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if !matches!(self.maintenance, Some(maintenance::Task::Installing(_))) {
            if let Err(e) = self.checkpoint_workspace() {
                eprintln!("Could not save reading workspace: {e}");
            }
            if let Err(e) = self.checkpoint_form() {
                eprintln!("Could not checkpoint editor on exit: {e}");
            }
        }
    }
}

impl PaperApp {
    fn search_field(
        ui: &mut egui::Ui,
        p: &ThemePalette,
        text: &mut String,
        expanded: &mut bool,
        hint: &str,
    ) {
        let clicked = icon_button(ui, Icon::Search, p.muted, p.surface_card, None, 26.)
            .on_hover_text(hint)
            .clicked();
        if clicked {
            *expanded = !*expanded;
            if !*expanded {
                text.clear();
            }
        }
        if *expanded || !text.is_empty() {
            let width = (ui.available_width() - 320.).clamp(62., 290.);
            let response = ui.add(
                egui::TextEdit::singleline(text)
                    .hint_text(hint)
                    .desired_width(width),
            );
            if clicked {
                response.request_focus();
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape))
                || (response.lost_focus() && text.is_empty())
            {
                text.clear();
                *expanded = false;
            }
        }
    }

    fn workspace_buttons(&mut self, ui: &mut egui::Ui, p:&ThemePalette, is_zh:bool) {
        // 1. App Logo first
        let (logo_rect, logo_resp) =
            ui.allocate_exact_size(egui::vec2(26., 26.), egui::Sense::click());
        paint_icon(
            ui.painter(),
            egui::Rect::from_center_size(logo_rect.center(), egui::vec2(18., 18.)),
            Icon::Logo,
            p.primary,
        );
        if logo_resp
            .on_hover_text("FolioLab")
            .clicked()
        {
            self.lan.personal();
        }
        // 2. Sidebar collapse toggle right next to Logo
        if icon_button(
            ui,
            Icon::PanelLeft {
                open: !self.sidebar_collapsed,
            },
            if self.sidebar_collapsed { p.muted } else { p.ink },
            p.surface_card,
            None,
            28.,
        )
        .on_hover_text(match (is_zh, self.sidebar_collapsed) {
            (true, true) => "展开左侧边栏",
            (true, false) => "收起左侧边栏",
            (false, true) => "Show sidebar",
            (false, false) => "Hide sidebar",
        })
        .clicked()
        {
            self.sidebar_collapsed = !self.sidebar_collapsed;
        }
        // 3. Workspace switchers: Library, Groups, Public Community
        if self.reader_hidden && self.reader.is_some() {
            let tabs = self.reader_tab_count();
            if icon_button(
                ui,
                Icon::BookOpen,
                p.accent_teal,
                p.surface_card,
                Some(p.accent_teal_tint),
                28.,
            )
            .on_hover_text(if is_zh {
                format!("返回阅读中 ({tabs} 篇)")
            } else {
                format!("Return to open PDFs ({tabs})")
            })
            .clicked()
            {
                self.reader_hidden = false;
                self.update_tab_presence(None);
            }
        }
        let show_unread = self.community.pref_notify_in_main_window
            && self.community.total_unread_count() > 0;
        let globe_active = self.community.open || show_unread;
        let globe_resp = icon_button(
            ui,
            Icon::Globe,
            if globe_active { p.primary } else { p.muted },
            p.surface_card,
            globe_active.then_some(p.primary_tint),
            28.,
        )
        .on_hover_text(if is_zh {
            if show_unread {
                format!("公开文库与博客（{} 条未读消息）", self.community.total_unread_count())
            } else {
                "公开文库与博客（独立窗口）".to_owned()
            }
        } else {
            "Public Library & Blog (Window)".to_owned()
        });
        if show_unread {
            let dot = egui::pos2(globe_resp.rect.right() - 4.5, globe_resp.rect.top() + 4.5);
            ui.painter().circle_filled(dot, 4.0, p.error);
        }
        if globe_resp.clicked() {
            if self.community.open {
                self.community.open = false;
            } else {
                let uid = self.identity.user_id.clone();
                self.community.tab = self.community.pref_default_tab;
                self.community.pool_filter = self.community.pref_default_pool_filter;
                self.community.mark_opened(&uid);
            }
        }
    }
    #[cfg(test)]
    pub(super) fn draw_group_components(&mut self,ctx:&egui::Context){
        let p=crate::theme::ThemePalette::for_mode(false);
        egui::SidePanel::left("test_group_tree").exact_width(225.).show(ctx,|ui|self.group_sidebar(ui,&p,true));
        self.group_toolbar(ctx,&p,true);
        self.group_library(ctx,&p,true);
        self.group_dialogs(ctx,&p,true);
    }

    pub(super) fn draw_frame(&mut self, ctx: &egui::Context) {
        if let Some(action) = crate::win_hooks::take_tray_action() {
            match action {
                crate::win_hooks::TrayAction::Show => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                crate::win_hooks::TrayAction::Quit => {
                    self.force_quit_requested = true;
                    crate::win_hooks::remove_tray_icon();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.persist_main_window_rect(ctx);
            if let Some(pos) = self.community.last_pos {
                self.set_pref("community_win_pos", &format!("{},{}", pos.x, pos.y));
            }
            if let Some(sz) = self.community.last_size {
                self.set_pref("community_win_size", &format!("{},{}", sz.x, sz.y));
            }
            if self.minimize_to_tray && !self.force_quit_requested {
                // D05: Only hide & cancel close when tray recovery is confirmed registered!
                if crate::win_hooks::hide_main_window_to_tray() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                } else {
                    // Never trap the user when tray icon registration fails; allow normal close.
                    crate::win_hooks::remove_tray_icon();
                }
            } else {
                crate::win_hooks::remove_tray_icon();
            }
        }
        crate::win_hooks::sync_main_window_and_flush_emojis(ctx);
        if !self.force_quit_requested {
            let _ = crate::win_hooks::sync_tray_icon(self.minimize_to_tray);
        }
        if let Some(rx) = &self.wallpaper_pick_rx {
            match rx.try_recv() {
                Ok(Some(path)) => {
                    self.wallpaper_pick_rx = None;
                    self.wallpaper.image_path = path.to_string_lossy().to_string();
                    self.wallpaper.mode = crate::wallpaper::WallpaperMode::CustomImage;
                    self.save_prefs();
                }
                Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.wallpaper_pick_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(80));
                }
            }
        }
        crate::theme::handle_window_resize_edges(ctx);
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma)) {
            self.show_settings_modal = !self.show_settings_modal;
        }
        // Keep Community Discussion Groups metadata synced with local/cloud groups
        let group_snapshots: Vec<(String, String, String, usize)> = self
            .groups
            .iter()
            .map(|g| {
                let members = self.lan.member_totals.get(&g.id).copied()
                    .unwrap_or(0)
                    .max(1);
                let owner = if g.role == "host" {
                    self.identity.user_id.clone()
                } else {
                    String::new()
                };
                (g.id.clone(), g.name.clone(), owner, members)
            })
            .collect();
        for (gid, gname, owner, cnt) in group_snapshots {
            self.community.sync_discussion_meta(&gid, &gname, &owner, cnt);
        }
        // Retry any pending cross-DB community rename & clean expired urgent posts even if Community Window is closed
        if let Some(pending_name) = self
            .get_pref("pending_community_rename")
            .filter(|s| !s.trim().is_empty())
        {
            let uid = self.identity.user_id.clone();
            if self.community.rename_user_records(&uid, &pending_name).is_ok() {
                self.set_pref("pending_community_rename", "");
            }
        }
        let uid_poll = self.identity.user_id.clone();
        self.community.poll_expired_urgent_posts_throttled(&uid_poll);
        let title = tr(self.language, "window_title");
        if self.applied_window_title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.to_owned()));
            self.applied_window_title = title.to_owned();
        }
        let p = if self.applied_theme_mode != Some((self.dark_mode, self.accent_preset)) {
            self.applied_theme_mode = Some((self.dark_mode, self.accent_preset));
            apply_theme_with_accent(ctx, self.dark_mode, self.accent_preset)
        } else {
            ThemePalette::for_mode_with_accent(self.dark_mode, self.accent_preset)
        };
        let is_zh = self.language == Language::Chinese;

        if self.maintenance_frame(ctx, &p) {
            return;
        }
        self.poll_import(ctx);
        // Poll async insertion worker without blocking UI
        if let Some(rx) = &self.insert_rx {
            if let Ok(result) = rx.try_recv() {
                self.inserting = false;
                self.insert_rx = None;
                match result {
                    Ok(res) => {
                        let registered = self.save_doc_registry(
                            &res.doc_key,
                            &res.updated_registry,
                            res.reset_registry,
                        );
                        self.record_citation_history(&res);
                        if !self.wordcraft_target_docx.trim().is_empty() {
                            let path_str = self.wordcraft_target_docx.clone();
                            self.remember_recent_doc(&path_str);
                        }
                        match registered {
                            Ok(()) => self.set_notice(NoticeKind::Success, res.message),
                            Err(e) => self.set_notice(
                                NoticeKind::Error,
                                format!("文档已写入，但引文编号登记失败，请勿重复插入：{e}"),
                            ),
                        }
                    }
                    Err(err) => {
                        self.set_notice(NoticeKind::Error, err);
                    }
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(80));
            }
        }

        // Poll async online metadata lookup worker
        if let Some(rx) = &self.online_rx {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(80))
                }
                result => {
                    self.searching_online = false;
                    self.online_rx = None;
                    match result {
                        Ok((paper_id, Ok(meta))) => self.apply_online_metadata(paper_id, meta),
                        other => {
                            self.lookup_start = None;
                            let msg = match other {
                                Ok((_, Err(e))) => e,
                                _ => tr(self.language, "lookup_failed").to_owned(),
                            };
                            self.set_notice(NoticeKind::Error, msg);
                        }
                    }
                }
            }
        }

        // Poll async batch online metadata enrichment worker
        self.poll_batch_enrich(ctx);

        // Auto-dismiss success notifications after 5 seconds
        if let Some(exp) = self.notice_expires_at {
            if Instant::now() >= exp {
                self.notice.clear();
                self.notice_expires_at = None;
                self.notice_kind = NoticeKind::Info;
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }

        self.poll_ai(ctx);
        self.poll_lan(ctx);
        self.poll_update(ctx);
        self.invitation_bar(ctx, &p, is_zh);
        self.poll_reader_open(ctx);
        self.poll_workspace(ctx);
        self.poll_source(ctx);
        self.draw_detached(ctx, &p, is_zh);
        self.draw_community_window(ctx, &p, is_zh);
        if !ctx.wants_keyboard_input()
            && crate::reader::prefs::shortcut_pressed(ctx, &self.reader_prefs.key_toggle_community)
        {
            if self.community.open {
                self.community.open = false;
            } else {
                let uid = self.identity.user_id.clone();
                self.community.tab = self.community.pref_default_tab;
                self.community.pool_filter = self.community.pref_default_pool_filter;
                self.community.mark_opened(&uid);
            }
        }
        if self.reader.is_some() && !self.reader_hidden {
            if self.ai.job.is_some() {
                egui::TopBottomPanel::bottom("reading_ai_status").show(ctx, |ui| {
                    ui.horizontal(|ui| self.ai_status(ui, &p, is_zh));
                });
            }
            self.reader_ui(ctx, &p, is_zh);
            self.modals(ctx, p, is_zh);
            self.ai_windows(ctx, &p, is_zh);
            return;
        }

        if self.search != self.loaded_search
            || self.selected_collection != self.loaded_collection
            || self.status_filter != self.loaded_status_filter
            || self.sort_order != self.loaded_sort_order
            || self.show_trash != self.loaded_trash
            || self.show_recent != self.loaded_recent
            || self.show_duplicates != self.loaded_duplicates
            || self.tag_filter != self.loaded_tag_filter
        {
            if let Err(e) = self.reload() {
                self.notice = e;
            }
        }
        if ctx.input(|input| input.modifiers.command && input.key_pressed(egui::Key::O)) {
            self.import_pdfs();
        }
        if ctx.input(|input| input.modifiers.command && input.key_pressed(egui::Key::S))
        {
            if let Err(error) = self.save_selected() {
                self.notice = error;
            }
        }
        self.paper_shortcuts(ctx);
        let dropped = ctx.input(|input| input.raw.dropped_files.clone());
        let dropped_paths: Vec<PathBuf> = dropped
            .into_iter()
            .filter_map(|file| file.path)
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
            })
            .collect();
        if !dropped_paths.is_empty() {
            self.queue_import(dropped_paths);
        }
        self.toolbar(ctx, p, is_zh);
        self.sidebar(ctx, p, is_zh);
        self.clear_stale_selection();
        self.details_panel(ctx, p, is_zh);
        self.status_bar(ctx, p, is_zh);
        self.paper_list(ctx, p, is_zh);
        self.modals(ctx, p, is_zh);
        self.group_dialogs(ctx, &p, is_zh);
        self.ai_windows(ctx, &p, is_zh);
        if self.maintenance.is_some()
            || (self.reader.is_some() && !self.reader_hidden)
            || self.open_rx.is_some()
            || self.import_rx.is_some()
            || self.ai.job.is_some()
            || self.inserting
            || self.searching_online
            || self.batch_enrich.is_some()
            || !self.lan.jobs.is_empty()
        {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
}

fn select_rename_text(response:&egui::Response,len:usize){
    use egui::text::{CCursor,CCursorRange};
    if let Some(mut state)=egui::TextEdit::load_state(&response.ctx,response.id){
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0),CCursor::new(len))));
        state.store(&response.ctx,response.id);
    }
    response.request_focus();
}

/// Autocomplete dropdown for `@` mentions using followed community users only.
/// Shows when the draft ends with an active `@query` token; clicking inserts `@name `.
pub(super) fn mention_suggestions(
    ui: &mut egui::Ui,
    followed_users: &[(String, String)],
    draft: &mut String,
    p: &crate::theme::ThemePalette,
    is_zh: bool,
    id_salt: impl std::hash::Hash,
) -> bool {
    let Some(at) = draft.rfind('@') else {
        return false;
    };
    let before_ok = draft[..at]
        .chars()
        .next_back()
        .is_none_or(|c| c.is_whitespace() || c == '(' || c == '（' || c == '，' || c == ',');
    if !before_ok {
        return false;
    }
    let query = &draft[at + 1..];
    if query.chars().any(|c| c.is_whitespace()) || query.chars().count() > 32 {
        return false;
    }
    let q = query.to_lowercase();
    let matches: Vec<(String, String)> = followed_users
        .iter()
        .cloned()
        .filter(|(name, _)| q.is_empty() || name.to_lowercase().contains(&q))
        .take(8)
        .collect();
    if matches.is_empty() {
        return false;
    }
    let mut changed = false;
    ui.push_id(id_salt, |ui| {
        egui::Frame::NONE
            .fill(p.opaque().surface_input)
            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
            .corner_radius(egui::CornerRadius::same(RADIUS_MD))
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_min_width(220.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(if is_zh {
                            "@ 关注的人（点击插入）"
                        } else {
                            "@ followed users"
                        })
                        .size(TEXT_XS)
                        .color(p.muted),
                    );
                    for (name, _id) in matches {
                        if compact_button(ui, p, &format!("@{name}")).clicked() {
                            draft.truncate(at);
                            draft.push('@');
                            draft.push_str(&name);
                            draft.push(' ');
                            changed = true;
                        }
                    }
                });
            });
    });
    changed
}
