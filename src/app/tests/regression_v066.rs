use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

fn sample_library() -> (TestProfile, PaperApp, egui::Context) {
    let dir = TestProfile::create();

    let mut app = dir.open();
    app.language = Language::English;
    app.db
        .execute_batch(
            "
    INSERT INTO papers (id,title,doi,notes,deleted_at) VALUES
    (1,'AlphaWork','10.0000/ABCD','alpha_saved',NULL),
    (2,'BetaWork','10.0000/abcd','beta_saved',NULL),
    (3,'GammaWork','','gamma_saved',NULL),
    (4,' GammaWork ','','four_saved',NULL),
    (5,'TrashWork','','trash_saved','2026-12-25');
    INSERT INTO collections(id,name,parent_id) VALUES (1,'Parent',NULL),(2,'Sub-A',1),(3,'Sub-B',1);
    INSERT INTO paper_collections(paper_id,collection_id) VALUES(1,2),(1,3);",
        )
        .unwrap();
    app.reload().unwrap();
    app.selected = app.papers.iter().find(|p| p.id == 1).cloned();
    let ctx = egui::Context::default();
    (dir, app, ctx)
}

fn locate(app: &mut PaperApp, ctx: &egui::Context, target: &str, last: bool) -> egui::Pos2 {
    for _ in 0..3 {
        frame(app, ctx, vec![]);
    }
    let out = frame(app, ctx, vec![]);
    let labels: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((
                t.galley.text().to_owned(),
                t.visual_bounding_rect().center(),
            )),
            _ => None,
        })
        .collect();
    let matches: Vec<_> = labels
        .iter()
        .filter(|(s, _)| s.trim() == target)
        .map(|(_, p)| *p)
        .collect();
    let pt = if last {
        matches.last()
    } else {
        matches.first()
    };
    *pt.unwrap_or_else(|| panic!("No label for {target}: {labels:?}"))
}
fn click(app: &mut PaperApp, ctx: &egui::Context, at: egui::Pos2) {
    frame(app, ctx, vec![egui::Event::PointerMoved(at)]);
    frame(app, ctx, pointer(at, true));
    frame(app, ctx, pointer(at, false));
    frame(app, ctx, vec![]);
}
fn by_label(app: &mut PaperApp, ctx: &egui::Context, s: &str, last: bool) {
    let at = locate(app, ctx, s, last);
    click(app, ctx, at);
}

fn click_row_box(app: &mut PaperApp, ctx: &egui::Context, title: &str) {
    let _ = locate(app, ctx, title, false);
    let out = frame(app, ctx, vec![]);
    let line = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if t.galley.text() == title && t.visual_bounding_rect().center().x < 950. =>
            {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    let choices: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r)
                if (r.rect.center().y - line.y).abs() < 11.0
                    && (9.0..=25.0).contains(&r.rect.width())
                    && (r.rect.height() - r.rect.width()).abs() < 1.5
                    && r.rect.center().x < line.x
                    && r.rect.center().x > 210.0 =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .collect();
    let hit = *choices.last().expect("visible checkbox");
    click(app, ctx, hit);
}

