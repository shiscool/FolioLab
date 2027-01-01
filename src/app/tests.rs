use super::*;
mod ai_flow;
mod evidence_v070;
mod features_v067;
mod groups;
mod regression_v066;

struct TestProfile(PathBuf);

impl TestProfile {
    fn create() -> Self {
        Self(std::env::temp_dir().join(format!("lpv-test-{}", uuid::Uuid::new_v4())))
    }

    fn open(&self) -> PaperApp {
        PaperApp::open_library(self.0.clone()).unwrap()
    }
}

impl Drop for TestProfile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn collection_views_render_short_names_and_group_only_parent_papers() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.language = Language::English;
    app.sidebar_collapsed = true;
    app.show_details_panel = false;
    app.show_settings_modal = false;
    app.db
        .execute_batch(
            "INSERT INTO collections(id, name, parent_id) VALUES
                (1, 'Optics', NULL), (2, 'Optics / Lasers', 1),
                (3, 'Optics-Imaging', 1), (4, 'Lasers / Pulses', 2);
             INSERT INTO papers(id, title) VALUES
                (1, 'Shared study'), (2, 'Nested study'), (3, 'Parent study');
             INSERT INTO paper_collections(paper_id, collection_id) VALUES
                (1, 1), (1, 2), (1, 3), (1, 4), (2, 4), (3, 1);",
        )
        .unwrap();
    app.reload().unwrap();
    for name in [
        "Optics / Lasers",
        "Optics/ Lasers",
        "Optics - Lasers",
        "Optics-Lasers",
        "Optics / Old / Lasers ",
        "Legacy / Lasers",
    ] {
        let child = Collection {
            id: 2,
            name: name.into(),
            parent_id: Some(1),
        };
        assert_eq!(app.collection_display_name(&child), "Lasers");
    }

    let ctx = egui::Context::default();
    let sidebar_target = std::cell::Cell::new(None);
    let parent_row = std::cell::Cell::new(None);
    let header_pos = std::cell::Cell::new(None);
    let render = |app: &mut PaperApp, events| {
        let frame = ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 900.),
                )),
                ..Default::default()
            },
            |ctx| app.draw_frame(ctx),
        );
        frame
            .shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                egui::Shape::Text(text) => {
                    if text.galley.text() == "Optics" {
                        sidebar_target.set(Some(text.pos + egui::vec2(5., 5.)));
                    }
                    if text.galley.text() == "Parent study" {
                        parent_row.set(Some(text.pos + egui::vec2(5., 5.)));
                    }
                    if text.galley.text() == "Lasers" {
                        header_pos.set(Some(text.pos + egui::vec2(5., 5.)));
                    }
                    Some(text.galley.text().to_owned())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let flat = render(&mut app, vec![]);
    assert_eq!(flat.iter().filter(|s| *s == "Shared study").count(), 1);
    assert!(!flat
        .iter()
        .any(|s| matches!(s.as_str(), "Optics" | "Lasers" | "Imaging" | "Direct")));

    app.selected_collection = Some(1);
    let grouped = render(&mut app, vec![]);
    for label in [
        "Optics",
        "Lasers",
        "Imaging",
        "Pulses",
        "Nested study",
        "Parent study",
    ] {
        assert_eq!(
            grouped.iter().filter(|s| *s == label).count(),
            1,
            "{grouped:?}"
        );
    }
    assert_eq!(grouped.iter().filter(|s| *s == "Shared study").count(), 4);
    assert!(!grouped
        .iter()
        .any(|s| s.contains("Optics /") || s == "Direct"));

    let click_header = |app: &mut PaperApp| {
        let pos = header_pos.get().unwrap();
        for pressed in [true, false] {
            render(
                app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    };
    click_header(&mut app);
    let collapsed = render(&mut app, vec![]);
    assert!(!collapsed.iter().any(|s| s == "Nested study"));
    assert_eq!(collapsed.iter().filter(|s| *s == "Shared study").count(), 2);

    click_header(&mut app);
    assert!(render(&mut app, vec![]).iter().any(|s| s == "Nested study"));

    // Drag the direct-only paper onto the Lasers group.
    let from = parent_row.get().unwrap();
    let to = header_pos.get().unwrap();
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    render(
        &mut app,
        vec![egui::Event::PointerMoved(from), button(from, true)],
    );
    render(&mut app, vec![egui::Event::PointerMoved(to)]);
    render(&mut app, vec![button(to, false)]);
    assert_eq!(
        app.papers
            .iter()
            .find(|p| p.id == 3)
            .unwrap()
            .collection_ids,
        vec![2]
    );

    assert!(app.notice.contains("Optics / Lasers"));
    app.notice.clear();
    app.selected_collection = Some(3);
    let child = render(&mut app, vec![]);
    assert!(child.iter().any(|s| s == "Imaging"));
    assert!(!child.iter().any(|s| s.contains("Optics") || s == "Direct"));
    assert!(child.iter().any(|s| s == "Shared study"));

    app.sidebar_collapsed = false;
    app.sidebar_collections_open = true;
    app.selected_collection = None;
    render(&mut app, vec![]);
    parent_row.set(None);
    sidebar_target.set(None);
    render(&mut app, vec![]);
    let from = parent_row.get().unwrap();
    let to = sidebar_target.get().unwrap();
    render(
        &mut app,
        vec![egui::Event::PointerMoved(from), button(from, true)],
    );
    render(&mut app, vec![egui::Event::PointerMoved(to)]);
    assert!(
        egui::DragAndDrop::payload::<DragPapers>(&ctx).is_some(),
        "drag from {from:?} to {to:?}"
    );
    render(&mut app, vec![egui::Event::PointerMoved(to)]);
    render(&mut app, vec![button(to, false)]);
    assert_eq!(
        app.papers
            .iter()
            .find(|p| p.id == 3)
            .unwrap()
            .collection_ids,
        vec![1, 2]
    );
}

#[test]
fn edit_save_reopen_keeps_details_collections_and_citations() {
    let profile = TestProfile::create();
    {
        let mut app = profile.open();
        app.create_empty_paper().unwrap();
        app.new_collection = "Photon counting".into();
        app.add_collection().unwrap();
        let paper = app.selected.as_mut().unwrap();
        paper.title = "单光子成像".into();
        paper.authors = "Zhang, Mei".into();
        paper.notes = "my working notes".into();
        paper.tags = "SPAD, camera".into();
        paper.collection_ids = vec![app.collections[0].id];
        let id = paper.id;
        app.save_selected().unwrap();
        app.save_doc_registry("test.docx", &HashMap::from([(id, 3)]), false)
            .unwrap();
        app.target_engine = TargetEngine::MsWord;
        app.save_prefs();
    }
    let app = profile.open();
    let paper = app.selected.as_ref().unwrap();
    assert_eq!(paper.title, "单光子成像");
    assert_eq!(paper.notes, "my working notes");
    assert_eq!(paper.collection_ids, vec![app.collections[0].id]);
    assert_eq!(app.tags.len(), 2);
    assert_eq!(app.target_engine, TargetEngine::MsWord);
    assert_eq!(app.load_doc_registry("test.docx").get(&paper.id), Some(&3));
    assert!(endnote_enw_for(paper).contains("单光子成像"));
}

#[test]
fn library_frames_draw_in_both_themes_and_all_three_modes() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.create_empty_paper().unwrap();
    let ctx = egui::Context::default();
    for dark in [false, true] {
        app.dark_mode = dark;
        for mode in [AppMode::Details, AppMode::InsertCitation] {
            app.app_mode = mode;
            app.show_settings_modal = false;
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 800.0),
                    )),
                    ..Default::default()
                },
                |ctx| app.draw_frame(ctx),
            );
            assert!(frame.shapes.len() > 10);
            if let Some(panel) = egui::panel::PanelState::load(&ctx, egui::Id::new("collections")) {
                assert!(
                    panel.rect.width() <= app.left_sidebar_width + 0.5,
                    "left sidebar overflowed exact_width ({} > {}), which would leave an unpainted gap!",
                    panel.rect.width(),
                    app.left_sidebar_width
                );
            }
        }
        app.show_settings_modal = true;
        for tab in [
            SettingsTab::General,
            SettingsTab::Profile,
            SettingsTab::WordCraft,
            SettingsTab::EndNote,
            SettingsTab::Ai,
            SettingsTab::Storage,
        ] {
            app.settings_tab = tab;
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 800.0),
                    )),
                    ..Default::default()
                },
                |ctx| app.draw_frame(ctx),
            );
            assert!(frame.shapes.len() > 10);
            if let Some(panel) = egui::panel::PanelState::load(&ctx, egui::Id::new("collections")) {
                assert!(
                    panel.rect.width() <= app.left_sidebar_width + 0.5,
                    "left sidebar overflowed exact_width ({} > {}), which would leave an unpainted gap!",
                    panel.rect.width(),
                    app.left_sidebar_width
                );
            }
        }
    }
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/two-pages.pdf")
}

