use super::files::MAX_PDF_BYTES;
use super::transport;
use crate::collab::protocol::{
    AuthDeleteAccountRequest, AuthLoginRequest, AuthProfileRequest, AuthRegisterRequest,
    AuthResponse, CreateGroupRequest, CreateGroupResponse, DiscoveredGroup, JoinRequest,
    JoinResponse, SyncEvent, WsMessage,
};
use crate::collab::server::DISCOVERY_PORT;
use crate::models::{valid_hash, GroupInfo, UserIdentity};
use axum::{
    body::{self, Body},
    http::{header, Request, StatusCode},
};
use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::net::UdpSocket;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::{
    atomic::{AtomicI64, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc as tokio_mpsc;
use tokio_tungstenite::tungstenite::Message;

pub(crate) const DEFAULT_GROUP_PORT: u16 = 19876;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Endpoint {
    pub host_port: String,
    pub base_path: String,
}

impl Endpoint {
    pub fn canonical(&self) -> String {
        if self.base_path.is_empty() {
            self.host_port.clone()
        } else {
            format!("{}{}", self.host_port, self.base_path)
        }
    }

    pub fn url_path(&self, suffix: &str) -> String {
        format!("{}{}", self.base_path, suffix)
    }

    pub fn with_route_prefix(&self, prefix: Option<&str>) -> String {
        match prefix.map(str::trim).filter(|s| !s.is_empty()) {
            Some(p) => {
                let norm = if p.starts_with('/') {
                    p.trim_end_matches('/').to_owned()
                } else {
                    format!("/{}", p.trim_end_matches('/'))
                };
                format!("{}{}", self.host_port, norm)
            }
            None => self.canonical(),
        }
    }
}

pub(crate) fn parse_endpoint(value: &str) -> Result<Endpoint, String> {
    let raw = value
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_start_matches("ws://")
        .trim_start_matches("wss://")
        .trim_end_matches('/');
    if raw.is_empty() || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("请输入服务器地址，例如 123.45.67.89:19876。".to_owned());
    }
    let (authority, base_path) = match raw.find('/') {
        Some(idx) => (&raw[..idx], raw[idx..].trim_end_matches('/').to_owned()),
        None => (raw, String::new()),
    };
    if authority.is_empty() {
        return Err("无效的服务器地址。".into());
    }
    let host_port = if let Ok(addr) = authority.parse::<std::net::SocketAddr>() {
        if addr.port() == 0 || addr.ip().is_unspecified() || addr.ip().is_multicast() {
            return Err("无效的群组地址。".into());
        }
        addr.to_string()
    } else if let Ok(ip) = authority.parse::<std::net::IpAddr>() {
        if ip.is_unspecified() || ip.is_multicast() {
            return Err("无效的群组地址。".into());
        }
        std::net::SocketAddr::new(ip, DEFAULT_GROUP_PORT).to_string()
    } else if let Some((host, port_str)) = authority.rsplit_once(':') {
        let host = host.trim();
        let port: u16 = port_str
            .parse()
            .map_err(|_| "端口无效，请输入 1–65535 之间的端口号。".to_owned())?;
        if host.is_empty() || port == 0 {
            return Err("无效的群组地址。".into());
        }
        format!("{host}:{port}")
    } else {
        // Hostname without explicit port -> default to 19876
        if !authority
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        {
            return Err("请输入 IP:端口 或 域名:端口，例如 123.45.67.89:19876。".into());
        }
        format!("{authority}:{DEFAULT_GROUP_PORT}")
    };
    Ok(Endpoint {
        host_port,
        base_path,
    })
}

pub(crate) fn display_server_addr(value: &str) -> String {
    parse_endpoint(value)
        .map(|ep| ep.host_port)
        .unwrap_or_else(|_| value.to_owned())
}

pub(crate) fn address(value: &str) -> Result<String, String> {
    parse_endpoint(value).map(|ep| ep.canonical())
}

async fn json_response<T: serde::de::DeserializeOwned>(
    host_port: &str,
    request: Request<Body>,
) -> Result<T, String> {
    let read = async {
        let response = transport::request(host_port, request).await?;
        let status = response.status();
        let buf = body::to_bytes(Body::new(response.into_body()), 8 * 1024 * 1024)
            .await
            .map_err(|e| e.to_string())?;
        if status != StatusCode::OK {
            let server_msg = String::from_utf8_lossy(&buf).trim().to_owned();
            return Err(match status.as_u16() {
                code @ (400 | 409) => {
                    if !server_msg.is_empty() && server_msg.len() < 160 {
                        server_msg
                    } else {
                        format!("请求参数或状态冲突（{code}）。")
                    }
                }
                401 => {
                    if !server_msg.is_empty() && server_msg.len() < 120 {
                        server_msg
                    } else {
                        "邀请码、访问令牌或成员身份无效。已加入的群组请使用重新连接。".to_owned()
                    }
                }
                403 => {
                    if !server_msg.is_empty() && server_msg.len() < 120 {
                        server_msg
                    } else {
                        "服务器创建口令不正确。".to_owned()
                    }
                }
                404 => {
                    if !server_msg.is_empty() && server_msg.len() < 120 {
                        server_msg
                    } else {
                        "服务器未找到对应接口或群组房间（若刚启用账号功能，请先更新云服务器上的 foliolab-server）。".to_owned()
                    }
                }
                429 => "尝试次数过多，请一分钟后重试。".to_owned(),
                code => {
                    if !server_msg.is_empty() && server_msg.len() < 120 {
                        format!("服务器返回错误（{code}）：{server_msg}")
                    } else {
                        format!("群组 HTTP 请求失败（{code}）。")
                    }
                }
            });
        }
        serde_json::from_slice(&buf).map_err(|e| format!("解析群组响应失败：{e}"))
    };
    tokio::time::timeout(Duration::from_secs(30), read)
        .await
        .map_err(|_| "群组响应超时。")?
}

pub(crate) fn check_server_health(server_addr: &str) -> Result<String, String> {
    let ep = parse_endpoint(server_addr)?;
    let request = Request::get("/api/health")
        .header(header::HOST, &ep.host_port)
        .body(Body::empty())
        .map_err(|e| e.to_string())?;
    let val: serde_json::Value = transport::run(json_response(&ep.host_port, request))?;
    if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        let groups = val.get("groups").and_then(|v| v.as_u64()).unwrap_or(0);
        Ok(format!(
            "连接成功（{}，当前在线房间 {groups} 个）",
            ep.host_port
        ))
    } else {
        Err("目标地址不是有效的 FolioLab 云端服务器。".into())
    }
}