#[test]
fn trash_does_not_delete_a_hidden_checked_paper() {
    let (_dir, mut app, ctx) = sample_library();
    assert_eq!(
        app.db
            .query_row("SELECT COUNT(*) FROM papers WHERE pdf_path<>''", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap(),
        0
    );
    click_row_box(&mut app, &ctx, "AlphaWork");
    assert_eq!(
        app.selected_ids.iter().copied().collect::<Vec<_>>(),
        vec![1]
    );
    by_label(&mut app, &ctx, "Trash", false);
    assert!(app.show_trash);
    click_row_box(&mut app, &ctx, "TrashWork");
    let mut ids = app.selected_ids.iter().copied().collect::<Vec<_>>();
    ids.sort();
    assert_eq!(ids, vec![5]);
    // Upstream puts bulk actions inside the selection count menu.
    by_label(&mut app, &ctx, "1 selected", false);
    by_label(&mut app, &ctx, "Delete forever", false);
    assert!(app.pending_delete.is_some());
    by_label(&mut app, &ctx, "Delete forever", true);
    assert!(!app.pending_delete.is_some());
    let remaining: Vec<i64> = app
        .db
        .prepare("SELECT id FROM papers ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(remaining, vec![1, 2, 3, 4]);
}

#[test]
fn a_draft_survives_switching_without_becoming_a_save() {
    let (_dir, mut app, ctx) = sample_library();
    app.selected.as_mut().unwrap().notes = "alpha_unsaved".to_owned();
    assert!(app.selected_is_dirty());
    by_label(&mut app, &ctx, "BetaWork", false);
    assert_eq!(app.selected.as_ref().unwrap().id, 2);
    by_label(&mut app, &ctx, "AlphaWork", false);
    assert_eq!(app.selected.as_ref().unwrap().notes, "alpha_unsaved");
    assert!(app.selected_is_dirty());
    assert_eq!(
        app.db
            .query_row("SELECT notes FROM papers WHERE id=1", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "alpha_saved"
    );
    app.save_selected().unwrap();
    assert!(!app.selected_is_dirty());
}

#[test]
fn online_metadata_preserves_typed_fields_and_does_not_publish_drafts() {
    let (_dir, mut app, _ctx) = sample_library();
    let p = app.selected.as_mut().unwrap();
    p.authors = "Manual Author".to_owned();
    p.notes = "Still a draft".to_owned();
    app.apply_online_metadata(
        1,
        crate::pdf_tools::ScannedMetadata {
            authors: Some("Different Author".into()),
            year: Some("2025".into()),
            doi: Some("10.0000/other".into()),
            ..Default::default()
        },
    );
    let p = app.selected.as_ref().unwrap();
    assert_eq!(p.authors, "Manual Author");
    assert_eq!(p.doi, "10.0000/ABCD");
    assert_eq!(p.year, "2025");
    assert_eq!(p.notes, "Still a draft");
    let persisted: (String, String, String) = app
        .db
        .query_row(
            "SELECT authors,notes,year FROM papers WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(persisted, ("".into(), "alpha_saved".into(), "2025".into()));
}

#[test]
fn duplicate_badge_and_rows_share_normalized_keys() {
    let (_dir, mut app, _ctx) = sample_library();
    app.show_duplicates = true;
    app.reload().unwrap();
    let mut ids = app.papers.iter().map(|p| p.id).collect::<Vec<_>>();
    ids.sort();
    assert_eq!(ids, [1, 2, 3, 4]);
    assert_eq!(app.counts.duplicates, ids.len());
}

#[test]
fn collection_counts_unique_active_papers_including_descendants() {
    let (_dir, mut app, _ctx) = sample_library();
    app.selected_collection = Some(1);
    app.reload().unwrap();
    assert_eq!(app.papers.len(), 1);
    assert_eq!(app.counts.collections[&1], 1);
    assert_eq!(app.counts.collections[&2], 1);
    assert_eq!(app.counts.collections[&3], 1);
}
#[test]
fn delayed_chat_answer_returns_only_to_its_requesting_paper() {
    let (_dir, mut app, ctx) = sample_library();
    app.app_mode = AppMode::AskAi;
    app.show_details_panel = true;
    let send = Arc::new(AtomicBool::new(false));
    let send2 = send.clone();
    app.ai.client.request = Arc::new(move |_, _, _| {
        let deadline = Instant::now() + Duration::from_secs(6);
        while !send2.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(3));
        }
        Ok(
            serde_json::json!({"choices":[{"message":{"role":"assistant","content":"ONLY_ALPHA_SHOULD_HAVE_THIS"}}]}),
        )
    });
    let _ = frame(&mut app, &ctx, vec![]);
    app.ai.ask_question(
        "paper:1".into(),
        "AlphaWork".into(),
        None,
        "question about alpha".into(),
    );
    assert!(app.ai.job.is_some());
    by_label(&mut app, &ctx, "BetaWork", false);
    assert_eq!(app.selected.as_ref().unwrap().id, 2);
    let _ = frame(&mut app, &ctx, vec![]);
    assert_eq!(app.ai.chat_paper_key, "paper:2");
    send.store(true, Ordering::Release);
    let deadline = Instant::now() + Duration::from_secs(8);
    while app.ai.job.is_some() {
        frame(&mut app, &ctx, vec![]);
        std::thread::sleep(Duration::from_millis(3));
        assert!(Instant::now() < deadline);
    }
    let out = frame(&mut app, &ctx, vec![]);
    let rendered = out
        .shapes
        .iter()
        .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("ONLY_ALPHA")));
    assert!(!rendered);
    assert!(app.ai.chat_history.is_empty());
    by_label(&mut app, &ctx, "AlphaWork", false);
    let _ = frame(&mut app, &ctx, vec![]);
    assert_eq!(app.ai.chat_paper_key, "paper:1");
    assert_eq!(app.ai.chat_history.len(), 2);
    assert_eq!(
        app.ai.chat_history[1].content,
        "ONLY_ALPHA_SHOULD_HAVE_THIS"
    );
}

