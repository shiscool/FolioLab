use super::{client::*, protocol::*, server::*, store::HubStore};
use crate::database::{self, shared};
use crate::models::*;
use std::{fs, path::PathBuf};
use uuid::Uuid;

pub(super) struct Lab {
    pub root: PathBuf,
    pub group: GroupInfo,
    pub owner: UserIdentity,
    pub user: UserIdentity,
}
impl Lab {
    pub fn new() -> Self {
        let root = std::env::temp_dir().join(format!("vault-hub-{}", Uuid::new_v4()));
        let identity = |name: &str| UserIdentity {
            user_id: Uuid::new_v4().to_string(),
            user_name: name.into(),
            user_color: "#CC785C".into(),
        };
        Self {
            root,
            group: GroupInfo {
                id: Uuid::new_v4().to_string(),
                name: "Test lab".into(),
                role: "host".into(),
                host_addr: "127.0.0.1:0".into(),
                pin: "000017".into(),
                access_token: Uuid::new_v4().to_string(),
                last_seq: 0,
                created_at: now(),
            },
            owner: identity("Host"),
            user: identity("研究员"),
        }
    }

    fn member(&self, user: &UserIdentity) -> OnlineMember {
        OnlineMember {
            user_id: user.user_id.clone(),
            user_name: user.user_name.clone(),
            user_color: user.user_color.clone(),
            active_paper_id: None,
            active_page: None,
        }
    }

    fn folder(&self, name: &str) -> GroupFolder {
        GroupFolder {
            id: Uuid::new_v4().to_string(),
            group_id: self.group.id.clone(),
            name: name.into(),
            parent_id: None,
            updated_at: now(),
            deleted_at: None,
            sort_order: 0,
        }
    }