pub(crate) fn create_cloud_group(
    server_addr: &str,
    req: &CreateGroupRequest,
) -> Result<(String, CreateGroupResponse), String> {
    create_cloud_group_with_auth(server_addr, None, req)
}

pub(crate) fn create_cloud_group_with_auth(
    server_addr: &str,
    auth_token: Option<&str>,
    req: &CreateGroupRequest,
) -> Result<(String, CreateGroupResponse), String> {
    let ep = parse_endpoint(server_addr)?;
    let mut builder = Request::post("/api/groups/create")
        .header(header::HOST, &ep.host_port)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = auth_token.map(str::trim).filter(|s| !s.is_empty()) {
        builder = builder.header("X-Auth-Token", token);
    }
    let request = builder
        .body(Body::from(
            serde_json::to_vec(req).map_err(|e| e.to_string())?,
        ))
        .map_err(|e| e.to_string())?;
    let resp: CreateGroupResponse = transport::run(json_response(&ep.host_port, request))?;
    let full_addr = ep.with_route_prefix(resp.route_prefix.as_deref());
    Ok((full_addr, resp))
}

pub(crate) fn auth_register(
    server_addr: &str,
    req: &AuthRegisterRequest,
) -> Result<(String, AuthResponse), String> {
    let ep = parse_endpoint(server_addr)?;
    let request = Request::post("/api/auth/register")
        .header(header::HOST, &ep.host_port)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::to_vec(req).map_err(|e| e.to_string())?,
        ))
        .map_err(|e| e.to_string())?;
    let resp: AuthResponse = transport::run(json_response(&ep.host_port, request))?;
    Ok((ep.host_port, resp))
}

pub(crate) fn auth_login(
    server_addr: &str,
    req: &AuthLoginRequest,
) -> Result<(String, AuthResponse), String> {
    let ep = parse_endpoint(server_addr)?;
    let request = Request::post("/api/auth/login")
        .header(header::HOST, &ep.host_port)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::to_vec(req).map_err(|e| e.to_string())?,
        ))
        .map_err(|e| e.to_string())?;
    let resp: AuthResponse = transport::run(json_response(&ep.host_port, request))?;
    Ok((ep.host_port, resp))
}

