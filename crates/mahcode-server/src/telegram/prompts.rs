//! Questions sent to Telegram with buttons: what is stored about each, what the
//! message looks like, and what a press or a reply claims.
//!
//! Button data is only `r:<random id>:<choice>`. A claim is saved in
//! `chat.json` before the update offset moves and carried out by
//! [`super::requests`].

use mahcode_core::{MessageId, QuestionOption, SessionId};
use serde::{Deserialize, Serialize};

use super::api::{Button, CallbackQuery};
use super::format::{escape, utf16_len};
use super::inbound::{Action, say};
use super::{Shared, TelegramHandle};
use crate::db::Database;
use crate::db_bots::BotRecord;

/// Remembered requests; finished ones are forgotten beyond this.
const LIMIT: usize = 200;
const QUESTION_CHARS: usize = 2000;
const LABEL_CHARS: usize = 60;
const DESCRIPTION_CHARS: usize = 150;
/// More choices than this are answered by typing or in mahcode.
const MAX_OPTIONS: usize = 12;
pub(super) const CLOSED_REPLY: &str = "That question is no longer open, so nothing was sent.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Ask {
    Question {
        message_id: MessageId,
        call_id: String,
        labels: Vec<String>,
        multi: bool,
        selected: Vec<bool>,
    },
    /// The coordinator's id is new for every request, so an old button can
    /// never approve a later one.
    Permission { request_id: String },
    /// A personal bot asks for a folder; `via` delivers the message.
    Access {
        request_id: String,
        write: bool,
        #[serde(default)]
        via: Option<String>,
    },
}

impl Ask {
    /// Whether both are the same request.
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Question {
                    message_id,
                    call_id,
                    ..
                },
                Self::Question {
                    message_id: other_message,
                    call_id: other_call,
                    ..
                },
            ) => message_id == other_message && call_id == other_call,
            (
                Self::Permission { request_id },
                Self::Permission {
                    request_id: other_request,
                },
            ) => request_id == other_request,
            (
                Self::Access { request_id, .. },
                Self::Access {
                    request_id: other_request,
                    ..
                },
            ) => request_id == other_request,
            _ => false,
        }
    }
}

/// What the user chose; carried out once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Claim {
    Answer(String),
    Allow,
    /// Folder access, but nothing may be changed.
    ReadOnly,
    Deny,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Prompt {
    /// Unguessable id carried by the buttons.
    pub id: String,
    pub chat_id: i64,
    pub bot_id: String,
    /// The bot's session.
    pub session_id: SessionId,
    pub ask: Ask,
    /// The Telegram message, once sent.
    pub message_id: Option<i64>,
    /// Sending failed in a way that must not be repeated.
    #[serde(default)]
    pub unsendable: bool,
    /// The message as sent; dropped once the outcome is shown.
    pub html: String,
    #[serde(default)]
    pub claim: Option<Claim>,
    /// Set when the request is over.
    #[serde(default)]
    pub outcome: Option<String>,
    /// The message shows the outcome.
    #[serde(default)]
    pub edited: bool,
}

impl Prompt {
    pub fn open(&self) -> bool {
        self.outcome.is_none() && self.claim.is_none()
    }
}

pub(crate) fn new_id() -> Option<String> {
    let mut bytes = [0_u8; 16];
    getrandom::getrandom(&mut bytes).ok()?;
    Some(crate::relay_proto::ids::b64url(&bytes))
}

/// `text` within `limit` characters, and whether it was cut.
pub(crate) fn clip(text: &str, limit: usize) -> (String, bool) {
    match text.char_indices().nth(limit) {
        Some((at, _)) => (format!("{}…", &text[..at]), true),
        None => (text.to_string(), false),
    }
}

/// The bot header the daemon puts on everything a bot shows.
pub(crate) fn header(emoji: &str, name: &str) -> String {
    format!("{} <b>{}</b>\n", escape(emoji), escape(name))
}

/// The message asking a question.
pub(crate) fn question_html(
    header: &str,
    question: &str,
    options: &[QuestionOption],
    multi: bool,
) -> String {
    let (question, mut cut) = clip(question, QUESTION_CHARS);
    let mut html = format!("{header}❓ {}\n", escape(&question));
    for (index, option) in options.iter().enumerate().take(MAX_OPTIONS) {
        let (label, label_cut) = clip(&option.label, LABEL_CHARS);
        let (description, description_cut) = clip(&option.description, DESCRIPTION_CHARS);
        cut |= label_cut || description_cut;
        let mut line = format!("\n{}. {}", index + 1, escape(&label));
        if option.recommended {
            line.push_str(" (recommended)");
        }
        if !description.is_empty() {
            line.push_str(&format!(" — {}", escape(&description)));
        }
        if utf16_len(&html) + utf16_len(&line) > 3500 {
            cut = true;
            break;
        }
        html.push_str(&line);
    }
    if cut || options.len() > MAX_OPTIONS {
        html.push_str("\n\nCut here; the full question is in mahcode.");
    }
    let how = if options.len() > MAX_OPTIONS {
        "Too many choices for buttons: open mahcode, or reply to this message with your answer."
    } else if multi {
        "Tap the choices, then Done. Or reply to this message with your own answer."
    } else {
        "Tap a button, or reply to this message with your own answer."
    };
    html.push_str(&format!("\n\n<i>{how}</i>"));
    html
}

