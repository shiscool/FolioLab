//! End-to-end tests through actual egui link widgets, asynchronous workers and
//! per-profile SQLite databases. All model replies are deterministic fixtures.
use super::features_v067::{
    add, click_label, drain_chat, example, fake_answer, key, labels, ready_reader, wait_frame,
};
use super::*;
use crate::ai::AiChatMessage;
use crate::database::ai_history;
use crate::evidence::{Link, Trace};
use crate::reader::{ReaderAction, ReaderRightTab};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

fn answer_from(app: &mut PaperApp, needle: &'static str, page: usize) {
    let main = std::thread::current().id();
    app.ai.client.request = Arc::new(move |_, _, body| {
        assert_ne!(std::thread::current().id(), main);
        let body = body.unwrap();
        let messages = body["messages"].as_array().unwrap();
        assert!(messages
            .iter()
            .all(|m| m.get("trace").is_none() && m.get("sources_json").is_none()));
        let data = messages.last().unwrap()["content"].as_str().unwrap();
        let line = data.lines().find(|s| {
            s.starts_with("[S") && s.contains(&format!("(PDF p.{page})")) && s.contains(needle)
        });
        let Some(line) = line else {
            return Ok(fake_answer("[S1]"));
        };
        let id = line.split_once(']').unwrap().0;
        if messages[0]["content"].as_str().unwrap().contains("本批次") {
            return Ok(fake_answer(&format!("{id}]")));
        }
        Ok(fake_answer(&format!(
            "校准结果在此处 {id}|{needle}]。请核对实验条件。"
        )))
    });
}

fn active_link(app: &PaperApp) -> Link {
    let t = app
        .ai
        .chat_history
        .last()
        .unwrap()
        .trace
        .as_ref()
        .expect("missing evidence");
    Link {
        file_hash: t.file_hash.clone(),
        target: t.links[0].target.clone(),
    }
}

fn expect_highlight(app: &mut PaperApp, ctx: &egui::Context, page: usize, expected: &str) {
    let until = Instant::now() + Duration::from_secs(14);
    let color = crate::reader::hex_to_color32("#69D7C0", 82);
    loop {
        let output = frame(app, ctx, vec![]);
        let active = app
            .reader
            .as_ref()
            .filter(|_| app.sources.pending.is_none() && !app.reader_hidden)
            .or_else(|| {
                (app.sources.pending.is_none()).then(|| {
                    app.detached
                        .iter()
                        .map(|(_, reader, _)| reader)
                        .find(|reader| reader.view.source.is_some())
                })?
            });
        if let Some(reader) = active {
            if let Some(mark) = &reader.view.source {
                assert_eq!(mark.page, page - 1);
                assert_eq!(mark.excerpt, expected);
                let visible=output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Rect(rect) if rect.fill==color && rect.rect.intersects(s.clip_rect)));
                if visible {
                    assert_eq!(reader.view.current_page, page - 1);
                    assert!(!app.reader_hidden);
                    assert!(mark.rects.iter().all(|r| r.valid()));
                    assert!(reader.annotations.is_empty());
                    break;
                }
            }
        }
        assert!(
            Instant::now() < until,
            "No highlight. notice={} labels={:?}",
            app.notice,
            labels(&output)
        );
        std::thread::sleep(Duration::from_millis(6));
    }
    for table in ["pdf_annotations", "group_outbox"] {
        assert_eq!(
            app.db
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}

fn library_chat(app: &mut PaperApp, p: &Paper) {
    app.app_mode = AppMode::AskAi;
    app.show_details_panel = true;
    app.select_for_edit(Some(p.clone())).unwrap();
}

#[test]
fn click_late_source_from_library_opens_correct_document_and_restores_reference_from_history() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let paper = add(&mut app, "search-long.pdf", 1);
    let other = add(&mut app, "two-pages.pdf", 2);
    library_chat(&mut app, &paper);
    app.selected.as_mut().unwrap().notes = "Keep my draft".into();
    let ctx = egui::Context::default();
    answer_from(&mut app, "TailMarker SPAD Calibration", 22);
    app.ask_with_history(
        "paper:1".into(),
        "never-save-this-metadata".into(),
        Some(example("search-long.pdf")),
        "TailMarker?".into(),
    );
    drain_chat(&mut app);
    let msg = app.ai.chat_history.last().unwrap();
    assert_eq!(msg.content, "校准结果在此处 [p.22]。请核对实验条件。");
    let meta = app
        .db
        .query_row("SELECT sources_json FROM ai_turns", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap();
    assert!(
        !meta.contains("TailMarker")
            && !meta.contains("never-save-this")
            && !meta.contains(&paper.pdf_path)
    );
    assert!(Trace::decode(&meta, &msg.content).is_some());
    assert!(Trace::decode(&meta, "missing link").is_none());
    frame(&mut app, &ctx, vec![]);
    frame(&mut app, &ctx, vec![]);
    click_label(&mut app, &ctx, "[p.22]");
    expect_highlight(&mut app, &ctx, 22, "TailMarker SPAD Calibration");
    assert_eq!(app.detached.last().unwrap().1.personal_id, Some(1));
    assert_eq!(app.selected.as_ref().unwrap().notes, "Keep my draft");
    assert_eq!(app.selected.as_ref().unwrap().current_page, 22);
    frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
    );
    app.checkpoint_form().unwrap();
    drop(app);

    // An all-history result belongs to the original paper even when it is
    // filtered out of the library and a different document is selected.
    let mut app = dir.open();
    let ctx = egui::Context::default();
    library_chat(&mut app, &other);
    app.search = other.title.clone();
    app.reload().unwrap();
    assert!(app.papers.iter().all(|p| p.id != 1));
    app.activate_saved_chat("paper:2");
    app.show_history("paper:2", false);
    app.ai.history.all = true;
    for _ in 0..5 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.ai.history.rows.len(), 1);
    assert!(app.ai.history.rows[0].trace.is_some());
    click_label(&mut app, &ctx, "[p.22]");
    expect_highlight(&mut app, &ctx, 22, "TailMarker SPAD Calibration");
    assert_eq!(app.detached.last().unwrap().1.personal_id, Some(1));
    assert_eq!(app.selected.as_ref().unwrap().id, 2);
    assert!(!app.ai.history.open);
    assert_eq!(app.detached.len(), 1);
}