fn frame(app: &mut PaperApp, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440., 900.),
            )),
            events,
            ..Default::default()
        },
        |ctx| app.draw_frame(ctx),
    )
}

fn pointer(pos: egui::Pos2, pressed: bool) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

#[test]
fn import_double_click_annotate_and_reopen_preserve_page_and_author() {
    use crate::reader::ReaderAction;
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.language = Language::English;
    let identity = app.identity.clone();
    let ctx = egui::Context::default();
    app.queue_import(vec![fixture(), fixture()]);
    let until = Instant::now() + Duration::from_secs(15);
    while app.import_rx.is_some() {
        app.poll_import(&ctx);
        assert!(Instant::now() < until, "import did not finish");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.papers.len(), 1, "{}", app.notice);
    frame(&mut app, &ctx, vec![]);
    let output = frame(&mut app, &ctx, vec![]);
    let point = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == app.papers[0].title => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("visible paper");
    for _ in 0..2 {
        frame(&mut app, &ctx, pointer(point, true));
        frame(&mut app, &ctx, pointer(point, false));
    }
    assert!(
        app.reader.is_none() && app.detached.len() == 1,
        "double click must open a standalone reader window"
    );
    app.detached.clear();
    app.focus_viewport = None;
    // Keep exercising annotation persistence through the in-window reader API.
    app.open_paper(&app.papers[0].clone()).unwrap();
    assert!(app.reader.is_some());
    let hash = app.reader.as_ref().unwrap().view.paper_sha256.clone();
    assert_eq!(hash, pdf_tools::file_hash(&fixture()).unwrap());
    if cfg!(all(windows, target_arch = "x86_64")) || std::env::var_os("LPV_TEST_PDFIUM").is_some() {
        let deadline = Instant::now() + Duration::from_secs(10);
        let page = loop {
            let output = frame(&mut app, &ctx, vec![]);
            if let Some(rect) = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Mesh(m) if m.calc_bounds().height() > 600. => Some(m.calc_bounds()),
                _ => None,
            }) {
                break rect;
            }
            assert!(Instant::now() < deadline, "PDF image missing");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(app.reader.as_ref().unwrap().view.page_count, 2);
        let a = page.left_top() + egui::vec2(70., 80.);
        let b = a + egui::vec2(160., 2.);
        // In default Browse (Pan) mode, dragging selects text; pressing Ctrl+H applies highlight
        frame(&mut app, &ctx, pointer(a, true));
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(b)]);
        frame(&mut app, &ctx, pointer(b, false));
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::H,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
        );
        assert_eq!(
            app.reader.as_ref().unwrap().annotations.len(),
            1,
            "browse select + Ctrl+H creates highlight"
        );
        // Ctrl+Z undoes, Ctrl+Y redoes
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::Z,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
        );
        assert_eq!(
            app.reader.as_ref().unwrap().annotations.len(),
            0,
            "Ctrl+Z undoes highlight"
        );
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::Y,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }],
        );
        let marks = &app.reader.as_ref().unwrap().annotations;
        assert_eq!(marks.len(), 1, "Ctrl+Y redoes highlight");
        assert!(marks[0].selected_text.contains("Test"), "{:?}", marks[0]);
    }
    let annotation = crate::models::PdfAnnotation {
        id: uuid::Uuid::new_v4().to_string(),
        paper_sha256: hash.clone(),
        group_id: None,
        page_index: 1,
        kind: "note".into(),
        color: "#FDE047".into(),
        rects: vec![crate::models::NormRect {
            x: 0.2,
            y: 0.2,
            w: 0.02,
            h: 0.02,
        }],
        selected_text: String::new(),
        comment: "Recheck method".into(),
        author_id: identity.user_id.clone(),
        author_name: identity.user_name.clone(),
        author_color: identity.user_color.clone(),
        version: 1,
        updated_at: crate::models::now(),
        deleted_at: None,
    };
    app.reader_actions(ReaderAction {
        new_annotation: Some(annotation.clone()),
        page_changed: Some(1),
        close_reader: true,
        ..Default::default()
    })
    .unwrap();
    drop(app);
    let mut app = profile.open();
    assert_eq!(app.identity.user_id, identity.user_id);
    let paper = app.papers[0].clone();
    assert_eq!(paper.current_page, 2);
    assert_eq!(paper.reading_status, "Reading");
    app.open_paper(&paper).unwrap();
    let reader = app.reader.as_ref().unwrap();
    assert_eq!(reader.view.current_page, 1);
    assert_eq!(reader.annotations.last().unwrap().comment, "Recheck method");
    app.reader_actions(ReaderAction {
        delete_annotation_id: Some(annotation.id.clone()),
        ..Default::default()
    })
    .unwrap();
    assert!(database::annotations(&app.db, &hash, None)
        .unwrap()
        .iter()
        .all(|a| a.id != annotation.id));
}

