//! State actions for composer attachments: off-UI-thread preparation, sequential uploads,
//! draft/attachment preservation, and follow-on-dispatch.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use rune::{ClipboardContent, Tx};

use super::State;
use crate::model::composer_attachments::{
    AttachmentKind, ComposerAttachment, MAX_ATTACHMENTS, UploadPhase, add_pasted_image, add_paths,
    build_message_content, is_accepted_image_ext, too_many_reason,
};
use crate::model::composer_prepare::{PrepareCommand, PrepareEvent};
use crate::model::create::DRAFT_KEY_PREFIX;
use crate::model::uploads::{UploadBytes, UploadCommand, UploadEvent};
use crate::ui::state::{HeldFiles, Role};

/// What the message box in front does with files, as the web's `Composer.tsx` and the places
/// `SessionPane.tsx` puts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileIntake {
    /// Takes new files: `+`, its menu, drop and paste.
    Open,
    /// The box is disabled (no connection yet or any more, hand off). Nothing new can be started,
    /// but what a picker opened before brings back stays with the box, as in the web app.
    Locked,
    /// The draft's session is being made and its first message holds the files it had.
    Creating,
    /// No message box at all: nothing is open, a private chat, or a subagent.
    NoBox,
}

/// Pending send waiting for all attachments in a chat to finish uploading.
#[derive(Clone, Debug)]
pub struct PendingSend {
    pub text: String,
    pub attachment_ids: Vec<String>,
    pub follow: bool,
}

impl State {
    pub fn connect_prepare(&mut self, tx: Sender<PrepareCommand>) {
        self.prepare_tx = Some(tx);
    }

    pub fn stop_prepare(&mut self) {
        if let Some(tx) = self.prepare_tx.take() {
            let _ = tx.send(PrepareCommand::Stop);
        }
    }

    pub fn connect_uploads(&mut self, tx: Sender<UploadCommand>) {
        self.upload_tx = Some(tx);
    }

    pub fn stop_uploads(&mut self) {
        if let Some(tx) = self.upload_tx.take() {
            let _ = tx.send(UploadCommand::Stop);
        }
    }

    /// The one answer to "may files be attached now?".
    pub fn can_attach(&self) -> bool {
        self.file_intake() == FileIntake::Open
    }

    fn file_intake(&self) -> FileIntake {
        if let Some(target) = self.new_session_target() {
            return if self.new_sessions.pending.contains_key(&target.key()) {
                FileIntake::Creating
            } else if self.lost {
                FileIntake::Locked
            } else {
                FileIntake::Open
            };
        }
        let Some(id) = self.chat_id() else {
            return FileIntake::NoBox;
        };
        let role = self.session_role(&id);
        if self.session_private(&id) || role == Some(Role::Child) {
            FileIntake::NoBox
        } else if role.is_none() || self.lost || self.session_locked(&id) {
            FileIntake::Locked
        } else {
            FileIntake::Open
        }
    }

    pub fn attachments_of(&self, session_id: &str) -> &[ComposerAttachment] {
        self.attachments
            .get(session_id)
            .map_or(&[], |a| a.items.as_slice())
    }

    pub fn has_pending_send(&self, session_id: &str) -> bool {
        self.pending_send.contains_key(session_id)
    }

    pub fn has_preparing_attachments(&self, session_id: &str) -> bool {
        self.attachments_of(session_id)
            .iter()
            .any(|a| a.phase == UploadPhase::Preparing)
    }