#[test]
fn click_reader_link_chooses_requested_repeated_text_not_first_page_and_keeps_the_tab() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let ctx = egui::Context::default();
    let paper = add(&mut app, "two-pages.pdf", 1);
    ready_reader(&mut app, &ctx, &paper);
    app.reader.as_mut().unwrap().view.right_tab = ReaderRightTab::AskAi;
    let thread = format!("reader:personal:1:{}", paper.file_hash);
    answer_from(&mut app, "Light-sensitive pixels", 2);
    app.ask_with_history(
        thread.clone(),
        "当前正在阅读第 1 页".into(),
        Some(fixture()),
        "第 2 页的 pixels".into(),
    );
    drain_chat(&mut app);
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    click_label(&mut app, &ctx, "[p.2]");
    expect_highlight(&mut app, &ctx, 2, "Light-sensitive pixels");
    assert_eq!(app.reader_tab_count(), 1);
    assert_eq!(app.ai.chat_paper_key, thread);
    assert_eq!(
        app.reader.as_ref().unwrap().view.right_tab,
        ReaderRightTab::AskAi
    );
    click_label(&mut app, &ctx, "+");
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    click_label(&mut app, &ctx, "重新定位");
    expect_highlight(&mut app, &ctx, 2, "Light-sensitive pixels");
    click_label(&mut app, &ctx, "复制原文");
    assert!(app.reader.as_ref().unwrap().view.source.is_some());
}

#[test]
fn summary_is_linked_in_editable_notes_survives_restart_and_detaches_on_rewrite() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let p = add(&mut app, "search-long.pdf", 1);
    app.select_for_edit(Some(p.clone())).unwrap();
    app.selected.as_mut().unwrap().notes = "original draft".into();
    answer_from(&mut app, "TailMarker SPAD Calibration", 22);
    app.summarize(p.clone());
    drain_chat(&mut app);
    assert_eq!(app.selected.as_ref().unwrap().notes, "original draft");
    app.append_pending_summary().unwrap();
    assert!(
        app.selected.as_ref().unwrap().notes.contains("[p.22]"),
        "{}",
        app.notice
    );
    assert!(app
        .selected
        .as_ref()
        .unwrap()
        .notes
        .starts_with("original draft"));
    app.checkpoint_form().unwrap();
    drop(app);
    let mut app = dir.open();
    let ctx = egui::Context::default();
    app.app_mode = AppMode::Details;
    app.show_details_panel = true;
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    assert_eq!(app.sources.notes.visible.len(), 1);
    assert_eq!(
        app.db
            .query_row("SELECT count(*) FROM ai_turns", [], |r| r
                .get::<_, usize>(0))
            .unwrap(),
        0
    );
    click_label(&mut app, &ctx, "[p.22]");
    expect_highlight(&mut app, &ctx, 22, "TailMarker SPAD Calibration");
    app.reader_actions(ReaderAction {
        close_reader: true,
        ..Default::default()
    })
    .unwrap();
    let note = &mut app.selected.as_mut().unwrap().notes;
    *note = note.replace("校准结果", "新写的结论");
    frame(&mut app, &ctx, vec![]);
    assert!(app.sources.notes.visible.is_empty());
    app.db.execute("DELETE FROM papers WHERE id=1", []).unwrap();
    assert_eq!(
        app.db
            .query_row("SELECT COUNT(*) FROM ai_note_sources", [], |r| r
                .get::<_, usize>(0))
            .unwrap(),
        0
    );
}

fn drain_jump(app: &mut PaperApp, ctx: &egui::Context) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while app.sources.pending.is_some() {
        // Slower reads display the progress panel after 180 ms. Poll inside
        // a real egui pass even when the expected result is a rejected link.
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.poll_source(ctx));
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn replaced_or_missing_pdf_never_uses_cache_or_paints_an_old_citation() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    let ctx = egui::Context::default();
    let path = profile.0.join("papers/replaced.pdf");
    fs::copy(fixture(), &path).unwrap();
    let mut paper = add(&mut app, "two-pages.pdf", 1);
    paper.pdf_path = path.to_string_lossy().into_owned();
    app.db
        .execute(
            "UPDATE papers SET pdf_path=?1 WHERE id=1",
            [&paper.pdf_path],
        )
        .unwrap();
    library_chat(&mut app, &paper);
    answer_from(&mut app, "Introduction", 1);
    app.ask_with_history(
        "paper:1".into(),
        String::new(),
        Some(path.clone()),
        "explain introduction".into(),
    );
    drain_chat(&mut app);
    let link = active_link(&app);
    let mut wrong = link.clone();
    wrong.target.digest = "0".repeat(64);
    app.follow_source("paper:1", wrong);
    drain_jump(&mut app, &ctx);
    assert!(
        app.reader.is_none() && app.notice.contains("不一致"),
        "{}",
        app.notice
    );
    fs::copy(example("search-long.pdf"), &path).unwrap();
    app.follow_source("paper:1", link.clone());
    drain_jump(&mut app, &ctx);
    assert!(app.reader.is_none() && app.notice.contains("已变更"));
    let sent = Arc::new(AtomicBool::new(false));
    let seen = sent.clone();
    app.ai.client.request = Arc::new(move |_, _, _| {
        seen.store(true, Ordering::Release);
        Ok(fake_answer("wrong"))
    });
    app.ask_with_history(
        "paper:1".into(),
        String::new(),
        Some(path.clone()),
        "retry".into(),
    );
    drain_chat(&mut app);
    assert!(!sent.load(Ordering::Acquire));
    assert_eq!(app.ai.chat_history.last().unwrap().role, "error");
    fs::rename(&path, profile.0.join("other.pdf")).unwrap();
    app.follow_source("paper:1", link.clone());
    drain_jump(&mut app, &ctx);
    assert!(app.reader.is_none() && app.notice.contains("无法读取原 PDF"));
    app.db
        .execute(
            "UPDATE papers SET deleted_at=CURRENT_TIMESTAMP WHERE id=1",
            [],
        )
        .unwrap();
    app.follow_source("paper:1", link);
    assert!(app.sources.pending.is_none() && app.notice.contains("回收站"));
}

