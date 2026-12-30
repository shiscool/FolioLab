use super::*;
use std::time::Duration;

const PAGE_GAP: f32 = 14.0;
const TOP_PAD: f32 = 12.0;

fn paint_translated_block(painter: &egui::Painter, block: &TranslatedBlock, page_rect: egui::Rect) {
    let text = block.translated.trim();
    if text.is_empty() {
        return;
    }
    let rect = block
        .rect
        .screen(page_rect)
        .expand2(egui::vec2(2.0, 1.5))
        .intersect(page_rect);
    if rect.width() < 8.0 || rect.height() < 6.0 {
        return;
    }
    // Clean paper-white mask over only this text block, leaving figures, charts & formulas untouched.
    painter.rect_filled(rect, egui::CornerRadius::ZERO, egui::Color32::WHITE);

    let max_w = (rect.width() - 2.0).max(18.0);
    let mut font_size = (block.font_size_norm * page_rect.height() * 0.92).clamp(8.5, 32.0);
    let ink = if block.bold {
        egui::Color32::from_rgb(16, 16, 16)
    } else {
        egui::Color32::from_rgb(28, 28, 28)
    };
    let halign = if block.centered {
        egui::Align::Center
    } else {
        egui::Align::LEFT
    };

    let mut galley = {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = max_w;
        job.halign = halign;
        job.append(
            text,
            0.0,
            egui::TextFormat::simple(egui::FontId::proportional(font_size), ink),
        );
        painter.layout_job(job)
    };
    for _ in 0..7 {
        if galley.size().y <= rect.height() + 3.0 || font_size <= 7.5 {
            break;
        }
        font_size = (font_size * 0.88).max(7.5);
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = max_w;
        job.halign = halign;
        job.append(
            text,
            0.0,
            egui::TextFormat::simple(egui::FontId::proportional(font_size), ink),
        );
        galley = painter.layout_job(job);
    }

    let anchor_x = if block.centered {
        rect.center().x
    } else {
        rect.left() + 1.0
    };
    let clip = rect.expand2(egui::vec2(2.0, 4.0)).intersect(page_rect);
    painter
        .with_clip_rect(clip)
        .galley(egui::pos2(anchor_x, rect.top()), galley, ink);
}

fn translated_selection_in_rect(
    bounds: egui::Rect,
    page_rect: egui::Rect,
    blocks: &[TranslatedBlock],
) -> Option<(Vec<NormRect>, String)> {
    let clipped = bounds.intersect(page_rect);
    if clipped.width() < 3.0 && clipped.height() < 3.0 {
        return None;
    }
    let raw = NormRect::from_screen(
        clipped.expand2(egui::vec2(0.0, (2.0 - clipped.height() * 0.5).max(0.0))),
        page_rect,
    )?;
    let mut texts = Vec::new();
    for b in blocks {
        let br = b.rect.screen(page_rect);
        if br.intersects(clipped) && !b.translated.trim().is_empty() {
            texts.push(b.translated.trim());
        }
    }
    Some((vec![raw], texts.join("\n")))
}

fn hit_test_annotation<'a>(
    annotations: &'a [PdfAnnotation],
    page_index: usize,
    author_filter: Option<&str>,
    page_rect: egui::Rect,
    point: egui::Pos2,
) -> Option<&'a PdfAnnotation> {
    for ann in annotations.iter().filter(|a| {
        a.page_index == page_index
            && a.deleted_at.is_none()
            && author_filter.is_none_or(|id| id == a.author_id)
    }) {
        for nr in &ann.rects {
            let r = nr.screen(page_rect);
            let area = if ann.kind == "note" {
                egui::Rect::from_center_size(r.left_top(), egui::vec2(22., 22.))
            } else {
                r.expand(3.)
            };
            if area.contains(point) {
                return Some(ann);
            }
        }
    }
    None
}