fn click_named(app: &mut PaperApp, ctx: &egui::Context, label: &str) {
    let _ = frame(app, ctx, vec![]);
    let seen = frame(app, ctx, vec![]);
    let point = seen
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .min_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap_or_else(|| panic!("not found: {label}"));
    let _ = frame(app, ctx, vec![egui::Event::PointerMoved(point)]);
    let _ = frame(app, ctx, pointer(point, true));
    let _ = frame(app, ctx, pointer(point, false));
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn mouse_tools_write_all_five_kinds_and_edit_a_sticky_note() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.language = Language::English;
    let ctx = egui::Context::default();
    app.queue_import(vec![fixture()]);
    let deadline = Instant::now() + Duration::from_secs(12);
    while app.import_rx.is_some() {
        app.poll_import(&ctx);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    app.open_paper(&app.papers[0].clone()).unwrap();
    let page = loop {
        let output = frame(&mut app, &ctx, vec![]);
        if let Some(rect) = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Mesh(m) if m.calc_bounds().height() > 600. => Some(m.calc_bounds()),
            _ => None,
        }) {
            break rect;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    };
    for (button, kind, y) in [
        ("Highlight", "highlight", 72.),
        ("Underline", "underline", 134.),
        ("Strike", "strikeout", 156.),
        ("Area", "area", 216.),
    ] {
        click_named(&mut app, &ctx, button);
        let start = page.left_top() + egui::vec2(61., y);
        let end = start + egui::vec2(120., if kind == "area" { 60. } else { 1. });
        let _ = frame(&mut app, &ctx, pointer(start, true));
        let _ = frame(&mut app, &ctx, vec![egui::Event::PointerMoved(end)]);
        let _ = frame(&mut app, &ctx, pointer(end, false));
        assert!(
            app.reader
                .as_ref()
                .unwrap()
                .annotations
                .iter()
                .any(|a| a.kind == kind),
            "{kind}"
        );
    }
    click_named(&mut app, &ctx, "Note");
    let point = page.left_top() + egui::vec2(225., 330.);
    frame(&mut app, &ctx, pointer(point, true));
    frame(&mut app, &ctx, pointer(point, false));
    app.reader.as_mut().unwrap().view.note_draft = "draft".into();
    click_named(&mut app, &ctx, "Save");
    let reader = app.reader.as_ref().unwrap();
    assert_eq!(reader.annotations.len(), 5);
    let mut note = reader
        .annotations
        .iter()
        .find(|a| a.kind == "note")
        .unwrap()
        .clone();
    assert_eq!(note.comment, "draft");
    note.comment = "revised".into();
    note.version += 1;
    app.reader_actions(crate::reader::ReaderAction {
        new_annotation: Some(note),
        close_reader: true,
        ..Default::default()
    })
    .unwrap();
    drop(app);
    let mut app = profile.open();
    app.open_paper(&app.papers[0].clone()).unwrap();
    let marks = &app.reader.as_ref().unwrap().annotations;
    assert_eq!(marks.len(), 5);
    assert!(marks
        .iter()
        .any(|a| a.kind == "note" && a.comment == "revised" && a.version == 2));
}

#[test]
fn batch_enrich_scopes_and_legacy_summary_migration() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.db
        .execute(
            "INSERT INTO papers(id, title, authors, year, journal, doi, abstract_text, notes)
             VALUES (1, 'Complete Paper Title', 'Alice; Bob', '2025', 'CVPR', '10.1000/test', 'Long abstract text here.', 'my note\n\n【AI 论文总结】\n## 1. Summary'),
                    (2, 'orcid_button-web', '', '2025', '', '', '', '')",
            [],
        )
        .unwrap();
    app.new_collection = "Vision".into();
    app.add_collection().unwrap();
    let cid = app.collections[0].id;
    app.db
        .execute(
            "INSERT INTO paper_collections(paper_id, collection_id) VALUES (2, ?1)",
            [cid],
        )
        .unwrap();
    drop(app);

    let mut app = profile.open();
    assert!(!app.ai.summary_paper_ids.contains(&1));
    assert!(app.read_paper_summary(1).is_none());
    assert_eq!(
        app.papers.iter().find(|p| p.id == 1).unwrap().notes,
        "my note\n\n【AI 论文总结】\n## 1. Summary"
    );

    // Default skip_complete = true skips paper 1 (complete) and keeps paper 2 (incomplete)
    assert!(app.batch_enrich_skip_complete);
    let all_pending = app.papers_for_batch_enrich(&BatchEnrichScope::All);
    assert_eq!(all_pending.len(), 1);
    assert_eq!(all_pending[0].id, 2);

    // Disabling skip_complete returns both papers in All scope
    app.batch_enrich_skip_complete = false;
    assert_eq!(app.papers_for_batch_enrich(&BatchEnrichScope::All).len(), 2);
    let col_papers = app.papers_for_batch_enrich(&BatchEnrichScope::Collection(cid));
    assert_eq!(col_papers.len(), 1);
    assert_eq!(col_papers[0].id, 2);
}

#[test]
fn collection_transfer_and_paste_preserve_unrelated_links() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.db.execute_batch("INSERT INTO collections(id,name,parent_id) VALUES (1,'A',NULL),(2,'A / B',1),(3,'C',NULL);
        INSERT INTO papers(id,title) VALUES(1,'Study'),(2,'Second');
        INSERT INTO paper_collections VALUES(1,2),(2,2);").unwrap();
    app.reload().unwrap();
    let mut batch = DragPapers {
        paper_ids: vec![1, 2],
        source_collection: None,
    };
    app.transfer_papers(&batch, 1, false);
    assert!(app.papers.iter().all(|p| p.collection_ids.len() == 2));
    batch.source_collection = Some(2);
    app.transfer_papers(&batch, 3, false);
    assert!(app.papers.iter().all(|p| p.collection_ids.contains(&1)
        && p.collection_ids.contains(&3)
        && !p.collection_ids.contains(&2)));
    app.selected_ids.extend([1, 2]);
    let ctx = egui::Context::default();
    let key = |app: &mut PaperApp, event| {
        let _ = ctx.run(
            egui::RawInput {
                events: vec![event],
                ..Default::default()
            },
            |ctx| app.paper_shortcuts(ctx),
        );
    };
    key(&mut app, egui::Event::Copy);
    app.selected_collection = Some(2);
    app.selected_ids.clear();
    key(&mut app, egui::Event::Paste("Study".into()));
    assert_eq!(app.selected.as_ref().unwrap().id, 1);
    assert_eq!(app.scroll_to_paper_id, Some(1));
    assert_eq!(app.papers.len(), 2);
    assert!(app.papers.iter().all(|p| p.collection_ids.len() == 3));
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_frame(ctx));
    assert_eq!(app.scroll_to_paper_id, None);
}

