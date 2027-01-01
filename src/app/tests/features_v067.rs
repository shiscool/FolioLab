//! Exercise the production reader, SQLite profile and egui input dispatch.
use super::*;
use crate::reader::ReaderAction;

pub(super) fn example(name: &str) -> PathBuf {
    fixture().with_file_name(name)
}

pub(super) fn add(app: &mut PaperApp, name: &str, id: i64) -> Paper {
    let path = example(name);
    app.db
        .execute(
            "INSERT INTO papers(id,title,pdf_path,file_hash) VALUES (?1,?2,?3,?4)",
            params![
                id,
                name,
                path.to_string_lossy(),
                pdf_tools::file_hash(&path).unwrap()
            ],
        )
        .unwrap();
    app.reload().unwrap();
    app.papers.iter().find(|p| p.id == id).unwrap().clone()
}

pub(super) fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

pub(super) fn ctrl(keycode: egui::Key) -> egui::Event {
    key(keycode, egui::Modifiers::CTRL)
}

pub(super) fn labels(out: &egui::FullOutput) -> Vec<String> {
    out.shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect()
}

pub(super) fn wait_frame(
    app: &mut PaperApp,
    ctx: &egui::Context,
    check: impl Fn(&egui::FullOutput) -> bool,
) -> egui::FullOutput {
    let until = Instant::now() + Duration::from_secs(18);
    loop {
        let output = frame(app, ctx, vec![]);
        if check(&output) {
            return output;
        }
        assert!(Instant::now() < until, "missing UI: {:?}", labels(&output));
        std::thread::sleep(Duration::from_millis(8));
    }
}

pub(super) fn wait_label(app: &mut PaperApp, ctx: &egui::Context, text: &str) {
    wait_frame(app, ctx, |o| labels(o).iter().any(|s| s.trim() == text));
}

fn find(app: &mut PaperApp, ctx: &egui::Context, query: &str) {
    frame(app, ctx, vec![ctrl(egui::Key::F)]);
    frame(
        app,
        ctx,
        vec![egui::Event::Key {
            key: egui::Key::F,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        }],
    );
    frame(app, ctx, vec![egui::Event::Text(query.to_owned())]);
}

pub(super) fn ready_reader(app: &mut PaperApp, ctx: &egui::Context, paper: &Paper) {
    app.open_paper(paper).unwrap();
    wait_frame(app, ctx, |out| {
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Mesh(m) if m.calc_bounds().height()>350.))
    });
}

#[test]
fn ctrl_f_navigates_both_directions_wraps_and_does_not_create_marks() {
    use egui::{Key, Modifiers as M};
    let profile = TestProfile::create();
    let mut app = profile.open();
    let ctx = egui::Context::default();
    let paper = add(&mut app, "two-pages.pdf", 1);
    ready_reader(&mut app, &ctx, &paper);
    find(&mut app, &ctx, "vAuLt  TEST");
    wait_label(&mut app, &ctx, "1 / 2");
    let active = crate::reader::hex_to_color32("#FF963D", 94);
    wait_frame(&mut app, &ctx, |o| {
        o.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.fill==active))
    });
    for (k, mods, page) in [
        (Key::Enter, M::NONE, 1),
        (Key::Enter, M::NONE, 0),
        (Key::Enter, M::SHIFT, 1),
        (Key::F3, M::NONE, 0),
        (Key::F3, M::SHIFT, 1),
    ] {
        frame(&mut app, &ctx, vec![key(k, mods)]);
        frame(&mut app, &ctx, vec![]);
        assert_eq!(
            app.reader.as_ref().unwrap().view.current_page,
            page,
            "{k:?} {mods:?}"
        );
    }
    let output = frame(&mut app, &ctx, vec![key(Key::Escape, M::NONE)]);
    assert!(!labels(&output).iter().any(|s| s == "2 / 2"));
    assert!(!output
        .shapes
        .iter()
        .any(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.fill==active)));
    assert!(app.reader.as_ref().unwrap().annotations.is_empty());
    for table in ["pdf_annotations", "group_outbox"] {
        assert_eq!(
            app.db
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}

#[test]
fn replacing_search_finds_last_page_of_long_document_and_ignores_old_query() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.language = Language::English;
    let ctx = egui::Context::default();
    let paper = add(&mut app, "search-long.pdf", 1);
    ready_reader(&mut app, &ctx, &paper);
    find(&mut app, &ctx, "light-sensitive");
    wait_label(&mut app, &ctx, "1 / 2");
    find(&mut app, &ctx, "paragraph");
    frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
    );
    find(&mut app, &ctx, "tailmarker");
    wait_label(&mut app, &ctx, "1 / 1");
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.reader.as_ref().unwrap().view.current_page, 21);
    find(&mut app, &ctx, "光子计数");
    wait_label(&mut app, &ctx, "1 / 1");
    assert_eq!(app.reader.as_ref().unwrap().view.current_page, 0);
    find(&mut app, &ctx, "missing-sample");
    wait_label(&mut app, &ctx, "No matches");
    let scan = add(&mut app, "no-text.pdf", 2);
    ready_reader(&mut app, &ctx, &scan);
    find(&mut app, &ctx, "sample");
    wait_label(&mut app, &ctx, "No searchable text. Scans need OCR.");
    app.reader_actions(ReaderAction {
        switch_tab: Some(0),
        ..Default::default()
    })
    .unwrap();
    wait_label(&mut app, &ctx, "No matches");
}