#[test]
fn late_jobs_and_clicks_cannot_redirect_other_documents_or_restore_deleted_traces() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    let a = add(&mut app, "two-pages.pdf", 1);
    let b = add(&mut app, "search-long.pdf", 2);
    library_chat(&mut app, &a);
    let ctx = egui::Context::default();
    answer_from(&mut app, "Methods", 2);
    app.ask_with_history(
        "paper:1".into(),
        "first".into(),
        Some(fixture()),
        "find methods".into(),
    );
    app.activate_saved_chat("paper:2");
    drain_chat(&mut app);
    assert!(app.ai.chat_history.is_empty());
    app.activate_saved_chat("paper:1");
    let link = active_link(&app);
    app.follow_source("paper:1", link.clone());
    app.select_for_edit(Some(b)).unwrap();
    drain_jump(&mut app, &ctx);
    assert!(app.reader.is_none());
    app.follow_source("reader:personal:1:no-hash", link.clone());
    assert!(app.reader.is_none() && app.sources.pending.is_none());
    app.select_for_edit(Some(a)).unwrap();
    app.follow_source("paper:1", link);
    app.db
        .execute(
            "UPDATE papers SET file_hash=?1 WHERE id=1",
            ["b".repeat(64)],
        )
        .unwrap();
    drain_jump(&mut app, &ctx);
    assert!(app.reader.is_none());
    app.clear_saved_chat(false).unwrap();
    assert!(
        ai_history::recent(&app.db, &app.identity.user_id, "paper:1")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn pre_070_conversations_migrate_idempotently_and_tampered_metadata_is_inert() {
    let dir = TestProfile::create();
    let app = dir.open();
    app.db
        .execute_batch("ALTER TABLE ai_turns DROP COLUMN sources_json; DROP TABLE ai_note_sources;")
        .unwrap();
    app.db
        .execute(
            "INSERT INTO ai_turns(owner_id,thread_key,question,answer,model)
        VALUES(?1,'general','legacy','plain [p.22]','old')",
            [&app.identity.user_id],
        )
        .unwrap();
    drop(app);
    let mut app = dir.open();
    database::initialize(&app.db).unwrap();
    app.activate_saved_chat("general");
    let old = app.ai.chat_history.last().unwrap();
    assert_eq!(old.content, "plain [p.22]");
    assert!(old.trace.is_none());
    app.db
        .execute("UPDATE ai_turns SET sources_json='{}'", [])
        .unwrap();
    let rows = ai_history::page(&app.db, &app.identity.user_id, None, "", 0, 8).unwrap();
    assert!(rows[0].trace.is_none());
    assert_eq!(rows[0].answer.as_deref(), Some("plain [p.22]"));
    let outgoing = serde_json::to_value(AiChatMessage {
        role: "assistant".into(),
        content: "message".into(),
        trace: Some(Trace::default()),
    })
    .unwrap();
    assert_eq!(
        outgoing,
        serde_json::json!({"role":"assistant","content":"message"})
    );
}

#[test]
fn textless_and_metadata_only_chats_are_not_fabricated_links() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let ctx = egui::Context::default();
    let paper = add(&mut app, "no-text.pdf", 1);
    library_chat(&mut app, &paper);
    app.ai.client.request = Arc::new(|_, _, _| Ok(fake_answer("依据不足 [S12]。")));
    app.ask_with_history(
        "paper:1".to_owned(),
        "scan".into(),
        Some(example("no-text.pdf")),
        "test".into(),
    );
    drain_chat(&mut app);
    let msg = app.ai.chat_history.last().unwrap();
    assert!(msg.trace.as_ref().unwrap().links.is_empty());
    let shown = wait_frame(&mut app, &ctx, |o| {
        labels(o).iter().any(|s| s.contains("OCR"))
    });
    assert!(labels(&shown).iter().all(|s| !s.starts_with("[p.")));
    app.ask_with_history("general".to_owned(), String::new(), None, "general".into());
    drain_chat(&mut app);
    assert!(app.ai.chat_history.last().unwrap().trace.is_none());
    assert!(app
        .ai
        .chat_history
        .last()
        .unwrap()
        .content
        .contains("[S12]"));
}