#[test]
fn scoped_dedup_requires_direct_manual_choices_and_skips_deleted_and_outside() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.db.execute_batch("INSERT INTO collections(id,name,parent_id) VALUES (1,'A',NULL),(2,'B',1),(3,'C',2),(4,'D',NULL);
        INSERT INTO papers(id,title,doi,authors) VALUES
        (1,'Original','DOI','Alice'),(2,'same','doi',''),(3,' SAME ','',''),(4,'Same','',''),(5,'same','',''),
        (6,'','',''),(7,'   ','',''),(8,'Pair','',''),(9,'Pair','','');
        UPDATE papers SET deleted_at='old' WHERE id=5;
        INSERT INTO paper_collections VALUES(1,1),(2,2),(3,3),(3,4),(4,4),(5,1),(6,1),(7,1),(8,1),(9,2);").unwrap();
    app.selected_collection = Some(1);
    app.reload().unwrap();
    app.scan_duplicates().unwrap();
    let plan = app.dedup_plan.as_mut().unwrap();
    assert_eq!(plan.groups.len(), 3);
    assert!(plan
        .groups
        .iter()
        .all(|g| g.recycle.is_empty() && g.ids.len() == 2));
    for g in &mut plan.groups {
        if g.keep == 1 || g.keep == 9 {
            g.recycle.insert(g.ids[1]);
        }
    }
    assert_eq!(app.papers.len(), 7);
    app.confirm_dedup().unwrap();
    let ids: HashSet<_> = app.papers.iter().map(|p| p.id).collect();
    assert_eq!(ids, HashSet::from([1, 3, 6, 7, 9]));
    assert_eq!(
        app.papers
            .iter()
            .find(|p| p.id == 1)
            .unwrap()
            .collection_ids
            .len(),
        2
    );
    assert_eq!(
        app.db
            .query_row(
                "SELECT count(*) FROM papers WHERE deleted_at IS NOT NULL AND id IN (2,3,8)",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        2
    );
    assert_eq!(
        app.db
            .query_row(
                "SELECT count(*) FROM papers WHERE id=4 AND deleted_at IS NULL",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
    app.scan_duplicates().unwrap();
    assert!(app.dedup_plan.is_none());
}

#[test]
fn undo_batch_preserves_preexisting_destination_and_root_links() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.db
        .execute_batch(
            "INSERT INTO collections(id,name) VALUES(1,'A'),(2,'B');
        INSERT INTO papers(id,title) VALUES(1,'First'),(2,'Second');
        INSERT INTO paper_collections VALUES(1,1),(1,2),(2,1);",
        )
        .unwrap();
    let batch = DragPapers {
        source_collection: Some(1),
        paper_ids: vec![1, 2],
    };
    app.transfer_papers(&batch, 2, false);
    app.undo_move().unwrap();
    app.remove_membership(&batch).unwrap();
    assert!(app.papers.iter().all(|p| !p.collection_ids.contains(&1)));
    app.undo_move().unwrap();
    assert_eq!(
        app.papers
            .iter()
            .find(|p| p.id == 1)
            .unwrap()
            .collection_ids,
        vec![1, 2]
    );
    assert_eq!(
        app.papers
            .iter()
            .find(|p| p.id == 2)
            .unwrap()
            .collection_ids,
        vec![1]
    );
}

#[test]
fn folder_select_all_sort_and_marquee() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.language = Language::English;
    app.show_details_panel = false;
    app.show_settings_modal = false;
    app.db.execute_batch("INSERT INTO collections(id,name,parent_id) VALUES(1,'Root',NULL),(2,'Child',1);
        INSERT INTO papers(id,title,authors) VALUES(1,'First','Zed'),(2,'Second','Bea'),(3,'Third','Amy');
        INSERT INTO paper_collections VALUES(1,1),(2,1),(3,2);").unwrap();
    app.selected_collection = Some(1);
    let ctx = egui::Context::default();
    frame(&mut app, &ctx, vec![]);
    let mut input = egui::RawInput::default();
    input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(1440., 900.),
    ));
    input.modifiers = egui::Modifiers::COMMAND;
    input.events.push(egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: input.modifiers,
    });
    let _ = ctx.run(input, |ctx| app.draw_frame(ctx));
    assert_eq!(app.selected_ids, HashSet::from([1, 2]));
    app.selected_ids.clear();
    let find = |out: &egui::FullOutput, name: &str| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == name => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {name}"))
    };
    let out = frame(&mut app, &ctx, vec![]);
    let author = find(&out, tr(app.language, "authors"));
    frame(&mut app, &ctx, pointer(author, true));
    frame(&mut app, &ctx, pointer(author, false));
    let out = frame(&mut app, &ctx, vec![]);
    assert_eq!(app.sort_order, SortOrder::Authors);
    assert_eq!(app.papers[0].authors, "Amy");
    let from = find(&out, "Bea");
    let to = find(&out, "Zed") + egui::vec2(24., 0.);
    frame(&mut app, &ctx, pointer(from, true));
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(to)]);
    frame(&mut app, &ctx, pointer(to, false));
    assert_eq!(app.selected_ids, HashSet::from([1, 2]));
    assert!(app.selected.is_none());
    // Drag over the checked items again, in reverse, to remove them.
    frame(&mut app, &ctx, pointer(to, true));
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(from)]);
    assert!(app.selected_ids.is_empty());
    frame(&mut app, &ctx, pointer(from, false));
    assert!(app.selected_ids.is_empty());
}

#[test]
fn explorer_selection_tracks_visible_order_and_modifiers() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.show_settings_modal = false;
    app.language = Language::English;
    app.sort_order = SortOrder::Title;
    app.db.execute_batch("INSERT INTO papers (id,title,authors) VALUES(1,'B-one','Ada'),(2,'D-two','Bert'),(3,'A-three','Carl'),(4,'C-four','Dana'),(5,'E-five','Ella');").unwrap();
    app.reload().unwrap();
    let ctx = egui::Context::default();
    let event = |app: &mut PaperApp, events, modifiers| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1440., 900.),
                )),
                events,
                modifiers,
                ..Default::default()
            },
            |ctx| app.draw_frame(ctx),
        )
    };
    let point = |app: &mut PaperApp, name: &str| {
        frame(app, &ctx, vec![]);
        let out = frame(app, &ctx, vec![]);
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.pos.x < 1060. && t.galley.text() == name => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing {name}"))
    };
    let click = |app: &mut PaperApp, name: &str, keys| {
        let pos = point(app, name);
        for pressed in [true, false] {
            event(
                app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: keys,
                    },
                ],
                keys,
            );
        }
    };
    let ctrl = egui::Modifiers::CTRL;
    let shift = egui::Modifiers::SHIFT;
    click(&mut app, "A-three", egui::Modifiers::NONE);
    assert_eq!(app.selected_ids, HashSet::from([3]));
    click(&mut app, "C-four", ctrl);
    assert_eq!(app.selected_ids, HashSet::from([3, 4]));
    click(&mut app, "Carl", ctrl);
    assert_eq!(app.selected_ids, HashSet::from([4]));
    click(&mut app, "D-two", shift);
    assert_eq!(app.selected_ids, HashSet::from([3, 1, 4, 2]));
    click(&mut app, "B-one", shift);
    assert_eq!(app.selected_ids, HashSet::from([3, 1]));
    click(&mut app, "E-five", ctrl);
    click(&mut app, "C-four", ctrl | shift);
    assert_eq!(app.selected_ids, HashSet::from([1, 2, 3, 4, 5]));
    let a = point(&mut app, "Ada");
    let b = point(&mut app, "Dana");
    frame(&mut app, &ctx, pointer(a, true));
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(b)]);
    frame(&mut app, &ctx, pointer(b, false));
    assert_eq!(app.selected_ids, HashSet::from([2, 3, 5]));
    let next = point(&mut app, "Bert");
    event(&mut app, pointer(a, true), ctrl);
    event(&mut app, vec![egui::Event::PointerMoved(next)], ctrl);
    event(&mut app, pointer(next, false), ctrl);
    assert_eq!(app.selected_ids, HashSet::from([1, 3, 4, 5]));
    app.sort_order = SortOrder::Authors;
    click(&mut app, "Ella", shift);
    assert_eq!(app.selected_ids, HashSet::from([2, 3, 4, 5]));
    app.search = "A-three".into();
    frame(&mut app, &ctx, vec![]);
    assert!(app.selection_anchor.is_none());
    assert_eq!(app.selected_ids, HashSet::from([2, 3, 4, 5]));
    let blank = egui::pos2(600., 720.);
    frame(&mut app, &ctx, pointer(blank, true));
    frame(&mut app, &ctx, pointer(blank, false));
    assert!(app.selected_ids.is_empty());
}

