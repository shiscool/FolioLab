//! Shared answer renderer used by library chat, PDF chat and saved history.
//! Only offsets emitted by the grounding stage are interactive. Plain text,
//! user messages and legacy history are never converted into arbitrary links.
use super::{Citation, Link, Trace};
use crate::theme::ThemePalette;
use eframe::egui;

fn badge(ui: &mut egui::Ui, p: &ThemePalette, zh: bool, citation: &Citation) -> bool {
    let page = citation.target.page + 1;
    let label = citation.target.label();
    let text = egui::RichText::new(label)
        .size(12.5)
        .strong()
        .underline()
        .color(p.primary_active);
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    ui.add(egui::Link::new(galley))
        .on_hover_text(if zh {
            format!("打开 PDF 第 {page} 页并高亮对应原文")
        } else {
            format!("Open PDF page {page} and highlight this passage")
        })
        .clicked()
}

fn link(trace: &Trace, citation: &Citation) -> Link {
    Link {
        file_hash: trace.file_hash.clone(),
        target: citation.target.clone(),
    }
}

fn coverage(ui: &mut egui::Ui, p: &ThemePalette, zh: bool, t: &Trace) {
    let caption = if t.readable == 0 {
        if zh {
            "PDF 无可读文字 · 扫描件需先做 OCR".to_owned()
        } else {
            "No PDF text · Scans need OCR".into()
        }
    } else if zh {
        format!(
            "已提取 {}/{} 页 · 模型收到 {}/{} 段",
            t.readable, t.pages, t.sent, t.passages
        )
    } else {
        format!(
            "Text on {}/{} pages · {}/{} passages sent",
            t.readable, t.pages, t.sent, t.passages
        )
    };
    let mut detail = if zh {
        format!("最终回答使用 {} 段原文。{} 页未能读取。页码按 PDF 文件顺序计数。跳转可核对出处，仍需自行判断原文是否支持结论。",t.selected,t.failed)
    } else {
        format!("{} source passages in the final prompt. {} unreadable pages. Numbers follow PDF file order. Check whether the highlighted text supports the claim.",t.selected,t.failed)
    };
    if t.batches > 0 {
        detail.push_str(&if zh {
            format!(
                "\n全文分 {} 个部分筛选，其中 {} 个部分未得到有效段号，改用均匀抽样。",
                t.batches, t.fallback_batches
            )
        } else {
            format!(
                "\n{} text parts scanned, {} sampled because no valid IDs were returned.",
                t.batches, t.fallback_batches
            )
        });
    }
    ui.add_space(3.);
    ui.add(
        egui::Label::new(egui::RichText::new(caption).size(11.).color(
            if t.readable < t.pages || t.fallback_batches > 0 {
                p.warning
            } else {
                p.muted
            },
        ))
        .wrap(),
    )
    .on_hover_text(detail);
    if t.readable > 0 && (t.links.is_empty() || t.invalid > 0 || t.fallback_batches > 0) {
        let note = if t.links.is_empty() {
            if zh {
                "未找到能核对的原文引用"
            } else {
                "No verifiable source was returned"
            }
        } else if t.invalid > 0 {
            if zh {
                "部分引用无法核对，已禁用跳转"
            } else {
                "Unverified references cannot be opened"
            }
        } else if zh {
            "部分片段采用抽样段落"
        } else {
            "Some parts used sampled passages"
        };
        ui.label(egui::RichText::new(note).size(11.5).color(p.warning));
    }
}

pub(crate) fn answer(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    zh: bool,
    text: &str,
    trace: Option<&Trace>,
    size: f32,
) -> Option<Link> {
    let mut picked = None;
    let plain = |ui: &mut egui::Ui, content: &str| {
        if !content.is_empty() {
            ui.add(
                egui::Label::new(egui::RichText::new(content).size(size).color(p.ink))
                    .wrap()
                    .selectable(true),
            );
        }
    };
    let Some(trace) = trace.filter(|t| t.validate(text)) else {
        plain(ui, text);
        return None;
    };
    if trace.links.is_empty() {
        plain(ui, text);
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(1., 2.);
            ui.visuals_mut().hyperlink_color = p.primary_active;
            let mut at = 0;
            for citation in &trace.links {
                plain(ui, &text[at..citation.start]);
                if badge(ui, p, zh, citation) {
                    picked = Some(link(trace, citation));
                }
                at = citation.end;
            }
            plain(ui, &text[at..]);
        });
    }
    coverage(ui, p, zh, trace);
    picked
}

/// Use the existing editor's glyphs and its own click response. No overlapping
/// widget should steal a drag, a caret move or a paste from the notes editor.
pub(crate) fn inline_notes(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    zh: bool,
    out: &egui::text_edit::TextEditOutput,
    marks: &[(std::ops::Range<usize>, Link)],
) -> Option<Link> {
    if marks.is_empty() {
        return None;
    }
    let clip = out.text_clip_rect.intersect(ui.clip_rect());
    let pointer = out.response.hover_pos();
    let mut offset = 0;
    let mut hit = None;
    for row in &out.galley.rows {
        let end = offset + row.glyphs.len();
        if row
            .rect
            .translate(out.galley_pos.to_vec2())
            .intersects(clip)
        {
            for (span, link) in marks {
                let lo = span.start.max(offset);
                let hi = span.end.min(end);
                if lo >= hi {
                    continue;
                }
                let rect = row.glyphs[lo - offset]
                    .logical_rect()
                    .union(row.glyphs[hi - offset - 1].logical_rect())
                    .translate(out.galley_pos.to_vec2());
                if !rect.intersects(clip) {
                    continue;
                }
                let hovered = pointer.is_some_and(|pos| clip.contains(pos) && rect.contains(pos));
                let stroke =
                    egui::Stroke::new(if hovered { 1.8_f32 } else { 1.0_f32 }, p.primary_active);
                ui.painter()
                    .with_clip_rect(clip)
                    .hline(rect.x_range(), rect.bottom() - 1., stroke);
                if hovered {
                    hit = Some(link);
                }
            }
        }
        offset += row.char_count_including_newline();
    }
    let link = hit?;
    out.response
        .clone()
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if zh {
            "打开 PDF 并高亮原文"
        } else {
            "Open and highlight the source in the PDF"
        });
    if out.response.clicked_by(egui::PointerButton::Primary)
        && !out.response.changed()
        && !ui.input(|i| i.modifiers.any())
    {
        out.response.surrender_focus();
        return Some(link.clone());
    }
    None
}

/// Keep the original multiline notes editor intact. Its adjacent page buttons
/// are available only while the generated summary still exists unmodified.
pub(crate) fn notes(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    zh: bool,
    traces: &[Trace],
) -> Option<Link> {
    let mut picked = None;
    for t in traces.iter().rev() {
        if !t.links.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(5., 3.);
                ui.visuals_mut().hyperlink_color = p.primary_active;
                ui.label(
                    egui::RichText::new(if zh { "总结原文" } else { "Sources" })
                        .color(p.muted)
                        .size(11.5),
                );
                let mut visible = std::collections::HashSet::new();
                for citation in &t.links {
                    if visible.insert((
                        citation.target.page,
                        citation.target.first,
                        citation.target.end,
                    )) && badge(ui, p, zh, citation)
                    {
                        picked = Some(link(t, citation));
                    }
                }
            });
        }
        coverage(ui, p, zh, t);
    }
    picked
}
