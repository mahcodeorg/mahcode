//! Photos and documents from the linked owner.
//!
//! Intake stores only Telegram's file id (albums collect into one message).
//! Delivery downloads into the session's attachment directory, where uploads
//! from the app live (and are removed with the session), and hands the paths
//! to the session in the message text, as the app does. A personal bot also
//! gets the file in its own folder ([`crate::received`]), which is all a
//! locked one can open; a picture stays an attachment too, so it is shown and
//! seen as before. Nothing is opened, run or unpacked, and a name from
//! Telegram is never more than the last part of a path.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::api::{Message, VoiceNote};
use super::chat_store::{Inbound, Target};
use super::inbound::{Action, say};
use super::{Shared, TelegramHandle, Timing};
use crate::db::Database;
pub(super) use crate::received::safe_name;
use crate::received::{self, Kept, image_of, not_a_picture, own_folder};
use crate::routes::AppState;

/// The Bot API serves downloads up to 20 MB.
pub(super) const MAX_DOWNLOAD: u64 = 20 * 1024 * 1024;
/// Files in one message.
pub(super) const MAX_FILES: usize = 8;
const REFUSED_ALBUMS: usize = 20;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct FileRef {
    pub file_id: String,
    /// Sanitised original name.
    pub name: String,
    /// Names the stored file, so a repeated download replaces it.
    pub id: Uuid,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Album {
    pub group: String,
    /// Unix milliseconds after which no more messages are expected.
    pub ready_at: i64,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

enum Content<'a> {
    Text(&'a str),
    Voice(&'a VoiceNote),
    File(FileRef),
    Refused(String),
}

fn content(message: &Message) -> Content<'_> {
    let unsupported = |what: &str| {
        Content::Refused(format!(
            "{what} not supported here yet. Please send text, a photo or a file."
        ))
    };
    if let Some(text) = message.text.as_deref() {
        return Content::Text(text);
    }
    if let Some(note) = &message.voice {
        return Content::Voice(note);
    }
    for (present, what) in [
        (message.video_note.is_some(), "Video notes are"),
        (message.audio.is_some(), "Audio files are"),
        (message.video.is_some(), "Videos are"),
        (message.animation.is_some(), "GIF animations are"),
        (message.sticker.is_some(), "Stickers are"),
        (message.location.is_some(), "Locations are"),
        (message.contact.is_some(), "Contacts are"),
    ] {
        if present {
            return unsupported(what);
        }
    }
    let photo = message.photo.as_ref().and_then(|sizes| sizes.last());
    let Some(file) = photo.or(message.document.as_ref()) else {
        return unsupported("This kind of message is");
    };
    let name = match (&file.file_name, photo) {
        (Some(name), None) => safe_name(name),
        (_, Some(_)) => "photo.jpg".into(),
        _ => "file".into(),
    };
    if file.file_size.is_some_and(|size| size > MAX_DOWNLOAD) {
        return Content::Refused(format!(
            "{name} is larger than 20 MB, the most a bot can download, so it was not sent."
        ));
    }
    Content::File(FileRef {
        file_id: file.file_id.clone(),
        name,
        id: Uuid::new_v4(),
    })
}

impl Shared {
    /// Say something about an album once, not once per file.
    fn once_per_album(&mut self, message: &Message, text: String) -> Vec<Action> {
        if let Some(group) = &message.media_group_id {
            if self.refused_albums.contains(group) {
                return Vec::new();
            }
            self.refused_albums.push_back(group.clone());
            if self.refused_albums.len() > REFUSED_ALBUMS {
                self.refused_albums.pop_front();
            }
        }
        say(message.chat.id, text)
    }

    /// Add a further message of an album to the one being collected.
    fn join_album(
        &mut self,
        message: &Message,
        file: FileRef,
        timing: Timing,
    ) -> Option<Vec<Action>> {
        let group = message.media_group_id.as_deref()?;
        let chat_id = message.chat.id;
        let held =
            self.chat.inbox.iter_mut().find(|m| {
                m.chat_id == chat_id && m.album.as_ref().is_some_and(|a| a.group == group)
            })?;
        if let Some(album) = &mut held.album {
            album.ready_at = now_ms() + timing.album_wait.as_millis() as i64;
        }
        let full = held.files.len() >= MAX_FILES;
        if !full {
            held.files.push(file);
            if let Some(caption) = message.caption.as_deref().filter(|c| !c.is_empty()) {
                if !held.content.is_empty() {
                    held.content.push('\n');
                }
                held.content.push_str(caption);
            }
        }
        let state = self.chat.chats.entry(chat_id).or_default();
        state.last_user_message_id = state.last_user_message_id.max(message.message_id);
        Some(if full {
            self.once_per_album(
                message,
                format!("Only {MAX_FILES} files fit in one message; the others were not sent."),
            )
        } else {
            Vec::new()
        })
    }

    /// Anything the owner sends that is not a button press.
    pub(super) fn on_message(
        &mut self,
        db: &Database,
        timing: Timing,
        message: &Message,
    ) -> Vec<Action> {
        let file = match content(message) {
            Content::Text(text) => return self.route(db, timing, message, text, false),
            Content::Voice(note) => return self.on_voice(db, timing, message, note),
            Content::Refused(why) => return self.once_per_album(message, why),
            Content::File(file) => file,
        };
        if let Some(actions) = self.join_album(message, file.clone(), timing) {
            return actions;
        }
        if let Some(group) = &message.media_group_id
            && self.refused_albums.contains(group)
        {
            return Vec::new();
        }
        let before = self.chat.inbox.len();
        let caption = message.caption.as_deref().unwrap_or_default();
        let actions = self.route(db, timing, message, caption, true);
        if self.chat.inbox.len() > before
            && let Some(held) = self.chat.inbox.last_mut()
        {
            held.files.push(file);
            held.album = message.media_group_id.clone().map(|group| Album {
                group,
                ready_at: now_ms() + timing.album_wait.as_millis() as i64,
            });
        } else if let Some(group) = &message.media_group_id {
            // The first one was answered with why nothing was sent.
            self.refused_albums.push_back(group.clone());
        }
        actions
    }
}

/// A file written for one message, to take back if it is not delivered.
pub(super) enum Saved {
    Attachment(PathBuf),
    InFolder(Kept),
}

pub(super) async fn remove(saved: &[Saved]) {
    for file in saved {
        match file {
            Saved::Attachment(path) => {
                let _ = tokio::fs::remove_file(path).await;
            }
            Saved::InFolder(kept) => received::remove(kept),
        }
    }
}

async fn save(dir: &Path, file: &FileRef, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let name = match image_of(bytes) {
        Some(ext) => format!("{}.{ext}", file.id),
        None => not_a_picture(format!("{}-{}", file.id, file.name)),
    };
    tokio::fs::create_dir_all(dir).await?;
    let path = std::path::absolute(dir.join(name))?;
    tokio::fs::write(&path, bytes).await?;
    Ok(path)
}

/// What one received file adds to the message, and what it wrote.
struct Placed {
    lines: Vec<String>,
    saved: Vec<Saved>,
    /// Why a personal bot's folder did not get it.
    unkept: Option<String>,
}

/// Store a received file. `folder` is a personal bot's own.
async fn place(
    dir: &Path,
    folder: Option<&Path>,
    file: &FileRef,
    bytes: &[u8],
) -> std::io::Result<Placed> {
    let image = image_of(bytes);
    let kept = folder.map(|folder| {
        let name = match image {
            Some(ext) => {
                let stem = file.name.rsplit_once('.').map_or(&*file.name, |(s, _)| s);
                format!("{stem}.{ext}")
            }
            None => not_a_picture(file.name.clone()),
        };
        received::keep(folder, received::TELEGRAM_DIR, &name, bytes)
    });
    let (kept, unkept) = match kept {
        Some(Ok(kept)) => (Some(kept), None),
        Some(Err(why)) => (None, Some(why)),
        None => (None, None),
    };
    let head = |place: &str| {
        let head = received::head("File from Telegram", &file.name, bytes.len() as u64, place);
        format!("[{head}]")
    };
    let failed = received::not_kept_note;
    let (mut lines, mut saved) = (Vec::new(), Vec::new());
    if image.is_some() {
        let path = save(dir, file, bytes).await?;
        lines.push(path.display().to_string());
        if let Some(kept) = &kept {
            lines.push(received::picture_note(kept));
        }
        lines.extend(unkept.as_deref().map(failed));
        saved.push(Saved::Attachment(path));
    } else if let Some(kept) = &kept {
        lines.push(head("saved in your folder at the path below"));
        lines.push(kept.relative());
    } else {
        let path = save(dir, file, bytes).await?;
        lines.extend(unkept.as_deref().map(failed));
        lines.push(head("saved at the path below"));
        lines.push(path.display().to_string());
        saved.push(Saved::Attachment(path));
    }
    saved.extend(kept.map(Saved::InFolder));
    Ok(Placed { lines, saved, unkept })
}

impl TelegramHandle {
    /// Wait for the rest of an album; then nothing more joins it.
    async fn collect(&self, message: &Inbound) -> Option<Inbound> {
        loop {
            let wait = {
                let mut shared = self.lock();
                let held = shared
                    .chat
                    .inbox
                    .iter_mut()
                    .find(|m| m.message_id == message.message_id)?;
                let wait = held.album.as_ref().map_or(0, |a| a.ready_at - now_ms());
                if wait <= 0 {
                    held.album = None;
                    let sealed = held.clone();
                    shared.save_chat_logged();
                    return Some(sealed);
                }
                wait
            };
            tokio::time::sleep(Duration::from_millis(wait as u64)).await;
        }
    }

    /// The message to deliver (its text complete), the files saved for it and,
    /// for a voice message just transcribed, the words. `None` when there is
    /// nothing left to deliver (and the user has been told). `epoch` is the
    /// session's turn epoch from when delivery began.
    pub(super) async fn gather(
        &self,
        state: &AppState,
        message: &Inbound,
        target: &Target,
        epoch: u64,
    ) -> Option<(Inbound, Vec<Saved>, Option<String>)> {
        let mut message = self.collect(message).await?;
        let mut heard = None;
        if message.voice.as_ref().is_some_and(|v| !v.heard) {
            let (updated, transcript) = self.hear(message).await?;
            message = updated;
            heard = Some(transcript);
        }
        let dir = state.transcript_mgr.attachments_dir(&target.session_id);
        let folder = own_folder(&state.db, &target.bot_id);
        let mut saved = Vec::new();
        let mut lines = Vec::new();
        let mut failed = Vec::new();
        let mut unkept = Vec::new();
        for file in &message.files {
            let api = self.api()?;
            let result = match api.download(&file.file_id, MAX_DOWNLOAD).await {
                Ok(bytes) => place(&dir, folder.as_deref(), file, &bytes)
                    .await
                    .map_err(|error| error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            match result {
                Ok(placed) => {
                    lines.extend(placed.lines);
                    saved.extend(placed.saved);
                    if let Some(why) = placed.unkept {
                        tracing::warn!(%why, "telegram: could not keep a file in a bot's folder");
                        unkept.push(format!("{} ({why})", file.name));
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "telegram: could not save an incoming file");
                    failed.push(file.name.clone());
                }
            }
        }
        if state.db.turn_epoch(target.session_id) != epoch {
            remove(&saved).await;
            self.drop_inbound(&[message.message_id]);
            self.notice(
                &target.bot_id,
                message.chat_id,
                "The chat was stopped before your message ran, so it was not delivered.",
            )
            .await;
            return None;
        }
        if message.files.is_empty() {
            return Some((message, saved, heard));
        }
        if !failed.is_empty() {
            let what = failed.join(", ");
            let end = if saved.is_empty() {
                "Your message was not delivered; please send it again."
            } else {
                "The rest was delivered."
            };
            self.say(
                message.chat_id,
                &format!("I could not download {what}. {end}"),
                &[],
            )
            .await;
            if saved.is_empty() {
                self.drop_inbound(&[message.message_id]);
                return None;
            }
        }
        if !unkept.is_empty() {
            let what = unkept.join(", ");
            self.say(
                message.chat_id,
                &format!("I could not save {what} in my folder, so I may not be able to open it."),
                &[],
            )
            .await;
        }
        let mut content = message.content.clone();
        if !content.is_empty() {
            content.push_str("\n\n");
        }
        content.push_str(&lines.join("\n"));
        Some((Inbound { content, ..message }, saved, heard))
    }
}
