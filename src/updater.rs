use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

pub(crate) const REPO_SLUG: &str = "shiscool/FolioLab";
pub(crate) const RELEASES_PAGE_URL: &str = "https://github.com/shiscool/FolioLab/releases";

#[derive(Clone, Debug)]
pub(crate) struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub title: String,
    pub notes: String,
    pub html_url: String,
    pub asset: Option<UpdateAsset>,
}

#[derive(Clone, Debug)]
pub(crate) enum UpdateDownloadEvent {
    Progress { downloaded: u64, total: Option<u64> },
    ReadyToRestart(PathBuf, String),
    Error(String),
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub(crate) fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

pub(crate) fn fetch_latest_release() -> Result<ReleaseInfo, String> {
    let mut info = match fetch_latest_release_via_api() {
        Ok(info) => info,
        Err(api_err) => fetch_latest_release_via_atom().map_err(|atom_err| {
            format!("检查更新失败（GitHub 接口限流或网络异常）：{api_err}；备用源：{atom_err}")
        })?,
    };
    if info.asset.is_none() {
        info.asset = fetch_update_asset_from_checksums(&info.tag_name);
    }
    Ok(info)
}

fn fetch_latest_release_via_api() -> Result<ReleaseInfo, String> {
    let url = format!("https://api.github.com/repos/{REPO_SLUG}/releases/latest");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(10))
        .timeout(Duration::from_secs(14))
        .build();
    let resp = agent
        .get(&url)
        .set("User-Agent", "FolioLab-Updater")
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("{e}"))?;
    let val: Value = resp
        .into_json()
        .map_err(|e| format!("解析发布信息失败：{e}"))?;

    let tag_name = val
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if tag_name.is_empty() {
        return Err("未检测到有效发行版本号。".into());
    }
    let version = tag_name.trim_start_matches(['v', 'V']).to_owned();
    let title = val
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&tag_name)
        .to_owned();
    let notes = val
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let html_url = val
        .get("html_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(RELEASES_PAGE_URL)
        .to_owned();
    let asset = update_asset(&val, &tag_name);
    Ok(ReleaseInfo {
        tag_name,
        version,
        title,
        notes,
        html_url,
        asset,
    })
}

/// Fallback update check using GitHub's public Atom feed (no GitHub REST API rate limit).
fn fetch_latest_release_via_atom() -> Result<ReleaseInfo, String> {
    let url = format!("https://github.com/{REPO_SLUG}/releases.atom");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(10))
        .timeout(Duration::from_secs(14))
        .build();
    let xml = agent
        .get(&url)
        .set("User-Agent", "FolioLab-Updater")
        .call()
        .map_err(|e| format!("{e}"))?
        .into_string()
        .map_err(|e| format!("读取发布列表失败：{e}"))?;
    parse_release_from_atom(&xml).ok_or_else(|| "未在发布源中检测到有效版本。".to_owned())
}

fn xml_between<'a>(src: &'a str, start_tag: &str, end_tag: &str) -> Option<&'a str> {
    let s = src.find(start_tag)? + start_tag.len();
    let rest = &src[s..];
    let gt = if start_tag.ends_with('>') {
        0
    } else {
        rest.find('>')? + 1
    };
    let body = &rest[gt..];
    let e = body.find(end_tag)?;
    Some(&body[..e])
}

fn unescape_html_entities(raw: &str) -> String {
    raw.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

fn strip_html_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => {
                in_tag = true;
            }
            '>' => {
                in_tag = false;
                if !out.ends_with('\n') {
                    out.push(' ');
                }
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_release_from_atom(xml: &str) -> Option<ReleaseInfo> {
    let entry = xml_between(xml, "<entry>", "</entry>")?;
    let html_url = entry
        .find("href=\"")
        .and_then(|idx| {
            let rest = &entry[idx + 6..];
            rest.find('"').map(|end| rest[..end].to_owned())
        })
        .unwrap_or_else(|| RELEASES_PAGE_URL.to_owned());
    let tag_name = html_url
        .rsplit("/tag/")
        .next()
        .filter(|s| !s.is_empty() && !s.contains('/'))
        .map(str::to_owned)
        .or_else(|| {
            xml_between(entry, "<id>", "</id>")
                .and_then(|id| id.rsplit('/').next())
                .map(str::to_owned)
        })?;
    if tag_name.is_empty() {
        return None;
    }
    let version = tag_name.trim_start_matches(['v', 'V']).to_owned();
    let title = xml_between(entry, "<title>", "</title>")
        .map(unescape_html_entities)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| tag_name.clone());
    let notes = xml_between(entry, "<content", "</content>")
        .map(|c| strip_html_tags(&unescape_html_entities(c)))
        .unwrap_or_default();
    Some(ReleaseInfo {
        tag_name,
        version,
        title,
        notes,
        html_url,
        asset: None, // Atom does not include the release asset digest.
    })
}

const UPDATE_ASSET_NAME: &str = "FolioLab.exe";
const CHECKSUMS_ASSET_NAME: &str = "SHA256SUMS.txt";
const MAX_CHECKSUMS_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug)]
pub(crate) struct UpdateAsset {
    url: String,
    sha256: String,
}

