//! Shared protocol types and domestic `.edu.cn` university registry for
//! FolioLab's Three-Channel Verification, Public Library Pools, and Academic Blog.

use serde::{Deserialize, Serialize};

/// Known Chinese university `.edu.cn` (and UCAS `.ac.cn`) domains -> canonical Chinese university name.
const EDU_CN_WHITELIST: &[(&str, &str)] = &[
    ("tsinghua.edu.cn", "清华大学"),
    ("pku.edu.cn", "北京大学"),
    ("fudan.edu.cn", "复旦大学"),
    ("sjtu.edu.cn", "上海交通大学"),
    ("zju.edu.cn", "浙江大学"),
    ("ustc.edu.cn", "中国科学技术大学"),
    ("nju.edu.cn", "南京大学"),
    ("hit.edu.cn", "哈尔滨工业大学"),
    ("xjtu.edu.cn", "西安交通大学"),
    ("hust.edu.cn", "华中科技大学"),
    ("whu.edu.cn", "武汉大学"),
    ("sysu.edu.cn", "中山大学"),
    ("scut.edu.cn", "华南理工大学"),
    ("bnu.edu.cn", "北京师范大学"),
    ("buaa.edu.cn", "北京航空航天大学"),
    ("bit.edu.cn", "北京理工大学"),
    ("nankai.edu.cn", "南开大学"),
    ("tju.edu.cn", "天津大学"),
    ("seu.edu.cn", "东南大学"),
    ("tongji.edu.cn", "同济大学"),
    ("xmu.edu.cn", "厦门大学"),
    ("scu.edu.cn", "四川大学"),
    ("uestc.edu.cn", "电子科技大学"),
    ("nwpu.edu.cn", "西北工业大学"),
    ("csu.edu.cn", "中南大学"),
    ("sdu.edu.cn", "山东大学"),
    ("jlu.edu.cn", "吉林大学"),
    ("cqu.edu.cn", "重庆大学"),
    ("dlut.edu.cn", "大连理工大学"),
    ("ruc.edu.cn", "中国人民大学"),
    ("ucas.ac.cn", "中国科学院大学"),
    ("ucas.edu.cn", "中国科学院大学"),
    ("sustech.edu.cn", "南方科技大学"),
    ("westlake.edu.cn", "西湖大学"),
    ("cuhk.edu.cn", "香港中文大学（深圳）"),
    ("hkust-gz.edu.cn", "香港科技大学（广州）"),
    ("njust.edu.cn", "南京理工大学"),
    ("nuaa.edu.cn", "南京航空航天大学"),
    ("xidian.edu.cn", "西安电子科技大学"),
    ("bupt.edu.cn", "北京邮电大学"),
    ("ecnu.edu.cn", "华东师范大学"),
    ("lzu.edu.cn", "兰州大学"),
    ("neu.edu.cn", "东北大学"),
    ("hnu.edu.cn", "湖南大学"),
    ("ouc.edu.cn", "中国海洋大学"),
    ("cau.edu.cn", "中国农业大学"),
    ("szu.edu.cn", "深圳大学"),
    ("shanghaitech.edu.cn", "上海科技大学"),
    ("bjtu.edu.cn", "北京交通大学"),
    ("ustb.edu.cn", "北京科技大学"),
    ("cug.edu.cn", "中国地质大学"),
    ("cumt.edu.cn", "中国矿业大学"),
    ("swjtu.edu.cn", "西南交通大学"),
    ("nwu.edu.cn", "西北大学"),
    ("zzu.edu.cn", "郑州大学"),
    ("suda.edu.cn", "苏州大学"),
    ("shu.edu.cn", "上海大学"),
    ("jnu.edu.cn", "暨南大学"),
    ("fzu.edu.cn", "福州大学"),
    ("hfut.edu.cn", "合肥工业大学"),
    ("whut.edu.cn", "武汉理工大学"),
    ("njtu.edu.cn", "北京交通大学"),
    ("nudt.edu.cn", "国防科技大学"),
];

