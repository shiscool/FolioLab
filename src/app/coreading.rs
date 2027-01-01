use super::*;
use crate::collab::protocol::{SyncPayload, WsMessage};
use crate::database::shared;
use crate::models::{now, ChatMessage};
use crate::reader::{ReaderAction, ReaderRightTab};
use uuid::Uuid;

#[derive(Clone)]
pub(super) struct Invitation {
    pub group: String,
    pub room: String,
    pub title: String,
    pub from: String,
}

impl PaperApp {
    /// Presence is ephemeral; resend it after every successful sync, never journal it.
    pub(super) fn report_reading(&self, group: &str) {
        let active = self
            .reader
            .as_ref()
            .map(|r| &r.view)
            .filter(|r| !self.reader_hidden && r.group_id.as_deref() == Some(group));
        if self.lan.online.contains(group) {
            let _ = self.lan.send(
                group,
                &WsMessage::PresenceReport {
                    active_paper_id: active.and_then(|r| r.room_id.clone()),
                    active_page: active.map(|r| r.current_page),
                },
            );
        }
    }

    pub(super) fn leave_reader(&mut self) {
        if self.reader.is_some() {
            // Leaving a room returns to the library without orphaning other tabs.
            self.reader_hidden = true;
            self.close_reader_tab(self.reader_tabs_left.len());
        }
    }

    pub(super) fn accept_invitation(&mut self, invite: &Invitation) -> Result<(), String> {
        if let Some(r) = self.reader.as_mut().filter(|r| {
            r.view.group_id.as_ref() == Some(&invite.group)
                && r.view.room_id.as_ref() == Some(&invite.room)
        }) {
            self.reader_hidden = false;
            r.view.right_tab = ReaderRightTab::Chat;
            self.report_reading(&invite.group);
            return Ok(());
        }
        let paper = shared::paper(&self.db, &invite.group, &invite.room)?
            .filter(|p| p.deleted_at.is_none())
            .ok_or("受邀文献已移除或尚未完成同步。")?;
        self.download_pdf(paper, lan::Download::JoinRoom);
        Ok(())
    }