fn is_valid_release_tag(tag: &str) -> bool {
    !tag.is_empty()
        && !tag.contains("..")
        && tag
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
}

fn is_valid_sha256_hex(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit())
}

fn parse_sha256sums_for_asset(text: &str, filename: &str) -> Option<String> {
    let mut matched: Option<String> = None;
    for raw_line in text.trim_start_matches('\u{feff}').lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(split_idx) = line.find(|c: char| c.is_ascii_whitespace()) else {
            continue;
        };
        let hash_part = &line[..split_idx];
        let rest = line[split_idx..].trim_start();
        let file_part = rest.strip_prefix('*').unwrap_or(rest).trim();
        if file_part != filename {
            continue;
        }
        if !is_valid_sha256_hex(hash_part) {
            return None;
        }
        let normalized = hash_part.to_ascii_lowercase();
        match &matched {
            Some(prev) if prev != &normalized => return None,
            None => matched = Some(normalized),
            _ => {}
        }
    }
    matched
}

/// Fallback SHA-256 lookup from the release's `SHA256SUMS.txt` asset hosted on `github.com`.
/// Used when `api.github.com` is rate-limited (HTTP 403) and the Atom feed fallback is taken.
fn fetch_update_asset_from_checksums(tag: &str) -> Option<UpdateAsset> {
    if !is_valid_release_tag(tag) {
        return None;
    }
    let checksums_url = format!("{RELEASES_PAGE_URL}/download/{tag}/{CHECKSUMS_ASSET_NAME}");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(10))
        .timeout(Duration::from_secs(14))
        .build();
    let resp = agent
        .get(&checksums_url)
        .set("User-Agent", "FolioLab-Updater")
        .call()
        .ok()?;
    if !resp.get_url().starts_with("https://") {
        return None;
    }
    let mut body = String::new();
    resp.into_reader()
        .take(MAX_CHECKSUMS_BYTES + 1)
        .read_to_string(&mut body)
        .ok()?;
    if body.len() as u64 > MAX_CHECKSUMS_BYTES {
        return None;
    }
    let sha256 = parse_sha256sums_for_asset(&body, UPDATE_ASSET_NAME)?;
    Some(UpdateAsset {
        url: format!("{RELEASES_PAGE_URL}/download/{tag}/{UPDATE_ASSET_NAME}"),
        sha256,
    })
}

fn update_asset(val: &Value, tag: &str) -> Option<UpdateAsset> {
    if !is_valid_release_tag(tag) {
        return None;
    }
    let url = format!("{RELEASES_PAGE_URL}/download/{tag}/{UPDATE_ASSET_NAME}");
    let asset = val["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == UPDATE_ASSET_NAME && a["browser_download_url"] == url)?;
    let hash = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    if !is_valid_sha256_hex(hash) {
        return None;
    }
    Some(UpdateAsset {
        url,
        sha256: hash.to_ascii_lowercase(),
    })
}

fn verify_file(path: &Path, expected: &str) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path).map_err(|e| format!("无法读取更新文件：{e}"))?;
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash).map_err(|e| format!("校验更新文件失败：{e}"))?;
    if format!("{:x}", hash.finalize()) != expected {
        return Err("更新文件的 SHA-256 与 GitHub 发布记录不符，已停止安装。".into());
    }
    Ok(())
}