// Same Rust/SQLite reload path and distribution used to measure the 0.6.5 baseline.
// Compare medians externally, never gate correctness on a busy host's wall clock.
#[test]
fn duplicate_reload_benchmark() {
    let tmp = TestProfile::create();

    let mut app = tmp.open();
    app.db.execute_batch("
    WITH RECURSIVE nums(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM nums WHERE n<1000)
    INSERT INTO papers(id,title,doi,authors,abstract_text)
    SELECT n,'Paper '||n,'10.0000/NO'||(case when n%100=0 then n-1 else n end),'Lee, W','Paper details' FROM nums;
    ").unwrap();
    let mut normal = vec![];
    let mut dups = vec![];
    for _ in 0..3 {
        app.show_duplicates = false;
        let start = Instant::now();
        app.reload().unwrap();
        normal.push(start.elapsed().as_micros());
        assert_eq!(app.papers.len(), 1000);
        app.show_duplicates = true;
        let start = Instant::now();
        app.reload().unwrap();
        dups.push(start.elapsed().as_micros());
        assert_eq!(app.papers.len(), 20);
    }
    eprintln!(
        "BENCH app.reload synthetic N=1000 normal_us={normal:?} duplicate_us={dups:?} hits=20"
    );
}

#[test]
fn confirmed_batch_is_frozen_and_rechecked_before_any_file_removal() {
    let (dir, mut app, _ctx) = sample_library();
    let file = dir.0.join("papers").join("temporary.pdf");
    std::fs::write(&file, b"mock attachment").unwrap();
    app.db
        .execute(
            "UPDATE papers SET pdf_path=?1 WHERE id=5",
            [file.to_string_lossy()],
        )
        .unwrap();
    app.remove_to_trash(4).unwrap();
    app.remove_to_trash(3).unwrap();
    app.show_trash = true;
    app.reload().unwrap();
    app.selected_ids.extend([4, 5]);
    app.request_delete(None).unwrap();
    let request = app.pending_delete.take().unwrap();
    // The DB changes independently between displaying the prompt and clicking confirm.
    app.db
        .execute("UPDATE papers SET deleted_at=NULL WHERE id=4", [])
        .unwrap();
    assert!(app.delete_forever(request).is_err());
    assert!(file.is_file());
    assert_eq!(
        app.db
            .query_row("SELECT count(*) FROM papers", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        5
    );
    app.reload().unwrap();
    assert!(app.request_delete(Some(4)).is_err());
    app.request_delete(Some(5)).unwrap();
    let request = app.pending_delete.take().unwrap();
    app.selected_ids.insert(3);
    app.delete_forever(request).unwrap();
    assert!(!file.exists());
    assert_eq!(app.papers.iter().map(|p| p.id).collect::<Vec<_>>(), vec![3]);
}

#[test]
fn purge_retains_shared_files_source_paths_and_non_library_originals() {
    let (dir, mut app, _ctx) = sample_library();
    let shared = dir.0.join("papers/shared.pdf");
    let external = dir.0.join("outside.pdf");
    let source = dir.0.join("papers/source.pdf");
    for p in [&shared, &external, &source] {
        std::fs::write(p, b"test-only").unwrap();
    }
    app.db
        .execute(
            "UPDATE papers SET pdf_path=? WHERE id IN (1,5)",
            [shared.to_string_lossy()],
        )
        .unwrap();
    app.db
        .execute(
            "UPDATE papers SET pdf_path=? WHERE id=2",
            [external.to_string_lossy()],
        )
        .unwrap();
    app.db
        .execute(
            "UPDATE papers SET source_path=?1,pdf_path=?1 WHERE id=3",
            [source.to_string_lossy()],
        )
        .unwrap();
    app.remove_to_trash(2).unwrap();
    app.remove_to_trash(3).unwrap();
    app.show_trash = true;
    app.reload().unwrap();
    app.selected_ids.extend([1, 2, 3, 5]); // Including a hidden active record must not remove it.
    app.request_delete(None).unwrap();
    let request = app.pending_delete.take().unwrap();
    let _notice = app.delete_forever(request);
    assert!(app.papers.is_empty());
    for p in [&shared, &external, &source] {
        assert!(p.is_file());
    }
    assert_eq!(
        app.db
            .query_row("SELECT COUNT(*) FROM papers WHERE id=1", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn duplicate_keys_ignore_blanks_and_trashed_rows_and_preserve_scope() {
    let (_dir, mut app, _ctx) = sample_library();
    app.db.execute_batch(
        "INSERT INTO papers(id,title,doi) VALUES (6,'  ','  '),(7,CHAR(9),''),(8,'TrashWork',''),(9,' ALPHAWORK ','10.0000/abcd');"
    ).unwrap();
    app.show_duplicates = true;
    app.reload().unwrap();
    assert_eq!(app.counts.duplicates, 5);
    assert_eq!(app.papers.len(), 5);
    app.selected_collection = Some(1);
    app.reload().unwrap();
    assert_eq!(app.papers.len(), 1);
    assert_eq!(app.papers[0].id, 1);
    app.selected_collection = None;
    app.remove_to_trash(9).unwrap();
    app.remove_to_trash(1).unwrap();
    assert_eq!(app.counts.duplicates, 2);
    app.restore_from_trash(1).unwrap();
    assert_eq!(app.counts.duplicates, 4);
}

#[test]
fn deep_ancestors_count_members_once_even_when_the_parent_also_has_the_paper() {
    let (_dir, mut app, _ctx) = sample_library();
    app.db
        .execute_batch(
            "INSERT INTO paper_collections VALUES(1,1),(5,2);
         WITH RECURSIVE levels(i) AS (VALUES(4) UNION ALL SELECT i+1 FROM levels WHERE i<22)
         INSERT INTO collections(id,name,parent_id) SELECT i,'Level '||i,i-1 FROM levels;
         INSERT INTO paper_collections VALUES (2,22),(1,22);",
        )
        .unwrap();
    app.selected_collection = Some(1);
    app.reload().unwrap();
    assert_eq!(app.counts.collections[&1], 2);
    assert_eq!(app.counts.collections[&2], 1);
    assert_eq!(app.counts.collections[&3], 2);
    assert_eq!(app.papers.len(), 2);
    app.remove_to_trash(1).unwrap();
    assert_eq!(app.counts.collections[&1], 1);
    assert_eq!(app.papers.len(), 1);
}

fn drain_ai(app: &mut PaperApp, ctx: &egui::Context) {
    let until = Instant::now() + Duration::from_secs(8);
    while app.ai.job.is_some() {
        app.poll_ai(ctx);
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn chat_errors_clear_and_drafts_remain_scoped_to_their_own_context() {
    let (_dir, mut app, ctx) = sample_library();
    app.ai.client.request = Arc::new(|_, _, _| Err("error only for A".into()));
    app.ai.activate_chat("paper:1");
    app.ai.chat_draft = "draft for A".into();
    app.ai
        .ask_question("paper:1".into(), String::new(), None, "A question".into());
    app.ai.activate_chat("paper:2");
    app.ai.chat_draft = "draft for B".into();
    drain_ai(&mut app, &ctx);
    assert!(app.ai.chat_history.is_empty());
    assert!(!app.notice.contains("error only for A"));
    app.ai.activate_chat("paper:1");
    assert_eq!(app.ai.chat_draft, "draft for A");
    assert_eq!(app.ai.chat_history[1].role, "error");
    assert!(app.ai.chat_history[1].content.contains("only for A"));
    app.ai
        .ask_question("paper:1".into(), String::new(), None, "discard".into());
    app.ai.clear_chat();
    assert!(app.ai.job.is_none());
    app.poll_ai(&ctx);
    assert!(app.ai.chat_history.is_empty());
    app.ai.activate_chat("paper:2");
    assert_eq!(app.ai.chat_draft, "draft for B");
    app.ai.activate_chat("paper:1");
    assert!(app.ai.chat_history.is_empty());
}

#[test]
fn reader_and_group_keep_separate_chats_even_for_the_same_pdf() {
    let (_dir, mut app, ctx) = sample_library();
    let hash = "a".repeat(64);
    let own = format!("reader:personal:1:{hash}");
    let group = format!("reader:group:G:R:{hash}");
    app.ai.client.request = Arc::new(|_, _, _| {
        Ok(serde_json::json!({
            "choices":[{"message":{"role":"assistant","content":"Private context"}}]
        }))
    });
    app.ai
        .ask_question(own.clone(), "private note".into(), None, "A".into());
    app.ai.activate_chat(&group);
    drain_ai(&mut app, &ctx);
    assert!(app.ai.chat_history.is_empty());
    app.ai.activate_chat(&own);
    assert_eq!(
        app.ai.chat_history.last().unwrap().content,
        "Private context"
    );
    app.ai.explain("selection for A".into(), false, false);
    app.ai.activate_chat(&group);
    drain_ai(&mut app, &ctx);
    assert!(app.ai.selection_result.is_empty());
    app.ai.activate_chat(&own);
    assert_eq!(app.ai.selection_source, "selection for A");
    assert_eq!(app.ai.selection_result, "Private context");
    app.ai.forget_paper(1, &hash);
    app.ai.activate_chat(&own);
    assert!(app.ai.chat_history.is_empty());
}

fn select_id(app: &mut PaperApp, id: i64) {
    let row = app.papers.iter().find(|p| p.id == id).unwrap().clone();
    app.select_for_edit(Some(row)).unwrap();
}

#[test]
fn unsaved_changes_reopen_separately_from_committed_records_and_merge_with_new_links() {
    let (dir, mut app, _ctx) = sample_library();
    let paper = app.selected.as_mut().unwrap();
    paper.title = "Edited Title".into();
    paper.notes = "未提交的实验笔记".into();
    paper.tags = "SPAD, test".into();
    paper.collection_ids.retain(|id| *id != 2);
    select_id(&mut app, 2);
    app.selected.as_mut().unwrap().notes = "Independent draft".into();
    app.checkpoint_form().unwrap();
    app.db
        .execute("INSERT INTO paper_collections VALUES(1,1)", [])
        .unwrap();
    drop(app);
    let mut app = dir.open();
    select_id(&mut app, 1);
    let paper = app.selected.as_ref().unwrap();
    assert_eq!(paper.notes, "未提交的实验笔记");
    assert_eq!(paper.title, "Edited Title");
    assert_eq!(paper.collection_ids, [1, 3]);
    assert_eq!(
        app.papers.iter().find(|p| p.id == 1).unwrap().title,
        "AlphaWork"
    );
    app.save_selected().unwrap();
    assert!(database::drafts::load(&app.db, 1).unwrap().is_none());
    select_id(&mut app, 2);
    assert_eq!(app.selected.as_ref().unwrap().notes, "Independent draft");
    app.selected.as_mut().unwrap().notes = "beta_saved".into();
    app.checkpoint_form().unwrap();
    assert!(database::drafts::load(&app.db, 2).unwrap().is_none());
    drop(app);
    let mut app = dir.open();
    select_id(&mut app, 1);
    assert!(app.selected.as_ref().unwrap().tags.contains("SPAD"));
    assert!(!app.selected_is_dirty());
}

#[test]
fn leaving_a_form_or_creating_an_entry_keeps_notes_and_ai_appends_with_no_duplication() {
    let (_dir, mut app, _ctx) = sample_library();
    app.selected.as_mut().unwrap().notes = "Keep this draft".into();
    app.create_empty_paper().unwrap();
    let stamp = database::organize::stamp(&app.db, 1).unwrap();
    database::organize::save_summary(&mut app.db, 1, &stamp, "summary marker").unwrap();
    app.reload().unwrap();
    select_id(&mut app, 1);
    let p = app.selected.as_ref().unwrap();
    assert!(p.notes.contains("Keep this draft"));
    assert_eq!(p.notes.matches("summary marker").count(), 1);
    assert!(!app
        .papers
        .iter()
        .find(|p| p.id == 1)
        .unwrap()
        .notes
        .contains("Keep this draft"));
    app.save_selected().unwrap();
    assert_eq!(
        app.papers
            .iter()
            .find(|p| p.id == 1)
            .unwrap()
            .notes
            .matches("summary marker")
            .count(),
        1
    );
}

#[test]
fn failed_save_rolls_back_form_tags_and_collections_and_keeps_draft() {
    let (_dir, mut app, _ctx) = sample_library();
    let form = app.selected.as_mut().unwrap();
    form.title = "Uncommitted".into();
    form.notes = "Keep after error".into();
    form.tags = "test-tag".into();
    form.collection_ids = vec![1];
    app.checkpoint_form().unwrap();
    app.db
        .execute_batch(
            "CREATE TEMP TRIGGER fail_link BEFORE INSERT ON paper_collections
       BEGIN SELECT RAISE(ABORT, 'simulated failure'); END;",
        )
        .unwrap();
    assert!(app.save_selected().is_err());
    let saved = app
        .db
        .query_row("SELECT title,notes FROM papers WHERE id=1", [], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .unwrap();
    assert_eq!(saved, ("AlphaWork".into(), "alpha_saved".into()));
    assert_eq!(
        app.db
            .query_row(
                "SELECT COUNT(*) FROM paper_collections WHERE paper_id=1",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        2
    );
    assert_eq!(
        app.db
            .query_row(
                "SELECT COUNT(*) FROM paper_tags WHERE paper_id=1",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert!(database::drafts::load(&app.db, 1).unwrap().is_some());
    assert_eq!(app.selected.as_ref().unwrap().notes, "Keep after error");
}

#[test]
fn late_metadata_respects_edits_and_changes_to_the_lookup_identity() {
    let (_dir, mut app, _ctx) = sample_library();
    let answer = || crate::pdf_tools::ScannedMetadata {
        authors: Some("Network author".into()),
        journal: Some("Network journal".into()),
        year: Some("2024".into()),
        volume: Some("  ".into()),
        issue: Some("2".into()),
        ..Default::default()
    };
    app.lookup_start = app.selected.clone();
    app.selected.as_mut().unwrap().authors = "Typed while waiting".into();
    app.apply_online_metadata(1, answer());
    assert_eq!(
        app.selected.as_ref().unwrap().authors,
        "Typed while waiting"
    );
    let p = app.papers.iter().find(|p| p.id == 1).unwrap();
    assert_eq!(p.authors, "");
    assert_eq!(p.journal, "Network journal");
    assert_eq!(p.volume, "");
    app.lookup_start = app.selected.clone();
    app.selected.as_mut().unwrap().doi = "10.1234/changed".into();
    app.apply_online_metadata(
        1,
        crate::pdf_tools::ScannedMetadata {
            volume: Some("old DOI must not supply this".into()),
            ..Default::default()
        },
    );
    assert!(app.selected.as_ref().unwrap().volume.is_empty());
    app.apply_online_metadata(2, answer());
    assert_eq!(app.selected.as_ref().unwrap().id, 1);
    assert!(app
        .papers
        .iter()
        .find(|p| p.id == 2)
        .unwrap()
        .authors
        .is_empty());
}

#[test]
fn saved_metadata_cannot_overwrite_existing_text_or_a_deliberate_clear() {
    let (_dir, mut app, _ctx) = sample_library();
    let p = app.selected.as_mut().unwrap();
    p.journal = "User verified journal".into();
    p.authors = "Original name".into();
    p.abstract_text = "Hand-written abstract".into();
    app.save_selected().unwrap();
    app.selected.as_mut().unwrap().authors.clear();
    app.apply_online_metadata(
        1,
        crate::pdf_tools::ScannedMetadata {
            authors: Some("Another name".into()),
            journal: Some("Network journal".into()),
            abstract_text: Some("Different".into()),
            pages: Some("41-49".into()),
            ..Default::default()
        },
    );
    let p = app.selected.as_ref().unwrap();
    assert!(p.authors.is_empty());
    assert_eq!(p.journal, "User verified journal");
    assert_eq!(p.abstract_text, "Hand-written abstract");
    assert_eq!(p.pages, "41-49");
    let saved = app.papers.iter().find(|p| p.id == 1).unwrap();
    assert_eq!(saved.authors, "Original name");
    assert_eq!(saved.journal, "User verified journal");
    assert_eq!(saved.abstract_text, "Hand-written abstract");
}

#[test]
fn duplicate_view_work_does_not_scale_like_pairwise_scans() {
    use rusqlite::StatementStatus;
    let db = Connection::open_in_memory().unwrap();
    database::initialize(&db).unwrap();
    let mut steps = Vec::new();
    for n in [500, 1000, 2000] {
        db.execute("DELETE FROM papers", []).unwrap();
        db.execute(
            "WITH RECURSIVE nums(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM nums WHERE n<?1)
             INSERT INTO papers(id,title,doi)
             SELECT n,'Paper '||n,'10.0000/NO'||(case when n%100=0 then n-1 else n end)
             FROM nums",
            [n],
        )
        .unwrap();
        let mut statement = db
            .prepare("SELECT COUNT(*) FROM duplicate_paper_ids")
            .unwrap();
        let hits = statement.query_row([], |r| r.get::<_, i32>(0)).unwrap();
        assert_eq!(hits, 2 * n / 100);
        steps.push(statement.get_status(StatementStatus::VmStep) as i64);
    }
    eprintln!("BENCH duplicate view SQLite VM steps for 500/1000/2000 papers: {steps:?}");
    assert!(steps[0] > 0 && steps.windows(2).all(|pair| pair[1] < 3 * pair[0]));
}

#[test]
fn draft_follows_a_soft_deleted_then_restored_paper_and_is_purged_only_with_its_row() {
    let (_dir, mut app, _) = sample_library();
    app.selected.as_mut().unwrap().notes = "Transient".into();
    app.remove_to_trash(1).unwrap();
    app.show_trash = true;
    app.reload().unwrap();
    select_id(&mut app, 1);
    assert_eq!(app.selected.as_ref().unwrap().notes, "Transient");
    app.restore_from_trash(1).unwrap();
    app.show_trash = false;
    app.reload().unwrap();
    select_id(&mut app, 1);
    assert_eq!(app.selected.as_ref().unwrap().notes, "Transient");
    app.remove_to_trash(1).unwrap();
    app.show_trash = true;
    app.reload().unwrap();
    app.request_delete(Some(1)).unwrap();
    let request = app.pending_delete.take().unwrap();
    app.delete_forever(request).unwrap();
    assert!(database::drafts::load(&app.db, 1).unwrap().is_none());
}

#[test]
fn interrupted_checkpoint_never_discards_the_current_form() {
    let (_dir, mut app, _) = sample_library();
    app.selected.as_mut().unwrap().notes = "local edit".into();
    app.db
        .execute_batch(
            "CREATE TEMP TRIGGER reject_draft BEFORE INSERT ON paper_drafts
      BEGIN SELECT RAISE(ABORT, 'synthetic write error'); END;",
        )
        .unwrap();
    let next = app.papers.iter().find(|p| p.id == 2).cloned();
    assert!(app.select_for_edit(next).is_err());
    assert_eq!(app.selected.as_ref().unwrap().notes, "local edit");
    assert_eq!(app.selected.as_ref().unwrap().id, 1);
    app.db.execute_batch("DROP TRIGGER reject_draft").unwrap();
    select_id(&mut app, 2);
    select_id(&mut app, 1);
    assert_eq!(app.selected.as_ref().unwrap().notes, "local edit");
}

#[test]
fn batch_metadata_respects_live_and_saved_drafts_and_skips_changed_lookup_keys() {
    let (_dir, mut app, _ctx) = sample_library();
    let one = app.reader_paper(1).unwrap();
    let two = app.reader_paper(2).unwrap();
    let result = || crate::pdf_tools::ScannedMetadata {
        title: Some("Online title".into()),
        authors: Some("Online author".into()),
        year: Some("2026".into()),
        doi: Some("10.0000/overwritten".into()),
        ..Default::default()
    };
    app.selected.as_mut().unwrap().authors = "typed author".into();
    app.select_for_edit(Some(two.clone())).unwrap();
    app.selected.as_mut().unwrap().authors = "live author".into();
    app.selected.as_mut().unwrap().notes = "draft only".into();
    for original in [&one, &two] {
        assert!(app.apply_batch_paper_metadata(original, result()).unwrap());
        let row = app.reader_paper(original.id).unwrap();
        assert_eq!(row.year, "2026");
        assert_eq!(row.doi, original.doi);
        assert_eq!(row.title, original.title);
        assert!(row.authors.is_empty());
        assert_eq!(row.notes, original.notes);
    }
    assert_eq!(app.selected.as_ref().unwrap().authors, "live author");
    assert_eq!(app.selected.as_ref().unwrap().notes, "draft only");
    app.reload().unwrap();
    app.select_for_edit(Some(app.reader_paper(1).unwrap()))
        .unwrap();
    assert_eq!(app.selected.as_ref().unwrap().authors, "typed author");
    assert_eq!(app.selected.as_ref().unwrap().year, "2026");
    app.selected.as_mut().unwrap().title = "Retargeted".into();
    assert!(!app
        .apply_batch_paper_metadata(
            &one,
            crate::pdf_tools::ScannedMetadata {
                journal: Some("Old match".into()),
                ..Default::default()
            }
        )
        .unwrap());
    assert!(app.reader_paper(1).unwrap().journal.is_empty());
}
