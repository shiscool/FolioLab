use super::*;
use crate::collab::protocol::{Admins, Permissions};
use crate::collab::{
    client::{self, CollabConnection, Incoming},
    protocol::{
        AuthLoginRequest, AuthProfileRequest, AuthRegisterRequest, AuthResponse,
        CreateGroupRequest, DiscoveredGroup, JoinRequest, OnlineMember, SyncPayload, WsMessage,
    },
    server::{self, RunningHub},
};
use crate::database::shared;
use crate::models::{now, GroupFolder, GroupInfo, GroupPaper};
use std::sync::{atomic::AtomicU64, Arc};
use uuid::Uuid;

pub(in crate::app) enum Dialog {
    Admins {
        group: String,
        selected: Option<(String, Permissions, String, String)>,
        known: std::collections::BTreeMap<String, String>,
    },
    DeleteFolder(GroupFolder),
    RenamePaper(Box<GroupPaper>, String),
    GroupNickname {
        group_id: String,
        name: String,
    },
    Dissolve(String),
    Create {
        name: String,
        use_cloud: bool,
        server_addr: String,
        server_key: String,
    },
    Join {
        addr: String,
        pin: String,
        previous: Option<String>,
    },
    Info(String),
    Folder {
        group: String,
        id: Option<String>,
        parent: Option<String>,
        name: String,
    },
    Purge(Box<GroupPaper>),
}

fn sync_community_group_dialog(ctx: &egui::Context, dialog: Option<Dialog>) {
    let slot = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Arc<std::sync::Mutex<Option<Dialog>>>>(
            egui::Id::new("community_group_dialog"),
        )
        .clone()
    });
    let mut guard = match slot.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    *guard = dialog;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Download {
    Read,
    ReadDetached,
    JoinRoom,
    External,
    Cache,
    Collect,
    CollectInto(i64),
}

pub(super) enum Outcome {
    Authenticated(AuthResponse, String, bool, u64),
    LoggedOut,
    AccountDeleted(u64),
    Dissolved(String),
    Hosted(GroupInfo, RunningHub, bool),
    CloudCreated(GroupInfo, String),
    HealthChecked(String),
    Joined(GroupInfo, String),
    Nearby(Vec<DiscoveredGroup>),
    Uploaded(GroupPaper),
    Received(GroupPaper, PathBuf, Download, bool),
}

pub(super) struct Job {
    pub label: String,
    pub progress: Arc<AtomicU64>,
    rx: Receiver<Result<Outcome, String>>,
    queued: Option<Box<dyn FnOnce() + Send>>,
}

#[derive(Default)]
pub(super) struct Lan {
    pub tree_collapsed:bool,
    pub collapsed_roots: HashSet<String>,
    pub collapsed_folders: HashSet<(String,String)>,
    wake: client::Wakeup,
    pub active: Option<String>,
    pub folder: Option<String>,
    pub trash: bool,
    pub search: String,
    pub search_open: bool,
    pub last_group: Option<String>,
    pub member_roles: HashMap<(String, String), (String, String)>,
    pub admins: HashMap<String, Admins>,
    pub folders: Vec<GroupFolder>,
    pub papers: Vec<GroupPaper>,
    pub dialog: Option<Dialog>,
    pub health_feedback: Option<Result<String, String>>,
    pub auth_feedback: Option<Result<String, String>>,
    pub invitations: std::collections::VecDeque<super::coreading::Invitation>,
    pub discovered: Vec<DiscoveredGroup>,
    pub jobs: HashMap<String, Job>,
    order: std::collections::VecDeque<String>,
    pub online: HashSet<String>,
    pub member_totals: HashMap<String,usize>,
    pub members: HashMap<String, Vec<OnlineMember>>,
    pub status: HashMap<String, String>,
    pub connections: HashMap<String, CollabConnection>,
    hubs: HashMap<String, RunningHub>,
    pub auth_epoch: u64,
    pub group_pick_rx: Option<Receiver<(String, Option<String>, u64, Vec<PathBuf>)>>,
}

impl Lan {
    pub fn spawn(
        &mut self,
        key: String,
        label: String,
        job: impl FnOnce(Arc<AtomicU64>) -> Result<Outcome, String> + Send + 'static,
    ) {
        if self.jobs.contains_key(&key) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(AtomicU64::new(0));
        let wake = self.wake.clone();
        let worker_progress = progress.clone();
        let queued = Box::new(move || {
            let _ = tx.send(job(worker_progress));
            wake.notify();
        });
        self.order.push_back(key.clone());
        self.jobs.insert(
            key,
            Job {
                rx,
                label,
                progress,
                queued: Some(queued),
            },
        );
        self.launch_queued();
    }

    // Selecting a folder of hundreds of PDFs must not start a thread per file.
    fn launch_queued(&mut self) {
        let running = self.jobs.len().saturating_sub(self.order.len());
        for _ in running..4 {
            let Some(key) = self.order.pop_front() else {
                break;
            };
            if let Some(task) = self.jobs.get_mut(&key).and_then(|job| job.queued.take()) {
                let _ = std::thread::Builder::new()
                    .name("vault-transfer".into())
                    .spawn(task);
            }
        }
    }