#[test]
fn cancelled_selection_or_failed_batch_never_commits_partial_summary_or_sources() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let ctx = egui::Context::default();
    let paper = add(&mut app, "search-long.pdf", 1);
    app.select_for_edit(Some(paper.clone())).unwrap();
    app.selected.as_mut().unwrap().notes = "unchanged private edit".into();
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = calls.clone();
    app.ai.client.request = Arc::new(move |_, _, _| {
        if count.fetch_add(1, Ordering::Relaxed) == 0 {
            Ok(fake_answer("[S1]"))
        } else {
            Err("injected batch failure".into())
        }
    });
    app.summarize(paper.clone());
    drain_chat(&mut app);
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert!(app.notice.contains("第 2/"));
    let entered = Arc::new(AtomicBool::new(false));
    let release = Arc::new(AtomicBool::new(false));
    let (start, wait) = (entered.clone(), release.clone());
    app.ai.client.request = Arc::new(move |_, _, _| {
        start.store(true, Ordering::Release);
        let until = Instant::now() + Duration::from_secs(12);
        while !wait.load(Ordering::Acquire) {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(4));
        }
        Ok(fake_answer("invalid summary [S1]"))
    });
    app.summarize(paper);
    let until = Instant::now() + Duration::from_secs(12);
    while !entered.load(Ordering::Acquire) {
        app.poll_ai(&ctx);
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(4));
    }
    app.ai.cancel();
    release.store(true, Ordering::Release);
    app.poll_ai(&ctx);
    assert_eq!(
        app.selected.as_ref().unwrap().notes,
        "unchanged private edit"
    );
    assert_eq!(
        app.db
            .query_row("SELECT notes FROM papers WHERE id=1", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        ""
    );
    assert_eq!(
        app.db
            .query_row("SELECT COUNT(*) FROM ai_note_sources", [], |r| r
                .get::<_, usize>(0))
            .unwrap(),
        0
    );
}

#[test]
fn exact_numeric_phrase_resolves_to_running_text_not_the_figure_tick_and_tracks_cjk() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    let ctx = egui::Context::default();
    let p = add(&mut app, "evidence-study.pdf", 1);
    let other = add(&mut app, "search-long.pdf", 2);
    for (paper, query, quote, page) in [
        (
            &p,
            "第 24 页的 120 MHz 依据是什么？",
            "The post-route timing estimate was 120 MHz for the event counter.",
            24,
        ),
        (&p, "第 3 页采样时间是多少？", "64 acquisition cycles", 3),
        (&other, "原文中提到的光子计数？", "光子计数与成像", 1),
        (&other, "RotatedPassage", "RotatedPassage", 3),
    ] {
        let scope = format!("paper:{}", paper.id);
        library_chat(&mut app, paper);
        answer_from(&mut app, quote, page);
        app.ask_with_history(
            scope.clone(),
            paper.title.clone(),
            Some(paper.pdf_path.clone().into()),
            query.into(),
        );
        drain_chat(&mut app);
        assert_eq!(active_link(&app).target.page, page - 1);
        app.follow_source(&scope, active_link(&app));
        expect_highlight(&mut app, &ctx, page, quote);
        let mark = app.reader.as_ref().unwrap().view.source.as_ref().unwrap();
        if page == 24 {
            assert!(
                mark.rects.iter().all(|r| r.y < 0.33),
                "must not land in chart"
            );
        }
        app.reader_actions(ReaderAction {
            close_reader: true,
            ..Default::default()
        })
        .unwrap();
        app.activate_saved_chat(&scope);
    }
}

#[test]
fn selection_explanation_links_back_to_original_area_without_adding_annotations() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let ctx = egui::Context::default();
    let paper = add(&mut app, "two-pages.pdf", 1);
    ready_reader(&mut app, &ctx, &paper);
    let page = frame(&mut app, &ctx, vec![])
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Mesh(m) if m.calc_bounds().height() > 600. => Some(m.calc_bounds()),
            _ => None,
        })
        .unwrap();
    let a = page.left_top() + egui::vec2(70., 80.);
    let b = a + egui::vec2(160., 2.);
    frame(&mut app, &ctx, pointer(a, true));
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(b)]);
    frame(&mut app, &ctx, pointer(b, false));
    app.ai.client.request = Arc::new(|_, _, _| Ok(fake_answer("本段解释示例")));
    frame(
        &mut app,
        &ctx,
        vec![super::features_v067::ctrl(egui::Key::E)],
    );
    drain_chat(&mut app);
    let original = app.ai.selection_source.clone();
    assert!(original.contains("Test"), "{}", app.notice);
    app.reader.as_mut().unwrap().view.go_to(1, None);
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    click_label(&mut app, &ctx, "原选区 [p.1]");
    expect_highlight(&mut app, &ctx, 1, &original);
}