#[test]
fn double_click_reopens_the_existing_reader_after_library_switch() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.show_settings_modal = false;
    app.language = Language::English;
    app.db
        .execute(
            "INSERT INTO papers(id,title,pdf_path,file_hash) VALUES(1,'Double click',?1,?2)",
            params![fixture().to_string_lossy(), format!("{:064x}", 1)],
        )
        .unwrap();
    app.reload().unwrap();
    let ctx = egui::Context::default();
    for pass in 0..2 {
        frame(&mut app, &ctx, vec![]);
        let out = frame(&mut app, &ctx, vec![]);
        let pos = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.pos.x < 950. && t.galley.text() == "Double click" => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap();
        for pressed in [true, false, true, false] {
            frame(&mut app, &ctx, pointer(pos, pressed));
        }
        assert!(app.reader.is_none(), "pass {pass}: {}", app.notice);
        assert_eq!(app.detached.len(), 1, "pass {pass}: {}", app.notice);
        assert_eq!(app.detached[0].1.personal_id, Some(1));
        frame(&mut app, &ctx, vec![]);
        assert!(!app.reader_hidden);
    }
}

#[test]
fn long_drag_scrolls_and_escape_restores_previous_selection() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.show_settings_modal = false;
    app.show_details_panel = false;
    app.language = Language::English;
    app.sort_order = SortOrder::Title;
    app.db.execute_batch("WITH RECURSIVE ids(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM ids WHERE i<80)
        INSERT INTO papers(id,title,authors) SELECT i,printf('Paper %03d',i),printf('Name %03d',i) FROM ids").unwrap();
    app.reload().unwrap();
    app.selected_ids.insert(65);
    let ctx = egui::Context::default();
    frame(&mut app, &ctx, vec![]);
    let out = frame(&mut app, &ctx, vec![]);
    let pos = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Name 002" => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    frame(&mut app, &ctx, pointer(pos, true));
    let edge = egui::pos2(pos.x + 10., 890.);
    for _ in 0..55 {
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(edge)]);
    }
    assert!(
        app.selected_ids.len() > 19
            && app.selected_ids.contains(&2)
            && !app.selected_ids.contains(&1),
        "{:?}",
        app.selected_ids
    );
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    frame(&mut app, &ctx, pointer(edge, false));
    assert_eq!(app.selected_ids, HashSet::from([65]));
}
#[test]
fn wallpaper_transparency_persists_at_both_endpoints() {
    let profile = TestProfile::create();
    for percent in [0, 15, 55, 100] {
        let mut app = profile.open();
        app.wallpaper.mode = crate::wallpaper::WallpaperMode::Aurora;
        app.wallpaper.set_transparency(percent);
        app.save_prefs();
        drop(app);
        let app = profile.open();
        assert_eq!(app.wallpaper.transparency(), percent);
        assert_eq!(app.wallpaper.is_active(), percent != 100);
    }
}
#[test]
fn nested_move_and_detach_keep_sources_and_tabs_independent() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.db.execute_batch("INSERT INTO collections(id,name,parent_id) VALUES(1,'A',NULL),(2,'B',1),(3,'C',2),(4,'D',NULL);
        INSERT INTO papers(id,title) VALUES(1,'First'),(2,'Second');
        INSERT INTO paper_collections VALUES(1,3);").unwrap();
    app.reload().unwrap();
    app.transfer_papers(
        &DragPapers {
            source_collection: Some(2),
            paper_ids: vec![1],
        },
        4,
        false,
    );
    assert_eq!(
        app.papers
            .iter()
            .find(|p| p.id == 1)
            .unwrap()
            .collection_ids,
        vec![4]
    );
    app.undo_move().unwrap();
    assert_eq!(
        app.papers
            .iter()
            .find(|p| p.id == 1)
            .unwrap()
            .collection_ids,
        vec![3]
    );
    for mut paper in app.papers.clone() {
        paper.pdf_path = fixture().to_string_lossy().into_owned();
        paper.file_hash = format!("{:064x}", paper.id);
        app.open_paper(&paper).unwrap();
    }
    assert_eq!(app.reader_tab_count(), 2);
    for expected in [1, 0] {
        app.reader_actions(crate::reader::ReaderAction {
            detach: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(app.reader_tab_count(), expected);
    }
    assert_ne!(app.detached[0].0, app.detached[1].0);
    assert_ne!(app.detached[0].1.personal_id, app.detached[1].1.personal_id);
}

#[test]
fn selecting_papers_keeps_header_and_rows_fixed() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.show_settings_modal = false;
    app.language = Language::English;
    app.db
        .execute_batch("INSERT INTO papers(id,title) VALUES(1,'Example');")
        .unwrap();
    app.reload().unwrap();
    app.show_details_panel = true;
    app.sidebar_collapsed = false;
    app.left_sidebar_width = 232.;
    app.right_panel_width = 345.;
    let ctx = egui::Context::default();
    let render = |app: &mut PaperApp, width: f32| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 680.),
                )),
                ..Default::default()
            },
            |ctx| app.draw_frame(ctx),
        )
    };
    for width in [1040., 1440., 1920.] {
        app.selected_ids.clear();
        render(&mut app, width);
        let before = render(&mut app, width);
        app.selected_ids.insert(1);
        let after = render(&mut app, width);
        let find = |out: &egui::FullOutput, label: &str| {
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label && t.pos.x > 230. => {
                    Some(t.visual_bounding_rect())
                }
                _ => None,
            })
        };
        for label in [tr(app.language, "all"), "Example"] {
            let a = find(&before, label).unwrap();
            let b = find(&after, label).unwrap();
            assert_eq!(a, b);
        }
        assert!(find(&after, tr(app.language, "sort")).is_none());
        assert!(find(&after, "Share").is_none());
        let label = format!("1 {}", tr(app.language, "selected"));
        assert!(find(&after, &label).unwrap().center().y > 645.);
    }
}

#[test]
fn select_all_checkbox_stays_put_and_footer_menu_is_visible() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.language = Language::English;
    app.show_settings_modal = false;
    app.show_details_panel = false;
    app.db
        .execute_batch("INSERT INTO papers(id,title) VALUES(1,'Example');")
        .unwrap();
    app.reload().unwrap();
    let ctx = egui::Context::default();
    let checkbox = |out: &egui::FullOutput| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if (r.rect.width() - 15.5).abs() < 0.1
                        && r.rect.left() > 225.
                        && r.rect.top() > 85. =>
                {
                    Some(r.rect.center())
                }
                _ => None,
            })
            .unwrap()
    };
    frame(&mut app, &ctx, vec![]);
    let point = checkbox(&frame(&mut app, &ctx, vec![]));
    for expected in [1, 0, 1] {
        frame(&mut app, &ctx, pointer(point, true));
        frame(&mut app, &ctx, pointer(point, false));
        assert_eq!(app.selected_ids.len(), expected);
        assert_eq!(point, checkbox(&frame(&mut app, &ctx, vec![])));
    }
    let find = |out: &egui::FullOutput, label: &str| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {label}"))
    };
    let footer = find(
        &frame(&mut app, &ctx, vec![]),
        &format!("1 {}", tr(app.language, "selected")),
    )
    .center();
    frame(&mut app, &ctx, pointer(footer, true));
    frame(&mut app, &ctx, pointer(footer, false));
    frame(&mut app, &ctx, vec![]);
    let menu = frame(&mut app, &ctx, vec![]);
    let clear = find(&menu, "Clear selection");
    let trash = find(&menu, tr(app.language, "move_trash"));
    assert!(
        clear.top() > 0. && trash.bottom() < 900.,
        "{clear:?} {trash:?}"
    );
    frame(&mut app, &ctx, pointer(clear.center(), true));
    frame(&mut app, &ctx, pointer(clear.center(), false));
    assert!(app.selected_ids.is_empty());
}