    pub fn current_job(&self) -> Option<&Job> {
        self.jobs
            .values()
            .filter(|job| job.queued.is_none())
            .max_by_key(|job| job.progress.load(std::sync::atomic::Ordering::Relaxed))
    }

    pub fn join_dialog(&mut self, previous: Option<&GroupInfo>, default_server: &str) {
        self.health_feedback = None;
        let addr = previous
            .map(|g| client::display_server_addr(&g.host_addr))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default_server.to_owned());
        self.dialog = Some(Dialog::Join {
            addr,
            pin: String::new(),
            previous: previous.map(|g| g.id.clone()),
        });
        self.discovered.clear();
    }

    pub fn scan(&mut self) {
        self.spawn(
            "scan".into(),
            "正在发现局域网群组…".into(),
            |_| client::discover_lan_groups(3300).map(Outcome::Nearby),
        );
    }

    pub fn personal(&mut self) {
        self.active = None;
        self.folder = None;
        self.trash = false;
        self.search.clear();
    }

    pub fn send(&self, group: &str, msg: &WsMessage) -> Result<(), String> {
        self.connections.get(group).ok_or("未连接群组")?.send(msg)
    }
}

impl PaperApp {
    pub(super) fn group_rights(&self, group: &str) -> Permissions {
        if self
            .groups
            .iter()
            .any(|g| g.id == group && matches!(g.role.as_str(), "host" | "cloud_host"))
        {
            return Permissions::ALL;
        }
        self.lan
            .admins
            .get(group)
            .and_then(|map| map.get(&self.identity.user_id))
            .map(|a| a.rights)
            .unwrap_or_default()
    }
    pub(super) fn save_member_roles(&self) {
        // JSON object keys cannot be tuples. Store the entries as pairs instead.
        let entries: Vec<_> = self.lan.member_roles.iter().collect();
        if let Ok(json) = serde_json::to_string(&entries) {
            self.set_pref("group_member_roles", &json);
        }
    }

    pub(super) fn resume_groups(&mut self) {
        type RoleEntry = ((String, String), (String, String));
        if let Some(entries) = self.get_pref("group_member_roles")
            .and_then(|raw| serde_json::from_str::<Vec<RoleEntry>>(&raw).ok())
        {
            self.lan.member_roles = entries.into_iter().collect();
        }
        for g in self.groups.clone() {
            if g.role == "host" {
                self.start_group(g, false);
            } else {
                self.connect_group(g);
            }
        }
        if !self.cloud_auth_token.is_empty() && !self.cloud_server_addr.is_empty() {
            self.sync_cloud_account_groups(true);
        }
    }

    pub(super) fn set_group_nickname(
        &mut self,
        group_id: &str,
        nickname: &str,
    ) -> Result<(), String> {
        let trimmed = nickname.trim();
        if trimmed.is_empty() {
            self.group_nicknames.remove(group_id);
        } else {
            if trimmed.chars().count() > 40 || trimmed.chars().any(char::is_control) {
                return Err("讨论组昵称需为 1–40 个有效字符。".into());
            }
            // Enforce per-discussion nickname uniqueness (scoped strictly to this discussion group)
            let dup_member = self
                .lan
                .members
                .get(group_id)
                .into_iter()
                .flatten()
                .any(|m| m.user_id != self.identity.user_id && m.user_name.trim().eq_ignore_ascii_case(trimmed));
            let dup_admin = self
                .lan
                .admins
                .get(group_id)
                .into_iter()
                .flatten()
                .any(|(uid, g)| uid != &self.identity.user_id && g.name.trim().eq_ignore_ascii_case(trimmed));
            if dup_member || dup_admin {
                return Err(format!("本讨论组内已有同名成员「{trimmed}」，请更换昵称。"));
            }
            self.group_nicknames
                .insert(group_id.to_owned(), trimmed.to_owned());
        }
        self.save_prefs();
        if let Some(g) = self.groups.iter().find(|g| g.id == group_id).cloned() {
            if self.lan.connections.contains_key(group_id) {
                self.connect_group(g);
            }
        }
        self.set_notice(
            NoticeKind::Success,
            if trimmed.is_empty() {
                "已恢复为默认群组用户名。".to_owned()
            } else {
                format!("本群用户名已修改为「{trimmed}」。")
            },
        );
        Ok(())
    }

    pub(super) fn dissolve_group(&mut self, group_id: &str) {
        let Some(g) = self.groups.iter().find(|g| g.id == group_id).cloned() else {
            return;
        };
        if g.role == "cloud_host" {
            let gid = g.id.clone();
            let addr = g.host_addr.clone();
            let token = g.access_token.clone();
            self.lan.spawn(
                format!("dissolve:{gid}"),
                format!("正在解散群组「{}」…", g.name),
                move |_| {
                    if let Err(err) = client::dissolve_cloud_group(&addr, &token) {
                        if !err.contains("不存在")
                            && !err.contains("已解散")
                            && !err.contains("已被解散")
                        {
                            return Err(err);
                        }
                    }
                    Ok(Outcome::Dissolved(gid))
                },
            );
        } else if g.role == "host" {
            self.lan.hubs.remove(group_id);
            let hosted_dir = self.data_dir.join("hosted").join(group_id);
            let _ = std::fs::remove_dir_all(&hosted_dir);
            if let Err(e) = self.remove_local_group(group_id) {
                self.set_notice(NoticeKind::Error, e);
            } else {
                self.set_notice(
                    NoticeKind::Success,
                    format!("已解散本机群组「{}」。", g.name),
                );
            }
        } else {
            if let Err(e) = self.remove_local_group(group_id) {
                self.set_notice(NoticeKind::Error, e);
            } else {
                self.set_notice(NoticeKind::Info, format!("已退出群组「{}」。", g.name));
            }
        }
    }