#[test]
fn customized_ctrl_f_binding_retains_priority() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    let ctx = egui::Context::default();
    app.reader_prefs.key_note = "Ctrl+F".into();
    let paper = add(&mut app, "two-pages.pdf", 1);
    ready_reader(&mut app, &ctx, &paper);
    frame(&mut app, &ctx, vec![ctrl(egui::Key::F)]);
    assert_eq!(
        app.reader.as_ref().unwrap().view.tool,
        crate::reader::ReaderTool::Note
    );
}

pub(super) fn click_label(app: &mut PaperApp, ctx: &egui::Context, label: &str) {
    let out = wait_frame(app, ctx, |o| labels(o).iter().any(|s| s == label));
    let pos = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    frame(app, ctx, vec![egui::Event::PointerMoved(pos)]);
    frame(app, ctx, pointer(pos, true));
    frame(app, ctx, pointer(pos, false));
    frame(app, ctx, vec![]);
}

#[test]
fn bookmarks_keyboard_rename_jump_reopen_remove_and_reject_invalid_page() {
    use crate::database::bookmarks::{Bookmark, Change};
    use crate::reader::ReaderLeftTab;
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.language = Language::English;
    let ctx = egui::Context::default();
    let paper = add(&mut app, "two-pages.pdf", 1);
    ready_reader(&mut app, &ctx, &paper);
    frame(&mut app, &ctx, vec![ctrl(egui::Key::B)]);
    let reader = app.reader.as_ref().unwrap();
    assert_eq!(reader.view.left_tab, ReaderLeftTab::Bookmarks);
    assert_eq!(reader.view.bookmarks.len(), 1);
    assert_eq!(reader.view.bookmarks[0].page, 0);
    frame(&mut app, &ctx, vec![]);
    click_label(&mut app, &ctx, "Rename");
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text("光子计数精度".into())],
    );
    frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(
        app.reader.as_ref().unwrap().view.bookmarks[0].title,
        "光子计数精度"
    );
    app.reader_actions(ReaderAction {
        bookmark: Some(Change::Add(Bookmark {
            page: 0,
            title: "do not override".into(),
        })),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(app.reader.as_ref().unwrap().view.bookmarks.len(), 1);
    assert!(app
        .reader_actions(ReaderAction {
            bookmark: Some(Change::Add(Bookmark {
                page: 9,
                title: "invalid".into()
            })),
            ..Default::default()
        })
        .is_err());
    app.reader.as_mut().unwrap().view.go_to(1, None);
    frame(&mut app, &ctx, vec![]);
    click_label(&mut app, &ctx, "Bookmark this page");
    assert_eq!(app.reader.as_ref().unwrap().view.bookmarks.len(), 2);
    drop(app);
    let mut app = profile.open();
    let ctx = egui::Context::default();
    ready_reader(&mut app, &ctx, &paper);
    let reader = app.reader.as_mut().unwrap();
    assert_eq!(reader.view.bookmarks[0].title, "光子计数精度");
    reader.view.show_outline = true;
    reader.view.left_tab = ReaderLeftTab::Bookmarks;
    reader.view.go_to(1, None);
    frame(&mut app, &ctx, vec![]);
    click_label(&mut app, &ctx, "光子计数精度");
    assert_eq!(app.reader.as_ref().unwrap().view.current_page, 0);
    app.reader_actions(ReaderAction {
        bookmark: Some(Change::Remove(0)),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(app.reader.as_ref().unwrap().view.bookmarks.len(), 1);
    assert_eq!(app.reader.as_ref().unwrap().view.bookmarks[0].page, 1);
    app.remove_to_trash(1).unwrap();
    app.restore_from_trash(1).unwrap();
    assert_eq!(
        app.db
            .query_row("SELECT count(*) FROM personal_bookmarks", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
    app.db.execute("DELETE FROM papers WHERE id=1", []).unwrap();
    assert_eq!(
        app.db
            .query_row("SELECT count(*) FROM personal_bookmarks", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

pub(super) fn restored_detached(profile: &TestProfile) -> PaperApp {
    let mut app = profile.open();
    let ctx = egui::Context::default();
    let until = Instant::now() + Duration::from_secs(8);
    while app.workspace.restoring() {
        app.poll_workspace(&ctx);
        assert!(Instant::now() < until, "file validation timeout");
        std::thread::sleep(Duration::from_millis(5));
    }
    app
}

/// Compatibility helper for older reader tests: restore, then fold the first
/// standalone window back into the in-window reader shape.
pub(super) fn fold_first_detached(app: &mut PaperApp) {
    if app.reader.is_none() && !app.detached.is_empty() {
        let (_, active, tabs) = app.detached.remove(0);
        app.reader = Some(active);
        app.reader_tabs_left = tabs.left;
        app.reader_tabs_right = tabs.right;
        app.split_reader = tabs.split;
    }
}

pub(super) fn restored(profile: &TestProfile) -> PaperApp {
    let mut app = restored_detached(profile);
    fold_first_detached(&mut app);
    app
}

#[test]
fn workspace_restore_opens_saved_reader_windows_standalone() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    let paper = add(&mut app, "two-pages.pdf", 1);
    app.open_paper(&paper).unwrap();
    app.checkpoint_workspace().unwrap();
    drop(app);
    let reopened = restored_detached(&profile);
    assert!(reopened.reader.is_none());
    assert_eq!(reopened.detached.len(), 1);
    assert_eq!(reopened.detached[0].1.personal_id, Some(1));
    assert!(!reopened.reader_hidden);
}

#[test]
fn workspace_restores_middle_tab_order_zoom_position_panels_and_hidden_state_on_exit() {
    use crate::reader::{ReaderLeftTab, ReaderRightTab};
    let dir = TestProfile::create();
    let mut app = dir.open();
    let one = add(&mut app, "two-pages.pdf", 1);
    let two = add(&mut app, "search-long.pdf", 2);
    let three = add(&mut app, "no-text.pdf", 3);
    app.select_for_edit(Some(one.clone())).unwrap();
    for paper in [&one, &two, &three] {
        app.open_paper(paper).unwrap();
    }
    app.switch_reader_tab(1);
    app.reader_tabs_left[0].view.fit_width = true;
    app.reader_tabs_left[0].view.go_to(1, None);
    let view = &mut app.reader.as_mut().unwrap().view;
    view.go_to(17, None);
    view.zoom = 1.5;
    view.restore_offset = Some((0.14, 0.29));
    view.show_outline = true;
    view.left_tab = ReaderLeftTab::Bookmarks;
    view.right_tab = ReaderRightTab::AskAi;
    let ctx = egui::Context::default();
    ready_reader(&mut app, &ctx, &two);
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    let current = &app.reader.as_ref().unwrap().view;
    let (x, y) = current.viewport_offset.unwrap();
    assert_eq!(current.current_page, 17);
    assert!(
        (x - 0.14).abs() < 0.01 && (y - 0.29).abs() < 0.01,
        "actual {x}, {y}"
    );
    let before: Vec<_> = app
        .papers
        .iter()
        .map(|p| (p.id, p.last_read_at.clone()))
        .collect();
    eframe::App::on_exit(&mut app, None);
    let state = app.get_pref("reader_workspace_v1").unwrap();
    assert!(!state.contains("pdf_path") && !state.contains("search-long.pdf"));
    drop(app);
    let mut app = restored(&dir);
    assert_eq!(app.reader_tab_count(), 3);
    assert_eq!(app.reader_tabs_left[0].personal_id, Some(1));
    assert!(app.reader_tabs_left[0].view.fit_width);
    assert_eq!(app.reader_tabs_left[0].view.current_page, 1);
    assert_eq!(app.reader_tabs_right[0].personal_id, Some(3));
    assert_eq!(app.reader.as_ref().unwrap().personal_id, Some(2));
    assert_eq!(app.selected.as_ref().unwrap().id, 1);
    assert_eq!(
        before,
        app.papers
            .iter()
            .map(|p| (p.id, p.last_read_at.clone()))
            .collect::<Vec<_>>()
    );
    assert!(!app.reader_hidden);
    let ctx = egui::Context::default();
    wait_frame(&mut app, &ctx, |o| {
        o.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Mesh(m) if m.calc_bounds().height()>500.))
    });
    let current = &app.reader.as_ref().unwrap().view;
    assert_eq!(current.current_page, 17);
    assert_eq!(current.zoom, 1.5);
    assert!(current.show_outline);
    assert_eq!(current.left_tab, ReaderLeftTab::Bookmarks);
    assert_eq!(current.right_tab, ReaderRightTab::AskAi);
    let (x2, y2) = current.viewport_offset.unwrap();
    assert!(
        (x2 - x).abs() < 0.003 && (y2 - y).abs() < 0.003,
        "{x}/{y} -> {x2}/{y2}"
    );
    app.reader_actions(ReaderAction {
        close_reader: true,
        ..Default::default()
    })
    .unwrap();
    eframe::App::on_exit(&mut app, None);
    drop(app);
    let mut app = restored(&dir);
    assert!(!app.reader_hidden);
    assert_eq!(app.reader_tab_count(), 3);
    for _ in 0..3 {
        app.close_reader_tab(0);
    }
    app.checkpoint_workspace().unwrap();
    drop(app);
    assert_eq!(restored(&dir).reader_tab_count(), 0);
}

#[test]
fn workspace_skips_changed_missing_trashed_and_reused_ids_without_stealing_focus() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let files = ["two-pages.pdf", "search-long.pdf", "no-text.pdf"];
    for (i, name) in files.iter().enumerate() {
        let p = add(&mut app, name, i as i64 + 1);
        app.open_paper(&p).unwrap();
    }
    app.checkpoint_workspace().unwrap();
    app.db
        .execute(
            "UPDATE papers SET pdf_path=?1 WHERE id=1",
            [example("no-text.pdf").to_string_lossy()],
        )
        .unwrap();
    app.db
        .execute(
            "UPDATE papers SET pdf_path=?1 WHERE id=3",
            [dir.0.join("missing.pdf").to_string_lossy()],
        )
        .unwrap();
    drop(app);
    let mut app = restored(&dir);
    assert_eq!(app.reader_tab_count(), 1);
    assert_eq!(app.reader.as_ref().unwrap().personal_id, Some(2));
    assert!(app.notice.contains('2'));
    app.checkpoint_workspace().unwrap();
    app.remove_to_trash(2).unwrap();
    drop(app);
    let mut app = restored(&dir);
    assert!(app.reader.is_none());
    app.restore_from_trash(2).unwrap();
    app.db
        .execute(
            "UPDATE papers SET file_hash=?1 WHERE id=2",
            ["e".repeat(64)],
        )
        .unwrap();
    drop(app);
    let app = restored(&dir);
    assert!(app.reader.is_none());
    app.db
        .execute(
            "UPDATE papers SET file_hash=?1 WHERE id=2",
            [pdf_tools::file_hash(&example(files[1])).unwrap()],
        )
        .unwrap();
    drop(app);
    let mut app = dir.open();
    let ctx = egui::Context::default();
    frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
    );
    let until = Instant::now() + Duration::from_secs(5);
    while app.workspace.restoring() {
        frame(&mut app, &ctx, vec![]);
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!app.reader_hidden);
    assert!(app.reader.is_none());
    assert_eq!(app.detached.len(), 1);
    assert_eq!(app.detached[0].1.personal_id, Some(2));
}

#[test]
fn workspace_opt_out_and_damaged_snapshot_keep_library_usable() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let p = add(&mut app, "two-pages.pdf", 1);
    app.open_paper(&p).unwrap();
    app.checkpoint_workspace().unwrap();
    assert!(app.get_pref("reader_workspace_v1").is_some());
    app.reader_prefs.restore_workspace = false;
    app.save_prefs();
    app.checkpoint_workspace().unwrap();
    assert!(app.get_pref("reader_workspace_v1").is_none());
    drop(app);
    let mut app = restored(&dir);
    assert!(!app.reader_prefs.restore_workspace);
    assert!(app.reader.is_none());
    app.reader_prefs.restore_workspace = true;
    app.save_prefs();
    app.set_pref("reader_workspace_v1", "{bad snapshot}");
    drop(app);
    let app = restored(&dir);
    assert_eq!(app.papers.len(), 1);
    assert!(app.reader.is_none());
    assert!(!app.notice.is_empty());
}

pub(super) fn drain_chat(app: &mut PaperApp) {
    let ctx = egui::Context::default();
    let until = Instant::now() + Duration::from_secs(12);
    while app.ai.job.is_some() {
        app.poll_ai(&ctx);
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(4));
    }
}

pub(super) fn fake_answer(answer: &str) -> serde_json::Value {
    serde_json::json!({"choices":[{"message":{"role":"assistant","content":answer}}]})
}

#[test]
fn ai_history_routes_late_replies_persists_and_resumes_only_matching_context() {
    use crate::database::ai_history as store;
    use std::sync::Arc;
    let profile = TestProfile::create();
    let mut app = profile.open();
    let paper = add(&mut app, "two-pages.pdf", 1);
    add(&mut app, "search-long.pdf", 2);
    let reader = format!("reader:personal:1:{}", paper.file_hash);
    let main = std::thread::current().id();
    app.ai.client.config.api_key = "never-save-api-key".into();
    app.ai.client.request = Arc::new(move |_, _, body| {
        assert_ne!(main, std::thread::current().id());
        assert!(body.unwrap().to_string().contains("private-auto-context"));
        Ok(fake_answer("只属于第一篇的回复"))
    });
    app.ask_with_history(
        "paper:1".into(),
        "private-auto-context".into(),
        Some(fixture()),
        "question A".into(),
    );
    app.activate_saved_chat("paper:2");
    drain_chat(&mut app);
    assert!(app.ai.chat_history.is_empty());
    app.ai.client.request = Arc::new(|_, _, _| Ok(fake_answer("reply for reader")));
    app.ask_with_history(reader.clone(), String::new(), None, "PDF question".into());
    drain_chat(&mut app);
    app.ai.client.request = Arc::new(|_, _, _| Ok(fake_answer("general answer")));
    app.ask_with_history(
        "general".into(),
        String::new(),
        None,
        "general question".into(),
    );
    drain_chat(&mut app);
    let all = store::page(&app.db, &app.identity.user_id, None, "", 0, 10).unwrap();
    assert_eq!(all.len(), 3);
    for item in &all {
        let raw = format!("{} {:?} {}", item.question, item.answer, item.model);
        for forbidden in [
            "never-save-api-key",
            "private-auto-context",
            "Only the second line",
        ] {
            assert!(!raw.contains(forbidden));
        }
    }
    drop(app);
    let mut app = profile.open();
    for (key, expected) in [
        ("paper:2", ""),
        ("general", "general answer"),
        (reader.as_str(), "reply for reader"),
        ("paper:1", "只属于第一篇的回复"),
    ] {
        app.activate_saved_chat(key);
        app.activate_saved_chat(key);
        assert_eq!(
            app.ai.chat_history.len(),
            if expected.is_empty() { 0 } else { 2 }
        );
        assert_eq!(
            app.ai
                .chat_history
                .last()
                .map_or("", |m| m.content.as_str()),
            expected
        );
    }
    app.ai.client.request = Arc::new(|_, _, body| {
        let body = body.unwrap();
        let sent = body["messages"].as_array().unwrap();
        assert_eq!(sent.len(), 4);
        assert_eq!(sent[1]["content"], "question A");
        assert_eq!(sent[2]["content"], "只属于第一篇的回复");
        assert!(!body.to_string().contains("reply for reader"));
        Ok(fake_answer("continued"))
    });
    app.ai.scope.history = true;
    app.ask_with_history("paper:1".into(), String::new(), None, "continue".into());
    drain_chat(&mut app);
    assert_eq!(app.ai.chat_history.last().unwrap().content, "continued");
    app.ai.client.request = Arc::new(|_, _, body| {
        assert_eq!(body.unwrap()["messages"].as_array().unwrap().len(), 2);
        Ok(fake_answer("no context"))
    });
    app.ask_with_history("paper:1".into(), String::new(), None, "private".into());
    drain_chat(&mut app);
    assert_eq!(app.ai.chat_history.last().unwrap().content, "no context");
    app.clear_saved_chat(false).unwrap();
    drop(app);
    let mut app = profile.open();
    app.activate_saved_chat("paper:1");
    assert!(app.ai.chat_history.is_empty());
    app.activate_saved_chat(&reader);
    assert_eq!(app.ai.chat_history.len(), 2);
    app.db.execute("DELETE FROM papers WHERE id=1", []).unwrap();
    assert_eq!(
        store::page(&app.db, &app.identity.user_id, None, "", 0, 10)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn clearing_or_disabling_history_cannot_republish_or_save_late_and_failed_responses() {
    use crate::database::ai_history as store;
    use std::sync::Arc;
    let dir = TestProfile::create();
    let mut app = dir.open();
    let key = "general";
    let uid = app.identity.user_id.clone();
    app.ai.client.request = Arc::new(|_, _, _| Ok(fake_answer("stale")));
    app.ask_with_history(key.into(), String::new(), None, "discard".into());
    let id = app.ai.job.as_ref().unwrap().turn.unwrap();
    app.clear_saved_chat(false).unwrap();
    assert!(app.ai.job.is_none());
    store::finish(&app.db, &uid, key, id, "late response").unwrap();
    assert!(store::page(&app.db, &uid, None, "", 0, 10)
        .unwrap()
        .is_empty());
    app.ai.client.request = Arc::new(|_, _, _| Err("sensitive error with token".into()));
    app.ask_with_history(key.into(), String::new(), None, "failed question".into());
    drain_chat(&mut app);
    assert!(app
        .ai
        .chat_history
        .last()
        .unwrap()
        .content
        .contains("sensitive error"));
    let rows = store::page(&app.db, &uid, None, "", 0, 10).unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].answer.is_none());
    app.set_history_enabled(false);
    app.ai.client.request = Arc::new(|_, _, _| Ok(fake_answer("only in memory")));
    app.ask_with_history(key.into(), String::new(), None, "ephemeral".into());
    drain_chat(&mut app);
    assert_eq!(
        app.ai.chat_history.last().unwrap().content,
        "only in memory"
    );
    drop(app);
    let mut app = dir.open();
    assert!(!app.ai.history.enabled);
    app.activate_saved_chat(key);
    assert!(app.ai.chat_history.is_empty());
    assert_eq!(
        store::page(&app.db, &uid, None, "", 0, 10).unwrap().len(),
        1
    );
    app.clear_saved_chat(true).unwrap();
    drop(app);
    let app = dir.open();
    assert!(store::page(&app.db, &uid, None, "", 0, 10)
        .unwrap()
        .is_empty());
}

#[test]
fn history_window_search_pages_caps_model_input_and_confirms_clearing() {
    use crate::database::ai_history as store;
    use std::sync::Arc;
    let dir = TestProfile::create();
    let mut app = dir.open();
    let paper = add(&mut app, "two-pages.pdf", 1);
    app.select_for_edit(Some(paper)).unwrap();
    app.language = Language::English;
    app.app_mode = AppMode::AskAi;
    app.show_details_panel = true;
    for i in 0..49 {
        let id = store::begin(
            &app.db,
            &app.identity.user_id,
            "paper:1",
            "model",
            &format!("subject_{i}"),
        )
        .unwrap();
        store::finish(
            &app.db,
            &app.identity.user_id,
            "paper:1",
            id,
            &format!("响应 {i}%"),
        )
        .unwrap();
    }
    let ctx = egui::Context::default();
    frame(&mut app, &ctx, vec![]);
    click_label(&mut app, &ctx, "History");
    assert!(app.ai.history.open);
    assert_eq!(app.ai.history.rows.len(), store::PAGE_SIZE);
    assert_eq!(app.ai.chat_history.len(), 2 * store::RECENT);
    assert_eq!(app.ai.history.rows[0].question, "subject_48");
    click_label(&mut app, &ctx, "Next");
    assert_eq!(app.ai.history.rows[0].question, "subject_32");
    let all = store::page(&app.db, &app.identity.user_id, None, "two-PAGES", 0, 80).unwrap();
    assert_eq!(all.len(), 49);
    for q in ["SUBJECT_32", "响应 32%"] {
        let rows = store::page(&app.db, &app.identity.user_id, None, q, 0, 80).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].question, "subject_32");
    }
    assert!(store::page(&app.db, "other", None, "", 0, 80)
        .unwrap()
        .is_empty());
    assert!(
        store::page(&app.db, &app.identity.user_id, None, "%' OR 1=1 --", 0, 80)
            .unwrap()
            .is_empty()
    );
    app.ai.client.request = Arc::new(|_, _, body| {
        let body = body.unwrap();
        assert_eq!(body["messages"].as_array().unwrap().len(), 12);
        assert_eq!(body["messages"][1]["content"], "subject_44");
        Ok(fake_answer("answer"))
    });
    app.ai.scope.history = true;
    app.ask_with_history(
        "paper:1".into(),
        String::new(),
        None,
        "last question".into(),
    );
    drain_chat(&mut app);
    assert_eq!(app.ai.chat_history.last().unwrap().content, "answer");
    click_label(&mut app, &ctx, "Clear conversation");
    assert!(app.ai.history.confirm);
    assert!(!app.ai.chat_history.is_empty());
    click_label(&mut app, &ctx, "Confirm");
    assert!(!app.ai.history.open);
    assert!(app.ai.chat_history.is_empty());
    assert!(store::page(&app.db, &app.identity.user_id, None, "", 0, 80)
        .unwrap()
        .is_empty());
}