pub(crate) fn verification_call(addr:&str,token:&str,path:&str,body:&serde_json::Value)->Result<serde_json::Value,String>{
    let ep=parse_endpoint(addr)?;
    let request=Request::post(path).header(header::HOST,&ep.host_port)
        .header("X-Auth-Token",token).header(header::CONTENT_TYPE,"application/json")
        .body(Body::from(body.to_string())).map_err(|e|e.to_string())?;
    transport::run(json_response(&ep.host_port,request))
}

pub(crate) fn get_json(
    addr: &str,
    token: &str,
    path: &str,
) -> Result<serde_json::Value, String> {
    let ep = parse_endpoint(addr)?;
    let request = Request::get(path)
        .header(header::HOST, &ep.host_port)
        .header("X-Auth-Token", token)
        .body(Body::empty())
        .map_err(|e| e.to_string())?;
    transport::run(json_response(&ep.host_port, request))
}

pub(crate) fn auth_groups(
    server_addr: &str,
    auth_token: &str,
) -> Result<(String, AuthResponse), String> {
    let ep = parse_endpoint(server_addr)?;
    let request = Request::get("/api/auth/groups")
        .header(header::HOST, &ep.host_port)
        .header("X-Auth-Token", auth_token)
        .body(Body::empty())
        .map_err(|e| e.to_string())?;
    let resp: AuthResponse = transport::run(json_response(&ep.host_port, request))?;
    Ok((ep.host_port, resp))
}

pub(crate) fn auth_update_profile(
    server_addr: &str,
    auth_token: &str,
    req: &AuthProfileRequest,
) -> Result<(), String> {
    let ep = parse_endpoint(server_addr)?;
    let request = Request::post("/api/auth/profile")
        .header(header::HOST, &ep.host_port)
        .header("X-Auth-Token", auth_token)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::to_vec(req).map_err(|e| e.to_string())?,
        ))
        .map_err(|e| e.to_string())?;
    let _: serde_json::Value = transport::run(json_response(&ep.host_port, request))?;
    Ok(())
}

pub(crate) fn auth_logout(server_addr: &str, auth_token: &str) -> Result<(), String> {
    let ep = parse_endpoint(server_addr)?;
    let request = Request::post("/api/auth/logout")
        .header(header::HOST, &ep.host_port)
        .header("X-Auth-Token", auth_token)
        .body(Body::empty())
        .map_err(|e| e.to_string())?;
    let _: serde_json::Value = transport::run(json_response(&ep.host_port, request))?;
    Ok(())
}

pub(crate) fn auth_delete_account(
    server_addr: &str,
    auth_token: &str,
    req: &AuthDeleteAccountRequest,
) -> Result<(), String> {
    let ep = parse_endpoint(server_addr)?;
    let request = Request::post("/api/auth/delete-account")
        .header(header::HOST, &ep.host_port)
        .header("X-Auth-Token", auth_token)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::to_vec(req).map_err(|e| e.to_string())?,
        ))
        .map_err(|e| e.to_string())?;
    let _: serde_json::Value = transport::run(json_response(&ep.host_port, request))?;
    Ok(())
}

pub(crate) fn dissolve_cloud_group(host_addr: &str, token: &str) -> Result<(), String> {
    let ep = parse_endpoint(host_addr)?;
    let request = Request::post(ep.url_path("/api/dissolve"))
        .header(header::HOST, &ep.host_port)
        .header("X-Group-Token", token)
        .body(Body::empty())
        .map_err(|e| e.to_string())?;
    let _: serde_json::Value = transport::run(json_response(&ep.host_port, request))?;
    Ok(())
}

pub(crate) fn join_group(host_addr: &str, req: &JoinRequest) -> Result<JoinResponse, String> {
    let ep = parse_endpoint(host_addr)?;
    let request = Request::post(ep.url_path("/api/join"))
        .header(header::HOST, &ep.host_port)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::to_vec(req).map_err(|e| e.to_string())?,
        ))
        .map_err(|e| e.to_string())?;
    transport::run(json_response(&ep.host_port, request))
}

