use super::*;
use crate::evidence::Highlight;

impl ReaderAction {
    // An explanation is explicitly about the selected region, so it can link
    // to that exact selection without asking the model to reproduce it.
    pub(super) fn explain_text(&mut self, ann: &PdfAnnotation, on_original: bool) {
        let text = crate::ai::clean_pdf_text(&ann.selected_text);
        if on_original && !ann.rects.is_empty() && ann.rects.iter().all(NormRect::valid) {
            self.explained = Some(Highlight {
                page: ann.page_index,
                rects: ann.rects.clone(),
                excerpt: text.clone(),
            });
        }
        self.ai_text = Some((text, false));
    }
}

impl ReaderState {
    pub(crate) fn show_source(&mut self, source: Highlight) {
        // Search keeps its last phrase but a running search cannot steal a
        // later citation jump. This overlay never enters annotation actions.
        if self.find.open {
            self.find.stop();
        }
        self.go_to(source.page, None);
        self.focus_rect = source.rects.first().copied();
        self.source = Some(source);
    }

    pub(super) fn source_strip(&mut self, ctx: &egui::Context, p: &ThemePalette, zh: bool) {
        let Some(mark) = &self.source else { return };
        let mut jump = false;
        let mut clear = false;
        egui::TopBottomPanel::top("reader-source")
            .frame(
                egui::Frame::NONE
                    .fill(p.sidebar)
                    .inner_margin(egui::Margin::symmetric(14, 5)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let label = if zh {
                        format!("引用原文 · 第 {} 页", mark.page + 1)
                    } else {
                        format!("Source · p.{}", mark.page + 1)
                    };
                    ui.label(
                        egui::RichText::new(label)
                            .strong()
                            .size(12.5)
                            .color(p.primary_active),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        clear = ui.button("×").on_hover_text("Esc").clicked();
                        if secondary_button(ui, p, if zh { "复制原文" } else { "Copy text" })
                            .clicked()
                        {
                            ctx.copy_text(mark.excerpt.clone());
                        }
                        jump = secondary_button(ui, p, if zh { "重新定位" } else { "Locate" })
                            .clicked();
                        ui.separator();
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(mark.excerpt.replace(['\r', '\n'], " "))
                                        .size(12.)
                                        .color(p.body),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&mark.excerpt);
                        });
                    });
                });
            });
        if clear {
            self.source = None;
        } else if jump {
            if let Some(source) = self.source.take() {
                self.show_source(source);
            }
        }
    }

    pub(super) fn paint_source(&self, ui: &egui::Ui, page: usize, bounds: egui::Rect) {
        let Some(mark) = self.source.as_ref().filter(|s| s.page == page) else {
            return;
        };
        let painter = ui
            .painter()
            .with_clip_rect(bounds.intersect(ui.clip_rect()));
        let line = egui::Stroke::new(1.15_f32, egui::Color32::from_rgb(29, 126, 117));
        for area in &mark.rects {
            let rect = area.screen(bounds).expand2(egui::vec2(1.2, 0.6));
            if ui.is_rect_visible(rect) {
                painter.rect_filled(rect, 2, hex_to_color32("#69D7C0", 82));
                painter.rect_stroke(rect, 2, line, egui::StrokeKind::Outside);
            }
        }
    }
}
