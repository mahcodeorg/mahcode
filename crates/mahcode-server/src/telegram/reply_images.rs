//! A bot's answer with images: each goes as a photo between the text around it.
//!
//! Local files pass the same checks, and in `ask` mode the same approval, as
//! `send_telegram` files. An `https` image is fetched by Telegram, never by
//! the daemon. The answer is forgotten before it is sent (see [`super::answers`]),
//! so a restart never repeats a part that arrived.

use std::time::Duration;

use sha2::{Digest, Sha256};

use super::api::{ApiError, TelegramApi};
use super::chat_store::ToolImage;
use super::files_out::{self, Outgoing};
use super::format::{self, escape, images::Block, images::Image, utf16_len};
use super::outbound::{MAX_WAIT_SECS, RETRIES, send_one};
use super::prompts::header;
use super::{Problem, TelegramHandle};
use crate::db_bots::BotRecord;
use crate::personal::BotKind;
use crate::routes::AppState;
use crate::routes_attachments::sniff_image;

const MAX_IMAGES: usize = 10;
/// Telegram's limit for a caption.
const CAPTION_LIMIT: usize = 1024;
const FAILED: &str = "image could not be sent";
/// Tool images remembered.
const TOOL_IMAGES: usize = 200;

/// The bot's emoji and name; none where the chat has only one bot.
type Names<'a> = Option<(&'a str, &'a str)>;

/// One thing of the answer, ready to send.
enum Item {
    Text(format::Part),
    Image(Picture),
    /// An image that cannot be sent, with its alt text.
    Missing(String),
}

struct Picture {
    source: Source,
    alt: String,
}

enum Source {
    File(Outgoing),
    /// An `https` address Telegram fetches itself.
    Url(String),
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// `%20` and friends, as Markdown paths often carry them.
fn percent_decoded(raw: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(raw.len());
    let mut rest = raw.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let escaped = (first == b'%')
            .then(|| tail.get(..2))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match escaped {
            Some(byte) => {
                bytes.push(byte);
                rest = &tail[2..];
            }
            None => {
                bytes.push(first);
                rest = tail;
            }
        }
    }
    String::from_utf8(bytes).ok().filter(|d| d != raw)
}

/// `alt` cut to what fits `limit` UTF-16 units.
fn clip(alt: &str, limit: usize) -> String {
    if utf16_len(alt) <= limit {
        return alt.to_string();
    }
    let mut used = 1;
    let mut out: String = alt
        .chars()
        .take_while(|c| {
            used += c.len_utf16();
            used <= limit
        })
        .collect();
    out.push('…');
    out
}

/// Whether a word of an alt text may name a local file.
fn pathlike(word: &str) -> bool {
    word.starts_with(['/', '~', '.']) && word.contains('/')
        || word.contains('\\')
        || word.matches('/').count() > 1
        || word.contains('/') && word.contains('.')
}

/// The note standing in for an image. It never names a local path.
fn note(names: Names<'_>, alt: &str) -> format::Part {
    let alt: Vec<&str> = alt.split_whitespace().filter(|w| !pathlike(w)).collect();
    let text = if alt.is_empty() {
        "Image could not be sent.".to_string()
    } else {
        format!("{}: {FAILED}", clip(&alt.join(" "), 200))
    };
    plain_part(names, &text)
}

/// `text` under the bot's heading, if it has one.
fn plain_part(names: Names<'_>, text: &str) -> format::Part {
    let html = names.map(|(e, n)| header(e, n)).unwrap_or_default();
    let plain = names.map(|(e, n)| format!("{e} {n}\n")).unwrap_or_default();
    format::Part {
        html: format!("{html}{}", escape(text)),
        plain: format!("{plain}{text}"),
    }
}

fn caption(names: Names<'_>, alt: &str) -> String {
    let heading = names.map(|(e, n)| header(e, n)).unwrap_or_default();
    let room = CAPTION_LIMIT.saturating_sub(utf16_len(&heading));
    let caption = format!("{heading}{}", escape(&clip(alt.trim(), room)));
    caption.trim_end().to_string()
}

