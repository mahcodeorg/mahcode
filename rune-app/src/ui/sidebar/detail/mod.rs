//! One pending or open detail card for the entire sidebar.

mod card;

use rune::{Align, Cx, El, PointerEvent, PointerKind, Side, Tx, WakeKey};

use super::super::{ActivePage, State, Theme};
use crate::model::overview::types::Session;

const WAKE: WakeKey = WakeKey::new(0x7365_7373_6465_746c);
const DELAY: f64 = 0.350;
const CARD_WIDTH: f32 = 312.0;
const MARGIN: f32 = 8.0;
const GAP: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum Trigger {
    Mouse,
    Keyboard,
}

pub(in crate::ui) struct Intent {
    id: String,
    anchor: String,
    trigger: Trigger,
    due: Option<f64>,
}

fn blocked(s: &State) -> bool {
    s.active_page != ActivePage::Chat
        || s.new_session_target().is_some()
        || s.overlay_open()
        || s.onboarding.open
        || s.status_bar.popover_open
        || s.overview.sheet.is_mounted()
        || s.telemetry.sheet.is_mounted()
        || s.drawer.is_dragging()
        || s.drawer.is_settling()
        || s.sidebar.drag.is_some()
        || s.sidebar.resize_drag.is_some()
}

fn visible_session<'a>(s: &'a State, id: &str) -> Option<&'a Session> {
    s.overview
        .store
        .session(id)
        .filter(|session| session.archived_at.is_none() && !s.is_session_hidden(id))
}

pub(in crate::ui) fn arm(s: &mut State, id: &str, anchor: &str, trigger: Trigger, tx: &mut Tx) {
    if blocked(s)
        || tx.pressing()
        || tx.is_app_dragging()
        || (trigger == Trigger::Mouse && s.sidebar.detail_pen)
    {
        return;
    }
    let due = tx.clock() + DELAY;
    s.sidebar.detail = Some(Intent {
        id: id.to_owned(),
        anchor: anchor.to_owned(),
        trigger,
        due: Some(due),
    });
    tx.wake_at_key(WAKE, due);
}

pub(in crate::ui) fn close(s: &mut State, tx: &mut Tx) -> bool {
    if s.sidebar.detail.take().is_none() {
        return false;
    }
    tx.cancel_wake(WAKE);
    true
}

/// The anchor row left the tree: folded, filtered or removed. Rune keeps the last rect of a gone
/// element for layout reads, so only the unmount tells.
pub(super) fn row_gone(s: &mut State, tx: &mut Tx) {
    if !close(s, tx) {
        tx.live_only();
    }
}

pub(super) fn is_anchored_to(s: &State, id: &str) -> bool {
    s.sidebar
        .detail
        .as_ref()
        .is_some_and(|intent| intent.id == id)
}

/// Rune includes hovering pens in its hover events. Track the device once at the list.
pub(super) fn pointer_moved(s: &mut State, pointer: PointerEvent, tx: &mut Tx) {
    let pen = pointer.pointer_kind() == PointerKind::Pen;
    if s.sidebar.detail_pen == pen {
        tx.live_only();
        return;
    }
    s.sidebar.detail_pen = pen;
    if pen
        && s.sidebar
            .detail
            .as_ref()
            .is_some_and(|intent| intent.trigger == Trigger::Mouse)
    {
        close(s, tx);
    } else if pointer.pointer_kind() == PointerKind::Mouse
        && !pointer.pressing
        && let Some(id) = s.sidebar.hovered_session.clone()
    {
        let anchor = format!("sess-wrap-{id}");
        if tx.is_hovered(&anchor) {
            arm(s, &id, &anchor, Trigger::Mouse, tx);
        }
    }
}

pub(in crate::ui) fn pressing(s: &mut State, pressed: bool, tx: &mut Tx) {
    if !pressed || !close(s, tx) {
        tx.live_only();
    }
}

pub(in crate::ui) fn leave(s: &mut State, id: &str, trigger: Trigger, tx: &mut Tx) {
    if s.sidebar
        .detail
        .as_ref()
        .is_some_and(|intent| intent.id == id && intent.trigger == trigger)
    {
        close(s, tx);
    }
}

/// Scroll reports also run on Rune's fast scroll path when the main poll is asleep.
pub(super) fn sidebar_scrolled(s: &mut State, tx: &mut Tx) -> bool {
    if s.sidebar
        .detail
        .as_ref()
        .is_some_and(|intent| intent.trigger == Trigger::Mouse && !tx.is_hovered(&intent.anchor))
    {
        return close(s, tx);
    }
    false
}

pub(in crate::ui) fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let Some(intent) = &s.sidebar.detail else {
        return false;
    };
    let anchored = match intent.trigger {
        Trigger::Mouse => tx.is_hovered(&intent.anchor),
        Trigger::Keyboard => tx.focus_within(&intent.anchor),
    };
    if !anchored || blocked(s) || tx.is_app_dragging() || visible_session(s, &intent.id).is_none() {
        return close(s, tx);
    }
    if intent.due.is_some_and(|due| clock >= due) {
        if let Some(intent) = &mut s.sidebar.detail {
            intent.due = None;
        }
        return true;
    }
    false
}

pub(in crate::ui) fn view(s: &State, theme: &Theme, cx: &Cx<State>) -> Option<El> {
    let intent = s
        .sidebar
        .detail
        .as_ref()
        .filter(|intent| intent.due.is_none())?;
    if blocked(s) {
        return None;
    }
    let session = visible_session(s, &intent.id)?;
    let (width, height) = cx.window_size();
    let card_width = CARD_WIDTH.min((width - 2.0 * MARGIN).max(0.0));
    // Only track the horizontal fit threshold, so scrolling never invalidates the view to
    // reposition the card. Rune follows the row and shifts the overlay during placement.
    let right_fits = cx.layout_with(&intent.anchor, move |[x, _, w, _]| {
        x + w + GAP + card_width <= width - MARGIN
    })?;
    let side = if right_fits { Side::Right } else { Side::Left };
    Some(
        card::view(
            s,
            theme,
            session,
            cx.unix_ms(),
            card_width,
            (height - 2.0 * MARGIN).max(0.0),
        )
        .anchored(&intent.anchor, side, Align::Start, GAP)
        .anchored_flip(false)
        .anchored_flip_align(false)
        .anchored_margin(MARGIN),
    )
}
