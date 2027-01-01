use super::files::{handle_download, handle_upload};
use super::store::{valid_profile, HubStore};
use crate::collab::protocol::{
    DiscoveredGroup, JoinRequest, JoinResponse, OnlineMember, WsMessage,
};
use crate::database::shared;
use crate::models::{GroupInfo, UserIdentity};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;
use uuid::Uuid;

pub(crate) const DISCOVERY_PORT: u16 = 19877;

struct HubInner {
    store: HubStore,
    members: HashMap<String, (Uuid, OnlineMember)>,
    attempts: HashMap<std::net::IpAddr, (Instant, u16)>,
}

#[derive(Clone)]
pub(super) struct HubState {
    inner: Arc<Mutex<HubInner>>,
    tx: broadcast::Sender<Arc<WsMessage>>,
}

impl HubState {
    pub(super) fn open(group: GroupInfo, owner_id: String, root: PathBuf) -> Result<Self, String> {
        let store = HubStore::open(&root, group, owner_id)?;
        let (tx, _) = broadcast::channel(512);
        Ok(Self {
            inner: Arc::new(Mutex::new(HubInner {
                store,
                members: HashMap::new(),
                attempts: HashMap::new(),
            })),
            tx,
        })
    }

    pub(super) fn group_pin(&self) -> String {
        self.inner.lock().unwrap().store.group.pin.clone()
    }

    pub(super) fn group_id(&self) -> String {
        self.inner.lock().unwrap().store.group.id.clone()
    }

    pub(super) fn group_name(&self) -> String {
        self.inner.lock().unwrap().store.group.name.clone()
    }

    pub(super) fn owner_id(&self) -> String {
        self.inner.lock().unwrap().store.owner.clone()
    }

    pub(super) fn member_count(&self) -> usize {
        self.inner
            .lock()
            .unwrap()
            .store
            .db
            .query_row("SELECT COUNT(*) FROM hub_members", [], |r| r.get::<_, usize>(0))
            .unwrap_or(0)
    }

    pub(super) fn admit_approved(&self, user_id: &str) -> Result<String, String> {
        let inner = self.inner.lock().unwrap();
        inner.store.admit_approved(user_id)
    }

    pub(super) fn is_owner_token(&self, token: &str) -> bool {
        let Ok(inner) = self.inner.lock() else {
            return false;
        };
        !token.is_empty() && inner.store.group.access_token == token
    }

    pub(super) fn has_user(&self, user_id: &str) -> bool {
        let Ok(inner) = self.inner.lock() else {
            return false;
        };
        inner.store.owner == user_id || inner.store.member_token(user_id).is_some()
    }

    pub(super) fn verify_member_token(&self, user_id: &str, token: &str) -> bool {
        let Ok(inner) = self.inner.lock() else {
            return false;
        };
        !token.is_empty() && inner.store.authenticated(token).as_deref() == Some(user_id)
    }

    pub(super) fn account_group_record(
        &self,
        user_id: &str,
    ) -> Option<crate::collab::protocol::AccountGroupRecord> {
        let inner = self.inner.lock().ok()?;
        let store = &inner.store;
        let is_owner = store.owner == user_id;
        let access_token = if is_owner {
            store.group.access_token.clone()
        } else {
            store.member_token(user_id)?
        };
        Some(crate::collab::protocol::AccountGroupRecord {
            group_id: store.group.id.clone(),
            group_name: store.group.name.clone(),
            role: if is_owner {
                "cloud_host".to_owned()
            } else {
                "member".to_owned()
            },
            pin: if is_owner {
                store.group.pin.clone()
            } else {
                String::new()
            },
            access_token,
            current_seq: store.next_seq,
            route_prefix: format!("/g/{}", store.group.id),
            created_at: store.group.created_at.clone(),
        })
    }

    pub(super) fn revoke_user(&self, user_id: &str) -> bool {
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        let was_owner = inner.store.revoke_member(user_id).unwrap_or(false);
        let removed_online = inner.members.remove(user_id).is_some();
        if removed_online {
            broadcast_presence(self, &inner);
        }
        was_owner
    }

    pub fn files(&self, headers: &HeaderMap) -> Option<PathBuf> {
        let token = headers.get("x-group-token")?.to_str().ok()?;
        let inner = self.inner.lock().ok()?;
        inner.store.authenticated(token)?;
        Some(inner.store.files.clone())
    }
}