/// Validate a domestic university education email and resolve its university name.
/// Supports exact matches and subdomains (e.g. `mail.tsinghua.edu.cn`, `stu.pku.edu.cn`, `mails.ucas.ac.cn`),
/// plus a clean generic `*.edu.cn` fallback for other accredited Chinese universities.
pub(crate) fn match_edu_cn_university(email: &str) -> Option<String> {
    let trimmed = email.trim().to_ascii_lowercase();
    let (local, domain) = trimmed.split_once('@')?;
    if local.is_empty()
        || local.len() > 64
        || domain.is_empty()
        || domain.len() > 128
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
        || !local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
        || !domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
    {
        return None;
    }
    for &(root, name) in EDU_CN_WHITELIST {
        if domain == root || domain.ends_with(&format!(".{root}")) {
            return Some(name.to_owned());
        }
    }
    if let Some(prefix) = domain.strip_suffix(".edu.cn") {
        let school_slug = prefix.rsplit('.').next().unwrap_or("").trim();
        if school_slug.len() >= 2 && school_slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return Some(format!("{}.edu.cn 高校", school_slug.to_ascii_uppercase()));
        }
    }
    None
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct VerificationProfile {
    pub user_id: String,
    #[serde(default)]
    pub edu_email: String,
    #[serde(default)]
    pub edu_university: String,
    #[serde(default)]
    pub edu_verified: bool,
    #[serde(default)]
    pub endorsed: bool,
    #[serde(default)]
    pub endorsed_university: String,
    #[serde(default)]
    pub endorsed_lab: String,
    #[serde(default)]
    pub endorsed_by: String,
    #[serde(default)]
    pub self_university: String,
    #[serde(default)]
    pub self_department: String,
    #[serde(default)]
    pub self_campus: String,
    #[serde(default)]
    pub academic_role: String,
    #[serde(default)]
    pub lab_name: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub website_url: String,
    #[serde(default)]
    pub github_url: String,
    #[serde(default)]
    pub scholar_url: String,
    #[serde(default)]
    pub orcid: String,
    #[serde(default)]
    pub public_email: String,
    #[serde(default)]
    pub bio: String,
    #[serde(default)]
    pub research_interests: String,
    #[serde(default)]
    pub profile_readme: String,
}