    pub(super) fn remove_local_group(&mut self, group_id: &str) -> Result<(), String> {
        self.lan.connections.remove(group_id);
        self.lan.online.remove(group_id);
        self.lan.members.remove(group_id);
        self.lan.status.remove(group_id);
        self.lan.hubs.remove(group_id);
        self.group_nicknames.remove(group_id);
        if self.lan.active.as_deref() == Some(group_id) {
            self.lan.personal();
        }
        shared::remove_group(&self.db, group_id)?;
        self.groups = database::groups(&self.db)?;
        self.save_prefs();
        Ok(())
    }

    pub(super) fn cloud_register(
        &mut self,
        server_addr: &str,
        username: &str,
        password: &str,
        confirm_password: &str,
        display_name: &str,
    ) -> Result<(), String> {
        let ep = client::parse_endpoint(server_addr)?;
        let username = username.trim();
        if username.chars().count() < 3 || username.chars().count() > 32 {
            return Err("用户名长度需为 3–32 位。".into());
        }
        if password.chars().count() < 6 {
            return Err("密码至少需要 6 位。".into());
        }
        if password != confirm_password {
            return Err("两次输入的密码不一致。".into());
        }
        let saved_server = ep.host_port;
        let claim_proofs: Vec<crate::collab::protocol::ClaimProof> = self
            .groups
            .iter()
            .filter(|g| {
                !g.access_token.trim().is_empty()
                    && client::parse_endpoint(&g.host_addr)
                        .is_ok_and(|gep| gep.host_port == saved_server)
            })
            .map(|g| crate::collab::protocol::ClaimProof {
                group_id: g.id.clone(),
                access_token: g.access_token.clone(),
            })
            .collect();
        let req = AuthRegisterRequest {
            username: username.to_owned(),
            password: password.to_owned(),
            display_name: if display_name.trim().is_empty() {
                username.to_owned()
            } else {
                display_name.trim().to_owned()
            },
            user_color: self.identity.user_color.clone(),
            existing_user_id: Some(self.identity.user_id.clone()),
            claim_proofs,
        };
        self.lan.auth_feedback = None;
        let epoch = self.lan.auth_epoch;
        self.lan.spawn(
            "auth".into(),
            "正在注册云端账号…".into(),
            move |_| {
                let (addr, resp) = client::auth_register(&saved_server, &req)?;
                Ok(Outcome::Authenticated(resp, addr, false, epoch))
            },
        );
        Ok(())
    }

    pub(super) fn cloud_login(
        &mut self,
        server_addr: &str,
        username: &str,
        password: &str,
    ) -> Result<(), String> {
        let ep = client::parse_endpoint(server_addr)?;
        let username = username.trim();
        if username.is_empty() || password.is_empty() {
            return Err("请输入用户名和密码。".into());
        }
        let saved_server = ep.host_port;
        let req = AuthLoginRequest {
            username: username.to_owned(),
            password: password.to_owned(),
        };
        self.lan.auth_feedback = None;
        let epoch = self.lan.auth_epoch;
        self.lan.spawn(
            "auth".into(),
            "正在登录云端账号…".into(),
            move |_| {
                let (addr, resp) = client::auth_login(&saved_server, &req)?;
                Ok(Outcome::Authenticated(resp, addr, false, epoch))
            },
        );
        Ok(())
    }

    pub(super) fn sync_cloud_account_groups(&mut self, silent: bool) {
        if self.cloud_auth_token.is_empty() || self.cloud_server_addr.is_empty() {
            return;
        }
        let server_addr = self.cloud_server_addr.clone();
        let token = self.cloud_auth_token.clone();
        if !silent {
            self.lan.auth_feedback = None;
        }
        let epoch = self.lan.auth_epoch;
        self.lan.spawn(
            "auth_sync".into(),
            "正在同步云端账号群组…".into(),
            move |_| {
                let (addr, resp) = client::auth_groups(&server_addr, &token)?;
                Ok(Outcome::Authenticated(resp, addr, silent, epoch))
            },
        );
    }