pub(crate) struct RunningHub {
    pub bind_addr: String,
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

impl Drop for RunningHub {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

pub(crate) fn detect_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("192.0.2.1:9").is_ok() {
            if let Ok(local) = sock.local_addr() {
                return local.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_owned()
}

pub(crate) fn start_hub(
    group: GroupInfo,
    owner: UserIdentity,
    root: PathBuf,
    preferred_port: u16,
) -> Result<RunningHub, String> {
    if group.pin.len() != 6
        || !group.pin.bytes().all(|b| b.is_ascii_digit())
        || group.role != "host"
        || group.access_token.is_empty()
        || Uuid::parse_str(&group.id).is_err()
    {
        return Err("群主凭据或 PIN 无效。".into());
    }
    let store = HubStore::open(&root, group.clone(), owner.user_id)?;
    let (tx, _) = broadcast::channel(512);
    let state = HubState {
        inner: Arc::new(Mutex::new(HubInner {
            store,
            members: HashMap::new(),
            attempts: HashMap::new(),
        })),
        tx,
    };
    let group_id = group.id;
    let group_name = group.name;
    let host_name = owner.user_name;
    // Integration tests must never advertise fixtures or listen on a LAN interface.
    let local_only = cfg!(test);
    let bind_ip = if local_only {
        [127, 0, 0, 1]
    } else {
        [0, 0, 0, 0]
    };
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u16, String>>();
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();

    let lan_ip = if local_only {
        "127.0.0.1".to_owned()
    } else {
        detect_lan_ip()
    };
    let beacon_gid = group_id.clone();
    let beacon_gname = group_name.clone();
    let beacon_ip = lan_ip.clone();

    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        else {
            let _ = ready_tx.send(Err("Failed to build tokio runtime".to_owned()));
            return;
        };
        rt.block_on(async move {
            let listener =
                match tokio::net::TcpListener::bind(SocketAddr::from((bind_ip, preferred_port)))
                    .await
                {
                    Ok(l) => l,
                    Err(_) => {
                        match tokio::net::TcpListener::bind(SocketAddr::from((bind_ip, 0))).await {
                            Ok(l) => l,
                            Err(e) => {
                                let _ = ready_tx.send(Err(format!("绑定局域网端口失败：{e}")));
                                return;
                            }
                        }
                    }
                };
            let actual_port = listener
                .local_addr()
                .map(|a| a.port())
                .unwrap_or(preferred_port);

            // Spawn UDP LAN discovery beacon
            let beacon_addr = format!("{beacon_ip}:{actual_port}");
            let beacon_payload = serde_json::to_vec(&DiscoveredGroup {
                group_id: beacon_gid,
                group_name: beacon_gname,
                host_addr: beacon_addr,
                host_name,
            })
            .unwrap_or_default();
            let beacon_handle = tokio::spawn(async move {
                if local_only {
                    return;
                }
                if let Ok(sock) = tokio::net::UdpSocket::bind("0.0.0.0:0").await {
                    let _ = sock.set_broadcast(true);
                    let target = format!("255.255.255.255:{DISCOVERY_PORT}");
                    loop {
                        let _ = sock.send_to(&beacon_payload, &target).await;
                        let _ = sock
                            .send_to(&beacon_payload, ("127.0.0.1", DISCOVERY_PORT))
                            .await;
                        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                    }
                }
            });

            let app = Router::new()
                .route("/api/join", post(handle_join))
                .route("/api/sync", get(handle_sync))
                .route("/api/files/upload", post(handle_upload))
                .route("/api/files/{sha256}", get(handle_download))
                .route("/ws", get(handle_ws))
                .with_state(state);

            #[cfg(all(windows, not(feature = "server-only")))]
            if let Err(err) = super::transport::local::serve(actual_port, app.clone()) {
                let _ = ready_tx.send(Err(err));
                beacon_handle.abort();
                return;
            }
            let _ = ready_tx.send(Ok(actual_port));
            let _ = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await;
            beacon_handle.abort();
        });
    });

