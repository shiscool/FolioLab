use crate::models::{ChatMessage, GroupFolder, GroupPaper, PdfAnnotation};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CreateGroupRequest {
    pub group_name: String,
    pub user_id: String,
    pub user_name: String,
    pub user_color: String,
    #[serde(default)]
    pub server_key: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ClaimProof {
    pub group_id: String,
    pub access_token: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AuthRegisterRequest {
    pub username: String,
    pub password: String,
    pub display_name: String,
    pub user_color: String,
    #[serde(default)]
    pub existing_user_id: Option<String>,
    #[serde(default)]
    pub claim_proofs: Vec<ClaimProof>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AuthLoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AuthProfileRequest {
    pub display_name: String,
    pub user_color: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AuthDeleteAccountRequest {
    pub password: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AccountGroupRecord {
    pub group_id: String,
    pub group_name: String,
    pub role: String,
    #[serde(default)]
    pub pin: String,
    pub access_token: String,
    pub current_seq: i64,
    pub route_prefix: String,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AuthResponse {
    pub auth_token: String,
    pub user_id: String,
    pub username: String,
    pub display_name: String,
    pub user_color: String,
    #[serde(default)]
    pub groups: Vec<AccountGroupRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CreateGroupResponse {
    pub group_id: String,
    pub group_name: String,
    pub pin: String,
    pub token: String,
    pub current_seq: i64,
    #[serde(default)]
    pub route_prefix: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct JoinRequest {
    pub pin: String,
    #[serde(default)]
    pub resume_token: Option<String>,
    pub user_id: String,
    pub user_name: String,
    pub user_color: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct JoinResponse {
    pub group_id: String,
    pub group_name: String,
    pub token: String,
    pub current_seq: i64,
    #[serde(default)]
    pub route_prefix: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct OnlineMember {
    pub user_id: String,
    pub user_name: String,
    pub user_color: String,
    pub active_paper_id: Option<String>,
    pub active_page: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct DiscoveredGroup {
    pub group_id: String,
    pub group_name: String,
    pub host_addr: String,
    pub host_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub(crate) enum SyncPayload {
    FolderUpsert {
        folder: GroupFolder,
    },
    PaperUpsert {
        paper: GroupPaper,
    },
    PaperPurge {
        paper_id: String,
    },
    AnnotationUpsert {
        annotation: PdfAnnotation,
    },
    AnnotationDelete {
        annotation_id: String,
        paper_sha256: String,
        deleted_at: String,
    },
    ChatMessage {
        message: ChatMessage,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SyncEvent {
    #[serde(default)]
    pub request_id: String,
    pub seq: i64,
    pub payload: SyncPayload,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Permissions {
    pub folders: bool,
    pub edit: bool,
    pub trash: bool,
    pub purge: bool,
    pub moderate: bool,
}
impl Permissions {
    pub const ALL: Self = Self {
        folders: true,
        edit: true,
        trash: true,
        purge: true,
        moderate: true,
    };
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AdminGrant {
    pub name: String,
    pub rights: Permissions,
}
pub(crate) type Admins = std::collections::HashMap<String, AdminGrant>;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub(crate) enum WsMessage {
    /// Committed event with Hub-assigned monotonic `seq`.
    Event {
        event: SyncEvent,
    },
    /// Client submits a mutation to Hub; Hub assigns `seq` and broadcasts `Event`.
    Submit {
        request_id: String,
        payload: SyncPayload,
    },
    Rejected {
        request_id: String,
        reason: String,
    },
    /// Live presence broadcast of online group members.
    Presence {
        #[serde(default)]
        total: usize,
        members: Vec<OnlineMember>,
        #[serde(default)]
        admins: Option<Admins>,
    },
    SetAdmin {
        request_id: String,
        user_id: String,
        rights: Option<Permissions>,
    },
    /// Client updates its current reading paper/page.
    PresenceReport {
        active_paper_id: Option<String>,
        active_page: Option<usize>,
    },
    /// Invite one or more group members to co-read a paper together.
    RoomInvite {
        from_user_id: String,
        from_user_name: String,
        target_user_ids: Vec<String>,
        group_id: String,
        paper_id: String,
        paper_title: String,
    },
    /// Presenter broadcasts current page so followers can sync view.
    FollowPage {
        room_id: String,
        from_user_id: String,
        from_user_name: String,
        page_index: usize,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::NormRect;

    #[test]
    fn roundtrips_ws_messages_and_sync_events() {
        let ann = PdfAnnotation {
            id: "ann-1".to_owned(),
            paper_sha256: "abc123".to_owned(),
            group_id: Some("grp-1".to_owned()),
            page_index: 2,
            kind: "highlight".to_owned(),
            color: "#FDE047".to_owned(),
            rects: vec![NormRect {
                x: 0.1,
                y: 0.2,
                w: 0.5,
                h: 0.03,
            }],
            selected_text: "event detection".to_owned(),
            comment: "key formula".to_owned(),
            author_id: "u1".to_owned(),
            author_name: "Alice".to_owned(),
            author_color: "#CC785C".into(),
            version: 1,
            updated_at: "2026-12-26T00:00:00Z".to_owned(),
            deleted_at: None,
        };
        let msg = WsMessage::Event {
            event: SyncEvent {
                request_id: "request".into(),
                seq: 42,
                payload: SyncPayload::AnnotationUpsert { annotation: ann },
            },
        };
        let json = serde_json::to_string(&msg).unwrap();
        let decoded: WsMessage = serde_json::from_str(&json).unwrap();
        match decoded {
            WsMessage::Event { event } => {
                assert_eq!(event.seq, 42);
                match event.payload {
                    SyncPayload::AnnotationUpsert { annotation } => {
                        assert_eq!(annotation.selected_text, "event detection");
                        assert_eq!(annotation.rects.len(), 1);
                    }
                    _ => panic!("wrong payload"),
                }
            }
            _ => panic!("wrong ws msg"),
        }
    }
}
