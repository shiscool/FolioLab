use serde::{Deserialize, Serialize};

#[derive(Clone, Debug)]
pub(crate) struct Collection {
    pub id: i64,
    pub name: String,
    pub parent_id: Option<i64>,
}

#[derive(Clone, Debug)]
pub(crate) struct Annotation {
    pub id: i64,
    pub page: i64,
    pub quote: String,
    pub note: String,
}

#[derive(Clone, Debug)]
pub(crate) struct Tag {
    pub id: i64,
    pub name: String,
    pub color: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Paper {
    pub id: i64,
    pub title: String,
    pub authors: String,
    pub year: String,
    pub journal: String,
    pub doi: String,
    pub abstract_text: String,
    pub pdf_path: String,
    pub source_path: String,
    pub file_hash: String,
    pub tags: String,
    pub reading_status: String,
    pub rating: i64,
    pub notes: String,
    pub volume: String,
    pub issue: String,
    pub pages: String,
    pub current_page: i64,
    pub last_read_at: Option<String>,
    pub collection_ids: Vec<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SortOrder {
    Title,
    YearNewest,
    RecentlyAdded,
    Rating,
    TitleDesc,
    Authors,
    AuthorsDesc,
    YearOldest,
    Journal,
    JournalDesc,
    Status,
    StatusDesc,
    RatingAsc,
}

/// Normalized rectangle on a PDF page (`0.0..=1.0` relative to page width & height)
/// so highlights/underlines align identically across all DPIs, zooms, and screens.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct NormRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PdfAnnotation {
    pub id: String,
    pub paper_sha256: String,
    pub group_id: Option<String>,
    pub page_index: usize,
    /// `'highlight' | 'underline' | 'strikeout' | 'area' | 'note'`
    pub kind: String,
    pub color: String,
    pub rects: Vec<NormRect>,
    pub selected_text: String,
    pub comment: String,
    pub author_id: String,
    pub author_name: String,
    #[serde(default = "default_author_color")]
    pub author_color: String,
    pub version: i64,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct UserIdentity {
    pub user_id: String,
    pub user_name: String,
    pub user_color: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct GroupInfo {
    pub id: String,
    pub name: String,
    pub role: String, // "host" | "member"
    pub host_addr: String,
    pub pin: String,
    pub access_token: String,
    pub last_seq: i64,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct GroupFolder {
    pub id: String,
    pub group_id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub sort_order: i64,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct GroupPaper {
    pub id: String,
    pub group_id: String,
    pub folder_id: Option<String>,
    pub sha256: String,
    pub title: String,
    pub authors: String,
    pub year: String,
    pub journal: String,
    pub doi: String,
    pub abstract_text: String,
    pub uploaded_by_id: String,
    pub uploaded_by_name: String,
    #[serde(skip)] // Never publish a local filesystem path or accept one from a peer.
    pub local_cached_path: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ChatMessage {
    pub id: String,
    pub group_id: String,
    pub room_id: String,
    pub seq: i64,
    pub author_id: String,
    pub author_name: String,
    pub author_color: String,
    pub content: String,
    pub ref_page: Option<usize>,
    pub ref_annotation_id: Option<String>,
    pub created_at: String,
}

fn default_author_color() -> String {
    "#CC785C".into()
}

pub(crate) fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub(crate) fn valid_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

pub(crate) fn valid_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

impl NormRect {
    pub fn valid(&self) -> bool {
        self.x >= 0.0
            && self.y >= 0.0
            && self.w > 0.0
            && self.h > 0.0
            && self.x + self.w <= 1.00001
            && self.y + self.h <= 1.00001
    }
}

impl PdfAnnotation {
    pub fn validate(&self) -> Result<(), String> {
        if !valid_hash(&self.paper_sha256)
            || !valid_color(&self.color)
            || !valid_color(&self.author_color)
            || self.id.is_empty()
            || self.author_id.is_empty()
            || self.page_index > u16::MAX as usize
            || self.version <= 0
            || !matches!(
                self.kind.as_str(),
                "highlight" | "underline" | "strikeout" | "area" | "note"
            )
            || self.rects.is_empty()
            || self.rects.len() > 4096
            || !self.rects.iter().all(NormRect::valid)
            || self.comment.len() > 65536
            || self.selected_text.len() > 262144
        {
            return Err("批注类型、位置、长度或文献标识无效。".into());
        }
        Ok(())
    }
}
