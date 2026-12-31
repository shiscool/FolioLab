# FolioLab 云端群组服务器部署指南（免域名、免备案）

使用 `foliolab-server` 可以在任意一台阿里云 / 腾讯云 2核2G Linux 服务器上搭建跨校园网、全天候在线的 FolioLab 科研共读群组服务：

- **免域名、免备案**：直接通过 `公网IP:19876` 连接。
- **单端口多房间**：一台服务器可同时托管无限个独立课题组房间，互不干扰。
- **极低资源占用**：纯 Rust 无界面编译，常驻内存约 15–30 MB。
- **数据持久保存**：所有文献 PDF、目录、共享批注与聊天记录保存在 `/var/lib/foliolab-server`，重启服务器不丢数据，客户端断线 2 秒内自动重连补齐。

## 升级社区认证服务

升级前备份数据目录并核对账号库。新建数据库默认没有管理员，后续注册任意用户名均不会自动获得权限，显示名称不参与判定。如需绑定开发者管理员账号，请在服务进程环境文件（`/etc/systemd/system/foliolab-server.service`）中配置 `Environment=FOLIOLAB_DEVELOPER_USERNAME=你的登录名` 或 `Environment=FOLIOLAB_DEVELOPER_ID=固定用户ID` 后重启服务；切勿将真实账号或凭据写入公开代码仓库。

教育邮箱认证需在服务进程环境中设置 `FOLIOLAB_SMTP_HOST`、`FOLIOLAB_SMTP_USER`、`FOLIOLAB_SMTP_PASS`。可选的 `FOLIOLAB_SMTP_FROM` 默认为用户名。`FOLIOLAB_SMTP_PORT` 默认使用 465 和隐式 TLS，其他端口使用 STARTTLS。请通过受限的服务环境文件提供凭据，勿写入仓库。发送失败时客户端可改用认证申请。

认证申请、邀请码与审核结果仅在当前服务器有效，服务器间没有自动同步。社区文库界面仍使用本地数据。

---

## 第一步：在云服务器控制台放行端口

登录阿里云 / 腾讯云控制台 → 找到你的服务器 → **安全组 / 防火墙** → 添加一条入站规则：

| 协议 | 端口 | 来源 |
| :--- | :--- | :--- |
| TCP | `19876` | `0.0.0.0/0` |

> 如果系统内部开启了 `ufw` 或 `firewalld`，也需放行 TCP `19876`（例如 `sudo ufw allow 19876/tcp`）。

---

## 第二步：SSH 登录服务器，一键部署

```bash
curl -fsSL https://raw.githubusercontent.com/shiscool/FolioLab/main/deploy/install-foliolab-server.sh -o install-foliolab-server.sh
bash install-foliolab-server.sh 19876
```

如果你希望限制只有知道口令的人才能在这台服务器上**创建新群组**（不影响已有成员用 6 位 PIN 加入），可以在后面加上自定义创建口令：

```bash
bash install-foliolab-server.sh 19876 你的创建口令
```

安装完成后，验证服务状态：

```bash
curl http://127.0.0.1:19876/api/health
```

看到 `{"groups":0,"ok":true,"service":"foliolab-server",...}` 即表示启动成功！

---

## 第三步：在 FolioLab 客户端中连接使用

1. **群主创建房间**：
   - 点击左侧栏「群组」旁的 `+` → **创建群组** → 选择 **云服务器（公网推荐）**。
   - 输入 `你的公网IP:19876`（可点「测试连接」验证），填写群组名称后点击「在云端创建群组」。
   - 在「连接信息」中点击 **「一键复制邀请信息」** 发给同学。
2. **同学加入房间**：
   - 点击「群组」旁的 `+` → **加入群组**。
   - 粘贴 `公网IP:19876` 与 **6 位 PIN 码**，点击「加入群组」即可实时同步 PDF、共享批注与共读聊天！

---

## 常用运维命令

```bash
# 查看运行状态
sudo systemctl status foliolab-server

# 查看实时日志
journalctl -u foliolab-server -f

# 重启服务
sudo systemctl restart foliolab-server

# 备份所有群组数据
tar -czf foliolab-backup-$(date +%F).tar.gz /var/lib/foliolab-server
```