/// Upload or hand over one picture.
async fn send_picture(
    api: &TelegramApi,
    chat_id: i64,
    source: &Source,
    caption: &str,
) -> Result<i64, ApiError> {
    // Telegram animates a GIF only as a document.
    let mut photo = match source {
        Source::File(file) => file.photo,
        Source::Url(url) => !url
            .split(['?', '#'])
            .next()
            .is_some_and(|path| path.to_ascii_lowercase().ends_with(".gif")),
    };
    let mut waits = 0;
    loop {
        let sent = match source {
            Source::File(file) => {
                api.send_file(chat_id, photo, &file.name, &file.bytes, caption)
                    .await
            }
            Source::Url(url) => api.send_url(chat_id, photo, url, caption).await,
        };
        match sent {
            Err(ApiError::RateLimited(secs)) if waits < RETRIES && secs <= MAX_WAIT_SECS => {
                waits += 1;
                tokio::time::sleep(Duration::from_secs(secs)).await;
            }
            // Telegram refuses some images as photos (size, shape).
            Err(ApiError::Failed(why)) if photo && why.contains("error 400") => photo = false,
            other => return other,
        }
    }
}

impl TelegramHandle {
    /// Send the answer of the turn that began at `since` (unix milliseconds).
    pub(super) async fn reply(
        &self,
        state: &AppState,
        bot_id: &str,
        chat_id: i64,
        markdown: &str,
        since: i64,
    ) {
        let Ok(Some(bot)) = state.db.get_bot(bot_id) else {
            return;
        };
        let Ok(heading) = self.heading(&state.db, &bot) else {
            return;
        };
        let names = heading.as_ref().map(|(e, n)| (e.as_str(), n.as_str()));
        let Some(blocks) = format::images::blocks(names, markdown) else {
            // No image: exactly as any other message.
            self.notice(bot_id, chat_id, markdown).await;
            return;
        };
        let items = self
            .prepare(state, &bot, chat_id, blocks, names, since)
            .await;
        let local =
            |item: &Item| matches!(item, Item::Image(p) if matches!(p.source, Source::File(_)));
        // Personal bots have no permission prompts: their switches decided.
        let asked_from = (bot.kind == BotKind::Project)
            .then(|| items.iter().position(local))
            .flatten();
        let mut items = items;
        let Some(at) = asked_from else {
            self.send_items(&bot, chat_id, items, names).await;
            return;
        };
        // What comes before the first local image needs no approval.
        let rest = items.split_off(at);
        self.send_items(&bot, chat_id, items, names).await;
        // An approval may take minutes and is itself relayed by the watcher
        // that called this, which must not wait for it.
        let (handle, state) = (self.clone(), state.clone());
        let session = bot.session_id.0;
        self.lock().approving.push(session);
        tokio::spawn(async move {
            let rest = handle.approved(&state, &bot, rest).await;
            handle.approval_over(session);
            let names = heading.as_ref().map(|(e, n)| (e.as_str(), n.as_str()));
            handle.send_items(&bot, chat_id, rest, names).await;
        });
    }

    fn approval_over(&self, session: uuid::Uuid) {
        let mut shared = self.lock();
        if let Some(at) = shared.approving.iter().position(|s| *s == session) {
            shared.approving.remove(at);
        }
    }

    /// Check and read the images of the answer.
    async fn prepare(
        &self,
        state: &AppState,
        bot: &BotRecord,
        chat_id: i64,
        blocks: Vec<Block>,
        names: Names<'_>,
        since: i64,
    ) -> Vec<Item> {
        let sent_by_tool: Vec<String> = self
            .lock()
            .chat
            .tool_images
            .iter()
            .filter(|i| i.chat_id == chat_id && i.bot_id == bot.id && i.at >= since)
            .map(|i| i.digest.clone())
            .collect();
        let mut items = Vec::new();
        let mut count = 0;
        let mut left_out = 0;
        for block in blocks {
            let image = match block {
                Block::Text(part) => {
                    items.push(Item::Text(part));
                    continue;
                }
                Block::Image(image) => image,
            };
            if count == MAX_IMAGES {
                left_out += 1;
                continue;
            }
            let item = self.image(state, bot, image).await;
            if let Item::Image(Picture {
                source: Source::File(file),
                ..
            }) = &item
                && sent_by_tool.contains(&digest(&file.bytes))
            {
                continue;
            }
            count += 1;
            items.push(item);
        }
        if left_out > 0 {
            let text = format!("{left_out} more image(s) were left out; see them in mahcode.");
            items.push(Item::Text(plain_part(names, &text)));
        }
        items
    }