#[test]
fn group_reference_reopens_private_cache_only_and_cannot_jump_to_personal_copy() {
    use super::groups::{await_state, host_lab, join};
    use crate::app::lan::Download;
    let main = TestProfile::create();
    let client = TestProfile::create();
    let mut host = host_lab(&main);
    let mut peer = join(&client, &host, "reader");
    let group = host.groups[0].id.clone();
    host.upload_files(&group, None, vec![fixture()]);
    await_state(&mut [&mut host, &mut peer], |a| {
        a.iter().all(|u| u.lan.papers.len() == 1)
    });
    let shared = peer.lan.papers[0].clone();
    peer.download_pdf(shared.clone(), Download::Collect);
    await_state(&mut [&mut host, &mut peer], |a| {
        a[1].papers.len() == 1 && a[1].lan.jobs.is_empty()
    });
    let personal = peer.papers[0].clone();
    peer.open_paper(&personal).unwrap();
    peer.download_pdf(shared.clone(), Download::Read);
    await_state(&mut [&mut host, &mut peer], |a| {
        a[1].reader
            .as_ref()
            .is_some_and(|r| r.view.group_id.is_some())
    });
    let context = format!("reader:group:{}:{}:{}", group, shared.id, shared.sha256);
    let path = peer.reader.as_ref().unwrap().view.pdf_path.clone();
    answer_from(&mut peer, "Methods", 2);
    peer.ask_with_history(
        context.clone(),
        "group".into(),
        Some(path.clone()),
        "methods".into(),
    );
    drain_chat(&mut peer);
    let seq = host.groups[0].last_seq;
    let link = active_link(&peer);
    peer.close_reader_tab(1);
    assert_eq!(peer.reader_tab_count(), 1);
    let ctx = egui::Context::default();
    ready_reader(&mut peer, &ctx, &personal);
    peer.follow_source(&context, link.clone());
    expect_highlight(&mut peer, &ctx, 2, "Methods");
    assert_eq!(
        peer.reader.as_ref().unwrap().view.room_id,
        Some(shared.id.clone())
    );
    assert!(peer.reader.as_ref().unwrap().personal_id.is_none());
    assert_eq!(peer.reader_tab_count(), 2);
    assert!(peer.lan.jobs.is_empty());
    assert_eq!(host.groups[0].last_seq, seq);
    for sql in [
        "SELECT count(*) FROM ai_turns",
        "SELECT count(*) FROM pdf_annotations",
        "SELECT count(*) FROM chat_messages",
    ] {
        assert_eq!(
            host.db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap(),
            0
        );
    }
    peer.close_reader_tab(1);
    peer.db
        .execute(
            "UPDATE group_papers SET local_cached_path='' WHERE id=?1",
            [shared.id],
        )
        .unwrap();
    peer.follow_source(&context, link);
    assert!(peer.sources.pending.is_none());
    assert!(peer.notice.contains("下载"));
    assert_eq!(peer.reader.as_ref().unwrap().personal_id, Some(personal.id));
    assert!(peer.reader.as_ref().unwrap().view.source.is_none());
    assert!(peer.lan.jobs.is_empty());
}

#[test]
fn note_inline_link_preserves_selection_and_ignores_typed_page_numbers() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let p = add(&mut app, "search-long.pdf", 1);
    app.app_mode = AppMode::Details;
    app.show_details_panel = true;
    app.select_for_edit(Some(p.clone())).unwrap();
    app.selected.as_mut().unwrap().notes = "手动写下 🧪 [p.2]".into();
    answer_from(&mut app, "TailMarker SPAD Calibration", 22);
    app.summarize(p.clone());
    drain_chat(&mut app);
    // Upstream previews Markdown before saving. Choose personal notes and
    // exercise the actual editable galley rather than the rendered preview.
    app.append_pending_summary().unwrap();
    app.notes_preview_mode = false;
    let ctx = egui::Context::default();
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    let positions = |app: &mut PaperApp| {
        let out = frame(app, &ctx, vec![]);
        out.shapes
            .iter()
            .find_map(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return None;
                };
                let text = t.galley.text();
                if !text.contains("【AI 论文总结】") {
                    return None;
                }
                let pos = |tag: &str| {
                    let idx = text[..text.find(tag).unwrap()].chars().count() + 2;
                    let c = egui::text::CCursor::new(idx);
                    let center = t.galley.pos_from_ccursor(c).center() + t.pos.to_vec2();
                    assert!(s.clip_rect.contains(center));
                    center
                };
                Some((pos("[p.2]"), pos("[p.22]")))
            })
            .unwrap()
    };
    let (manual, generated) = positions(&mut app);
    assert_eq!(app.sources.notes.inline.len(), 1);
    frame(&mut app, &ctx, pointer(manual, true));
    frame(&mut app, &ctx, pointer(manual, false));
    assert!(app.reader.is_none() && app.sources.pending.is_none());
    frame(&mut app, &ctx, pointer(manual, true));
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(generated)]);
    frame(&mut app, &ctx, pointer(generated, false));
    assert!(app.reader.is_none() && app.sources.pending.is_none());
    // Editing the earlier draft must recompute offsets after line wrapping.
    app.selected.as_mut().unwrap().notes.insert_str(
        0,
        "修改自己的笔记：先核对实验的条件与仪器参数，再复核表格中的结果。\n",
    );
    let (_, pos) = positions(&mut app);
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(pos)]);
    frame(&mut app, &ctx, pointer(pos, true));
    frame(&mut app, &ctx, pointer(pos, false));
    assert!(
        app.reader.is_some() || app.sources.pending.is_some(),
        "page label did not open"
    );
    expect_highlight(&mut app, &ctx, 22, "TailMarker SPAD Calibration");
    assert!(app.reader.is_none(), "notes links must not replace the library");
    assert_eq!(app.detached.len(), 1);
}