#[test]
fn filtered_editor_only_saves_real_changes_and_can_locate_paper() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.show_settings_modal = false;
    app.language = Language::Chinese;
    app.db.execute_batch("INSERT INTO collections(id,name,parent_id) VALUES(1,'SPAD',NULL),(2,'SPAD / CNN',1),(3,'CNN',NULL);
      INSERT INTO papers(id,title) VALUES(1,'Hidden paper'),(2,'Other');
      INSERT INTO paper_collections VALUES(1,3),(2,2);").unwrap();
    app.reload().unwrap();
    app.selected = app.papers.iter().find(|p| p.id == 1).cloned();
    app.selected_collection = Some(1);
    app.reload().unwrap();
    assert_eq!(app.papers.len(), 1);
    assert!(!app.selected_is_dirty());
    app.selected.as_mut().unwrap().notes = " pending note  ".into();
    app.reload().unwrap();
    assert!(app.selected_is_dirty());
    app.save_selected().unwrap();
    assert!(!app.selected_is_dirty());
    assert_eq!(app.selected.as_ref().unwrap().notes, "pending note");
    app.selected.as_mut().unwrap().title = "Draft".into();
    app.show_details_panel = true;
    app.app_mode = AppMode::Details;
    for width in [240., 345., 520.] {
        app.right_panel_width = width;
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, vec![]);
        let out = frame(&mut app, &ctx, vec![]);
        let pos = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Circle(c)
                    if c.center.x > 1350. && c.center.y < 160. && (c.radius - 5.90).abs() < 0.2 =>
                {
                    Some(c.center)
                }
                _ => None,
            })
            .expect("locate icon");
        let batch_pos = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if t.galley.text() == "批量补全…" || t.galley.text() == "Batch Enrich…" =>
                {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("Batch Enrich button in details panel");
        let has_open_pdf = out.shapes.iter().any(|s| match &s.shape {
            egui::Shape::Text(t) => t.galley.text() == "打开 PDF" || t.galley.text() == "Open PDF",
            _ => false,
        });
        assert!(
            !has_open_pdf && pos.y < 120. && batch_pos.y < 180. && batch_pos.x > 800.,
            "width {width} locate={pos:?} batch={batch_pos:?} has_open_pdf={has_open_pdf}"
        );
    }
    app.locate_selected().unwrap();
    assert_eq!(app.selected_collection, Some(3));
    assert_eq!(app.scroll_to_paper_id, Some(1));
    assert_eq!(app.selected.as_ref().unwrap().title, "Draft");
    assert!(app.selected_is_dirty());
    app.save_selected().unwrap();
    assert!(!app.selected_is_dirty());
    let ctx = egui::Context::default();
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.scroll_to_paper_id, None);
}

#[test]
fn independent_window_library_tree_and_split_ignore_main_filter() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.language = Language::English;
    app.show_settings_modal = false;
    app.db.execute_batch("INSERT INTO collections(id,name,parent_id) VALUES(1,'SPAD',NULL),(3,'Research',NULL),(2,'Research / Child',3);").unwrap();
    for (id, title) in [(1, "Local"), (2, "Remote study")] {
        app.db
            .execute(
                "INSERT INTO papers(id,title,pdf_path,file_hash) VALUES(?1,?2,?3,?4)",
                params![id, title, fixture().to_string_lossy(), format!("{id:064x}")],
            )
            .unwrap();
        app.db
            .execute("INSERT INTO paper_collections VALUES(?1,?1)", [id])
            .unwrap();
    }
    app.selected_collection = Some(1);
    app.reload().unwrap();
    assert_eq!(app.papers.len(), 1);
    app.open_paper(&app.papers[0].clone()).unwrap();
    app.reader_actions(crate::reader::ReaderAction {
        detach: true,
        ..Default::default()
    })
    .unwrap();
    let (id, doc, mut tabs) = app.detached.pop().unwrap();
    app.reader = Some(doc);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut draw = |events| {
        tabs.swap_with(&mut app);
        let mut input = egui::RawInput {
            viewport_id: id,
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1040., 800.),
            )),
            ..Default::default()
        };
        input.viewports.insert(id, Default::default());
        let out = ctx.run(input, |ctx| {
            let p = crate::theme::apply_theme(ctx, false);
            app.reader_ui(ctx, &p, false);
        });
        tabs.swap_with(&mut app);
        out
    };
    for label in [
        "Library",
        "Research",
        "Child",
        "Remote study",
        "Split",
        "Local",
    ] {
        draw(vec![]);
        let out = draw(vec![]);
        let pos = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .max_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap_or_else(|| panic!("missing {label}"));
        draw(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            draw(pointer(pos, pressed));
        }
    }
    let out = draw(vec![]);
    assert!(out
        .shapes
        .iter()
        .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Swap")));
    assert_eq!(app.reader.as_ref().unwrap().personal_id, Some(2));
    assert_eq!(tabs.left.len(), 1);
    assert!(app.reader_tabs_left.is_empty() && app.split_reader.is_none());
    assert_eq!(app.selected_collection, Some(1));
}
#[test]
fn split_reader_renders_two_pdfs_and_swaps_without_closing_tabs() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.language = Language::English;
    app.show_settings_modal = false;
    for (id, title) in [(1, "Left study"), (2, "Right study")] {
        app.db
            .execute(
                "INSERT INTO papers(id,title,pdf_path,file_hash) VALUES(?1,?2,?3,?4)",
                params![id, title, fixture().to_string_lossy(), format!("{id:064x}")],
            )
            .unwrap();
    }
    app.reload().unwrap();
    let paper = app.papers.iter().find(|p| p.id == 1).unwrap().clone();
    app.open_paper(&paper).unwrap();
    let ctx = egui::Context::default();
    click_named(&mut app, &ctx, "Split");
    click_named(&mut app, &ctx, "Right study");
    assert_eq!(app.reader_tab_count(), 2);
    assert!(app.split_reader.is_some());
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let output = frame(&mut app, &ctx, vec![]);
        let mut left = false;
        let mut right = false;
        for shape in output.shapes {
            if let egui::Shape::Mesh(m) = shape.shape {
                let rect = m.calc_bounds();
                if rect.width() > 240.
                    && rect.height() > 240.
                    && m.texture_id != egui::TextureId::default()
                {
                    left |= rect.center().x < 720.;
                    right |= rect.center().x > 720.;
                }
            }
        }
        if left && right {
            break;
        }
        assert!(Instant::now() < until, "PDF panes missing {left} {right}");
        std::thread::sleep(Duration::from_millis(12));
    }
    app.reader_tabs_left.last_mut().unwrap().view.go_to(1, None);
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.reader_tabs_left.last().unwrap().view.current_page, 1);
    let prior = app.reader.as_ref().unwrap().personal_id;
    click_named(&mut app, &ctx, "Swap");
    assert_ne!(app.reader.as_ref().unwrap().personal_id, prior);
    frame(&mut app, &ctx, vec![]);
    assert_eq!(app.reader.as_ref().unwrap().view.current_page, 1);
    click_named(&mut app, &ctx, "End split");
    assert!(app.split_reader.is_none());
    assert_eq!(app.reader_tab_count(), 2);
}

