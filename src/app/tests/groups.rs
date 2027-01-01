use super::*;
use crate::{
    app::lan::Download,
    collab::protocol::SyncPayload,
    database::shared,
    models::{now, GroupFolder},
};
use uuid::Uuid;

#[track_caller]
pub(super) fn await_state(
    apps: &mut [&mut PaperApp],
    condition: impl Fn(&[&mut PaperApp]) -> bool,
) {
    // Hosted Windows runners can stall during concurrent group startup and imports.
    let seconds = if std::env::var_os("GITHUB_ACTIONS").is_some() {
        60
    } else {
        15
    };
    await_state_with_timeout(apps, Duration::from_secs(seconds), condition);
}

#[track_caller]
fn await_state_with_timeout(
    apps: &mut [&mut PaperApp],
    timeout: Duration,
    condition: impl Fn(&[&mut PaperApp]) -> bool,
) {
    let deadline = Instant::now() + timeout;
    let ctx = egui::Context::default();
    while !condition(apps) {
        for app in apps.iter_mut() {
            app.poll_lan(&ctx);
            app.poll_import(&ctx);
        }
        assert!(
            Instant::now() < deadline,
            "state timeout: {:?}",
            apps.iter()
                .map(|app| (
                    &app.notice,
                    &app.lan.status,
                    &app.lan.online,
                    app.lan.papers.len(),
                    app.lan.folders.len(),
                    app.lan.jobs.len()
                ))
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(super) fn host_lab(profile: &TestProfile) -> PaperApp {
    let mut host = profile.open();
    host.apply_identity("群主", "#AA6622").unwrap();
    host.create_group("Photon Lab");
    await_state(&mut [&mut host], |apps| !apps[0].lan.online.is_empty());
    assert_eq!(host.groups[0].pin.len(), 6);
    host.lan.dialog = None;
    host
}
pub(super) fn join(profile: &TestProfile, host: &PaperApp, name: &str) -> PaperApp {
    let g = &host.groups[0];
    let mut peer = profile.open();
    peer.apply_identity(name, "#008877").unwrap();
    peer.join_group(&g.host_addr, &g.pin, None).unwrap();
    await_state(&mut [&mut peer], |apps| !apps[0].lan.online.is_empty());
    assert_ne!(peer.groups[0].access_token, g.access_token);
    peer
}

fn folder(app: &mut PaperApp, parent: Option<String>, name: &str) -> String {
    let g = app.groups[0].id.clone();
    let id = Uuid::new_v4().to_string();
    let folder = GroupFolder {
        id: id.clone(),
        name: name.into(),
        group_id: g.clone(),
        parent_id: parent,
        updated_at: now(),
        sort_order: 0,
        deleted_at: None,
    };
    app.submit_group(&g, SyncPayload::FolderUpsert { folder })
        .unwrap();
    id
}

#[test]
fn two_profiles_share_demand_cache_and_incremental_reconnect() {
    let home = TestProfile::create();
    let member = TestProfile::create();
    let mut a = host_lab(&home);
    let g = a.groups[0].id.clone();
    let mut b = join(&member, &a, "成员乙");
    let start = Instant::now();
    let parent = folder(&mut b, None, "Vision");
    let child = folder(&mut b, Some(parent), "Events");
    await_state(&mut [&mut a, &mut b], |apps| {
        apps.iter().all(|app| app.lan.folders.len() == 2)
    });
    eprintln!(
        "Two linked profiles: two nested folders in {:?}",
        start.elapsed()
    );
    b.queue_import(vec![fixture()]);
    await_state(&mut [&mut a, &mut b], |apps| apps[1].import_rx.is_none());
    let mut personal = b.papers[0].clone();
    personal.title = "Shared article".into();
    personal.notes = "never disclose this".into();
    personal.tags = "personal tag".into();
    b.upload_pdf(
        &g,
        Some(child.clone()),
        personal.pdf_path.clone().into(),
        Some(personal),
    );
    await_state(&mut [&mut a, &mut b], |apps| {
        apps.iter().all(|app| app.lan.papers.len() == 1)
    });
    let mut p = a.lan.papers[0].clone();
    assert_eq!(p.folder_id.as_ref(), Some(&child));
    assert_eq!(p.uploaded_by_id, b.identity.user_id);
    assert_eq!(p.title, "Shared article");
    assert!(p.local_cached_path.is_empty());
    assert!(
        !a.data_dir.join("cache").exists(),
        "list sync should not download PDF bytes"
    );
    let ctx = egui::Context::default();
    let _ = frame(&mut a, &ctx, vec![]);
    a.download_pdf(p.clone(), Download::Read);
    await_state(&mut [&mut a, &mut b], |apps| apps[0].reader.is_some());
    assert_eq!(
        a.reader.as_ref().unwrap().view.room_id.as_ref(),
        Some(&p.id)
    );
    assert_eq!(
        fs::read(&a.reader.as_ref().unwrap().view.pdf_path).unwrap(),
        fs::read(fixture()).unwrap()
    );
    a.reader_actions(crate::reader::ReaderAction {
        close_reader: true,
        ..Default::default()
    })
    .unwrap();
    a.download_pdf(p.clone(), Download::Collect);
    await_state(&mut [&mut a, &mut b], |apps| !apps[0].papers.is_empty());
    assert_eq!(a.papers[0].title, "Shared article");
    assert!(a.papers[0].notes.is_empty());
    assert!(a.papers[0].tags.is_empty());
    assert_ne!(a.papers[0].pdf_path, a.lan.papers[0].local_cached_path);
    // Drop the peer's connection, commit a move on the host while offline,
    // then reopen the peer from its persisted position with one queued edit.
    b.lan.connections.clear();
    b.lan.online.clear();
    folder(&mut b, None, "Queued while offline");
    assert_eq!(shared::pending(&b.db, &g).unwrap().len(), 1);
    drop(b);
    p.folder_id = None;
    a.submit_group(&g, SyncPayload::PaperUpsert { paper: p.clone() })
        .unwrap();
    await_state(&mut [&mut a], |apps| {
        apps[0].lan.papers[0].folder_id.is_none()
    });
    let mut b = member.open();
    b.select_group(&g, None, false);
    await_state(&mut [&mut a, &mut b], |apps| {
        apps.iter().all(|app| {
            app.lan.folders.len() == 3
                && app.lan.papers.len() == 1
                && app.lan.papers[0].folder_id.is_none()
        })
    });
    assert_eq!(b.groups[0].last_seq, a.groups[0].last_seq);
    assert!(shared::pending(&b.db, &g).unwrap().is_empty());
    assert_eq!(b.identity.user_name, "成员乙");
    assert_eq!(b.identity.user_color, "#008877");
    assert!(!a.lan.papers[0].local_cached_path.is_empty());
    assert!(b.lan.papers[0].local_cached_path.is_empty());
}

#[test]
fn live_peer_reconnects_when_host_restarts_with_a_persistent_journal() {
    let host_dir = TestProfile::create();
    let peer_dir = TestProfile::create();
    let mut a = host_lab(&host_dir);
    let mut b = join(&peer_dir, &a, "Grace");
    let g = a.groups[0].id.clone();
    folder(&mut a, None, "Before restart");
    await_state(&mut [&mut a, &mut b], |apps| {
        apps.iter().all(|app| app.lan.folders.len() == 1)
    });
    drop(a);
    await_state(&mut [&mut b], |apps| !apps[0].lan.online.contains(&g));
    folder(&mut b, None, "Peer offline");
    let mut a = host_dir.open();
    a.select_group(&g, None, false);
    await_state(&mut [&mut a], |apps| apps[0].lan.online.contains(&g));
    folder(&mut a, None, "After restart");
    await_state(&mut [&mut a, &mut b], |apps| {
        apps.iter().all(|app| {
            app.lan.online.contains(&g) && app.lan.folders.len() == 3 && app.groups[0].last_seq == 3
        })
    });
    assert_eq!(a.groups[0].host_addr, b.groups[0].host_addr);
    assert!(shared::pending(&b.db, &g).unwrap().is_empty());
}

#[test]
fn three_profiles_invites_shared_highlights_chat_follow_and_permissions() {
    use crate::models::{NormRect, PdfAnnotation};
    use crate::reader::{ReaderAction, ReaderRightTab};
    let home = TestProfile::create();
    let member = TestProfile::create();
    let third = TestProfile::create();
    let mut a = host_lab(&home);
    let mut b = join(&member, &a, "Bo");
    let mut c = join(&third, &a, "Chi");
    let gid = a.groups[0].id.clone();
    let uid = a.identity.user_id.clone();
    let bid = b.identity.user_id.clone();
    let cid = c.identity.user_id.clone();
    a.upload_files(&gid, None, vec![fixture()]);
    await_state(&mut [&mut a, &mut b, &mut c], |apps| {
        apps.iter().all(|app| {
            app.lan.papers.len() == 1
                && app
                    .lan
                    .members
                    .get(&gid)
                    .is_some_and(|list| list.len() == 3)
        })
    });
    let paper = a.lan.papers[0].clone();
    a.download_pdf(paper.clone(), Download::Read);
    await_state(&mut [&mut a, &mut b, &mut c], |apps| {
        apps[0].reader.is_some()
    });
    a.reader_actions(ReaderAction {
        invite_members: vec![bid.clone()],
        ..Default::default()
    })
    .unwrap();
    await_state(&mut [&mut a, &mut b, &mut c], |apps| {
        apps[1].lan.invitations.len() == 1
    });
    assert!(c.lan.invitations.is_empty());
    assert!(b.reader.is_none(), "invite must be non-modal and opt-in");
    b.lan.invitations.clear();
    a.reader_actions(ReaderAction {
        invite_members: vec![bid.clone(), cid.clone()],
        ..Default::default()
    })
    .unwrap();
    await_state(&mut [&mut a, &mut b, &mut c], |apps| {
        apps[1..].iter().all(|app| app.lan.invitations.len() == 1)
    });
    let ctx = egui::Context::default();
    for app in [&mut b, &mut c] {
        app.language = Language::English;
        assert_eq!(app.lan.invitations[0].room, paper.id);
        let local_ctx = egui::Context::default();
        click_named(app, &local_ctx, "Join");
        assert!(app.lan.invitations.is_empty());
    }
    await_state(&mut [&mut a, &mut b, &mut c], |apps| {
        apps.iter().all(|app| {
            app.reader.is_some()
                && app.lan.members[&gid]
                    .iter()
                    .all(|m| m.active_paper_id.as_ref() == Some(&paper.id))
        })
    });
    assert_eq!(
        b.reader.as_ref().unwrap().view.right_tab,
        ReaderRightTab::Chat
    );
    let mut annotation = PdfAnnotation {
        id: Uuid::new_v4().to_string(),
        paper_sha256: paper.sha256.clone(),
        group_id: Some(gid.clone()),
        page_index: 1,
        kind: "highlight".into(),
        color: "#00AA99".into(),
        rects: vec![NormRect {
            x: 0.2,
            y: 0.2,
            w: 0.3,
            h: 0.035,
        }],
        selected_text: "Methods".into(),
        comment: "check".into(),
        author_id: bid.clone(),
        author_name: "forged".into(),
        author_color: "#FF0000".into(),
        version: 1,
        updated_at: now(),
        deleted_at: None,
    };
    let start = Instant::now();
    b.reader_actions(ReaderAction {
        new_annotation: Some(annotation.clone()),
        ..Default::default()
    })
    .unwrap();
    await_state(&mut [&mut a, &mut b, &mut c], |apps| {
        apps.iter()
            .all(|app| app.reader.as_ref().unwrap().annotations.len() == 1)
    });
    eprintln!(
        "3 members: highlight committed and replicated in {:?}",
        start.elapsed()
    );
    let first = &a.reader.as_ref().unwrap().annotations[0];
    assert_eq!(first.author_name, "Bo");
    assert_eq!(first.author_color, b.identity.user_color);
    assert_eq!(first.rects, annotation.rects);
    assert!(database::annotations(&a.db, &paper.sha256, None)
        .unwrap()
        .is_empty());

    annotation.version = 2;
    annotation.comment = "new comment".into();
    b.reader_actions(ReaderAction {
        new_annotation: Some(annotation.clone()),
        ..Default::default()
    })
    .unwrap();
    b.db.execute_batch(
        "CREATE TRIGGER no_chat BEFORE INSERT ON group_outbox BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    let view = &mut b.reader.as_mut().unwrap().view;
    view.chat_draft = "See this".into();
    view.chat_ref_page = Some(0);
    view.chat_ref_ann_id = Some(annotation.id.clone());
    assert!(b
        .reader_actions(ReaderAction {
            send_chat: Some(("See this".into(), Some(0), Some(annotation.id.clone()))),
            ..Default::default()
        })
        .is_err());
    assert_eq!(b.reader.as_ref().unwrap().view.chat_draft, "See this");
    assert_eq!(
        b.reader.as_ref().unwrap().view.chat_ref_ann_id.as_ref(),
        Some(&annotation.id)
    );
    b.db.execute_batch("DROP TRIGGER no_chat").unwrap();
    b.reader_actions(ReaderAction {
        send_chat: Some(("See this".to_owned(), Some(0), Some(annotation.id.clone()))),
        ..Default::default()
    })
    .unwrap();
    assert!(b.reader.as_ref().unwrap().view.chat_draft.is_empty());
    a.reader_actions(ReaderAction {
        send_chat: Some(("Page only".to_owned(), Some(0), None)),
        ..Default::default()
    })
    .unwrap();
    await_state(&mut [&mut a, &mut b, &mut c], |apps| {
        apps.iter().all(|app| {
            let room = app.reader.as_ref().unwrap();
            room.messages.len() == 2 && room.annotations[0].version == 2
        })
    });
    let reading = c.reader.as_mut().unwrap();
    let message = reading
        .messages
        .iter()
        .find(|m| m.ref_annotation_id.is_some())
        .unwrap();
    assert_eq!(
        message.ref_page,
        Some(1),
        "Hub derives page from annotation"
    );
    reading.view.author_filter = Some(cid.clone());
    reading.view.jump_to_message(message);
    assert!(reading.view.author_filter.is_none());
    assert_eq!(reading.view.current_page, 1);
    assert_eq!(
        reading.view.selected_annotation_id.as_ref(),
        Some(&annotation.id)
    );
    let _ = frame(&mut c, &ctx, vec![]);
    let history = shared::messages(&c.db, &gid, &paper.id).unwrap();
    assert_eq!(history.len(), 2);
    assert!(history[0].seq < history[1].seq);
    assert!(shared::messages(&c.db, &gid, "other-room")
        .unwrap()
        .is_empty());

    // A normal member cannot delete a second member's annotation, even with a forged request.
    c.submit_group(
        &gid,
        SyncPayload::AnnotationDelete {
            annotation_id: annotation.id.clone(),
            paper_sha256: paper.sha256.clone(),
            deleted_at: now(),
        },
    )
    .unwrap();
    await_state(&mut [&mut a, &mut b, &mut c], |apps| {
        apps[2].notice_kind == NoticeKind::Error
    });
    assert_eq!(c.reader.as_ref().unwrap().annotations.len(), 1);
    b.reader
        .as_mut()
        .unwrap()
        .view
        .follow_member(Some(uid.clone()), &b.lan.members[&gid]);
    a.reader.as_mut().unwrap().view.is_presenter = true;
    a.reader.as_mut().unwrap().view.go_to(1, None);
    a.reader_actions(ReaderAction {
        page_changed: Some(1),
        broadcast_follow_page: Some(1),
        ..Default::default()
    })
    .unwrap();
    await_state(&mut [&mut a, &mut b, &mut c], |apps| {
        apps[1].reader.as_ref().unwrap().view.current_page == 1
    });
    b.reader.as_mut().unwrap().view.follow_presenter = false;
    a.reader.as_mut().unwrap().view.go_to(0, None);
    a.reader_actions(ReaderAction {
        page_changed: Some(0),
        broadcast_follow_page: Some(0),
        ..Default::default()
    })
    .unwrap();
    a.reader_actions(ReaderAction {
        delete_annotation_id: Some(annotation.id),
        ..Default::default()
    })
    .unwrap();
    await_state(&mut [&mut a, &mut b, &mut c], |apps| {
        apps.iter()
            .all(|app| app.reader.as_ref().unwrap().annotations.is_empty())
    });
    assert_eq!(b.reader.as_ref().unwrap().view.current_page, 1);
    assert_eq!(b.groups[0].last_seq, a.groups[0].last_seq);
    b.leave_reader();
    b.download_pdf(paper, Download::JoinRoom);
    await_state(&mut [&mut a, &mut b, &mut c], |apps| {
        apps[1].reader.is_some()
    });
    let restored = b.reader.as_ref().unwrap();
    assert_eq!(restored.messages.len(), 2);
    assert!(restored.annotations.is_empty());
}

fn await_maintenance(app: &mut PaperApp) {
    let ctx = egui::Context::default();
    let deadline = Instant::now() + Duration::from_secs(15);
    while app.maintenance.is_some() {
        let _ = frame(app, &ctx, vec![]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn backup_restores_group_journal_and_attachments_and_rejects_corrupt_copy() {
    let original = TestProfile::create();
    let new_home = TestProfile::create();
    let backup = TestProfile::create();
    fs::create_dir_all(&backup.0).unwrap();
    let mut app = host_lab(&original);
    let group = app.groups[0].id.clone();
    app.queue_import(vec![fixture()]);
    app.upload_files(&group, None, vec![fixture()]);
    await_state(&mut [&mut app], |apps| {
        apps[0].lan.papers.len() == 1 && apps[0].import_rx.is_none()
    });
    app.start_snapshot(backup.0.clone());
    await_maintenance(&mut app);
    assert_eq!(app.notice_kind, NoticeKind::Success, "{}", app.notice);
    let path = fs::read_dir(&backup.0)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    drop(app);
    let mut other = new_home.open();
    other.create_empty_paper().unwrap();
    other.selected.as_mut().unwrap().title = "Before restore".into();
    other.save_selected().unwrap();
    other.start_restore(path.clone());
    await_maintenance(&mut other);
    assert_eq!(other.notice_kind, NoticeKind::Success, "{}", other.notice);
    assert_eq!(other.groups[0].id, group);
    assert!(Path::new(&other.papers[0].pdf_path).starts_with(&new_home.0));
    assert_eq!(
        fs::read(&other.papers[0].pdf_path).unwrap(),
        fs::read(fixture()).unwrap()
    );
    assert!(fs::read_dir(&new_home.0).unwrap().any(|e| e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with("before-restore-")));
    other.select_group(&group, None, false);
    await_state(&mut [&mut other], |apps| {
        apps[0].lan.online.contains(&group)
    });
    other.download_pdf(other.lan.papers[0].clone(), Download::Cache);
    await_state(&mut [&mut other], |apps| apps[0].lan.jobs.is_empty());
    assert!(!other.lan.papers[0].local_cached_path.is_empty());
    let saved = other.papers[0].pdf_path.clone();
    let damaged = fs::read_dir(path.join("papers"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(damaged, b"truncated").unwrap();
    other.start_restore(path);
    await_maintenance(&mut other);
    assert_eq!(other.notice_kind, NoticeKind::Error);
    assert_eq!(fs::read(saved).unwrap(), fs::read(fixture()).unwrap());
    assert_eq!(other.papers.len(), 1);
}

/// Spawn the same test binary in an independent process to catch accidental
/// reliance on a shared Rust runtime, channels, data path or in-memory state.
#[test]
fn host_and_peer_are_independent_processes() {
    use std::process::Command;
    const TEST_ADDR: &str = "LPV_TEST_PEER_LOOPBACK";
    if let Some(addr) = std::env::var_os(TEST_ADDR) {
        let addr = addr.to_str().unwrap();
        assert!(addr
            .parse::<std::net::SocketAddr>()
            .unwrap()
            .ip()
            .is_loopback());
        let profile = TestProfile::create();
        let mut peer = profile.open();
        peer.apply_identity("Independent peer", "#227755").unwrap();
        peer.join_group(addr, &std::env::var("LPV_TEST_PIN").unwrap(), None)
            .unwrap();
        await_state(&mut [&mut peer], |apps| !apps[0].lan.online.is_empty());
        let g = peer.groups[0].id.clone();
        let folder = folder(&mut peer, None, "Second process");
        peer.upload_files(&g, Some(folder), vec![fixture()]);
        await_state(&mut [&mut peer], |apps| {
            apps[0].lan.papers.len() == 1 && apps[0].lan.folders.len() == 1
        });
        return;
    }
    let home = TestProfile::create();
    let mut app = host_lab(&home);
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "app::tests::groups::host_and_peer_are_independent_processes",
            "--nocapture",
        ])
        .env(TEST_ADDR, &app.groups[0].host_addr)
        .env("LPV_TEST_PIN", &app.groups[0].pin)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    await_state(&mut [&mut app], |apps| {
        apps[0].lan.papers.len() == 1 && apps[0].lan.folders.len() == 1
    });
    assert_eq!(app.lan.papers[0].uploaded_by_name, "Independent peer");
    assert_eq!(
        app.lan.papers[0].folder_id.as_ref(),
        Some(&app.lan.folders[0].id)
    );
    assert!(app.lan.papers[0].local_cached_path.is_empty());
}

#[test]
fn batch_history_catches_up_across_the_http_page_boundary() {
    let home = TestProfile::create();
    let member = TestProfile::create();
    let mut a = host_lab(&home);
    for i in 0..137 {
        folder(&mut a, None, &format!("Scope {i}"));
    }
    // Persisting 137 individual updates can exceed 15s on hosted Windows runners.
    await_state_with_timeout(&mut [&mut a], Duration::from_secs(90), |apps| {
        apps[0].groups[0].last_seq == 137
    });
    let b = join(&member, &a, "New researcher");
    assert_eq!(b.groups[0].last_seq, 137);
    assert_eq!(b.lan.folders.len(), 137);
    assert!(!member.0.join("cache").exists());
}

#[test]
fn batch_upload_survives_switching_between_group_and_library() {
    let home = TestProfile::create();
    let mut app = host_lab(&home);
    let group = app.groups[0].id.clone();
    let folder = folder(&mut app, None, "Batch");
    await_state(&mut [&mut app], |a| !a[0].lan.folders.is_empty());
    app.lan.personal();
    for i in 0..7 {
        let path = app.data_dir.join(format!("batch{i}.pdf"));
        let mut bytes = fs::read(fixture()).unwrap();
        bytes.extend_from_slice(format!("\n%{i}\n").as_bytes());
        fs::write(&path, bytes).unwrap();
        app.upload_pdf(
            &group,
            Some(folder.clone()),
            path,
            Some(Paper {
                title: format!("Batch {i}"),
                ..Default::default()
            }),
        );
    }
    app.select_group(&group, None, false);
    app.lan.personal();
    app.select_group(&group, Some(folder.clone()), false);
    await_state(&mut [&mut app], |a| a[0].lan.papers.len() == 7);
    assert!(app
        .lan
        .papers
        .iter()
        .all(|p| p.folder_id.as_ref() == Some(&folder)));
    app.db
        .execute("INSERT INTO collections(id,name) VALUES (1,'Target')", [])
        .unwrap();
    app.download_pdf(app.lan.papers[0].clone(), Download::CollectInto(1));
    await_state(&mut [&mut app], |a| !a[0].papers.is_empty());
    assert_eq!(app.papers[0].collection_ids, vec![1]);
}

#[test]
fn admin_grants_revoke_and_folder_removal_replicate() {
    use crate::collab::protocol::{Permissions, WsMessage};
    let a_dir = TestProfile::create();
    let b_dir = TestProfile::create();
    let mut a = host_lab(&a_dir);
    let mut b = join(&b_dir, &a, "Manager");
    let group = a.groups[0].id.clone();
    let member = b.identity.user_id.clone();
    let parent = folder(&mut a, None, "Parent");
    let child = folder(&mut a, Some(parent.clone()), "Child");
    a.upload_pdf(
        &group,
        Some(parent.clone()),
        fixture(),
        Some(Paper {
            title: "Original".into(),
            ..Default::default()
        }),
    );
    await_state(&mut [&mut a, &mut b], |apps| {
        apps.iter().all(|app| {
            app.lan.papers.len() == 1
                && app.lan.folders.len() == 2
                && app.lan.admins.contains_key(&group)
        })
    });
    let grant = |app: &PaperApp, rights| {
        app.lan
            .send(
                &group,
                &WsMessage::SetAdmin {
                    request_id: Uuid::new_v4().to_string(),
                    user_id: member.clone(),
                    rights,
                },
            )
            .unwrap()
    };
    let scoped = Permissions {
        folders: true,
        edit: true,
        ..Default::default()
    };
    b.notice.clear();
    grant(&b, Some(Permissions::ALL));
    await_state(&mut [&mut a, &mut b], |apps| {
        apps[1].notice.contains("仅群主")
    });
    assert_eq!(b.group_rights(&group), Permissions::default());
    grant(&a, Some(scoped));
    await_state(&mut [&mut a, &mut b], |apps| {
        apps[1].group_rights(&group) == scoped
    });
    let mut paper = b.lan.papers[0].clone();
    paper.title = "Revised".into();
    b.submit_group(&group, SyncPayload::PaperUpsert { paper })
        .unwrap();
    await_state(&mut [&mut a, &mut b], |apps| {
        apps.iter().all(|app| app.lan.papers[0].title == "Revised")
    });
    let mut trash = b.lan.papers[0].clone();
    trash.deleted_at = Some(now());
    b.submit_group(&group, SyncPayload::PaperUpsert { paper: trash })
        .unwrap();
    await_state(&mut [&mut a, &mut b], |apps| {
        apps[1].notice.contains("需要回收站")
    });
    let mut removed = b
        .lan
        .folders
        .iter()
        .find(|f| f.id == parent)
        .unwrap()
        .clone();
    removed.deleted_at = Some(now());
    b.submit_group(&group, SyncPayload::FolderUpsert { folder: removed })
        .unwrap();
    await_state(&mut [&mut a, &mut b], |apps| {
        apps.iter().all(|app| app.lan.folders.len() == 1)
    });
    for app in [&a, &b] {
        assert_eq!(app.lan.folders[0].id, child);
        assert_eq!(app.lan.folders[0].parent_id, None);
        assert_eq!(app.lan.papers[0].folder_id, None);
        assert_eq!(app.lan.papers[0].deleted_at, None);
        assert_eq!(app.lan.papers[0].uploaded_by_id, a.identity.user_id);
    }
    grant(&a, None);
    await_state(&mut [&mut a, &mut b], |apps| {
        apps[1].group_rights(&group) == Permissions::default()
    });
    let mut denied = b.lan.folders[0].clone();
    denied.name = "Denied".into();
    b.submit_group(&group, SyncPayload::FolderUpsert { folder: denied })
        .unwrap();
    await_state(&mut [&mut a, &mut b], |apps| {
        apps[1].notice.contains("需要文件夹管理")
    });
    assert_eq!(a.lan.folders[0].name, "Child");
}

#[test]
fn root_folder_and_admin_buttons_work_from_child_directory() {
    fn frame(app:&mut PaperApp,ctx:&egui::Context,events:Vec<egui::Event>)->egui::FullOutput {
        ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.,900.))),events,..Default::default()},|ctx|app.draw_group_components(ctx))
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
    let owner_dir = TestProfile::create();
    let peer_dir = TestProfile::create();
    let mut app = host_lab(&owner_dir);
    let mut peer = join(&peer_dir, &app, "Luna");
    let group = app.groups[0].id.clone();
    let id = folder(&mut app, None, "Nested");
    folder(&mut app, Some(id.clone()), "Leaf");
    await_state(&mut [&mut app, &mut peer], |apps| {
        apps[0].lan.folders.len() == 2
            && apps[0]
                .lan
                .members
                .get(&group)
                .is_some_and(|m| m.len() == 2)
    });
    app.language = Language::Chinese;
    app.show_settings_modal = false;
    app.select_group(&group, Some(id), false);
    let ctx = egui::Context::default();
    frame(&mut app, &ctx, vec![]);
    let find = |out: &egui::FullOutput, label: &str| {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
    };
    let sidebar = |out: &egui::FullOutput, label: &str| {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.pos.x < 225. && t.galley.text() == label => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
    };
    for visible in [false, true] {
        let pos = sidebar(&frame(&mut app, &ctx, vec![]), "Nested").unwrap();
        for pressed in [true, false] {
            frame(&mut app, &ctx, pointer(pos, pressed));
        }
        assert_eq!(
            sidebar(&frame(&mut app, &ctx, vec![]), "Leaf").is_some(),
            visible
        );
        assert!(!app.lan.tree_collapsed);
    }
    // The document root folds independently of the group and of nested folders.
    for visible in [false, true] {
        let pos = sidebar(&frame(&mut app, &ctx, vec![]), "全部文献").unwrap();
        for pressed in [true, false] {
            frame(&mut app, &ctx, pointer(pos, pressed));
        }
        let out = frame(&mut app, &ctx, vec![]);
        assert_eq!(sidebar(&out, "Nested").is_some(), visible);
        assert_eq!(sidebar(&out, "Leaf").is_some(), visible);
        assert!(sidebar(&out, "回收站").is_some());
        assert!(!app.lan.tree_collapsed);
    }
    assert_eq!(app.lan.active.as_ref(),Some(&group));
    assert!(find(&frame(&mut app, &ctx, vec![]), "新建一级文件夹").is_none());
    let group_pos = frame(&mut app, &ctx, vec![])
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.pos.x < 225. && t.galley.text().starts_with("Pho") => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    for pressed in [true, false] {
        frame(&mut app, &ctx, pointer(group_pos, pressed));
    }
    assert!(app.lan.tree_collapsed);
    assert!(sidebar(&frame(&mut app, &ctx, vec![]), "全部文献").is_none());
    for pressed in [true, false] {
        frame(&mut app, &ctx, pointer(group_pos, pressed));
    }
    let root = sidebar(&frame(&mut app, &ctx, vec![]), "全部文献").unwrap();
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(root),
                egui::Event::PointerButton {
                    pos: root,
                    pressed,
                    button: egui::PointerButton::Secondary,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    click_named(&mut app, &ctx, "新建一级文件夹");
    assert!(matches!(
        app.lan.dialog,
        Some(lan::Dialog::Folder {
            parent: None,
            id: None,
            ..
        })
    ));
    app.lan.dialog = None;
    click_named(&mut app, &ctx, "管理员权限");
    assert!(matches!(app.lan.dialog, Some(lan::Dialog::Admins { .. })));
    let name = "Luna  ·  成员";
    click_named(&mut app, &ctx, name);
    click_named(&mut app, &ctx, "管理文件夹（重命名、移动、删除）");
    click_named(&mut app, &ctx, "设为管理员");
    assert!(app.lan.dialog.is_none());
    await_state(&mut [&mut app, &mut peer], |apps| {
        apps[1].group_rights(&group).folders
    });
    assert!(!peer.group_rights(&group).purge);
}

#[test]
fn personal_bookmark_in_group_survives_reopen_and_is_not_published() {
    use crate::database::bookmarks::{Bookmark, Change};
    use crate::reader::ReaderAction;
    let home = TestProfile::create();
    let member = TestProfile::create();
    let mut a = host_lab(&home);
    let mut b = join(&member, &a, "Bob");
    let gid = a.groups[0].id.clone();
    a.upload_files(&gid, None, vec![fixture()]);
    await_state(&mut [&mut a, &mut b], |apps| {
        apps.iter().all(|app| app.lan.papers.len() == 1)
    });
    let paper = b.lan.papers[0].clone();
    b.download_pdf(paper.clone(), Download::Read);
    await_state(&mut [&mut a, &mut b], |apps| apps[1].reader.is_some());
    let seq = b.groups[0].last_seq;
    b.reader.as_mut().unwrap().view.page_count = 2;
    b.reader_actions(ReaderAction {
        bookmark: Some(Change::Add(Bookmark {
            page: 1,
            title: "private bookmark".into(),
        })),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(b.reader.as_ref().unwrap().view.bookmarks.len(), 1);
    assert!(shared::pending(&b.db, &gid).unwrap().is_empty());
    b.leave_reader();
    b.download_pdf(paper.clone(), Download::Read);
    await_state(&mut [&mut a, &mut b], |apps| apps[1].reader.is_some());
    assert_eq!(
        b.reader.as_ref().unwrap().view.bookmarks[0].title,
        "private bookmark"
    );
    assert_eq!(a.groups[0].last_seq, seq);
    assert_eq!(
        a.db.query_row("SELECT count(*) FROM personal_bookmarks", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    b.download_pdf(paper, Download::Collect);
    await_state(&mut [&mut a, &mut b], |apps| apps[1].papers.len() == 1);
    b.open_paper(&b.papers[0].clone()).unwrap();
    assert!(b.reader.as_ref().unwrap().personal_id.is_some());
    assert!(b.reader.as_ref().unwrap().view.bookmarks.is_empty());
}

#[test]
fn cached_group_and_personal_workspace_restore_without_new_download_or_follow_and_keep_ai_private()
{
    use crate::database::ai_history;
    use crate::reader::ReaderAction;
    use std::sync::Arc;
    let home = TestProfile::create();
    let member = TestProfile::create();
    let mut a = host_lab(&home);
    let mut b = join(&member, &a, "Bob");
    let g = a.groups[0].id.clone();
    a.upload_files(&g, None, vec![fixture()]);
    await_state(&mut [&mut a, &mut b], |apps| {
        apps.iter().all(|app| app.lan.papers.len() == 1)
    });
    let shared = b.lan.papers[0].clone();
    b.download_pdf(shared.clone(), Download::Collect);
    await_state(&mut [&mut a, &mut b], |apps| {
        apps[1].papers.len() == 1 && apps[1].lan.jobs.is_empty()
    });
    let personal = b.papers[0].clone();
    b.open_paper(&personal).unwrap();
    b.reader_actions(ReaderAction {
        close_reader: true,
        ..Default::default()
    })
    .unwrap();
    b.download_pdf(shared.clone(), Download::Read);
    await_state(&mut [&mut a, &mut b], |apps| {
        apps[1]
            .reader
            .as_ref()
            .is_some_and(|r| r.view.room_id.is_some())
    });
    assert_eq!(b.reader_tab_count(), 2);
    assert_eq!(b.reader_tabs_left[0].personal_id, Some(personal.id));
    let group_key = format!("reader:group:{}:{}:{}", g, shared.id, shared.sha256);
    let personal_key = format!("reader:personal:{}:{}", personal.id, personal.file_hash);
    b.ai.client.request = Arc::new(|_, _, _| {
        Ok(serde_json::json!({"choices":[{"message":{"content":"private group reading answer"}}]}))
    });
    b.ask_with_history(
        group_key.clone(),
        "group content".into(),
        None,
        "private group reading question".into(),
    );
    b.switch_reader_tab(0);
    b.activate_saved_chat(&personal_key);
    let ctx = egui::Context::default();
    let until = Instant::now() + Duration::from_secs(8);
    while b.ai.job.is_some() {
        b.poll_ai(&ctx);
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(b.ai.chat_history.is_empty());
    assert_eq!(
        a.db.query_row("SELECT count(*) FROM ai_turns", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert!(crate::database::shared::pending(&b.db, &g)
        .unwrap()
        .is_empty());
    b.switch_reader_tab(1);
    let r = &mut b.reader.as_mut().unwrap().view;
    r.go_to(1, None);
    r.follow_presenter = true;
    r.follow_user_id = Some(a.identity.user_id.clone());
    r.show_invite_popup = true;
    r.chat_draft = "never send this".into();
    b.checkpoint_workspace().unwrap();
    let seq = b.groups[0].last_seq;
    drop(b);
    let mut b = member.open();
    let deadline = Instant::now() + Duration::from_secs(10);
    while b.workspace.restoring() {
        b.poll_workspace(&ctx);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(b.reader.is_none());
    assert_eq!(b.detached.len(), 1);
    super::features_v067::fold_first_detached(&mut b);
    assert_eq!(b.reader_tab_count(), 2);
    assert!(b.lan.jobs.is_empty());
    assert!(b.lan.invitations.is_empty());
    assert_eq!(b.groups[0].last_seq, seq);
    let v = &b.reader.as_ref().unwrap().view;
    assert_eq!(v.current_page, 1);
    assert_eq!(v.room_id.as_ref(), Some(&shared.id));
    assert!(
        !v.is_presenter
            && !v.follow_presenter
            && !v.show_invite_popup
            && v.follow_user_id.is_none()
    );
    assert!(v.chat_draft.is_empty());
    b.activate_saved_chat(&group_key);
    assert_eq!(b.ai.chat_history.len(), 2);
    assert_eq!(b.ai.chat_history[1].content, "private group reading answer");
    b.activate_saved_chat(&personal_key);
    assert!(b.ai.chat_history.is_empty());
    assert_eq!(
        ai_history::page(&b.db, &b.identity.user_id, Some(&group_key), "", 0, 8)
            .unwrap()
            .len(),
        1
    );
    b.reader_actions(ReaderAction {
        close_reader: true,
        ..Default::default()
    })
    .unwrap();
    assert!(b.reader_hidden);
    assert_eq!(b.reader_tab_count(), 1);
    assert_eq!(b.reader.as_ref().unwrap().personal_id, Some(personal.id));
    b.checkpoint_workspace().unwrap();
    b.open_paper(&personal).unwrap();
    assert!(!b.reader_hidden);
}

#[test]
fn detached_group_read_opens_a_standalone_window() {
    let home = TestProfile::create();
    let member = TestProfile::create();
    let mut host = host_lab(&home);
    let mut peer = join(&member, &host, "Reader");
    let group = host.groups[0].id.clone();
    host.upload_files(&group, None, vec![fixture()]);
    await_state(&mut [&mut host, &mut peer], |apps| {
        apps.iter().all(|app| app.lan.papers.len() == 1)
    });
    let shared = peer.lan.papers[0].clone();
    peer.download_pdf(shared.clone(), Download::ReadDetached);
    await_state(&mut [&mut host, &mut peer], |apps| {
        !apps[1].detached.is_empty()
    });
    assert!(peer.reader.is_none());
    assert_eq!(peer.detached.len(), 1);
    assert_eq!(
        peer.detached[0].1.view.room_id.as_deref(),
        Some(shared.id.as_str())
    );
    assert_eq!(
        peer.detached[0].1.view.group_id.as_deref(),
        Some(group.as_str())
    );
}