#[test]
fn wrapped_source_keeps_both_lines_in_view_at_narrow_width_without_changing_zoom() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let p = add(&mut app, "evidence-study.pdf", 1);
    let ctx = egui::Context::default();
    ready_reader(&mut app, &ctx, &p);
    app.language = Language::English;
    app.dark_mode = true;
    let r = &mut app.reader.as_mut().unwrap().view;
    r.fit_width = false;
    r.zoom = 1.13;
    r.right_tab = ReaderRightTab::AskAi;
    let key = format!("reader:personal:1:{}", p.file_hash);
    answer_from(&mut app, "No board measurements were taken.", 24);
    app.ask_with_history(
        key.clone(),
        String::new(),
        Some(p.pdf_path.clone().into()),
        "第 24 页".into(),
    );
    drain_chat(&mut app);
    let narrow = |app: &mut PaperApp| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1040., 680.),
                )),
                ..Default::default()
            },
            |ctx| app.draw_frame(ctx),
        )
    };
    for _ in 0..8 {
        narrow(&mut app);
    }
    app.follow_source(&key, active_link(&app));
    let until = Instant::now() + Duration::from_secs(16);
    let color = crate::reader::hex_to_color32("#69D7C0", 82);
    let mut frames = 0;
    loop {
        let output = narrow(&mut app);
        let view = &app.reader.as_ref().unwrap().view;
        let marks: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == color => Some((r.rect, s.clip_rect)),
                _ => None,
            })
            .collect();
        if !marks.is_empty() {
            frames += 1;
            if frames > 6 {
                assert_eq!(view.zoom, 1.13);
                assert_eq!(view.current_page, 23);
                let source = view.source.as_ref().unwrap();
                eprintln!(
                    "WRAPPED {:?} area={:?} offset={:?}",
                    marks, source.rects, view.viewport_offset
                );
                assert_eq!(marks.len(), source.rects.len());
                assert!(marks.len() > 1);
                assert!(
                    marks.iter().all(|(r, c)| c.contains_rect(*r)),
                    "part of the quote is clipped: {marks:?}"
                );
                break;
            }
        }
        assert!(Instant::now() < until, "missing quote: {}", app.notice);
        std::thread::sleep(Duration::from_millis(8));
    }
}

#[cfg(windows)]
#[test]
fn finished_scan_and_failed_location_release_windows_pdf_before_returning() {
    use crate::reader::{PdfTextReader, VerifiedPdf};
    let profile = TestProfile::create();
    fs::create_dir_all(&profile.0).unwrap();
    let path = profile.0.join("lock-check.pdf");
    fs::copy(fixture(), &path).unwrap();
    let cancel = AtomicBool::new(false);
    let open =
        || PdfTextReader::open(VerifiedPdf::open(&path, None, &cancel).unwrap(), &cancel).unwrap();
    let write = || fs::OpenOptions::new().write(true).open(&path);
    for _ in 0..12 {
        let reader = open();
        assert_eq!(reader.pages, 2);
        reader.page(0, &cancel).unwrap();
        assert_eq!(write().unwrap_err().raw_os_error(), Some(32));
        reader.page(1, &cancel).unwrap();
        drop(write().expect("scan handle retained after last page"));
        // Keep the Rust scanner alive: release must precede the final reply.
        drop(reader);
        let faulty = crate::evidence::Anchor {
            page: 0,
            first: 0,
            end: 6,
            digest: "a".repeat(64),
        };
        assert!(open()
            .locate(faulty, &cancel)
            .unwrap_err()
            .contains("不一致"));
        drop(write().expect("locator handle retained after failure"));
    }
}

#[test]
fn markdown_preview_discard_save_reopen_and_edit_keep_only_verified_sources() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    let p = add(&mut app, "search-long.pdf", 1);
    app.select_for_edit(Some(p.clone())).unwrap();
    answer_from(&mut app, "TailMarker SPAD Calibration", 22);
    app.summarize(p.clone());
    drain_chat(&mut app);
    app.open_summary_viewer(1);
    assert!(app
        .ai
        .summary_viewer_trace
        .as_ref()
        .is_some_and(|t| t.validate(&app.ai.summary_viewer_draft)));
    app.discard_pending_summary();
    assert!(!app.summary_path(1).exists());
    assert_eq!(
        app.db
            .query_row("SELECT count(*) FROM ai_note_sources", [], |r| r
                .get::<_, usize>(0))
            .unwrap(),
        0
    );
    app.summarize(p);
    drain_chat(&mut app);
    app.confirm_pending_summary().unwrap();
    assert!(app.selected.as_ref().unwrap().notes.is_empty());
    drop(app);
    let mut app = dir.open();
    app.open_summary_viewer(1);
    let trace = app.ai.summary_viewer_trace.as_ref().unwrap();
    assert_eq!(trace.links[0].target.page, 21);
    assert!(trace.validate(&app.ai.summary_viewer_draft));
    let rewritten = app.ai.summary_viewer_draft.replace("校准结果", "改写文字");
    assert_ne!(rewritten, app.ai.summary_viewer_draft);
    assert_eq!(rewritten.len(), app.ai.summary_viewer_draft.len());
    app.save_paper_summary(1, &rewritten).unwrap();
    assert!(app.ai.summary_viewer_trace.is_none());
    app.open_summary_viewer(1);
    assert!(app.ai.summary_viewer_trace.is_none());
    app.undo_last_summary().unwrap();
    assert!(app
        .ai
        .summary_viewer_trace
        .as_ref()
        .unwrap()
        .validate(&app.ai.summary_viewer_draft));
}