#[test]
fn library_bottom_overscroll_does_not_jitter() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.language = Language::English;
    app.show_settings_modal = false;
    for i in 1..=20 {
        app.db
            .execute(
                "INSERT INTO papers(id,title,authors,year,journal) VALUES(?1,?2,'Author','2025','Journal')",
                params![i, format!("Paper {i:02}")],
            )
            .unwrap();
    }
    app.reload().unwrap();
    let bottom_title = app.papers.last().unwrap().title.clone();

    // Sweep realistic window heights (680..=740, covering > 1 full 48px row pitch) at 1px step.
    for viewport_h in 680..=740 {
        let ctx = egui::Context::default();
        let mut time = 0.0_f64;
        let mut run_step = |app: &mut PaperApp, events: Vec<egui::Event>| -> Option<f32> {
            time += 1.0 / 60.0;
            let out = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    predicted_dt: 1.0 / 60.0,
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280., viewport_h as f32),
                    )),
                    ..Default::default()
                },
                |ctx| app.draw_frame(ctx),
            );
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == bottom_title => {
                    Some(t.visual_bounding_rect().min.y)
                }
                _ => None,
            })
        };

        let center = egui::pos2(540., 360.);
        run_step(&mut app, vec![egui::Event::PointerMoved(center)]);
        for _ in 0..25 {
            run_step(
                &mut app,
                vec![
                    egui::Event::PointerMoved(center),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: egui::vec2(0.0, -3.0),
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        let mut ys = Vec::new();
        for i in 0..16 {
            let mut events = vec![egui::Event::PointerMoved(center)];
            if i % 3 == 0 {
                events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, -3.0),
                    modifiers: egui::Modifiers::NONE,
                });
            }
            ys.push(run_step(&mut app, events));
        }
        let baseline = ys[0].expect("Bottom paper should be visible");
        let max_delta = ys
            .iter()
            .map(|y| (y.expect("Bottom paper disappeared") - baseline).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_delta < 0.5,
            "Bottom overscroll jitter at viewport_h={viewport_h}! {bottom_title} y={ys:?} (max_delta={max_delta})"
        );
    }
}

#[test]
fn background_update_shows_sidebar_badge_instead_of_popup() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.language = Language::Chinese;
    app.show_settings_modal = false;
    app.sidebar_collapsed = false;
    let (tx, rx) = mpsc::channel();
    tx.send((
        false,
        Ok(crate::updater::ReleaseInfo {
            tag_name: "v9.9.9".into(),
            version: "9.9.9".into(),
            title: "Test".into(),
            notes: "Notes".into(),
            html_url: "https://github.com/shiscool/FolioLab/releases/tag/v9.9.9".into(),
            asset: None,
        }),
    ))
    .unwrap();
    app.update_rx = Some(rx);
    let ctx = egui::Context::default();
    let out = frame(&mut app, &ctx, vec![]);
    assert!(app.available_update.is_some());
    assert!(
        !app.show_update_modal,
        "Background update check must not pop up modal automatically"
    );
    let badge_pos = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "有新版本" => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("Sidebar should show quiet '有新版本' badge beside Settings gear icon");
    // Icon-only Settings gear sits on the left of the sidebar footer (no text label)
    assert!(
        badge_pos.x > 36.0 && badge_pos.x < 190.0,
        "Update badge {badge_pos:?} should sit to the right of the icon-only Settings gear"
    );
    let gear_pos = egui::pos2(24.0, badge_pos.y);
    for pressed in [true, false] {
        frame(&mut app, &ctx, pointer(gear_pos, pressed));
    }
    assert!(
        app.show_settings_modal,
        "Clicking the icon-only Settings gear should open the settings modal"
    );
    app.show_settings_modal = false;
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(badge_pos)]);
    for pressed in [true, false] {
        frame(&mut app, &ctx, pointer(badge_pos, pressed));
    }
    assert!(
        app.show_update_modal,
        "Clicking the sidebar update badge should open the update modal"
    );
}

#[test]
fn f2_uses_last_selection_and_backspace_stops_at_root() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.db.execute_batch("INSERT INTO collections(id,name,parent_id) VALUES(1,'Root',NULL),(2,'Child',1);
        INSERT INTO papers(id,title) VALUES(1,'Work');").unwrap();
    app.reload().unwrap();
    app.selected = Some(app.papers[0].clone());
    app.selected_collection = Some(2);
    app.f2_focus_collection = true;
    let ctx = egui::Context::default();
    let press = |app: &mut PaperApp, key| {
        let event = |pressed| egui::Event::Key {
            key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE
        };
        let _ = ctx.run(egui::RawInput { events: vec![event(true), event(false)], ..Default::default() },
            |ctx| app.paper_shortcuts(ctx));
    };
    press(&mut app, egui::Key::F2);
    assert_eq!(app.rename_collection_id, Some(2));
    assert_eq!(app.rename_paper_id, None);
    app.rename_collection_id = None;
    press(&mut app, egui::Key::Backspace);
    assert_eq!(app.selected_collection, Some(1));
    press(&mut app, egui::Key::Backspace);
    assert_eq!(app.selected_collection, Some(1));
    app.f2_focus_collection = false;
    press(&mut app, egui::Key::F2);
    assert_eq!(app.rename_paper_id, Some(1));
    assert!(app.rename_paper(999, "Missing").is_err());
    app.rename_paper(1, "Renamed").unwrap();
    assert_eq!(app.db.query_row("SELECT title FROM papers WHERE id=1", [], |r|r.get::<_,String>(0)).unwrap(), "Renamed");
}

