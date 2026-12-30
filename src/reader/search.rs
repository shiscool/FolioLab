//! A tab-local find strip. Matches are transient paint overlays, never annotations.
pub(super) mod index;
use super::*;
use crate::icons::{icon_button, Icon};
use index::{Hit, Results};
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

#[derive(Default)]
pub(super) struct Find {
    pub open: bool,
    focus: bool,
    query: String,
    due: Option<f64>,
    results: Option<Results>,
    hits: Vec<Hit>,
    current: Option<usize>,
    anchor: usize,
    scanned: usize,
    failed: usize,
    has_text: bool,
    error: Option<String>,
}

impl Find {
    fn restart(&mut self, now: f64, anchor: usize) {
        self.results = None; // also cancels the previous worker scan
        self.due = (!self.query.trim().is_empty()).then_some(now + 0.16);
        self.hits.clear();
        self.current = None;
        self.error = None;
        self.anchor = anchor;
        self.scanned = 0;
        self.failed = 0;
        self.has_text = false;
    }

    pub(super) fn stop(&mut self) {
        let query = std::mem::take(&mut self.query);
        *self = Self {
            query,
            ..Default::default()
        };
    }

    fn poll(&mut self, ctx: &egui::Context, engine: &PdfEngine, immediate: bool) -> bool {
        let now = ctx.input(|i| i.time);
        if let Some(due) = self.due {
            if let Some(err) = &engine.error {
                self.due = None;
                self.error = Some(err.clone());
                return false;
            }
            if !immediate && now < due {
                ctx.request_repaint_after(Duration::from_secs_f64((due - now).min(0.16)));
                return false;
            }
            if engine.count == 0 {
                return false;
            }
            self.due = None;
            match engine.search(&self.query) {
                Ok(feed) => self.results = Some(feed),
                Err(err) => self.error = Some(err),
            }
        }
        let Some(feed) = &self.results else {
            return false;
        };
        // Bound frame work even when a hidden tab has thousands of queued pages.
        for _ in 0..64 {
            match feed.rx.try_recv() {
                Ok(page) => {
                    self.scanned += 1;
                    self.failed += usize::from(page.failed);
                    self.has_text |= page.has_text;
                    self.hits.extend(page.hits);
                    if self.scanned == engine.count {
                        self.results = None;
                        break;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.error = Some("PDF 搜索已中断 / Search interrupted".into());
                    self.results = None;
                    break;
                }
            }
        }
        if self.results.is_some() {
            ctx.request_repaint_after(Duration::from_millis(25));
        }
        if self.current.is_none() && !self.hits.is_empty() {
            let near = self.hits.partition_point(|h| h.page < self.anchor);
            if near < self.hits.len() || self.results.is_none() {
                self.current = Some(near % self.hits.len());
                return true;
            }
        }
        false
    }

    fn step(&mut self, backwards: bool) -> bool {
        let n = self.hits.len();
        if n == 0 {
            return false;
        }
        self.current = Some(match (self.current, backwards) {
            (None | Some(0), true) => n - 1,
            (Some(i), true) => i - 1,
            (Some(i), false) => (i + 1) % n,
            (None, false) => 0,
        });
        true
    }

    pub(super) fn paint(&self, ui: &egui::Ui, page: usize, rect: egui::Rect) {
        if !self.open || self.hits.is_empty() {
            return;
        }
        let start = self.hits.partition_point(|h| h.page < page);
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        for (idx, hit) in self
            .hits
            .iter()
            .enumerate()
            .skip(start)
            .take_while(|(_, h)| h.page == page)
        {
            let active = self.current == Some(idx);
            let fill = if active {
                hex_to_color32("#FF963D", 94)
            } else {
                hex_to_color32("#FFDC33", 80)
            };
            for area in &hit.rects {
                let r = area.screen(rect).expand(1.);
                if ui.is_rect_visible(r) {
                    painter.rect_filled(r, 2, fill);
                    if active {
                        painter.rect_stroke(
                            r,
                            2,
                            egui::Stroke::new(1.25_f32, egui::Color32::from_rgb(180, 77, 24)),
                            egui::StrokeKind::Outside,
                        );
                    }
                }
            }
        }
    }

    fn status(&self, zh: bool, pages: usize) -> String {
        if self.error.is_some() {
            return if zh { "搜索中断" } else { "Interrupted" }.into();
        }
        if self.query.trim().is_empty() {
            return if zh {
                "Enter 下一处 · Shift+Enter 上一处"
            } else {
                "Enter next · Shift+Enter previous"
            }
            .into();
        }
        let count = format!(
            "{} / {}",
            self.current.map_or(0, |i| i + 1),
            self.hits.len()
        );
        if self.results.is_some() || self.due.is_some() {
            return format!(
                "{count}    ·    {} / {pages} {}",
                self.scanned,
                if zh { "页" } else { "pages" }
            );
        }
        if self.failed > 0 {
            return if zh {
                format!("{count}   ·   有 {} 页未读出", self.failed)
            } else {
                format!("{count}   ·   {} unreadable pages", self.failed)
            };
        }
        if !self.has_text {
            return if zh {
                "没有可搜索的文字，扫描件需先做 OCR"
            } else {
                "No searchable text. Scans need OCR."
            }
            .into();
        }
        if self.hits.is_empty() {
            return if zh {
                "未找到匹配项"
            } else {
                "No matches"
            }
            .into();
        }
        count
    }
}

impl ReaderState {
    fn open_find(&mut self, ctx: &egui::Context) {
        if !self.find.open {
            self.find.open = true;
            self.find.restart(ctx.input(|i| i.time), self.current_page);
        }
        self.find.focus = true;
    }