    pub(super) fn receive_live(&mut self, group: &str, message: WsMessage) -> Result<(), String> {
        match message {
            WsMessage::RoomInvite {
                from_user_id,
                from_user_name,
                group_id,
                paper_id,
                paper_title,
                target_user_ids,
            } if group_id == group
                && from_user_id != self.identity.user_id
                && target_user_ids.contains(&self.identity.user_id) =>
            {
                self.lan
                    .invitations
                    .retain(|i| i.group != group || i.room != paper_id);
                if self.lan.invitations.len() >= 24 {
                    self.lan.invitations.pop_front();
                }
                self.lan.invitations.push_back(Invitation {
                    group: group_id,
                    room: paper_id,
                    title: paper_title,
                    from: from_user_name,
                });
            }
            WsMessage::FollowPage {
                room_id,
                from_user_id,
                page_index,
                ..
            } if from_user_id != self.identity.user_id => {
                if let Some(reader) = self.reader.as_mut().filter(|r| {
                    r.view.group_id.as_deref() == Some(group)
                        && r.view.room_id.as_ref() == Some(&room_id)
                        && r.view.follow_presenter
                        && !r.view.is_presenter
                        && r.view
                            .follow_user_id
                            .as_ref()
                            .is_none_or(|id| id == &from_user_id)
                }) {
                    reader.view.follow_user_id = Some(from_user_id);
                    reader.view.go_to(page_index, None);
                    self.report_reading(group);
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn reconcile_reading(
        &mut self,
        group: &str,
        event: &SyncPayload,
    ) -> Result<(), String> {
        let removed = match event {
            SyncPayload::PaperPurge { paper_id } => Some(paper_id),
            SyncPayload::PaperUpsert { paper } if paper.deleted_at.is_some() => Some(&paper.id),
            _ => None,
        };
        if let Some(id) = removed {
            let keep = |r: &reading::Reading| {
                r.view.group_id.as_deref() != Some(group) || r.view.room_id.as_ref() != Some(id)
            };
            self.reader_tabs_left.retain(keep);
            self.reader_tabs_right.retain(keep);
            self.detached.retain_mut(|(_, active, tabs)| {
                tabs.left.retain(keep);
                tabs.right.retain(keep);
                if !keep(active) {
                    let Some(next) = tabs
                        .left
                        .pop()
                        .or_else(|| (!tabs.right.is_empty()).then(|| tabs.right.remove(0)))
                    else {
                        return false;
                    };
                    *active = next;
                }
                true
            });
            self.lan
                .invitations
                .retain(|i| i.group != group || &i.room != id);
            let keep = |r: &reading::Reading| {
                r.view.group_id.as_deref() != Some(group) || r.view.room_id.as_ref() != Some(id)
            };
            self.reader_tabs_left.retain(keep);
            self.reader_tabs_right.retain(keep);
            if self.reader.as_ref().is_some_and(|r| !keep(r)) {
                self.leave_reader();
                self.set_notice(NoticeKind::Info, "这篇群组论文已移入回收站。");
            }
        }
        if let SyncPayload::PaperUpsert { paper } = event {
            if paper.uploaded_by_id == self.identity.user_id && paper.deleted_at.is_none() {
                self.set_notice(NoticeKind::Success, "群组文库已更新。");
            }
        }
        for reader in self
            .reader
            .iter_mut()
            .chain(self.detached.iter_mut().flat_map(|(_, doc, tabs)| {
                tabs.left
                    .iter_mut()
                    .chain(std::iter::once(doc))
                    .chain(tabs.right.iter_mut())
            }))
            .chain(self.reader_tabs_left.iter_mut())
            .chain(self.reader_tabs_right.iter_mut())
            .filter(|r| r.view.group_id.as_deref() == Some(group))
        {
            let hash = &reader.view.paper_sha256;
            match event {
                SyncPayload::AnnotationUpsert { annotation }
                    if &annotation.paper_sha256 == hash =>
                {
                    if let Some(existing) = reader
                        .annotations
                        .iter_mut()
                        .find(|a| a.id == annotation.id)
                    {
                        // Geometry is immutable for an existing UUID, just as it is in SQLite.
                        existing.comment = annotation.comment.clone();
                        existing.color = annotation.color.clone();
                        existing.author_name = annotation.author_name.clone();
                        existing.author_color = annotation.author_color.clone();
                        existing.updated_at = annotation.updated_at.clone();
                        existing.version = annotation.version;
                    } else {
                        let i = reader
                            .annotations
                            .partition_point(|a| a.page_index <= annotation.page_index);
                        reader.annotations.insert(i, annotation.clone());
                    }
                }
                SyncPayload::AnnotationDelete {
                    annotation_id,
                    paper_sha256,
                    ..
                } if paper_sha256 == hash => {
                    reader.annotations.retain(|a| &a.id != annotation_id);
                    reader.view.forget_annotation(annotation_id);
                }
                SyncPayload::ChatMessage { message }
                    if reader.view.room_id.as_ref() == Some(&message.room_id) =>
                {
                    reader.messages.push(message.clone());
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub(super) fn coreading_actions(&mut self, action: ReaderAction) -> Result<(), String> {
        let Some(r) = self.reader.as_ref().map(|r| &r.view) else {
            return Ok(());
        };
        let (Some(group), Some(room)) = (r.group_id.clone(), r.room_id.clone()) else {
            return Ok(());
        };
        let hash = r.paper_sha256.clone();
        let title = r.paper_title.clone();
        let draft_target = r.draft_target.clone();
        let me = self.identity_for_group(&group);
        if let Some(annotation) = action.new_annotation {
            if annotation.group_id.as_ref() != Some(&group)
                || annotation.paper_sha256 != hash
                || annotation.author_id != me.user_id
            {
                return Err("批注与当前共读房间不符。".into());
            }
            self.submit_group(&group, SyncPayload::AnnotationUpsert { annotation })?;
        }
        if let Some(annotation_id) = action.delete_annotation_id {
            self.submit_group(
                &group,
                SyncPayload::AnnotationDelete {
                    annotation_id,
                    paper_sha256: hash.clone(),
                    deleted_at: now(),
                },
            )?;
        }
        if let Some((content, ref_page, ref_annotation_id)) = action.send_chat {
            let message = ChatMessage {
                id: Uuid::new_v4().to_string(),
                group_id: group.clone(),
                room_id: room.clone(),
                seq: 0,
                author_id: me.user_id.clone(),
                author_name: me.user_name.clone(),
                author_color: me.user_color.clone(),
                content,
                ref_page,
                ref_annotation_id,
                created_at: now(),
            };
            let target = serde_json::json!([self.cloud_server_addr, me.user_id, group, room, hash])
                .to_string();
            if draft_target.as_ref().is_some_and(|k| k != &target) {
                return Err("讨论目标已变更，未发送".into());
            }
            let tx = self.db.unchecked_transaction().map_err(|e| e.to_string())?;
            let packet = crate::database::shared::enqueue(
                &tx,
                &group,
                SyncPayload::ChatMessage { message },
            )?;
            tx.execute("DELETE FROM reading_drafts WHERE target=?1", [target])
                .map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
            if let Some(reader) = self.reader.as_mut() {
                reader.view.chat_draft.clear();
                reader.view.chat_ref_ann_id = None;
                reader.view.chat_ref_page = None;
            }
            if !self.lan.online.contains(&group) || self.lan.send(&group, &packet).is_err() {
                self.set_notice(NoticeKind::Info, "已保存到本机队列，等待重连同步。");
            }
        }
        if action.page_changed.is_some() {
            self.report_reading(&group);
        }
        if !action.invite_members.is_empty() {
            if !self.lan.online.contains(&group) {
                return Err("重新连接后才能邀请共读。".into());
            }
            self.lan.send(
                &group,
                &WsMessage::RoomInvite {
                    from_user_id: me.user_id.clone(),
                    from_user_name: me.user_name.clone(),
                    target_user_ids: action.invite_members,
                    group_id: group.clone(),
                    paper_id: room.clone(),
                    paper_title: title,
                },
            )?;
            self.set_notice(NoticeKind::Success, "已发送共读邀请。");
        }
        if let Some(page_index) = action
            .broadcast_follow_page
            .filter(|_| self.lan.online.contains(&group))
        {
            self.lan.send(
                &group,
                &WsMessage::FollowPage {
                    room_id: room,
                    from_user_id: me.user_id,
                    from_user_name: me.user_name,
                    page_index,
                },
            )?;
        }
        if action.close_reader {
            self.leave_reader();
        }
        Ok(())
    }
}
