//! Multi-group cloud relay & storage server for FolioLab.
//! Hosts unlimited independent collaboration rooms over a single public IP:Port (e.g. 0.0.0.0:19876),
//! requiring no domain name or ICP filing. All group journals, members, PINs, and PDFs persist on disk.
use super::community_proto::{
    match_edu_cn_university, AddPoolPaperRequest, AffiliationRequest, BlogComment, BlogPost,
    CreateBlogCommentRequest, CreateBlogPostRequest, CreatePoolRequest, EduSendCodeRequest,
    EduSendCodeResponse, EduVerifyRequest, EndorseCodeRecord, EndorseCreateRequest,
    EndorseRedeemRequest, PoolMemberInfo, PublicPool, PublicPoolPaper, VerificationProfile,
};
use super::files::{handle_download, handle_upload};
use super::protocol::{
    AccountGroupRecord, AuthDeleteAccountRequest, AuthLoginRequest, AuthProfileRequest,
    AuthRegisterRequest, AuthResponse, CreateGroupRequest, CreateGroupResponse, JoinRequest,
};
use super::server::{handle_join_with_prefix, handle_sync, handle_ws, HubState, SyncQuery, WsQuery};
use super::store::valid_profile;
use crate::models::{now, valid_color, GroupInfo};
use axum::body::Body;
use axum::extract::{ws::WebSocketUpgrade, ConnectInfo, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::SocketAddr;
#[cfg(test)]
use std::path::Path as FsPath;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

const PASSWORD_ROUNDS: u32 = 50_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RoomMeta {
    owner_id: String,
    group: GroupInfo,
}

struct AccountRow {
    user_id: String,
    username: String,
    display_name: String,
    user_color: String,
    password_salt: String,
    password_hash: String,
}

struct CloudInner {
    data_dir: PathBuf,
    server_key: Option<String>,
    accounts_db: Connection,
    hubs: HashMap<String, HubState>,
    join_attempts: HashMap<std::net::IpAddr, (Instant, u16)>,
    auth_attempts: HashMap<std::net::IpAddr, (Instant, u16)>,
    create_attempts: HashMap<std::net::IpAddr, (Instant, u16)>,
    /// Active users currently viewing the Public Library window: user_id -> (last_heartbeat, stealth)
    community_presence: HashMap<String, (Instant, bool)>,
}

fn hash_password(password: &str, salt: &str) -> String {
    let mut buf = format!("{salt}:{password}").into_bytes();
    let mut digest = [0u8; 32];
    for _ in 0..PASSWORD_ROUNDS {
        let mut h = Sha256::new();
        h.update(&buf);
        h.update(salt.as_bytes());
        digest = h.finalize().into();
        buf = digest.to_vec();
    }
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn valid_username(u: &str) -> bool {
    let len = u.chars().count();
    (3..=32).contains(&len)
        && !u.chars().any(|c| c.is_whitespace() || c.is_control())
        && u.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn init_accounts_db(path: &std::path::Path) -> Result<Connection, String> {
    let db = Connection::open(path).map_err(|e| format!("无法打开账号数据库：{e}"))?;
    db.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS accounts (
             user_id TEXT PRIMARY KEY,
             username TEXT NOT NULL UNIQUE COLLATE NOCASE,
             display_name TEXT NOT NULL,
             user_color TEXT NOT NULL,
             password_salt TEXT NOT NULL,
             password_hash TEXT NOT NULL,
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS developer_binding (
             singleton INTEGER PRIMARY KEY CHECK(singleton=1), user_id TEXT REFERENCES accounts(user_id)
         );
         CREATE TABLE IF NOT EXISTS verification_requests (
             id TEXT PRIMARY KEY,user_id TEXT NOT NULL REFERENCES accounts(user_id),university TEXT NOT NULL,
             note TEXT NOT NULL,status TEXT NOT NULL DEFAULT 'pending',created_at TEXT NOT NULL
         );
         CREATE UNIQUE INDEX IF NOT EXISTS pending_verification ON verification_requests(user_id) WHERE status='pending';
         CREATE TABLE IF NOT EXISTS sessions (
             token TEXT PRIMARY KEY,
             user_id TEXT NOT NULL,
             created_at TEXT NOT NULL,
             FOREIGN KEY(user_id) REFERENCES accounts(user_id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS user_verification (
             user_id TEXT PRIMARY KEY,
             edu_email TEXT NOT NULL DEFAULT '',
             edu_university TEXT NOT NULL DEFAULT '',
             edu_verified INTEGER NOT NULL DEFAULT 0,
             endorsed INTEGER NOT NULL DEFAULT 0,
             endorsed_university TEXT NOT NULL DEFAULT '',
             endorsed_lab TEXT NOT NULL DEFAULT '',
             endorsed_by TEXT NOT NULL DEFAULT '',
             self_university TEXT NOT NULL DEFAULT '',
             self_department TEXT NOT NULL DEFAULT '',
             updated_at TEXT NOT NULL DEFAULT '',
             FOREIGN KEY(user_id) REFERENCES accounts(user_id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS edu_otp_codes (
             user_id TEXT PRIMARY KEY,
             edu_email TEXT NOT NULL,
             university TEXT NOT NULL,
             code_hash TEXT NOT NULL,
             expires_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS endorse_codes (
             code TEXT PRIMARY KEY,
             creator_user_id TEXT NOT NULL,
             creator_name TEXT NOT NULL,
             university TEXT NOT NULL,
             lab_name TEXT NOT NULL,
             max_uses INTEGER NOT NULL,
             used_count INTEGER NOT NULL DEFAULT 0,
             created_at TEXT NOT NULL,
             expires_at TEXT NOT NULL DEFAULT '',
             revoked INTEGER NOT NULL DEFAULT 0
         );
         CREATE TABLE IF NOT EXISTS public_pools (
             id TEXT PRIMARY KEY,
             title TEXT NOT NULL,
             description TEXT NOT NULL DEFAULT '',
             university TEXT NOT NULL DEFAULT '',
             department TEXT NOT NULL DEFAULT '',
             discipline TEXT NOT NULL DEFAULT '',
             visibility TEXT NOT NULL DEFAULT 'public',
             owner_id TEXT NOT NULL,
             owner_name TEXT NOT NULL,
             owner_edu_verified INTEGER NOT NULL DEFAULT 0,
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS public_pool_papers (
             id TEXT PRIMARY KEY,
             pool_id TEXT NOT NULL,
             title TEXT NOT NULL,
             authors TEXT NOT NULL DEFAULT '',
             year TEXT NOT NULL DEFAULT '',
             journal TEXT NOT NULL DEFAULT '',
             doi TEXT NOT NULL DEFAULT '',
             abstract_text TEXT NOT NULL DEFAULT '',
             contributor_id TEXT NOT NULL,
             contributor_name TEXT NOT NULL,
             created_at TEXT NOT NULL,
             FOREIGN KEY(pool_id) REFERENCES public_pools(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS blog_posts (
             id TEXT PRIMARY KEY,
             pool_id TEXT,
             folder_id TEXT,
             folder_name TEXT NOT NULL DEFAULT '',
             ref_paper_title TEXT NOT NULL DEFAULT '',
             title TEXT NOT NULL,
             summary TEXT NOT NULL DEFAULT '',
             visibility TEXT NOT NULL DEFAULT 'public',
             category TEXT NOT NULL DEFAULT 'normal',
             expires_at TEXT,
             content_md TEXT NOT NULL,
             is_markdown INTEGER NOT NULL DEFAULT 1,
             attachments TEXT NOT NULL DEFAULT '',
             tags TEXT NOT NULL DEFAULT '',
             author_id TEXT NOT NULL,
             author_name TEXT NOT NULL,
             author_university TEXT NOT NULL DEFAULT '',
             author_edu_verified INTEGER NOT NULL DEFAULT 0,
             author_endorsed INTEGER NOT NULL DEFAULT 0,
             author_role TEXT NOT NULL DEFAULT '',
             version INTEGER NOT NULL DEFAULT 1,
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS blog_comments (
             id TEXT PRIMARY KEY,
             post_id TEXT NOT NULL,
             parent_comment_id TEXT,
             author_id TEXT NOT NULL,
             author_name TEXT NOT NULL,
             author_university TEXT NOT NULL DEFAULT '',
             author_edu_verified INTEGER NOT NULL DEFAULT 0,
             author_endorsed INTEGER NOT NULL DEFAULT 0,
             content TEXT NOT NULL,
             created_at TEXT NOT NULL,
             FOREIGN KEY(post_id) REFERENCES blog_posts(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS blog_likes (
             post_id TEXT NOT NULL,
             user_id TEXT NOT NULL,
             PRIMARY KEY (post_id, user_id),
             FOREIGN KEY(post_id) REFERENCES blog_posts(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS discussion_public (
             group_id TEXT PRIMARY KEY,
             group_name TEXT NOT NULL,
             owner_id TEXT NOT NULL,
             is_public INTEGER NOT NULL DEFAULT 0,
             updated_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS discussion_join_requests (
             group_id TEXT NOT NULL,
             user_id TEXT NOT NULL,
             user_name TEXT NOT NULL,
             user_color TEXT NOT NULL DEFAULT '#4B575B',
             status TEXT NOT NULL DEFAULT 'pending',
             token TEXT NOT NULL DEFAULT '',
             created_at TEXT NOT NULL,
             resolved_at TEXT NOT NULL DEFAULT '',
             PRIMARY KEY(group_id, user_id)
         );",
    )
    .map_err(|e| format!("初始化账号表失败：{e}"))?;
    apply_developer_binding_from_env(&db);
    Ok(db)
}

fn apply_developer_binding_from_env(db: &Connection) {
    if let Ok(raw_id) = std::env::var("FOLIOLAB_DEVELOPER_ID") {
        let uid = raw_id.trim();
        if !uid.is_empty() {
            let _ = db.execute(
                "INSERT OR REPLACE INTO developer_binding(singleton, user_id)
                 SELECT 1, user_id FROM accounts WHERE user_id = ?1",
                [uid],
            );
            return;
        }
    }
    if let Ok(raw_user) = std::env::var("FOLIOLAB_DEVELOPER_USERNAME") {
        let uname = raw_user.trim();
        if !uname.is_empty() {
            let _ = db.execute(
                "INSERT OR REPLACE INTO developer_binding(singleton, user_id)
                 SELECT 1, user_id FROM accounts WHERE username = ?1",
                [uname],
            );
        }
    }
}

#[derive(Clone)]
pub(crate) struct CloudState {
    inner: Arc<Mutex<CloudInner>>,
}

impl CloudState {
    pub fn open(data_dir: PathBuf, server_key: Option<String>) -> Result<Self, String> {
        std::fs::create_dir_all(&data_dir).map_err(|e| format!("无法创建数据目录：{e}"))?;
        let accounts_db = init_accounts_db(&data_dir.join("accounts.sqlite3"))?;
        let _ = accounts_db.execute("ALTER TABLE endorse_codes ADD COLUMN expires_at TEXT NOT NULL DEFAULT ''", []);
        let _ = accounts_db.execute("ALTER TABLE endorse_codes ADD COLUMN revoked INTEGER NOT NULL DEFAULT 0", []);
        let _ = accounts_db.execute("ALTER TABLE user_verification ADD COLUMN stealth INTEGER NOT NULL DEFAULT 0", []);
        let _ = accounts_db.execute("ALTER TABLE public_pools ADD COLUMN announcement TEXT NOT NULL DEFAULT ''", []);
        let mut hubs = HashMap::new();
        if let Ok(entries) = std::fs::read_dir(&data_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let meta_path = path.join("meta.json");
                let Ok(raw) = std::fs::read_to_string(&meta_path) else {
                    continue;
                };
                let Ok(meta) = serde_json::from_str::<RoomMeta>(&raw) else {
                    continue;
                };
                if Uuid::parse_str(&meta.group.id).is_err() {
                    continue;
                }
                if let Ok(hub) = HubState::open(meta.group.clone(), meta.owner_id, path) {
                    hubs.insert(meta.group.id, hub);
                }
            }
        }
        Ok(Self {
            inner: Arc::new(Mutex::new(CloudInner {
                data_dir,
                server_key: server_key
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty()),
                accounts_db,
                hubs,
                join_attempts: HashMap::new(),
                auth_attempts: HashMap::new(),
                create_attempts: HashMap::new(),
                community_presence: HashMap::new(),
            })),
        })
    }

    pub fn group_count(&self) -> usize {
        self.inner.lock().unwrap().hubs.len()
    }

    fn get_hub(&self, group_id: &str) -> Option<HubState> {
        self.inner.lock().unwrap().hubs.get(group_id).cloned()
    }

    fn groups_for_user(&self, user_id: &str) -> Vec<AccountGroupRecord> {
        let hubs: Vec<HubState> = self.inner.lock().unwrap().hubs.values().cloned().collect();
        let mut groups: Vec<AccountGroupRecord> = hubs
            .iter()
            .filter_map(|h| h.account_group_record(user_id))
            .collect();
        groups.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.group_name.cmp(&b.group_name)));
        groups
    }
}

pub(crate) fn cloud_router(state: CloudState) -> Router {
    Router::new()
        .route("/api/health", get(handle_health))
        .route("/api/auth/register", post(handle_auth_register))
        .route("/api/auth/login", post(handle_auth_login))
        .route("/api/auth/groups", get(handle_auth_groups))
        .route("/api/auth/profile", post(handle_auth_profile))
        .route("/api/auth/logout", post(handle_auth_logout))
        .route("/api/auth/delete-account", post(handle_auth_delete_account))
        .route("/api/community/verification", post(handle_verification))
        .route("/api/community/presence", post(handle_community_presence))
        .route("/api/community/university-stats", post(handle_university_stats))
        .route("/api/community/profile", get(handle_community_profile))
        .route("/api/discussion/public", get(handle_list_public_discussions))
        .route("/api/discussion/visibility", post(handle_set_discussion_visibility))
        .route("/api/discussion/apply", post(handle_apply_discussion))
        .route("/api/discussion/requests", get(handle_list_discussion_requests))
        .route("/api/discussion/request/resolve", post(handle_resolve_discussion_request))
        .route("/api/auth/edu/send-code", post(handle_edu_send_code))
        .route("/api/auth/edu/verify", post(handle_edu_verify))
        .route("/api/auth/endorse/create", post(handle_endorse_create))
        .route("/api/auth/endorse/redeem", post(handle_endorse_redeem))
        .route("/api/auth/endorse/list", get(handle_endorse_list))
        .route("/api/auth/endorse/clear", post(handle_endorse_clear))
        .route("/api/auth/affiliation", post(handle_affiliation))
        .route("/api/public/pools", get(handle_list_pools).post(handle_create_pool))
        .route(
            "/api/public/pools/{pool_id}/papers",
            get(handle_list_pool_papers).post(handle_add_pool_paper),
        )
        .route("/api/public/posts", get(handle_list_posts).post(handle_create_post))
        .route(
            "/api/public/posts/{post_id}/comments",
            get(handle_list_comments).post(handle_create_comment),
        )
        .route(
            "/api/public/export/comments",
            get(handle_export_public_comments),
        )
        .route("/api/public/posts/{post_id}/like", post(handle_toggle_like))
        .route("/api/groups/create", post(handle_create_group))
        .route("/api/join", post(handle_root_join))
        .route("/g/{group_id}/api/join", post(handle_group_join))
        .route("/g/{group_id}/api/sync", get(handle_group_sync))
        .route("/g/{group_id}/api/dissolve", post(handle_group_dissolve))
        .route("/g/{group_id}/api/files/upload", post(handle_group_upload))
        .route("/g/{group_id}/api/files/{sha256}", get(handle_group_download))
        .route("/g/{group_id}/ws", get(handle_group_ws))
        .with_state(state)
}

#[allow(dead_code)]
pub(crate) async fn serve_cloud(
    bind: SocketAddr,
    data_dir: PathBuf,
    server_key: Option<String>,
) -> Result<(), String> {
    let state = CloudState::open(data_dir, server_key)?;
    let count = state.group_count();
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|e| format!("监听 {bind} 失败：{e}"))?;
    let actual = listener.local_addr().unwrap_or(bind);
    println!("FolioLab Cloud Server listening on http://{actual} (loaded {count} group(s))");
    axum::serve(
        listener,
        cloud_router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .map_err(|e| format!("服务器运行异常：{e}"))
}

#[cfg(test)]
pub(crate) struct RunningCloudServer {
    pub addr: String,
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

#[cfg(test)]
impl Drop for RunningCloudServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

#[cfg(test)]
pub(crate) fn start_test_cloud_server(
    data_dir: &FsPath,
    server_key: Option<String>,
) -> Result<RunningCloudServer, String> {
    let state = CloudState::open(data_dir.to_path_buf(), server_key)?;
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<SocketAddr, String>>();
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        else {
            let _ = ready_tx.send(Err("Failed to build tokio runtime".into()));
            return;
        };
        rt.block_on(async move {
            let listener = match tokio::net::TcpListener::bind(("127.0.0.1", 0)).await {
                Ok(l) => l,
                Err(e) => {
                    let _ = ready_tx.send(Err(e.to_string()));
                    return;
                }
            };
            let actual = listener.local_addr().unwrap();
            let app = cloud_router(state);
            // Exercise the same local transport as the desktop hub on Windows.
            // The TCP listener remains available for the standalone server.
            #[cfg(all(windows, not(feature = "server-only")))]
            if let Err(err) = super::transport::local::serve(actual.port(), app.clone()) {
                let _ = ready_tx.send(Err(err));
                return;
            }
            let _ = ready_tx.send(Ok(actual));
            let _ = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await;
        });
    });
    let actual = ready_rx
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| "Cloud server failed to start".to_owned())??;
    Ok(RunningCloudServer {
        addr: actual.to_string(),
        shutdown_tx: Some(shutdown_tx),
    })
}

async fn handle_health(State(cloud): State<CloudState>) -> impl IntoResponse {
    let groups = cloud.group_count();
    Json(serde_json::json!({
        "ok": true,
        "service": "foliolab-server",
        "version": env!("CARGO_PKG_VERSION"),
        "groups": groups,
        "accounts": true,
    }))
}

fn is_rate_limited(
    map: &mut HashMap<std::net::IpAddr, (Instant, u16)>,
    ip: std::net::IpAddr,
    limit: u16,
) -> bool {
    let now_at = Instant::now();
    map.retain(|_, (at, _)| now_at.duration_since(*at) < Duration::from_secs(60));
    map.get(&ip).is_some_and(|(_, count)| *count >= limit)
}

fn record_rate_attempt(
    map: &mut HashMap<std::net::IpAddr, (Instant, u16)>,
    ip: std::net::IpAddr,
) {
    let now_at = Instant::now();
    map.retain(|_, (at, _)| now_at.duration_since(*at) < Duration::from_secs(60));
    let entry = map.entry(ip).or_insert((now_at, 0));
    entry.1 = entry.1.saturating_add(1);
}

fn account_by_token(db: &Connection, headers: &HeaderMap) -> Option<(String, AccountRow)> {
    let token = headers.get("x-auth-token")?.to_str().ok()?.trim().to_owned();
    if token.is_empty() {
        return None;
    }
    let row = db
        .query_row(
            "SELECT a.user_id, a.username, a.display_name, a.user_color, a.password_salt, a.password_hash
             FROM sessions s JOIN accounts a ON a.user_id = s.user_id
             WHERE s.token = ?1",
            [&token],
            |r| {
                Ok(AccountRow {
                    user_id: r.get(0)?,
                    username: r.get(1)?,
                    display_name: r.get(2)?,
                    user_color: r.get(3)?,
                    password_salt: r.get(4)?,
                    password_hash: r.get(5)?,
                })
            },
        )
        .ok()?;
    Some((token, row))
}

async fn handle_auth_register(
    State(cloud): State<CloudState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(req): Json<AuthRegisterRequest>,
) -> Response {
    let username = req.username.trim().to_owned();
    if !valid_username(&username) {
        return (
            StatusCode::BAD_REQUEST,
            "用户名需为 3–32 位字母、数字、中文或 _ - .，不能含空格。",
        )
            .into_response();
    }
    let pw_chars = req.password.chars().count();
    if !(6..=128).contains(&pw_chars) {
        return (StatusCode::BAD_REQUEST, "密码长度需为 6–128 位。").into_response();
    }
    let display_name = if req.display_name.trim().is_empty() {
        username.clone()
    } else {
        req.display_name.trim().to_owned()
    };
    if display_name.chars().count() > 40 || display_name.chars().any(char::is_control) {
        return (StatusCode::BAD_REQUEST, "昵称需为 1–40 个有效字符。").into_response();
    }
    let user_color = if valid_color(&req.user_color) {
        req.user_color.clone()
    } else {
        "#CC785C".to_owned()
    };

    // Check rate limit before expensive hashing, and compute the password hash off the mutex lock.
    {
        let mut inner = cloud.inner.lock().unwrap();
        if is_rate_limited(&mut inner.auth_attempts, addr.ip(), 20) {
            return StatusCode::TOO_MANY_REQUESTS.into_response();
        }
    }
    let salt = Uuid::new_v4().simple().to_string();
    let password_for_hash = req.password.clone();
    let salt_for_hash = salt.clone();
    let Ok(pw_hash) = tokio::task::spawn_blocking(move || {
        hash_password(&password_for_hash, &salt_for_hash)
    })
    .await
    else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };

    let (auth_token, user_id) = {
        let mut inner = cloud.inner.lock().unwrap();
        if is_rate_limited(&mut inner.auth_attempts, addr.ip(), 20) {
            return StatusCode::TOO_MANY_REQUESTS.into_response();
        }
        let exists: Option<String> = inner
            .accounts_db
            .query_row(
                "SELECT user_id FROM accounts WHERE username = ?1 COLLATE NOCASE",
                [&username],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);
        if exists.is_some() {
            record_rate_attempt(&mut inner.auth_attempts, addr.ip());
            return (StatusCode::CONFLICT, "该用户名已被注册，请换一个或直接登录。").into_response();
        }

        // Only adopt an existing unclaimed user_id if either no room references it yet OR the caller
        // presents a valid (group_id, access_token) proof belonging to that user_id on this server.
        let mut chosen_user_id = Uuid::new_v4().to_string();
        if let Some(candidate) = req.existing_user_id.as_deref().map(str::trim) {
            if Uuid::parse_str(candidate).is_ok() {
                let claimed: Option<String> = inner
                    .accounts_db
                    .query_row(
                        "SELECT user_id FROM accounts WHERE user_id = ?1",
                        [candidate],
                        |r| r.get(0),
                    )
                    .optional()
                    .unwrap_or(None);
                if claimed.is_none() {
                    let referenced_by_room = inner.hubs.values().any(|h| h.has_user(candidate));
                    let has_valid_proof = req.claim_proofs.iter().any(|proof| {
                        inner
                            .hubs
                            .get(proof.group_id.trim())
                            .is_some_and(|h| h.verify_member_token(candidate, proof.access_token.trim()))
                    });
                    if !referenced_by_room || has_valid_proof {
                        chosen_user_id = candidate.to_owned();
                    }
                }
            }
        }

        let created = now();
        if let Err(err) = inner.accounts_db.execute(
            "INSERT INTO accounts(user_id, username, display_name, user_color, password_salt, password_hash, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![chosen_user_id, username, display_name, user_color, salt, pw_hash, created],
        ) {
            return (StatusCode::INTERNAL_SERVER_ERROR, format!("创建账号失败：{err}")).into_response();
        }

        let token = Uuid::new_v4().to_string();
        if let Err(err) = inner.accounts_db.execute(
            "INSERT INTO sessions(token, user_id, created_at) VALUES(?1, ?2, ?3)",
            params![token, chosen_user_id, created],
        ) {
            return (StatusCode::INTERNAL_SERVER_ERROR, format!("创建登录会话失败：{err}")).into_response();
        }
        (token, chosen_user_id)
    };

    let groups = cloud.groups_for_user(&user_id);
    Json(AuthResponse {
        auth_token,
        user_id,
        username,
        display_name,
        user_color,
        groups,
    })
    .into_response()
}

async fn handle_auth_login(
    State(cloud): State<CloudState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(req): Json<AuthLoginRequest>,
) -> Response {
    let username = req.username.trim().to_owned();
    if username.is_empty() || req.password.is_empty() {
        return (StatusCode::BAD_REQUEST, "请输入用户名和密码。").into_response();
    }

    // Fetch account under short lock, then run password KDF off-lock (with dummy hash on miss).
    let maybe_acc: Option<AccountRow> = {
        let mut inner = cloud.inner.lock().unwrap();
        if is_rate_limited(&mut inner.auth_attempts, addr.ip(), 20) {
            return StatusCode::TOO_MANY_REQUESTS.into_response();
        }
        inner
            .accounts_db
            .query_row(
                "SELECT user_id, username, display_name, user_color, password_salt, password_hash
                 FROM accounts WHERE username = ?1 COLLATE NOCASE",
                [&username],
                |r| {
                    Ok(AccountRow {
                        user_id: r.get(0)?,
                        username: r.get(1)?,
                        display_name: r.get(2)?,
                        user_color: r.get(3)?,
                        password_salt: r.get(4)?,
                        password_hash: r.get(5)?,
                    })
                },
            )
            .optional()
            .unwrap_or(None)
    };

    let salt_for_check = maybe_acc
        .as_ref()
        .map(|a| a.password_salt.clone())
        .unwrap_or_else(|| "00000000000000000000000000000000".to_owned());
    let password_for_check = req.password.clone();
    let Ok(computed) = tokio::task::spawn_blocking(move || {
        hash_password(&password_for_check, &salt_for_check)
    })
    .await
    else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };

    let (auth_token, acc) = {
        let mut inner = cloud.inner.lock().unwrap();
        let Some(acc) = maybe_acc else {
            record_rate_attempt(&mut inner.auth_attempts, addr.ip());
            return (StatusCode::UNAUTHORIZED, "用户名或密码不正确。").into_response();
        };
        if !constant_time_eq(&computed, &acc.password_hash) {
            record_rate_attempt(&mut inner.auth_attempts, addr.ip());
            return (StatusCode::UNAUTHORIZED, "用户名或密码不正确。").into_response();
        }
        let token = Uuid::new_v4().to_string();
        if let Err(err) = inner.accounts_db.execute(
            "INSERT INTO sessions(token, user_id, created_at) VALUES(?1, ?2, ?3)",
            params![token, acc.user_id, now()],
        ) {
            return (StatusCode::INTERNAL_SERVER_ERROR, format!("创建登录会话失败：{err}")).into_response();
        }
        (token, acc)
    };

    let groups = cloud.groups_for_user(&acc.user_id);
    Json(AuthResponse {
        auth_token,
        user_id: acc.user_id,
        username: acc.username,
        display_name: acc.display_name,
        user_color: acc.user_color,
        groups,
    })
    .into_response()
}

async fn handle_auth_groups(State(cloud): State<CloudState>, headers: HeaderMap) -> Response {
    let Some((token, acc)) = ({
        let inner = cloud.inner.lock().unwrap();
        account_by_token(&inner.accounts_db, &headers)
    }) else {
        return (StatusCode::UNAUTHORIZED, "登录会话已失效，请重新登录。").into_response();
    };
    let groups = cloud.groups_for_user(&acc.user_id);
    Json(AuthResponse {
        auth_token: token,
        user_id: acc.user_id,
        username: acc.username,
        display_name: acc.display_name,
        user_color: acc.user_color,
        groups,
    })
    .into_response()
}

async fn handle_auth_profile(
    State(cloud): State<CloudState>,
    headers: HeaderMap,
    Json(req): Json<AuthProfileRequest>,
) -> Response {
    let display_name = req.display_name.trim().to_owned();
    if display_name.is_empty()
        || display_name.chars().count() > 40
        || display_name.chars().any(char::is_control)
        || !valid_color(&req.user_color)
    {
        return (StatusCode::BAD_REQUEST, "请输入 1–40 字的有效昵称和颜色。").into_response();
    }
    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "登录会话已失效，请重新登录。").into_response();
    };
    let name_taken: bool = inner
        .accounts_db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM accounts WHERE LOWER(display_name) = LOWER(?1) AND user_id <> ?2)",
            params![display_name, acc.user_id],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if name_taken {
        return (StatusCode::CONFLICT, "该用户名称已被占用，请更换一个。").into_response();
    }
    if let Err(err) = inner.accounts_db.execute(
        "UPDATE accounts SET display_name = ?1, user_color = ?2 WHERE user_id = ?3",
        params![display_name, req.user_color, acc.user_id],
    ) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn handle_auth_logout(State(cloud): State<CloudState>, headers: HeaderMap) -> Response {
    if let Some(token) = headers.get("x-auth-token").and_then(|v| v.to_str().ok()) {
        let inner = cloud.inner.lock().unwrap();
        let _ = inner
            .accounts_db
            .execute("DELETE FROM sessions WHERE token = ?1", [token.trim()]);
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn handle_auth_delete_account(
    State(cloud): State<CloudState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<AuthDeleteAccountRequest>,
) -> Response {
    if req.password.is_empty() {
        return (StatusCode::BAD_REQUEST, "请输入登录密码以确认注销账号。").into_response();
    }
    let acc = {
        let mut inner = cloud.inner.lock().unwrap();
        if is_rate_limited(&mut inner.auth_attempts, addr.ip(), 15) {
            return StatusCode::TOO_MANY_REQUESTS.into_response();
        }
        let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
            return (StatusCode::UNAUTHORIZED, "登录会话已失效，请重新登录。").into_response();
        };
        acc
    };

    let salt = acc.password_salt.clone();
    let pw = req.password.clone();
    let Ok(computed) = tokio::task::spawn_blocking(move || hash_password(&pw, &salt)).await
    else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };

    let mut inner = cloud.inner.lock().unwrap();
    // Re-verify session token is still valid after off-lock password hashing
    let Some((_, live_acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "登录会话已失效，请重新登录。").into_response();
    };
    if live_acc.user_id != acc.user_id {
        return (StatusCode::UNAUTHORIZED, "登录会话已失效，请重新登录。").into_response();
    }
    if !constant_time_eq(&computed, &live_acc.password_hash) {
        record_rate_attempt(&mut inner.auth_attempts, addr.ip());
        return (StatusCode::UNAUTHORIZED, "登录密码不正确，无法注销账号。").into_response();
    }

    let uid = live_acc.user_id.clone();
    let res = (|| -> rusqlite::Result<()> {
        let tx = inner.accounts_db.transaction()?;
        tx.execute("DELETE FROM developer_binding WHERE user_id = ?1", [&uid])?;
        tx.execute("DELETE FROM verification_requests WHERE user_id = ?1", [&uid])?;
        tx.execute("DELETE FROM edu_otp_codes WHERE user_id = ?1", [&uid])?;
        tx.execute("DELETE FROM endorse_codes WHERE creator_user_id = ?1", [&uid])?;
        tx.execute("DELETE FROM blog_likes WHERE user_id = ?1", [&uid])?;
        tx.execute("DELETE FROM blog_comments WHERE author_id = ?1", [&uid])?;
        tx.execute("DELETE FROM blog_posts WHERE author_id = ?1", [&uid])?;
        tx.execute("DELETE FROM public_pool_papers WHERE contributor_id = ?1", [&uid])?;
        tx.execute("DELETE FROM public_pools WHERE owner_id = ?1", [&uid])?;
        tx.execute("DELETE FROM sessions WHERE user_id = ?1", [&uid])?;
        tx.execute("DELETE FROM user_verification WHERE user_id = ?1", [&uid])?;
        tx.execute("DELETE FROM accounts WHERE user_id = ?1", [&uid])?;
        tx.commit()
    })();
    if let Err(err) = res {
        return (StatusCode::INTERNAL_SERVER_ERROR, format!("注销账号失败：{err}")).into_response();
    }
    // D02: Revoke deleted user's room tokens & admin grants across all cloud hubs (preserving other members & shared data)
    let data_dir = inner.data_dir.clone();
    let hub_list: Vec<(String, HubState)> = inner
        .hubs
        .iter()
        .map(|(gid, h)| (gid.clone(), h.clone()))
        .collect();
    drop(inner);
    for (gid, hub) in hub_list {
        let was_owner = hub.revoke_user(&uid);
        if was_owner {
            let meta_path = data_dir.join(&gid).join("meta.json");
            if let Ok(raw) = std::fs::read_to_string(&meta_path) {
                if let Ok(mut meta) = serde_json::from_str::<RoomMeta>(&raw) {
                    if meta.owner_id == uid {
                        meta.owner_id.clear();
                        meta.group.access_token.clear();
                        if let Ok(updated) = serde_json::to_string_pretty(&meta) {
                            let _ = std::fs::write(&meta_path, updated);
                        }
                    }
                }
            }
        }
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn handle_create_group(
    State(cloud): State<CloudState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<CreateGroupRequest>,
) -> Response {
    let group_name = req.group_name.trim().to_owned();
    if group_name.is_empty()
        || group_name.chars().count() > 80
        || group_name.chars().any(char::is_control)
    {
        return (StatusCode::BAD_REQUEST, "群组名称需为 1–80 个有效字符。").into_response();
    }
    if !valid_profile(&req.user_id, &req.user_name, &req.user_color) {
        return (StatusCode::BAD_REQUEST, "创建者身份信息无效。").into_response();
    }

    let mut inner = cloud.inner.lock().unwrap();
    if is_rate_limited(&mut inner.create_attempts, addr.ip(), 10) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    if let Some(expected_key) = inner.server_key.clone() {
        let provided = req.server_key.as_deref().unwrap_or("").trim();
        if !constant_time_eq(provided, &expected_key) {
            record_rate_attempt(&mut inner.create_attempts, addr.ip());
            return (StatusCode::FORBIDDEN, "服务器创建口令不正确。").into_response();
        }
    }

    // Bind room ownership to the authenticated account if X-Auth-Token is provided;
    // block unauthenticated callers from impersonating an already-registered account's user_id.
    let owner_id = if headers.get("x-auth-token").is_some() {
        let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
            record_rate_attempt(&mut inner.create_attempts, addr.ip());
            return (StatusCode::UNAUTHORIZED, "登录会话已失效，请重新登录。").into_response();
        };
        acc.user_id
    } else {
        let claimed: Option<String> = inner
            .accounts_db
            .query_row(
                "SELECT user_id FROM accounts WHERE user_id = ?1",
                [&req.user_id],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);
        if claimed.is_some() {
            record_rate_attempt(&mut inner.create_attempts, addr.ip());
            return (StatusCode::UNAUTHORIZED, "该用户已绑定云端账号，请先登录后再创建群组。").into_response();
        }
        req.user_id.clone()
    };
    record_rate_attempt(&mut inner.create_attempts, addr.ip());

    let dup_group: bool = inner
        .accounts_db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM account_groups WHERE LOWER(group_name) = LOWER(?1))",
            [&group_name],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if dup_group {
        return (StatusCode::CONFLICT, "该讨论组名称已存在，请更换名称。").into_response();
    }
    let existing_pins: Vec<String> = inner.hubs.values().map(HubState::group_pin).collect();
    let mut pin = String::new();
    for _ in 0..64 {
        let candidate = format!("{:06}", Uuid::new_v4().as_u128() % 1_000_000);
        if !existing_pins.iter().any(|p| p == &candidate) {
            pin = candidate;
            break;
        }
    }
    if pin.is_empty() {
        return (StatusCode::INTERNAL_SERVER_ERROR, "无法分配唯一邀请码。").into_response();
    }

    let group_id = Uuid::new_v4().to_string();
    let token = Uuid::new_v4().to_string();
    let group = GroupInfo {
        id: group_id.clone(),
        name: group_name.clone(),
        role: "host".to_owned(),
        host_addr: String::new(),
        pin: pin.clone(),
        access_token: token.clone(),
        last_seq: 0,
        created_at: now(),
    };
    let room_dir = inner.data_dir.join(&group_id);
    if let Err(err) = std::fs::create_dir_all(&room_dir) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    let meta = RoomMeta {
        owner_id: owner_id.clone(),
        group: group.clone(),
    };
    let Ok(meta_json) = serde_json::to_string_pretty(&meta) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if let Err(err) = std::fs::write(room_dir.join("meta.json"), meta_json) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    let hub = match HubState::open(group, owner_id, room_dir) {
        Ok(h) => h,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    inner.hubs.insert(group_id.clone(), hub);

    Json(CreateGroupResponse {
        group_id: group_id.clone(),
        group_name,
        pin,
        token,
        current_seq: 0,
        route_prefix: Some(format!("/g/{group_id}")),
    })
    .into_response()
}

/// Root-level `/api/join` finds the target room by its unique 6-digit PIN so classmates
/// only need `IP:19876` + `6-digit PIN` to join any cloud room.
async fn handle_root_join(
    State(cloud): State<CloudState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(req): Json<JoinRequest>,
) -> Response {
    let pin = req.pin.trim().to_owned();
    let matched: Option<(String, HubState)> = {
        let mut inner = cloud.inner.lock().unwrap();
        if is_rate_limited(&mut inner.join_attempts, addr.ip(), 15) {
            return StatusCode::TOO_MANY_REQUESTS.into_response();
        }
        let found = inner
            .hubs
            .iter()
            .find(|(_, hub)| hub.group_pin() == pin)
            .map(|(gid, hub)| (gid.clone(), hub.clone()));
        if found.is_none() {
            record_rate_attempt(&mut inner.join_attempts, addr.ip());
        }
        found
    };
    let Some((group_id, hub)) = matched else {
        return (StatusCode::UNAUTHORIZED, "邀请码无效或房间不存在。").into_response();
    };
    handle_join_with_prefix(hub, addr.ip(), req, Some(format!("/g/{group_id}"))).await
}

async fn handle_group_join(
    State(cloud): State<CloudState>,
    Path(group_id): Path<String>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(req): Json<JoinRequest>,
) -> Response {
    let Some(hub) = cloud.get_hub(&group_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    handle_join_with_prefix(hub, addr.ip(), req, Some(format!("/g/{group_id}"))).await
}

async fn handle_group_sync(
    State(cloud): State<CloudState>,
    Path(group_id): Path<String>,
    headers: HeaderMap,
    Query(q): Query<SyncQuery>,
) -> Response {
    let Some(hub) = cloud.get_hub(&group_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    handle_sync(State(hub), headers, Query(q)).await
}

async fn handle_group_dissolve(
    State(cloud): State<CloudState>,
    Path(group_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let token = headers
        .get("x-group-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_owned();
    let Some(hub) = cloud.get_hub(&group_id) else {
        return (StatusCode::NOT_FOUND, "群组不存在或已被解散。").into_response();
    };
    if Uuid::parse_str(&group_id).is_err() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if !hub.is_owner_token(&token) {
        return (StatusCode::FORBIDDEN, "只有群主可以解散群组。").into_response();
    }
    let room_dir = {
        let mut inner = cloud.inner.lock().unwrap();
        inner.hubs.remove(&group_id);
        inner.data_dir.join(&group_id)
    };
    drop(hub);
    let _ = std::fs::remove_dir_all(&room_dir);
    Json(serde_json::json!({ "ok": true, "dissolved": group_id })).into_response()
}

async fn handle_group_upload(
    State(cloud): State<CloudState>,
    Path(group_id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let Some(hub) = cloud.get_hub(&group_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    handle_upload(State(hub), headers, body).await
}

async fn handle_group_download(
    State(cloud): State<CloudState>,
    Path((group_id, sha256)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some(hub) = cloud.get_hub(&group_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    handle_download(State(hub), headers, Path(sha256)).await
}

async fn handle_group_ws(
    State(cloud): State<CloudState>,
    Path(group_id): Path<String>,
    Query(q): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let Some(hub) = cloud.get_hub(&group_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    handle_ws(State(hub), Query(q), ws).await
}

fn load_verification_profile(db: &Connection, user_id: &str) -> VerificationProfile {
    db.query_row(
        "SELECT user_id, edu_email, edu_university, edu_verified, endorsed, endorsed_university,
                endorsed_lab, endorsed_by, self_university, self_department
         FROM user_verification WHERE user_id = ?1",
        [user_id],
        |r| {
            Ok(VerificationProfile {
                user_id: r.get(0)?,
                edu_email: r.get(1)?,
                edu_university: r.get(2)?,
                edu_verified: r.get::<_, i64>(3)? != 0,
                endorsed: r.get::<_, i64>(4)? != 0,
                endorsed_university: r.get(5)?,
                endorsed_lab: r.get(6)?,
                endorsed_by: r.get(7)?,
                self_university: r.get(8)?,
                self_department: r.get(9)?,
                ..Default::default()
            })
        },
    )
    .optional()
    .unwrap_or(None)
    .unwrap_or_else(|| VerificationProfile {
        user_id: user_id.to_owned(),
        ..Default::default()
    })
}

fn generate_6digit_code() -> String {
    let raw = Uuid::new_v4();
    let bytes = raw.as_bytes();
    let num = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) % 1_000_000;
    format!("{num:06}")
}

fn hash_otp(user_id: &str, code: &str) -> String {
    let mut h = Sha256::new();
    h.update(user_id.as_bytes());
    h.update(b":");
    h.update(code.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

// 开发者权限只绑定升级前已存在的账号。显示名、客户端标志及后注册的同名账号均无效。
fn developer(db:&Connection, uid:&str)->bool {
    db.query_row("SELECT EXISTS(SELECT 1 FROM developer_binding WHERE user_id=?1)",[uid],|r|r.get(0)).unwrap_or(false)
}
fn can_contribute(db:&Connection,uid:&str)->bool {
    let profile=load_verification_profile(db,uid);
    profile.edu_verified || profile.endorsed || developer(db,uid)
}

async fn handle_verification(State(cloud):State<CloudState>, headers:HeaderMap,
    Json(req):Json<serde_json::Value>)->Response {
    use serde_json::json;
    let inner=cloud.inner.lock().unwrap();
    let db=&inner.accounts_db;
    let Some((_,acc))=account_by_token(db,&headers) else {
        return (StatusCode::UNAUTHORIZED,"请先登录").into_response();
    };
    let uid=&acc.user_id;
    let admin=developer(db,uid);
    let field=|key:&str| req[key].as_str().unwrap_or("").trim();
    let result=(|| -> rusqlite::Result<serde_json::Value>{
        let tx=db.unchecked_transaction()?;
        match field("action"){
            "apply" if !can_contribute(&tx,uid) && !field("university").is_empty()
                && field("university").len()<=256 && field("note").len()<=4096 => {
                if tx.execute("INSERT OR IGNORE INTO verification_requests(id,user_id,university,note,created_at) VALUES(?1,?2,?3,?4,?5)",
                    params![Uuid::new_v4().to_string(),uid,field("university"),field("note"),now()])?!=1 {
                    return Err(rusqlite::Error::QueryReturnedNoRows);
                }
            }
            action @ ("approve"|"reject") if admin => {
                let (target,uni):(String,String)=tx.query_row("SELECT user_id,university FROM verification_requests WHERE id=?1 AND status='pending'",[field("id")],|r|Ok((r.get(0)?,r.get(1)?)))?;
                if action=="approve" {
                    if can_contribute(&tx,&target){return Err(rusqlite::Error::QueryReturnedNoRows);}
                    tx.execute("INSERT INTO user_verification(user_id,endorsed,endorsed_university,endorsed_by,updated_at)
                        VALUES(?1,1,?2,'管理员认证',?3) ON CONFLICT(user_id) DO UPDATE SET endorsed=1,endorsed_university=excluded.endorsed_university,endorsed_by=excluded.endorsed_by,updated_at=excluded.updated_at",params![target,uni,now()])?;
                }
                tx.execute("UPDATE verification_requests SET status=?1 WHERE id=?2",params![action,field("id")])?;
            }
            "revoke" => {
                let code = field("code");
                let existing: Option<(u32, u32, i64)> = tx
                    .query_row(
                        "SELECT used_count, max_uses, COALESCE(revoked, 0) FROM endorse_codes WHERE creator_user_id=?1 AND code=?2",
                        params![uid, code],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .ok();
                match existing {
                    Some((_, _, rev)) if rev != 0 => {
                        return Err(rusqlite::Error::FromSqlConversionFailure(
                            0,
                            rusqlite::types::Type::Text,
                            "该邀请码已提前收回".into(),
                        ));
                    }
                    Some((used, max_u, _)) if used >= max_u || used > 0 => {
                        return Err(rusqlite::Error::FromSqlConversionFailure(
                            0,
                            rusqlite::types::Type::Text,
                            "该邀请码已被使用，无法收回（已消耗个人邀请名额）".into(),
                        ));
                    }
                    Some(_) => {
                        if tx.execute(
                            "UPDATE endorse_codes SET revoked = 1 WHERE creator_user_id=?1 AND code=?2 AND revoked = 0 AND used_count = 0",
                            params![uid, code],
                        )? != 1 {
                            return Err(rusqlite::Error::QueryReturnedNoRows);
                        }
                    }
                    None => return Err(rusqlite::Error::QueryReturnedNoRows),
                }
            }
            "dev_bind" if admin && !field("university").is_empty() && field("university").len() <= 256 => {
                let uni = field("university");
                tx.execute(
                    "INSERT INTO user_verification(user_id, endorsed, endorsed_university, endorsed_by, self_university, updated_at)
                     VALUES(?1, 1, ?2, '开发者认证', ?2, ?3)
                     ON CONFLICT(user_id) DO UPDATE SET
                       endorsed = 1,
                       endorsed_university = excluded.endorsed_university,
                       endorsed_by = '开发者认证',
                       self_university = CASE WHEN self_university = '' THEN excluded.self_university ELSE self_university END,
                       updated_at = excluded.updated_at",
                    params![uid, uni, now()],
                )?;
            }
            "clear" => {
                tx.execute("UPDATE user_verification SET edu_email='',edu_verified=0,edu_university='',endorsed=0,endorsed_university='',endorsed_by='',endorsed_lab='' WHERE user_id=?1",[uid])?;
            }
            "status"=>{},
            _=>return Err(rusqlite::Error::InvalidQuery)
        }
        let requests=tx.prepare("SELECT v.id,v.user_id,a.display_name,v.university,v.note,v.status,v.created_at FROM verification_requests v JOIN accounts a ON a.user_id=v.user_id WHERE (?1 AND v.status='pending') OR v.user_id=?2 ORDER BY v.created_at DESC")?
            .query_map(params![admin,uid],|r|Ok(json!({"id":r.get::<_,String>(0)?,"user_id":r.get::<_,String>(1)?,"user_name":r.get::<_,String>(2)?,"university":r.get::<_,String>(3)?,"note":r.get::<_,String>(4)?,"status":r.get::<_,String>(5)?,"created_at":r.get::<_,String>(6)?})))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let codes=tx.prepare("SELECT code,university,lab_name,creator_name,max_uses,used_count,created_at,COALESCE(expires_at,''),COALESCE(revoked,0) FROM endorse_codes WHERE creator_user_id=?1 ORDER BY created_at DESC")?
            .query_map([uid],|r|Ok(EndorseCodeRecord{code:r.get(0)?,university:r.get(1)?,lab_name:r.get(2)?,creator_name:r.get(3)?,max_uses:r.get(4)?,used_count:r.get(5)?,created_at:r.get(6)?,expires_at:r.get(7)?,revoked:r.get::<_,i64>(8)?!=0}))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        tx.commit()?;
        Ok(json!({"admin":admin,"profile":load_verification_profile(db,uid),"requests":requests,"codes":codes}))
    })();
    match result{
        Ok(v)=>Json(v).into_response(),
        Err(rusqlite::Error::InvalidQuery)=>(StatusCode::FORBIDDEN,"无权操作或申请信息不完整").into_response(),
        Err(rusqlite::Error::FromSqlConversionFailure(_,_,err))=>(StatusCode::CONFLICT,err.to_string()).into_response(),
        Err(rusqlite::Error::QueryReturnedNoRows)=>(StatusCode::CONFLICT,"已提交或状态已变化，请刷新").into_response(),
        Err(_)=>(StatusCode::INTERNAL_SERVER_ERROR,"认证数据保存失败").into_response()
    }
}

const COMMUNITY_PRESENCE_TTL: Duration = Duration::from_secs(65);

async fn handle_community_presence(
    State(cloud): State<CloudState>,
    headers: HeaderMap,
    Json(req): Json<serde_json::Value>,
) -> Response {
    let online = req["online"].as_bool().unwrap_or(true);
    let stealth = req["stealth"].as_bool().unwrap_or(false);
    let mut inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录").into_response();
    };
    let uid = acc.user_id.clone();
    let ts = now();
    let _ = inner.accounts_db.execute(
        "INSERT INTO user_verification(user_id, stealth, updated_at)
         VALUES(?1, ?2, ?3)
         ON CONFLICT(user_id) DO UPDATE SET stealth = excluded.stealth, updated_at = excluded.updated_at",
        params![uid, if stealth { 1 } else { 0 }, ts],
    );
    let now_inst = Instant::now();
    inner
        .community_presence
        .retain(|_, (at, _)| now_inst.duration_since(*at) < COMMUNITY_PRESENCE_TTL);
    if online {
        inner.community_presence.insert(uid, (now_inst, stealth));
    } else {
        inner.community_presence.remove(&uid);
    }
    Json(serde_json::json!({ "ok": true, "online": online, "stealth": stealth })).into_response()
}

async fn handle_university_stats(
    State(cloud): State<CloudState>,
    Json(req): Json<serde_json::Value>,
) -> Response {
    let uni = req["university"].as_str().unwrap_or("").trim();
    if uni.is_empty() {
        return Json(serde_json::json!({ "university": "", "online": 0, "total": 0, "members": [] }))
            .into_response();
    }
    let mut inner = cloud.inner.lock().unwrap();
    let now_inst = Instant::now();
    inner
        .community_presence
        .retain(|_, (at, _)| now_inst.duration_since(*at) < COMMUNITY_PRESENCE_TTL);
    let rows: Vec<(String, String, String, bool, bool)> = inner
        .accounts_db
        .prepare(
            "SELECT uv.user_id, a.display_name, a.user_color,
                    COALESCE(uv.stealth, 0) != 0,
                    EXISTS(SELECT 1 FROM developer_binding db WHERE db.user_id = uv.user_id)
             FROM user_verification uv
             INNER JOIN accounts a ON a.user_id = uv.user_id
             WHERE (uv.edu_verified != 0 AND uv.edu_university = ?1)
                OR (uv.endorsed != 0 AND uv.endorsed_university = ?1)",
        )
        .ok()
        .and_then(|mut stmt| {
            stmt.query_map([uni], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, bool>(3)?,
                    r.get::<_, bool>(4)?,
                ))
            })
            .ok()
            .map(|it| it.flatten().collect())
        })
        .unwrap_or_default();

    let total = rows.len();
    let mut online_count = 0usize;
    let mut visible_members = Vec::new();
    for (uid, display_name, user_color, db_stealth, is_admin) in rows {
        let presence = inner.community_presence.get(&uid).copied();
        let is_online = presence.is_some();
        if is_online {
            online_count += 1;
        }
        let is_stealth = db_stealth || presence.is_some_and(|(_, st)| st);
        if !is_stealth {
            visible_members.push(PoolMemberInfo {
                user_id: uid,
                display_name,
                user_color,
                academic_role: String::new(),
                is_owner: false,
                is_admin,
                online: is_online,
            });
        }
    }
    visible_members.sort_by(|a, b| {
        b.online
            .cmp(&a.online)
            .then_with(|| b.is_admin.cmp(&a.is_admin))
            .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
    });
    Json(serde_json::json!({
        "university": uni,
        "online": online_count,
        "total": total,
        "members": visible_members,
    }))
    .into_response()
}

async fn handle_community_profile(State(cloud): State<CloudState>, headers: HeaderMap) -> Response {
    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    Json(load_verification_profile(&inner.accounts_db, &acc.user_id)).into_response()
}

#[derive(Deserialize)]
struct DiscussionVisibilityRequest {
    group_id: String,
    is_public: bool,
}

#[derive(Deserialize)]
struct DiscussionApplyRequest {
    group_id: String,
}

#[derive(Deserialize)]
struct DiscussionResolveRequest {
    group_id: String,
    user_id: String,
    approve: bool,
}

async fn handle_list_public_discussions(State(cloud): State<CloudState>) -> Response {
    let rows: Vec<(String, String, String, String)> = {
        let inner = cloud.inner.lock().unwrap();
        inner
            .accounts_db
            .prepare(
                "SELECT group_id, group_name, owner_id, updated_at FROM discussion_public
                 WHERE is_public = 1 ORDER BY group_name COLLATE NOCASE",
            )
            .ok()
            .and_then(|mut stmt| {
                stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                    .ok()
                    .map(|rows| rows.flatten().collect())
            })
            .unwrap_or_default()
    };
    let list: Vec<serde_json::Value> = rows
        .into_iter()
        .filter_map(|(gid, name, owner_id, updated_at)| {
            let hub = cloud.get_hub(&gid)?;
            Some(serde_json::json!({
                "group_id": gid,
                "group_name": name,
                "is_public": true,
                "owner_id": owner_id,
                "member_count": hub.member_count().max(1),
                "updated_at": updated_at,
            }))
        })
        .collect();
    Json(list).into_response()
}

async fn handle_set_discussion_visibility(
    State(cloud): State<CloudState>,
    headers: HeaderMap,
    Json(req): Json<DiscussionVisibilityRequest>,
) -> Response {
    let Some((_, acc)) = ({
        let inner = cloud.inner.lock().unwrap();
        account_by_token(&inner.accounts_db, &headers)
    }) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    let Some(hub) = cloud.get_hub(&req.group_id) else {
        return (StatusCode::NOT_FOUND, "讨论组不存在").into_response();
    };
    if hub.owner_id() != acc.user_id {
        return (StatusCode::FORBIDDEN, "仅群主可设置公开状态").into_response();
    }
    let group_name = hub.group_name();
    let inner = cloud.inner.lock().unwrap();
    if let Err(err) = inner.accounts_db.execute(
        "INSERT INTO discussion_public(group_id, group_name, owner_id, is_public, updated_at)
         VALUES(?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(group_id) DO UPDATE SET
           group_name = excluded.group_name,
           owner_id = excluded.owner_id,
           is_public = excluded.is_public,
           updated_at = excluded.updated_at",
        params![
            req.group_id,
            group_name,
            acc.user_id,
            if req.is_public { 1 } else { 0 },
            now()
        ],
    ) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn handle_apply_discussion(
    State(cloud): State<CloudState>,
    headers: HeaderMap,
    Json(req): Json<DiscussionApplyRequest>,
) -> Response {
    let Some((_, acc)) = ({
        let inner = cloud.inner.lock().unwrap();
        account_by_token(&inner.accounts_db, &headers)
    }) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    let Some(hub) = cloud.get_hub(&req.group_id) else {
        return (StatusCode::NOT_FOUND, "讨论组不存在").into_response();
    };
    if hub.has_user(&acc.user_id) {
        return (StatusCode::CONFLICT, "你已经是该讨论组成员").into_response();
    }
    let inner = cloud.inner.lock().unwrap();
    let is_public: bool = inner
        .accounts_db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM discussion_public WHERE group_id = ?1 AND is_public = 1)",
            [&req.group_id],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
        != 0;
    if !is_public {
        return (StatusCode::FORBIDDEN, "该讨论组未公开，请使用邀请码或 PIN 加入").into_response();
    }
    if let Err(err) = inner.accounts_db.execute(
        "INSERT INTO discussion_join_requests(group_id, user_id, user_name, user_color, status, created_at)
         VALUES(?1, ?2, ?3, ?4, 'pending', ?5)
         ON CONFLICT(group_id, user_id) DO UPDATE SET
           user_name = excluded.user_name,
           user_color = excluded.user_color,
           status = CASE WHEN discussion_join_requests.status = 'approved' THEN 'approved' ELSE 'pending' END,
           created_at = excluded.created_at",
        params![
            req.group_id,
            acc.user_id,
            acc.display_name,
            acc.user_color,
            now()
        ],
    ) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    Json(serde_json::json!({ "ok": true, "message": "已提交加入申请，等待群主审核" })).into_response()
}

async fn handle_list_discussion_requests(
    State(cloud): State<CloudState>,
    headers: HeaderMap,
) -> Response {
    let Some((_, acc)) = ({
        let inner = cloud.inner.lock().unwrap();
        account_by_token(&inner.accounts_db, &headers)
    }) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    let inner = cloud.inner.lock().unwrap();
    let row_mapper = |r: &rusqlite::Row<'_>| {
        Ok(serde_json::json!({
            "group_id": r.get::<_, String>(0)?,
            "group_name": r.get::<_, String>(1)?,
            "user_id": r.get::<_, String>(2)?,
            "user_name": r.get::<_, String>(3)?,
            "status": r.get::<_, String>(4)?,
            "created_at": r.get::<_, String>(5)?,
        }))
    };
    let incoming: Vec<serde_json::Value> = inner
        .accounts_db
        .prepare(
            "SELECT r.group_id, COALESCE(p.group_name,''), r.user_id, r.user_name, r.status, r.created_at
             FROM discussion_join_requests r
             JOIN discussion_public p ON p.group_id = r.group_id
             WHERE p.owner_id = ?1 ORDER BY r.created_at DESC",
        )
        .ok()
        .and_then(|mut s| {
            s.query_map([&acc.user_id], row_mapper)
                .ok()
                .map(|rows| rows.flatten().collect())
        })
        .unwrap_or_default();
    let outgoing: Vec<serde_json::Value> = inner
        .accounts_db
        .prepare(
            "SELECT r.group_id, COALESCE(p.group_name,''), r.user_id, r.user_name, r.status, r.created_at
             FROM discussion_join_requests r
             LEFT JOIN discussion_public p ON p.group_id = r.group_id
             WHERE r.user_id = ?1 ORDER BY r.created_at DESC",
        )
        .ok()
        .and_then(|mut s| {
            s.query_map([&acc.user_id], row_mapper)
                .ok()
                .map(|rows| rows.flatten().collect())
        })
        .unwrap_or_default();
    Json(serde_json::json!({ "incoming": incoming, "outgoing": outgoing })).into_response()
}

async fn handle_resolve_discussion_request(
    State(cloud): State<CloudState>,
    headers: HeaderMap,
    Json(req): Json<DiscussionResolveRequest>,
) -> Response {
    let Some((_, acc)) = ({
        let inner = cloud.inner.lock().unwrap();
        account_by_token(&inner.accounts_db, &headers)
    }) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    let Some(hub) = cloud.get_hub(&req.group_id) else {
        return (StatusCode::NOT_FOUND, "讨论组不存在").into_response();
    };
    if hub.owner_id() != acc.user_id {
        return (StatusCode::FORBIDDEN, "仅群主可处理加入申请").into_response();
    }
    let token = if req.approve {
        match hub.admit_approved(&req.user_id) {
            Ok(token) => token,
            Err(err) => return (StatusCode::BAD_REQUEST, err).into_response(),
        }
    } else {
        String::new()
    };
    let inner = cloud.inner.lock().unwrap();
    let status = if req.approve { "approved" } else { "rejected" };
    let _ = inner.accounts_db.execute(
        "UPDATE discussion_join_requests
         SET status = ?1, token = ?2, resolved_at = ?3
         WHERE group_id = ?4 AND user_id = ?5",
        params![status, token, now(), req.group_id, req.user_id],
    );
    Json(serde_json::json!({ "ok": true, "status": status })).into_response()
}

#[cfg(test)]
mod export_privacy_tests {
    use super::*;

    #[test]
    fn public_comment_export_sanitizes_mentions_only() {
        assert_eq!(
            sanitize_export_comment_content("@shiscool 测试 @alice，完成"),
            "@*** 测试 @***，完成"
        );
    }
}

#[cfg(feature="server-only")]
fn deliver_otp(to:&str,code:&str)->Result<(),Box<dyn std::error::Error>>{
    use lettre::{Message,SmtpTransport,Transport,transport::smtp::authentication::Credentials};
    let host=std::env::var("FOLIOLAB_SMTP_HOST")?;
    let user=std::env::var("FOLIOLAB_SMTP_USER")?;
    let pass=std::env::var("FOLIOLAB_SMTP_PASS")?;
    let port=std::env::var("FOLIOLAB_SMTP_PORT").unwrap_or_else(|_|"465".into()).parse::<u16>()?;
    let from=std::env::var("FOLIOLAB_SMTP_FROM").unwrap_or_else(|_|user.clone());
    let message=Message::builder().from(from.parse()?).to(to.parse()?).subject("FolioLab 教育邮箱认证")
        .body(format!("验证码为 {code}，10 分钟内有效。如非本人申请，请忽略此邮件。"))?;
    let transport=if port==465 {SmtpTransport::relay(&host)?} else {SmtpTransport::starttls_relay(&host)?};
    transport.port(port).credentials(Credentials::new(user,pass)).build().send(&message)?;
    Ok(())
}

#[cfg(not(feature="server-only"))]
fn deliver_otp(_: &str,_:&str)->Result<(),()> {Err(())}

async fn handle_edu_send_code(
    State(cloud): State<CloudState>,
    headers: HeaderMap,
    Json(req): Json<EduSendCodeRequest>,
) -> Response {
    let edu_email = req.edu_email.trim().to_ascii_lowercase();
    let Some(university) = match_edu_cn_university(&edu_email) else {
        return (
            StatusCode::BAD_REQUEST,
            "请输入有效的国内高校 .edu.cn（或中科院 ucas.ac.cn）教育邮箱。",
        )
            .into_response();
    };
    let code = generate_6digit_code();
    let expires_at = chrono::Utc::now().timestamp() + 600;
    {
    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    let code_hash = hash_otp(&acc.user_id, &code);
    if let Err(err) = inner.accounts_db.execute(
        "INSERT INTO edu_otp_codes(user_id, edu_email, university, code_hash, expires_at)
         VALUES(?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(user_id) DO UPDATE SET
           edu_email = excluded.edu_email,
           university = excluded.university,
           code_hash = excluded.code_hash,
           expires_at = excluded.expires_at",
        params![acc.user_id, edu_email, university, code_hash, expires_at],
    ) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    }
    let recipient=edu_email.clone();
    let sent=tokio::task::spawn_blocking(move||deliver_otp(&recipient,&code).is_ok()).await;
    if !matches!(sent,Ok(true)){
        return (StatusCode::SERVICE_UNAVAILABLE,"验证码未能发送，请检查服务器邮件配置或申请管理员审核").into_response();
    }
    let delivery_mode="smtp".to_owned();
    let preview_code=None;
    let message=format!("验证码已发送至 {edu_email}（10 分钟内有效）");
    Json(EduSendCodeResponse {
        ok: true,
        university,
        expires_in_secs: 600,
        delivery_mode,
        preview_code,
        message,
    })
    .into_response()
}

async fn handle_edu_verify(
    State(cloud): State<CloudState>,
    headers: HeaderMap,
    Json(req): Json<EduVerifyRequest>,
) -> Response {
    let edu_email = req.edu_email.trim().to_ascii_lowercase();
    let code = req.code.trim();
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return (StatusCode::BAD_REQUEST, "请输入 6 位数字验证码。").into_response();
    }
    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    let row: Option<(String, String, String, i64)> = inner
        .accounts_db
        .query_row(
            "SELECT edu_email, university, code_hash, expires_at FROM edu_otp_codes WHERE user_id = ?1",
            [&acc.user_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .unwrap_or(None);
    let Some((stored_email, university, stored_hash, expires_at)) = row else {
        return (StatusCode::BAD_REQUEST, "请先获取验证码。").into_response();
    };
    if chrono::Utc::now().timestamp() > expires_at {
        return (StatusCode::BAD_REQUEST, "验证码已过期，请重新发送。").into_response();
    }
    if stored_email != edu_email || !constant_time_eq(&hash_otp(&acc.user_id, code), &stored_hash) {
        return (StatusCode::BAD_REQUEST, "验证码或邮箱不匹配。").into_response();
    }
    let ts = now();
    let _ = inner.accounts_db.execute(
        "INSERT INTO user_verification(user_id, edu_email, edu_university, edu_verified, updated_at)
         VALUES(?1, ?2, ?3, 1, ?4)
         ON CONFLICT(user_id) DO UPDATE SET
           edu_email = excluded.edu_email,
           edu_university = excluded.edu_university,
           edu_verified = 1,
           updated_at = excluded.updated_at",
        params![acc.user_id, edu_email, university, ts],
    );
    let _ = inner
        .accounts_db
        .execute("DELETE FROM edu_otp_codes WHERE user_id = ?1", [&acc.user_id]);
    Json(load_verification_profile(&inner.accounts_db, &acc.user_id)).into_response()
}

fn is_endorse_code_expired(expires_at: &str, created_at: &str) -> bool {
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(expires_at.trim()) {
        return chrono::Utc::now() >= dt.with_timezone(&chrono::Utc);
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(created_at.trim()) {
        return chrono::Utc::now() >= dt.with_timezone(&chrono::Utc) + chrono::Duration::hours(12);
    }
    false
}

async fn handle_endorse_create(
    State(cloud): State<CloudState>,
    headers: HeaderMap,
    Json(req): Json<EndorseCreateRequest>,
) -> Response {
    let lab_name = req.lab_name.trim().to_owned();
    let max_uses = req.max_uses.clamp(1, 100);
    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    let prof = load_verification_profile(&inner.accounts_db, &acc.user_id);
    let is_dev_bound = developer(&inner.accounts_db, &acc.user_id);
    let use_dev_mode = is_dev_bound && req.developer_mode;
    let max_uses = if use_dev_mode { max_uses } else { 1 };
    let university = if use_dev_mode {
        if req.university.trim().is_empty() {
            "不限高校（受邀者自选）".to_string()
        } else {
            req.university.trim().to_string()
        }
    } else if (prof.edu_verified && !prof.edu_university.is_empty())
        || (prof.endorsed && !prof.endorsed_university.is_empty())
    {
        // Invite codes are no longer restricted to the creator's own university:
        // the recipient chooses their school when redeeming.
        "不限高校（受邀者自选）".to_string()
    } else {
        return (
            StatusCode::FORBIDDEN,
            "请先完成高校认证后再生成邀请码",
        )
            .into_response();
    };
    if !use_dev_mode {
        let existing: Vec<(u32, i64, String, String)> = inner
            .accounts_db
            .prepare("SELECT used_count, COALESCE(revoked,0), COALESCE(expires_at,''), created_at FROM endorse_codes WHERE creator_user_id=?1")
            .ok()
            .and_then(|mut s| {
                s.query_map([&acc.user_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })
                .ok()
                .map(|rows| rows.flatten().collect())
            })
            .unwrap_or_default();
        if existing
            .iter()
            .any(|(_, rev, exp, created)| *rev == 0 && !is_endorse_code_expired(exp, created))
        {
            return (
                StatusCode::CONFLICT,
                "您当前已有 1 个有效邀请码，需等待 12 小时过期、收回或清空后才能重新生成",
            )
                .into_response();
        }
    }
    let raw = Uuid::new_v4().simple().to_string().to_ascii_uppercase();
    let code = format!("FL-{}-{}", &raw[..4], &raw[4..8]);
    let ts = now();
    let expires_at = (chrono::Utc::now() + chrono::Duration::hours(12)).to_rfc3339();
    if let Err(err) = inner.accounts_db.execute(
        "INSERT INTO endorse_codes(code, creator_user_id, creator_name, university, lab_name, max_uses, used_count, created_at, expires_at, revoked)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, 0)",
        params![code, acc.user_id, acc.display_name, university, lab_name, max_uses, ts, expires_at],
    ) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    Json(EndorseCodeRecord {
        code,
        university,
        lab_name,
        creator_name: acc.display_name,
        max_uses,
        used_count: 0,
        created_at: ts,
        expires_at,
        revoked: false,
    })
    .into_response()
}

async fn handle_endorse_redeem(
    State(cloud): State<CloudState>,
    headers: HeaderMap,
    Json(req): Json<EndorseRedeemRequest>,
) -> Response {
    let code = req.code.trim().to_ascii_uppercase();
    if code.is_empty() {
        return (StatusCode::BAD_REQUEST, "请输入邀请码。").into_response();
    }
    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    let row: Option<(String, String, String, String, u32, u32, String, String, i64)> = inner
        .accounts_db
        .query_row(
            "SELECT creator_user_id, university, lab_name, creator_name, max_uses, used_count, created_at, COALESCE(expires_at,''), COALESCE(revoked,0) FROM endorse_codes WHERE code = ?1",
            [&code],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
        )
        .optional()
        .unwrap_or(None);
    let Some((creator_user_id, university, lab_name, creator_name, max_uses, used_count, created_at, expires_at, revoked)) = row else {
        return (StatusCode::NOT_FOUND, "邀请码不存在，请检查拼写。").into_response();
    };
    if revoked != 0 {
        return (StatusCode::BAD_REQUEST, "该邀请码已被签发者提前收回。").into_response();
    }
    if used_count >= max_uses {
        return (StatusCode::BAD_REQUEST, "该邀请码已被使用（次数已用尽）。").into_response();
    }
    if is_endorse_code_expired(&expires_at, &created_at) {
        return (StatusCode::BAD_REQUEST, "该邀请码已过期（超过 12 小时未兑换，已自动收回）。").into_response();
    }
    if creator_user_id == acc.user_id {
        return (StatusCode::CONFLICT, "不能兑换自己生成的邀请码。").into_response();
    }
    let university=if university=="不限高校（受邀者自选）" {req.university.trim().to_owned()} else {university};
    if university.is_empty() || university.len()>256 {return (StatusCode::BAD_REQUEST,"请填写高校").into_response();}
    let Ok(tx)=inner.accounts_db.unchecked_transaction() else {return StatusCode::INTERNAL_SERVER_ERROR.into_response();};
    if !matches!(tx.execute("UPDATE endorse_codes SET used_count=used_count+1 WHERE code=?1 AND revoked=0 AND used_count<max_uses AND creator_user_id<>?2",params![code,acc.user_id]),Ok(1)){
        return (StatusCode::CONFLICT,"该邀请码已被使用或已收回。").into_response();
    }
    let ts = now();
    if tx.execute(
        "INSERT INTO user_verification(user_id, endorsed, endorsed_university, endorsed_lab, endorsed_by, updated_at)
         VALUES(?1, 1, ?2, ?3, ?4, ?5)
         ON CONFLICT(user_id) DO UPDATE SET
           endorsed = 1,
           endorsed_university = excluded.endorsed_university,
           endorsed_lab = excluded.endorsed_lab,
           endorsed_by = excluded.endorsed_by,
           updated_at = excluded.updated_at",
        params![acc.user_id, university, lab_name, creator_name, ts],
    ).and_then(|_|tx.commit()).is_err(){return StatusCode::INTERNAL_SERVER_ERROR.into_response();}
    Json(load_verification_profile(&inner.accounts_db, &acc.user_id)).into_response()
}

async fn handle_endorse_list(State(cloud): State<CloudState>, headers: HeaderMap) -> Response {
    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    let mut stmt = match inner.accounts_db.prepare(
        "SELECT code, university, lab_name, creator_name, max_uses, used_count, created_at, COALESCE(expires_at,''), COALESCE(revoked,0)
         FROM endorse_codes WHERE creator_user_id = ?1 ORDER BY created_at DESC",
    ) {
        Ok(s) => s,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    let list: Vec<EndorseCodeRecord> = stmt
        .query_map([&acc.user_id], |r| {
            Ok(EndorseCodeRecord {
                code: r.get(0)?,
                university: r.get(1)?,
                lab_name: r.get(2)?,
                creator_name: r.get(3)?,
                max_uses: r.get(4)?,
                used_count: r.get(5)?,
                created_at: r.get(6)?,
                expires_at: r.get(7)?,
                revoked: r.get::<_, i64>(8)? != 0,
            })
        })
        .ok()
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default();
    Json(list).into_response()
}

async fn handle_endorse_clear(State(cloud): State<CloudState>, headers: HeaderMap) -> Response {
    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    if let Err(err) = inner.accounts_db.execute(
        "DELETE FROM endorse_codes WHERE creator_user_id = ?1",
        [&acc.user_id],
    ) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn handle_affiliation(
    State(cloud): State<CloudState>,
    headers: HeaderMap,
    Json(req): Json<AffiliationRequest>,
) -> Response {
    let uni = req.self_university.trim().to_owned();
    let dept = req.self_department.trim().to_owned();
    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    let ts = now();
    let _ = inner.accounts_db.execute(
        "INSERT INTO user_verification(user_id, self_university, self_department, updated_at)
         VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(user_id) DO UPDATE SET
           self_university = excluded.self_university,
           self_department = excluded.self_department,
           updated_at = excluded.updated_at",
        params![acc.user_id, uni, dept, ts],
    );
    Json(load_verification_profile(&inner.accounts_db, &acc.user_id)).into_response()
}

async fn handle_list_pools(State(cloud): State<CloudState>, headers: HeaderMap) -> Response {
    let inner = cloud.inner.lock().unwrap();
    let viewer = account_by_token(&inner.accounts_db, &headers)
        .map(|(_, acc)| load_verification_profile(&inner.accounts_db, &acc.user_id));
    let mut stmt = match inner.accounts_db.prepare(
        "SELECT p.id, p.title, p.description, p.university, p.department, p.discipline,
                p.visibility, p.owner_id, p.owner_name, p.owner_edu_verified,
                COALESCE(p.announcement, ''), p.created_at,
                (SELECT COUNT(*) FROM public_pool_papers pp WHERE pp.pool_id = p.id)
         FROM public_pools p ORDER BY p.created_at DESC",
    ) {
        Ok(s) => s,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    let pools: Vec<PublicPool> = stmt
        .query_map([], |r| {
            Ok(PublicPool {
                id: r.get(0)?,
                title: r.get(1)?,
                description: r.get(2)?,
                university: r.get(3)?,
                department: r.get(4)?,
                discipline: r.get(5)?,
                tags: String::new(),
                visibility: r.get(6)?,
                owner_id: r.get(7)?,
                owner_name: r.get(8)?,
                owner_edu_verified: r.get::<_, i64>(9)? != 0,
                bg_image_path: String::new(),
                announcement: r.get(10)?,
                created_at: r.get(11)?,
                paper_count: r.get::<_, i64>(12)?.max(0) as usize,
            })
        })
        .ok()
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default();
    let _ = viewer;
    Json(pools).into_response()
}

async fn handle_create_pool(
    State(cloud): State<CloudState>,
    headers: HeaderMap,
    Json(req): Json<CreatePoolRequest>,
) -> Response {
    let title = req.title.trim().to_owned();
    if title.is_empty() || title.chars().count() > 80 {
        return (StatusCode::BAD_REQUEST, "文库名称需为 1–80 字。").into_response();
    }
    let visibility = if req.visibility == "campus_verified" {
        "campus_verified".to_owned()
    } else {
        "public".to_owned()
    };
    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    if !can_contribute(&inner.accounts_db,&acc.user_id) {
        return (StatusCode::FORBIDDEN,"游客仅可浏览，请先申请认证").into_response();
    }
    let prof = load_verification_profile(&inner.accounts_db, &acc.user_id);
    if visibility == "campus_verified" && !prof.edu_verified {
        return (
            StatusCode::FORBIDDEN,
            "创建「仅本校已认证成员可见」的校内私密池需先通过教育邮箱（.edu.cn 教育邮箱认证）。",
        )
            .into_response();
    }
    let uni = if visibility == "campus_verified" {
        prof.edu_university.clone()
    } else if !req.university.trim().is_empty() {
        req.university.trim().to_owned()
    } else {
        prof.display_university().to_owned()
    };
    let id = Uuid::new_v4().to_string();
    let ts = now();
    if let Err(err) = inner.accounts_db.execute(
        "INSERT INTO public_pools(id, title, description, university, department, discipline, visibility, owner_id, owner_name, owner_edu_verified, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            id,
            title,
            req.description.trim(),
            uni,
            req.department.trim(),
            req.discipline.trim(),
            visibility,
            acc.user_id,
            acc.display_name,
            if prof.edu_verified { 1 } else { 0 },
            ts
        ],
    ) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    Json(PublicPool {
        id,
        title,
        description: req.description.trim().to_owned(),
        university: uni,
        department: req.department.trim().to_owned(),
        discipline: req.discipline.trim().to_owned(),
        tags: String::new(),
        visibility,
        owner_id: acc.user_id,
        owner_name: acc.display_name,
        owner_edu_verified: prof.edu_verified,
        bg_image_path: String::new(),
        announcement: String::new(),
        paper_count: 0,
        created_at: ts,
    })
    .into_response()
}

async fn handle_list_pool_papers(
    State(cloud): State<CloudState>,
    Path(pool_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let inner = cloud.inner.lock().unwrap();
    let pool_meta: Option<(String, String)> = inner
        .accounts_db
        .query_row(
            "SELECT visibility, university FROM public_pools WHERE id = ?1",
            [&pool_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .unwrap_or(None);
    let Some((visibility, pool_uni)) = pool_meta else {
        return (StatusCode::NOT_FOUND, "文库不存在。").into_response();
    };
    // Strict Channel 1 gate for campus_verified pools
    if visibility == "campus_verified" {
        let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
            return (
                StatusCode::FORBIDDEN,
                "该校内私密池仅对本校 .edu.cn 已认证成员开放，请先登录并完成教育邮箱 认证。",
            )
                .into_response();
        };
        let prof = load_verification_profile(&inner.accounts_db, &acc.user_id);
        if !prof.edu_verified || prof.edu_university != pool_uni {
            return (
                StatusCode::FORBIDDEN,
                format!("该校内私密池仅对「{pool_uni}」通过教育邮箱（.edu.cn 教育邮箱）认证的成员可见。"),
            )
                .into_response();
        }
    }
    let mut stmt = match inner.accounts_db.prepare(
        "SELECT id, pool_id, title, authors, year, journal, doi, abstract_text, contributor_id, contributor_name, created_at
         FROM public_pool_papers WHERE pool_id = ?1 ORDER BY created_at DESC",
    ) {
        Ok(s) => s,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    let papers: Vec<PublicPoolPaper> = stmt
        .query_map([&pool_id], |r| {
            Ok(PublicPoolPaper {
                id: r.get(0)?,
                pool_id: r.get(1)?,
                folder_id: None,
                sha256: String::new(),
                pdf_path: String::new(),
                title: r.get(2)?,
                authors: r.get(3)?,
                year: r.get(4)?,
                journal: r.get(5)?,
                doi: r.get(6)?,
                abstract_text: r.get(7)?,
                contributor_id: r.get(8)?,
                contributor_name: r.get(9)?,
                contributor_role: String::new(),
                created_at: r.get(10)?,
                updated_at: r.get(10)?,
            })
        })
        .ok()
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default();
    Json(papers).into_response()
}

async fn handle_add_pool_paper(
    State(cloud): State<CloudState>,
    Path(pool_id): Path<String>,
    headers: HeaderMap,
    Json(req): Json<AddPoolPaperRequest>,
) -> Response {
    let title = req.title.trim().to_owned();
    if title.is_empty() {
        return (StatusCode::BAD_REQUEST, "文献标题不能为空。").into_response();
    }
    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    if !can_contribute(&inner.accounts_db,&acc.user_id) {
        return (StatusCode::FORBIDDEN,"游客仅可浏览，请先申请认证").into_response();
    }
    let pool_meta: Option<(String, String)> = inner
        .accounts_db
        .query_row(
            "SELECT visibility, university FROM public_pools WHERE id = ?1",
            [&pool_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .unwrap_or(None);
    let Some((visibility, pool_uni)) = pool_meta else {
        return (StatusCode::NOT_FOUND, "文库不存在。").into_response();
    };
    if visibility == "campus_verified" {
        let prof = load_verification_profile(&inner.accounts_db, &acc.user_id);
        if !prof.edu_verified || prof.edu_university != pool_uni {
            return (
                StatusCode::FORBIDDEN,
                format!("仅「{pool_uni}」通过教育邮箱（.edu.cn）认证的成员可向该校内私密池投稿。"),
            )
                .into_response();
        }
    }
    let id = Uuid::new_v4().to_string();
    let ts = now();
    if let Err(err) = inner.accounts_db.execute(
        "INSERT INTO public_pool_papers(id, pool_id, title, authors, year, journal, doi, abstract_text, contributor_id, contributor_name, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            id,
            pool_id,
            title,
            req.authors.trim(),
            req.year.trim(),
            req.journal.trim(),
            req.doi.trim(),
            req.abstract_text.trim(),
            acc.user_id,
            acc.display_name,
            ts
        ],
    ) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    Json(PublicPoolPaper {
        id,
        pool_id,
        folder_id: None,
        sha256: String::new(),
        pdf_path: String::new(),
        title,
        authors: req.authors.trim().to_owned(),
        year: req.year.trim().to_owned(),
        journal: req.journal.trim().to_owned(),
        doi: req.doi.trim().to_owned(),
        abstract_text: req.abstract_text.trim().to_owned(),
        contributor_id: acc.user_id,
        contributor_name: acc.display_name,
        contributor_role: String::new(),
        created_at: ts.clone(),
        updated_at: ts,
    })
    .into_response()
}

async fn handle_list_posts(State(cloud): State<CloudState>, headers: HeaderMap) -> Response {
    let inner = cloud.inner.lock().unwrap();
    let viewer_id = account_by_token(&inner.accounts_db, &headers)
        .map(|(_, a)| a.user_id)
        .unwrap_or_default();
    let viewer_prof = if viewer_id.is_empty() {
        VerificationProfile::default()
    } else {
        load_verification_profile(&inner.accounts_db, &viewer_id)
    };
    let now_utc = chrono::Utc::now();
    // Safe forward migrations for existing cloud DBs
    for sql in [
        "ALTER TABLE blog_posts ADD COLUMN folder_id TEXT",
        "ALTER TABLE blog_posts ADD COLUMN folder_name TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN ref_paper_title TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN summary TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN visibility TEXT NOT NULL DEFAULT 'public'",
        "ALTER TABLE blog_posts ADD COLUMN category TEXT NOT NULL DEFAULT 'normal'",
        "ALTER TABLE blog_posts ADD COLUMN expires_at TEXT",
        "ALTER TABLE blog_posts ADD COLUMN is_markdown INTEGER NOT NULL DEFAULT 1",
        "ALTER TABLE blog_posts ADD COLUMN attachments TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN author_role TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN version INTEGER NOT NULL DEFAULT 1",
    ] {
        let _ = inner.accounts_db.execute(sql, []);
    }
    let mut stmt = match inner.accounts_db.prepare(
        "SELECT p.id, p.pool_id, p.folder_id, COALESCE(p.folder_name, ''),
                COALESCE(p.ref_paper_title, ''), p.title, COALESCE(p.summary, ''),
                COALESCE(p.visibility, 'public'), COALESCE(p.category, 'normal'), p.expires_at,
                p.content_md, COALESCE(p.is_markdown, 1), COALESCE(p.attachments, ''),
                p.tags, p.author_id, p.author_name, p.author_university,
                p.author_edu_verified, p.author_endorsed, COALESCE(p.author_role, ''),
                COALESCE(p.version, 1), p.created_at,
                (SELECT COUNT(*) FROM blog_likes l WHERE l.post_id = p.id),
                (SELECT EXISTS(SELECT 1 FROM blog_likes l WHERE l.post_id = p.id AND l.user_id = ?1)),
                (SELECT COUNT(*) FROM blog_comments c WHERE c.post_id = p.id)
         FROM blog_posts p ORDER BY p.created_at DESC",
    ) {
        Ok(s) => s,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    let posts: Vec<BlogPost> = stmt
        .query_map([&viewer_id], |r| {
            Ok(BlogPost {
                id: r.get(0)?,
                pool_id: r.get(1)?,
                folder_id: r.get(2)?,
                folder_name: r.get(3)?,
                ref_paper_title: r.get(4)?,
                title: r.get(5)?,
                summary: r.get(6)?,
                visibility: r.get(7)?,
                category: r.get(8)?,
                expires_at: r.get(9)?,
                content_md: r.get(10)?,
                is_markdown: r.get::<_, i64>(11)? != 0,
                attachments: r.get(12)?,
                tags: r.get(13)?,
                author_id: r.get(14)?,
                author_name: r.get(15)?,
                author_university: r.get(16)?,
                author_edu_verified: r.get::<_, i64>(17)? != 0,
                author_endorsed: r.get::<_, i64>(18)? != 0,
                author_role: r.get(19)?,
                version: r.get(20)?,
                created_at: r.get(21)?,
                likes_count: r.get::<_, i64>(22)?.max(0) as usize,
                liked_by_me: r.get::<_, i64>(23)? != 0,
                bookmarked_by_me: false,
                comment_count: r.get::<_, i64>(24)?.max(0) as usize,
            })
        })
        .ok()
        .map(|rows| {
            rows.flatten()
                .filter(|post| {
                    // Enforce strict visibility isolation (drafts NEVER leak to other accounts!)
                    match post.visibility.as_str() {
                        "draft" => !viewer_id.is_empty() && post.author_id == viewer_id,
                        "campus" => {
                            (!viewer_id.is_empty() && post.author_id == viewer_id)
                                || (viewer_prof.edu_verified
                                    && !post.author_university.is_empty()
                                    && viewer_prof.edu_university == post.author_university)
                        }
                        _ => true,
                    }
                })
                .filter(|post| {
                    if post.category != "urgent" || post.visibility == "draft" {
                        return true;
                    }
                    !post
                        .expires_at
                        .as_deref()
                        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                        .is_some_and(|dt| now_utc >= dt.with_timezone(&chrono::Utc))
                })
                .collect()
        })
        .unwrap_or_default();
    Json(posts).into_response()
}

async fn handle_create_post(
    State(cloud): State<CloudState>,
    headers: HeaderMap,
    Json(req): Json<CreateBlogPostRequest>,
) -> Response {
    let title = req.title.trim().to_owned();
    let content_md = req.content_md.trim().to_owned();
    if title.is_empty() || content_md.is_empty() {
        return (StatusCode::BAD_REQUEST, "博客标题和正文不能为空。").into_response();
    }
    let visibility = match req.visibility.as_deref().map(str::trim) {
        None | Some("") => "public".to_owned(),
        Some(v @ ("public" | "campus" | "draft")) => v.to_owned(),
        Some(other) => {
            return (
                StatusCode::BAD_REQUEST,
                format!("不支持的可见范围：{other}"),
            )
                .into_response()
        }
    };
    let category = match req.category.as_deref().map(str::trim) {
        None | Some("") => "normal".to_owned(),
        Some(c @ ("normal" | "reading" | "help" | "urgent")) => c.to_owned(),
        Some(other) => {
            return (
                StatusCode::BAD_REQUEST,
                format!("不支持的博客属性：{other}"),
            )
                .into_response()
        }
    };
    let expires_at = req
        .expires_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if category == "urgent" && visibility != "draft" {
        let Some(ref exp_str) = expires_at else {
            return (StatusCode::BAD_REQUEST, "加急博客必须提供有效的截止时间。").into_response();
        };
        let Ok(exp_dt) = chrono::DateTime::parse_from_rfc3339(exp_str) else {
            return (StatusCode::BAD_REQUEST, "截止时间格式无效，须为 RFC3339。").into_response();
        };
        let secs = (exp_dt.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_seconds();
        if secs <= 0 || secs > 15 * 86400 + 60 {
            return (
                StatusCode::BAD_REQUEST,
                "加急博客截止时间必须在未来且最长不超过 15 天。",
            )
                .into_response();
        }
    }
    let is_markdown = req.is_markdown.unwrap_or(true);
    let pool_id = req
        .pool_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let folder_id = if pool_id.is_some() {
        req.folder_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    } else {
        None
    };
    let folder_name = if folder_id.is_some() {
        req.folder_name.trim().to_owned()
    } else {
        String::new()
    };
    let ref_paper_title = if pool_id.is_some() {
        req.ref_paper_title.trim().to_owned()
    } else {
        String::new()
    };
    let summary = req.summary.trim().to_owned();
    let attachments = req.attachments.trim().to_owned();

    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    if visibility!="draft" && !can_contribute(&inner.accounts_db,&acc.user_id) {
        return (StatusCode::FORBIDDEN,"游客仅可浏览，请先申请认证").into_response();
    }
    for sql in [
        "ALTER TABLE blog_posts ADD COLUMN folder_id TEXT",
        "ALTER TABLE blog_posts ADD COLUMN folder_name TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN ref_paper_title TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN summary TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN visibility TEXT NOT NULL DEFAULT 'public'",
        "ALTER TABLE blog_posts ADD COLUMN category TEXT NOT NULL DEFAULT 'normal'",
        "ALTER TABLE blog_posts ADD COLUMN expires_at TEXT",
        "ALTER TABLE blog_posts ADD COLUMN is_markdown INTEGER NOT NULL DEFAULT 1",
        "ALTER TABLE blog_posts ADD COLUMN attachments TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN author_role TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE blog_posts ADD COLUMN version INTEGER NOT NULL DEFAULT 1",
    ] {
        let _ = inner.accounts_db.execute(sql, []);
    }
    let prof = load_verification_profile(&inner.accounts_db, &acc.user_id);
    let id = Uuid::new_v4().to_string();
    let ts = now();
    let uni = prof.display_university().to_owned();
    if let Err(err) = inner.accounts_db.execute(
        "INSERT INTO blog_posts(id, pool_id, folder_id, folder_name, ref_paper_title, title, summary, visibility, category, expires_at, content_md, is_markdown, attachments, tags, author_id, author_name, author_university, author_edu_verified, author_endorsed, author_role, version, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, 1, ?21)",
        params![
            id,
            pool_id,
            folder_id,
            folder_name,
            ref_paper_title,
            title,
            summary,
            visibility,
            category,
            expires_at,
            content_md,
            if is_markdown { 1 } else { 0 },
            attachments,
            req.tags.trim(),
            acc.user_id,
            acc.display_name,
            uni,
            if prof.edu_verified { 1 } else { 0 },
            if prof.endorsed { 1 } else { 0 },
            prof.academic_role,
            ts
        ],
    ) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    Json(BlogPost {
        id,
        pool_id,
        folder_id,
        folder_name,
        ref_paper_title,
        title,
        summary,
        visibility,
        category,
        expires_at,
        content_md,
        is_markdown,
        attachments,
        tags: req.tags.trim().to_owned(),
        author_id: acc.user_id,
        author_name: acc.display_name,
        author_university: uni,
        author_edu_verified: prof.edu_verified,
        author_endorsed: prof.endorsed,
        author_role: prof.academic_role,
        likes_count: 0,
        liked_by_me: false,
        bookmarked_by_me: false,
        comment_count: 0,
        version: 1,
        created_at: ts,
    })
    .into_response()
}

async fn handle_list_comments(
    State(cloud): State<CloudState>,
    Path(post_id): Path<String>,
) -> Response {
    let inner = cloud.inner.lock().unwrap();
    let mut stmt = match inner.accounts_db.prepare(
        "SELECT id, post_id, parent_comment_id, author_id, author_name, author_university,
                author_edu_verified, author_endorsed, content, created_at
         FROM blog_comments WHERE post_id = ?1 ORDER BY created_at ASC",
    ) {
        Ok(s) => s,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    let list: Vec<BlogComment> = stmt
        .query_map([&post_id], |r| {
            Ok(BlogComment {
                id: r.get(0)?,
                post_id: r.get(1)?,
                parent_comment_id: r.get(2)?,
                author_id: r.get(3)?,
                author_name: r.get(4)?,
                author_university: r.get(5)?,
                author_edu_verified: r.get::<_, i64>(6)? != 0,
                author_endorsed: r.get::<_, i64>(7)? != 0,
                author_role: String::new(),
                content: r.get(8)?,
                media_paths: Vec::new(),
                likes_count: 0,
                liked_by_me: false,
                created_at: r.get(9)?,
            })
        })
        .ok()
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default();
    Json(list).into_response()
}

#[derive(Deserialize)]
struct ExportCommentsQuery {
    post_id: String,
    #[serde(default)]
    start: Option<String>,
    #[serde(default)]
    end: Option<String>,
}

fn sanitize_export_comment_content(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '@' {
            out.push('@');
            i += 1;
            let start = i;
            while i < chars.len()
                && !chars[i].is_whitespace()
                && !matches!(
                    chars[i],
                    ',' | '.' | '!' | '?' | ';' | ':' | '，' | '。' | '！' | '？'
                        | '；' | '：' | '(' | ')' | '[' | ']' | '{' | '}' | '（' | '）'
                        | '【' | '】' | '、' | '"' | '\''
                )
            {
                i += 1;
            }
            if i > start {
                out.push_str("***");
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn export_date_ok(created_at: &str, start: Option<&str>, end: Option<&str>) -> bool {
    let Some(day) = created_at.get(..10) else {
        return start.is_none() && end.is_none();
    };
    let start_ok = start
        .filter(|s| !s.trim().is_empty())
        .is_none_or(|s| day >= s.trim());
    let end_ok = end
        .filter(|s| !s.trim().is_empty())
        .is_none_or(|s| day <= s.trim());
    start_ok && end_ok
}

/// Public privacy-safe export endpoint.
/// Returns ONLY comment content (and nested reply structure). No user id,
/// username, university, timestamp, likes or other metadata are returned.
/// Every `@target` mention is replaced with `@***`.
async fn handle_export_public_comments(
    State(cloud): State<CloudState>,
    Query(q): Query<ExportCommentsQuery>,
) -> Response {
    let inner = cloud.inner.lock().unwrap();
    let post_id = q.post_id.trim();
    if post_id.is_empty() {
        return (StatusCode::BAD_REQUEST, "缺少 post_id").into_response();
    }
    let visibility: Option<String> = inner
        .accounts_db
        .query_row(
            "SELECT COALESCE(visibility, 'public') FROM blog_posts WHERE id = ?1",
            [post_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    let Some(visibility) = visibility else {
        return (StatusCode::NOT_FOUND, "内容不存在").into_response();
    };
    // Only public blog posts can be exported anonymously; drafts/private/campus stay protected.
    if visibility != "public" {
        return (StatusCode::FORBIDDEN, "仅公开内容可匿名导出").into_response();
    }
    let mut stmt = match inner.accounts_db.prepare(
        "SELECT id, parent_comment_id, content, created_at FROM blog_comments
         WHERE post_id = ?1 ORDER BY created_at ASC",
    ) {
        Ok(s) => s,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    let rows: Vec<(String, Option<String>, String, String)> = stmt
        .query_map([post_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .ok()
        .map(|it| it.flatten().collect())
        .unwrap_or_default();
    let rows: Vec<_> = rows
        .into_iter()
        .filter(|(_, _, _, created)| {
            export_date_ok(created, q.start.as_deref(), q.end.as_deref())
        })
        .collect();
    // Build a content-only nested tree. Internal ids/parent ids never leave this function.
    let ids: std::collections::HashSet<String> =
        rows.iter().map(|(id, _, _, _)| id.clone()).collect();
    let mut children: std::collections::HashMap<Option<String>, Vec<usize>> =
        std::collections::HashMap::new();
    for (idx, (_, parent, _, _)) in rows.iter().enumerate() {
        let key = parent
            .as_ref()
            .filter(|p| ids.contains(*p))
            .cloned();
        children.entry(key).or_default().push(idx);
    }
    fn build_node(
        idx: usize,
        rows: &[(String, Option<String>, String, String)],
        children: &std::collections::HashMap<Option<String>, Vec<usize>>,
        seen: &mut std::collections::HashSet<usize>,
    ) -> serde_json::Value {
        if !seen.insert(idx) {
            return serde_json::json!({ "content": "" });
        }
        let (id, _, content, _) = &rows[idx];
        let replies: Vec<serde_json::Value> = children
            .get(&Some(id.clone()))
            .into_iter()
            .flatten()
            .map(|child| build_node(*child, rows, children, seen))
            .collect();
        let mut obj = serde_json::Map::new();
        obj.insert(
            "content".into(),
            serde_json::Value::String(sanitize_export_comment_content(content)),
        );
        if !replies.is_empty() {
            obj.insert("replies".into(), serde_json::Value::Array(replies));
        }
        serde_json::Value::Object(obj)
    }
    let mut seen = std::collections::HashSet::new();
    let mut comments = Vec::new();
    for idx in children.get(&None).into_iter().flatten().copied() {
        comments.push(build_node(idx, &rows, &children, &mut seen));
    }
    // Orphan replies (parent deleted/filtered) still included as top-level content.
    for idx in 0..rows.len() {
        if !seen.contains(&idx) {
            comments.push(build_node(idx, &rows, &children, &mut seen));
        }
    }
    Json(serde_json::json!({
        "content_only": true,
        "notice": "仅包含评论内容；不包含任何用户身份信息，@目标已替换为@***",
        "comments": comments,
    }))
    .into_response()
}

async fn handle_create_comment(
    State(cloud): State<CloudState>,
    Path(post_id): Path<String>,
    headers: HeaderMap,
    Json(req): Json<CreateBlogCommentRequest>,
) -> Response {
    let content = req.content.trim().to_owned();
    if content.is_empty() {
        return (StatusCode::BAD_REQUEST, "留言内容不能为空。").into_response();
    }
    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    if !can_contribute(&inner.accounts_db,&acc.user_id) {
        return (StatusCode::FORBIDDEN,"游客仅可浏览，请先申请认证").into_response();
    }
    let prof = load_verification_profile(&inner.accounts_db, &acc.user_id);
    let id = Uuid::new_v4().to_string();
    let ts = now();
    let uni = prof.display_university().to_owned();
    if let Err(err) = inner.accounts_db.execute(
        "INSERT INTO blog_comments(id, post_id, parent_comment_id, author_id, author_name, author_university, author_edu_verified, author_endorsed, content, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id,
            post_id,
            req.parent_comment_id,
            acc.user_id,
            acc.display_name,
            uni,
            if prof.edu_verified { 1 } else { 0 },
            if prof.endorsed { 1 } else { 0 },
            content,
            ts
        ],
    ) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    Json(BlogComment {
        id,
        post_id,
        parent_comment_id: req.parent_comment_id,
        author_id: acc.user_id,
        author_name: acc.display_name,
        author_university: uni,
        author_edu_verified: prof.edu_verified,
        author_endorsed: prof.endorsed,
        author_role: String::new(),
        content,
        media_paths: Vec::new(),
        likes_count: 0,
        liked_by_me: false,
        created_at: ts,
    })
    .into_response()
}

async fn handle_toggle_like(
    State(cloud): State<CloudState>,
    Path(post_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let inner = cloud.inner.lock().unwrap();
    let Some((_, acc)) = account_by_token(&inner.accounts_db, &headers) else {
        return (StatusCode::UNAUTHORIZED, "请先登录云端账号。").into_response();
    };
    if !can_contribute(&inner.accounts_db,&acc.user_id) {
        return (StatusCode::FORBIDDEN,"游客仅可浏览，请先申请认证").into_response();
    }
    let existed: bool = inner
        .accounts_db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM blog_likes WHERE post_id = ?1 AND user_id = ?2)",
            params![post_id, acc.user_id],
            |r| r.get::<_, i64>(0).map(|v| v != 0),
        )
        .unwrap_or(false);
    if existed {
        let _ = inner.accounts_db.execute(
            "DELETE FROM blog_likes WHERE post_id = ?1 AND user_id = ?2",
            params![post_id, acc.user_id],
        );
    } else {
        let _ = inner.accounts_db.execute(
            "INSERT OR IGNORE INTO blog_likes(post_id, user_id) VALUES(?1, ?2)",
            params![post_id, acc.user_id],
        );
    }
    Json(serde_json::json!({ "ok": true, "liked": !existed })).into_response()
}