    pub(super) fn find_id(&self) -> egui::Id {
        egui::Id::new(("reader-find-text", &self.paper_sha256, &self.group_id))
    }

    pub(super) fn find_key(&mut self, ctx: &egui::Context, prefs: &ReaderPrefs) {
        if self.edit.is_some() || self.pending_note_pos.is_some() {
            return;
        }
        if prefs::shortcut_pressed(ctx, "Ctrl+F") && !prefs.uses_pressed_key(ctx) {
            self.open_find(ctx);
        }
        let id = self.find_id();
        if self.find.open
            && (!ctx.wants_keyboard_input() || ctx.memory(|m| m.has_focus(id)))
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            ctx.memory_mut(|m| m.surrender_focus(id));
            self.find.stop();
        }
    }

    pub(super) fn find_button(&mut self, ui: &mut egui::Ui, p: &ThemePalette, zh: bool) {
        if icon_button(
            ui,
            Icon::Search,
            p.ink,
            p.surface_card,
            self.find.open.then_some(p.primary_tint),
            26.,
        )
        .on_hover_text(if zh {
            "在当前 PDF 中查找 (Ctrl+F)"
        } else {
            "Find in this PDF (Ctrl+F)"
        })
        .clicked()
        {
            if self.find.open {
                self.find.stop();
            } else {
                self.open_find(ui.ctx());
            }
        }
    }

    pub(super) fn find_strip(
        &mut self,
        ctx: &egui::Context,
        p: &ThemePalette,
        zh: bool,
        data: &ReaderContent<'_>,
    ) {
        if !self.find.open {
            return;
        }
        let id = self.find_id();
        let focused = !data.block_reader_keys
            && !crate::win_hooks::is_ime_composing()
            && ctx.memory(|m| m.has_focus(id));
        let f3 = !data.block_reader_keys
            && (prefs::shortcut_pressed(ctx, "F3") || prefs::shortcut_pressed(ctx, "Shift+F3"))
            && (!ctx.wants_keyboard_input() || focused)
            && !data.prefs.uses_pressed_key(ctx);
        let backwards = prefs::shortcut_pressed(ctx, "Shift+F3") || ctx.input(|i| {
            i.modifiers.shift || i.events.iter().any(|e| matches!(e,
                egui::Event::Key { key: egui::Key::Enter, modifiers, pressed: true, .. } if modifiers.shift
            ))
        });
        let enter =
            focused && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let mut direction = (enter || f3).then_some(backwards);
        let mut close = false;
        let mut jump = false;
        egui::TopBottomPanel::top("pdf_find_strip")
            .frame(
                egui::Frame::NONE
                    .fill(p.sidebar)
                    .inner_margin(egui::Margin::symmetric(14, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(if zh { "查找" } else { "Find" }).color(p.muted));
                    let mut edit = egui::TextEdit::singleline(&mut self.find.query)
                        .id(id)
                        .desired_width((ui.available_width() * 0.34).clamp(140., 360.))
                        .hint_text(if zh {
                            "在当前 PDF 的全部页面查找…"
                        } else {
                            "Search all pages of this PDF…"
                        })
                        .show(ui);
                    if std::mem::take(&mut self.find.focus) {
                        edit.response.request_focus();
                        let end = self.find.query.chars().count();
                        edit.state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(end),
                            )));
                        edit.state.store(ctx, id);
                    }
                    if edit.response.changed() {
                        self.find.restart(ctx.input(|i| i.time), self.current_page);
                    }
                    jump = self.find.poll(ctx, &self.engine, enter || f3);
                    let enabled = !self.find.hits.is_empty();
                    for (back, label, tip) in [
                        (
                            true,
                            if zh { "上一处" } else { "Previous" },
                            "Shift+Enter  /  Shift+F3",
                        ),
                        (false, if zh { "下一处" } else { "Next" }, "Enter  /  F3"),
                    ] {
                        if secondary_button_state(ui, p, label, enabled, None)
                            .on_hover_text(tip)
                            .clicked()
                        {
                            direction = Some(back);
                            edit.response.request_focus();
                        }
                    }
                    if let Some(back) = direction {
                        if !jump {
                            jump = self.find.step(back);
                        }
                    }
                    if self.find.results.is_some() {
                        ui.spinner();
                    }
                    let color = if self.find.error.is_some() || self.find.failed > 0 {
                        p.warning
                    } else {
                        p.muted
                    };
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.button("×").on_hover_text("Esc").clicked();
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let status = self.find.status(zh, self.page_count);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&status).size(12.).color(color),
                                )
                                .truncate(),
                            )
                            .on_hover_text(self.find.error.as_deref().unwrap_or(&status));
                        });
                    });
                });
            });
        if close {
            ctx.memory_mut(|m| m.surrender_focus(id));
            self.find.stop();
        } else if jump {
            if let Some(i) = self.find.current {
                let hit = &self.find.hits[i];
                let focus = hit.rects.first().copied();
                self.go_to(hit.page, None);
                self.focus_rect = focus;
                ctx.request_repaint();
            }
        }
    }
}