    pub(super) fn cloud_logout(&mut self) {
        let server_addr = self.cloud_server_addr.clone();
        let token = self.cloud_auth_token.clone();
        self.lan.auth_epoch = self.lan.auth_epoch.wrapping_add(1);
        self.lan.jobs.remove("auth");
        self.lan.jobs.remove("auth_sync");
        self.cloud_auth_token.clear();
        self.cloud_username.clear();
        self.confirm_delete_account = false;
        self.delete_account_password.clear();
        self.identity_draft = None;
        self.reset_avatar_cache();
        self.save_prefs();
        self.lan.auth_feedback =
            Some(Ok("已退出云端账号（本地已保存的讨论组数据不受影响）。".into()));
        if !server_addr.is_empty() && !token.is_empty() {
            self.lan.spawn(
                "auth_logout".into(),
                "正在退出登录…".into(),
                move |_| {
                    let _ = client::auth_logout(&server_addr, &token);
                    Ok(Outcome::LoggedOut)
                },
            );
        }
    }

    pub(super) fn cloud_delete_account(&mut self, password: &str) -> Result<(), String> {
        if self.cloud_auth_token.is_empty() || self.cloud_server_addr.is_empty() {
            return Err("当前未登录云端账号。".into());
        }
        if password.is_empty() {
            return Err("请输入登录密码以确认注销账号。".into());
        }
        let server_addr = self.cloud_server_addr.clone();
        let token = self.cloud_auth_token.clone();
        let req = crate::collab::protocol::AuthDeleteAccountRequest {
            password: password.to_owned(),
        };
        self.lan.auth_feedback = None;
        let epoch = self.lan.auth_epoch;
        self.lan.spawn(
            "auth_delete".into(),
            "正在注销云端账号…".into(),
            move |_| {
                client::auth_delete_account(&server_addr, &token, &req)?;
                Ok(Outcome::AccountDeleted(epoch))
            },
        );
        Ok(())
    }

    fn apply_authenticated(
        &mut self,
        resp: AuthResponse,
        server_addr: String,
        silent: bool,
    ) -> Result<(), String> {
        let ep = client::parse_endpoint(&server_addr)?;
        let identity_changed = self.identity.user_id != resp.user_id
            || self.identity.user_name != resp.display_name
            || self.identity.user_color != resp.user_color;
        self.cloud_server_addr = ep.host_port.clone();
        self.cloud_auth_token = resp.auth_token;
        self.cloud_username = resp.username.clone();
        self.save_prefs();

        if identity_changed {
            let tx = self.db.transaction().map_err(|e| e.to_string())?;
            for (k, v) in [
                ("user_id", resp.user_id.as_str()),
                ("user_name", resp.display_name.as_str()),
                ("user_color", resp.user_color.as_str()),
            ] {
                tx.execute(
                    "INSERT OR REPLACE INTO app_prefs(key,value) VALUES(?1,?2)",
                    [k, v],
                )
                .map_err(|e| e.to_string())?;
            }
            tx.commit().map_err(|e| e.to_string())?;
            self.identity.user_id = resp.user_id;
            self.identity.user_name = resp.display_name;
            self.identity.user_color = resp.user_color;
            self.identity_draft = None;
            self.reset_avatar_cache();
        }

        let mut synced_groups = Vec::new();
        let mut newly_added = 0usize;
        for rec in &resp.groups {
            let existing = self.groups.iter().find(|g| g.id == rec.group_id).cloned();
            if existing.is_none() {
                newly_added += 1;
            }
            let group = GroupInfo {
                id: rec.group_id.clone(),
                name: rec.group_name.clone(),
                role: rec.role.clone(),
                host_addr: ep.with_route_prefix(Some(&rec.route_prefix)),
                pin: if !rec.pin.is_empty() {
                    rec.pin.clone()
                } else {
                    existing.as_ref().map(|g| g.pin.clone()).unwrap_or_default()
                },
                access_token: rec.access_token.clone(),
                last_seq: existing.as_ref().map_or(0, |g| g.last_seq),
                created_at: if !rec.created_at.is_empty() {
                    rec.created_at.clone()
                } else {
                    existing
                        .as_ref()
                        .map(|g| g.created_at.clone())
                        .unwrap_or_else(now)
                },
            };
            shared::save_group(&self.db, &group)?;
            synced_groups.push((group, existing.is_none()));
        }

        self.groups = database::groups(&self.db)?;
        for (g, is_new) in synced_groups {
            if is_new || identity_changed || !self.lan.connections.contains_key(&g.id) {
                self.connect_group(g);
            }
        }

        if !silent {
            let msg = if resp.groups.is_empty() {
                format!("已登录云端账号「{}」", resp.username)
            } else if newly_added > 0 {
                format!(
                    "已登录「{}」，已自动恢复 {} 个云端讨论组（共 {} 个）",
                    resp.username,
                    newly_added,
                    resp.groups.len()
                )
            } else {
                format!(
                    "已登录「{}」，已同步 {} 个云端讨论组",
                    resp.username,
                    resp.groups.len()
                )
            };
            self.lan.auth_feedback = Some(Ok(msg.clone()));
            self.set_notice(NoticeKind::Success, msg);
            self.cloud_auth_draft.password.clear();
            self.cloud_auth_draft.confirm_password.clear();
        }
        Ok(())
    }

    fn connect_group(&mut self, mut group: GroupInfo) {
        if group.role == "host" {
            if let Ok(addr) = group.host_addr.parse::<std::net::SocketAddr>() {
                group.host_addr = format!("127.0.0.1:{}", addr.port());
            }
        }
        self.lan.online.remove(&group.id);
        self.lan.members.remove(&group.id);
        self.lan.status.insert(group.id.clone(), "正在连接…".into());
        let group_identity = self.identity_for_group(&group.id);
        self.lan.connections.insert(
            group.id.clone(),
            CollabConnection::connect(group, group_identity, self.lan.wake.clone()),
        );
    }

