//! Text extraction runs exclusively on the PDFium worker. Each search owns a
//! channel and a weak cancellation token, so typing over a query retires it.
use crate::models::NormRect;
use eframe::egui::{pos2, vec2, Pos2, Rect};
use pdfium_render::prelude::*;
use std::sync::{mpsc, Arc, Weak};

pub(in crate::reader) struct Hit {
    pub page: usize,
    pub rects: Vec<NormRect>,
}

pub(in crate::reader) struct PageResult {
    pub hits: Vec<Hit>,
    pub has_text: bool,
    pub failed: bool,
}

pub(in crate::reader) struct Results {
    pub rx: mpsc::Receiver<PageResult>,
    _alive: Arc<()>,
}

pub(in crate::reader) struct Scan {
    needle: String,
    next_page: usize,
    tx: mpsc::Sender<PageResult>,
    alive: Weak<()>,
}

impl Scan {
    pub fn new(query: &str) -> (Self, Results) {
        let (tx, rx) = mpsc::channel();
        let alive = Arc::new(());
        let needle = IndexedText::new(query.chars()).text;
        (
            Self {
                needle,
                next_page: 0,
                tx,
                alive: Arc::downgrade(&alive),
            },
            Results { rx, _alive: alive },
        )
    }

    /// Return to the dispatcher after every page. Rendering, opens and closes
    /// have priority over continuing a long search.
    pub fn step(&mut self, doc: &PdfDocument<'_>) -> bool {
        let page = self.next_page;
        if self.alive.strong_count() == 0 || page >= doc.pages().len() as usize {
            return false;
        }
        let batch = self.scan_page(doc, page).unwrap_or_else(|| PageResult {
            hits: vec![],
            has_text: false,
            failed: true,
        });
        self.next_page += 1;
        self.tx.send(batch).is_ok() && self.next_page < doc.pages().len() as usize
    }

    fn scan_page(&self, doc: &PdfDocument<'_>, index: usize) -> Option<PageResult> {
        let page = doc.pages().get(index as u16).ok()?;
        let text = page.text().ok()?;
        let chars = text.chars();
        // Keep a slot for missing Unicode mappings so later indices stay exact.
        let indexed = IndexedText::new(chars.iter().map(|c| c.unicode_char().unwrap_or('\0')));
        let mut result = PageResult {
            hits: vec![],
            has_text: !indexed.text.is_empty(),
            failed: false,
        };
        if self.needle.is_empty() || !result.has_text {
            return Some(result);
        }
        // Only query glyph bounds for actual matches. No bitmap is allocated.
        // PageToDevice accounts for rotated pages and PDF crop boxes.
        let projection = Projection::new(&page);
        for range in indexed.matches(&self.needle) {
            if self.alive.strong_count() == 0 {
                return None;
            }
            let rects = projection.rects(&page, &chars, range);
            result.hits.push(Hit { page: index, rects });
        }
        Some(result)
    }
}

struct Projection {
    config: PdfRenderConfig,
    bounds: Rect,
}

impl Projection {
    fn new(page: &PdfPage<'_>) -> Self {
        let width = 2048.;
        let height = (width * page.height().value / page.width().value.max(1.)).max(1.);
        let config = PdfRenderConfig::new().set_target_width(width as i32);
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
        Self { config, bounds }
    }

    fn rects(
        &self,
        page: &PdfPage<'_>,
        chars: &PdfPageTextChars<'_>,
        range: impl Iterator<Item = usize>,
    ) -> Vec<NormRect> {
        let mut lines: Vec<Rect> = vec![];
        for i in range {
            let Ok(c) = chars.get(i) else { continue };
            let Ok(raw) = c.loose_bounds().or_else(|_| c.tight_bounds()) else {
                continue;
            };
            let Ok((x1, y1)) = page.points_to_pixels(raw.left(), raw.top(), &self.config) else {
                continue;
            };
            let Ok((x2, y2)) = page.points_to_pixels(raw.right(), raw.bottom(), &self.config)
            else {
                continue;
            };
            let rect = Rect::from_two_pos(pos2(x1 as f32, y1 as f32), pos2(x2 as f32, y2 as f32))
                .intersect(self.bounds);
            if !rect.is_positive() {
                continue;
            }
            if let Some(last) = lines.last_mut() {
                let h = rect.height().max(last.height());
                let gap = (rect.left() - last.right()).max(last.left() - rect.right());
                if (rect.center().y - last.center().y).abs() < h * 0.56 && gap < h * 1.4 {
                    *last = last.union(rect);
                    continue;
                }
            }
            lines.push(rect);
        }
        lines
            .into_iter()
            .filter_map(|r| NormRect::from_screen(r, self.bounds))
            .collect()
    }
}

pub(in crate::reader) fn raw_text(page: &PdfPage<'_>) -> Result<String, String> {
    let text = page.text().map_err(|e| e.to_string())?;
    // One scalar per native index, including PDFium's generated line breaks.
    Ok(text
        .chars()
        .iter()
        .map(|c| c.unicode_char().unwrap_or(' '))
        .collect())
}