    pub fn attach_paths(&mut self, paths: &[PathBuf]) {
        self.composer_dragging = false;
        let Some(session_id) = self.attach_key() else {
            return;
        };
        if !self.can_attach() || paths.is_empty() {
            return;
        }
        let Some(prep_tx) = self.prepare_tx.clone() else {
            let entry = self.attachments.entry(session_id).or_default();
            let res = add_paths(&entry.items, paths);
            entry.items = res.attachments;
            entry.errors = res.errors;
            return;
        };
        let entry = self.attachments.entry(session_id.clone()).or_default();
        let mut skipped = 0usize;
        for path in paths {
            if entry.items.len() >= MAX_ATTACHMENTS {
                skipped += 1;
                continue;
            }
            let id = uuid::Uuid::new_v4().to_string();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_owned();
            entry.items.push(ComposerAttachment {
                id: id.clone(),
                name,
                size: 0,
                kind: AttachmentKind::Preparing,
                phase: UploadPhase::Preparing,
                progress: 0.0,
                stored: None,
                upload_id: None,
            });
            let _ = prep_tx.send(PrepareCommand::Path {
                session_id: session_id.clone(),
                attachment_id: id,
                path: path.clone(),
            });
        }
        if skipped > 0 {
            entry.errors.push(too_many_reason(skipped));
        }
    }

    /// Attaches the [`rune::FileHandle`]s a picker brought (desktop paths or Android SAF URIs),
    /// also when the box was locked while the picker was open.
    pub fn attach_handles(&mut self, handles: &[rune::FileHandle]) {
        self.composer_dragging = false;
        let Some(session_id) = self.attach_key() else {
            return;
        };
        if handles.is_empty() || self.combine.job(&session_id).is_some() {
            return;
        }
        match self.file_intake() {
            FileIntake::Open | FileIntake::Locked => {}
            FileIntake::Creating => {
                self.record_attachment_error(
                    "Files were not attached: the session is being created.".to_owned(),
                );
                return;
            }
            FileIntake::NoBox => return,
        }
        let Some(prep_tx) = self.prepare_tx.clone() else {
            let entry = self.attachments.entry(session_id).or_default();
            let mut skipped = 0usize;
            for handle in handles {
                if entry.items.len() >= MAX_ATTACHMENTS {
                    skipped += 1;
                    continue;
                }
                let id = uuid::Uuid::new_v4().to_string();
                match crate::model::composer_prepare::prepare_handle(id, handle) {
                    Ok(att) => entry.items.push(att),
                    Err(err) => {
                        if !entry.errors.contains(&err) {
                            entry.errors.push(err);
                        }
                    }
                }
            }
            if skipped > 0 {
                entry.errors.push(too_many_reason(skipped));
            }
            return;
        };
        let entry = self.attachments.entry(session_id.clone()).or_default();
        let mut skipped = 0usize;
        for handle in handles {
            if entry.items.len() >= MAX_ATTACHMENTS {
                skipped += 1;
                continue;
            }
            let id = uuid::Uuid::new_v4().to_string();
            let raw_name = handle.name().trim();
            let name = if raw_name.is_empty() {
                "file".to_owned()
            } else {
                raw_name.to_owned()
            };
            entry.items.push(ComposerAttachment {
                id: id.clone(),
                name,
                size: handle.size().unwrap_or(0),
                kind: AttachmentKind::Preparing,
                phase: UploadPhase::Preparing,
                progress: 0.0,
                stored: None,
                upload_id: None,
            });
            let _ = prep_tx.send(PrepareCommand::Handle {
                session_id: session_id.clone(),
                attachment_id: id,
                handle: handle.clone(),
            });
        }
        if skipped > 0 {
            entry.errors.push(too_many_reason(skipped));
        }
    }

    /// Shows an error in the active chat's composer attachment error banner.
    pub fn record_attachment_error(&mut self, error: String) {
        let Some(session_id) = self.attach_key() else {
            return;
        };
        let entry = self.attachments.entry(session_id).or_default();
        if !entry.errors.contains(&error) {
            entry.errors.push(error);
        }
    }