impl VerificationProfile {
    pub fn display_university(&self) -> &str {
        if self.edu_verified && !self.edu_university.is_empty() {
            &self.edu_university
        } else if self.endorsed && !self.endorsed_university.is_empty() {
            &self.endorsed_university
        } else {
            &self.self_university
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct EduSendCodeRequest {
    pub edu_email: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct EduSendCodeResponse {
    pub ok: bool,
    pub university: String,
    pub expires_in_secs: u64,
    pub delivery_mode: String, // "smtp" | "local_preview"
    #[serde(default)]
    pub preview_code: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct EduVerifyRequest {
    pub edu_email: String,
    pub code: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct EndorseCreateRequest {
    #[serde(default)]
    pub university: String,
    pub lab_name: String,
    pub max_uses: u32,
    #[serde(default)]
    pub developer_mode: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct EndorseRedeemRequest {
    #[serde(default)]
    pub university: String,
    pub code: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct EndorseCodeRecord {
    pub code: String,
    pub university: String,
    pub lab_name: String,
    pub creator_name: String,
    pub max_uses: u32,
    pub used_count: u32,
    pub created_at: String,
    #[serde(default)]
    pub expires_at: String,
    #[serde(default)]
    pub revoked: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AffiliationRequest {
    pub self_university: String,
    pub self_department: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PublicPool {
    pub id: String,
    pub title: String,
    pub description: String,
    pub university: String,
    pub department: String,
    pub discipline: String,
    #[serde(default)]
    pub tags: String,
    /// `"public"` (全网公开) | `"campus_verified"` (仅本校已认证成员可见 — 要求通道 1 .edu.cn 认证)
    pub visibility: String,
    pub owner_id: String,
    pub owner_name: String,
    pub owner_edu_verified: bool,
    #[serde(default)]
    pub bg_image_path: String,
    #[serde(default)]
    pub announcement: String,
    pub paper_count: usize,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PoolFolder {
    pub id: String,
    pub pool_id: String,
    pub parent_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub note: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct PoolMemberInfo {
    pub user_id: String,
    pub display_name: String,
    #[serde(default)]
    pub user_color: String,
    #[serde(default)]
    pub academic_role: String,
    #[serde(default)]
    pub is_owner: bool,
    #[serde(default)]
    pub is_admin: bool,
    #[serde(default)]
    pub online: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct UniversityMembersSnapshot {
    pub university: String,
    pub online: usize,
    pub total: usize,
    #[serde(default)]
    pub members: Vec<PoolMemberInfo>,
    #[serde(default)]
    pub has_member_list: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PoolComment {
    pub id: String,
    pub pool_id: String,
    pub author_id: String,
    pub author_name: String,
    pub author_university: String,
    pub author_edu_verified: bool,
    #[serde(default)]
    pub author_role: String,
    pub content: String,
    #[serde(default)]
    pub media_paths: Vec<String>,
    #[serde(default)]
    pub likes_count: usize,
    #[serde(default)]
    pub liked_by_me: bool,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct NotificationItem {
    pub id: String,
    pub target_user_name: String,
    pub from_user_name: String,
    /// Bilibili-style categories: `"reply" | "mention" | "like" | "system"`
    pub kind: String,
    pub title: String,
    pub content: String,
    pub ref_pool_id: Option<String>,
    pub ref_post_id: Option<String>,
    pub read: bool,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct DirectMessage {
    pub id: String,
    pub peer_name: String,
    pub from_name: String,
    pub to_name: String,
    pub content: String,
    #[serde(default)]
    pub media_paths: Vec<String>,
    pub read: bool,
    pub created_at: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct UniversityTheme {
    pub university: String,
    /// `"emblem"` (上传校徽水印) | `"custom_image"` (高校内部投票选定背景)
    pub mode: String,
    #[serde(default)]
    pub image_path: String,
    #[serde(default)]
    pub emblem_path: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ThemeVoteProposal {
    pub id: String,
    pub university: String,
    pub proposer_id: String,
    pub proposer_name: String,
    pub target_mode: String, // "custom_image" | "emblem"
    #[serde(default)]
    pub image_path: String,
    #[serde(default)]
    pub description: String,
    pub duration_hours: u32,
    pub created_at: String,
    pub expires_at: String,
    pub status: String, // "active" | "approved" | "rejected"
    #[serde(default)]
    pub yes_votes: usize,
    #[serde(default)]
    pub no_votes: usize,
    #[serde(default)]
    pub my_vote: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct MessageSettings {
    pub notify_reply: bool,
    pub notify_mention: bool,
    pub notify_like: bool,
    #[serde(default = "default_true")]
    pub notify_urgent_broadcast: bool,
    pub allow_stranger_dm: bool,
}

impl Default for MessageSettings {
    fn default() -> Self {
        Self {
            notify_reply: true,
            notify_mention: true,
            notify_like: true,
            notify_urgent_broadcast: true,
            allow_stranger_dm: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct BookmarkEntry {
    /// `"paper" | "blog" | "pool"`
    pub kind: String,
    pub target_id: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub pool_id: Option<String>,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct DiscussionGroupMeta {
    pub group_id: String,
    pub group_name: String,
    pub is_public: bool,
    pub owner_id: String,
    pub member_count: usize,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct DiscussionPaperLink {
    pub id: String,
    pub group_id: String,
    pub paper_key: String,
    pub paper_title: String,
    #[serde(default)]
    pub paper_doi: String,
    #[serde(default)]
    pub paper_sha256: String,
    #[serde(default)]
    pub pool_id: Option<String>,
    #[serde(default)]
    pub pool_paper_id: Option<String>,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CreatePoolRequest {
    pub title: String,
    pub description: String,
    pub university: String,
    pub department: String,
    pub discipline: String,
    pub visibility: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PublicPoolPaper {
    pub id: String,
    pub pool_id: String,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub pdf_path: String,
    pub title: String,
    pub authors: String,
    pub year: String,
    pub journal: String,
    pub doi: String,
    pub abstract_text: String,
    pub contributor_id: String,
    pub contributor_name: String,
    #[serde(default)]
    pub contributor_role: String,
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AddPoolPaperRequest {
    pub title: String,
    pub authors: String,
    pub year: String,
    pub journal: String,
    pub doi: String,
    pub abstract_text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct BlogPost {
    pub id: String,
    pub pool_id: Option<String>,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub folder_name: String,
    #[serde(default)]
    pub ref_paper_title: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default = "default_public")]
    pub visibility: String, // "public" | "campus" | "draft"
    /// `"normal" | "reading" | "help" | "urgent"`
    #[serde(default = "default_normal_category")]
    pub category: String,
    /// Optional RFC3339 deadline for `urgent` posts (auto-deleted upon expiry).
    #[serde(default)]
    pub expires_at: Option<String>,
    pub content_md: String,
    #[serde(default = "default_true")]
    pub is_markdown: bool,
    #[serde(default)]
    pub attachments: String,
    pub tags: String,
    pub author_id: String,
    pub author_name: String,
    pub author_university: String,
    pub author_edu_verified: bool,
    pub author_endorsed: bool,
    #[serde(default)]
    pub author_role: String,
    pub likes_count: usize,
    pub liked_by_me: bool,
    #[serde(default)]
    pub bookmarked_by_me: bool,
    pub comment_count: usize,
    #[serde(default = "default_one")]
    pub version: i64,
    pub created_at: String,
}

fn default_one() -> i64 {
    1
}

fn default_true() -> bool {
    true
}

fn default_public() -> String {
    "public".to_owned()
}

fn default_normal_category() -> String {
    "normal".to_owned()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CreateBlogPostRequest {
    pub pool_id: Option<String>,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub folder_name: String,
    #[serde(default)]
    pub ref_paper_title: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub visibility: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
    pub content_md: String,
    #[serde(default)]
    pub is_markdown: Option<bool>,
    #[serde(default)]
    pub attachments: String,
    pub tags: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct BlogComment {
    pub id: String,
    pub post_id: String,
    pub parent_comment_id: Option<String>,
    pub author_id: String,
    pub author_name: String,
    pub author_university: String,
    pub author_edu_verified: bool,
    pub author_endorsed: bool,
    #[serde(default)]
    pub author_role: String,
    pub content: String,
    #[serde(default)]
    pub media_paths: Vec<String>,
    #[serde(default)]
    pub likes_count: usize,
    #[serde(default)]
    pub liked_by_me: bool,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CreateBlogCommentRequest {
    pub parent_comment_id: Option<String>,
    pub content: String,
}

#[cfg(test)]
mod tests {
    use super::match_edu_cn_university;

    #[test]
    fn matches_known_and_subdomain_edu_cn_emails() {
        assert_eq!(
            match_edu_cn_university("alice@tsinghua.edu.cn").as_deref(),
            Some("清华大学")
        );
        assert_eq!(
            match_edu_cn_university("bob@mails.tsinghua.edu.cn").as_deref(),
            Some("清华大学")
        );
        assert_eq!(
            match_edu_cn_university("carol@mails.ucas.ac.cn").as_deref(),
            Some("中国科学院大学")
        );
        assert_eq!(
            match_edu_cn_university("dave@stu.xmu.edu.cn").as_deref(),
            Some("厦门大学")
        );
        assert_eq!(
            match_edu_cn_university("erin@customu.edu.cn").as_deref(),
            Some("CUSTOMU.edu.cn 高校")
        );
        assert!(match_edu_cn_university("user@gmail.com").is_none());
        assert!(match_edu_cn_university("user@qq.com").is_none());
        assert!(match_edu_cn_university("invalid-email").is_none());
    }
}