    fn paper(&self, hash: String) -> GroupPaper {
        GroupPaper {
            id: Uuid::new_v4().to_string(),
            group_id: self.group.id.clone(),
            folder_id: None,
            sha256: hash,
            title: "Fixture".into(),
            authors: String::new(),
            year: String::new(),
            journal: String::new(),
            doi: String::new(),
            abstract_text: String::new(),
            uploaded_by_id: "spoofed".into(),
            uploaded_by_name: "spoofed".into(),
            local_cached_path: "not a wire field".into(),
            updated_at: now(),
            deleted_at: None,
        }
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

const BYTES: &[u8] = include_bytes!("../../tests/fixtures/two-pages.pdf");
#[test]
fn hub_commits_once_rejects_cycles_and_enforces_trash_ownership_after_restart() {
    let lab = Lab::new();
    let mut store =
        HubStore::open(&lab.root, lab.group.clone(), lab.owner.user_id.clone()).unwrap();
    let peer = lab.member(&lab.user);
    let owner = lab.member(&lab.owner);
    let make_id = || Uuid::new_v4().to_string();
    let req = make_id();
    let root = lab.folder("Root");
    let msg = SyncPayload::FolderUpsert {
        folder: root.clone(),
    };
    let (e1, created) = store.commit(&peer, req.clone(), msg.clone()).unwrap();
    assert!(created);
    assert!(!store.commit(&peer, req, msg).unwrap().1);
    let mut child = lab.folder("Child");
    child.parent_id = Some(root.id.clone());
    let (e2, _) = store
        .commit(
            &peer,
            make_id(),
            SyncPayload::FolderUpsert {
                folder: child.clone(),
            },
        )
        .unwrap();
    let mut cyclic = root.clone();
    cyclic.parent_id = Some(child.id.clone());
    assert!(store
        .commit(
            &peer,
            make_id(),
            SyncPayload::FolderUpsert { folder: cyclic }
        )
        .is_err());

    let replica = rusqlite::Connection::open_in_memory().unwrap();
    database::initialize(&replica).unwrap();
    shared::save_group(&replica, &lab.group).unwrap();
    let mut gap = e2.clone();
    gap.seq = 3;
    assert!(shared::apply_batch(&replica, &lab.group.id, &[e1.clone(), gap]).is_err());
    assert!(shared::folders(&replica, &lab.group.id).unwrap().is_empty());
    assert!(shared::apply(&replica, &lab.group.id, &e2).is_err());
    assert_eq!(database::groups(&replica).unwrap()[0].last_seq, 0);
    assert!(shared::apply(&replica, &lab.group.id, &e1).unwrap());
    assert!(!shared::apply(&replica, &lab.group.id, &e1).unwrap());
    assert!(shared::apply(&replica, &lab.group.id, &e2).unwrap());

    let hash = "b".repeat(64);
    fs::write(store.files.join(format!("{hash}.pdf")), BYTES).unwrap();
    let mut paper = lab.paper(hash.clone());
    paper.folder_id = Some(child.id.clone());
    store
        .commit(
            &peer,
            make_id(),
            SyncPayload::PaperUpsert {
                paper: paper.clone(),
            },
        )
        .unwrap();
    let saved = shared::paper(&store.db, &lab.group.id, &paper.id)
        .unwrap()
        .unwrap();
    assert_eq!(saved.uploaded_by_id, peer.user_id);
    assert!(saved.local_cached_path.is_empty());
    let stranger = OnlineMember {
        user_id: make_id(),
        ..peer.clone()
    };
    paper.deleted_at = Some(now());
    assert!(store
        .commit(
            &stranger,
            make_id(),
            SyncPayload::PaperUpsert {
                paper: paper.clone()
            }
        )
        .is_err());
    store
        .commit(
            &owner,
            make_id(),
            SyncPayload::PaperUpsert {
                paper: paper.clone(),
            },
        )
        .unwrap();
    let purge = SyncPayload::PaperPurge { paper_id: paper.id };
    assert!(store.commit(&stranger, make_id(), purge.clone()).is_err());
    drop(store);
    let mut store =
        HubStore::open(&lab.root, lab.group.clone(), lab.owner.user_id.clone()).unwrap();
    assert_eq!(
        store
            .since(2)
            .unwrap()
            .iter()
            .map(|e| e.seq)
            .collect::<Vec<_>>(),
        [3, 4]
    );
    assert_eq!(store.commit(&owner, make_id(), purge).unwrap().0.seq, 5);
    let mut delete_parent = root.clone();
    delete_parent.deleted_at = Some(now());
    assert!(store
        .commit(
            &peer,
            make_id(),
            SyncPayload::FolderUpsert {
                folder: delete_parent
            }
        )
        .is_err());
    child.deleted_at = Some(now());
    store
        .commit(
            &owner,
            make_id(),
            SyncPayload::FolderUpsert { folder: child },
        )
        .unwrap();
    assert_eq!(shared::folders(&store.db, &lab.group.id).unwrap().len(), 1);
    assert!(!store.files.join(format!("{hash}.pdf")).exists());
    assert!(shared::papers(&store.db, &lab.group.id).unwrap().is_empty());
}

#[test]
fn hub_http_auth_large_upload_hash_dedup_range_and_resumed_download() {
    let lab = Lab::new();
    let hub = start_hub(lab.group.clone(), lab.owner.clone(), lab.root.clone(), 0).unwrap();
    let addr = &hub.bind_addr;
    let mut request = JoinRequest {
        pin: "000018".into(),
        resume_token: None,
        user_id: lab.user.user_id.clone(),
        user_name: lab.user.user_name.clone(),
        user_color: lab.user.user_color.clone(),
    };
    assert!(join_group(addr, &request).is_err());
    request.pin = lab.group.pin.clone();
    let response = join_group(addr, &request).unwrap();
    let token = &response.token;
    assert_ne!(token, &lab.group.access_token);
    assert!(join_group(addr, &request).is_err());
    request.resume_token = Some(token.clone());
    assert_eq!(join_group(addr, &request).unwrap().token, *token);
    assert!(fetch_sync_events(addr, "bad", 0).is_err());
    assert!(fetch_sync_events(addr, token, 0).unwrap().is_empty());
    let source = lab.root.join("test.pdf");
    let mut bytes = BYTES.to_vec();
    bytes.resize(2_500_000, b' ');
    fs::write(&source, &bytes).unwrap();
    let hash = crate::pdf_tools::file_hash(&source).unwrap();
    let bad = upload_group_pdf(addr, token, &"0".repeat(64), &source, |_, _| {});
    assert!(bad.unwrap_err().contains("422"));
    upload_group_pdf(addr, token, &hash, &source, |_, _| {}).unwrap();
    upload_group_pdf(addr, token, &hash, &source, |_, _| {}).unwrap();
    assert_eq!(fs::read_dir(lab.root.join("files")).unwrap().count(), 1);
    super::transport::run(async {
        let req = hyper::Request::get(format!("/api/files/{hash}"))
            .header("Host", addr)
            .header("X-Group-Token", token)
            .header("Range", "bytes=0-4")
            .body(axum::body::Body::empty())
            .unwrap();
        let check = super::transport::request(addr, req).await?;
        assert_eq!(check.status(), 206);
        let prefix = axum::body::to_bytes(axum::body::Body::new(check.into_body()), 5)
            .await
            .unwrap();
        assert_eq!(prefix.as_ref(), b"%PDF-");
        Ok(())
    })
    .unwrap();
    let dest = lab.root.join("cached.pdf");
    fs::write(dest.with_extension("part"), &bytes[..2048]).unwrap();
    let mut progress = vec![];
    download_group_pdf(addr, token, &hash, &dest, |n, _| progress.push(n)).unwrap();
    assert_eq!(progress[0], 2048);
    assert_eq!(fs::read(dest).unwrap(), bytes);
    drop(hub);
}

#[test]
fn cloud_server_multi_group_pin_join_pdf_transfer_and_restart() {
    use super::client::{
        check_server_health, create_cloud_group, display_server_addr, parse_endpoint,
    };
    use super::cloud_server::start_test_cloud_server;
    use super::protocol::CreateGroupRequest;

    // Endpoint parsing covers IP without port, IP:Port, domain:Port, and /g/<id>
    assert_eq!(
        parse_endpoint("123.45.67.89").unwrap().canonical(),
        "123.45.67.89:19876"
    );
    assert_eq!(
        display_server_addr("123.45.67.89:19876/g/room-1"),
        "123.45.67.89:19876"
    );
    assert_eq!(
        parse_endpoint("lab.example.com").unwrap().host_port,
        "lab.example.com:19876"
    );

    let lab = Lab::new();
    let cloud_dir = lab.root.join("cloud_data");
    let srv = start_test_cloud_server(&cloud_dir, Some("secret-key".into())).unwrap();
    let base_addr = srv.addr.clone();

    assert!(check_server_health(&base_addr).unwrap().contains("0 个"));

    // Wrong server key rejected
    let bad_req = CreateGroupRequest {
        group_name: "Vision Lab".into(),
        user_id: lab.owner.user_id.clone(),
        user_name: lab.owner.user_name.clone(),
        user_color: lab.owner.user_color.clone(),
        server_key: Some("wrong".into()),
    };
    assert!(create_cloud_group(&base_addr, &bad_req).is_err());

    // Valid server key creates room 1 and room 2 on the same IP:Port
    let mut create_req = bad_req;
    create_req.server_key = Some("secret-key".into());
    let (room1_addr, room1) = create_cloud_group(&base_addr, &create_req).unwrap();
    assert!(room1_addr.contains(&format!("/g/{}", room1.group_id)));
    create_req.group_name = "SPAD Group".into();
    let (_room2_addr, room2) = create_cloud_group(&base_addr, &create_req).unwrap();
    assert_ne!(room1.group_id, room2.group_id);
    assert_ne!(room1.pin, room2.pin);
    assert!(check_server_health(&base_addr).unwrap().contains("2 个"));

    // Classmate joins room 1 using ONLY base IP:Port + 6-digit PIN
    let join_req = JoinRequest {
        pin: room1.pin.clone(),
        resume_token: None,
        user_id: lab.user.user_id.clone(),
        user_name: lab.user.user_name.clone(),
        user_color: lab.user.user_color.clone(),
    };
    let joined = join_group(&base_addr, &join_req).unwrap();
    assert_eq!(joined.group_id, room1.group_id);
    assert_eq!(
        joined.route_prefix.as_deref(),
        Some(format!("/g/{}", room1.group_id).as_str())
    );

    // Owner uploads PDF and classmate downloads it from the room route
    let source = lab.root.join("cloud.pdf");
    fs::write(&source, BYTES).unwrap();
    let hash = crate::pdf_tools::file_hash(&source).unwrap();
    upload_group_pdf(&room1_addr, &room1.token, &hash, &source, |_, _| {}).unwrap();
    let dest = lab.root.join("downloaded.pdf");
    download_group_pdf(&room1_addr, &joined.token, &hash, &dest, |_, _| {}).unwrap();
    assert_eq!(fs::read(&dest).unwrap(), BYTES);

    // Restart cloud server from disk and verify rooms + tokens + PDFs persist
    drop(srv);
    let srv2 = start_test_cloud_server(&cloud_dir, Some("secret-key".into())).unwrap();
    assert!(check_server_health(&srv2.addr).unwrap().contains("2 个"));
    let room1_restarted = format!("{}/g/{}", srv2.addr, room1.group_id);
    assert!(fetch_sync_events(&room1_restarted, &joined.token, 0)
        .unwrap()
        .is_empty());
    let dest2 = lab.root.join("downloaded2.pdf");
    download_group_pdf(&room1_restarted, &joined.token, &hash, &dest2, |_, _| {}).unwrap();
    assert_eq!(fs::read(&dest2).unwrap(), BYTES);
    drop(srv2);
}

#[test]
fn cloud_account_register_login_group_roaming_and_restart() {
    use crate::collab::cloud_server::start_test_cloud_server;
    let lab = Lab::new();
    let cloud_dir = lab.root.join("cloud-data");
    let srv = start_test_cloud_server(&cloud_dir, Some("xd".into())).unwrap();
    let base_addr = srv.addr.clone();

    // 1. Owner creates a cloud room BEFORE registering an account
    let owner_id = Uuid::new_v4().to_string();
    let (_, room) = create_cloud_group(
        &base_addr,
        &CreateGroupRequest {
            group_name: "Vision Lab".into(),
            user_id: owner_id.clone(),
            user_name: "Alice".into(),
            user_color: "#CC785C".into(),
            server_key: Some("xd".into()),
        },
    )
    .unwrap();

    // 2a. An attacker knowing only owner_id WITHOUT a room token proof MUST NOT hijack owner_id
    let (_, attacker_reg) = auth_register(
        &base_addr,
        &AuthRegisterRequest {
            username: "attacker".into(),
            password: "password123".into(),
            display_name: "Attacker".into(),
            user_color: "#2F7D6D".into(),
            existing_user_id: Some(owner_id.clone()),
            claim_proofs: vec![],
        },
    )
    .unwrap();
    assert_ne!(attacker_reg.user_id, owner_id);
    assert!(attacker_reg.groups.is_empty());

    // 2b. Owner registers account with valid room claim_proof -> safely adopts the previously created room
    let (_, alice_reg) = auth_register(
        &base_addr,
        &AuthRegisterRequest {
            username: "alice".into(),
            password: "password123".into(),
            display_name: "Alice".into(),
            user_color: "#CC785C".into(),
            existing_user_id: Some(owner_id.clone()),
            claim_proofs: vec![ClaimProof {
                group_id: room.group_id.clone(),
                access_token: room.token.clone(),
            }],
        },
    )
    .unwrap();
    assert_eq!(alice_reg.user_id, owner_id);
    assert_eq!(alice_reg.groups.len(), 1);
    assert_eq!(alice_reg.groups[0].group_id, room.group_id);
    assert_eq!(alice_reg.groups[0].role, "cloud_host");
    assert_eq!(alice_reg.groups[0].pin, room.pin);
    assert_eq!(alice_reg.groups[0].access_token, room.token);

    // Duplicate username rejected
    assert!(auth_register(
        &base_addr,
        &AuthRegisterRequest {
            username: "Alice".into(),
            password: "password456".into(),
            display_name: "Other".into(),
            user_color: "#2F7D6D".into(),
            existing_user_id: None,
            claim_proofs: vec![],
        },
    )
    .is_err());

    // 3. Classmate Bob registers and joins Alice's room via 6-digit PIN
    let (_, bob_reg) = auth_register(
        &base_addr,
        &AuthRegisterRequest {
            username: "bob".into(),
            password: "bobpassword".into(),
            display_name: "Bob".into(),
            user_color: "#2F7D6D".into(),
            existing_user_id: None,
            claim_proofs: vec![],
        },
    )
    .unwrap();
    assert!(bob_reg.groups.is_empty());

    let joined = join_group(
        &base_addr,
        &JoinRequest {
            pin: room.pin.clone(),
            resume_token: None,
            user_id: bob_reg.user_id.clone(),
            user_name: bob_reg.display_name.clone(),
            user_color: bob_reg.user_color.clone(),
        },
    )
    .unwrap();

    // Wrong password rejected
    assert!(auth_login(
        &base_addr,
        &AuthLoginRequest {
            username: "bob".into(),
            password: "wrong".into(),
        },
    )
    .is_err());

    // 4. Bob logs in on a brand-new PC -> automatically recovers the joined room and valid token
    let (_, bob_login) = auth_login(
        &base_addr,
        &AuthLoginRequest {
            username: "bob".into(),
            password: "bobpassword".into(),
        },
    )
    .unwrap();
    assert_eq!(bob_login.user_id, bob_reg.user_id);
    assert_eq!(bob_login.groups.len(), 1);
    assert_eq!(bob_login.groups[0].group_id, room.group_id);
    assert_eq!(bob_login.groups[0].role, "member");
    assert_eq!(bob_login.groups[0].access_token, joined.token);

    // 5. Restart server -> Bob's token and account survive, logout invalidates session
    drop(srv);
    let srv2 = start_test_cloud_server(&cloud_dir, Some("xd".into())).unwrap();
    let (_, synced) = auth_groups(&srv2.addr, &bob_login.auth_token).unwrap();
    assert_eq!(synced.groups.len(), 1);
    let room_url = format!("{}{}", srv2.addr, synced.groups[0].route_prefix);
    assert!(fetch_sync_events(&room_url, &synced.groups[0].access_token, 0).is_ok());

    // Member cannot dissolve owner's room; owner can dissolve and room is gone permanently
    assert!(dissolve_cloud_group(&room_url, &synced.groups[0].access_token).is_err());
    dissolve_cloud_group(&room_url, &room.token).unwrap();
    let (_, after_dissolve) = auth_groups(&srv2.addr, &bob_login.auth_token).unwrap();
    assert!(after_dissolve.groups.is_empty());

    auth_logout(&srv2.addr, &bob_login.auth_token).unwrap();
    assert!(auth_groups(&srv2.addr, &bob_login.auth_token).is_err());

    // Local SQLite group cleanup (dissolve/leave) must delete cleanly without missing-table errors
    let local_db = rusqlite::Connection::open_in_memory().unwrap();
    crate::database::initialize(&local_db).unwrap();
    crate::database::shared::save_group(
        &local_db,
        &GroupInfo {
            id: room.group_id.clone(),
            name: "Local Test".into(),
            role: "host".into(),
            host_addr: "127.0.0.1:19876".into(),
            pin: "123456".into(),
            access_token: "tok".into(),
            last_seq: 0,
            created_at: crate::models::now(),
        },
    )
    .unwrap();
    crate::database::shared::remove_group(&local_db, &room.group_id).unwrap();
    assert!(crate::database::groups(&local_db).unwrap().is_empty());
    drop(srv2);
}

#[test]
fn admin_permissions_survive_restart_and_support_offline_revocation() {
    let lab = Lab::new();
    let open = || HubStore::open(&lab.root, lab.group.clone(), lab.owner.user_id.clone()).unwrap();
    let store = open();
    store
        .admit(&JoinRequest {
            pin: lab.group.pin.clone(),
            resume_token: None,
            user_id: lab.user.user_id.clone(),
            user_name: lab.user.user_name.clone(),
            user_color: lab.user.user_color.clone(),
        })
        .unwrap();
    let uid = &lab.user.user_id;
    let owner = &lab.owner.user_id;
    store
        .set_admin(
            owner,
            uid,
            Some(&lab.user.user_name),
            Some(Permissions::ALL),
        )
        .unwrap();
    drop(store);
    let store = open();
    assert_eq!(store.admins().unwrap()[uid].rights, Permissions::ALL);
    assert!(store.set_admin(uid, owner, None, None).is_err());
    store.set_admin(owner, uid, None, None).unwrap();
    drop(store);
    assert!(open().admins().unwrap().is_empty());
}

#[test]
fn cloud_security_blocks_impersonation_and_rate_limit_reset() {
    use crate::collab::cloud_server::start_test_cloud_server;
    let lab = Lab::new();
    let cloud_dir = lab.root.join("cloud-sec");
    let srv = start_test_cloud_server(&cloud_dir, Some("xd".into())).unwrap();
    let base_addr = srv.addr.clone();

    let (_, alice) = auth_register(
        &base_addr,
        &AuthRegisterRequest {
            username: "alice_sec".into(),
            password: "password123".into(),
            display_name: "Alice".into(),
            user_color: "#1F6E5C".into(),
            existing_user_id: None,
            claim_proofs: vec![],
        },
    )
    .unwrap();
    let (_, bob) = auth_register(
        &base_addr,
        &AuthRegisterRequest {
            username: "bob_sec".into(),
            password: "password123".into(),
            display_name: "Bob".into(),
            user_color: "#2B5B84".into(),
            existing_user_id: None,
            claim_proofs: vec![],
        },
    )
    .unwrap();

    // F-03a: Unauthenticated caller cannot create a room impersonating Alice's registered user_id.
    assert!(create_cloud_group(
        &base_addr,
        &CreateGroupRequest {
            group_name: "Spoofed".into(),
            user_id: alice.user_id.clone(),
            user_name: "Fake".into(),
            user_color: "#1F6E5C".into(),
            server_key: Some("xd".into()),
        },
    )
    .is_err());

    // F-03b: Authenticated Bob passing Alice's user_id in body gets ownership bound to Bob's session.
    let (_, bob_room) = create_cloud_group_with_auth(
        &base_addr,
        Some(&bob.auth_token),
        &CreateGroupRequest {
            group_name: "Bob Real Room".into(),
            user_id: alice.user_id.clone(),
            user_name: "Bob".into(),
            user_color: "#2B5B84".into(),
            server_key: Some("xd".into()),
        },
    )
    .unwrap();
    assert!(auth_groups(&base_addr, &alice.auth_token)
        .unwrap()
        .1
        .groups
        .is_empty());
    let (_, bob_groups) = auth_groups(&base_addr, &bob.auth_token).unwrap();
    assert_eq!(bob_groups.groups.len(), 1);
    assert_eq!(bob_groups.groups[0].group_id, bob_room.group_id);

    // F-02: Successful logins between failed guesses must NOT reset the per-IP auth failure counter.
    for i in 0..20 {
        if i == 10 {
            assert!(auth_login(
                &base_addr,
                &AuthLoginRequest {
                    username: "bob_sec".into(),
                    password: "password123".into(),
                },
            )
            .is_ok());
        }
        assert!(auth_login(
            &base_addr,
            &AuthLoginRequest {
                username: "alice_sec".into(),
                password: "wrongpassword".into(),
            },
        )
        .is_err());
    }
    let blocked = auth_login(
        &base_addr,
        &AuthLoginRequest {
            username: "alice_sec".into(),
            password: "password123".into(),
        },
    )
    .unwrap_err();
    assert!(
        blocked.contains("尝试次数过多"),
        "expected rate limit 429 error, got: {blocked}"
    );
    drop(srv);
}

#[test]
fn qa_r2_t08_cloud_server_blog_visibility_and_v3_validation() {
    use crate::collab::cloud_server::start_test_cloud_server;
    use crate::collab::community_proto::{BlogPost, CreateBlogPostRequest};

    let lab = Lab::new();
    let cloud_dir = lab.root.join("cloud-blog-vis");
    let srv = start_test_cloud_server(&cloud_dir, Some("xd".into())).unwrap();
    let base_addr = srv.addr.clone();

    let (_, alice) = auth_register(
        &base_addr,
        &AuthRegisterRequest {
            username: "alice_blog".into(),
            password: "password123".into(),
            display_name: "Alice".into(),
            user_color: "#1F6E5C".into(),
            existing_user_id: None,
            claim_proofs: vec![],
        },
    )
    .unwrap();
    let (_, bob) = auth_register(
        &base_addr,
        &AuthRegisterRequest {
            username: "bob_blog".into(),
            password: "password123".into(),
            display_name: "Bob".into(),
            user_color: "#2B5B84".into(),
            existing_user_id: None,
            claim_proofs: vec![],
        },
    )
    .unwrap();

    // 1. Alice creates a private draft with full V3 fields -> server preserves visibility="draft" & V3 metadata
    let draft_req = CreateBlogPostRequest {
        pool_id: Some("pool_1".into()),
        folder_id: Some("f_sub".into()),
        folder_name: "子目录1".into(),
        ref_paper_title: "Ref Paper".into(),
        title: "Alice Private Draft".into(),
        summary: "Draft summary".into(),
        visibility: Some("draft".into()),
        category: Some("reading".into()),
        expires_at: None,
        content_md: "Secret notes".into(),
        is_markdown: Some(true),
        attachments: "qa.gif\na.pdf".into(),
        tags: "精读".into(),
    };
    // Keep the HTTP requests and status assertions on the same transport as
    // login. This uses the local desktop pipe on Windows and TCP elsewhere.
    let posts = |token: Option<&str>, post: Option<&CreateBlogPostRequest>| {
        use axum::body::{to_bytes, Body};
        use hyper::Request;
        let mut builder = Request::builder()
            .uri("/api/public/posts")
            .header("Host", &base_addr);
        if let Some(token) = token {
            builder = builder.header("X-Auth-Token", token);
        }
        let req = if let Some(payload) = post {
            builder
                .method("POST")
                .header("Content-Type", "application/json")
                .body(Body::from(serde_json::to_vec(payload).unwrap()))
        } else {
            builder.method("GET").body(Body::empty())
        }
        .unwrap();
        super::transport::run(async {
            let response = super::transport::request(&base_addr, req).await?;
            let status = response.status();
            let bytes = to_bytes(Body::new(response.into_body()), 1024 * 1024)
                .await
                .map_err(|e| e.to_string())?;
            Ok((status, bytes))
        })
        .unwrap()
    };
    let list_posts = |token: Option<&str>| -> Vec<BlogPost> {
        let (status, data) = posts(token, None);
        assert!(status.is_success(), "list posts returned {status}");
        serde_json::from_slice(&data).unwrap()
    };
    let (status, data) = posts(Some(&alice.auth_token), Some(&draft_req));
    assert!(status.is_success(), "create draft returned {status}");
    let created: BlogPost = serde_json::from_slice(&data).unwrap();
    assert_eq!(created.visibility, "draft");
    assert_eq!(created.category, "reading");
    assert_eq!(created.pool_id.as_deref(), Some("pool_1"));
    assert_eq!(created.folder_id.as_deref(), Some("f_sub"));
    assert_eq!(created.attachments, "qa.gif\na.pdf");

    // 2. Alice sees her own draft, while Bob and unauthenticated callers MUST NOT see it!
    let alice_list = list_posts(Some(&alice.auth_token));
    assert_eq!(alice_list.len(), 1);
    assert_eq!(alice_list[0].visibility, "draft");
    assert_eq!(alice_list[0].attachments, "qa.gif\na.pdf");

    let bob_list = list_posts(Some(&bob.auth_token));
    assert!(
        bob_list.is_empty(),
        "Bob must NEVER see Alice's private draft"
    );

    let anon_list = list_posts(None);
    assert!(
        anon_list.is_empty(),
        "anonymous caller must NEVER see Alice's draft"
    );

    // 3. Invalid visibility & urgent without valid <=15d deadline must return HTTP 400
    let bad_vis = CreateBlogPostRequest {
        visibility: Some("invalid_mode".into()),
        ..draft_req.clone()
    };
    assert_eq!(posts(Some(&alice.auth_token), Some(&bad_vis)).0, 400);

    let bad_urgent = CreateBlogPostRequest {
        visibility: Some("public".into()),
        category: Some("urgent".into()),
        expires_at: None,
        ..draft_req
    };
    assert_eq!(posts(Some(&alice.auth_token), Some(&bad_urgent)).0, 400);

    drop(srv);
}

#[test]
fn developer_binding_guest_review_and_invite_limits() {
    use super::cloud_server::start_test_cloud_server;
    use serde_json::json;
    let lab=Lab::new();
    let dir=lab.root.join("verification");
    let server=start_test_cloud_server(&dir,None).unwrap();
    let register=|name:&str|auth_register(&server.addr,&AuthRegisterRequest{
        username:name.into(),password:"examplePass123".into(),display_name:"dev_admin_test".into(),
        user_color:"#1F6E5C".into(),existing_user_id:None,claim_proofs:vec![]
    }).unwrap().1;
    let admin=register("dev_admin_test");
    let guest=register("guest01");
    let student=register("student01");
    let endpoint="/api/community/verification";
    let status=json!({"action":"status"});
    assert_eq!(verification_call(&server.addr,&admin.auth_token,endpoint,&status).unwrap()["admin"],false);
    drop(server);
    // Simulate binding the developer account via server-side configuration (FOLIOLAB_DEVELOPER_USERNAME / ID).
    let db=rusqlite::Connection::open(dir.join("accounts.sqlite3")).unwrap();
    db.execute(
        "INSERT OR REPLACE INTO developer_binding(singleton, user_id) SELECT 1, user_id FROM accounts WHERE username='dev_admin_test'",
        [],
    ).unwrap();
    drop(db);
    let srv=start_test_cloud_server(&dir,None).unwrap();
    let call=|who:&AuthResponse,path:&str,req|verification_call(&srv.addr,&who.auth_token,path,&req);
    assert_eq!(call(&admin,endpoint,status.clone()).unwrap()["admin"],true);
    assert_eq!(call(&guest,endpoint,status.clone()).unwrap()["admin"],false);
    let create="/api/auth/endorse/create";
    let invite=json!({"lab_name":"","max_uses":9});
    assert!(call(&guest,create,invite.clone()).is_err());
    let applied=call(&guest,endpoint,json!({"action":"apply","university":"清华大学"})).unwrap();
    let approve=json!({"action":"approve","id":applied["requests"][0]["id"]});
    assert!(call(&student,endpoint,approve.clone()).is_err());
    call(&admin,endpoint,approve.clone()).unwrap();
    assert!(call(&admin,endpoint,approve).is_err());
    let code=call(&guest,create,invite.clone()).unwrap();
    assert_eq!(code["max_uses"],1);
    // Cannot generate a second active code while one is still active
    assert!(call(&guest,create,invite.clone()).is_err());
    // Revoking an unused code frees the 1-code quota so the user can regenerate
    call(&guest,endpoint,json!({"action":"revoke","code":code["code"]})).unwrap();
    let replacement=call(&guest,create,invite.clone()).unwrap();
    assert_eq!(replacement["max_uses"],1);
    // D27: Bound developer with developer_mode=false and no verified university CANNOT issue a cross-school code
    assert!(call(&admin,create,invite.clone()).is_err());
    let dev_invite=json!({"lab_name":"","max_uses":9,"developer_mode":true});
    let cross=call(&admin,create,dev_invite.clone()).unwrap();
    call(&admin,create,dev_invite).unwrap();
    let redeem="/api/auth/endorse/redeem";
    assert!(call(&student,redeem,json!({"code":cross["code"]})).is_err());
    let profile=call(&student,redeem,json!({"code":cross["code"],"university":"北京大学"})).unwrap();
    assert_eq!(profile["endorsed_university"],"北京大学");
}

#[test]
fn account_deletion_verifies_password_and_purges_account_data() {
    use super::cloud_server::start_test_cloud_server;
    use super::protocol::AuthDeleteAccountRequest;
    use serde_json::json;

    let lab = Lab::new();
    let dir = lab.root.join("delete_account");
    let srv = start_test_cloud_server(&dir, None).unwrap();

    // Register developer-named account + second peer to exercise ALL FK cascades
    let (_, alice) = auth_register(
        &srv.addr,
        &AuthRegisterRequest {
            username: "shiscool".into(),
            password: "secretPass123".into(),
            display_name: "Alice".into(),
            user_color: "#1F6E5C".into(),
            existing_user_id: None,
            claim_proofs: vec![],
        },
    )
    .unwrap();
    let (_, bob) = auth_register(
        &srv.addr,
        &AuthRegisterRequest {
            username: "bob_peer".into(),
            password: "bobPassword123".into(),
            display_name: "Bob".into(),
            user_color: "#2B5B84".into(),
            existing_user_id: None,
            claim_proofs: vec![],
        },
    )
    .unwrap();

    // Populate developer_binding, verification_requests, user_verification, endorse_codes,
    // public_pools + peer's paper, blog_posts + peer's comment & like!
    {
        let db = rusqlite::Connection::open(dir.join("accounts.sqlite3")).unwrap();
        db.execute(
            "INSERT OR REPLACE INTO developer_binding(singleton, user_id) VALUES(1, ?1)",
            [&alice.user_id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO verification_requests(id, user_id, university, note, status, created_at)
             VALUES('vr1', ?1, '清华大学', 'test', 'pending', '2026-01-01T00:00:00Z')",
            [&alice.user_id],
        )
        .unwrap();
        db.execute(
            "INSERT OR REPLACE INTO user_verification(user_id, edu_verified, edu_university, updated_at)
             VALUES(?1, 1, '清华大学', '2026-01-01T00:00:00Z')",
            [&alice.user_id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO endorse_codes(code, creator_user_id, creator_name, university, lab_name, max_uses, used_count, created_at)
             VALUES('CODE1', ?1, 'Alice', '清华大学', '', 1, 0, '2026-01-01T00:00:00Z')",
            [&alice.user_id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO public_pools(id, title, owner_id, owner_name, created_at)
             VALUES('pool_a', 'Alice Pool', ?1, 'Alice', '2026-01-01T00:00:00Z')",
            [&alice.user_id],
        )
        .unwrap();
        // Bob contributes a paper to Alice's pool (FK -> public_pools ON DELETE CASCADE)
        db.execute(
            "INSERT INTO public_pool_papers(id, pool_id, title, contributor_id, contributor_name, created_at)
             VALUES('pp_b', 'pool_a', 'Bob Paper', ?1, 'Bob', '2026-01-01T00:00:00Z')",
            [&bob.user_id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO blog_posts(id, title, content_md, author_id, author_name, created_at)
             VALUES('post_a', 'Alice Post', 'hi', ?1, 'Alice', '2026-01-01T00:00:00Z')",
            [&alice.user_id],
        )
        .unwrap();
        // Bob comments & likes Alice's post (FK -> blog_posts ON DELETE CASCADE)
        db.execute(
            "INSERT INTO blog_comments(id, post_id, author_id, author_name, content, created_at)
             VALUES('c_b', 'post_a', ?1, 'Bob', 'nice', '2026-01-01T00:00:00Z')",
            [&bob.user_id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO blog_likes(post_id, user_id) VALUES('post_a', ?1)",
            [&bob.user_id],
        )
        .unwrap();
    }

    // Also create a cloud group owned by Alice with Bob joined as member (D02)
    let (room_url, room) = create_cloud_group_with_auth(
        &srv.addr,
        Some(&alice.auth_token),
        &CreateGroupRequest {
            group_name: "Alice Shared Lab".into(),
            user_id: alice.user_id.clone(),
            user_name: "Alice".into(),
            user_color: "#1F6E5C".into(),
            server_key: None,
        },
    )
    .unwrap();
    let bob_join = join_group(
        &room_url,
        &JoinRequest {
            pin: room.pin.clone(),
            resume_token: None,
            user_id: bob.user_id.clone(),
            user_name: "Bob".into(),
            user_color: "#2B5B84".into(),
        },
    )
    .unwrap();
    assert!(fetch_sync_events(&room_url, &room.token, 0).is_ok());
    assert!(fetch_sync_events(&room_url, &bob_join.token, 0).is_ok());

    // Empty & wrong passwords must fail and preserve account & session
    assert!(auth_delete_account(
        &srv.addr,
        &alice.auth_token,
        &AuthDeleteAccountRequest {
            password: String::new(),
        },
    )
    .is_err());
    assert!(auth_delete_account(
        &srv.addr,
        &alice.auth_token,
        &AuthDeleteAccountRequest {
            password: "wrongPassword".into(),
        },
    )
    .is_err());
    assert!(auth_groups(&srv.addr, &alice.auth_token).is_ok());

    // Correct password permanently deletes account & cascades cleanly under PRAGMA foreign_keys = ON
    auth_delete_account(
        &srv.addr,
        &alice.auth_token,
        &AuthDeleteAccountRequest {
            password: "secretPass123".into(),
        },
    )
    .unwrap();
    assert!(auth_groups(&srv.addr, &alice.auth_token).is_err());
    // D02: Alice's old cloud room token must IMMEDIATELY fail sync!
    assert!(fetch_sync_events(&room_url, &room.token, 0).is_err());
    // Bob's membership & shared room sync must remain completely unaffected!
    assert!(fetch_sync_events(&room_url, &bob_join.token, 0).is_ok());
    assert!(auth_login(
        &srv.addr,
        &AuthLoginRequest {
            username: "shiscool".into(),
            password: "secretPass123".into(),
        },
    )
    .is_err());
    // Bob's account & session must remain completely unaffected
    assert!(auth_groups(&srv.addr, &bob.auth_token).is_ok());
    assert!(verification_call(
        &srv.addr,
        &bob.auth_token,
        "/api/community/verification",
        &json!({"action": "status"}),
    )
    .is_ok());
    // D02 restart check: after server restart, Alice's old room token MUST stay revoked while Bob still syncs!
    drop(srv);
    let srv2 = start_test_cloud_server(&dir, None).unwrap();
    let room_url2 = format!("{}/g/{}", srv2.addr, room.group_id);
    assert!(fetch_sync_events(&room_url2, &room.token, 0).is_err());
    assert!(fetch_sync_events(&room_url2, &bob_join.token, 0).is_ok());
    drop(srv2);
}

#[test]
fn cloud_presence_stealth_and_dev_bind_university() {
    use super::cloud_server::start_test_cloud_server;
    use serde_json::json;

    let dir = std::env::temp_dir().join(format!("foliolab_presence_{}", Uuid::new_v4()));
    let srv = start_test_cloud_server(&dir, None).unwrap();
    let register = |name: &str| {
        auth_register(
            &srv.addr,
            &AuthRegisterRequest {
                username: name.into(),
                password: "secretPass123".into(),
                display_name: name.into(),
                user_color: "#4B575B".into(),
                existing_user_id: None,
                claim_proofs: vec![],
            },
        )
        .unwrap()
        .1
    };
    let dev = register("dev_xidian");
    let student = register("stu_xidian");

    // Non-developer cannot call dev_bind
    assert!(verification_call(
        &srv.addr,
        &student.auth_token,
        "/api/community/verification",
        &json!({"action": "dev_bind", "university": "西安电子科技大学"}),
    )
    .is_err());

    // Bind dev_xidian as developer in accounts DB
    let accounts_db = rusqlite::Connection::open(dir.join("accounts.sqlite3")).unwrap();
    accounts_db
        .execute(
            "INSERT OR REPLACE INTO developer_binding(singleton, user_id)
             SELECT 1, user_id FROM accounts WHERE username = 'dev_xidian'",
            [],
        )
        .unwrap();

    // Developer binds self into 西安电子科技大学
    let bound = verification_call(
        &srv.addr,
        &dev.auth_token,
        "/api/community/verification",
        &json!({"action": "dev_bind", "university": "西安电子科技大学"}),
    )
    .unwrap();
    assert_eq!(bound["profile"]["endorsed"], json!(true));
    assert_eq!(
        bound["profile"]["endorsed_university"],
        json!("西安电子科技大学")
    );

    // Merely being logged into the local library does NOT count as online in Public Library
    let stats_idle = verification_call(
        &srv.addr,
        &dev.auth_token,
        "/api/community/university-stats",
        &json!({"university": "西安电子科技大学"}),
    )
    .unwrap();
    assert_eq!(stats_idle["online"], json!(0));
    assert_eq!(stats_idle["total"], json!(1));
    assert_eq!(stats_idle["members"].as_array().unwrap().len(), 1);

    // Opening Public Library (non-stealth) marks user online and visible
    verification_call(
        &srv.addr,
        &dev.auth_token,
        "/api/community/presence",
        &json!({"online": true, "stealth": false}),
    )
    .unwrap();
    let stats_online = verification_call(
        &srv.addr,
        &dev.auth_token,
        "/api/community/university-stats",
        &json!({"university": "西安电子科技大学"}),
    )
    .unwrap();
    assert_eq!(stats_online["online"], json!(1));
    assert_eq!(stats_online["total"], json!(1));
    assert_eq!(stats_online["members"].as_array().unwrap().len(), 1);
    assert_eq!(stats_online["members"][0]["online"], json!(true));

    // Enabling stealth hides user from members list while keeping online=1 and total=1
    verification_call(
        &srv.addr,
        &dev.auth_token,
        "/api/community/presence",
        &json!({"online": true, "stealth": true}),
    )
    .unwrap();
    let stats_stealth = verification_call(
        &srv.addr,
        &dev.auth_token,
        "/api/community/university-stats",
        &json!({"university": "西安电子科技大学"}),
    )
    .unwrap();
    assert_eq!(stats_stealth["online"], json!(1));
    assert_eq!(stats_stealth["total"], json!(1));
    assert_eq!(stats_stealth["members"].as_array().unwrap().len(), 0);

    // Closing Public Library marks user offline immediately
    verification_call(
        &srv.addr,
        &dev.auth_token,
        "/api/community/presence",
        &json!({"online": false, "stealth": true}),
    )
    .unwrap();
    let stats_off = verification_call(
        &srv.addr,
        &dev.auth_token,
        "/api/community/university-stats",
        &json!({"university": "西安电子科技大学"}),
    )
    .unwrap();
    assert_eq!(stats_off["online"], json!(0));
    assert_eq!(stats_off["total"], json!(1));

    drop(srv);
    let _ = std::fs::remove_dir_all(&dir);
}