    pub fn attach_pasted_image(&mut self, png_bytes: Vec<u8>, dims: [u32; 2]) {
        let Some(session_id) = self.attach_key() else {
            return;
        };
        if !self.can_attach() {
            return;
        }
        let Some(prep_tx) = self.prepare_tx.clone() else {
            let entry = self.attachments.entry(session_id).or_default();
            let res = add_pasted_image(&entry.items, png_bytes, dims);
            entry.items = res.attachments;
            entry.errors = res.errors;
            return;
        };
        let entry = self.attachments.entry(session_id.clone()).or_default();
        if entry.items.len() >= MAX_ATTACHMENTS {
            entry.errors.push(too_many_reason(1));
            return;
        }
        let id = uuid::Uuid::new_v4().to_string();
        entry.items.push(ComposerAttachment {
            id: id.clone(),
            name: "pasted-image.png".to_owned(),
            size: png_bytes.len() as u64,
            kind: AttachmentKind::Preparing,
            phase: UploadPhase::Preparing,
            progress: 0.0,
            stored: None,
            upload_id: None,
        });
        let _ = prep_tx.send(PrepareCommand::PastedImage {
            session_id,
            attachment_id: id,
            png_bytes,
            dims,
        });
    }

    pub fn apply_prepare(&mut self, event: PrepareEvent) {
        match event {
            PrepareEvent::Ready {
                session_id,
                attachment_id,
                attachment,
            } => {
                if let Some(entry) = self.attachments.get_mut(&session_id)
                    && let Some(slot) = entry.items.iter_mut().find(|a| a.id == attachment_id)
                {
                    *slot = *attachment;
                }
            }
            PrepareEvent::Failed {
                session_id,
                attachment_id,
                error,
            } => {
                if let Some(entry) = self.attachments.get_mut(&session_id) {
                    if let Some(pos) = entry.items.iter().position(|a| a.id == attachment_id) {
                        entry.items.remove(pos);
                        if !entry.errors.contains(&error) {
                            entry.errors.push(error);
                        }
                    }
                    if entry.items.is_empty() && entry.errors.is_empty() {
                        self.attachments.remove(&session_id);
                    }
                }
            }
        }
    }

    /// Handles clipboard paste in the composer field; returns `true` when attachments were taken.
    pub fn paste_attachments(&mut self, content: &ClipboardContent, _tx: &mut Tx) -> bool {
        if !self.can_attach() {
            return false;
        }
        let files = content.files();
        if !files.is_empty() {
            // Word/Excel puts an image beside text; if all files are images and text has more
            // than just filenames, let the default text paste run.
            let all_images = files.iter().all(|p| is_accepted_image_ext(p));
            let text = content.text().trim();
            if all_images && !text.is_empty() {
                let names: HashSet<&str> = files
                    .iter()
                    .filter_map(|p| p.file_name().and_then(|n| n.to_str()))
                    .collect();
                let only_names = text.lines().all(|line| {
                    let base = Path::new(line.trim())
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("");
                    names.contains(base)
                });
                if !only_names {
                    return false;
                }
            }
            self.attach_paths(files);
            return true;
        }
        if let Some(img) = content.image() {
            if !content.text().trim().is_empty() {
                return false;
            }
            let (w, h) = img.size();
            self.attach_pasted_image(img.png().to_vec(), [w, h]);
            return true;
        }
        false
    }

    pub fn remove_attachment(&mut self, id: &str) {
        let Some(session_id) = self.attach_key() else {
            return;
        };
        if self.new_sessions.pending.contains_key(&session_id) {
            return;
        }
        let Some(entry) = self.attachments.get_mut(&session_id) else {
            return;
        };
        if let Some(pos) = entry.items.iter().position(|a| a.id == id) {
            let removed = entry.items.remove(pos);
            self.composer_thumbs.evict(&removed.id);
            // A draft's files were never sent anywhere.
            let draft = session_id.starts_with(DRAFT_KEY_PREFIX);
            if let Some(tx) = self.upload_tx.as_ref().filter(|_| !draft) {
                let _ = tx.send(UploadCommand::Cancel {
                    session_id: session_id.clone(),
                    attachment_id: removed.id,
                    upload_id: removed.upload_id,
                });
            }
            if let Some(pending) = self.pending_send.get(&session_id)
                && pending.attachment_ids.iter().any(|aid| aid == id)
            {
                self.pending_send.remove(&session_id);
            }
        }
        entry.errors.clear();
    }

