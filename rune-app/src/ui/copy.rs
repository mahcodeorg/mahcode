//! Copying to the clipboard, and the "Copied" a button says for a moment afterwards.

use std::hash::{Hash, Hasher};
use std::time::Duration;

use rune::{El, Tx, col};
use rune_kit::Markdown;

use super::State;
use super::kit::{self, Copy, CopyLook, Theme};

/// How long a button says "Copied", as in the web app.
pub const COPIED_SECS: f64 = 1.5;
const COPY_WAKE: rune::WakeKey = rune::WakeKey::new(0x636f_7079_6664_u64);

/// The button that says "Copied", and until when (set at the first poll after the copy).
#[derive(Debug)]
pub struct Copied {
    pub key: String,
    pub until: Option<f64>,
}

impl State {
    /// Puts `value` on the clipboard for the button `key`, which says "Copied" only once the
    /// clipboard took it.
    pub(super) fn copy_for(&mut self, key: String, value: String, tx: &mut Tx) {
        if value.is_empty() {
            return;
        }
        tx.copy_then(value, move |s: &mut State, result, tx| {
            if result.is_ok() {
                s.copied = Some(Copied { key, until: None });
                // Makes sure a frame follows, in which the end is set.
                tx.wake_after_key(COPY_WAKE, Duration::from_secs_f64(COPIED_SECS));
            }
        });
    }

    /// The stored source of a message in the transcript that drew it.
    pub(super) fn message_text(&self, session_id: &str, id: &str, in_overlay: bool) -> String {
        self.transcript_chat(session_id, in_overlay)
            .and_then(|chat| chat.transcript.messages.iter().find(|m| m.id == id))
            .map_or_else(String::new, |m| m.content.clone())
    }

    fn is_copied(&self, key: &str) -> bool {
        self.copied.as_ref().is_some_and(|c| c.key == key)
    }

    /// Ends "Copied": one wake when the time is over, no frames in between.
    pub(super) fn poll_copy(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(copied) = &mut self.copied else {
            return false;
        };
        let until = *copied.until.get_or_insert(clock + COPIED_SECS);
        if clock >= until - 1e-6 {
            self.copied = None;
            return true;
        }
        tx.wake_at_key(COPY_WAKE, until);
        false
    }
}

/// The copy button `key`. `value` is read when pressed. On a phone it is always visible; elsewhere
/// it shows while the hover group around it is hovered or it has the keyboard focus.
pub fn button(
    s: &State,
    theme: &Theme,
    key: &str,
    label: &str,
    narrow: bool,
    value: impl Fn(&State) -> String + 'static,
) -> El {
    place(
        CopyLook::new(theme),
        key,
        label,
        s.is_copied(key),
        !narrow,
        false,
        value,
    )
}

fn place(
    look: CopyLook,
    key: &str,
    label: &str,
    copied: bool,
    reveal: bool,
    boxed: bool,
    value: impl Fn(&State) -> String + 'static,
) -> El {
    let pressed = key.to_owned();
    kit::copy_button(
        look,
        Copy {
            key,
            label,
            copied,
            reveal,
            boxed,
        },
        move |s: &mut State, tx: &mut Tx| {
            let text = value(s);
            s.copy_for(pressed.clone(), text, tx);
        },
    )
}

/// `document` with a "Copy code" button on each of its code blocks. `row` names the transcript
/// row the document belongs to.
pub fn code_buttons(
    s: &State,
    theme: &Theme,
    row: &str,
    narrow: bool,
    document: Markdown,
) -> Markdown {
    let look = CopyLook::new(theme);
    let prefix = format!("copy-code-{row}-");
    let copied: Option<usize> = s
        .copied
        .as_ref()
        .and_then(|c| c.key.strip_prefix(&prefix))
        .and_then(|index| index.parse().ok());
    // What the frames depend on beyond the block itself, so that a memoised one is drawn again.
    let mut hasher = std::hash::DefaultHasher::new();
    (copied, narrow, format!("{look:?}")).hash(&mut hasher);
    document
        .code_frame_key(hasher.finish())
        .code_frame(move |card, frame| {
            // As in the web app: without the last line break, and without the language.
            let code = frame.source.strip_suffix('\n').unwrap_or(frame.source);
            if code.is_empty() {
                return card;
            }
            let key = format!("{prefix}{}", frame.index);
            let code = code.to_owned();
            let button = place(
                look,
                &key,
                "Copy code",
                copied == Some(frame.index),
                !narrow,
                true,
                move |_| code.clone(),
            );
            col()
                .w_full()
                .min_w(0.0)
                .hover_group()
                .child(card)
                .child(col().pin(None, Some(8.0), Some(8.0), None).child(button))
        })
}
