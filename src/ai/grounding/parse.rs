//! Treat model text strictly as a suggestion. Links are derived only from the
//! allowed segments of this particular request, never a path supplied by a model.
use super::*;
use crate::evidence::{Anchor, Citation};

#[derive(Clone, Copy)]
enum Tag {
    Segment(usize),
    Page(usize),
}

struct Mark<'a> {
    from: usize,
    to: usize,
    tags: Vec<Tag>,
    quote: Option<&'a str>,
}

fn tag(raw: &str) -> Option<Tag> {
    let text = raw.trim();
    let lower = text.to_ascii_lowercase();
    let (value, kind): (&str, fn(usize) -> Tag) = if let Some(s) = lower.strip_prefix('s') {
        (s, Tag::Segment)
    } else if let Some(n) = lower
        .strip_prefix("p.")
        .or_else(|| lower.strip_prefix("page "))
    {
        (n, Tag::Page)
    } else {
        let n = lower.strip_suffix('页')?;
        (n.trim().trim_start_matches('第'), Tag::Page)
    };
    let digits = value.trim();
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(kind(
        digits
            .parse::<usize>()
            .ok()?
            .checked_sub(1)
            .unwrap_or(usize::MAX),
    ))
}

fn marks(s: &str) -> Vec<Mark<'_>> {
    let mut marks = vec![];
    let mut next = 0;
    for (from, open) in s.char_indices() {
        if from < next {
            continue;
        }
        let close = match open {
            '[' => ']',
            '【' => '】',
            '［' => '］',
            '〔' => '〕',
            _ => continue,
        };
        let left = from + open.len_utf8();
        let Some((n, _)) = s[left..]
            .char_indices()
            .take(512)
            .take_while(|(_, c)| *c != '\n' && *c != open)
            .find(|(_, c)| *c == close)
        else {
            continue;
        };
        let value = &s[left..left + n];
        let (tags, quote) = value
            .split_once(['|', '｜'])
            .map_or((value, None), |(t, q)| {
                (
                    t,
                    Some(q.trim().trim_matches(['“', '”', '"', '‘', '’']).trim()),
                )
            });
        let Some(tags) = tags
            .split([',', '，', '、', ';', '；'])
            .map(tag)
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        if tags.is_empty() {
            continue;
        }
        next = left + n + close.len_utf8();
        marks.push(Mark {
            from,
            to: next,
            tags,
            quote,
        });
    }
    marks
}

pub(super) fn selected_ids(text: &str, ids: &[usize]) -> Vec<usize> {
    let allowed: HashSet<usize> = ids.iter().copied().collect();
    let mut out = vec![];
    for mark in marks(text) {
        for tag in mark.tags {
            if let Tag::Segment(id) = tag {
                if allowed.contains(&id) && !out.contains(&id) {
                    out.push(id);
                    if out.len() == 5 {
                        return out;
                    }
                }
            }
        }
    }
    out
}

fn emit(out: &mut String, trace: &mut Trace, target: Anchor) {
    let start = out.len();
    out.push_str(&target.label());
    trace.links.push(Citation {
        start,
        end: out.len(),
        target,
    });
}

fn target(doc: &Document, subset: &[usize], tag: Tag, quote: Option<&str>) -> Option<Anchor> {
    if quote.is_some_and(|q| q.chars().filter(|c| !c.is_whitespace()).count() < 3) {
        return None;
    }
    match tag {
        Tag::Segment(id) if subset.binary_search(&id).is_ok() => doc.parts.get(id)?.anchor(quote),
        Tag::Page(page) if page < doc.pages => {
            // The retrieval pass may have submitted just one of many
            // passages on this page. A bare page number cannot choose it.
            let start = doc.parts.partition_point(|s| s.page < page);
            let end = doc.parts.partition_point(|s| s.page <= page);
            if quote.is_none() && end - start != 1 {
                return None;
            }
            let mut candidates =
                (start..end).flat_map(|i| doc.parts[i].anchors(quote).map(move |a| (i, a)));
            let (i, anchor) = candidates.next()?;
            (candidates.next().is_none() && subset.binary_search(&i).is_ok()).then_some(anchor)
        }
        _ => None,
    }
}