    pub fn retry_attachment(&mut self, id: &str) {
        let Some(session_id) = self.chat_id() else {
            return;
        };
        if self.session_locked(&session_id) {
            return;
        }
        let Some(entry) = self.attachments.get_mut(&session_id) else {
            return;
        };
        let Some(att) = entry.items.iter_mut().find(|a| a.id == id) else {
            return;
        };
        if att.phase == UploadPhase::Preparing {
            return;
        }
        let Some(tx) = &self.upload_tx else {
            let err = "No daemon connection".to_owned();
            att.phase = UploadPhase::Failed(err.clone());
            entry.errors.clear();
            entry.errors.push(err);
            return;
        };
        att.phase = UploadPhase::Uploading;
        att.progress = 0.0;
        att.upload_id = None;
        let cmd = UploadCommand::Start {
            session_id,
            attachment_id: att.id.clone(),
            name: att.name.clone(),
            source: UploadBytes::from_attachment(att),
        };
        entry.errors.clear();
        let _ = tx.send(cmd);
    }

    pub fn dismiss_attachment_errors(&mut self) {
        if let Some(session_id) = self.attach_key()
            && let Some(entry) = self.attachments.get_mut(&session_id)
        {
            entry.errors.clear();
        }
    }

    pub(crate) fn start_send_with_attachments(&mut self, session_id: &str, text: String) {
        if self.session_locked(session_id)
            || self.pending_send.contains_key(session_id)
            || self.has_preparing_attachments(session_id)
        {
            return;
        }
        let Some(entry) = self.attachments.get_mut(session_id) else {
            return;
        };
        let attachment_ids: Vec<String> = entry.items.iter().map(|a| a.id.clone()).collect();
        if attachment_ids.is_empty() {
            return;
        }
        entry.errors.clear();
        self.pending_send.insert(
            session_id.to_owned(),
            PendingSend {
                text,
                attachment_ids,
                follow: false,
            },
        );
        self.drive_pending_send(session_id, None);
    }

    pub(in crate::ui) fn stop_locked_upload(&mut self, session_id: &str) {
        let Some(pending) = self.pending_send.remove(session_id) else {
            return;
        };
        use crate::ui::send::LOCKED_SEND;
        let entry = self.attachments.entry(session_id.to_owned()).or_default();
        if !entry.errors.iter().any(|error| error == LOCKED_SEND) {
            entry.errors.push(LOCKED_SEND.into());
        }
        let current = if self.chat_id().as_deref() == Some(session_id) {
            &self.draft.text
        } else {
            self.drafts.get(session_id).map_or("", String::as_str)
        };
        if !pending.text.is_empty() && current.trim() != pending.text {
            let text = if current.is_empty() {
                pending.text
            } else {
                format!("{}\n{current}", pending.text)
            };
            if self.chat_id().as_deref() == Some(session_id) {
                self.draft = rune::TextEdit::new(text);
            } else {
                self.drafts.insert(session_id.to_owned(), text);
            }
        }
        self.save();
    }