impl ReaderState {
    fn page_top_y(&self, page_index: usize, width: f32, item_gap: f32) -> f32 {
        let mut y = TOP_PAD;
        for i in 0..page_index.min(self.page_count) {
            y += width * self.engine.page_aspect(i) + PAGE_GAP + item_gap;
        }
        y
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_annotations_on_page<'a>(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        p: &ThemePalette,
        page_index: usize,
        page_rect: egui::Rect,
        response: &egui::Response,
        glyphs: &[geometry::Glyph],
        annotations: &'a [PdfAnnotation],
        now: f64,
        allow_scroll_to: bool,
    ) -> Option<&'a PdfAnnotation> {
        let mut hit = None;
        let mut author_labels = Vec::new();
        let pointer = response.interact_pointer_pos();
        for ann in annotations.iter().filter(|a| {
            a.page_index == page_index
                && a.deleted_at.is_none()
                && self
                    .author_filter
                    .as_ref()
                    .is_none_or(|id| id == &a.author_id)
        }) {
            let selected = self.selected_annotation_id.as_ref() == Some(&ann.id);
            for (index, nr) in ann.rects.iter().enumerate() {
                let r = nr.screen(page_rect);
                if allow_scroll_to && self.scroll_to.as_ref() == Some(&ann.id) {
                    ui.scroll_to_rect(r, Some(egui::Align::Center));
                    self.scroll_to = None;
                    self.flash_until = now + 1.8;
                }
                if selected && now < self.flash_until {
                    ctx.request_repaint_after(Duration::from_millis(35));
                    let alpha = (55. + 45. * (now * 13.).sin()) as u8;
                    ui.painter()
                        .rect_filled(r.expand(3.), 4, hex_to_color32(&ann.color, alpha));
                }
                super::paint::mark(ui, ann, r, p, selected);
                if self.group_id.is_some() && index == 0 && ui.is_rect_visible(r) {
                    let color = hex_to_color32(&ann.author_color, 255);
                    let name: String = ann.author_name.chars().take(10).collect();
                    let label =
                        ui.painter()
                            .layout_no_wrap(name, egui::FontId::proportional(10.5), p.ink);
                    let padding = egui::vec2(4., 2.);
                    if let Some(tag) = super::paint::author_slot(
                        page_rect,
                        ui.clip_rect(),
                        r,
                        label.size() + padding * 2.,
                        glyphs,
                        &author_labels,
                    ) {
                        author_labels.push(tag);
                        ui.painter().rect_filled(tag, 3, p.surface_card);
                        ui.painter().line_segment(
                            [tag.left_top(), tag.left_bottom()],
                            egui::Stroke::new(2.0_f32, color),
                        );
                        ui.painter().galley(tag.min + padding, label, p.ink);
                    } else {
                        ui.painter().line_segment(
                            [r.left_top(), r.left_bottom()],
                            egui::Stroke::new(2.0_f32, color),
                        );
                        if ui.rect_contains_pointer(r) {
                            response.clone().on_hover_text(&ann.author_name);
                        }
                    }
                }
                let area = if ann.kind == "note" {
                    egui::Rect::from_center_size(r.left_top(), egui::vec2(22., 22.))
                } else {
                    r.expand(3.)
                };
                if response.clicked() && pointer.is_some_and(|point| area.contains(point)) {
                    hit = Some(ann);
                }
            }
        }
        hit
    }

    fn paint_selection_on_page(
        &self,
        ui: &egui::Ui,
        page_index: usize,
        page_rect: egui::Rect,
    ) -> Option<egui::Pos2> {
        let mut selection_anchor: Option<egui::Pos2> = None;
        if let Some(sel) = &self.selection {
            if sel.page_index == page_index {
                let sel_fill = egui::Color32::from_rgb(56, 132, 244).gamma_multiply_u8(95);
                let sel_stroke = egui::Stroke::new(
                    1.0_f32,
                    egui::Color32::from_rgb(37, 99, 235).gamma_multiply_u8(150),
                );
                for nr in &sel.rects {
                    let r = nr.screen(page_rect);
                    ui.painter()
                        .rect(r, 2.0, sel_fill, sel_stroke, egui::StrokeKind::Inside);
                    selection_anchor = Some(egui::pos2(r.left(), r.bottom() + 6.0));
                }
            }
        }
        selection_anchor
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_page_menus_and_pill(
        &mut self,
        ctx: &egui::Context,
        p: &ThemePalette,
        is_zh: bool,
        data: &ReaderContent<'_>,
        page_index: usize,
        page_rect: egui::Rect,
        response: &egui::Response,
        selection_anchor: Option<egui::Pos2>,
        pill_id: (&'static str, usize),
        show_translate_action: bool,
        action: &mut ReaderAction,
    ) {
        let prefs = data.prefs;
        // Detect if the user right-clicked directly on an existing annotation
        if response.secondary_clicked() {
            if let Some(pos) = response
                .interact_pointer_pos()
                .or_else(|| ctx.input(|i| i.pointer.latest_pos()))
            {
                if let Some(hit_ann) = hit_test_annotation(
                    data.annotations,
                    page_index,
                    self.author_filter.as_deref(),
                    page_rect,
                    pos,
                ) {
                    self.context_ann_id = Some(hit_ann.id.clone());
                    self.selected_annotation_id = Some(hit_ann.id.clone());
                } else {
                    self.context_ann_id = None;
                }
            }
        }

        let context_ann = self.context_ann_id.as_deref().and_then(|cid| {
            data.annotations
                .iter()
                .find(|a| a.id == cid && a.page_index == page_index && a.deleted_at.is_none())
                .cloned()
        });

        let mut ctx_edit_ann: Option<PdfAnnotation> = None;
        let mut ctx_delete_ann_id: Option<String> = None;
        let mut ctx_copy = false;
        let mut ctx_translate = false;
        let mut ctx_ask_ai = false;
        let mut ctx_explain = false;
        let mut ctx_apply_tool: Option<ReaderTool> = None;
        let mut ctx_note = false;
        let mut ctx_switch_tool: Option<ReaderTool> = None;
        let has_sel_text = self
            .selection
            .as_ref()
            .is_some_and(|s| s.page_index == page_index && !s.selected_text.trim().is_empty());

        response.context_menu(|ui| {
            ui.set_min_width(190.0);
            let menu_row = |ui: &mut egui::Ui, label: &str, key: &str| -> bool {
                let text = if key.trim().is_empty() {
                    label.to_owned()
                } else {
                    format!("{label}    ({key})")
                };
                ui.button(text).clicked()
            };
            if let Some(ann) = &context_ann {
                let own = ann.author_id == data.identity.user_id;
                if own && menu_row(ui, if is_zh { "编辑批注" } else { "Edit note" }, "") {
                    ctx_edit_ann = Some(ann.clone());
                    ui.close_menu();
                }
                if (own || data.can_moderate)
                    && menu_row(
                        ui,
                        if is_zh {
                            "删除批注"
                        } else {
                            "Delete annotation"
                        },
                        "Delete",
                    )
                {
                    ctx_delete_ann_id = Some(ann.id.clone());
                    ui.close_menu();
                }
                ui.separator();
            }
            if has_sel_text {
                if prefs.menu_copy
                    && menu_row(ui, if is_zh { "复制" } else { "Copy" }, &prefs.key_copy)
                {
                    ctx_copy = true;
                    ui.close_menu();
                }
                if show_translate_action
                    && prefs.menu_translate
                    && menu_row(
                        ui,
                        if is_zh { "翻译" } else { "Translate" },
                        &prefs.key_translate,
                    )
                {
                    ctx_translate = true;
                    ui.close_menu();
                }
                if prefs.menu_ask_ai
                    && menu_row(
                        ui,
                        if is_zh { "引用到 AI" } else { "Quote to AI" },
                        &prefs.key_ask_ai,
                    )
                {
                    ctx_ask_ai = true;
                    ui.close_menu();
                }
                if prefs.menu_explain
                    && menu_row(
                        ui,
                        if is_zh { "AI 解释" } else { "AI Explain" },
                        &prefs.key_explain,
                    )
                {
                    ctx_explain = true;
                    ui.close_menu();
                }
                ui.separator();
                if prefs.menu_highlight
                    && menu_row(
                        ui,
                        if is_zh { "高亮" } else { "Highlight" },
                        &prefs.key_highlight,
                    )
                {
                    ctx_apply_tool = Some(ReaderTool::Highlight);
                    ui.close_menu();
                }
                if prefs.menu_underline
                    && menu_row(
                        ui,
                        if is_zh { "下划线" } else { "Underline" },
                        &prefs.key_underline,
                    )
                {
                    ctx_apply_tool = Some(ReaderTool::Underline);
                    ui.close_menu();
                }
                if prefs.menu_strikeout
                    && menu_row(
                        ui,
                        if is_zh { "删除线" } else { "Strikeout" },
                        &prefs.key_strikeout,
                    )
                {
                    ctx_apply_tool = Some(ReaderTool::Strikeout);
                    ui.close_menu();
                }
                if prefs.menu_note
                    && menu_row(
                        ui,
                        if is_zh {
                            "便利贴批注"
                        } else {
                            "Sticky Note"
                        },
                        &prefs.key_note,
                    )
                {
                    ctx_note = true;
                    ui.close_menu();
                }
                ui.separator();
            }
            for (tool, zh, en, key) in [
                (
                    ReaderTool::Pan,
                    "浏览（划词）",
                    "Browse",
                    prefs.key_pan.as_str(),
                ),
                (
                    ReaderTool::Highlight,
                    "高亮工具",
                    "Highlight",
                    prefs.key_highlight.as_str(),
                ),
                (
                    ReaderTool::Underline,
                    "下划线工具",
                    "Underline",
                    prefs.key_underline.as_str(),
                ),
                (
                    ReaderTool::Strikeout,
                    "删除线工具",
                    "Strikeout",
                    prefs.key_strikeout.as_str(),
                ),
                (
                    ReaderTool::Area,
                    "框选工具",
                    "Area",
                    prefs.key_area.as_str(),
                ),
                (
                    ReaderTool::Note,
                    "便利贴工具",
                    "Note",
                    prefs.key_note.as_str(),
                ),
            ] {
                if menu_row(ui, if is_zh { zh } else { en }, key) {
                    ctx_switch_tool = Some(tool);
                    ui.close_menu();
                }
            }
        });

        if let Some(anchor) = selection_anchor {
            if has_sel_text {
                let screen = ctx.screen_rect();
                let pos = egui::pos2(
                    anchor.x.clamp(screen.left() + 12.0, screen.right() - 420.0),
                    anchor.y.clamp(screen.top() + 90.0, screen.bottom() - 48.0),
                );
                egui::Area::new(egui::Id::new(pill_id))
                    .order(egui::Order::Foreground)
                    .fixed_pos(pos)
                    .show(ctx, |ui| {
                        egui::Frame::NONE
                            .fill(p.surface_input)
                            .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                            .corner_radius(egui::CornerRadius::same(14))
                            .shadow(egui::epaint::Shadow {
                                offset: [0, 4],
                                blur: 12,
                                spread: 0,
                                color: egui::Color32::from_black_alpha(45),
                            })
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let pill_btn =
                                        |ui: &mut egui::Ui, label: &str, key: &str| -> bool {
                                            let mut job = egui::text::LayoutJob::default();
                                            job.append(
                                                label,
                                                0.0,
                                                egui::TextFormat::simple(
                                                    egui::FontId::proportional(12.0),
                                                    p.ink,
                                                ),
                                            );
                                            if !key.trim().is_empty() {
                                                job.append(
                                                    &format!(" {key}"),
                                                    0.0,
                                                    egui::TextFormat::simple(
                                                        egui::FontId::proportional(10.5),
                                                        p.muted_soft,
                                                    ),
                                                );
                                            }
                                            ui.add(
                                                egui::Button::new(job)
                                                    .fill(egui::Color32::TRANSPARENT)
                                                    .stroke(egui::Stroke::NONE),
                                            )
                                            .clicked()
                                        };
                                    if prefs.menu_copy
                                        && pill_btn(
                                            ui,
                                            if is_zh { "复制" } else { "Copy" },
                                            &prefs.key_copy,
                                        )
                                    {
                                        ctx_copy = true;
                                    }
                                    if show_translate_action
                                        && prefs.menu_translate
                                        && pill_btn(
                                            ui,
                                            if is_zh { "翻译" } else { "Translate" },
                                            &prefs.key_translate,
                                        )
                                    {
                                        ctx_translate = true;
                                    }
                                    if prefs.menu_ask_ai && pill_btn(ui, "AI", &prefs.key_ask_ai) {
                                        ctx_ask_ai = true;
                                    }
                                    if prefs.menu_explain
                                        && pill_btn(
                                            ui,
                                            if is_zh { "解释" } else { "Explain" },
                                            &prefs.key_explain,
                                        )
                                    {
                                        ctx_explain = true;
                                    }
                                    if prefs.menu_highlight
                                        && pill_btn(
                                            ui,
                                            if is_zh { "高亮" } else { "Highlight" },
                                            &prefs.key_highlight,
                                        )
                                    {
                                        ctx_apply_tool = Some(ReaderTool::Highlight);
                                    }
                                    if prefs.menu_underline
                                        && pill_btn(
                                            ui,
                                            if is_zh { "下划线" } else { "Underline" },
                                            &prefs.key_underline,
                                        )
                                    {
                                        ctx_apply_tool = Some(ReaderTool::Underline);
                                    }
                                    if prefs.menu_strikeout
                                        && pill_btn(
                                            ui,
                                            if is_zh { "删除线" } else { "Strike" },
                                            &prefs.key_strikeout,
                                        )
                                    {
                                        ctx_apply_tool = Some(ReaderTool::Strikeout);
                                    }
                                    if prefs.menu_note
                                        && pill_btn(
                                            ui,
                                            if is_zh { "批注" } else { "Note" },
                                            &prefs.key_note,
                                        )
                                    {
                                        ctx_note = true;
                                    }
                                });
                            });
                    });
            }
        }

        if let Some(ann) = ctx_edit_ann {
            self.selected_annotation_id = Some(ann.id.clone());
            self.edit = Some(ann);
            self.context_ann_id = None;
        }
        if let Some(del_id) = ctx_delete_ann_id {
            action.delete_annotation_id = Some(del_id);
            self.context_ann_id = None;
        }
        if ctx_copy {
            if let Some(sel) = &self.selection {
                ctx.copy_text(crate::ai::clean_pdf_text(&sel.selected_text));
            }
        }
        if ctx_translate {
            if let Some(sel) = &self.selection {
                action.ai_text = Some((crate::ai::clean_pdf_text(&sel.selected_text), true));
            }
        }
        if ctx_ask_ai {
            if let Some(sel) = self.selection.take() {
                let cleaned = crate::ai::clean_pdf_text(&sel.selected_text);
                if !cleaned.is_empty() {
                    self.ai_quote = Some((sel.page_index, cleaned));
                    self.right_tab = ReaderRightTab::AskAi;
                    self.focus_ai_input = true;
                }
            }
        }
        if ctx_explain {
            if let Some(sel) = &self.selection {
                action.explain_text(sel, !self.selection_on_translated);
            }
        }
        if let Some(tool) = ctx_apply_tool {
            if let Some(mut sel) = self.selection.take() {
                sel.kind = tool.kind_str().to_owned();
                action.new_annotation = Some(sel);
            }
        }
        if ctx_note {
            if let Some(sel) = self.selection.take() {
                if let Some(first) = sel.rects.first().copied() {
                    self.pending_note_pos = Some((sel.page_index, first));
                    self.note_draft = crate::ai::clean_pdf_text(&sel.selected_text);
                    self.focus_note_input = true;
                }
            }
        }
        if let Some(tool) = ctx_switch_tool {
            self.tool = tool;
            self.drag_start = None;
            self.drag_page = None;
            self.trans_drag_start = None;
            self.trans_drag_page = None;
        }
    }

    pub(super) fn canvas(
        &mut self,
        ctx: &egui::Context,
        p: &ThemePalette,
        is_zh: bool,
        data: &ReaderContent<'_>,
        action: &mut ReaderAction,
    ) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(p.canvas))
            .show(ctx, |ui| {
                if let Some(message) = self.engine.error.clone() {
                    ui.add_space(40.);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new(message).color(p.error).size(14.));
                        if secondary_button(
                            ui,
                            p,
                            if is_zh {
                                "使用系统默认程序打开 PDF"
                            } else {
                                "Open in external viewer"
                            },
                        )
                        .clicked()
                        {
                            action.open_external = true;
                        }
                    });
                    return;
                }
                if self.page_count == 0 {
                    ui.add_space(50.);
                    ui.vertical_centered(|ui| {
                        ui.spinner();
                        ui.weak(if is_zh {
                            "正在加载 PDF…"
                        } else {
                            "Loading PDF…"
                        });
                    });
                    return;
                }

                let split_active = self.show_bilingual_split
                    && data.prefs.translate_split != TranslateSplitLayout::SidebarOnly;
                let side_by_side =
                    split_active && data.prefs.translate_split == TranslateSplitLayout::SideBySide;
                if self.fit_width {
                    let pane_w = if side_by_side {
                        (ui.available_width() * 0.5 - 32.0).max(200.0)
                    } else {
                        (ui.available_width() - 36.0).max(240.0)
                    };
                    let fit = (pane_w / 720.).clamp(0.45, 2.5);
                    if (self.zoom - fit).abs() > 0.0005 && self.scroll_to_page.is_none() {
                        self.scroll_to_page = Some(self.current_page);
                        self.restore_offset = self.viewport_offset;
                    }
                    self.zoom = fit;
                }
                let width = 720. * self.zoom;
                let target = (width * ctx.pixels_per_point()).round().clamp(360., 3200.) as u32;
                if let Err(err) = self.engine.ensure_window(ctx, self.current_page, target) {
                    self.engine.error = Some(err);
                    return;
                }

                // Consume programmatic page jump (toolbar < >, outline, annotation Go, initial start page)
                let jump = self.scroll_to_page.take();
                let focus = self.focus_rect.take();
                let restored = self.restore_offset.take();
                if let Some(jump_page) = jump {
                    self.pinned_page = true;
                    let top = self.page_top_y(jump_page, width, ui.spacing().item_spacing.y);
                    let target_y = restored
                        .map_or(top - 6., |(_, dy)| {
                            top + dy * width * self.engine.page_aspect(jump_page)
                        })
                        .max(0.0);
                    self.sync_orig_scroll_y = Some(target_y);
                    if split_active {
                        self.sync_trans_scroll_y = Some(target_y);
                    }
                }

                if split_active {
                    match data.prefs.translate_split {
                        TranslateSplitLayout::SideBySide => {
                            let default_w = (ui.available_width() * 0.5).clamp(260.0, 680.0);
                            egui::SidePanel::right("reader_bilingual_right")
                                .resizable(true)
                                .default_width(default_w)
                                .min_width(240.0)
                                .max_width((ui.available_width() - 240.0).max(260.0))
                                .frame(
                                    egui::Frame::NONE
                                        .fill(p.canvas)
                                        .inner_margin(egui::Margin::symmetric(8, 6)),
                                )
                                .show_inside(ui, |ui| {
                                    self.bilingual_pane(ui, ctx, p, is_zh, data, action, width);
                                });
                        }
                        TranslateSplitLayout::TopBottom => {
                            let default_h = (ui.available_height() * 0.48).clamp(180.0, 480.0);
                            egui::TopBottomPanel::bottom("reader_bilingual_bottom")
                                .resizable(true)
                                .default_height(default_h)
                                .min_height(150.0)
                                .max_height((ui.available_height() - 180.0).max(180.0))
                                .frame(
                                    egui::Frame::NONE
                                        .fill(p.canvas)
                                        .inner_margin(egui::Margin::symmetric(10, 6)),
                                )
                                .show_inside(ui, |ui| {
                                    self.bilingual_pane(ui, ctx, p, is_zh, data, action, width);
                                });
                        }
                        TranslateSplitLayout::SidebarOnly => {}
                    }
                }

                // Continuous-scroll Original PDF canvas
                crate::theme::apply_reader_scroll_style(ui);
                let mut scroll = egui::ScrollArea::both()
                    .id_salt(("pdf_canvas", &self.paper_sha256, &self.group_id))
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                    );
                if let Some((dx, _)) = restored {
                    scroll = scroll.horizontal_scroll_offset((dx * width).max(0.));
                }
                if let (Some(page), Some(area)) = (jump, focus) {
                    // Center horizontally even in a zoomed or split view. Use the
                    // same vertical focus line as the continuous page tracker.
                    let top = self.page_top_y(page, width, ui.spacing().item_spacing.y);
                    let y = top + (area.y + area.h * 0.5) * width * self.engine.page_aspect(page);
                    let offset = (y - (ui.available_height() * 0.35).min(240.)).max(top - 6.);
                    self.sync_orig_scroll_y = Some(offset);
                    if split_active {
                        self.sync_trans_scroll_y = Some(offset);
                    }
                    // A line-wrapped quote may begin at the far right and end
                    // on the left. Keep both lines in frame whenever they fit.
                    let mut horizontal = area.x + area.w * 0.5;
                    if let Some(mark) = self.source.as_ref().filter(|s| s.page == page) {
                        let (left, right) = mark
                            .rects
                            .iter()
                            .fold((area.x, area.x + area.w), |(l, r), b| {
                                (l.min(b.x), r.max(b.x + b.w))
                            });
                        if (right - left) * width + 12. <= ui.available_width() {
                            horizontal = (left + right) * 0.5;
                        }
                    }
                    let x = width * horizontal - ui.available_width() * 0.5;
                    scroll = scroll.horizontal_scroll_offset(x.max(0.));
                }
                if let Some(sync_y) = self.sync_orig_scroll_y.take() {
                    scroll = scroll.vertical_scroll_offset(sync_y);
                    self.last_orig_scroll_y = sync_y;
                }
                let now = ctx.input(|i| i.time);
                let mut visible_anchor_page: Option<usize> = None;
                let mut best_dist = f32::MAX;
                let mut page_top = 0.;
                let shown = scroll.show(ui, |ui| {
                    let clip = ui.clip_rect();
                    let focus_y = clip.top() + (clip.height() * 0.35).min(240.0);
                    // Center within the scrollable page width. Centering an
                    // oversized page in a smaller viewport moves its left edge
                    // to a negative coordinate that scrolling cannot reach.
                    ui.set_min_width(width);
                    ui.vertical_centered(|ui| {
                        ui.add_space(TOP_PAD);
                        for page_idx in 0..self.page_count {
                            let page_h = width * self.engine.page_aspect(page_idx);
                            let page_size = egui::vec2(width, page_h);
                            let (page_rect, response) =
                                ui.allocate_exact_size(page_size, egui::Sense::click_and_drag());

                            // Determine active page as user scrolls continuously
                            // At low zoom several pages fit at once. A jump to the
                            // last page can be clamped by the bottom of the scroll area.
                            // Keep the explicitly chosen page until the user scrolls.
                            let dist = if self.pinned_page
                                && self.current_page == page_idx
                                && ui.is_rect_visible(page_rect)
                            {
                                -1.
                            } else if focus_y >= page_rect.top() && focus_y <= page_rect.bottom() {
                                0.0
                            } else {
                                (page_rect.center().y - focus_y).abs()
                            };
                            if dist < best_dist {
                                best_dist = dist;
                                visible_anchor_page = Some(page_idx);
                                page_top = page_rect.top() - ui.min_rect().top();
                            }

                            if ui.is_rect_visible(page_rect.expand(120.0)) {
                                ui.painter().rect_filled(
                                    page_rect,
                                    egui::CornerRadius::ZERO,
                                    egui::Color32::WHITE,
                                );
                                match self.engine.page_view(page_idx) {
                                    Ok(Some(page)) => {
                                        ui.painter().image(
                                            page.texture,
                                            page_rect,
                                            egui::Rect::from_min_max(
                                                egui::Pos2::ZERO,
                                                egui::pos2(1., 1.),
                                            ),
                                            egui::Color32::WHITE,
                                        );
                                        self.find.paint(ui, page_idx, page_rect);
                                        self.paint_source(ui, page_idx, page_rect);
                                        let pointer = response.interact_pointer_pos();
                                        if let Some(hover_pos) = response.hover_pos() {
                                            if hit_test_annotation(
                                                data.annotations,
                                                page_idx,
                                                self.author_filter.as_deref(),
                                                page_rect,
                                                hover_pos,
                                            )
                                            .is_some()
                                            {
                                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                            } else if matches!(
                                                self.tool,
                                                ReaderTool::Area | ReaderTool::Note
                                            ) {
                                                ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                                            } else {
                                                let over_text = page.glyphs.iter().any(|g| {
                                                    g.area
                                                        .screen(page_rect)
                                                        .expand(3.0)
                                                        .contains(hover_pos)
                                                });
                                                if over_text {
                                                    ctx.set_cursor_icon(egui::CursorIcon::Text);
                                                } else {
                                                    ctx.set_cursor_icon(egui::CursorIcon::Default);
                                                }
                                            }
                                        }
                                        let hit = self.paint_annotations_on_page(
                                            ui,
                                            ctx,
                                            p,
                                            page_idx,
                                            page_rect,
                                            &response,
                                            &page.glyphs,
                                            data.annotations,
                                            now,
                                            true,
                                        );
                                        let selection_anchor =
                                            self.paint_selection_on_page(ui, page_idx, page_rect);

                                        if let Some(ann) = hit {
                                            self.selected_annotation_id = Some(ann.id.clone());
                                            self.edit = Some(ann.clone());
                                        } else if self.tool == ReaderTool::Note
                                            && response.clicked()
                                        {
                                            if let Some(pos) = pointer {
                                                self.pending_note_pos = Some((
                                                    page_idx,
                                                    NormRect {
                                                        x: ((pos.x - page_rect.left())
                                                            / page_rect.width())
                                                        .clamp(0., 0.98),
                                                        y: ((pos.y - page_rect.top())
                                                            / page_rect.height())
                                                        .clamp(0., 0.98),
                                                        w: 0.02,
                                                        h: 0.02,
                                                    },
                                                ));
                                                self.note_draft.clear();
                                                self.focus_note_input = true;
                                            }
                                        } else if self.tool != ReaderTool::Note {
                                            if response.clicked() {
                                                self.selection = None;
                                                self.selected_annotation_id = None;
                                            }
                                            if response
                                                .drag_started_by(egui::PointerButton::Primary)
                                            {
                                                self.drag_start = ui
                                                    .input(|i| i.pointer.press_origin())
                                                    .or(pointer);
                                                self.drag_page = Some(page_idx);
                                            }
                                            if self.drag_page == Some(page_idx) {
                                                if let (Some(start), Some(end)) =
                                                    (self.drag_start, pointer)
                                                {
                                                    let is_text_sel = matches!(
                                                        self.tool,
                                                        ReaderTool::Pan | ReaderTool::Select
                                                    );
                                                    if is_text_sel {
                                                        if let Some((rects, _)) =
                                                            geometry::selection(
                                                                page_rect,
                                                                start,
                                                                end,
                                                                &page.glyphs,
                                                                false,
                                                            )
                                                        {
                                                            let sel_fill = egui::Color32::from_rgb(
                                                                56, 132, 244,
                                                            )
                                                            .gamma_multiply_u8(95);
                                                            let sel_stroke = egui::Stroke::new(
                                                                1.0_f32,
                                                                egui::Color32::from_rgb(
                                                                    37, 99, 235,
                                                                )
                                                                .gamma_multiply_u8(150),
                                                            );
                                                            for nr in &rects {
                                                                ui.painter().rect(
                                                                    nr.screen(page_rect),
                                                                    2.0,
                                                                    sel_fill,
                                                                    sel_stroke,
                                                                    egui::StrokeKind::Inside,
                                                                );
                                                            }
                                                        }
                                                    } else {
                                                        let preview =
                                                            egui::Rect::from_two_pos(start, end)
                                                                .intersect(page_rect);
                                                        ui.painter().rect(
                                                            preview,
                                                            2,
                                                            hex_to_color32(&self.active_color, 80),
                                                            egui::Stroke::new(1.2_f32, p.primary),
                                                            egui::StrokeKind::Inside,
                                                        );
                                                    }
                                                }
                                                if response
                                                    .drag_stopped_by(egui::PointerButton::Primary)
                                                {
                                                    self.drag_page = None;
                                                    if let (Some(start), Some(end)) = (
                                                        self.drag_start.take(),
                                                        pointer.or_else(|| {
                                                            ui.input(|i| i.pointer.latest_pos())
                                                        }),
                                                    ) {
                                                        if let Some((rects, text)) =
                                                            geometry::selection(
                                                                page_rect,
                                                                start,
                                                                end,
                                                                &page.glyphs,
                                                                self.tool == ReaderTool::Area,
                                                            )
                                                        {
                                                            let kind =
                                                                if self.tool == ReaderTool::Pan {
                                                                    "select"
                                                                } else {
                                                                    self.tool.kind_str()
                                                                };
                                                            let ann = self.annotation_on_page(
                                                                data.identity,
                                                                page_idx,
                                                                kind,
                                                                rects,
                                                                text,
                                                            );
                                                            if matches!(
                                                                self.tool,
                                                                ReaderTool::Pan
                                                                    | ReaderTool::Select
                                                            ) {
                                                                self.selection = Some(ann);
                                                                self.selection_on_translated =
                                                                    false;
                                                            } else {
                                                                action.new_annotation = Some(ann);
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }

                                        self.handle_page_menus_and_pill(
                                            ctx,
                                            p,
                                            is_zh,
                                            data,
                                            page_idx,
                                            page_rect,
                                            &response,
                                            if !self.selection_on_translated {
                                                selection_anchor
                                            } else {
                                                None
                                            },
                                            ("reader_selection_pill", page_idx),
                                            true,
                                            action,
                                        );
                                    }
                                    Ok(None) => {
                                        ui.painter().text(
                                            page_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            if is_zh {
                                                format!("正在渲染第 {} 页…", page_idx + 1)
                                            } else {
                                                format!("Rendering page {}…", page_idx + 1)
                                            },
                                            egui::FontId::proportional(13.0),
                                            p.muted_soft,
                                        );
                                    }
                                    Err(err) => {
                                        ui.painter().text(
                                            page_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            err,
                                            egui::FontId::proportional(13.0),
                                            p.error,
                                        );
                                    }
                                }
                                ui.painter().rect_stroke(
                                    page_rect,
                                    egui::CornerRadius::ZERO,
                                    egui::Stroke::new(1_f32, p.hairline),
                                    egui::StrokeKind::Outside,
                                );
                            }
                            ui.add_space(PAGE_GAP);
                        }
                    });
                });

                if jump.is_none() && (shown.state.offset.y - self.last_orig_scroll_y).abs() > 1.0 {
                    self.pinned_page = false;
                }
                // Update current_page continuously as user scrolls
                if let Some(p_idx) = visible_anchor_page {
                    let page_height = width * self.engine.page_aspect(p_idx);
                    self.viewport_offset = Some((
                        (shown.state.offset.x / width).clamp(0., 1.),
                        ((shown.state.offset.y - page_top) / page_height).clamp(-1., 1.),
                    ));
                    if p_idx != self.current_page {
                        self.current_page = p_idx;
                        if !ctx.wants_keyboard_input() {
                            self.page_jump_input = (p_idx + 1).to_string();
                        }
                    }
                }

                // Smooth two-way scroll sync: Original -> Translated
                if (shown.state.offset.y - self.last_orig_scroll_y).abs() > 1.0 {
                    self.last_orig_scroll_y = shown.state.offset.y;
                    if split_active {
                        self.sync_trans_scroll_y = Some(shown.state.offset.y);
                    }
                }

                // Pinch / Ctrl+Wheel zoom on Original pane
                if ui.rect_contains_pointer(shown.inner_rect) {
                    let zoom = ctx.input(|i| i.zoom_delta());
                    if (zoom - 1.).abs() > 0.001 {
                        self.adjust_zoom((zoom - 1.) * self.zoom);
                    }
                }
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn bilingual_pane(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        p: &ThemePalette,
        is_zh: bool,
        data: &ReaderContent<'_>,
        action: &mut ReaderAction,
        width: f32,
    ) {
        let current_translated = data
            .page_translations
            .and_then(|m| m.get(&self.current_page));
        let translated_count = data.page_translations.map_or(0, |m| m.len());
        let engine_label = match data.prefs.translate_engine {
            TranslateEngine::Google => "Google",
            TranslateEngine::Ai => "AI",
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(if is_zh {
                    format!("第 {} 页译文", self.current_page + 1)
                } else {
                    format!("Page {} Translation", self.current_page + 1)
                })
                .size(13.0)
                .strong()
                .color(p.ink),
            );
            ui.label(
                egui::RichText::new(format!(
                    "· {engine_label} ({translated_count}/{})",
                    self.page_count
                ))
                .size(11.5)
                .color(p.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("×").on_hover_text("收起双语对照").clicked() {
                    self.show_bilingual_split = false;
                }
                let next_layout = if data.prefs.translate_split == TranslateSplitLayout::SideBySide
                {
                    TranslateSplitLayout::TopBottom
                } else {
                    TranslateSplitLayout::SideBySide
                };
                if ui
                    .small_button(if next_layout == TranslateSplitLayout::TopBottom {
                        if is_zh {
                            "切换上下"
                        } else {
                            "T/B"
                        }
                    } else if is_zh {
                        "切换左右"
                    } else {
                        "L/R"
                    })
                    .clicked()
                {
                    action.set_translate_split = Some(next_layout);
                }
                if let Some(tp) = current_translated {
                    if ui
                        .small_button(if is_zh { "复制" } else { "Copy" })
                        .clicked()
                    {
                        ctx.copy_text(tp.plain_text.clone());
                    }
                }
                if ui
                    .selectable_label(
                        self.bilingual_plain_mode,
                        if is_zh { "纯文本" } else { "Plain" },
                    )
                    .on_hover_text(if is_zh {
                        "在原版 PDF 排版视图与纯文本视图间切换"
                    } else {
                        "Switch between layout-preserving PDF view and plain text"
                    })
                    .clicked()
                {
                    self.bilingual_plain_mode = !self.bilingual_plain_mode;
                }
            });
        });
        ui.separator();

        // Optional plain-text mode for current page
        if self.bilingual_plain_mode {
            if let Some(tp) = current_translated {
                egui::ScrollArea::vertical()
                    .id_salt((
                        "bilingual_plain_scroll",
                        &self.paper_sha256,
                        self.current_page,
                    ))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_space(6.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&tp.plain_text).size(13.5).color(p.ink),
                            )
                            .wrap()
                            .selectable(true),
                        );
                    });
            } else {
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(if is_zh {
                            format!("第 {} 页尚未翻译。", self.current_page + 1)
                        } else {
                            format!("Page {} not translated yet.", self.current_page + 1)
                        })
                        .size(12.5)
                        .color(p.muted),
                    );
                    ui.add_space(8.0);
                    if primary_button_state(
                        ui,
                        p,
                        if is_zh {
                            "翻译当前页"
                        } else {
                            "Translate page"
                        },
                        !data.translate_busy,
                        None,
                        None,
                    )
                    .clicked()
                    {
                        action.translate_current_page = true;
                    }
                });
            }
            return;
        }

        // Continuous-scroll Layout-Preserving Translated PDF canvas (pixel-locked to Original!)
        crate::theme::apply_reader_scroll_style(ui);
        let mut scroll = egui::ScrollArea::both()
            .id_salt(("pdf_bilingual_canvas", &self.paper_sha256))
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
        if let Some(sync_y) = self.sync_trans_scroll_y.take() {
            scroll = scroll.vertical_scroll_offset(sync_y);
            self.last_trans_scroll_y = sync_y;
        }
        let now = ctx.input(|i| i.time);
        let shown = scroll.show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(TOP_PAD);
                for page_idx in 0..self.page_count {
                    let page_h = width * self.engine.page_aspect(page_idx);
                    let page_size = egui::vec2(width, page_h);
                    let (page_rect, response) =
                        ui.allocate_exact_size(page_size, egui::Sense::click_and_drag());

                    if ui.is_rect_visible(page_rect.expand(120.0)) {
                        ui.painter().rect_filled(
                            page_rect,
                            egui::CornerRadius::ZERO,
                            egui::Color32::WHITE,
                        );
                        let tp = data.page_translations.and_then(|m| m.get(&page_idx));
                        if let Ok(Some(page)) = self.engine.page_view(page_idx) {
                            // 1. Original PDF image preserves figures, charts, logos, formulas & page margins
                            ui.painter().image(
                                page.texture,
                                page_rect,
                                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                                egui::Color32::WHITE,
                            );
                            if let Some(tp) = tp {
                                // 2. Overlay layout-preserving translated blocks
                                for block in &tp.blocks {
                                    paint_translated_block(ui.painter(), block, page_rect);
                                }
                            } else {
                                // Soft paper veil + quick translate banner for untranslated pages
                                ui.painter().rect_filled(
                                    page_rect,
                                    egui::CornerRadius::ZERO,
                                    egui::Color32::from_rgba_unmultiplied(250, 249, 245, 190),
                                );
                                let banner_rect = egui::Rect::from_center_size(
                                    egui::pos2(page_rect.center().x, page_rect.top() + 54.0),
                                    egui::vec2(
                                        (page_rect.width() - 36.0).clamp(200.0, 320.0),
                                        44.0,
                                    ),
                                );
                                ui.painter().rect(
                                    banner_rect,
                                    egui::CornerRadius::same(10),
                                    p.surface_input,
                                    egui::Stroke::new(1.0_f32, p.hairline),
                                    egui::StrokeKind::Inside,
                                );
                                ui.scope_builder(
                                    egui::UiBuilder::new()
                                        .max_rect(banner_rect.shrink2(egui::vec2(10.0, 6.0)))
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                    |ui| {
                                        if data.translate_busy {
                                            ui.spinner();
                                            ui.label(
                                                egui::RichText::new(
                                                    data.translate_status
                                                        .as_deref()
                                                        .unwrap_or("正在翻译…"),
                                                )
                                                .size(12.0)
                                                .color(p.muted),
                                            );
                                        } else {
                                            ui.label(
                                                egui::RichText::new(if is_zh {
                                                    format!("第 {} 页未翻译", page_idx + 1)
                                                } else {
                                                    format!("Page {} untranslated", page_idx + 1)
                                                })
                                                .size(12.0)
                                                .color(p.muted),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .small_button(if is_zh {
                                                            "翻译此页"
                                                        } else {
                                                            "Translate"
                                                        })
                                                        .clicked()
                                                    {
                                                        action.translate_page = Some(page_idx);
                                                    }
                                                },
                                            );
                                        }
                                    },
                                );
                            }

                            // 3. Synchronized annotations on translated page
                            let pointer = response.interact_pointer_pos();
                            if let Some(hover_pos) = response.hover_pos() {
                                if hit_test_annotation(
                                    data.annotations,
                                    page_idx,
                                    self.author_filter.as_deref(),
                                    page_rect,
                                    hover_pos,
                                )
                                .is_some()
                                {
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                } else if matches!(self.tool, ReaderTool::Area | ReaderTool::Note) {
                                    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                                } else if let Some(tp_ref) = tp {
                                    let over_block = tp_ref.blocks.iter().any(|b| {
                                        b.rect.screen(page_rect).expand(2.0).contains(hover_pos)
                                    });
                                    if over_block {
                                        ctx.set_cursor_icon(egui::CursorIcon::Text);
                                    } else {
                                        ctx.set_cursor_icon(egui::CursorIcon::Default);
                                    }
                                } else {
                                    ctx.set_cursor_icon(egui::CursorIcon::Default);
                                }
                            }
                            let hit = self.paint_annotations_on_page(
                                ui,
                                ctx,
                                p,
                                page_idx,
                                page_rect,
                                &response,
                                &page.glyphs,
                                data.annotations,
                                now,
                                false,
                            );
                            let trans_sel_anchor = if self.trans_drag_start.is_none() {
                                self.paint_selection_on_page(ui, page_idx, page_rect)
                            } else {
                                None
                            };

                            // 4. Full annotation & selection interactions on translated page
                            if let Some(ann) = hit {
                                self.selected_annotation_id = Some(ann.id.clone());
                                self.edit = Some(ann.clone());
                            } else if self.tool == ReaderTool::Note && response.clicked() {
                                if let Some(pos) = pointer {
                                    self.pending_note_pos = Some((
                                        page_idx,
                                        NormRect {
                                            x: ((pos.x - page_rect.left()) / page_rect.width())
                                                .clamp(0., 0.98),
                                            y: ((pos.y - page_rect.top()) / page_rect.height())
                                                .clamp(0., 0.98),
                                            w: 0.02,
                                            h: 0.02,
                                        },
                                    ));
                                    self.note_draft.clear();
                                    self.focus_note_input = true;
                                }
                            } else if self.tool != ReaderTool::Note {
                                if response.clicked() {
                                    self.selection = None;
                                    self.selected_annotation_id = None;
                                }
                                if response.drag_started_by(egui::PointerButton::Primary) {
                                    self.trans_drag_start =
                                        ui.input(|i| i.pointer.press_origin()).or(pointer);
                                    self.trans_drag_page = Some(page_idx);
                                }
                                if self.trans_drag_page == Some(page_idx) {
                                    if let (Some(start), Some(end)) =
                                        (self.trans_drag_start, pointer)
                                    {
                                        let preview = egui::Rect::from_two_pos(start, end)
                                            .intersect(page_rect);
                                        let is_text_sel = matches!(
                                            self.tool,
                                            ReaderTool::Pan | ReaderTool::Select
                                        );
                                        if is_text_sel {
                                            ui.painter().rect(
                                                preview,
                                                2.0,
                                                egui::Color32::from_rgb(56, 132, 244)
                                                    .gamma_multiply_u8(95),
                                                egui::Stroke::new(
                                                    1.0_f32,
                                                    egui::Color32::from_rgb(37, 99, 235)
                                                        .gamma_multiply_u8(150),
                                                ),
                                                egui::StrokeKind::Inside,
                                            );
                                        } else {
                                            ui.painter().rect(
                                                preview,
                                                2.0,
                                                hex_to_color32(&self.active_color, 80),
                                                egui::Stroke::new(1.2_f32, p.primary),
                                                egui::StrokeKind::Inside,
                                            );
                                        }
                                    }
                                    if response.drag_stopped_by(egui::PointerButton::Primary) {
                                        self.trans_drag_page = None;
                                        if let (Some(start), Some(end)) = (
                                            self.trans_drag_start.take(),
                                            pointer
                                                .or_else(|| ui.input(|i| i.pointer.latest_pos())),
                                        ) {
                                            let bounds = egui::Rect::from_two_pos(start, end);
                                            let empty_blocks: &[TranslatedBlock] = &[];
                                            let blocks =
                                                tp.map_or(empty_blocks, |t| t.blocks.as_slice());
                                            if let Some((rects, text)) =
                                                translated_selection_in_rect(
                                                    bounds, page_rect, blocks,
                                                )
                                            {
                                                let kind = if self.tool == ReaderTool::Pan {
                                                    "select"
                                                } else {
                                                    self.tool.kind_str()
                                                };
                                                let ann = self.annotation_on_page(
                                                    data.identity,
                                                    page_idx,
                                                    kind,
                                                    rects,
                                                    text,
                                                );
                                                if matches!(
                                                    self.tool,
                                                    ReaderTool::Pan | ReaderTool::Select
                                                ) {
                                                    self.selection = Some(ann);
                                                    self.selection_on_translated = true;
                                                } else {
                                                    action.new_annotation = Some(ann);
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            self.handle_page_menus_and_pill(
                                ctx,
                                p,
                                is_zh,
                                data,
                                page_idx,
                                page_rect,
                                &response,
                                if self.selection_on_translated {
                                    trans_sel_anchor
                                } else {
                                    None
                                },
                                ("reader_trans_selection_pill", page_idx),
                                false,
                                action,
                            );
                        } else {
                            ui.painter().text(
                                page_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                if is_zh {
                                    format!("正在渲染第 {} 页…", page_idx + 1)
                                } else {
                                    format!("Rendering page {}…", page_idx + 1)
                                },
                                egui::FontId::proportional(13.0),
                                p.muted_soft,
                            );
                        }
                        ui.painter().rect_stroke(
                            page_rect,
                            egui::CornerRadius::ZERO,
                            egui::Stroke::new(1_f32, p.hairline),
                            egui::StrokeKind::Outside,
                        );
                    }
                    ui.add_space(PAGE_GAP);
                }
            });
        });

        // Two-way continuous scroll sync: Translated -> Original
        if (shown.state.offset.y - self.last_trans_scroll_y).abs() > 1.0 {
            self.last_trans_scroll_y = shown.state.offset.y;
            self.sync_orig_scroll_y = Some(shown.state.offset.y);
        }

        // Pinch / Ctrl+Wheel zoom on Translated side zooms both sides together!
        if ui.rect_contains_pointer(shown.inner_rect) {
            let zoom = ctx.input(|i| i.zoom_delta());
            if (zoom - 1.).abs() > 0.001 {
                self.adjust_zoom((zoom - 1.) * self.zoom);
            }
        }
    }
}