#[test]
fn saved_summary_modal_imports_local_markdown_file() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    app.language = Language::Chinese;
    let paper = add(&mut app, "search-long.pdf", 1);
    app.select_for_edit(Some(paper.clone())).unwrap();
    answer_from(&mut app, "TailMarker SPAD Calibration", 22);
    app.summarize(paper);
    drain_chat(&mut app);
    app.confirm_pending_summary().unwrap();
    app.open_summary_viewer(1);
    let ctx = egui::Context::default();
    let shown = wait_frame(&mut app, &ctx, |output| {
        let labels = labels(output);
        labels.iter().any(|label| label.trim() == "导入")
            && labels.iter().any(|label| label.trim() == "删除总结")
    });
    let modal_labels = labels(&shown);
    assert!(modal_labels.iter().any(|label| label.trim() == "导入"));
    assert!(!modal_labels.iter().any(|label| label.trim() == "插入"));
    assert!(!modal_labels
        .iter()
        .any(|label| label.contains("复制 Markdown")));
    let source = dir.0.join("imported-summary.md");
    fs::write(&source, "\u{feff}# 导入的总结\n\n来自本地 Markdown。").unwrap();
    app.import_summary_markdown_file(1, &source).unwrap();
    let imported = "# 导入的总结\n\n来自本地 Markdown。";
    assert_eq!(app.ai.summary_viewer_draft, imported);
    assert_eq!(app.read_paper_summary(1).unwrap(), imported);
    assert!(app.selected.as_ref().unwrap().notes.is_empty());
    drop(app);
    let reopened = dir.open();
    assert_eq!(reopened.read_paper_summary(1).unwrap(), imported);
}

#[test]
fn multi_select_context_menu_batches_actions_and_disables_single_only_items() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    app.language = Language::Chinese;
    app.show_details_panel = false;
    app.show_settings_modal = false;
    let first = add(&mut app, "two-pages.pdf", 1);
    let _second = add(&mut app, "search-long.pdf", 2);
    app.selected_ids = HashSet::from([1, 2]);
    app.selection_group = app.selected_collection;
    let ctx = egui::Context::default();
    let _ = frame(&mut app, &ctx, vec![]);
    let output = frame(&mut app, &ctx, vec![]);
    let title_pos = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == first.title => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("first paper title is visible");
    let secondary = |pressed| {
        vec![
            egui::Event::PointerMoved(title_pos),
            egui::Event::PointerButton {
                pos: title_pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    let _ = frame(&mut app, &ctx, secondary(true));
    let _ = frame(&mut app, &ctx, secondary(false));
    let menu = frame(&mut app, &ctx, vec![]);
    let menu_labels = labels(&menu);
    assert!(
        menu_labels
            .iter()
            .any(|label| label.trim() == "上传 2 篇到公开文库…"),
        "{menu_labels:?}"
    );
    assert!(
        menu_labels
            .iter()
            .all(|label| !label.contains("分享到群组")),
        "{menu_labels:?}"
    );
    let item_pos = |label: &str| {
        menu.shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text().trim() == label => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing context item {label}"))
    };
    let open_pos = item_pos("打开 PDF");
    let _ = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(open_pos)]);
    let _ = frame(&mut app, &ctx, pointer(open_pos, true));
    let _ = frame(&mut app, &ctx, pointer(open_pos, false));
    assert!(
        app.reader.is_none(),
        "open PDF must stay disabled while multiple papers are selected"
    );
    let _ = frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
    );
    app.selected_ids = HashSet::from([1, 2]);
    app.selection_group = app.selected_collection;
    let _ = frame(&mut app, &ctx, secondary(true));
    let _ = frame(&mut app, &ctx, secondary(false));
    let menu = frame(&mut app, &ctx, vec![]);
    let trash_pos = menu
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text().trim() == "移入回收站" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("move to trash context item");
    let _ = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(trash_pos)]);
    let _ = frame(&mut app, &ctx, pointer(trash_pos, true));
    let _ = frame(&mut app, &ctx, pointer(trash_pos, false));
    assert!(app.papers.is_empty(), "both selected papers must be trashed");
    assert!(app.selected_ids.is_empty());
    assert_eq!(
        app.db
            .query_row(
                "SELECT COUNT(*) FROM papers WHERE deleted_at IS NOT NULL",
                [],
                |row| row.get::<_, usize>(0)
            )
            .unwrap(),
        2
    );
}

