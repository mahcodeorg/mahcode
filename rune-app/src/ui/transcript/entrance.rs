//! Telegram-style one-shot entrance animations for newly sent and live-arriving messages.
//!
//! Each entering row gets a short upward slide + fade-in [`Sequence`] with
//! [`Sequence::release`], wrapped around the row body only until [`poll`] expires it.
//! Once expired, the wrapper is removed and the chat's `revision` is bumped once so settled
//! rows carry zero lingering opacity layer or transform overhead.

use rune::{Beat, Easing, El, Sequence, Tx, WakeKey, col};

use crate::model::rows::RowKind;
use crate::ui::State;

/// Duration of the upward slide (seconds).
pub const ENTER_SECS: f64 = 0.36;
/// The fade-in ends this early, so that most of the slide is seen.
pub const ENTER_FADE_SECS: f64 = 0.09;
/// Initial vertical offset in points below the row's resting position.
pub const ENTER_SLIDE_PX: f32 = 24.0;
/// Offset still to go when the fade-in ends; the speed is the same on both sides of it.
const ENTER_FADED_PX: f32 = 14.0;
/// Settle window before the wrapper is dropped (small margin past [`ENTER_SECS`]).
pub const ENTER_SETTLE_SECS: f64 = 0.42;
/// Wake key for clearing expired entrance wrappers from the shared poll clock.
pub const ENTER_WAKE: WakeKey = WakeKey::new(0x6d73_6765_6e74_u64);

/// Carries on at the speed of the fade-in part and comes to rest without a bounce.
const ENTER_EASE: Easing = Easing::cubic(0.3, 0.65, 0.4, 1.0);

const ENTER_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, ENTER_SLIDE_PX),
    Beat::new(ENTER_FADE_SECS)
        .opacity(1.0)
        .translate(0.0, ENTER_FADED_PX)
        .easing(Easing::LINEAR),
    Beat::new(ENTER_SECS)
        .opacity(1.0)
        .translate(0.0, 0.0)
        .easing(ENTER_EASE),
];

/// Returns `true` for message/card rows that should slide in when newly added live.
/// Structural rows (day separators, turn fold lines, access requests) stay static.
pub fn row_eligible(kind: &RowKind) -> bool {
    !matches!(
        kind,
        RowKind::Day(_) | RowKind::Turn { .. } | RowKind::Access(_)
    )
}

/// Element key for the temporary entrance wrapper around row `key`.
pub fn wrapper_key(key: &str) -> String {
    format!("enter-{key}")
}

/// Wraps a row body in a one-shot slide-up + fade-in [`Sequence`].
pub fn wrap(key: &str, body: El) -> El {
    col()
        .key(wrapper_key(key))
        .w_full()
        .sequence(Sequence::new(ENTER_FRAMES).release())
        .child(body)
}

/// Shared poll-clock hook that expires settled message entrance animations and bumps
/// `chat.revision` once so the temporary wrapper is removed.
pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let mut dirty = false;
    let mut next_due: Option<f64> = None;

    for chat in s.chats.values_mut() {
        if chat.entering.is_empty() {
            continue;
        }
        let mut expired = false;
        chat.entering.retain(|_, deadline| {
            let due = *deadline.get_or_insert(clock + ENTER_SETTLE_SECS);
            if clock >= due {
                expired = true;
                false
            } else {
                next_due = Some(next_due.map_or(due, |n| n.min(due)));
                true
            }
        });
        if expired {
            chat.revision += 1;
            dirty = true;
        }
    }

    if let Some(due) = next_due {
        tx.wake_at_key(ENTER_WAKE, due);
    }

    dirty
}