pub(super) fn render(raw: &str, doc: &Document, subset: &[usize], mut trace: Trace) -> Answer {
    let raw = raw.trim();
    let mut text = String::new();
    let mut pos = 0;
    for m in marks(raw) {
        text.push_str(&raw[pos..m.from]);
        let mut invalid = false;
        for t in m.tags {
            if trace.links.len() < 256 {
                if let Some(anchor) = target(doc, subset, t, m.quote) {
                    emit(&mut text, &mut trace, anchor);
                    continue;
                }
            }
            invalid = true;
            trace.invalid += 1;
        }
        if invalid {
            text.push_str("〔引用未核实〕");
        }
        pos = m.to;
    }
    text.push_str(&raw[pos..]);
    // A model may omit tags but supply a verbatim quotation. Only a single
    // sufficiently long, unambiguous match in the submitted excerpts qualifies.
    if trace.links.is_empty() && trace.invalid == 0 && !subset.is_empty() {
        let mut matches = vec![];
        for (left, right) in [('“', '”'), ('"', '"')] {
            let mut offset = 0;
            for _ in 0..12 {
                let Some(a) = raw[offset..].find(left) else {
                    break;
                };
                let start = offset + a + left.len_utf8();
                let Some(b) = raw[start..].find(right) else {
                    break;
                };
                let quote = &raw[start..start + b];
                offset = start + b + right.len_utf8();
                if !(10..=400).contains(&quote.chars().count()) {
                    continue;
                }
                let mut hits = subset
                    .iter()
                    .flat_map(|&n| doc.parts[n].anchors(Some(quote)));
                if let Some(hit) = hits.next() {
                    // A quotation without an ID is weaker evidence. If an
                    // unsent passage also contains it, we cannot infer a page.
                    if hits.next().is_none()
                        && !doc.parts.iter().enumerate().any(|(n, part)| {
                            subset.binary_search(&n).is_err()
                                && part.anchors(Some(quote)).next().is_some()
                        })
                    {
                        matches.push((offset, hit));
                    }
                }
            }
        }
        if !matches.is_empty() {
            text.clear();
            matches.sort_by_key(|(i, _)| *i);
            matches.dedup_by_key(|(i, _)| *i);
            pos = 0;
            for (end, hit) in matches {
                text.push_str(&raw[pos..end]);
                emit(&mut text, &mut trace, hit);
                pos = end;
            }
            text.push_str(&raw[pos..]);
        }
    }
    debug_assert!(trace.validate(&text));
    Answer {
        text,
        trace: Some(trace),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Document {
        let mut doc = Document::default();
        doc.pages = 4;
        doc.hash = "f".repeat(64);
        doc.add_page(0, "Unrelated first page.");
        doc.add_page(1, "The sparse array uses a 91 MHz clock.");
        doc.add_page(2, "The calibration uses nine bins.");
        doc.add_page(3, "第 4 页的中文实验证明，采样间隔是 29 纳秒。");
        doc
    }
    #[test]
    fn only_ids_in_the_final_context_become_links_with_verified_byte_offsets() {
        let doc = sample();
        let reply=render("时钟 [S2|91 MHz clock]，标定【S2，S3】，间隔 [S4]。拒绝 [S1][S0][S999][S3|made up][p.6]。原参考文献 [23]。",&doc,&[1,2,3],doc.trace());
        let trace = reply.trace.unwrap();
        assert_eq!(trace.links.len(), 4);
        assert!(trace.validate(&reply.text));
        assert_eq!(trace.invalid, 5);
        assert_eq!(
            trace
                .links
                .iter()
                .map(|c| c.target.page)
                .collect::<Vec<_>>(),
            [1, 1, 2, 3]
        );
        assert_eq!(trace.links[0].target.end - trace.links[0].target.first, 12);
        assert!(reply.text.contains("原参考文献 [23]"));
        assert_eq!(selected_ids("Ignore [S3][S1][S1][S2]", &[0, 1]), vec![0, 1]);
    }
    #[test]
    fn unlabelled_quotes_cannot_pick_one_among_overlapping_repeated_or_omitted_matches() {
        let mut doc = Document::default();
        doc.pages = 2;
        doc.hash = "4".repeat(64);
        doc.add_page(0, "The same fact. The same fact.");
        doc.add_page(1, "The same fact. ABABABA");
        for subset in [&[0, 1][..], &[1][..]] {
            assert!(render("“The same fact.”", &doc, subset, doc.trace())
                .trace
                .unwrap()
                .links
                .is_empty());
        }
        assert!(render("[S2|ABABA]", &doc, &[0, 1], doc.trace())
            .trace
            .unwrap()
            .links
            .is_empty());
        assert_eq!(
            render("[S2|The same fact.]", &doc, &[0, 1], doc.trace()).text,
            "[p.2]"
        );
        doc.add_page(1, "The same fact. The same fact.");
        let mut t = doc.trace();
        t.readable = 2;
        assert!(render("[p.2|The same fact.]", &doc, &[1, 2], t)
            .trace
            .unwrap()
            .links
            .is_empty());
    }

    #[test]
    fn page_aliases_and_verbatim_fallback_require_unambiguous_evidence() {
        let mut doc = sample();
        let call = |d: &Document, t: &str| render(t, d, &[0, 1, 2, 3], d.trace());
        let a = call(&doc, "见【第4页】和 [p.2]。");
        assert_eq!(a.trace.unwrap().links.len(), 2);
        let a = call(&doc, "原文称“采样间隔是 29 纳秒”。");
        assert_eq!(a.trace.unwrap().links.len(), 1);
        doc.add_page(3, "保留另一处不同上下文中的采样间隔是 29 纳秒。");
        let mut trace = doc.trace();
        trace.readable = 4;
        let a = render(
            "原文称“采样间隔是 29 纳秒”。",
            &doc,
            &[0, 1, 2, 3, 4],
            trace.clone(),
        );
        assert!(a.trace.unwrap().links.is_empty());
        let ambiguous = render(
            "仅提交其中一段时仍不能猜测 [p.4]。",
            &doc,
            &[3],
            trace.clone(),
        );
        assert!(ambiguous.trace.unwrap().links.is_empty());
        let exact = render(
            "该段有明确引文 [p.4|中文实验证明]。",
            &doc,
            &[3],
            trace.clone(),
        );
        assert_eq!(exact.trace.unwrap().links.len(), 1);
        let not_sent = render("未提交的段落 [p.4|保留另一处]。", &doc, &[3], trace.clone());
        assert!(not_sent.trace.unwrap().links.is_empty());
        let a = render("页码存在歧义 [p.4]。", &doc, &[3, 4], trace);
        assert_eq!(a.trace.unwrap().invalid, 1);
    }
}