#[test]
fn community_citations_and_private_bookmarks_never_redirect_to_a_personal_copy() {
    use crate::database::bookmarks::{Bookmark, Change};
    let dir = TestProfile::create();
    let mut app = dir.open();
    let paper = add(&mut app, "search-long.pdf", 1);
    let community = app.community.db.as_ref().unwrap();
    community
        .execute(
            "INSERT INTO public_pools(id,title,owner_id,owner_name,created_at)
         VALUES('pool-test','Research','owner','Owner','2026')",
            [],
        )
        .unwrap();
    community.execute(
        "INSERT INTO public_pool_papers(id,pool_id,sha256,pdf_path,title,contributor_id,contributor_name,created_at)
         VALUES('shared-test','pool-test',?1,?2,'Shared study','owner','Owner','2026')",
        params![paper.file_hash, paper.pdf_path],
    ).unwrap();
    app.community.reload_local(&app.identity.user_id);
    app.open_community_pdf(
        "shared-test",
        "Shared study",
        "",
        &paper.file_hash,
        &paper.pdf_path,
    )
    .unwrap();
    let (_, mut public, _) = app.detached.pop().unwrap();
    public.view.page_count = 24;
    public
        .bookmarks(
            &app.db,
            &app.identity.user_id,
            Some(Change::Add(Bookmark {
                page: 3,
                title: "Only in my community reader".into(),
            })),
        )
        .unwrap();
    let key = public.chat_key();
    assert!(key.starts_with("reader:community:shared-test:"));
    assert_eq!(public.view.bookmarks.len(), 1);
    drop(public);
    app.open_paper(&paper).unwrap();
    assert!(app.reader.as_ref().unwrap().view.bookmarks.is_empty());
    assert_ne!(app.reader.as_ref().unwrap().chat_key(), key);
    answer_from(&mut app, "TailMarker SPAD Calibration", 22);
    app.ask_with_history(
        key.clone(),
        "Shared study".into(),
        Some(PathBuf::from(&paper.pdf_path)),
        "TailMarker SPAD Calibration".into(),
    );
    drain_chat(&mut app);
    let link = active_link(&app);
    app.follow_source(&key, link.clone());
    let ctx = egui::Context::default();
    expect_highlight(&mut app, &ctx, 22, "TailMarker SPAD Calibration");
    let reading = app.reader.as_ref().unwrap();
    assert_eq!(reading.personal_id, None);
    assert_eq!(reading.view.community_id.as_deref(), Some("shared-test"));
    assert_eq!(reading.view.bookmarks[0].page, 3);
    assert_eq!(
        ai_history::page(&app.db, &app.identity.user_id, Some(&key), "", 0, 8)
            .unwrap()
            .len(),
        1
    );
    app.reader_actions(ReaderAction {
        detach: true,
        ..Default::default()
    })
    .unwrap();
    app.checkpoint_workspace().unwrap();
    drop(app);
    let mut app = super::features_v067::restored(&dir);
    assert_eq!(app.detached.len(), 1);
    assert_eq!(
        app.detached[0].1.view.community_id.as_deref(),
        Some("shared-test")
    );
    assert_eq!(app.detached[0].1.view.bookmarks[0].page, 3);
    app.community.db.as_ref().unwrap().execute(
        "UPDATE public_pools SET visibility='campus_verified', university='Other' WHERE id='pool-test'",[]
    ).unwrap();
    app.community.reload_local(&app.identity.user_id);
    app.follow_source(&key, link);
    assert!(app.sources.pending.is_none());
    assert!(app.reader.as_ref().unwrap().view.source.is_none());
    drop(app);
    let app = super::features_v067::restored(&dir);
    assert!(
        app.detached.is_empty(),
        "a restricted pool must not be reopened"
    );
    assert_eq!(app.reader.as_ref().unwrap().personal_id, Some(1));
}

#[test]
fn explicitly_appended_plain_summary_is_not_migrated_away_on_restart() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    let p = add(&mut app, "no-text.pdf", 1);
    app.select_for_edit(Some(p)).unwrap();
    app.ai.pending_summary = Some(Arc::new(intelligence::PendingSummary {
        paper_id: 1,
        created: crate::database::organize::stamp(&app.db, 1).unwrap(),
        text: "Text only [p.1]".into(),
        trace: None,
    }));
    app.append_pending_summary().unwrap();
    drop(app);
    let mut app = profile.open();
    let p = app.reader_paper(1).unwrap();
    assert!(p.notes.contains("Text only [p.1]"));
    assert!(!app.summary_path(1).exists());
    app.sources.notes.refresh(&app.db, &p).unwrap();
    assert!(app.sources.notes.visible.is_empty());
}

#[test]
fn personal_notes_use_the_shared_notion_editor_without_undo_summary() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    app.language = Language::Chinese;
    app.app_mode = AppMode::Details;
    app.show_details_panel = true;
    let paper = add(&mut app, "two-pages.pdf", 1);
    app.select_for_edit(Some(paper)).unwrap();
    app.selected.as_mut().unwrap().notes = "笔记内容".into();
    app.ai.last_summary_undo = Some((1, None));
    app.notes_preview_mode = false;
    let ctx = egui::Context::default();
    let shown = wait_frame(&mut app, &ctx, |output| {
        labels(output)
            .iter()
            .any(|label| label.contains("区块菜单"))
    });
    let shown_labels = labels(&shown);
    assert!(shown_labels.iter().any(|label| label.contains("笔记内容")));
    assert!(shown_labels.iter().any(|label| label.contains("区块菜单")));
    assert!(!shown_labels.iter().any(|label| label.contains("撤销总结")));
    assert!(!shown_labels.iter().any(|label| label.contains("插附件")));
}

#[test]
fn slash_key_opens_the_block_menu_and_inserts_a_heading_in_notes() {
    let dir = TestProfile::create();
    let mut app = dir.open();
    app.language = Language::Chinese;
    app.app_mode = AppMode::Details;
    app.show_details_panel = true;
    let paper = add(&mut app, "two-pages.pdf", 1);
    app.select_for_edit(Some(paper)).unwrap();
    app.selected.as_mut().unwrap().notes.clear();
    app.notes_preview_mode = false;
    let ctx = egui::Context::default();
    let output = frame(&mut app, &ctx, vec![]);
    let hint_pos = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if text.galley.text().contains("输入 / 打开区块菜单") =>
            {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("notes editor hint");
    let _ = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(hint_pos)]);
    let _ = frame(&mut app, &ctx, pointer(hint_pos, true));
    let _ = frame(&mut app, &ctx, pointer(hint_pos, false));
    let _ = frame(&mut app, &ctx, vec![egui::Event::Text("/".into())]);
    let menu = wait_frame(&mut app, &ctx, |output| {
        labels(output)
            .iter()
            .any(|label| label.trim() == "一级标题")
    });
    let menu_labels = labels(&menu);
    assert!(menu_labels.iter().any(|label| label.trim() == "一级标题"));
    assert!(menu_labels.iter().any(|label| label.trim() == "无序列表"));
    let _ = frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::ArrowDown, egui::Modifiers::NONE)],
    );
    let _ = frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
    );
    let _ = frame(&mut app, &ctx, vec![]);
    assert_eq!(app.selected.as_ref().unwrap().notes, "# ");
}