    fn drive_pending_send(&mut self, session_id: &str, tx: Option<&mut Tx>) {
        if self.session_locked(session_id) {
            self.stop_locked_upload(session_id);
            return;
        }
        let Some(pending) = self.pending_send.get(session_id).cloned() else {
            return;
        };
        let Some(entry) = self.attachments.get_mut(session_id) else {
            self.pending_send.remove(session_id);
            return;
        };

        // Upload sequentially: start only the first non-stored attachment and wait.
        for aid in &pending.attachment_ids {
            let Some(att) = entry.items.iter_mut().find(|a| &a.id == aid) else {
                self.pending_send.remove(session_id);
                return;
            };
            if att
                .stored
                .as_ref()
                .is_some_and(|s| s.session_id == session_id)
            {
                continue;
            }
            if matches!(att.phase, UploadPhase::Uploading | UploadPhase::Preparing) {
                return;
            }
            att.phase = UploadPhase::Uploading;
            att.progress = 0.0;
            att.upload_id = None;
            let cmd = UploadCommand::Start {
                session_id: session_id.to_owned(),
                attachment_id: att.id.clone(),
                name: att.name.clone(),
                source: UploadBytes::from_attachment(att),
            };
            if let Some(up_tx) = &self.upload_tx {
                let _ = up_tx.send(cmd);
            } else {
                let err = "No daemon connection".to_owned();
                att.phase = UploadPhase::Failed(err.clone());
                if !entry.errors.contains(&err) {
                    entry.errors.push(err);
                }
                self.pending_send.remove(session_id);
            }
            return;
        }

        let mut lines = Vec::new();
        for aid in &pending.attachment_ids {
            if let Some(att) = entry.items.iter().find(|a| &a.id == aid)
                && let Some(stored) = &att.stored
            {
                lines.extend(stored.lines.iter().cloned());
            }
        }
        let sent_ids: HashSet<&str> = pending.attachment_ids.iter().map(String::as_str).collect();
        let (sent, left) = std::mem::take(&mut entry.items)
            .into_iter()
            .partition(|a| sent_ids.contains(a.id.as_str()));
        entry.items = left;
        if entry.items.is_empty() && entry.errors.is_empty() {
            self.attachments.remove(session_id);
        }

        let content = build_message_content(&pending.text, &lines);
        self.pending_send.remove(session_id);
        let steer = self.running(session_id);
        let message_id = self.dispatch_message(session_id, content, &pending.text, steer);
        // Kept while a question may still give them back to the box.
        if self.previewing.contains_key(&message_id) {
            let held = HeldFiles {
                session_id: session_id.to_owned(),
                text: pending.text.clone(),
                items: sent,
            };
            self.held_files.insert(message_id, held);
        } else {
            for aid in &pending.attachment_ids {
                self.composer_thumbs.evict(aid);
            }
        }
        if pending.follow
            && let Some(tx) = tx
            && self.chat_id().as_deref() == Some(session_id)
            && self.chats.get(session_id).is_none_or(|c| c.at_bottom)
        {
            self.follow(tx);
        }
    }

    pub fn apply_upload(&mut self, event: UploadEvent) {
        self.apply_upload_with_tx(event, None);
    }

    pub fn apply_upload_with_tx(&mut self, event: UploadEvent, tx: Option<&mut Tx>) {
        match event {
            UploadEvent::Started {
                session_id,
                attachment_id,
                upload_id,
            } => {
                if let Some(entry) = self.attachments.get_mut(&session_id)
                    && let Some(att) = entry.items.iter_mut().find(|a| a.id == attachment_id)
                {
                    att.upload_id = Some(upload_id);
                }
            }
            UploadEvent::Progress {
                session_id,
                attachment_id,
                progress,
            } => {
                if let Some(entry) = self.attachments.get_mut(&session_id)
                    && let Some(att) = entry.items.iter_mut().find(|a| a.id == attachment_id)
                {
                    att.progress = progress;
                }
            }
            UploadEvent::Done {
                session_id,
                attachment_id,
                stored,
            } => {
                if let Some(entry) = self.attachments.get_mut(&session_id)
                    && let Some(att) = entry.items.iter_mut().find(|a| a.id == attachment_id)
                {
                    att.phase = UploadPhase::Done;
                    att.progress = 1.0;
                    att.stored = Some(stored);
                }
                self.drive_pending_send(&session_id, tx);
            }
            UploadEvent::Failed {
                session_id,
                attachment_id,
                error,
            } => {
                if let Some(entry) = self.attachments.get_mut(&session_id) {
                    if let Some(att) = entry.items.iter_mut().find(|a| a.id == attachment_id) {
                        att.phase = UploadPhase::Failed(error.clone());
                    }
                    if !entry.errors.contains(&error) {
                        entry.errors.push(error);
                    }
                }
                self.pending_send.remove(&session_id);
            }
        }
    }
}