#[test]
fn tiny_zoom_keeps_visible_last_match_active_across_repaints_and_restart() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let paper = add(&mut app, "two-pages.pdf", 1);
    let ctx = egui::Context::default();
    ready_reader(&mut app, &ctx, &paper);
    app.reader.as_mut().unwrap().view.zoom = 0.45;
    find(&mut app, &ctx, "Test");
    wait_label(&mut app, &ctx, "1 / 2");
    frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
    );
    for _ in 0..5 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.reader.as_ref().unwrap().view.current_page, 1);
    app.checkpoint_workspace().unwrap();
    drop(app);
    let mut app = restored(&dir);
    let ctx = egui::Context::default();
    ready_reader(&mut app, &ctx, &paper);
    for _ in 0..5 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.reader.as_ref().unwrap().view.current_page, 1);
    assert_eq!(app.reader.as_ref().unwrap().view.zoom, 0.45);
}

#[test]
fn fit_width_preserves_a_late_page_and_fraction_when_opening_bookmarks() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let paper = add(&mut app, "search-long.pdf", 1);
    let ctx = egui::Context::default();
    ready_reader(&mut app, &ctx, &paper);
    let reader = &mut app.reader.as_mut().unwrap().view;
    reader.fit_width = true;
    reader.go_to(16, None);
    reader.restore_offset = Some((0., 0.25));
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    let before = app.reader.as_ref().unwrap().view.zoom;
    frame(&mut app, &ctx, vec![ctrl(egui::Key::B)]);
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    let reader = &app.reader.as_ref().unwrap().view;
    assert!(reader.zoom < before);
    assert_eq!(reader.current_page, 16);
    assert!((reader.viewport_offset.unwrap().1 - 0.25).abs() < 0.01);
}