pub(crate) fn fetch_sync_events(
    host_addr: &str,
    token: &str,
    since: i64,
) -> Result<Vec<SyncEvent>, String> {
    let ep = parse_endpoint(host_addr)?;
    let request = Request::get(ep.url_path(&format!("/api/sync?since={since}")))
        .header(header::HOST, &ep.host_port)
        .header("X-Group-Token", token)
        .body(Body::empty())
        .map_err(|e| e.to_string())?;
    transport::run(json_response(&ep.host_port, request))
}

pub(crate) fn upload_group_pdf(
    host_addr: &str,
    token: &str,
    sha256: &str,
    pdf_path: &Path,
    progress: impl FnMut(u64, u64) + Send + 'static,
) -> Result<(), String> {
    if !valid_hash(sha256) {
        return Err("无效的文件哈希。".into());
    }
    let ep = parse_endpoint(host_addr)?;
    transport::run(async {
        let head = Request::head(ep.url_path(&format!("/api/files/{sha256}")))
            .header(header::HOST, &ep.host_port)
            .header("X-Group-Token", token)
            .body(Body::empty())
            .map_err(|e| e.to_string())?;
        match transport::request(&ep.host_port, head).await?.status() {
            StatusCode::OK => return Ok(()),
            StatusCode::NOT_FOUND => {}
            code => return Err(format!("检查群组文件失败：{code}")),
        }
        let file = tokio::fs::File::open(pdf_path)
            .await
            .map_err(|e| e.to_string())?;
        let size = file.metadata().await.map_err(|e| e.to_string())?.len();
        if size == 0 || size > MAX_PDF_BYTES {
            return Err("文件为空或超过 1 GiB。".into());
        }
        let stream = futures_util::stream::try_unfold(
            (file, 0_u64, progress),
            move |(mut file, sent, mut progress)| async move {
                let mut buf = vec![0; 64 * 1024];
                let n = file.read(&mut buf).await?;
                buf.truncate(n);
                let sent = sent + n as u64;
                if n > 0 {
                    progress(sent, size);
                }
                Ok::<_, std::io::Error>((n > 0).then_some((buf, (file, sent, progress))))
            },
        );
        let req = Request::post(ep.url_path("/api/files/upload"))
            .header(header::HOST, &ep.host_port)
            .header("X-Group-Token", token)
            .header("X-SHA256", sha256)
            .header(header::CONTENT_TYPE, "application/pdf")
            .header(header::CONTENT_LENGTH, size)
            .body(Body::from_stream(stream))
            .map_err(|e| e.to_string())?;
        let status = transport::request(&ep.host_port, req).await?.status();
        if !matches!(status, StatusCode::OK | StatusCode::CREATED) {
            return Err(format!("PDF 上传失败，请核对文件格式与哈希（{status}）。"));
        }
        Ok(())
    })
}