/// Longest command or path shown; more is cut and said so.
const SUMMARY_CHARS: usize = 700;
const SUMMARY_LINES: usize = 12;

/// Control and direction characters made visible, so a command cannot read as
/// something else than it is.
pub(super) fn visible(text: &str) -> String {
    let hidden = |c: char| {
        (c.is_control() && c != '\n' && c != '\t')
            || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    text.chars()
        .map(|c| match hidden(c) {
            true => c.escape_unicode().to_string(),
            false => c.to_string(),
        })
        .collect()
}

/// The message asking for a permission.
pub(crate) fn permission_html(
    header: &str,
    tool: &str,
    worker: Option<&str>,
    what: &str,
    summary: &str,
) -> String {
    let mut html = format!(
        "{header}🔐 <b>Permission needed</b>\nTool: <code>{}</code>\n",
        escape(&clip(&visible(tool), 80).0)
    );
    if let Some(worker) = worker {
        let name = visible(worker).replace('\n', " ");
        html.push_str(&format!("Worker: {}\n", escape(&clip(&name, 80).0)));
    }
    let summary = visible(summary);
    let lines: Vec<&str> = summary.lines().take(SUMMARY_LINES).collect();
    let cut_lines = summary.lines().count() > SUMMARY_LINES;
    let (shown, cut_chars) = clip(&lines.join("\n"), SUMMARY_CHARS);
    html.push_str(&format!("{what}:\n<pre>{}</pre>", escape(&shown)));
    if cut_lines || cut_chars {
        html.push_str("\n⚠️ Cut here: you are not seeing all of it. The full text is in mahcode.");
    }
    html
}

/// The buttons of an open request.
pub(crate) fn rows(prompt: &Prompt) -> Vec<Vec<Button>> {
    let button = |text: String, op: &str| Button {
        text,
        data: format!("r:{}:{op}", prompt.id),
    };
    match &prompt.ask {
        Ask::Question {
            labels,
            multi,
            selected,
            ..
        } => {
            if labels.len() > MAX_OPTIONS {
                return Vec::new();
            }
            let mut rows: Vec<Vec<Button>> = labels
                .iter()
                .enumerate()
                .map(|(index, label)| {
                    let mark = match (*multi, selected.get(index)) {
                        (false, _) => "",
                        (true, Some(true)) => "☑ ",
                        (true, _) => "☐ ",
                    };
                    let label = clip(label, LABEL_CHARS).0;
                    vec![button(format!("{mark}{label}"), &index.to_string())]
                })
                .collect();
            if *multi {
                rows.push(vec![button("Done".into(), "done")]);
            }
            rows
        }
        Ask::Permission { .. } => vec![vec![
            button("Allow once".into(), "a"),
            button("Deny".into(), "d"),
        ]],
        Ask::Access { write, .. } => {
            let mut row = vec![button("Allow".into(), "a")];
            if *write {
                row.push(button("Read only".into(), "r"));
            }
            row.push(button("Deny".into(), "d"));
            vec![row]
        }
    }
}

/// The answer text the app would send for these choices and typed text.
fn answer_text(labels: &[&str], typed: &str) -> String {
    if labels.is_empty() {
        return format!("Free-text answer:\n{typed}");
    }
    let list: Vec<String> = labels.iter().map(|l| format!("- {l}")).collect();
    format!("Selected options:\n{}", list.join("\n"))
}

impl Shared {
    /// Forget the oldest finished requests.
    pub(super) fn prune_prompts(&mut self) {
        let mut excess = self.chat.prompts.len().saturating_sub(LIMIT);
        self.chat.prompts.retain(|p| {
            let shown = p.edited || p.message_id.is_none();
            let drop = excess > 0 && p.outcome.is_some() && shown;
            excess -= usize::from(drop);
            !drop
        });
    }

    /// A swipe reply to a request's message; `None` when it is not one (or the
    /// reply is an ordinary message).
    pub(super) fn on_prompt_reply(
        &mut self,
        db: &Database,
        chat_id: i64,
        replied: i64,
        text: &str,
    ) -> Option<Vec<Action>> {
        let index = self
            .chat
            .prompts
            .iter()
            .position(|p| p.chat_id == chat_id && p.message_id == Some(replied))?;
        let prompt = &self.chat.prompts[index];
        if matches!(prompt.ask, Ask::Permission { .. } | Ask::Access { .. }) {
            // Typed text never approves anything.
            return prompt.open().then(|| {
                say(
                    chat_id,
                    "Use the buttons to allow or deny. Your reply was not sent.",
                )
            });
        }
        if !prompt.open() {
            return Some(say(chat_id, CLOSED_REPLY));
        }
        if !self.serves_id(db, &prompt.bot_id) {
            return Some(say(
                chat_id,
                "That bot has Telegram switched off, so nothing was sent.",
            ));
        }
        Some(self.claim_typed(index, text))
    }

    /// A transcribed message as the answer to the question `prompt_id`, taking
    /// it out of the inbox; `false` when the question is no longer open.
    pub(super) fn claim_spoken(
        &mut self,
        db: &Database,
        message_id: MessageId,
        prompt_id: &str,
        text: &str,
    ) -> bool {
        let found = self.chat.prompts.iter().position(|p| {
            p.id == prompt_id
                && p.open()
                && matches!(p.ask, Ask::Question { .. })
                && self.serves_id(db, &p.bot_id)
        });
        let Some(index) = found else { return false };
        self.claim_typed(index, text);
        self.chat.inbox.retain(|m| m.message_id != message_id);
        self.save_chat_logged();
        true
    }

    fn claim_typed(&mut self, index: usize, text: &str) -> Vec<Action> {
        let prompt = &mut self.chat.prompts[index];
        prompt.claim = Some(Claim::Answer(answer_text(&[], text)));
        vec![Action::Respond {
            prompt_id: prompt.id.clone(),
            callback_id: None,
        }]
    }

    /// Plain text for `bot`: the answer when it is waiting for one here.
    pub(super) fn answer_or_accept(
        &mut self,
        chat_id: i64,
        bot: &BotRecord,
        text: &str,
    ) -> Vec<Action> {
        let waiting = self.chat.prompts.iter().rposition(|p| {
            p.chat_id == chat_id
                && p.bot_id == bot.id
                && p.open()
                && matches!(p.ask, Ask::Question { .. })
        });
        match waiting {
            Some(index) => {
                self.chat.chats.entry(chat_id).or_default().current_bot = Some(bot.id.clone());
                self.claim_typed(index, text)
            }
            None => self.accept(chat_id, bot, text.to_string()),
        }
    }

    /// A press of `r:<id>:<choice>`.
    pub(super) fn on_press(
        &mut self,
        db: &Database,
        query: &CallbackQuery,
        chat_id: i64,
        press: &str,
    ) -> Vec<Action> {
        let toast = |text| {
            vec![Action::Toast {
                callback_id: query.id.clone(),
                text,
            }]
        };
        let pressed = query.message.as_ref().map_or(0, |m| m.message_id);
        let Some((id, op)) = press.split_once(':') else {
            return toast("");
        };
        let off = self
            .chat
            .prompts
            .iter()
            .find(|p| p.id == id && p.chat_id == chat_id)
            // Who delivers a folder request is checked when it is carried out.
            .is_some_and(|p| {
                !matches!(p.ask, Ask::Access { .. }) && !self.serves_id(db, &p.bot_id)
            });
        let Some(prompt) = self
            .chat
            .prompts
            .iter_mut()
            .find(|p| p.id == id && p.chat_id == chat_id)
        else {
            let mut actions = toast("These buttons are no longer valid.");
            actions.push(Action::Buttons {
                chat_id,
                message_id: pressed,
                rows: Vec::new(),
            });
            return actions;
        };
        if !prompt.open() {
            return toast("Already handled.");
        }
        if off {
            return toast("That bot has Telegram switched off.");
        }
        let claim = match &mut prompt.ask {
            Ask::Question {
                labels,
                multi,
                selected,
                ..
            } => {
                let index = op.parse::<usize>().ok().filter(|i| *i < labels.len());
                match (index, *multi) {
                    (Some(index), false) => Claim::Answer(answer_text(&[&labels[index]], "")),
                    (Some(index), true) => {
                        selected[index] = !selected[index];
                        let redraw = Action::Buttons {
                            chat_id,
                            message_id: pressed,
                            rows: rows(prompt),
                        };
                        let mut actions = toast("");
                        actions.push(redraw);
                        return actions;
                    }
                    (None, true) if op == "done" => {
                        let chosen: Vec<&str> = labels
                            .iter()
                            .zip(selected.iter())
                            .filter(|(_, on)| **on)
                            .map(|(label, _)| label.as_str())
                            .collect();
                        if chosen.is_empty() {
                            return toast("Choose at least one first.");
                        }
                        Claim::Answer(answer_text(&chosen, ""))
                    }
                    _ => return toast(""),
                }
            }
            Ask::Permission { .. } => match op {
                "a" => Claim::Allow,
                "d" => Claim::Deny,
                _ => return toast(""),
            },
            Ask::Access { write, .. } => match op {
                "a" => Claim::Allow,
                "r" if *write => Claim::ReadOnly,
                "d" => Claim::Deny,
                _ => return toast(""),
            },
        };
        // A press can arrive before the send returned the message id.
        prompt.message_id.get_or_insert(pressed);
        prompt.claim = Some(claim);
        vec![Action::Respond {
            prompt_id: prompt.id.clone(),
            callback_id: Some(query.id.clone()),
        }]
    }
}

impl TelegramHandle {
    pub(super) fn prompt(&self, id: &str) -> Option<Prompt> {
        self.lock()
            .chat
            .prompts
            .iter()
            .find(|p| p.id == id)
            .cloned()
    }
}
