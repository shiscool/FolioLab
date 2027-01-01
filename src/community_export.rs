//! Privacy-preserving export of blog comments and public-library comments.
//!
//! Export files contain only comment text (plus reply hierarchy). They never
//! contain user names, user ids, schools, avatars, timestamps, likes or any
//! other user metadata. Any `@target` mention inside comment text is replaced
//! with `@***` before writing.
use crate::community::CommunityState;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ExportFormat {
    #[default]
    Csv,
    Txt,
    Json,
}

impl ExportFormat {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Csv => "CSV",
            Self::Txt => "TXT",
            Self::Json => "JSON",
        }
    }
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Txt => "txt",
            Self::Json => "json",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ExportScope {
    #[default]
    BlogComments,
    PoolComments,
}

#[derive(Clone, Debug)]
pub(crate) struct ExportDialogState {
    pub open: bool,
    pub scope: ExportScope,
    pub target_id: String,
    pub target_title: String,
    pub format: ExportFormat,
    pub start_date: String,
    pub end_date: String,
    pub include_replies: bool,
    pub pull_from_server: bool,
    pub from_comments_viewport: bool,
    pub status: Option<(bool, String)>,
}

impl Default for ExportDialogState {
    fn default() -> Self {
        Self {
            open: false,
            scope: ExportScope::BlogComments,
            target_id: String::new(),
            target_title: String::new(),
            format: ExportFormat::Csv,
            start_date: String::new(),
            end_date: String::new(),
            include_replies: true,
            pull_from_server: false,
            from_comments_viewport: false,
            status: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ExportCommentNode {
    content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    replies: Vec<ExportCommentNode>,
}

struct FlatExportComment {
    id: String,
    parent_id: Option<String>,
    content: String,
    created_at: String,
}

/// Replace every `@target` token with `@***`.
pub(crate) fn sanitize_comment_content(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '@' {
            out.push('@');
            i += 1;
            let start = i;
            while i < chars.len() && !chars[i].is_whitespace() && !is_mention_stop(chars[i]) {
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

fn is_mention_stop(c: char) -> bool {
    matches!(
        c,
        ',' | '.' | '!' | '?' | ';' | ':' | '，' | '。' | '！' | '？' | '；' | '：'
            | '(' | ')' | '[' | ']' | '{' | '}' | '（' | '）' | '【' | '】' | '、' | '"' | '\''
    )
}

fn parse_ymd(s: &str) -> Result<Option<chrono::NaiveDate>, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map(Some)
        .map_err(|_| format!("日期格式无效：{s}（应为 YYYY-MM-DD）"))
}

fn keep_created_at(created_at: &str, start: Option<chrono::NaiveDate>, end: Option<chrono::NaiveDate>) -> bool {
    let date = created_at
        .get(..10)
        .and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    match date {
        Some(d) => {
            start.is_none_or(|s| d >= s) && end.is_none_or(|e| d <= e)
        }
        None => start.is_none() && end.is_none(),
    }
}

fn build_tree(comments: &[FlatExportComment], include_replies: bool) -> Vec<ExportCommentNode> {
    use std::collections::{HashMap, HashSet};
    let mut children: HashMap<Option<String>, Vec<&FlatExportComment>> = HashMap::new();
    let ids: HashSet<&str> = comments.iter().map(|c| c.id.as_str()).collect();
    for c in comments {
        let parent = c
            .parent_id
            .as_deref()
            .filter(|p| ids.contains(p))
            .map(str::to_owned);
        if !include_replies && parent.is_some() {
            continue;
        }
        children.entry(parent).or_default().push(c);
    }
    fn visit(
        parent: &Option<String>,
        children: &HashMap<Option<String>, Vec<&FlatExportComment>>,
        include_replies: bool,
        seen: &mut HashSet<String>,
    ) -> Vec<ExportCommentNode> {
        let mut out = Vec::new();
        for c in children.get(parent).into_iter().flatten() {
            if !seen.insert(c.id.clone()) {
                continue;
            }
            let replies = if include_replies {
                visit(&Some(c.id.clone()), children, include_replies, seen)
            } else {
                Vec::new()
            };
            out.push(ExportCommentNode {
                content: c.content.clone(),
                replies,
            });
        }
        out
    }
    let mut seen = HashSet::new();
    let mut roots = visit(&None, &children, include_replies, &mut seen);
    // Orphan replies whose parent was filtered/deleted.
    if include_replies {
        for c in comments {
            if !seen.contains(&c.id) {
                let replies = visit(&Some(c.id.clone()), &children, include_replies, &mut seen);
                roots.push(ExportCommentNode {
                    content: c.content.clone(),
                    replies,
                });
            }
        }
    }
    roots
}

fn collect_flat(nodes: &[ExportCommentNode], path: &str, out: &mut Vec<(String, String)>) {
    for (idx, n) in nodes.iter().enumerate() {
        let p = if path.is_empty() {
            format!("{}", idx + 1)
        } else {
            format!("{path}.{}", idx + 1)
        };
        out.push((p.clone(), n.content.clone()));
        collect_flat(&n.replies, &p, out);
    }
}

fn txt_render(nodes: &[ExportCommentNode], depth: usize, out: &mut String) {
    for n in nodes {
        for (line_idx, line) in n.content.lines().enumerate() {
            if line_idx == 0 {
                out.push_str(&"  ".repeat(depth));
                out.push_str("- ");
            } else {
                out.push_str(&"  ".repeat(depth + 1));
            }
            out.push_str(line);
            out.push('\n');
        }
        if n.content.is_empty() {
            out.push_str(&"  ".repeat(depth));
            out.push_str("-\n");
        }
        txt_render(&n.replies, depth + 1, out);
    }
}

fn sanitize_filename_part(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if matches!(
                c,
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\r' | '\n' | '\t'
            ) || c.is_control()
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    let mut s: String = trimmed.chars().take(48).collect();
    if s.is_empty() {
        s = "comments".into();
    }
    let upper = s.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5"
            | "COM6" | "COM7" | "COM8" | "COM9" | "LPT1" | "LPT2" | "LPT3" | "LPT4"
            | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    ) {
        s.push('_');
    }
    s
}

impl CommunityState {
    pub(crate) fn begin_blog_comment_export(&mut self, post_id: &str, title: &str) {
        self.export_dialog.open = true;
        self.export_dialog.scope = ExportScope::BlogComments;
        self.export_dialog.target_id = post_id.to_owned();
        self.export_dialog.target_title = title.to_owned();
        self.export_dialog.from_comments_viewport = false;
        self.export_dialog.status = None;
    }

    pub(crate) fn begin_pool_comment_export(
        &mut self,
        pool_id: &str,
        title: &str,
        from_comments_viewport: bool,
    ) {
        self.export_dialog.open = true;
        self.export_dialog.scope = ExportScope::PoolComments;
        self.export_dialog.target_id = pool_id.to_owned();
        self.export_dialog.target_title = title.to_owned();
        self.export_dialog.from_comments_viewport = from_comments_viewport;
        self.export_dialog.status = None;
    }

    /// Build privacy-safe export payload and write it through the system save dialog.
    pub(crate) fn export_comments_now(&mut self) -> Result<String, String> {
        let start = parse_ymd(&self.export_dialog.start_date)?;
        let end = parse_ymd(&self.export_dialog.end_date)?;
        if let (Some(s), Some(e)) = (start, end) {
            if s > e {
                return Err("开始日期不能晚于结束日期".into());
            }
        }
        let scope = self.export_dialog.scope;
        let target_id = self.export_dialog.target_id.clone();
        let title = self.export_dialog.target_title.clone();
        let uid = self.profile.user_id.clone();
        let mut flat: Vec<FlatExportComment> = Vec::new();
        let mut server_tree: Option<Vec<ExportCommentNode>> = None;
        if scope == ExportScope::BlogComments && self.export_dialog.pull_from_server {
            let (addr, token, _) = self.verification_session.clone();
            if addr.trim().is_empty() || token.trim().is_empty() {
                return Err("请先登录云端账号后再从服务器拉取".into());
            }
            let mut path = format!("/api/public/export/comments?post_id={target_id}");
            let start_s = self.export_dialog.start_date.trim();
            let end_s = self.export_dialog.end_date.trim();
            if !start_s.is_empty() {
                path.push_str(&format!("&start={start_s}"));
            }
            if !end_s.is_empty() {
                path.push_str(&format!("&end={end_s}"));
            }
            let value = crate::collab::client::get_json(&addr, &token, &path)
                .map_err(|e| format!("从服务器拉取失败：{e}"))?;
            let mut nodes: Vec<ExportCommentNode> =
                serde_json::from_value(value["comments"].clone())
                    .map_err(|e| format!("服务器返回格式异常：{e}"))?;
            fn sanitize_nodes(nodes: &mut Vec<ExportCommentNode>, include_replies: bool) {
                for n in nodes.iter_mut() {
                    n.content = sanitize_comment_content(&n.content);
                    if include_replies {
                        sanitize_nodes(&mut n.replies, true);
                    } else {
                        n.replies.clear();
                    }
                }
            }
            sanitize_nodes(&mut nodes, self.export_dialog.include_replies);
            server_tree = Some(nodes);
        }
        match scope {
            ExportScope::BlogComments => {
                for c in self.read_post_comments(&target_id, &uid) {
                    if keep_created_at(&c.created_at, start, end) {
                        flat.push(FlatExportComment {
                            id: c.id,
                            parent_id: c.parent_comment_id,
                            content: sanitize_comment_content(&c.content),
                            created_at: c.created_at,
                        });
                    }
                }
            }
            ExportScope::PoolComments => {
                for c in self.read_pool_comments(&target_id, &uid) {
                    if keep_created_at(&c.created_at, start, end) {
                        flat.push(FlatExportComment {
                            id: c.id,
                            parent_id: None,
                            content: sanitize_comment_content(&c.content),
                            created_at: c.created_at,
                        });
                    }
                }
            }
        }
        if flat.is_empty() && server_tree.is_none() {
            return Err("当前筛选范围内没有可导出的评论".into());
        }
        let tree = server_tree.unwrap_or_else(|| {
            build_tree(&flat, self.export_dialog.include_replies)
        });
        let mut count = 0usize;
        fn count_nodes(nodes: &[ExportCommentNode]) -> usize {
            nodes
                .iter()
                .map(|n| 1 + count_nodes(&n.replies))
                .sum()
        }
        count += count_nodes(&tree);
        if count == 0 {
            return Err("当前筛选范围内没有可导出的评论".into());
        }
        let format = self.export_dialog.format;
        let payload = match format {
            ExportFormat::Json => {
                let mut doc = serde_json::Map::new();
                doc.insert("schema_version".into(), serde_json::json!(1));
                doc.insert("content_only".into(), serde_json::json!(true));
                doc.insert(
                    "notice".into(),
                    serde_json::json!(
                        "仅包含评论内容；不包含任何用户身份信息，@目标已替换为@***"
                    ),
                );
                doc.insert(
                    "comments".into(),
                    serde_json::to_value(&tree).map_err(|e| e.to_string())?,
                );
                serde_json::to_string_pretty(&serde_json::Value::Object(doc))
                    .map_err(|e| e.to_string())?
            }
            ExportFormat::Txt => {
                let mut out = String::new();
                txt_render(&tree, 0, &mut out);
                out
            }
            ExportFormat::Csv => {
                let mut out = String::from("\u{feff}thread_path,content\r\n");
                let mut rows = Vec::new();
                collect_flat(&tree, "", &mut rows);
                let mut writer = csv::WriterBuilder::new()
                    .has_headers(false)
                    .terminator(csv::Terminator::CRLF)
                    .from_writer(Vec::new());
                for (path, content) in rows {
                    writer
                        .write_record([path.as_str(), content.as_str()])
                        .map_err(|e| e.to_string())?;
                }
                let bytes = writer.into_inner().map_err(|e| e.to_string())?;
                out.push_str(&String::from_utf8_lossy(&bytes));
                out
            }
        };
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
        let prefix = match scope {
            ExportScope::BlogComments => "博客评论",
            ExportScope::PoolComments => "文库留言",
        };
        let file_name = format!(
            "FolioLab_{}_{}_{}.{}",
            prefix,
            sanitize_filename_part(&title),
            stamp,
            format.extension()
        );
        let dialog = rfd::FileDialog::new()
            .set_file_name(&file_name)
            .add_filter(format.label(), &[format.extension()]);
        let Some(path) = dialog.save_file() else {
            return Err("已取消导出".into());
        };
        let tmp = path.with_extension(format!("{}.tmp", format.extension()));
        std::fs::write(&tmp, payload.as_bytes()).map_err(|e| format!("写入导出文件失败：{e}"))?;
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        std::fs::rename(&tmp, &path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("保存导出文件失败：{e}")
        })?;
        Ok(format!(
            "已导出 {count} 条评论（仅内容，已脱敏）到 {}",
            path.display()
        ))
    }
}

fn export_metadata_notice() -> &'static str {
    "仅包含评论内容；不包含用户名、用户ID、学校、时间等隐私信息；@目标已替换为@***"
}

pub(crate) fn export_privacy_notice() -> &'static str {
    export_metadata_notice()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_sanitizer_removes_mentions_and_keeps_content_only() {
        assert_eq!(
            sanitize_comment_content("@shiscool 别测了 @张三，你好"),
            "@*** 别测了 @***，你好"
        );
        let comments = vec![
            FlatExportComment {
                id: "c1".into(),
                parent_id: None,
                content: sanitize_comment_content("@alice 顶层"),
                created_at: "2027-01-01T00:00:00Z".into(),
            },
            FlatExportComment {
                id: "c2".into(),
                parent_id: Some("c1".into()),
                content: sanitize_comment_content("@bob 回复"),
                created_at: "2027-01-01T00:01:00Z".into(),
            },
        ];
        let tree = build_tree(&comments, true);
        let json = serde_json::to_string(&tree).unwrap();
        assert!(json.contains("@*** 顶层"));
        assert!(json.contains("@*** 回复"));
        assert!(!json.contains("alice"));
        assert!(!json.contains("bob"));
        assert!(!json.contains("user"));
    }
}
