use super::paper_list::centered_row;
use super::group_library::folder_label;
use super::*;
use crate::app::lan::Dialog;
use crate::collab::protocol::SyncPayload;
use crate::models::{now, GroupFolder};
use uuid::Uuid;

impl PaperApp {
    pub(super) fn group_dialogs(&mut self, ctx: &egui::Context, p: &ThemePalette, zh: bool) {
        let Some(mut dialog) = self.lan.dialog.take() else {
            return;
        };
        let title = match &dialog {
            Dialog::Admins { .. } => "管理员权限",
            Dialog::DeleteFolder(_) => "删除文件夹",
            Dialog::RenamePaper(..) => "修改文献标题",
            Dialog::GroupNickname { .. } => {
                if zh {
                    "修改本群用户名"
                } else {
                    "Group nickname"
                }
            }
            Dialog::Dissolve(id) => {
                let is_owner = self
                    .groups
                    .iter()
                    .find(|g| &g.id == id)
                    .is_some_and(|g| matches!(g.role.as_str(), "host" | "cloud_host"));
                if is_owner {
                    if zh {
                        "解散群组"
                    } else {
                        "Dissolve group"
                    }
                } else if zh {
                    "退出群组"
                } else {
                    "Leave group"
                }
            }
            Dialog::Create { .. } => {
                if zh {
                    "创建讨论组"
                } else {
                    "Create discussion"
                }
            }
            Dialog::Join { .. } => {
                if zh {
                    "加入讨论组"
                } else {
                    "Join discussion"
                }
            }
            Dialog::Info(_) => {
                if zh {
                    "讨论组连接信息"
                } else {
                    "Connection"
                }
            }
            Dialog::Folder { id, .. } => {
                if id.is_some() {
                    "重命名文件夹"
                } else {
                    "新建文件夹"
                }
            }
            Dialog::Purge(_) => "彻底删除群组论文",
        };
        let mut open = !crate::theme::dialog_escape(ctx);
        let mut done = false;
        crate::theme::modal_window(ctx, p, egui::RichText::new(title).size(15.0).strong().color(p.ink))
            .open(&mut open)
            .id(egui::Id::new("group_dialog"))
            .default_width(440.)
            .show(ctx, |ui| {
                ui.set_width(440.);
                ui.add_space(6.);
                match &mut dialog{
                    Dialog::Admins { group, selected, known } => {
                        let admins = self.lan.admins.get(group).cloned().unwrap_or_default();
                        let users = known;
                        for paper in self.lan.papers.iter().filter(|p| &p.group_id == group) {
                            users.entry(paper.uploaded_by_id.clone()).or_insert_with(|| paper.uploaded_by_name.clone());
                        }
                        for (id, grant) in &admins {
                            users.insert(id.clone(), grant.name.clone());
                        }
                        for (gid, id) in self.lan.member_roles.keys() {
                            if gid == group {
                                users.entry(id.clone()).or_insert_with(|| id.clone());
                            }
                        }
                        users.insert(self.identity.user_id.clone(), self.identity.user_name.clone());
                        let mut online = std::collections::HashSet::new();
                        for m in self.lan.members.get(group).into_iter().flatten() {
                            online.insert(m.user_id.clone());
                            users.insert(m.user_id.clone(), m.user_name.clone());
                        }
                        if self.lan.online.contains(group) {
                            online.insert(self.identity.user_id.clone());
                        }
                        let mut sorted_users: Vec<(&String, &String)> = users.iter().collect();
                        sorted_users.sort_by(|(id_a, name_a), (id_b, name_b)| {
                            let rank = |id: &String| -> u8 {
                                if id == &self.identity.user_id {
                                    0 // 组长永远排最前
                                } else if admins.contains_key(id) {
                                    1 // 管理员其次
                                } else if online.contains(id) {
                                    2 // 在线成员
                                } else {
                                    3 // 离线成员
                                }
                            };
                            rank(id_a).cmp(&rank(id_b)).then_with(|| name_a.cmp(name_b))
                        });
                        egui::ScrollArea::vertical().max_height(150.).show(ui, |ui| {
                            for (id, name) in sorted_users {
                                let role = if id == &self.identity.user_id { "组长" }
                                    else if admins.contains_key(id) { "管理员" } else { "成员" };
                                let label = format!("{name}  ·  {role}");
                                centered_row(ui, |ui| {
                                    if online.contains(id) {
                                        ui.colored_label(p.success, "在线");
                                    } else {
                                        ui.weak("离线");
                                    }
                                    let saved = self.lan.member_roles.get(&(group.clone(), id.clone()));
                                    if ui.selectable_label(selected.as_ref().is_some_and(|s| &s.0 == id), label).on_hover_text(id).clicked() {
                                        let rights = admins.get(id).map(|g| g.rights).unwrap_or_default();
                                        let (title, color) = saved.cloned().unwrap_or_else(|| (String::new(), "#D97706".into()));
                                        *selected = Some((id.clone(), rights, title, color));
                                    }
                                    if let Some((title, color)) = saved {
                                        ui.colored_label(parse_hex_color(color), title);
                                    }
                                });
                            }
                        });
                        if let Some((user, rights, title, color)) = selected {
                            ui.separator();
                            ui.strong(users.get(user).map(String::as_str).unwrap_or("该成员已离线"));
                            centered_row(ui, |ui| {
                                crate::theme::field_label(ui, p, "专属头衔（选填）", false);
                                ui.add(egui::TextEdit::singleline(title).char_limit(10).desired_width(160.));
                            });
                            centered_row(ui, |ui| {
                                ui.label("颜色");
                                for hex in ["#D97706", "#2563EB", "#7C3AED", "#059669", "#DC2626"] {
                                    let mark = if color == hex { "✓" } else { " " };
                                    let swatch = egui::Button::new(egui::RichText::new(mark).color(egui::Color32::WHITE))
                                        .fill(parse_hex_color(hex)).min_size(egui::vec2(24., 24.));
                                    if ui.add(swatch).on_hover_text(hex).clicked() {
                                        *color = hex.into();
                                    }
                                }
                                let key = (group.clone(), user.clone());
                                let save = ui.add_enabled(!title.trim().is_empty(), egui::Button::new("保存头衔")).clicked();
                                let clear = ui.add_enabled(self.lan.member_roles.contains_key(&key), egui::Button::new("清除头衔")).clicked();
                                if save || clear {
                                    if save {
                                        self.lan.member_roles.insert(key, (title.trim().into(), color.clone()));
                                    } else {
                                        self.lan.member_roles.remove(&key);
                                        title.clear();
                                    }
                                    self.save_member_roles();
                                    self.set_notice(NoticeKind::Success, "已更新群组头衔");
                                }
                            });
                            if user != &self.identity.user_id {
                                ui.checkbox(&mut rights.folders,"管理文件夹（重命名、移动、删除）");
                                ui.checkbox(&mut rights.edit,"修改他人文献标题、移动他人文献");
                                ui.checkbox(&mut rights.trash,"移入回收站和恢复他人文献");
                                ui.checkbox(&mut rights.purge,"彻底删除回收站中的他人文献");
                                ui.checkbox(&mut rights.moderate,"删除他人的共享批注");
                                ui.weak("仅组长能分配权限和解散讨论组。");
                                let assigned=admins.contains_key(user);
                                centered_row(ui, |ui|{
                                    let save=primary_button_state(ui,p,if assigned{"保存权限"}else{"设为管理员"},*rights!=Default::default() && users.contains_key(user),Some("请至少选择一项权限"),None).clicked();
                                    let revoke=assigned && danger_button(ui,p,"撤销管理员").clicked();
                                    if save||revoke{
                                        let msg=crate::collab::protocol::WsMessage::SetAdmin{request_id:Uuid::new_v4().to_string(),user_id:user.clone(),rights:save.then_some(*rights)};
                                        match self.lan.send(group,&msg){
                                            Ok(())=>done=true,
                                            Err(e)=>self.set_notice(NoticeKind::Error,e),
                                        }
                                    }
                                });
                            }
                        }else{
                            ui.weak("选择成员，设置专属头衔或管理员权限。");
                        }
                    }
                    Dialog::DeleteFolder(f)=>{
                        ui.label(format!("删除「{}」？",f.name));
                        ui.label(format!("文献和子文件夹会保留并移到「{}」。",folder_label(&self.lan.folders,f.parent_id.as_deref())));
                        centered_row(ui, |ui|{
                            if danger_button(ui,p,"确认删除文件夹").clicked(){
                                f.deleted_at=Some(now());
                                self.submit_notice(&f.group_id,SyncPayload::FolderUpsert{folder:f.clone()});
                                done=true;
                            }
                            if ui.button("取消").clicked(){done=true;}
                        });
                    }
                    Dialog::RenamePaper(paper,title)=>{
                        crate::theme::field_label(ui, p, "文献标题", true);
                        let input = ui.add(egui::TextEdit::singleline(title).desired_width(f32::INFINITY).char_limit(1024));
                        let enter = crate::theme::form_enter(ui, &input);
                        let can_save = !title.trim().is_empty() && title.trim() != paper.title;
                        if primary_button_state(ui,p,"保存",can_save,None,None).clicked() || (enter && can_save) {
                            paper.title=title.trim().to_owned();
                            self.submit_notice(&paper.group_id,SyncPayload::PaperUpsert{paper:(**paper).clone()});
                            done=true;
                        }
                    }
                    Dialog::GroupNickname { group_id, name } => {
                        let gname = self
                            .groups
                            .iter()
                            .find(|g| &g.id == group_id)
                            .map(|g| g.name.as_str())
                            .unwrap_or("当前群组");
                        ui.label(
                            egui::RichText::new(format!("群组：{gname}"))
                                .strong()
                                .color(p.ink),
                        );
                        ui.add_space(4.0);
                        ui.label(format!(
                            "本群专属用户名（留空则使用默认群组用户名「{}」）",
                            self.identity.user_name
                        ));
                        let resp = ui.add(
                            egui::TextEdit::singleline(name)
                                .char_limit(40)
                                .desired_width(f32::INFINITY),
                        );
                        let enter = crate::theme::form_enter(ui, &resp);
                        ui.add_space(8.0);
                        ui.weak("仅影响你在该群组的在线列表、群聊和新建批注中显示的名称，不影响账号用户名和其他群组。");
                        ui.add_space(10.0);
                        centered_row(ui, |ui| {
                            if primary_button(ui, p, "保存").clicked() || enter {
                                match self.set_group_nickname(group_id, name) {
                                    Ok(()) => done = true,
                                    Err(e) => self.set_notice(NoticeKind::Error, e),
                                }
                            }
                            if secondary_button(ui, p, "恢复默认").clicked() {
                                match self.set_group_nickname(group_id, "") {
                                    Ok(()) => done = true,
                                    Err(e) => self.set_notice(NoticeKind::Error, e),
                                }
                            }
                        });
                    }
                    Dialog::Dissolve(id) => {
                        if let Some(g) = self.groups.iter().find(|g| &g.id == id).cloned() {
                            let is_owner = matches!(g.role.as_str(), "host" | "cloud_host");
                            ui.label(
                                egui::RichText::new(format!("群组：{}", g.name))
                                    .strong()
                                    .size(TEXT_MD)
                                    .color(p.ink),
                            );
                            ui.add_space(6.0);
                            if g.role == "cloud_host" {
                                ui.label("解散后将从云端服务器永久删除该群组房间、共享 PDF、批注与聊天记录，所有成员都将无法再同步此群组，且不可恢复。");
                            } else if g.role == "host" {
                                ui.label("解散后将停止本机托管并删除本机群组托管数据，成员将无法再连接到此群组。");
                            } else {
                                ui.label("退出后将从你的左侧栏移除该群组及本地群组缓存（不会删除服务器上的群组，也不会影响已收藏到个人文库的文献）。");
                            }
                            ui.add_space(12.0);
                            let busy = self.lan.jobs.contains_key(&format!("dissolve:{}", g.id));
                            centered_row(ui, |ui| {
                                let label = if busy {
                                    "处理中…"
                                } else if is_owner {
                                    "确认解散群组"
                                } else {
                                    "确认退出群组"
                                };
                                if !busy && danger_button(ui, p, label).clicked() {
                                    self.dissolve_group(&g.id);
                                    done = true;
                                }
                                if secondary_button(ui, p, "取消").clicked() {
                                    done = true;
                                }
                            });
                        } else {
                            done = true;
                        }
                    }
                    Dialog::Create {
                        name,
                        use_cloud,
                        server_addr,
                        server_key,
                    } => {
                        centered_row(ui, |ui| {
                            if ui.radio(*use_cloud, "云服务器（公网推荐，免域名）").clicked() {
                                *use_cloud = true;
                            }
                            if ui.radio(!*use_cloud, "本机局域网托管").clicked() {
                                *use_cloud = false;
                            }
                        });
                        ui.add_space(8.);
                        crate::theme::field_label(ui, p, "讨论组名称", true);
                        let name_input = ui.add(
                            egui::TextEdit::singleline(name)
                                .char_limit(80)
                                .desired_width(f32::INFINITY),
                        );
                        let name_enter = crate::theme::form_enter(ui, &name_input);
                        if *use_cloud {
                            ui.add_space(8.);
                            crate::theme::field_label(ui, p, "云服务器地址（公网 IP:端口，默认端口 19876）", true);
                            centered_row(ui, |ui| {
                                let test_busy = self.lan.jobs.contains_key("health");
                                ui.add(
                                    egui::TextEdit::singleline(server_addr)
                                        .desired_width(310.0),
                                );
                                if secondary_button_state(
                                    ui,
                                    p,
                                    if test_busy { "测试中…" } else { "测试连接" },
                                    !test_busy && !server_addr.trim().is_empty(),
                                    None,
                                )
                                .clicked()
                                {
                                    self.test_cloud_server(server_addr);
                                }
                            });
                            if let Some(res) = &self.lan.health_feedback {
                                match res {
                                    Ok(ok) => ui.colored_label(p.success, ok),
                                    Err(err) => ui.colored_label(p.error, err),
                                };
                            }
                            ui.add_space(6.);
                            ui.label("服务器创建口令（可选，若服务器未设置则留空）");
                            ui.add(
                                egui::TextEdit::singleline(server_key)
                                    .password(true)
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(6.);
                            ui.weak("跨校园网、全天候在线：数据持久保存在你的云服务器上，创建后会生成 6 位 PIN 发给同学加入。");
                            ui.add_space(10.);
                            let busy = self.lan.jobs.contains_key("cloud_create");
                            if primary_button_state(
                                ui,
                                p,
                                if busy { "正在创建…" } else { "在云端创建讨论组" },
                                !busy && !name.trim().is_empty() && !server_addr.trim().is_empty(),
                                None,
                                None,
                            )
                            .clicked()
                            {
                                if let Err(err) = self.create_cloud_group(server_addr, name, server_key) {
                                    self.set_notice(NoticeKind::Error, err.clone());
                                    self.lan.health_feedback = Some(Err(err));
                                }
                            }
                        } else {
                            ui.add_space(10.);
                            ui.label("这台电脑将托管公共论文库。软件运行时，同局域网成员可通过本机 IP 和 6 位 PIN 加入。");
                            ui.weak("提示：校园网常开启客户端隔离，跨网段推荐使用「云服务器」模式。");
                            ui.add_space(12.);
                            if primary_button_state(
                                ui,
                                p,
                                "创建并启动",
                                !name.trim().is_empty(),
                                None,
                                None,
                            )
                            .clicked()
                                || (name_enter && !name.trim().is_empty())
                            {
                                self.create_group(name);
                                done = true;
                            }
                        }
                    }
                    Dialog::Join {
                        addr,
                        pin,
                        previous,
                    } => {
                        section_header(ui, p, "通过服务器地址与 PIN 加入（云端 / 局域网通用）");
                        ui.add_space(4.);
                        crate::theme::field_label(ui, p, "服务器地址（公网 IP:19876、域名或局域网 IP）", true);
                        let addr_input = ui.add(
                            egui::TextEdit::singleline(addr)
                                .desired_width(f32::INFINITY),
                        );
                        ui.add_space(4.);
                        crate::theme::field_label(ui, p, "6 位邀请码（PIN）", true);
                        let pin_input = ui.add(
                            egui::TextEdit::singleline(pin)
                                .password(true)
                                .char_limit(6)
                                .desired_width(f32::INFINITY),
                        );
                        let join_enter = crate::theme::form_enter(ui, &addr_input)
                            || crate::theme::form_enter(ui, &pin_input);
                        ui.weak("提示：若不写端口号将自动使用默认端口 19876。");
                        ui.add_space(10.);
                        let busy = self.lan.jobs.contains_key("join");
                        if primary_button_state(
                            ui,
                            p,
                            if busy { "正在加入…" } else { "加入讨论组" },
                            !busy && !addr.trim().is_empty() && pin.len() == 6,
                            None,
                            None,
                        )
                        .clicked()
                            || (join_enter && !busy && !addr.trim().is_empty() && pin.len() == 6)
                        {
                            if let Err(e) = self.join_group(addr, pin, previous.as_deref()) {
                                self.set_notice(NoticeKind::Error, e.clone());
                                self.lan.health_feedback = Some(Err(e));
                            }
                        }
                        if let Some(res) = &self.lan.health_feedback {
                            match res {
                                Ok(ok) => ui.colored_label(p.success, ok),
                                Err(err) => ui.colored_label(p.error, err),
                            };
                        }
                        ui.add_space(10.);
                        ui.collapsing("局域网自动发现（同路由器直连）", |ui| {
                            centered_row(ui, |ui| {
                                if self.lan.jobs.contains_key("scan") {
                                    ui.spinner();
                                    ui.weak("正在扫描局域网…");
                                } else if compact_button(ui, p, "扫描局域网群组").clicked() {
                                    self.lan.scan();
                                }
                            });
                            if self.lan.discovered.is_empty() {
                                ui.weak("校园网通常禁用广播发现，直接填写上方服务器地址与 PIN 即可。");
                            } else {
                                egui::ScrollArea::vertical().max_height(100.).show(ui, |ui| {
                                    for g in &self.lan.discovered {
                                        if previous.as_ref().is_some_and(|id| id != &g.group_id) {
                                            continue;
                                        }
                                        if ui
                                            .selectable_label(
                                                *addr == g.host_addr,
                                                format!(
                                                    "{}  ·  {}  {}",
                                                    g.group_name, g.host_name, g.host_addr
                                                ),
                                            )
                                            .clicked()
                                        {
                                            *addr = g.host_addr.clone();
                                        }
                                    }
                                });
                            }
                        });
                    }
                    Dialog::Info(id) => {
                        if let Some(g) = self.groups.iter().find(|g| &g.id == id).cloned() {
                            let is_owner = matches!(g.role.as_str(), "host" | "cloud_host");
                            let is_cloud = g.role == "cloud_host" || g.host_addr.contains("/g/");
                            let share_addr =
                                crate::collab::client::display_server_addr(&g.host_addr);
                            let label_w = 76.0;
                            let label = |ui: &mut egui::Ui, text: &str| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(label_w, 24.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(text)
                                                .size(TEXT_SM)
                                                .color(p.muted),
                                        );
                                    },
                                );
                            };
                            ui.label(
                                egui::RichText::new(&g.name)
                                    .color(p.ink)
                                    .strong()
                                    .size(18.),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                egui::RichText::new(if is_cloud {
                                    "云端讨论组 · 数据保存在服务器"
                                } else {
                                    "局域网讨论组 · 本机托管"
                                })
                                .size(TEXT_XS)
                                .color(p.muted),
                            );
                            ui.add_space(8.0);
                            ui.separator();
                            ui.add_space(6.0);
                            crate::theme::row_centered(ui, 32.0, |ui| {
                                label(ui, if is_cloud { "服务器" } else { "IP:Port" });
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&share_addr)
                                            .monospace()
                                            .size(TEXT_SM)
                                            .color(p.ink),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&share_addr);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if compact_button(ui, p, "复制地址").clicked() {
                                            ctx.copy_text(share_addr.clone());
                                            self.set_notice(NoticeKind::Success, "已复制服务器地址。");
                                        }
                                    },
                                );
                            });
                            if is_owner && !g.pin.is_empty() {
                                crate::theme::row_centered(ui, 34.0, |ui| {
                                    label(ui, "邀请 PIN");
                                    ui.label(
                                        egui::RichText::new(&g.pin)
                                            .size(22.0)
                                            .color(p.primary)
                                            .monospace(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if compact_button(ui, p, "复制 PIN").clicked() {
                                                ctx.copy_text(g.pin.clone());
                                                self.set_notice(NoticeKind::Success, "已复制邀请码。");
                                            }
                                        },
                                    );
                                });
                                ui.add_space(2.0);
                                if primary_button(ui, p, "一键复制邀请信息").clicked() {
                                    let invite = format!(
                                        "FolioLab 共读群组「{}」\n服务器地址：{}\n邀请码：{}",
                                        g.name, share_addr, g.pin
                                    );
                                    ctx.copy_text(invite);
                                    self.set_notice(
                                        NoticeKind::Success,
                                        "已复制邀请信息，可直接粘贴发送给同学。",
                                    );
                                }
                                ui.add_space(6.0);
                            }
                            crate::theme::row_centered(ui, 30.0, |ui| {
                                label(ui, "本群昵称");
                                let cur_nick = self.identity_for_group(&g.id).user_name;
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&cur_nick)
                                            .size(TEXT_SM)
                                            .color(p.ink),
                                    )
                                    .truncate(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if compact_button(ui, p, "修改…").clicked() {
                                            let existing = self
                                                .group_nicknames
                                                .get(&g.id)
                                                .cloned()
                                                .unwrap_or_default();
                                            self.lan.dialog = Some(Dialog::GroupNickname {
                                                group_id: g.id.clone(),
                                                name: existing,
                                            });
                                            done = true;
                                        }
                                    },
                                );
                            });
                            crate::theme::row_centered(ui, 26.0, |ui| {
                                label(ui, "同步状态");
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!("已同步至事件 #{}", g.last_seq))
                                            .size(TEXT_XS)
                                            .color(p.muted),
                                    )
                                    .truncate(),
                                );
                            });
                            ui.add_space(8.0);
                            ui.separator();
                            ui.add_space(8.0);
                            if g.role == "host" {
                                if let Ok(addr) = g.host_addr.parse::<std::net::SocketAddr>() {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "本机双开可使用 127.0.0.1:{}",
                                            addr.port()
                                        ))
                                        .size(TEXT_XS)
                                        .color(p.muted),
                                    );
                                }
                                ui.label(
                                    egui::RichText::new("退出软件后本机停止托管，下次启动将自动恢复。")
                                        .size(TEXT_XS)
                                        .color(p.muted),
                                );
                                if !self.lan.connections.contains_key(id)
                                    && secondary_button(ui, p, "重启托管").clicked()
                                {
                                    self.start_group(g.clone(), false);
                                }
                            } else if secondary_button(ui, p, "更换服务器地址并重连").clicked() {
                                self.lan.join_dialog(Some(&g), &self.cloud_server_addr);
                                done = true;
                            }
                            if let Some(reason) = self.lan.status.get(id) {
                                ui.add_space(4.0);
                                ui.colored_label(p.warning, reason);
                            }
                            ui.add_space(10.0);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let dissolve_label = if is_owner {
                                        "解散讨论组…"
                                    } else {
                                        "退出讨论组…"
                                    };
                                    if danger_button(ui, p, dissolve_label).clicked() {
                                        self.lan.dialog = Some(Dialog::Dissolve(g.id.clone()));
                                        done = true;
                                    }
                                },
                            );
                        }
                    }
                    Dialog::Folder{group,id,parent,name}=>{
                        ui.label(format!("上级目录　{}",folder_label(&self.lan.folders,parent.as_deref())));
                        crate::theme::field_label(ui, p, "文件夹名称", true);
                        let input = ui.add(egui::TextEdit::singleline(name).char_limit(100).desired_width(f32::INFINITY));
                        let enter = crate::theme::form_enter(ui, &input);
                        if primary_button_state(ui,p,"保存",!name.trim().is_empty(),None,None).clicked()
                            || (enter && !name.trim().is_empty())
                        {
                            let folder=GroupFolder{id:id.clone().unwrap_or_else(||Uuid::new_v4().to_string()),
                                group_id:group.clone(),parent_id:parent.clone(),name:name.trim().to_owned(),sort_order:0,updated_at:now(),deleted_at:None};
                            if id.is_none() {
                                self.lan.collapsed_roots.remove(group);
                                self.lan.tree_collapsed=false;
                            }
                            self.submit_notice(group,SyncPayload::FolderUpsert{folder});done=true;
                        }
                    }
                    Dialog::Purge(paper)=>{
                        ui.label(&paper.title);
                        ui.label("将从共享库移除论文、聊天室和批注，删除群主的共享 PDF。历史同步日志、备份和成员的本地副本仍可能保留。");
                        if danger_button(ui,p,"确认彻底删除").clicked(){
                            self.submit_notice(&paper.group_id,SyncPayload::PaperPurge{paper_id:paper.id.clone()});
                            done=true;
                        }
                    }
                }
                ui.add_space(6.);
            });
        if open && !done {
            self.lan.dialog = Some(dialog);
        }
    }
}
