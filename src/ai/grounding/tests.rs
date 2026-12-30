use super::*;
use crate::ai::AiConfig;
use crate::reader::{PdfTextReader, VerifiedPdf};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}
fn reply(s: &str) -> Value {
    json!({"choices":[{"message":{"role":"assistant","content":s}}]})
}
fn rows(input: &str) -> Vec<(usize, &str)> {
    input
        .lines()
        .filter_map(|line| {
            let (id, body) = line.strip_prefix("[S")?.split_once("] (PDF p.")?;
            Some((id.parse().ok()?, body))
        })
        .collect()
}
fn test_client(f: impl Fn(&str, &str) -> Result<Value, String> + Send + Sync + 'static) -> Client {
    Client {
        config: AiConfig::default(),
        request: Arc::new(move |_, _, body| {
            let b = body.unwrap();
            let messages = b["messages"].as_array().unwrap();
            f(
                messages[0]["content"].as_str().unwrap(),
                messages.last().unwrap()["content"].as_str().unwrap(),
            )
        }),
    }
}

#[test]
fn question_searches_late_text_without_a_prefix_limit_and_only_sends_selected_evidence() {
    let path = fixture("search-long.pdf");
    let cancel = AtomicBool::new(false);
    let cache = SharedCache::default();
    let work = Work {
        cancel: &cancel,
        progress: &|_| {},
    };
    let doc = document::load(&path, None, &cache, &work).unwrap();
    assert_eq!(doc.pages, 22);
    assert_eq!(doc.readable, 22);
    assert!(
        doc.parts
            .iter()
            .map(|p| p.text.chars().count())
            .sum::<usize>()
            > 56_000
    );
    let again = document::load(&path, Some(&doc.hash), &cache, &work).unwrap();
    assert!(Arc::ptr_eq(&doc, &again));
    let client = test_client(|system, text| {
        assert!(system.contains("原文"));
        assert!(text.contains("TailMarker SPAD Calibration"));
        assert!(text.len() < 22_000);
        let id = rows(text)
            .into_iter()
            .find(|(_, line)| line.contains("TailMarker"))
            .unwrap()
            .0;
        Ok(reply(&format!(
            "标定信息位于附录 [S{id}|TailMarker SPAD Calibration]。"
        )))
    });
    let answer = generate(
        &client,
        Request {
            path: Some(&path),
            expected: Some(&doc.hash),
            context: "current article",
            question: Some("TailMarker 在哪里？"),
            history: &[],
        },
        &cache,
        work,
    )
    .unwrap();
    assert_eq!(answer.text, "标定信息位于附录 [p.22]。");
    let trace = answer.trace.unwrap();
    assert_eq!(trace.batches, 0);
    assert!(trace.sent < trace.passages);
    let anchor = trace.links[0].target.clone();
    assert_eq!(anchor.page, 21);
    let cursor = PdfTextReader::open(
        VerifiedPdf::open(&path, Some(&doc.hash), &cancel).unwrap(),
        &cancel,
    )
    .unwrap();
    let mark = cursor.locate(anchor, &cancel).unwrap();
    assert_eq!(mark.excerpt, "TailMarker SPAD Calibration");
    assert!(mark.rects.iter().all(|r| r.valid() && r.y > 0.75));
    eprintln!(
        "FULL-TEXT pages={} segments={} sent={} target={} rects={:?}",
        trace.readable,
        trace.passages,
        trace.sent,
        mark.page + 1,
        mark.rects
    );
}