pub(crate) fn download_group_pdf(
    host_addr: &str,
    token: &str,
    sha256: &str,
    dest_path: &Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    if !valid_hash(sha256) {
        return Err("无效的文件哈希。".into());
    }
    if dest_path.is_file() && crate::pdf_tools::file_hash(dest_path)? == sha256 {
        return Ok(());
    }
    if let Some(dir) = dest_path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let ep = parse_endpoint(host_addr)?;
    let partial = dest_path.with_extension("part");
    let mut offset = fs::metadata(&partial).map_or(0, |m| m.len());
    if offset > 0 && crate::pdf_tools::file_hash(&partial)? == sha256 {
        return fs::rename(&partial, dest_path).map_err(|e| e.to_string());
    }
    transport::run(async {
        let get = |n: u64| {
            let mut req = Request::get(ep.url_path(&format!("/api/files/{sha256}")))
                .header(header::HOST, &ep.host_port)
                .header("X-Group-Token", token);
            if n > 0 {
                req = req.header(header::RANGE, format!("bytes={n}-"));
            }
            req.body(Body::empty()).map_err(|e| e.to_string())
        };
        let mut resp = transport::request(&ep.host_port, get(offset)?).await?;
        if resp.status() == StatusCode::RANGE_NOT_SATISFIABLE && offset > 0 {
            offset = 0;
            resp = transport::request(&ep.host_port, get(0)?).await?;
        }
        match resp.status() {
            StatusCode::OK => offset = 0,
            StatusCode::PARTIAL_CONTENT
                if resp
                    .headers()
                    .get(header::CONTENT_RANGE)
                    .and_then(|s| s.to_str().ok())
                    .is_some_and(|s| s.starts_with(&format!("bytes {offset}-"))) => {}
            code => return Err(format!("群组返回错误的下载状态或分段范围（{code}）。")),
        }
        let size = resp
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|s| s.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .and_then(|n| n.checked_add(offset))
            .filter(|n| *n <= MAX_PDF_BYTES)
            .ok_or("文件过大或长度异常。")?;
        let mut stream = Body::new(resp.into_body()).into_data_stream();
        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(offset > 0)
            .truncate(offset == 0)
            .open(&partial)
            .map_err(|e| e.to_string())?;
        let mut bytes = offset;
        let mut last = Instant::now();
        progress(bytes, size);
        while let Some(data) = tokio::time::timeout(Duration::from_secs(30), stream.next())
            .await
            .map_err(|_| "下载超时。")?
        {
            let data = data.map_err(|e| e.to_string())?;
            bytes += data.len() as u64;
            if bytes > size {
                return Err("文件超过声明的大小。".into());
            }
            file.write_all(&data).map_err(|e| e.to_string())?;
            if last.elapsed() >= Duration::from_millis(75) || bytes == size {
                progress(bytes, size);
                last = Instant::now();
            }
        }
        file.flush().map_err(|e| e.to_string())?;
        drop(file);
        if bytes != size {
            return Err("下载中断，再次下载将继续传输。".into());
        }
        if crate::pdf_tools::file_hash(&partial)? != sha256 {
            let _ = fs::remove_file(&partial);
            return Err("SHA-256 校验失败，未打开该文件，请重新下载。".into());
        }
        fs::rename(&partial, dest_path).map_err(|e| e.to_string())
    })
}

/// Listen briefly for LAN UDP discovery beacons from group hosts.
pub(crate) fn discover_lan_groups(timeout_ms: u64) -> Result<Vec<DiscoveredGroup>, String> {
    let mut found: HashMap<String, DiscoveredGroup> = HashMap::new();
    let sock = UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT))
        .map_err(|e| format!("无法监听发现端口，可手动直连：{e}"))?;
    sock.set_read_timeout(Some(Duration::from_millis(200)))
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let mut buf = [0u8; 2048];
    while Instant::now() < deadline {
        if let Ok((len, source)) = sock.recv_from(&mut buf) {
            if let Ok(mut info) = serde_json::from_slice::<DiscoveredGroup>(&buf[..len]) {
                let Ok(addr) = info.host_addr.parse::<std::net::SocketAddr>() else {
                    continue;
                };
                if uuid::Uuid::parse_str(&info.group_id).is_err()
                    || info.group_name.chars().count() > 100
                {
                    continue;
                }
                info.host_addr = std::net::SocketAddr::new(source.ip(), addr.port()).to_string();
                found.insert(info.group_id.clone(), info);
            }
        }
    }
    Ok(found.into_values().collect())
}

pub(crate) enum Incoming {
    Ready,
    Offline(String),
    Message(Box<WsMessage>),
    Replay(Vec<SyncEvent>),
}

#[derive(Clone, Default)]
pub(crate) struct Wakeup(Arc<std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>>);
impl Wakeup {
    pub fn install(&self, make: impl FnOnce() -> Box<dyn Fn() + Send + Sync>) {
        self.0.get_or_init(make);
    }
    pub fn notify(&self) {
        if let Some(callback) = self.0.get() {
            callback();
        }
    }
}
struct Events {
    tx: mpsc::Sender<Incoming>,
    wake: Wakeup,
}
impl Events {
    fn send(&self, event: Incoming) -> Result<(), ()> {
        self.tx.send(event).map_err(|_| ())?;
        self.wake.notify();
        Ok(())
    }
}

pub(crate) struct CollabConnection {
    out_tx: tokio_mpsc::UnboundedSender<String>,
    in_rx: Receiver<Incoming>,
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
    committed: Arc<AtomicI64>,
}