pub(crate) fn download_update_exe(asset: UpdateAsset, tx: mpsc::Sender<UpdateDownloadEvent>) {
    let result = (|| -> Result<PathBuf, String> {
        let current_exe =
            std::env::current_exe().map_err(|e| format!("无法获取当前程序路径：{e}"))?;
        let target_dir = current_exe
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(std::env::temp_dir);
        let tmp_path =
            target_dir.join(format!(".foliolab-update-{}.tmp.exe", uuid::Uuid::new_v4()));
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(12))
            .timeout_read(Duration::from_secs(45))
            .build();
        let resp = agent
            .get(&asset.url)
            .set("User-Agent", "FolioLab-Updater")
            .call()
            .map_err(|e| format!("下载更新包失败：{e}"))?;
        let total = resp
            .header("Content-Length")
            .and_then(|v| v.parse::<u64>().ok());

        let mut reader = resp.into_reader();
        let mut file = std::fs::File::create_new(&tmp_path)
            .map_err(|e| format!("无法创建临时更新文件：{e}"))?;
        let mut downloaded: u64 = 0;
        let transfer = (|| -> Result<(), String> {
            let mut buf = [0u8; 64 * 1024];

            let mut header = Vec::with_capacity(2);
            let mut last_reported: u64 = 0;

            let _ = tx.send(UpdateDownloadEvent::Progress {
                downloaded: 0,
                total,
            });
            loop {
                let n = reader
                    .read(&mut buf)
                    .map_err(|e| format!("下载中断：{e}"))?;
                if n == 0 {
                    break;
                }
                header.extend(buf[..n].iter().take(2 - header.len()).copied());
                if header.len() == 2 && header != b"MZ" {
                    return Err("更新文件不是 Windows 程序。".into());
                }
                file.write_all(&buf[..n])
                    .map_err(|e| format!("写入更新文件失败：{e}"))?;
                downloaded += n as u64;
                if downloaded.saturating_sub(last_reported) >= 128 * 1024 {
                    last_reported = downloaded;
                    let _ = tx.send(UpdateDownloadEvent::Progress { downloaded, total });
                }
            }
            file.flush().map_err(|e| format!("保存更新文件失败：{e}"))?;
            if downloaded < 1_000_000 || total.is_some_and(|n| n != downloaded) {
                return Err("下载的更新包不完整。".into());
            }
            Ok(())
        })();
        drop(file);
        if let Err(e) = transfer.and_then(|_| verify_file(&tmp_path, &asset.sha256)) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e);
        }
        let _ = tx.send(UpdateDownloadEvent::Progress { downloaded, total });
        Ok(tmp_path)
    })();

    match result {
        Ok(path) => {
            let _ = tx.send(UpdateDownloadEvent::ReadyToRestart(path, asset.sha256));
        }
        Err(err) => {
            let _ = tx.send(UpdateDownloadEvent::Error(err));
        }
    }
}

const CLEANUP_ENV_KEY: &str = "FOLIOLAB_CLEANUP_OLD_EXE";

#[cfg(windows)]
fn set_windows_file_hidden(path: &Path, hidden: bool) {
    use std::os::windows::ffi::OsStrExt;
    extern "system" {
        fn SetFileAttributesW(lp_file_name: *const u16, dw_file_attributes: u32) -> i32;
    }
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let _ = SetFileAttributesW(
            wide.as_ptr(),
            if hidden {
                FILE_ATTRIBUTE_HIDDEN
            } else {
                FILE_ATTRIBUTE_NORMAL
            },
        );
    }
}

fn remove_files_with_retry(mut pending: Vec<PathBuf>, max_attempts: usize, delay: Duration) {
    pending.retain(|p| p.exists());
    if pending.is_empty() {
        return;
    }
    // Immediate first pass
    pending.retain(|p| std::fs::remove_file(p).is_err() && p.exists());
    if pending.is_empty() || max_attempts <= 1 {
        return;
    }
    // On Windows, the previous process may still hold its PE image lock for 50–500 ms
    // after spawning the updated executable (or Defender may briefly scan it).
    // Retry in a lightweight background thread until the old process finishes exiting.
    std::thread::spawn(move || {
        for _ in 1..max_attempts {
            std::thread::sleep(delay);
            pending.retain(|p| std::fs::remove_file(p).is_err() && p.exists());
            if pending.is_empty() {
                break;
            }
        }
    });
}