    let actual_port = ready_rx
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| "Hub thread exited unexpectedly".to_owned())??;
    Ok(RunningHub {
        bind_addr: format!("{lan_ip}:{actual_port}"),
        shutdown_tx: Some(shutdown_tx),
    })
}

pub(super) async fn handle_join_with_prefix(
    state: HubState,
    client_ip: std::net::IpAddr,
    req: JoinRequest,
    route_prefix: Option<String>,
) -> axum::response::Response {
    let mut inner = state.inner.lock().unwrap();
    let start = Instant::now();
    inner
        .attempts
        .retain(|_, (at, _)| start.duration_since(*at) < Duration::from_secs(60));
    if inner
        .attempts
        .get(&client_ip)
        .is_some_and(|(_, count)| *count >= 10)
    {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    match inner.store.admit(&req) {
        Ok(token) => Json(JoinResponse {
            group_id: inner.store.group.id.clone(),
            group_name: inner.store.group.name.clone(),
            token,
            current_seq: inner.store.next_seq,
            route_prefix,
        })
        .into_response(),
        Err(msg) => {
            let entry = inner.attempts.entry(client_ip).or_insert((start, 0));
            entry.1 = entry.1.saturating_add(1);
            (StatusCode::UNAUTHORIZED, msg).into_response()
        }
    }
}

async fn handle_join(
    State(state): State<HubState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(req): Json<JoinRequest>,
) -> impl IntoResponse {
    handle_join_with_prefix(state, addr.ip(), req, None).await
}

#[derive(Deserialize)]
pub(super) struct SyncQuery {
    since: Option<i64>,
}

pub(super) async fn handle_sync(
    State(state): State<HubState>,
    headers: HeaderMap,
    Query(q): Query<SyncQuery>,
) -> axum::response::Response {
    if state.files(&headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let inner = state.inner.lock().unwrap();
    match inner.store.since(q.since.unwrap_or_default()) {
        Ok(events) => Json(events).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct WsQuery {
    token: String,
    user_id: String,
    user_name: String,
    user_color: String,
}

pub(super) async fn handle_ws(
    State(state): State<HubState>,
    Query(q): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> axum::response::Response {
    if !valid_profile(&q.user_id, &q.user_name, &q.user_color)
        || state
            .inner
            .lock()
            .unwrap()
            .store
            .authenticated(&q.token)
            .as_ref()
            != Some(&q.user_id)
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    // Subscribe before the HTTP upgrade succeeds. The client then catches up
    // over HTTP, and may safely discard any overlapping WebSocket events.
    let rx = state.tx.subscribe();
    ws.max_message_size(1024 * 1024)
        .on_upgrade(move |socket| ws_session(socket, state, q, rx))
}

fn broadcast_presence(state: &HubState, inner: &HubInner) {
    let mut members: Vec<_> = inner.members.values().map(|(_, m)| m.clone()).collect();
    members.sort_by(|a, b| {
        a.user_name
            .cmp(&b.user_name)
            .then(a.user_id.cmp(&b.user_id))
    });
    let total=inner.store.db.query_row("SELECT COUNT(*) FROM hub_members",[],|row|row.get::<_,usize>(0)).unwrap_or_default().max(members.len());
    let admins = inner.store.admins().ok();
    let _ = state
        .tx
        .send(Arc::new(WsMessage::Presence { members, admins, total }));
}

fn submit(state: &HubState, member: &OnlineMember, msg: WsMessage) -> Option<WsMessage> {
    let mut inner = state.inner.lock().unwrap();
    let uid = &member.user_id;
    match msg {
        WsMessage::SetAdmin {
            request_id,
            user_id,
            rights,
        } => {
            let name = inner
                .members
                .get(&user_id)
                .map(|(_, m)| m.user_name.as_str());
            if let Err(reason) = inner.store.set_admin(uid, &user_id, name, rights) {
                return Some(WsMessage::Rejected { request_id, reason });
            }
            broadcast_presence(state, &inner);
        }
        WsMessage::Submit {
            request_id,
            payload,
        } => match inner.store.commit(member, request_id.clone(), payload) {
            Ok((event, true)) => {
                let _ = state.tx.send(Arc::new(WsMessage::Event { event }));
            }
            Ok((event, false)) => return Some(WsMessage::Event { event }),
            Err(reason) => return Some(WsMessage::Rejected { request_id, reason }),
        },
        WsMessage::PresenceReport {
            active_paper_id,
            active_page,
        } => {
            if let Some(id) = &active_paper_id {
                if shared::paper(&inner.store.db, &inner.store.group.id, id)
                    .ok()
                    .flatten()
                    .is_none_or(|p| p.deleted_at.is_some())
                {
                    return None;
                }
            }
            if let Some((_, m)) = inner.members.get_mut(uid) {
                m.active_page = active_page.filter(|n| *n <= 65535 && active_paper_id.is_some());
                m.active_paper_id = active_paper_id;
            }
            broadcast_presence(state, &inner);
        }
        WsMessage::RoomInvite {
            paper_id,
            mut target_user_ids,
            ..
        } => {
            let store = &inner.store;
            let paper = shared::paper(&store.db, &store.group.id, &paper_id)
                .ok()
                .flatten()?;
            if paper.deleted_at.is_some() {
                return None;
            }
            target_user_ids.retain(|id| id != uid && inner.members.contains_key(id));
            if !target_user_ids.is_empty() {
                let _ = state.tx.send(Arc::new(WsMessage::RoomInvite {
                    from_user_id: uid.clone(),
                    from_user_name: member.user_name.clone(),
                    target_user_ids,
                    group_id: store.group.id.clone(),
                    paper_id,
                    paper_title: paper.title,
                }));
            }
        }
        WsMessage::FollowPage {
            room_id,
            page_index,
            ..
        } if page_index <= 65535
            && inner.members.get(uid)?.1.active_paper_id.as_ref() == Some(&room_id) =>
        {
            let _ = state.tx.send(Arc::new(WsMessage::FollowPage {
                room_id,
                page_index,
                from_user_id: uid.clone(),
                from_user_name: member.user_name.clone(),
            }));
        }
        _ => {}
    }
    None
}

async fn ws_session(
    socket: WebSocket,
    state: HubState,
    q: WsQuery,
    mut rx: broadcast::Receiver<Arc<WsMessage>>,
) {
    let session_id = Uuid::new_v4();
    let member = OnlineMember {
        user_id: q.user_id.clone(),
        user_name: q.user_name,
        user_color: q.user_color,
        active_paper_id: None,
        active_page: None,
    };
    {
        let mut inner = state.inner.lock().unwrap();
        inner
            .members
            .insert(q.user_id.clone(), (session_id, member.clone()));
        broadcast_presence(&state, &inner);
    }
    let (mut sink, mut stream) = socket.split();
    let mut heartbeat = tokio::time::interval(Duration::from_secs(15));
    let mut last_message = Instant::now();
    loop {
        let outgoing = tokio::select! {
            _=heartbeat.tick()=>{
                if last_message.elapsed()>Duration::from_secs(50){break;}
                Some(Message::Ping(Default::default()))
            }
            item=rx.recv()=>{
                // On overflow disconnect so the client replays from its last SQLite commit.
                let Ok(msg)=item else{break};
                if let WsMessage::RoomInvite{target_user_ids,..}=msg.as_ref(){
                    if !target_user_ids.contains(&q.user_id){continue;}
                }
                serde_json::to_string(msg.as_ref()).ok().map(|json|Message::Text(json.into()))
            }
            next=stream.next()=>{
                let Some(Ok(msg))=next else{break};
                last_message=Instant::now();
                match msg {
                    Message::Text(text)=>{
                        let Ok(parsed)=serde_json::from_str::<WsMessage>(&text) else{continue};
                        submit(&state,&member,parsed).and_then(|msg|serde_json::to_string(&msg).ok())
                            .map(|json|Message::Text(json.into()))
                    }
                    Message::Close(_)=>break,
                    _=>None,
                }
            }
        };
        if let Some(msg) = outgoing {
            if !matches!(
                tokio::time::timeout(Duration::from_secs(15), sink.send(msg)).await,
                Ok(Ok(()))
            ) {
                break;
            }
        }
    }
    let mut inner = state.inner.lock().unwrap();
    if inner
        .members
        .get(&q.user_id)
        .is_some_and(|(sid, _)| *sid == session_id)
    {
        inner.members.remove(&q.user_id);
        broadcast_presence(&state, &inner);
    }
}
