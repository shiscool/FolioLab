//! Deterministic OpenAI-compatible fixtures. No external model or real paper.
use super::*;
use crate::ai::{AiConfig, Provider};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};

fn library(n: i64) -> (TestProfile, PaperApp) {
    let profile = TestProfile::create();
    let mut app = profile.open();
    for i in 1..=n {
        app.db
            .execute(
                "INSERT INTO papers(id,title,abstract_text,notes) VALUES(?1,?2,?3,?4)",
                params![i, format!("Title {i}"), "short abstract", "private text"],
            )
            .unwrap();
    }
    app.db
        .execute_batch(
            "INSERT INTO tags(id,name) VALUES(1,'SPAD');
        INSERT INTO paper_tags(paper_id,tag_id) VALUES(2,1);
        INSERT INTO collections(id,name) VALUES(1,'Existing');
        INSERT INTO paper_collections(paper_id,collection_id) VALUES(1,1);",
        )
        .unwrap();
    app.reload().unwrap();
    (profile, app)
}

fn wait(app: &mut PaperApp) {
    let ctx = egui::Context::default();
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.ai.job.is_some() {
        app.poll_ai(&ctx);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn count(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}
fn answer(content: &str) -> Value {
    json!({"choices":[{"message":{"content":content}}]})
}

#[test]
fn six_batches_preview_filter_apply_preserve_and_undo_after_restart() {
    let (profile, mut app) = library(67);
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let main = std::thread::current().id();
    app.ai.client.request = Arc::new(move |url, key, body| {
        assert_ne!(main, std::thread::current().id());
        assert_eq!(url, "http://127.0.0.1:11434/v1/chat/completions");
        assert_eq!(key, "");
        let body = body.unwrap();
        assert_eq!(body["model"], "qwen2.5:7b");
        let input = body["messages"][1]["content"].as_str().unwrap();
        assert!(!input.contains("private text"));
        let papers: Vec<Value> = serde_json::from_str(input).unwrap();
        assert!(papers.len() <= 12);
        let mut a = vec![1, 99_999];
        let mut b = vec![];
        for p in papers {
            let id = p["id"].as_i64().unwrap();
            assert_ne!(id, 1);
            if id == 2 {
                assert_eq!(p["tags"], "SPAD");
            }
            if id % 2 == 0 {
                a.push(id);
            } else {
                b.push(id);
            }
        }
        b.push(a[2]);
        counter.fetch_add(1, Ordering::AcqRel);
        let groups = json!({"groups":[
            {"folder":"Existing","reason":"optics","paper_ids":a},
            {"folder":"Renamable","reason":"biology","paper_ids":b}
        ]});
        Ok(answer(&format!(
            "<think>{{ignore}}</think>\n~~~json\n{groups}\n~~~"
        )))
    });
    app.organize(false);
    wait(&mut app);
    assert_eq!(calls.load(Ordering::Acquire), 6);
    let ctx = egui::Context::default();
    let _ = frame(&mut app, &ctx, vec![]);
    assert_eq!(
        count(&app.db, "SELECT COUNT(*) FROM paper_collections"),
        1,
        "preview is read-only"
    );
    let preview = app.ai.preview.as_mut().unwrap();
    assert_eq!(preview.selected.len(), 66);
    assert_eq!(preview.groups.len(), 2);
    assert_eq!(
        preview
            .groups
            .iter()
            .map(|g| g.paper_ids.len())
            .sum::<usize>(),
        66
    );
    preview.groups[1].folder = "New domain".into();
    preview.selected.remove(&2);
    app.db
        .execute("UPDATE papers SET title='different' WHERE id=3", [])
        .unwrap();
    app.apply_preview().unwrap();
    assert_eq!(app.collections.len(), 2);
    assert_eq!(count(&app.db, "SELECT COUNT(*) FROM paper_collections"), 65);
    assert_eq!(
        count(
            &app.db,
            "SELECT COUNT(*) FROM paper_collections WHERE paper_id IN (2,3)"
        ),
        0
    );
    assert_eq!(
        count(
            &app.db,
            "SELECT COUNT(*) FROM collections WHERE name='New domain'"
        ),
        1
    );
    app.selected = app.papers.iter().find(|p| p.id == 6).cloned();
    app.selected.as_mut().unwrap().notes = "changed later".into();
    app.save_selected().unwrap();
    drop(app);
    let mut reopened = profile.open();
    assert!(reopened.ai.can_undo);
    reopened.undo_ai().unwrap();
    assert_eq!(
        count(&reopened.db, "SELECT COUNT(*) FROM paper_collections"),
        1
    );
    assert_eq!(reopened.collections.len(), 1);
    assert_eq!(reopened.collections[0].name, "Existing");
    assert_eq!(
        reopened.papers.iter().find(|p| p.id == 6).unwrap().notes,
        "changed later"
    );
    assert!(!reopened.ai.can_undo);
}

#[test]
fn checked_scope_rejects_unrelated_ids_and_rolls_back_invalid_preview() {
    let (_profile, mut app) = library(11);
    app.selected_ids = HashSet::from([1, 2, 3]);
    app.search = "Title 9".into();
    app.reload().unwrap();
    app.ai.client.request = Arc::new(|_, _, body| {
        let body = body.unwrap();
        let items: Vec<Value> =
            serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(items.len(), 3);
        Ok(answer(
            r#"{"groups":[{"folder":"A","paper_ids":[1,9]},{"folder":"B","paper_ids":[2]},{"folder":"C","paper_ids":[3]}]}"#,
        ))
    });
    app.organize(true);
    wait(&mut app);
    let preview = app.ai.preview.as_mut().unwrap();
    assert!(!preview.selected.contains(&9));
    preview.groups[1].folder.clear();
    assert!(app.apply_preview().is_err());
    assert_eq!(count(&app.db, "SELECT COUNT(*) FROM collections"), 1);
    let preview = app.ai.preview.as_mut().unwrap();
    preview.groups[1].enabled = false;
    preview.groups[2].enabled = false;
    app.apply_preview().unwrap();
    assert_eq!(
        count(
            &app.db,
            "SELECT COUNT(*) FROM paper_collections WHERE paper_id=1"
        ),
        2
    );
    app.db
        .execute(
            "INSERT INTO paper_collections SELECT 3,id FROM collections WHERE name='A'",
            [],
        )
        .unwrap();
    app.undo_ai().unwrap();
    assert_eq!(
        count(
            &app.db,
            "SELECT COUNT(*) FROM paper_collections WHERE paper_id=1"
        ),
        1
    );
    assert_eq!(
        count(
            &app.db,
            "SELECT COUNT(*) FROM paper_collections WHERE paper_id=3"
        ),
        1
    );
    assert_eq!(
        count(&app.db, "SELECT COUNT(*) FROM collections WHERE name='A'"),
        1
    );
}

#[test]
fn model_list_summary_selection_and_private_config() {
    let (profile, mut app) = library(2);
    app.ai.client.request = Arc::new(|url, _, body| {
        assert_eq!(url, "http://127.0.0.1:11434/api/tags");
        assert!(body.is_none());
        Ok(json!({"models":[{"name":"llama-local"}]}))
    });
    app.ai.list_models();
    wait(&mut app);
    assert_eq!(app.ai.client.config.model, "llama-local");
    app.ai.client.config = AiConfig::preset(Provider::LmStudio);
    app.ai.client.config.api_key = "local-test-value".into();
    app.ai.client.request = Arc::new(|url, key, body| {
        assert_eq!(key, "local-test-value");
        if url.ends_with("/models") {
            assert_eq!(url, "http://127.0.0.1:1234/v1/models");
            return Ok(json!({"data":[{"id":"model-a"},{"id":"model-a"}]}));
        }
        assert_eq!(url, "http://127.0.0.1:1234/v1/chat/completions");
        let body = body.unwrap();
        assert_eq!(body["model"], "model-a");
        Ok(answer("<think>do not save</think>研究问题、方法、结论"))
    });
    app.ai.list_models();
    wait(&mut app);
    assert_eq!(app.ai.models, ["model-a"]);
    app.ai.remember = cfg!(windows);
    app.save_ai().unwrap();
    assert!(!app
        .get_pref("ai_config")
        .unwrap()
        .contains("local-test-value"));
    app.selected = app.papers.iter().find(|p| p.id == 1).cloned();
    app.summarize(app.selected.clone().unwrap());
    app.selected = app.papers.iter().find(|p| p.id == 2).cloned();
    wait(&mut app);
    // AI summary is held in pending preview state without cluttering personal notes
    assert_eq!(app.selected.as_ref().unwrap().notes, "private text");
    assert_eq!(
        app.ai
            .pending_summary
            .as_ref()
            .map(|s| (s.paper_id, s.text.clone())),
        Some((1, "研究问题、方法、结论".to_owned()))
    );
    app.confirm_pending_summary().unwrap();
    assert!(app.ai.pending_summary.is_none());
    assert!(app.ai.summary_paper_ids.contains(&1));
    assert_eq!(
        app.read_paper_summary(1).as_deref(),
        Some("研究问题、方法、结论")
    );
    // Test discard & undo on paper 2
    app.summarize(app.selected.clone().unwrap());
    app.selected.as_mut().unwrap().notes = "unsaved edit".into();
    wait(&mut app);
    assert_eq!(app.selected.as_ref().unwrap().notes, "unsaved edit");
    assert_eq!(
        app.ai
            .pending_summary
            .as_ref()
            .map(|s| (s.paper_id, s.text.clone())),
        Some((2, "研究问题、方法、结论".to_owned()))
    );
    app.confirm_pending_summary().unwrap();
    assert!(app.ai.summary_paper_ids.contains(&2));
    app.undo_last_summary().unwrap();
    assert!(!app.ai.summary_paper_ids.contains(&2));
    assert!(app.read_paper_summary(2).is_none());
    app.ai.explain("term".into(), false, false);
    wait(&mut app);
    assert_eq!(
        app.ai.explanation.as_ref().unwrap().0,
        "研究问题、方法、结论"
    );
    drop(app);
    let reopened = profile.open();
    assert_eq!(reopened.ai.client.config.model, "model-a");
    if cfg!(windows) {
        assert_eq!(reopened.ai.client.config.api_key, "local-test-value");
    }
    assert!(reopened.ai.summary_paper_ids.contains(&1));
    assert_eq!(
        reopened.read_paper_summary(1).as_deref(),
        Some("研究问题、方法、结论")
    );
}

#[test]
fn cancelled_in_flight_response_is_ignored_and_errors_do_not_modify_library() {
    let (_profile, mut app) = library(25);
    let (started, rx) = mpsc::channel();
    let (release, block) = mpsc::channel();
    let block = Mutex::new(block);
    app.ai.client.request = Arc::new(move |_, _, _| {
        started.send(()).unwrap();
        block
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        Ok(answer(
            r#"{"groups":[{"folder":"Cancelled","paper_ids":[2,3]}]}"#,
        ))
    });
    app.organize(false);
    rx.recv_timeout(Duration::from_secs(3)).unwrap();
    app.ai.cancel();
    release.send(()).unwrap();
    app.ai.client.request = Arc::new(|_, _, _| Err("模拟服务不可用".into()));
    app.organize(false);
    wait(&mut app);
    assert!(app.ai.job.is_none() && app.ai.preview.is_none());
    assert_eq!(app.notice_kind, NoticeKind::Error);
    assert_eq!(count(&app.db, "SELECT COUNT(*) FROM collections"), 1);
}