impl Drop for CollabConnection {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

impl CollabConnection {
    pub fn connect(group: GroupInfo, user: UserIdentity, wake: Wakeup) -> Self {
        let (out_tx, mut out_rx) = tokio_mpsc::unbounded_channel::<String>();
        let (tx, in_rx) = mpsc::channel();
        let in_tx = Events { tx, wake };
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let committed = Arc::new(AtomicI64::new(group.last_seq));
        let last = committed.clone();
        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                let keep_connected = async {
                    loop {
                        let result = session(&group, &user, &last, &in_tx, &mut out_rx).await;
                        let message = result.err().unwrap_or_else(|| "连接中断".into());
                        if in_tx.send(Incoming::Offline(message)).is_err() {
                            return;
                        }
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                };
                tokio::select! { _=shutdown_rx=>{}, _=keep_connected=>{} }
            });
        });
        Self {
            out_tx,
            in_rx,
            shutdown_tx: Some(shutdown_tx),
            committed,
        }
    }

    pub fn mark_committed(&self, seq: i64) {
        self.committed.fetch_max(seq, Ordering::Release);
    }
    pub fn send(&self, msg: &WsMessage) -> Result<(), String> {
        let json = serde_json::to_string(msg).map_err(|e| e.to_string())?;
        self.out_tx
            .send(json)
            .map_err(|_| "群组连接已关闭".to_owned())
    }
    pub fn poll(&self) -> Vec<Incoming> {
        let mut batch = vec![];
        for event in self.in_rx.try_iter().take(96) {
            let replay = matches!(&event, Incoming::Replay(_));
            batch.push(event);
            if replay {
                break;
            }
        }
        batch
    }
}

async fn session(
    group: &GroupInfo,
    user: &UserIdentity,
    committed: &AtomicI64,
    tx: &Events,
    out_rx: &mut tokio_mpsc::UnboundedReceiver<String>,
) -> Result<(), String> {
    while out_rx.try_recv().is_ok() {} // SQLite outbox is replayed on Ready.
    let ep = parse_endpoint(&group.host_addr)?;
    let ws_url = format!(
        "ws://{}{}/ws?token={}&user_id={}&user_name={}&user_color={}",
        ep.host_port,
        ep.base_path,
        url_encode(&group.access_token),
        url_encode(&user.user_id),
        url_encode(&user.user_name),
        url_encode(&user.user_color)
    );
    let (stream, _) = tokio::time::timeout(
        Duration::from_secs(8),
        tokio_tungstenite::client_async(&ws_url, transport::connect(&ep.host_port).await?),
    )
    .await
    .map_err(|_| "连接超时")?
    .map_err(|_| "无法连接服务器，请检查地址和访问令牌")?;
    let (mut write, mut read) = stream.split();
    let mut since = committed.load(Ordering::Acquire);
    let canonical = ep.canonical();
    loop {
        let host = canonical.clone();
        let token = group.access_token.clone();
        let backlog = tokio::task::spawn_blocking(move || fetch_sync_events(&host, &token, since))
            .await
            .map_err(|e| e.to_string())??;
        if backlog.is_empty() {
            break;
        }
        for event in &backlog {
            if event.seq != since + 1 {
                return Err("同步日志不连续".into());
            }
            since = event.seq;
        }
        tx.send(Incoming::Replay(backlog))
            .map_err(|_| "接收端已关闭")?;
    }
    tx.send(Incoming::Ready).map_err(|_| "接收端已关闭")?;
    loop {
        tokio::select! {
            outgoing=out_rx.recv()=>{
                let Some(json)=outgoing else{break};
                tokio::time::timeout(Duration::from_secs(15),write.send(Message::Text(json.into())))
                    .await.map_err(|_|"发送超时")?.map_err(|_|"发送失败")?;
            }
            next=tokio::time::timeout(Duration::from_secs(45),read.next())=>{
                match next {
                    Ok(Some(Ok(Message::Text(text))))=>{
                        let msg=serde_json::from_str::<WsMessage>(&text).map_err(|_|"消息格式错误")?;
                        tx.send(Incoming::Message(Box::new(msg))).map_err(|_|"接收端已关闭")?;
                    }
                    Ok(Some(Ok(Message::Ping(bytes))))=>{
                        write.send(Message::Pong(bytes)).await.map_err(|_|"心跳失败")?;
                    }
                    Ok(Some(Ok(Message::Close(_))))=>break,
                    Ok(Some(Ok(_)))=>{},
                    _=>break,
                }
            }
        }
    }
    Ok(())
}

fn url_encode(input: &str) -> String {
    let mut out = String::new();
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