    pub(super) fn apply_identity(&mut self, name: &str, color: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > 40
            || name.chars().any(char::is_control)
            || !crate::models::valid_color(color)
        {
            return Err("请输入 1 至 40 字的昵称并选择有效颜色。".into());
        }
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        for (k, v) in [
            ("user_name", name),
            ("user_color", color),
            ("pending_community_rename", name),
        ] {
            tx.execute(
                "INSERT OR REPLACE INTO app_prefs(key,value) VALUES(?1,?2)",
                [k, v],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        self.identity.user_name = name.into();
        self.identity.user_color = color.into();
        let uid = self.identity.user_id.clone();
        let uname = self.identity.user_name.clone();
        let mut community_sync_err: Option<String> = None;
        match self.community.rename_user_records(&uid, &uname) {
            Ok(()) => {
                self.set_pref("pending_community_rename", "");
            }
            Err(err) => {
                community_sync_err = Some(err);
            }
        }
        if !self.cloud_auth_token.is_empty() && !self.cloud_server_addr.is_empty() {
            let server_addr = self.cloud_server_addr.clone();
            let token = self.cloud_auth_token.clone();
            let req = AuthProfileRequest {
                display_name: self.identity.user_name.clone(),
                user_color: self.identity.user_color.clone(),
            };
            std::thread::spawn(move || {
                let _ = client::auth_update_profile(&server_addr, &token, &req);
            });
        }
        if let Some(err) = community_sync_err {
            return Err(format!(
                "主库昵称已保存，但社区历史记录同步失败（已记录待重试）：{err}"
            ));
        }
        self.reconnect_membership();
        Ok(())
    }

    fn reconnect_membership(&mut self) {
        for g in self.groups.clone() {
            if self.lan.connections.contains_key(&g.id) {
                self.connect_group(g);
            }
        }
    }

    pub(super) fn create_group(&mut self, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 80 {
            self.set_notice(NoticeKind::Error, "请填写 1 至 80 字的讨论组名。");
            return;
        }
        if self.groups.iter().any(|g| g.name.trim().eq_ignore_ascii_case(trimmed)) {
            self.set_notice(NoticeKind::Error, format!("讨论组「{trimmed}」已存在，请更换名称。"));
            return;
        }
        let pin = format!("{:06}", Uuid::new_v4().as_u128() % 1_000_000);
        let info = GroupInfo {
            id: Uuid::new_v4().to_string(),
            name: name.trim().into(),
            role: "host".into(),
            host_addr: String::new(),
            pin,
            access_token: Uuid::new_v4().to_string(),
            last_seq: 0,
            created_at: now(),
        };
        self.start_group(info, true);
    }

    pub(super) fn start_group(&mut self, mut g: GroupInfo, show: bool) {
        if Uuid::parse_str(&g.id).is_err() {
            self.set_notice(NoticeKind::Error, "群组 ID 无效");
            return;
        }
        let root = self.data_dir.join("hosted").join(&g.id);
        let owner = self.identity.clone();
        let port = g
            .host_addr
            .parse::<std::net::SocketAddr>()
            .map_or(if cfg!(test) { 0 } else { 19876 }, |addr| addr.port());
        self.lan.spawn(
            format!("host:{}", g.id),
            format!("正在启动「{}」", g.name),
            move |_| {
                let hub = server::start_hub(g.clone(), owner, root, port)?;
                g.host_addr = hub.bind_addr.clone();
                Ok(Outcome::Hosted(g, hub, show))
            },
        );
    }

    pub(super) fn test_cloud_server(&mut self, server_addr: &str) {
        let addr = match client::parse_endpoint(server_addr) {
            Ok(ep) => ep.host_port,
            Err(err) => {
                self.lan.health_feedback = Some(Err(err));
                return;
            }
        };
        self.lan.health_feedback = None;
        self.lan.spawn(
            "health".into(),
            "正在测试云端服务器连通性…".into(),
            move |_| client::check_server_health(&addr).map(Outcome::HealthChecked),
        );
    }

    pub(super) fn create_cloud_group(
        &mut self,
        server_addr: &str,
        name: &str,
        server_key: &str,
    ) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 {
            return Err("请填写 1 至 80 字的讨论组名。".into());
        }
        if self.groups.iter().any(|g| g.name.trim().eq_ignore_ascii_case(name)) {
            return Err(format!("讨论组「{name}」已存在，请更换名称。"));
        }
        let ep = client::parse_endpoint(server_addr)?;
        let saved_server = ep.host_port.clone();
        let req = CreateGroupRequest {
            group_name: name.to_owned(),
            user_id: self.identity.user_id.clone(),
            user_name: self.identity.user_name.clone(),
            user_color: self.identity.user_color.clone(),
            server_key: (!server_key.trim().is_empty()).then(|| server_key.trim().to_owned()),
        };
        let auth_token = (!self.cloud_auth_token.is_empty()
            && self.cloud_server_addr == saved_server)
            .then(|| self.cloud_auth_token.clone());
        self.lan.spawn(
            "cloud_create".into(),
            format!("正在云端创建「{name}」…"),
            move |_| {
                let (full_addr, resp) =
                    client::create_cloud_group_with_auth(&saved_server, auth_token.as_deref(), &req)?;
                Ok(Outcome::CloudCreated(
                    GroupInfo {
                        id: resp.group_id,
                        name: resp.group_name,
                        role: "cloud_host".into(),
                        host_addr: full_addr,
                        pin: resp.pin,
                        access_token: resp.token,
                        last_seq: resp.current_seq,
                        created_at: now(),
                    },
                    saved_server,
                ))
            },
        );
        Ok(())
    }

    pub(super) fn join_group(
        &mut self,
        addr: &str,
        pin: &str,
        previous: Option<&str>,
    ) -> Result<(), String> {
        let ep = client::parse_endpoint(addr)?;
        let canonical = ep.canonical();
        let saved_server = ep.host_port.clone();
        if pin.len() != 6 || !pin.bytes().all(|b| b.is_ascii_digit()) {
            return Err("请输入 6 位数字 PIN。".into());
        }
        let existing = self
            .groups
            .iter()
            .find(|g| {
                matches!(g.role.as_str(), "member" | "cloud_host")
                    && previous.map_or_else(
                        || {
                            g.host_addr == canonical
                                || client::display_server_addr(&g.host_addr) == saved_server
                        },
                        |id| id == g.id,
                    )
            })
            .cloned();
        let req = JoinRequest {
            pin: pin.into(),
            resume_token: existing.as_ref().map(|g| g.access_token.clone()),
            user_id: self.identity.user_id.clone(),
            user_name: self.identity.user_name.clone(),
            user_color: self.identity.user_color.clone(),
        };
        let join_target = if let Some(ref ex) = existing {
            if ex.host_addr.contains("/g/") {
                ep.with_route_prefix(Some(&format!("/g/{}", ex.id)))
            } else {
                canonical.clone()
            }
        } else {
            canonical.clone()
        };
        let preserve_role = existing
            .as_ref()
            .map(|g| g.role.clone())
            .unwrap_or_else(|| "member".to_owned());
        let preserve_pin = existing
            .as_ref()
            .filter(|g| g.role == "cloud_host")
            .map(|_| pin.to_owned())
            .unwrap_or_default();
        self.lan
            .spawn("join".into(), "正在加入群组…".into(), move |_| {
                let response = client::join_group(&join_target, &req)?;
                if existing.as_ref().is_some_and(|g| g.id != response.group_id) {
                    return Err("目标群组与原记录不符，请核对地址。".into());
                }
                if response.token.is_empty() || response.group_name.trim().is_empty() {
                    return Err("无效群组响应".into());
                }
                let final_addr = ep.with_route_prefix(response.route_prefix.as_deref());
                Ok(Outcome::Joined(
                    GroupInfo {
                        id: response.group_id,
                        name: response.group_name,
                        role: preserve_role,
                        host_addr: final_addr,
                        pin: preserve_pin,
                        access_token: response.token,
                        last_seq: existing.as_ref().map_or(0, |g| g.last_seq),
                        created_at: now(),
                    },
                    saved_server,
                ))
            });
        Ok(())
    }

    pub(super) fn go_to_group(&mut self) {
        if self.lan.active.is_some() {
            return;
        }
        if let Some(id) = self
            .groups
            .iter()
            .find(|g| Some(&g.id) == self.lan.last_group.as_ref())
            .or_else(|| self.groups.first())
            .map(|g| g.id.clone())
        {
            self.select_group(&id, None, false);
        } else {
            self.lan.join_dialog(None, &self.cloud_server_addr);
        }
    }
    pub(super) fn select_group(&mut self, group: &str, folder: Option<String>, trash: bool) {
        if self.lan.active.as_deref() != Some(group) {
            self.lan.search.clear();
        }
        self.lan.tree_collapsed=false;
        self.lan.last_group = Some(group.into());
        self.lan.active = Some(group.into());
        self.lan.folder = folder;
        self.lan.trash = trash;
        if let Err(e) = self.refresh_group() {
            self.set_notice(NoticeKind::Error, e);
        }
    }

    pub(super) fn refresh_group(&mut self) -> Result<(), String> {
        if let Some(g) = &self.lan.active {
            self.lan.folders = shared::folders(&self.db, g)?;
            if self
                .lan
                .folder
                .as_ref()
                .is_some_and(|id| !self.lan.folders.iter().any(|f| &f.id == id))
            {
                self.lan.folder = None;
            }
            self.lan.papers = shared::papers(&self.db, g)?;
        }
        Ok(())
    }

    pub(super) fn submit_group(&mut self, group: &str, payload: SyncPayload) -> Result<(), String> {
        let message = shared::enqueue(&self.db, group, payload)?;
        if self.lan.online.contains(group) {
            self.lan.send(group, &message)?;
        } else {
            self.set_notice(NoticeKind::Info, "已在本机排队，将在重连后同步。");
        }
        Ok(())
    }

    pub(super) fn submit_notice(&mut self, group: &str, payload: SyncPayload) {
        if let Err(e) = self.submit_group(group, payload) {
            self.set_notice(NoticeKind::Error, e);
        }
    }

    fn committed_event(
        &mut self,
        group: &str,
        event: &crate::collab::protocol::SyncEvent,
        changed: bool,
    ) -> Result<bool, String> {
        if let Some(info) = self.groups.iter_mut().find(|g| g.id == group) {
            info.last_seq = info.last_seq.max(event.seq);
        }
        if let Some(conn) = self.lan.connections.get(group) {
            conn.mark_committed(event.seq);
        }
        if changed {
            self.reconcile_reading(group, &event.payload)?;
            return Ok(self.lan.active.as_deref() == Some(group)
                && matches!(
                    event.payload,
                    SyncPayload::FolderUpsert { .. }
                        | SyncPayload::PaperUpsert { .. }
                        | SyncPayload::PaperPurge { .. }
                ));
        }
        Ok(false)
    }

    fn receive(&mut self, group: &str, event: Incoming) -> Result<bool, String> {
        match event {
            Incoming::Replay(events) => {
                let changes = shared::apply_batch(&self.db, group, &events)?;
                let mut refresh = false;
                for (event, changed) in events.iter().zip(changes) {
                    refresh |= self.committed_event(group, event, changed)?;
                }
                return Ok(refresh);
            }
            Incoming::Ready => {
                self.lan.online.insert(group.to_owned());
                self.lan.status.remove(group);
                self.report_reading(group);
                for pending in shared::pending(&self.db, group)? {
                    self.lan.send(group, &pending)?;
                }
            }
            Incoming::Offline(reason) => {
                self.lan.online.remove(group);
                self.lan.admins.remove(group);
                self.lan.members.remove(group);
                self.lan
                    .status
                    .insert(group.into(), format!("{reason}，自动重连中…"));
            }
            Incoming::Message(msg) => match *msg {
                WsMessage::Event { event } => {
                    let changed = shared::apply(&self.db, group, &event)?;
                    return self.committed_event(group, &event, changed);
                }
                WsMessage::Rejected { request_id, reason } => {
                    shared::acknowledge(&self.db, group, &request_id)?;
                    self.set_notice(NoticeKind::Error, reason);
                }
                WsMessage::Presence { members, admins, total } => {
                    self.lan.member_totals.insert(group.into(),total.max(members.len()));
                    if let Some(grants) = admins {
                        self.lan.admins.insert(group.to_owned(), grants);
                    } else {
                        self.lan.admins.remove(group);
                    }
                    self.lan.members.insert(group.into(), members);
                }
                live => self.receive_live(group, live)?,
            },
        }
        Ok(false)
    }

    fn finish_lan_job(
        &mut self,
        result: Outcome,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        match result {
            Outcome::Authenticated(resp, server_addr, silent, epoch) => {
                if epoch != self.lan.auth_epoch {
                    return Ok(());
                }
                self.apply_authenticated(resp, server_addr, silent)?;
            }
            Outcome::LoggedOut => {}
            Outcome::AccountDeleted(epoch) => {
                if epoch != self.lan.auth_epoch {
                    return Ok(());
                }
                self.lan.auth_epoch = self.lan.auth_epoch.wrapping_add(1);
                self.lan.jobs.remove("auth");
                self.lan.jobs.remove("auth_sync");
                self.lan.group_pick_rx = None;
                let old_uid = self.identity.user_id.clone();
                let new_uid = Uuid::new_v4().to_string();
                let cloud_group_ids: Vec<String> = self
                    .groups
                    .iter()
                    .filter(|g| g.host_addr.contains("/g/") || g.role == "cloud_host")
                    .map(|g| g.id.clone())
                    .collect();
                for gid in cloud_group_ids {
                    let _ = self.remove_local_group(&gid);
                }
                self.cloud_auth_token.clear();
                self.cloud_username.clear();
                self.confirm_delete_account = false;
                self.delete_account_password.clear();
                self.cloud_auth_draft.username.clear();
                self.cloud_auth_draft.password.clear();
                self.cloud_auth_draft.confirm_password.clear();
                self.identity.user_id = new_uid.clone();
                self.identity.user_name = "本地用户".to_owned();
                self.identity_draft = None;
                self.reset_avatar_cache();
                self.clear_avatar();
                let _ = self.db.execute(
                    "INSERT OR REPLACE INTO app_prefs(key,value) VALUES('user_id',?1)",
                    [&new_uid],
                );
                let _ = self.db.execute(
                    "INSERT OR REPLACE INTO app_prefs(key,value) VALUES('user_name',?1)",
                    [&self.identity.user_name],
                );
                if let Some(db) = &self.community.db {
                    let _ = db.execute(
                        "DELETE FROM user_verification WHERE user_id = ?1",
                        [&old_uid],
                    );
                }
                self.community.reset_for_account_switch(&new_uid);
                self.save_prefs();
                self.lan.auth_feedback = Some(Ok("账号已永久注销，云端群组凭据与本地认证已清理。".into()));
                self.set_notice(NoticeKind::Success, "云端账号已永久注销。");
            }
            Outcome::Dissolved(group_id) => {
                let name = self
                    .groups
                    .iter()
                    .find(|g| g.id == group_id)
                    .map(|g| g.name.clone())
                    .unwrap_or_default();
                self.remove_local_group(&group_id)?;
                self.set_notice(NoticeKind::Success, format!("已解散云端群组「{name}」。"));
            }
            Outcome::Hosted(g, hub, show) => {
                shared::save_group(&self.db, &g)?;
                self.groups = database::groups(&self.db)?;
                self.lan.hubs.insert(g.id.clone(), hub);
                if show {
                    self.select_group(&g.id, None, false);
                    self.lan.dialog = Some(Dialog::Info(g.id.clone()));
                    if self.community.open {
                        sync_community_group_dialog(ctx, Some(Dialog::Info(g.id.clone())));
                    }
                }
                self.connect_group(g);
            }
            Outcome::CloudCreated(g, server_addr) => {
                if self.cloud_auth_token.is_empty() { self.cloud_server_addr = server_addr; }
                self.save_prefs();
                shared::save_group(&self.db, &g)?;
                self.groups = database::groups(&self.db)?;
                self.select_group(&g.id, None, false);
                self.lan.dialog = Some(Dialog::Info(g.id.clone()));
                if self.community.open {
                    sync_community_group_dialog(ctx, Some(Dialog::Info(g.id.clone())));
                }
                self.connect_group(g);
            }
            Outcome::HealthChecked(msg) => {
                self.lan.health_feedback = Some(Ok(msg));
            }
            Outcome::Joined(g, server_addr) => {
                if g.host_addr.contains("/g/") {
                    if self.cloud_auth_token.is_empty() { self.cloud_server_addr = server_addr; }
                    self.save_prefs();
                }
                shared::save_group(&self.db, &g)?;
                self.groups = database::groups(&self.db)?;
                self.lan.dialog = None;
                if self.community.open {
                    sync_community_group_dialog(ctx, None);
                }
                self.select_group(&g.id, None, false);
                self.connect_group(g);
            }
            Outcome::Nearby(groups) => {
                self.lan.discovered = groups;
            }
            Outcome::Uploaded(paper) => {
                let group = paper.group_id.clone();
                self.submit_group(&group, SyncPayload::PaperUpsert { paper })?;
                self.set_notice(NoticeKind::Info, "文件已上传，等待群主确认。");
            }
            Outcome::Received(paper, path, mode, added) => {
                self.received_pdf(paper, path, mode, added)?
            }
        }
        Ok(())
    }

    pub(super) fn poll_lan(&mut self, ctx: &egui::Context) {
        self.lan.wake.install(|| {
            let ctx = ctx.clone();
            Box::new(move || ctx.request_repaint())
        });
        let finished: Vec<_> = self
            .lan
            .jobs
            .iter()
            .filter_map(|(key, job)| match job.rx.try_recv() {
                Ok(result) => Some((key.clone(), result)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some((key.clone(), Err("后台任务意外中断。".into())))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            })
            .collect();
        for (key, result) in finished {
            self.lan.jobs.remove(&key);
            if let Err(e) = result.and_then(|out| self.finish_lan_job(out, ctx)) {
                if key == "health" {
                    self.lan.health_feedback = Some(Err(e.clone()));
                }
                if key == "auth" || key == "auth_sync" || key == "auth_delete" {
                    self.lan.auth_feedback = Some(Err(e.clone()));
                }
                if let Some(group) = key.strip_prefix("host:") {
                    self.lan.status.insert(group.to_owned(), e.clone());
                }
                if key != "auth_sync" {
                    self.set_notice(NoticeKind::Error, e);
                }
            }
        }
        self.lan.launch_queued();
        if let Some(rx) = &self.lan.group_pick_rx {
            match rx.try_recv() {
                Ok((group_id, folder_id, epoch, files)) => {
                    self.lan.group_pick_rx = None;
                    if epoch == self.lan.auth_epoch
                        && !files.is_empty()
                        && self.lan.active.as_deref() == Some(group_id.as_str())
                        && self.lan.online.contains(&group_id)
                    {
                        self.upload_files(&group_id, folder_id, files);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(80));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.lan.group_pick_rx = None;
                }
            }
        }
        let incoming: Vec<_> = self
            .lan
            .connections
            .iter()
            .map(|(id, c)| (id.clone(), c.poll()))
            .collect();
        let mut refresh = false;
        for (id, messages) in incoming {
            if messages.len() == 96 || matches!(messages.last(), Some(Incoming::Replay(_))) {
                ctx.request_repaint();
            }
            for msg in messages {
                match self.receive(&id, msg) {
                    Ok(changed) => refresh |= changed,
                    Err(err) => {
                        self.set_notice(NoticeKind::Error, err);
                        if let Some(g) = self.groups.iter().find(|g| g.id == id).cloned() {
                            self.connect_group(g);
                        }
                        break;
                    }
                }
            }
        }
        if refresh {
            if let Err(e) = self.refresh_group() {
                self.set_notice(NoticeKind::Error, e);
            }
        }
        if !self.lan.jobs.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(55));
        }
    }
}