#[test]
fn windows_and_egui_icon_contains_multiple_sizes_and_transparent_corners() {
    let ico = include_bytes!("../../../assets/app.ico");
    assert_eq!(&ico[..4], &[0, 0, 1, 0]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let sizes: Vec<_> = (0..count)
        .map(|i| {
            let item = &ico[6 + i * 16..][..16];
            assert_eq!(item[0], item[1]);
            let size = if item[0] == 0 { 256 } else { item[0] as u32 };
            let len = u32::from_le_bytes(item[8..12].try_into().unwrap()) as usize;
            let start = u32::from_le_bytes(item[12..16].try_into().unwrap()) as usize;
            let bitmap = image::load_from_memory(&ico[start..start + len])
                .unwrap()
                .to_rgba8();
            assert_eq!(bitmap.dimensions(), (size, size));
            assert!(bitmap.get_pixel(0, 0)[3] < 5);
            assert_eq!(bitmap.get_pixel(size / 2, size / 2)[3], 255);
            size
        })
        .collect();
    assert_eq!(sizes, vec![16, 20, 24, 28, 32, 40, 48, 64, 96, 128, 256]);
    let icon = crate::load_window_icon().expect("egui must decode the Windows icon");
    assert_eq!((icon.width, icon.height), (256, 256));
}

#[test]
fn application_backup_rebases_managed_pdf_and_preserves_bookmark_history_workspace_and_draft() {
    use crate::database::bookmarks::{Bookmark, Change};
    let original = TestProfile::create();
    let backup_dir = TestProfile::create();
    let destination = TestProfile::create();
    fs::create_dir_all(&backup_dir.0).unwrap();
    let mut app = original.open();
    let ctx = egui::Context::default();
    app.queue_import(vec![fixture()]);
    let deadline = Instant::now() + Duration::from_secs(15);
    while app.import_rx.is_some() {
        app.poll_import(&ctx);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let paper = app.papers[0].clone();
    app.select_for_edit(Some(paper.clone())).unwrap();
    ready_reader(&mut app, &ctx, &paper);
    app.reader.as_mut().unwrap().view.go_to(1, None);
    app.reader_actions(ReaderAction {
        bookmark: Some(Change::Add(Bookmark {
            page: 1,
            title: "new home".into(),
        })),
        ..Default::default()
    })
    .unwrap();
    app.selected.as_mut().unwrap().notes = "draft backup".into();
    let key = format!("reader:personal:{}:{}", paper.id, paper.file_hash);
    app.ai.client.request = std::sync::Arc::new(|_, _, _| Ok(fake_answer("backup answer")));
    app.ask_with_history(key.clone(), String::new(), None, "backup question".into());
    drain_chat(&mut app);
    frame(&mut app, &ctx, vec![]);
    app.start_snapshot(backup_dir.0.clone());
    let deadline = Instant::now() + Duration::from_secs(15);
    while app.maintenance.is_some() {
        frame(&mut app, &ctx, vec![]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.notice_kind, NoticeKind::Success, "{}", app.notice);
    let snapshot = fs::read_dir(&backup_dir.0)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    drop(app);
    let mut app = destination.open();
    app.start_restore(snapshot);
    let ctx = egui::Context::default();
    let deadline = Instant::now() + Duration::from_secs(15);
    while app.maintenance.is_some() || app.workspace.restoring() {
        frame(&mut app, &ctx, vec![]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.reader.is_none());
    assert_eq!(app.detached.len(), 1);
    fold_first_detached(&mut app);
    assert!(app.reader.is_some(), "{}", app.notice);
    let r = &app.reader.as_ref().unwrap().view;
    assert!(r.pdf_path.starts_with(&destination.0));
    assert_eq!(r.paper_sha256, pdf_tools::file_hash(&fixture()).unwrap());
    assert_eq!(r.current_page, 1);
    assert_eq!(r.bookmarks[0].title, "new home");
    assert_eq!(app.selected.as_ref().unwrap().notes, "draft backup");
    app.activate_saved_chat(&key);
    assert_eq!(app.ai.chat_history[1].content, "backup answer");
    assert_eq!(
        app.db
            .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert_eq!(
        app.db
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, i64>(
                0
            ))
            .unwrap(),
        0
    );
}

#[test]
fn workspace_checkpoint_is_coalesced_and_avoids_writes_on_idle_frames() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let paper = add(&mut app, "two-pages.pdf", 1);
    let ctx = egui::Context::default();
    app.open_paper(&paper).unwrap();
    let first = app.db.total_changes();
    app.workspace_frame(&ctx);
    app.reader.as_mut().unwrap().view.go_to(1, None);
    app.workspace_frame(&ctx);
    app.reader.as_mut().unwrap().view.zoom = 1.75;
    app.workspace_frame(&ctx);
    assert_eq!(app.db.total_changes(), first);
    std::thread::sleep(Duration::from_millis(925));
    app.workspace_frame(&ctx);
    assert_eq!(app.db.total_changes(), first + 1);
    for _ in 0..120 {
        app.workspace_frame(&ctx);
    }
    assert_eq!(app.db.total_changes(), first + 1);
    drop(app); // no on_exit hook
    let app = restored(&dir);
    assert_eq!(app.reader.as_ref().unwrap().view.current_page, 1);
    assert_eq!(app.reader.as_ref().unwrap().view.zoom, 1.75);
}

#[test]
fn navigating_in_history_does_not_trigger_reader_keys_or_retarget_a_clear() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let a = add(&mut app, "two-pages.pdf", 1);
    let b = add(&mut app, "search-long.pdf", 2);
    let ctx = egui::Context::default();
    ready_reader(&mut app, &ctx, &a);
    ready_reader(&mut app, &ctx, &b);
    let key = app.ai.chat_paper_key.clone();
    app.show_history(&key, true);
    frame(&mut app, &ctx, vec![ctrl(egui::Key::B)]);
    assert!(app.reader.as_ref().unwrap().view.bookmarks.is_empty());
    let out = frame(&mut app, &ctx, vec![ctrl(egui::Key::F)]);
    assert!(!labels(&out).iter().any(|t| t == "查找" || t == "Find"));
    assert!(app.ai.history.confirm);
    app.switch_reader_tab(0);
    frame(&mut app, &ctx, vec![]);
    assert!(!app.ai.history.confirm);
    assert_ne!(app.ai.history.key, key);
}

#[test]
fn detached_windows_and_split_references_restore_independently() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    let one = add(&mut app, "two-pages.pdf", 1);
    let two = add(&mut app, "search-long.pdf", 2);
    let three = add(&mut app, "no-text.pdf", 3);
    for doc in [&one, &two, &three] {
        app.open_paper(doc).unwrap();
    }
    app.reader_actions(ReaderAction {
        detach: true,
        ..Default::default()
    })
    .unwrap();
    app.reader_actions(ReaderAction {
        split_tab: Some(0),
        ..Default::default()
    })
    .unwrap();
    let pinned = app.split_reader.unwrap();
    let main = app.reader.as_mut().unwrap();
    main.view.go_to(5, None);
    main.view.zoom = 1.25;
    // The same article can be open in another window at a different page.
    app.open_paper(&one).unwrap();
    app.reader_actions(ReaderAction {
        detach: true,
        ..Default::default()
    })
    .unwrap();
    app.open_paper(&one).unwrap();
    app.reader_actions(ReaderAction {
        split_tab: Some(0),
        ..Default::default()
    })
    .unwrap();
    app.detached[1].1.view.go_to(1, None);
    app.checkpoint_workspace().unwrap();
    let raw = app.get_pref("reader_workspace_v1").unwrap();
    assert!(!raw.contains("pdf_path") && !raw.contains("two-pages.pdf"));
    let expected = app.split_reader;
    assert_ne!(expected, Some(pinned));
    drop(app);
    let reopened = restored(&profile);
    assert_eq!(reopened.detached.len(), 2);
    assert_eq!(reopened.detached[0].1.personal_id, Some(3));
    assert_eq!(reopened.detached[1].1.personal_id, Some(1));
    assert_eq!(reopened.detached[1].1.view.current_page, 1);
    assert_eq!(reopened.reader.as_ref().unwrap().personal_id, Some(1));
    assert_eq!(reopened.reader_tabs_left[0].personal_id, Some(2));
    assert_eq!(reopened.reader_tabs_left[0].view.current_page, 5);
    assert_eq!(reopened.split_reader, expected);
    // Removing a referenced paper must not resurrect a split or discard the active tab.
    reopened
        .db
        .execute("UPDATE papers SET deleted_at='gone' WHERE id=2", [])
        .unwrap();
    drop(reopened);
    let reopened = restored(&profile);
    assert_eq!(reopened.reader_tab_count(), 1);
    assert!(reopened.split_reader.is_none());
    assert_eq!(reopened.detached.len(), 2);
}

#[test]
fn detached_only_session_retains_its_reader_and_legacy_main_snapshots_still_open() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let p = add(&mut app, "two-pages.pdf", 1);
    app.open_paper(&p).unwrap();
    app.reader_actions(ReaderAction {
        detach: true,
        ..Default::default()
    })
    .unwrap();
    assert!(app.reader.is_none());
    app.checkpoint_workspace().unwrap();
    drop(app);
    let app = restored_detached(&dir);
    assert!(app.reader.is_none());
    assert_eq!(app.detached.len(), 1);
    assert_eq!(app.detached[0].1.personal_id, Some(1));
    let mut snap: serde_json::Value =
        serde_json::from_str(&app.get_pref("reader_workspace_v1").unwrap()).unwrap();
    snap["tabs"] = snap["detached"][0]["tabs"].clone();
    snap.as_object_mut().unwrap().remove("detached");
    snap.as_object_mut().unwrap().remove("comparison");
    app.set_pref("reader_workspace_v1", &snap.to_string());
    drop(app);
    let app = restored_detached(&dir);
    assert!(app.reader.is_none());
    assert_eq!(app.detached.len(), 1);
    assert_eq!(app.detached[0].1.personal_id, Some(1));
}

#[test]
fn restart_checkpoint_keeps_drafts_and_reader_position_without_an_exit_callback() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    let p = add(&mut app, "search-long.pdf", 1);
    app.select_for_edit(Some(p.clone())).unwrap();
    app.open_paper(&p).unwrap();
    app.reader.as_mut().unwrap().view.go_to(12, None);
    app.selected.as_mut().unwrap().notes = "local unsaved notes".into();
    app.checkpoint_profile().unwrap();
    drop(app);
    let app = restored(&profile);
    assert_eq!(app.reader.as_ref().unwrap().view.current_page, 12);
    assert_eq!(app.selected.as_ref().unwrap().notes, "local unsaved notes");
    assert!(app.reader_paper(1).unwrap().notes.is_empty());
    assert!(app.selected_is_dirty());
}