#[test]
fn full_summary_visits_every_segment_and_reduces_only_valid_source_ids() {
    let path = fixture("search-long.pdf");
    let seen = Arc::new(Mutex::new(HashSet::new()));
    let received = seen.clone();
    let client = test_client(move |system, text| {
        let ids = rows(text);
        assert!(!ids.is_empty());
        assert!(text.len() < 21_000, "request bytes {}", text.len());
        if system.contains("本批次") {
            for (n, _) in &ids {
                received.lock().unwrap().insert(*n);
            }
            let tail = ids.last().unwrap().0;
            let start = ids.first().unwrap().0;
            return Ok(reply(&format!(
                "自造内容不可进入最终上下文 [S999999][S{tail}][S{start}]"
            )));
        }
        assert!(!text.contains("自造内容"));
        assert!(!text.contains("[S999999]"));
        let id = ids
            .iter()
            .find(|(_, line)| line.contains("TailMarker"))
            .unwrap()
            .0;
        Ok(reply(&format!("末页给出校准标记 [S{id}]。")))
    });
    let answer = generate(
        &client,
        Request {
            path: Some(&path),
            expected: None,
            question: None,
            context: "summary",
            history: &[],
        },
        &SharedCache::default(),
        Work {
            cancel: &AtomicBool::new(false),
            progress: &|_| {},
        },
    )
    .unwrap();
    let trace = answer.trace.unwrap();
    assert!(trace.batches > 1 && trace.selected < trace.passages);
    assert_eq!(trace.sent, trace.passages);
    assert_eq!(seen.lock().unwrap().len(), trace.passages);
    assert!(answer.text.contains("[p.22]"));
    eprintln!(
        "MAP batches={} sent={}/{} original segments kept={} final answer={}",
        trace.batches, trace.sent, trace.passages, trace.selected, answer.text
    );
}

#[test]
fn multi_level_selection_uses_original_passages_handles_noncompliant_models_and_cancellation() {
    let mut doc = Document::default();
    doc.pages = 380;
    doc.hash = "a".repeat(64);
    for i in 0..380 {
        doc.add_page(
            i,
            &format!(
                "Section {} {}BOUNDARY",
                i + 1,
                "高分辨率事件传感器".repeat(23)
            ),
        );
    }
    let calls = Arc::new(AtomicUsize::new(0));
    let n = calls.clone();
    let client = test_client(move |_, body| {
        n.fetch_add(1, Ordering::Relaxed);
        assert!(body.len() < 17_000);
        assert!(!body.contains("bogus"));
        Ok(reply("bogus [S0][S85555555]"))
    });
    let cancel = AtomicBool::new(false);
    let level = AtomicUsize::new(0);
    let progress = |s| {
        if let Stage::Selecting(pass, _, _) = s {
            level.fetch_max(pass, Ordering::Relaxed);
        }
    };
    let mut trace = doc.trace();
    let ids = retrieve::choose(
        &doc,
        &client,
        Some("compare implications"),
        "",
        &mut trace,
        &Work {
            cancel: &cancel,
            progress: &progress,
        },
    )
    .unwrap();
    assert!(level.load(Ordering::Relaxed) >= 2);
    assert_eq!(trace.batches, trace.fallback_batches);
    assert_eq!(trace.sent, doc.parts.len());
    assert_eq!(ids.first(), Some(&0));
    assert_eq!(ids.last(), Some(&(doc.parts.len() - 1)));
    assert!(ids.iter().map(|&i| doc.parts[i].cost()).sum::<usize>() <= BUDGET);
    let so_far = calls.load(Ordering::Relaxed);
    let stop = |stage| {
        if let Stage::Selecting(_, 2, _) = stage {
            cancel.store(true, Ordering::Release);
        }
    };
    let mut trace = doc.trace();
    let result = retrieve::choose(
        &doc,
        &client,
        None,
        "",
        &mut trace,
        &Work {
            cancel: &cancel,
            progress: &stop,
        },
    );
    assert!(result.is_err());
    assert_eq!(calls.load(Ordering::Relaxed) - so_far, 1);
}

#[test]
fn scan_without_text_discloses_coverage_and_rejects_unbacked_model_citations() {
    let path = fixture("no-text.pdf");
    let client = test_client(|system, _| {
        assert!(system.contains("OCR"));
        Ok(reply("无法验证 [S1] [p.1]。"))
    });
    let ask = |question| {
        generate(
            &client,
            Request {
                path: Some(&path),
                expected: None,
                question,
                context: "无文字页",
                history: &[],
            },
            &SharedCache::default(),
            Work {
                cancel: &AtomicBool::new(false),
                progress: &|_| {},
            },
        )
    };
    let a = ask(Some("What is the measurement?")).unwrap();
    let t = a.trace.unwrap();
    assert_eq!(t.pages, 1);
    assert_eq!(t.readable, 0);
    assert_eq!(t.invalid, 2);
    assert!(t.links.is_empty());
    assert!(ask(None).unwrap_err().contains("OCR"));
}