pub(in crate::reader) fn resolve_anchor(
    page: &PdfPage<'_>,
    anchor: &crate::evidence::Anchor,
) -> Result<crate::evidence::Highlight, String> {
    if !anchor.valid() {
        return Err("无效的原文位置。".into());
    }
    let text = page.text().map_err(|e| e.to_string())?;
    let chars = text.chars();
    if anchor.end > chars.len() {
        return Err("原文字符位置已变化。".into());
    }
    let raw: String = (anchor.first..anchor.end)
        .map(|idx| {
            chars
                .get(idx)
                .ok()
                .and_then(|c| c.unicode_char())
                .unwrap_or(' ')
        })
        .collect();
    if crate::evidence::fingerprint(&raw) != anchor.digest {
        return Err("这处原文与引用记录不一致，已停止定位。".into());
    }
    let rects = Projection::new(page).rects(page, &chars, anchor.first..anchor.end);
    if rects.is_empty() {
        return Err("无法读取这段文字的页面坐标。".into());
    }
    Ok(crate::evidence::Highlight {
        page: anchor.page,
        rects,
        excerpt: crate::ai::clean_pdf_text(&raw),
    })
}

/// Return at most two hits. A second hit (including an overlap) makes a
/// quotation ambiguous, even when a different segment has just one hit.
pub(crate) fn quote_ranges(source: &str, quote: &str) -> Vec<std::ops::Range<usize>> {
    let indexed = IndexedText::new(source.chars());
    let needle = IndexedText::new(quote.chars()).text;
    if needle.is_empty() {
        return vec![];
    }
    let Some(first) = indexed.text.find(&needle) else {
        return vec![];
    };
    let span = |i: usize| indexed.source[i]..indexed.source[i + needle.len() - 1] + 1;
    let mut hits = vec![span(first)];
    if let Some(last) = indexed.text.rfind(&needle).filter(|&p| p != first) {
        hits.push(span(last));
    }
    hits
}

/// UTF-8 byte positions map to the PDF character indices used for highlighting.
/// Folding ligatures, spaces and discretionary breaks must not shift later hits.
struct IndexedText {
    text: String,
    source: Vec<usize>,
}

fn ideograph(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x323AF)
}

impl IndexedText {
    fn new(chars: impl Iterator<Item = char>) -> Self {
        let mut out = Self {
            text: String::new(),
            source: vec![],
        };
        let mut space = false;
        let mut newline = false;
        for (i, c) in chars.enumerate() {
            if matches!(c, '\u{ad}' | '\u{200b}' | '\u{feff}' | '\u{2060}') {
                continue;
            }
            if c.is_whitespace() || c.is_control() {
                newline |= matches!(c, '\n' | '\r');
                space = true;
                continue;
            }
            let c = match c {
                '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
                '‐' | '‑' => '-',
                _ => c,
            };
            if space && !out.text.is_empty() {
                let mut prev = out.text.chars().rev();
                let last = prev.next().unwrap();
                if newline
                    && last == '-'
                    && c.is_alphabetic()
                    && prev.next().is_some_and(char::is_alphabetic)
                {
                    out.text.pop();
                    out.source.pop();
                } else if !(ideograph(last) && ideograph(c)) {
                    out.push(' ', i.saturating_sub(1));
                }
            }
            space = false;
            newline = false;
            let expanded = match c {
                'ﬀ' => "ff",
                'ﬁ' => "fi",
                'ﬂ' => "fl",
                'ﬃ' => "ffi",
                'ﬄ' => "ffl",
                'ﬅ' | 'ﬆ' => "st",
                'ß' | 'ẞ' => "ss",
                _ => "",
            };
            if expanded.is_empty() {
                for ch in c.to_lowercase() {
                    out.push(ch, i);
                }
            } else {
                for ch in expanded.chars() {
                    out.push(ch, i);
                }
            }
        }
        out
    }

    fn push(&mut self, ch: char, source: usize) {
        self.text.push(ch);
        self.source
            .extend(std::iter::repeat_n(source, ch.len_utf8()));
    }

    fn matches<'a>(
        &'a self,
        needle: &'a str,
    ) -> impl Iterator<Item = std::ops::RangeInclusive<usize>> + 'a {
        self.text
            .match_indices(needle)
            .filter_map(|(start, value)| {
                if value.is_empty() {
                    return None;
                }
                Some(self.source[start]..=self.source[start + value.len() - 1])
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_phrases_keep_pdf_indices_across_folding_and_breaks() {
        let input = "  光 子\r\n计数  ＳＮＮ  efﬁ-\r\ncient   Pixels  \n ReCOrd.  αβ  ";
        let index = IndexedText::new(input.chars());
        assert_eq!(index.text, "光子计数 snn efficient pixels record. αβ");
        for (query, original) in [
            ("光子计数", "光 子\r\n计数"),
            ("snn", "ＳＮＮ"),
            ("efficient", "efﬁ-\r\ncient"),
            ("pixels record", "Pixels  \n ReCOrd"),
            ("αβ", "αβ"),
        ] {
            let hits: Vec<_> = index.matches(query).collect();
            assert_eq!(hits.len(), 1);
            let chars: Vec<_> = input.chars().collect();
            assert_eq!(chars[hits[0].clone()].iter().collect::<String>(), original);
        }
        assert_eq!(index.matches("pixelrecord").count(), 0);
        assert_eq!(index.matches("").count(), 0);
    }
}