#[test]
fn backup_manifest_checks_optional_data_and_rebases_community() {
    let source = TestProfile::create();
    let dest = TestProfile::create();
    let app = source.open();
    drop(dest.open());
    fs::create_dir_all(source.0.join("summaries")).unwrap();
    fs::write(source.0.join("summaries/paper-1.md"), "summary").unwrap();
    fs::write(source.0.join("community_media/test.png"), "image").unwrap();
    let old = source
        .0
        .join("community_media/test.png")
        .to_string_lossy()
        .to_string();
    app.community
        .db
        .as_ref()
        .unwrap()
        .execute(
            "INSERT INTO comment_drafts VALUES('test','text',?1)",
            [serde_json::json!([old]).to_string()],
        )
        .unwrap();
    let private = crate::backup::snapshot(&source.0, &source.0, false).unwrap();
    assert!(!private.join("community.sqlite3").exists());
    assert!(!private.join("community_media").exists());
    let full = crate::backup::snapshot(&source.0, &source.0, true).unwrap();
    let stage = crate::backup::stage_restore(&dest.0, &full).unwrap();
    crate::backup::install_restore(&dest.0, &stage).unwrap();
    assert_eq!(
        fs::read_to_string(dest.0.join("summaries/paper-1.md")).unwrap(),
        "summary"
    );
    let app = dest.open();
    let media: String = app
        .community
        .db
        .as_ref()
        .unwrap()
        .query_row(
            "SELECT media_json FROM comment_drafts WHERE target='test'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Vec<PathBuf>>(&media).unwrap(),
        vec![dest.0.join("community_media/test.png")]
    );
    fs::write(full.join("community_media/test.png"), "changed").unwrap();
    assert!(crate::backup::stage_restore(&dest.0, &full).is_err());
    assert_eq!(
        fs::read_to_string(dest.0.join("community_media/test.png")).unwrap(),
        "image"
    );
}
#[test]
fn search_notes_original_name_and_only_private_annotations() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.db.execute_batch("INSERT INTO papers(id,title,notes,source_path,file_hash) VALUES(1,'Paper','中文笔记','X:/origin.pdf','sha');
    INSERT INTO annotations(paper_id,note) VALUES(1,'旧批注');
    INSERT INTO pdf_annotations(id,paper_sha256,group_id,page_index,kind,color,rects_json,comment,author_id,author_name,updated_at) VALUES('a','sha',NULL,0,'note','red','[]','新批注','u','u','now'),('b','sha','g',0,'note','red','[]','共享内容','u','u','now');").unwrap();
    for term in ["中文笔记", "origin.pdf", "旧批注", "新批注", "共享内容"] {
        app.search = term.into();
        app.reload().unwrap();
        assert_eq!(app.papers.len(), usize::from(term != "共享内容"), "{term}");
    }
}
#[test]
fn failed_import_cleans_copy_and_registry_failure_rolls_back() {
    let profile = TestProfile::create();
    let app = profile.open();
    let file = profile.0.join("test.pdf");
    fs::write(&file, b"%PDF-1.4").unwrap();
    app.db
        .execute_batch(
            "CREATE TRIGGER reject_import BEFORE INSERT ON papers BEGIN SELECT RAISE(IGNORE); END;
    INSERT INTO doc_citations VALUES('doc',1,3);
    CREATE TRIGGER reject_registry BEFORE INSERT ON doc_citations BEGIN SELECT RAISE(IGNORE); END;",
        )
        .unwrap();
    assert!(PaperApp::import_one_pdf(&app.db, &profile.0, None, &file, None).is_err());
    assert!(!profile.0.join("papers/test.pdf").exists());
    assert!(file.exists());
    assert!(app
        .save_doc_registry("doc", &HashMap::from([(2, 1)]), true)
        .is_err());
    assert_eq!(
        app.db
            .query_row(
                "SELECT ref_number FROM doc_citations WHERE paper_id=1",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        3
    );
}
#[test]
fn blog_text_media_reply_and_server_are_isolated_across_restart() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    let c = &mut app.community;
    c.switch_blog("u", "a", 1);
    c.new_comment_draft = "root".into();
    c.reply_to_comment_id = Some("reply".into());
    c.switch_blog("u", "a", 1);
    assert!(c.new_comment_draft.is_empty());
    c.new_comment_draft = "answer".into();
    c.new_comment_media.push("image".into());
    c.switch_blog("u", "b", 1);
    assert!(
        c.new_comment_media.is_empty()
            && c.new_comment_draft.is_empty()
            && c.reply_to_comment_id.is_none()
    );
    drop(app);
    let mut app = profile.open();
    let c = &mut app.community;
    c.switch_blog("u", "a", 1);
    assert_eq!(c.new_comment_draft, "root");
    c.reply_to_comment_id = Some("reply".into());
    c.switch_blog("u", "a", 1);
    assert_eq!(c.new_comment_draft, "answer");
    assert_eq!(c.new_comment_media, ["image"]);
    c.draft_server = "another".into();
    c.switch_blog("u", "a", 1);
    assert!(c.new_comment_draft.is_empty());
}
#[test]
fn identical_files_require_recheck_before_recycling() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    for id in 1..=2 {
        let file = profile.0.join(format!("{id}.pdf"));
        fs::write(&file, "same").unwrap();
        app.db
            .execute(
                "INSERT INTO papers(id,title,pdf_path) VALUES(?1,?2,?3)",
                params![id, format!("Paper {id}"), file.to_string_lossy()],
            )
            .unwrap();
    }
    app.scan_duplicates().unwrap();
    assert_eq!(app.dedup_plan.as_ref().unwrap().groups[0].recycle.len(), 1);
    fs::write(profile.0.join("1.pdf"), "changed").unwrap();
    assert!(app.confirm_dedup().is_err());
    app.reload().unwrap();
    assert_eq!(app.papers.len(), 2);
}

#[test]
fn trashed_import_is_restored_only_by_explicit_choice() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    let file = fixture();
    assert!(PaperApp::import_one_pdf(&app.db, &profile.0, None, &file, None).unwrap());
    app.db
        .execute_batch("UPDATE papers SET deleted_at='old',notes='kept'")
        .unwrap();
    let ctx = egui::Context::default();
    app.queue_import(vec![file]);
    let until = Instant::now() + Duration::from_secs(10);
    while app.import_rx.is_some() {
        app.poll_import(&ctx);
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(app.papers.is_empty());
    let report = app.import_report.take().unwrap();
    let (id, hash, _) = &report.trash[0];
    app.restore_import_hit(*id, hash, report.collection)
        .unwrap();
    assert_eq!(app.papers[0].notes, "kept");
}

#[test]
fn checked_context_targets_and_batch_trash_move_every_selected_paper() {
    let profile = TestProfile::create();
    let mut app = profile.open();
    app.db
        .execute_batch(
            "INSERT INTO papers(id,title) VALUES(1,'One'),(2,'Two'),(3,'Three');",
        )
        .unwrap();
    app.reload().unwrap();
    app.selected_ids = HashSet::from([1, 2]);
    let first = app.papers.iter().find(|paper| paper.id == 1).unwrap().clone();
    let third = app.papers.iter().find(|paper| paper.id == 3).unwrap().clone();
    let targets = app.action_targets(&first, true);
    assert_eq!(
        targets.iter().map(|paper| paper.id).collect::<HashSet<_>>(),
        HashSet::from([1, 2])
    );
    assert_eq!(
        app.action_targets(&third, false)
            .iter()
            .map(|paper| paper.id)
            .collect::<Vec<_>>(),
        vec![3]
    );
    app.batch_trash().unwrap();
    assert!(app.selected_ids.is_empty());
    assert_eq!(app.papers.len(), 1);
    assert_eq!(app.papers[0].id, 3);
    assert_eq!(
        app.db
            .query_row(
                "SELECT COUNT(*) FROM papers WHERE id IN (1,2) AND deleted_at IS NOT NULL",
                [],
                |row| row.get::<_, usize>(0)
            )
            .unwrap(),
        2
    );
    assert_eq!(
        app.db
            .query_row(
                "SELECT COUNT(*) FROM papers WHERE id=3 AND deleted_at IS NULL",
                [],
                |row| row.get::<_, usize>(0)
            )
            .unwrap(),
        1
    );
}
