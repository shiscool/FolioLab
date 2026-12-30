use super::*;
use crate::evidence::{fingerprint, Anchor};
use crate::reader::{PdfTextReader, VerifiedPdf};
use std::collections::VecDeque;

/// A segment cannot cross a page. All offsets count the original, unmodified
/// PDFium characters, before cleaning line wraps or expanding ligatures.
#[derive(Debug)]
pub(super) struct Segment {
    pub page: usize,
    first: usize,
    raw: String,
    pub text: String,
}

impl Segment {
    pub fn anchors(&self, quote: Option<&str>) -> impl Iterator<Item = Anchor> + '_ {
        let ranges = match quote {
            Some(q) => crate::reader::quote_ranges(&self.raw, q),
            None => std::iter::once(0..self.raw.chars().count()).collect(),
        };
        ranges.into_iter().map(|range| {
            let raw: String = self
                .raw
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect();
            Anchor {
                page: self.page,
                first: self.first + range.start,
                end: self.first + range.end,
                digest: fingerprint(&raw),
            }
        })
    }

    pub fn anchor(&self, quote: Option<&str>) -> Option<Anchor> {
        let mut hits = self.anchors(quote);
        let first = hits.next()?;
        hits.next().is_none().then_some(first)
    }

    pub fn cost(&self) -> usize {
        // Conservative relative budget for mixed CJK/Latin passages, including
        // the identifier, page label and separator. This isn't a tokenizer.
        self.text.len() + 48
    }
}

#[derive(Debug, Default)]
pub(super) struct Document {
    pub hash: String,
    pub pages: usize,
    pub readable: usize,
    pub failed: usize,
    pub parts: Vec<Segment>,
    bytes: usize,
}

const MAX_SEGMENT: usize = 400;

impl Document {
    pub fn add_page(&mut self, page: usize, text: &str) {
        let before = self.parts.len();
        let chars: Vec<char> = text.chars().collect();
        let mut start = 0;
        while start < chars.len() {
            if chars[start].is_whitespace() || chars[start].is_control() {
                start += 1;
                continue;
            }
            let limit = (start + MAX_SEGMENT).min(chars.len());
            let mut sentence = None;
            let mut line = None;
            let mut space = None;
            for i in start..limit {
                if i < start + 74 {
                    continue;
                }
                match chars[i] {
                    '。' | '！' | '？' | '；' | '!' | '?' => sentence = Some(i + 1),
                    '.' if chars.get(i + 1).is_none_or(|c| c.is_whitespace()) => {
                        sentence = Some(i + 1)
                    }
                    '\n' | '\r' => line = Some(i + 1),
                    c if c.is_whitespace() => space = Some(i + 1),
                    _ => {}
                }
                if i >= start + 205 && sentence.is_some() {
                    break;
                }
            }
            let end = if limit == chars.len() && limit - start <= 260 {
                limit
            } else {
                sentence.or(line).or(space).unwrap_or(limit)
            };
            let mut last = end;
            while last > start && (chars[last - 1].is_whitespace() || chars[last - 1].is_control())
            {
                last -= 1;
            }
            let raw: String = chars[start..last].iter().collect();
            let cleaned = super::super::clean_pdf_text(&raw.replace('\0', " "));
            if !cleaned.is_empty() {
                self.bytes += raw.len() + cleaned.len() + std::mem::size_of::<Segment>();
                self.parts.push(Segment {
                    page,
                    first: start,
                    raw,
                    text: cleaned,
                });
            }
            start = end;
        }
        if self.parts.len() > before {
            self.readable += 1;
        }
    }

    pub fn trace(&self) -> Trace {
        Trace {
            file_hash: self.hash.clone(),
            pages: self.pages,
            readable: self.readable,
            failed: self.failed,
            passages: self.parts.len(),
            ..Default::default()
        }
    }
}

/// Cache a few recently read papers in RAM, never a path-only text prefix.
/// Revalidate the current file before every use. No page text goes into SQLite.
#[derive(Default)]
pub(crate) struct Cache {
    items: VecDeque<(std::path::PathBuf, Arc<Document>)>,
}
impl Cache {
    pub fn remove(&mut self, path: &str) {
        self.items.retain(|(name, _)| name != Path::new(path));
    }

    fn put(&mut self, path: &Path, doc: Arc<Document>) {
        const BUDGET: usize = 24 * 1024 * 1024;
        self.items
            .retain(|(name, d)| name != path && d.hash != doc.hash);
        if doc.bytes > BUDGET || doc.failed > 0 {
            return;
        }
        self.items.push_front((path.to_path_buf(), doc));
        while self.items.len() > 4
            || self.items.iter().map(|(_, d)| d.bytes).sum::<usize>() > BUDGET
        {
            self.items.pop_back();
        }
    }
}

pub(super) fn load(
    path: &Path,
    expected: Option<&str>,
    cache: &SharedCache,
    work: &Work<'_>,
) -> Result<Arc<Document>, String> {
    work.check()?;
    (work.progress)(Stage::Checking);
    let file = VerifiedPdf::open(path, expected, work.cancel)?;
    if let Ok(c) = cache.lock() {
        if let Some((_, d)) = c.items.iter().find(|(_, d)| d.hash == file.hash) {
            return Ok(d.clone());
        }
    }
    let mut doc = Document {
        hash: file.hash.clone(),
        ..Default::default()
    };
    let reader = PdfTextReader::open(file, work.cancel)?;
    doc.pages = reader.pages;
    for index in 0..reader.pages {
        work.check()?;
        match reader.page(index, work.cancel) {
            Ok(text) => doc.add_page(index, &text),
            Err(error) => {
                work.check()?;
                if error.contains("超时") || error.contains("服务已停止") {
                    return Err(error);
                }
                doc.failed += 1;
            }
        }
        if index % 4 == 0 || index + 1 == reader.pages {
            (work.progress)(Stage::Reading(index + 1, reader.pages));
        }
    }
    work.check()?;
    let doc = Arc::new(doc);
    if let Ok(mut c) = cache.lock() {
        c.put(path, doc.clone());
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitting_preserves_coverage_offsets_and_late_unique_quotes() {
        let raw = format!(
            "  首段  {}  An efﬁ-\r\ncient  vision system. 光子计数为 79。  {}",
            "长论文！".repeat(650),
            "x".repeat(1595)
        );
        let mut doc = Document::default();
        doc.add_page(21, &raw);
        let mut n = 0;
        for part in &doc.parts {
            let a = part.anchor(None).unwrap();
            assert_eq!(a.page, 21);
            assert!(a.valid() && a.end - a.first <= MAX_SEGMENT);
            assert!(raw
                .chars()
                .skip(n)
                .take(a.first - n)
                .all(char::is_whitespace));
            assert_eq!(
                raw.chars()
                    .skip(a.first)
                    .take(a.end - a.first)
                    .collect::<String>(),
                part.raw
            );
            n = a.end;
        }
        assert_eq!(n, raw.chars().count());
        let target = doc
            .parts
            .iter()
            .find_map(|p| p.anchor(Some("efficient vision")))
            .unwrap();
        assert_eq!(
            raw.chars()
                .skip(target.first)
                .take(target.end - target.first)
                .collect::<String>(),
            "efﬁ-\r\ncient  vision"
        );
        assert!(doc.parts[0].anchor(Some("长论文")).is_none());
    }
}