impl ReaderState {
    pub(crate) fn reanchor_page(&mut self) {
        self.scroll_to_page = Some(self.current_page);
    }
    pub(crate) fn prepare_comparison(&mut self) {
        self.show_outline = false;
        self.show_bilingual_split = false;
        self.fit_width = true;
        self.scroll_to_page = Some(self.current_page);
    }
}

impl Reference<'_> {
    pub(super) fn show(
        self,
        ctx: &egui::Context,
        p: &ThemePalette,
        zh: bool,
        action: &mut ReaderAction,
    ) {
        let width = ctx.available_rect().width();
        let doc = self.view;
        doc.engine.poll(ctx);
        if doc.page_count == 0 && doc.engine.count > 0 {
            doc.page_count = doc.engine.count;
            doc.go_to(doc.current_page, None);
        }
        let original = doc.current_page;
        egui::SidePanel::right("comparison_pane")
            .resizable(true)
            .default_width(width * 0.5)
            .width_range(width * 0.28..=width * 0.72)
            .frame(egui::Frame::NONE.fill(p.canvas).inner_margin(6))
            .show(ctx, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(&doc.paper_title).strong()).truncate())
                    .on_hover_text(&doc.paper_title);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    ui.spacing_mut().button_padding.x = 6.;
                    if ui.button(if zh { "交换" } else { "Swap" }).clicked() {
                        action.switch_tab = Some(self.tab);
                    }
                    if ui
                        .button(if zh { "退出分屏" } else { "End split" })
                        .clicked()
                    {
                        action.end_split = true;
                    }
                    if doc.page_count > 0 {
                        let mut page = doc.current_page + 1;
                        if ui
                            .add(egui::DragValue::new(&mut page).range(1..=doc.page_count))
                            .changed()
                        {
                            doc.go_to(page - 1, None);
                        }
                        ui.label(format!("/ {}", doc.page_count));
                    }
                    if ui.button("−").clicked() {
                        doc.adjust_zoom(-0.1);
                    }
                    if ui.button("+").clicked() {
                        doc.adjust_zoom(0.1);
                    }
                    if ui.button(if zh { "适宽" } else { "Fit" }).clicked() {
                        doc.fit_width = true;
                    }
                });
                ui.separator();
                if let Some(e) = &doc.engine.error {
                    ui.colored_label(p.error, e);
                    return;
                }
                if doc.page_count == 0 {
                    ui.spinner();
                    return;
                }
                if doc.fit_width {
                    let zoom = ((ui.available_width() - 24.) / 720.).clamp(0.3, 2.5);
                    if (doc.zoom - zoom).abs() > 0.001 {
                        doc.scroll_to_page = Some(doc.current_page);
                    }
                    doc.zoom = zoom;
                }
                let w = 720. * doc.zoom;
                let target = (w * ctx.pixels_per_point()).round().clamp(360., 3200.) as u32;
                if let Err(e) = doc.engine.ensure_window(ctx, doc.current_page, target) {
                    ui.colored_label(p.error, e);
                    return;
                }
                crate::theme::apply_reader_scroll_style(ui);
                let mut area = egui::ScrollArea::both()
                    .id_salt(("reference_pdf", &doc.paper_sha256))
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                    );
                if let Some(page) = doc.scroll_to_page.take() {
                    doc.sync_orig_scroll_y = Some((doc.page_top_y(page, w, 0.) - 6.).max(0.));
                }
                if let Some(y) = doc.sync_orig_scroll_y.take() {
                    area = area.vertical_scroll_offset(y);
                }
                let now = ctx.input(|i| i.time);
                let shown = area.show(ui, |ui| {
                    let clip = ui.clip_rect();
                    let focus = clip.top() + (clip.height() * 0.35).min(240.);
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        ui.add_space(TOP_PAD);
                        for page in 0..doc.page_count {
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(w, w * doc.engine.page_aspect(page)),
                                egui::Sense::hover(),
                            );
                            if rect.top() <= focus {
                                doc.current_page = page;
                            }
                            if ui.is_rect_visible(rect) {
                                ui.painter().rect_filled(rect, 0., egui::Color32::WHITE);
                                match doc.engine.page_view(page) {
                                    Ok(Some(image)) => {
                                        ui.painter().image(
                                            image.texture,
                                            rect,
                                            egui::Rect::from_min_max(
                                                egui::Pos2::ZERO,
                                                egui::pos2(1., 1.),
                                            ),
                                            egui::Color32::WHITE,
                                        );
                                        doc.paint_annotations_on_page(
                                            ui,
                                            ctx,
                                            p,
                                            page,
                                            rect,
                                            &resp,
                                            &image.glyphs,
                                            self.annotations,
                                            now,
                                            false,
                                        );
                                    }
                                    Ok(None) => {
                                        ctx.request_repaint_after(Duration::from_millis(30))
                                    }
                                    Err(e) => {
                                        doc.engine.error = Some(e);
                                        break;
                                    }
                                }
                            }
                            ui.add_space(PAGE_GAP);
                        }
                    });
                });
                doc.last_orig_scroll_y = shown.state.offset.y;
                if ui.rect_contains_pointer(shown.inner_rect) {
                    let delta = ctx.input(|i| i.zoom_delta());
                    if (delta - 1.).abs() > 0.001 {
                        doc.adjust_zoom((delta - 1.) * doc.zoom);
                    }
                }
            });
        if doc.current_page != original {
            doc.page_jump_input = (doc.current_page + 1).to_string();
            action.reference_page = self.personal_id.map(|id| (id, doc.current_page));
            ctx.request_repaint();
        }
    }
}