/// Clean up any `.foliolab-old.exe`, `foliolab-old-*.exe`, or `.foliolab-update.tmp.exe`
/// leftover from a previous update, retrying in the background until the old process exits.
pub(crate) fn cleanup_stale_update_files() {
    let mut targets = Vec::new();
    if let Some(env_path) = std::env::var_os(CLEANUP_ENV_KEY) {
        let p = PathBuf::from(env_path);
        if !p.as_os_str().is_empty() {
            targets.push(p);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            targets.push(dir.join(".foliolab-old.exe"));
            targets.push(dir.join(".foliolab-update.tmp.exe"));
        }
    }
    let temp_dir = std::env::temp_dir();
    targets.push(temp_dir.join("foliolab-update.tmp.exe"));
    if let Ok(entries) = std::fs::read_dir(&temp_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if s.starts_with("foliolab-old-") && s.ends_with(".exe") {
                targets.push(entry.path());
            }
        }
    }
    remove_files_with_retry(targets, 120, Duration::from_millis(250));
}

/// Atomically replace the running executable on Windows with a clean `FolioLab.exe` in the same
/// folder, move the old running `.exe` out of the way (preferring `%TEMP%` on the same volume, or
/// a hidden `.foliolab-old.exe` fallback on another drive), and immediately launch the new
/// version which deletes the old binary as soon as this process exits.
pub(crate) fn apply_update_and_relaunch(
    downloaded_exe: &Path,
    expected: &str,
) -> Result<(), String> {
    verify_file(downloaded_exe, expected)?;
    #[cfg(windows)]
    {
        let current_exe =
            std::env::current_exe().map_err(|e| format!("无法获取当前程序路径：{e}"))?;
        let dir = current_exe
            .parent()
            .ok_or_else(|| "无法解析当前程序目录。".to_owned())?;
        let target_exe = current_exe.clone();

        // Windows allows renaming a running executable on the same volume.
        // Try moving the old executable straight into %TEMP% first so the app folder stays clean
        // even for a single millisecond; fall back to a hidden `.foliolab-old.exe` on other drives.
        let temp_backup =
            std::env::temp_dir().join(format!("foliolab-old-{}.exe", std::process::id()));
        let _ = std::fs::remove_file(&temp_backup);
        let old_backup = match std::fs::rename(&current_exe, &temp_backup) {
            Ok(()) => temp_backup,
            Err(_) => {
                let local_backup = dir.join(".foliolab-old.exe");
                let _ = std::fs::remove_file(&local_backup);
                std::fs::rename(&current_exe, &local_backup)
                    .map_err(|e| format!("无法备份旧版程序（请检查文件夹写入权限）：{e}"))?;
                set_windows_file_hidden(&local_backup, true);
                local_backup
            }
        };

        let moved = std::fs::rename(downloaded_exe, &target_exe)
            .map_err(|e| format!("无法写入新版程序：{e}"));
        if let Err(err) = moved {
            // Roll back so the original executable is never lost or left hidden.
            let _ = std::fs::rename(&old_backup, &current_exe);
            set_windows_file_hidden(&current_exe, false);
            return Err(err);
        }

        if let Err(e) = verify_file(&target_exe, expected) {
            let _ = std::fs::remove_file(&target_exe);
            let _ = std::fs::rename(&old_backup, &current_exe);
            set_windows_file_hidden(&current_exe, false);
            return Err(e);
        }
        std::process::Command::new(&target_exe)
            .env(CLEANUP_ENV_KEY, &old_backup)
            .spawn()
            .map_err(|e| format!("新版已就绪，但自动重启失败：{e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = downloaded_exe;
        Err("当前平台暂不支持自动替换，请手动下载更新。".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::{is_newer_version, parse_release_from_atom, remove_files_with_retry};
    use std::time::Duration;

    #[test]
    fn update_requires_exact_release_asset_and_sha256() {
        let mut release = serde_json::json!({"assets":[{"name":"Other.exe"},{"name":"FolioLab.exe","browser_download_url":format!("{}/download/v1/FolioLab.exe",super::RELEASES_PAGE_URL)}]});
        for digest in [
            "",
            "sha256:abc",
            &format!("sha256:{}", "x".repeat(64)),
            &format!("sha1:{}", "0".repeat(64)),
        ] {
            release["assets"][1]["digest"] = digest.into();
            assert!(super::update_asset(&release, "v1").is_none());
        }
        release["assets"][1]["digest"] = format!("sha256:{}", "a".repeat(64)).into();
        assert!(super::update_asset(&release, "v1").is_some());
        assert!(super::update_asset(&release, "v2").is_none());
        release["assets"][1]["browser_download_url"] = "https://example.org/FolioLab.exe".into();
        assert!(super::update_asset(&release, "v1").is_none());
    }
    #[test]
    fn changed_update_rejected_before_install() {
        let file = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::write(&file, b"abc").unwrap();
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        super::verify_file(&file, expected).unwrap();
        std::fs::write(&file, b"abd").unwrap();
        assert!(super::verify_file(&file, expected).is_err());
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn compares_semver_tags_correctly() {
        assert!(is_newer_version("0.6.0", "v0.6.1"));
        assert!(is_newer_version("0.6.1", "0.7.0"));
        assert!(is_newer_version("0.6.9", "v1.0.0"));
        assert!(!is_newer_version("0.6.1", "v0.6.1"));
        assert!(!is_newer_version("0.6.2", "v0.6.1"));
    }

    #[test]
    fn parses_github_releases_atom_feed() {
        let xml = r#"<feed><entry>
            <id>tag:github.com,2008:Repository/1513648258/v0.6.2</id>
            <link rel="alternate" type="text/html" href="https://github.com/shiscool/FolioLab/releases/tag/v0.6.2"/>
            <title>FolioLab v0.6.2 (Windows x64)</title>
            <content type="html">&lt;h2&gt;FolioLab v0.6.2&lt;/h2&gt;&lt;p&gt;Bug fixes&lt;/p&gt;</content>
        </entry></feed>"#;
        let info = parse_release_from_atom(xml).expect("should parse atom entry");
        assert!(info.asset.is_none());
        assert_eq!(info.tag_name, "v0.6.2");
        assert_eq!(info.version, "0.6.2");
        assert_eq!(info.title, "FolioLab v0.6.2 (Windows x64)");
        assert!(info.notes.contains("Bug fixes"));
    }

    #[test]
    fn parses_sha256sums_for_update_asset_strictly() {
        let exe_hash = "E6FD16F53DE1B047CD76E2FEABA2D5491CFEFBF027F9DA6EEA13FD42B1AD751F";
        let zip_hash = "ba80c72bbee873bb2ffba06a3d951170edddb7bf2110b9143f289147d81c4985";
        let body = format!(
            "\u{feff}# release checksums\r\n{exe_hash}  FolioLab.exe\r\n{zip_hash}  FolioLab-server-0.6.15-source.zip\r\n"
        );
        assert_eq!(
            super::parse_sha256sums_for_asset(&body, "FolioLab.exe").as_deref(),
            Some("e6fd16f53de1b047cd76e2feaba2d5491cfefbf027f9da6eea13fd42b1ad751f")
        );
        // Binary mode `*` prefix is accepted.
        let binary_mode = format!("{exe_hash} *FolioLab.exe\n");
        assert_eq!(
            super::parse_sha256sums_for_asset(&binary_mode, "FolioLab.exe").as_deref(),
            Some("e6fd16f53de1b047cd76e2feaba2d5491cfefbf027f9da6eea13fd42b1ad751f")
        );
        // Missing asset, invalid hash, path prefix, or conflicting duplicates are rejected.
        assert!(super::parse_sha256sums_for_asset(&body, "Missing.exe").is_none());
        assert!(super::parse_sha256sums_for_asset("not-a-hash  FolioLab.exe", "FolioLab.exe").is_none());
        assert!(super::parse_sha256sums_for_asset(
            &format!("{exe_hash}  ./FolioLab.exe"),
            "FolioLab.exe"
        )
        .is_none());
        let conflicting = format!("{exe_hash}  FolioLab.exe\n{zip_hash}  FolioLab.exe\n");
        assert!(super::parse_sha256sums_for_asset(&conflicting, "FolioLab.exe").is_none());
    }

    #[test]
    fn rejects_unsafe_release_tags() {
        assert!(super::is_valid_release_tag("v0.6.16"));
        assert!(!super::is_valid_release_tag(""));
        assert!(!super::is_valid_release_tag("../v0.6.16"));
        assert!(!super::is_valid_release_tag("v0.6.16/foo"));
        assert!(!super::is_valid_release_tag("v0.6.16?x=1"));
    }

    #[test]
    fn removes_stale_update_file_after_short_lock_release() {
        let path =
            std::env::temp_dir().join(format!("foliolab-test-stale-{}.tmp", std::process::id()));
        std::fs::write(&path, b"old-exe").expect("create temp file");
        remove_files_with_retry(vec![path.clone()], 5, Duration::from_millis(20));
        assert!(!path.exists());
    }
}