    async fn image(&self, state: &AppState, bot: &BotRecord, image: Image) -> Item {
        let Image { url, alt } = image;
        let scheme = url.split_once(':').map(|(s, _)| s.to_ascii_lowercase());
        // A one-letter "scheme" is a Windows drive.
        if let Some(scheme) = scheme.filter(|s| s.len() > 1 && !s.contains(['/', '.'])) {
            return if scheme == "https" && url::Url::parse(&url).is_ok() {
                Item::Image(Picture {
                    source: Source::Url(url),
                    alt,
                })
            } else {
                Item::Missing(alt)
            };
        }
        if url.is_empty() {
            return Item::Missing(alt);
        }
        for path in std::iter::once(url.clone()).chain(percent_decoded(&url)) {
            // The same checks as `send_telegram`. A refusal names the path,
            // so it is neither sent nor logged.
            if let Ok(mut files) = files_out::load(state, self, bot, &[path]).await
                && let Some(file) = files.pop()
                && sniff_image(&file.bytes).is_some()
            {
                return Item::Image(Picture {
                    source: Source::File(file),
                    alt,
                });
            }
        }
        tracing::debug!("telegram: an image of a reply was refused or not found");
        Item::Missing(alt)
    }

    /// In `ask` mode the user approves the files; refused ones become notes.
    async fn approved(&self, state: &AppState, bot: &BotRecord, items: Vec<Item>) -> Vec<Item> {
        let mut files = Vec::new();
        let mut rest = Vec::new();
        for item in items {
            match item {
                Item::Image(Picture {
                    source: Source::File(file),
                    alt,
                }) => {
                    files.push(file);
                    rest.push(Err(alt));
                }
                other => rest.push(Ok(other)),
            }
        }
        let allowed = files_out::approve(state, bot, &files).await.is_ok();
        let mut files = files.into_iter();
        rest.into_iter()
            .filter_map(|item| match item {
                Ok(item) => Some(item),
                Err(alt) => files.next().map(|file| {
                    if allowed {
                        Item::Image(Picture {
                            source: Source::File(file),
                            alt,
                        })
                    } else {
                        Item::Missing(alt)
                    }
                }),
            })
            .collect()
    }

    async fn send_items(&self, bot: &BotRecord, chat_id: i64, items: Vec<Item>, names: Names<'_>) {
        let Some(state) = self.app() else { return };
        // Parts of two messages must not interleave.
        let _order = self.inner.send_order.lock().await;
        let Ok((api, _)) = self.audience(&state.db, bot, Some(chat_id)) else {
            return;
        };
        for item in items {
            // Access can end between two parts.
            if !self.allowed(&state.db, bot, chat_id) {
                return;
            }
            let sent = match &item {
                Item::Text(part) => send_one(&api, chat_id, part).await,
                Item::Missing(alt) => send_one(&api, chat_id, &note(names, alt)).await,
                Item::Image(Picture { source, alt }) => {
                    match send_picture(&api, chat_id, source, &caption(names, alt)).await {
                        // The rest of the chat still works: say what is missing.
                        Err(
                            error @ (ApiError::Failed(_)
                            | ApiError::BadFormatting
                            | ApiError::Unreachable),
                        ) => {
                            tracing::warn!(%error, "telegram: could not send an image of a reply");
                            send_one(&api, chat_id, &note(names, alt)).await
                        }
                        other => other,
                    }
                }
            };
            match sent {
                Ok(message_id) => self.record_sent(chat_id, message_id, &bot.id),
                Err(error) => {
                    tracing::warn!(%error, "telegram: could not send a bot message");
                    self.note_problem(Problem::from_api(&error, false));
                    return;
                }
            }
        }
    }

    /// Remember an image `send_telegram` delivered.
    pub(super) fn note_tool_image(&self, chat_id: i64, bot_id: &str, file: &Outgoing) {
        if sniff_image(&file.bytes).is_none() {
            return;
        }
        let entry = ToolImage {
            chat_id,
            bot_id: bot_id.to_string(),
            digest: digest(&file.bytes),
            at: chrono::Utc::now().timestamp_millis(),
        };
        let mut shared = self.lock();
        shared.chat.tool_images.push_back(entry);
        while shared.chat.tool_images.len() > TOOL_IMAGES {
            shared.chat.tool_images.pop_front();
        }
        shared.save_chat_logged();
    }
}
