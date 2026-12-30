//! Slim vertical position rail floating over the left edge of the chat transcript.

use std::collections::HashSet;

use rune::{
    Color, Cursor, Curve, Easing, El, Key, Live, Phase, ScrollPos, ScrollSource, Spring, Tx,
    WakeKey, col, el, row, text,
};

use super::super::kit::{self, Theme, radius, size};
use super::super::{State, time};
use crate::model::rail::{self, DAY_LABEL_MIN_GAP, MAX_VISIBLE_TICKS, RailTurn};

/// Scroll range above which the rail is shown (when there are at least 2 turns).
pub const SCROLLABLE_THRESHOLD: f32 = 80.0;
/// Delay before fading back to idle after scrolling stops.
pub const IDLE_DELAY_SECS: f64 = 1.2;
/// Wake key for the shared poll clock's idle-fade deadline.
pub const IDLE_WAKE: WakeKey = WakeKey::new(0x7261_696c_6964_u64);

const TOUCH_W: f32 = 24.0;
const RAIL_LEFT: f32 = 4.0;
const MIN_TRACK_H: f32 = 112.0;
const MAX_TRACK_H: f32 = 352.0;
const TRACK_FRACTION: f32 = 0.56;
const THUMB_H: f32 = 22.0;
const IDLE_ALPHA: f32 = 0.35;
const DOTS_GAP_BELOW: f32 = 6.0;
const LABEL_GAP_RIGHT: f32 = 8.0;
const DAY_BUBBLE_CLEARANCE: f32 = 36.0;
const DAY_LABEL_H: f32 = 18.0;
const BUBBLE_EST_H: f32 = 46.0;
const BUBBLE_MARGIN: f32 = 8.0;
const THUMB_SMOOTH_SECS: f32 = 0.12;
const COLOR_TRANSITION_SECS: f32 = 0.3;

pub struct RailDrag {
    pub turns: Vec<RailTurn>,
    pub at: usize,
}

pub struct RailState {
    pub scrollable: bool,
    pub scrolling: bool,
    pub hovered: bool,
    pub hover_turn: Option<usize>,
    pub drag: Option<RailDrag>,
    /// Normalized thumb position in turn space (`0.0..=1.0`).
    pub thumb: Live<f32>,
    /// Pixel offset bound to the thumb's `.live_offset` so scrolling skips view commits.
    thumb_offset: Live<[f32; 2]>,
    /// Viewport height reported by `on_scroll_offset_state`.
    viewport_h: f32,
    /// True once scrolling has ended and we are waiting for `IDLE_DELAY_SECS`.
    idle_pending: bool,
    /// Poll-clock deadline for returning `scrolling` to `false`.
    idle_at: Option<f64>,
}

impl Default for RailState {
    fn default() -> Self {
        Self {
            scrollable: false,
            scrolling: false,
            hovered: false,
            hover_turn: None,
            drag: None,
            thumb: Live::new(1.0),
            thumb_offset: Live::new([0.0, 0.0]),
            viewport_h: 0.0,
            idle_pending: false,
            idle_at: None,
        }
    }
}

impl RailState {
    /// Clears transient hover, drag, and scroll state when switching chats.
    pub fn reset(&mut self) {
        self.scrollable = false;
        self.scrolling = false;
        self.hovered = false;
        self.hover_turn = None;
        self.drag = None;
        self.idle_pending = false;
        self.idle_at = None;
        self.thumb.set(1.0);
        self.thumb_offset.set([0.0, 0.0]);
    }

    pub fn active(&self) -> bool {
        self.scrolling || self.hovered || self.drag.is_some()
    }

    fn track_h(&self) -> f32 {
        track_height_for(self.viewport_h)
    }

    pub fn set_ratio(&mut self, ratio: f32) {
        let clamped = if ratio.is_finite() {
            ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.thumb.set(clamped);
        let max_top = (self.track_h() - THUMB_H).max(0.0);
        self.thumb_offset.set([0.0, clamped * max_top]);
    }
}

fn track_height_for(viewport_h: f32) -> f32 {
    if viewport_h <= 0.0 {
        return MIN_TRACK_H;
    }
    (viewport_h * TRACK_FRACTION).clamp(MIN_TRACK_H, MAX_TRACK_H)
}

fn color_transition(tx: &mut Tx) {
    tx.color_motion(Spring::smooth(COLOR_TRANSITION_SECS, 0.0));
}

/// Shared poll-clock hook for the 1.2 s idle-fade delay after scrolling ends.
pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    if !s.rail.scrolling || !s.rail.idle_pending {
        s.rail.idle_at = None;
        return false;
    }
    let due = *s.rail.idle_at.get_or_insert(clock + IDLE_DELAY_SECS);
    if clock >= due {
        s.rail.scrolling = false;
        s.rail.idle_pending = false;
        s.rail.idle_at = None;
        color_transition(tx);
        return true;
    }
    tx.wake_at_key(IDLE_WAKE, due);
    false
}

/// Updates `scrollable` and `scrolling` from the transcript viewport without unnecessary commits.
pub fn on_scroll_offset(s: &mut State, session_id: &str, pos: ScrollPos, tx: &mut Tx) {
    if s.chat_id().as_deref() != Some(session_id) {
        tx.live_only();
        return;
    }
    let turn_count = s.chats.get(session_id).map_or(0, |c| c.rail.len());
    let next_scrollable = turn_count > 1 && pos.max[1] > SCROLLABLE_THRESHOLD;
    let user_scroll = matches!(
        pos.source,
        ScrollSource::Direct | ScrollSource::Momentum | ScrollSource::EdgeReturn
    );
    let mut changed = false;
    if (s.rail.viewport_h - pos.viewport[1]).abs() > 0.5 {
        s.rail.viewport_h = pos.viewport[1];
        let ratio = s.rail.thumb.get();
        s.rail.set_ratio(ratio);
    }
    if s.rail.scrollable != next_scrollable {
        s.rail.scrollable = next_scrollable;
        if !next_scrollable {
            s.rail.hovered = false;
            s.rail.hover_turn = None;
            s.rail.drag = None;
            s.rail.scrolling = false;
            s.rail.idle_pending = false;
            s.rail.idle_at = None;
        }
        changed = true;
    }
    if user_scroll {
        s.rail.idle_pending = false;
        s.rail.idle_at = None;
        if !s.rail.scrolling {
            s.rail.scrolling = true;
            color_transition(tx);
            changed = true;
        }
    }
    if !changed {
        tx.live_only();
    }
}

/// Marks the viewport settled so `rail::poll` fades back to idle after `IDLE_DELAY_SECS`.
pub fn on_scroll_end(s: &mut State, session_id: &str, _pos: ScrollPos, tx: &mut Tx) {
    if s.chat_id().as_deref() != Some(session_id) {
        tx.live_only();
        return;
    }
    if s.rail.scrolling {
        s.rail.idle_pending = true;
        s.rail.idle_at = None;
        // Commit is not needed yet; `ui::poll` will schedule the wake and clear `scrolling`.
        tx.wake_after_key(IDLE_WAKE, std::time::Duration::ZERO);
    }
    tx.live_only();
}

/// Updates the thumb's live ratio from `on_visible_rows` without causing a view commit.
pub fn sync_visible_rows(s: &mut State, session_id: &str, range: &std::ops::Range<usize>) {
    if s.chat_id().as_deref() != Some(session_id) || s.rail.drag.is_some() {
        return;
    }
    let Some(chat) = s.chats.get(session_id) else {
        return;
    };
    let ratio = rail::ratio_of_view(&chat.rail, chat.rows.len(), range.start, range.len());
    s.rail.set_ratio(ratio);
}

fn jump_to_turn(s: &mut State, session_id: &str, turns: &[RailTurn], idx: usize, tx: &mut Tx) {
    if turns.is_empty() {
        return;
    }
    let last = turns.len() - 1;
    let target = idx.min(last);
    let ratio = rail::ratio_of_turn(target, turns.len());
    s.rail.set_ratio(ratio);
    if target == last {
        tx.scroll_to_bottom_instant(format!("chat-{session_id}"));
    } else {
        // The reader asked for an earlier turn: the chat stays there.
        tx.release_stick_bottom(format!("chat-{session_id}"));
        tx.scroll_key_to(turns[target].key.clone(), 0.0);
    }
}

fn ratio_from_y(y: f32, h: f32) -> f32 {
    if h <= 0.0 || !y.is_finite() {
        return 0.0;
    }
    (y / h).clamp(0.0, 1.0)
}

fn bubble_line1(turn: &RailTurn, shown: usize, total: usize, today: chrono::NaiveDate) -> String {
    let day = time::day_label(&turn.at, today);
    let clock = time::clock(&turn.at);
    let when = match (day.is_empty(), clock.is_empty()) {
        (false, false) => format!("{day}, {clock}"),
        (false, true) => day,
        (true, false) => clock,
        (true, true) => String::new(),
    };
    if when.is_empty() {
        format!("{} / {total}", shown + 1)
    } else {
        format!("{when} {} / {total}", shown + 1)
    }
}

/// Renders the position rail floating over the left edge of the chat transcript.
pub fn view(
    s: &State,
    session_id: &str,
    theme: &Theme,
    narrow: bool,
    reduced_motion: bool,
) -> Option<El> {
    if narrow || !s.rail.scrollable {
        return None;
    }
    let chat = s.chats.get(session_id)?;
    let turns: &[RailTurn] = match &s.rail.drag {
        Some(drag) => &drag.turns,
        None => &chat.rail,
    };
    if turns.len() <= 1 {
        return None;
    }

    let n = turns.len();
    let track_h = s.rail.track_h();
    let has_more = chat.transcript.has_more;
    let dragging = s.rail.drag.is_some();
    let hovered = s.rail.hovered;
    let active = s.rail.active();
    let alpha_scale = if active { 1.0 } else { IDLE_ALPHA };

    let current_ratio = s.rail.thumb.get();
    let current_turn = rail::turn_at_ratio(current_ratio, n);
    let shown_turn = match &s.rail.drag {
        Some(drag) => drag.at.min(n - 1),
        None => s.rail.hover_turn.unwrap_or(current_turn).min(n - 1),
    };
    let shown_ratio = rail::ratio_of_turn(shown_turn, n);

    let mut tick_list = rail::ticks(n, MAX_VISIBLE_TICKS);
    let marks = rail::day_marks(turns, time::day_key, track_h, DAY_LABEL_MIN_GAP);
    let day_set: HashSet<usize> = marks.iter().map(|&(i, _)| i).collect();
    // A long chat shows only some turns, but every marked day.
    for &mark in &marks {
        if !tick_list.iter().any(|&(i, _)| i == mark.0) {
            tick_list.push(mark);
        }
    }
    // Scrolling moves only the thumb, so a lit tick would stay behind it.
    let active_tick = tick_list
        .iter()
        .enumerate()
        .filter(|_| hovered || dragging)
        .min_by_key(|(_, (idx, _))| idx.abs_diff(shown_turn))
        .map(|(i, _)| i);

    let track_w = if hovered || dragging { 4.0 } else { 3.0 };
    let track_alpha = if dragging { 0.8 } else { 0.5 } * alpha_scale;
    let thumb_w = if hovered || dragging { 5.0 } else { 4.0 };
    let thumb_alpha = if hovered || dragging { 1.0 } else { 0.7 } * alpha_scale;

    let mut track = el().key("rail-track").w(TOUCH_W).h(track_h).child(
        el().pin(Some((TOUCH_W - track_w) * 0.5), Some(0.0), None, None)
            .w(track_w)
            .h(track_h)
            .radius(track_w * 0.5)
            .fill(theme.border.alpha(track_alpha)),
    );

    for (i, &(turn_idx, ratio)) in tick_list.iter().enumerate() {
        let is_active = Some(i) == active_tick;
        let is_day = day_set.contains(&turn_idx);
        let (tw, th, color) = if is_active {
            (10.0, 2.0, theme.accent.alpha(0.8 * alpha_scale))
        } else if is_day {
            (10.0, 1.5, theme.muted.alpha(0.7 * alpha_scale))
        } else {
            (6.0, 1.5, theme.muted.alpha(0.4 * alpha_scale))
        };
        let ty = (ratio * track_h - th * 0.5).clamp(0.0, (track_h - th).max(0.0));
        track = track.child(
            el().pin(Some((TOUCH_W - tw) * 0.5), Some(ty), None, None)
                .w(tw)
                .h(th)
                .radius(th * 0.5)
                .fill(color),
        );
    }

    let thumb_el = el()
        .key("rail-thumb")
        .pin(Some((TOUCH_W - thumb_w) * 0.5), Some(0.0), None, None)
        .w(thumb_w)
        .h(THUMB_H)
        .radius(thumb_w * 0.5)
        .fill(theme.accent.alpha(thumb_alpha))
        .live_offset(if reduced_motion || dragging {
            (&s.rail.thumb_offset).into()
        } else {
            s.rail
                .thumb_offset
                .smooth_with(Curve::tween(THUMB_SMOOTH_SECS, Easing::EASE))
        });
    track = track.child(thumb_el);

    let today = time::today();
    let value_text = bubble_line1(&turns[shown_turn], shown_turn, n, today);
    let session_hover = session_id.to_owned();
    let session_hover_change = session_id.to_owned();
    let session_drag = session_id.to_owned();
    let session_key = session_id.to_owned();

    let slider = kit::focusable(col(), theme)
        .key("transcript-position-rail")
        .w(TOUCH_W)
        .h(track_h)
        .cursor(Cursor::Pointer)
        .role("slider")
        .label("Transcript position")
        .range_value((current_turn + 1) as f64, 1.0, n as f64)
        .a11y_value(value_text)
        .on_hover_change(move |s: &mut State, over, tx| {
            if s.chat_id().as_deref() != Some(session_hover_change.as_str()) {
                tx.live_only();
                return;
            }
            if s.rail.hovered != over {
                s.rail.hovered = over;
                if !over && s.rail.drag.is_none() {
                    s.rail.hover_turn = None;
                }
                color_transition(tx);
            } else {
                tx.live_only();
            }
        })
        .on_pointer_move_local(move |s: &mut State, ev, tx| {
            if s.rail.drag.is_some() || s.chat_id().as_deref() != Some(session_hover.as_str()) {
                tx.live_only();
                return;
            }
            let Some(count) = s.chats.get(&session_hover).map(|c| c.rail.len()) else {
                tx.live_only();
                return;
            };
            let turn = rail::turn_at_ratio(ratio_from_y(ev.y, ev.h), count);
            if s.rail.hover_turn != Some(turn) {
                s.rail.hover_turn = Some(turn);
            } else {
                tx.live_only();
            }
        })
        .on_drag(move |s: &mut State, drag, tx| {
            if s.chat_id().as_deref() != Some(session_drag.as_str()) {
                if drag.phase == Phase::Up {
                    s.rail.drag = None;
                }
                tx.live_only();
                return;
            }
            match drag.phase {
                Phase::Down => {
                    let Some(captured) = s.chats.get(&session_drag).map(|c| c.rail.clone()) else {
                        return;
                    };
                    if captured.len() <= 1 {
                        return;
                    }
                    let idx = rail::turn_at_ratio(ratio_from_y(drag.y, drag.h), captured.len());
                    jump_to_turn(s, &session_drag, &captured, idx, tx);
                    s.rail.drag = Some(RailDrag {
                        turns: captured,
                        at: idx,
                    });
                    color_transition(tx);
                }
                Phase::Move => {
                    let Some(len) = s.rail.drag.as_ref().map(|d| d.turns.len()) else {
                        tx.live_only();
                        return;
                    };
                    let idx = rail::turn_at_ratio(ratio_from_y(drag.y, drag.h), len);
                    if s.rail.drag.as_ref().is_some_and(|d| d.at != idx) {
                        let captured = s.rail.drag.as_ref().unwrap().turns.clone();
                        if let Some(d) = s.rail.drag.as_mut() {
                            d.at = idx;
                        }
                        jump_to_turn(s, &session_drag, &captured, idx, tx);
                    } else {
                        tx.live_only();
                    }
                }
                Phase::Up => {
                    if s.rail.drag.take().is_some() {
                        s.rail.scrolling = true;
                        s.rail.idle_pending = true;
                        s.rail.idle_at = None;
                        tx.wake_after_key(IDLE_WAKE, std::time::Duration::ZERO);
                        color_transition(tx);
                    } else {
                        tx.live_only();
                    }
                }
            }
        })
        .on_key(move |s: &mut State, ev, tx| {
            let Some(turns) = s.chats.get(&session_key).map(|c| c.rail.clone()) else {
                return false;
            };
            if turns.len() <= 1 {
                return false;
            }
            let last = turns.len() - 1;
            let cur = rail::turn_at_ratio(s.rail.thumb.get(), turns.len());
            let target = match ev.key {
                Key::Up => cur.saturating_sub(1),
                Key::Down => (cur + 1).min(last),
                Key::Home => 0,
                Key::End => last,
                _ => return false,
            };
            s.rail.hover_turn = None;
            jump_to_turn(s, &session_key, &turns, target, tx);
            true
        })
        .child(track);

    let mut stack = col().w(TOUCH_W).items_center();
    if has_more {
        let dots = col()
            .key("rail-earlier-indicator")
            .pb(DOTS_GAP_BELOW)
            .gap(2.0)
            .items_center()
            .child(
                el().size(2.0, 2.0)
                    .radius(1.0)
                    .fill(theme.muted.alpha(0.4 * alpha_scale)),
            )
            .child(
                el().size(2.0, 2.0)
                    .radius(1.0)
                    .fill(theme.muted.alpha(0.6 * alpha_scale)),
            )
            .child(
                el().size(2.0, 2.0)
                    .radius(1.0)
                    .fill(theme.muted.alpha(0.8 * alpha_scale)),
            );
        stack = stack.child(dots);
    }
    stack = stack.child(slider);

    let dots_h = if has_more { 16.0 } else { 0.0 };
    let total_h = dots_h + track_h;
    let vh = if s.rail.viewport_h > 0.0 {
        s.rail.viewport_h
    } else {
        total_h
    };
    let rail_top = ((vh - total_h) * 0.5).max(0.0);
    let track_top_in_viewport = rail_top + dots_h;

    let mut wrap = col()
        .key(format!("rail-layer-{session_id}"))
        .pin(Some(RAIL_LEFT), Some(rail_top), None, None)
        .w(TOUCH_W)
        .child(stack);

    if hovered || dragging {
        let bubble_center_y = track_top_in_viewport + shown_ratio * track_h;
        let max_bubble_top = (vh - BUBBLE_EST_H - BUBBLE_MARGIN).max(BUBBLE_MARGIN);
        let bubble_top =
            (bubble_center_y - BUBBLE_EST_H * 0.5).clamp(BUBBLE_MARGIN, max_bubble_top) - rail_top;

        for &(turn_idx, ratio) in &marks {
            let label_y = dots_h + ratio * track_h;
            let label_abs_y = rail_top + label_y;
            if (label_abs_y - (rail_top + bubble_top + BUBBLE_EST_H * 0.5)).abs()
                < DAY_BUBBLE_CLEARANCE
            {
                continue;
            }
            let day_text = time::day_short(&turns[turn_idx].at, today);
            if day_text.is_empty() {
                continue;
            }
            wrap = wrap.child(
                // On its own ground: it lies over the chat's text.
                row()
                    .h(DAY_LABEL_H)
                    .px(6.0)
                    .center_y()
                    .radius(radius::S)
                    .fill(theme.raised)
                    .pin(
                        Some(TOUCH_W + LABEL_GAP_RIGHT),
                        Some(label_y - DAY_LABEL_H * 0.5),
                        None,
                        None,
                    )
                    .child(
                        text(day_text)
                            .font(theme.text(size::TINY, 500.0))
                            .color(theme.muted)
                            .nowrap(),
                    ),
            );
        }

        let turn = &turns[shown_turn];
        let day = time::day_label(&turn.at, today);
        let clock = time::clock(&turn.at);
        let when = match (day.is_empty(), clock.is_empty()) {
            (false, false) => format!("{day}, {clock}"),
            (false, true) => day,
            (true, false) => clock,
            (true, true) => String::new(),
        };
        let mut meta = format!("{} / {n}", shown_turn + 1);
        if has_more && shown_turn <= 1 {
            meta.push_str(" · earlier messages above");
        }
        let mut line1 = row().gap(6.0).center_y();
        if !when.is_empty() {
            line1 = line1.child(
                text(when)
                    .font(theme.text(size::SMALL, 500.0))
                    .color(theme.fg)
                    .nowrap(),
            );
        }
        line1 = line1.child(
            text(meta)
                .font(theme.text(size::TINY, 400.0))
                .font_features([(*b"tnum", 1)])
                .color(theme.faint)
                .nowrap(),
        );
        let mut bubble = col()
            .key("rail-tooltip")
            .pin(
                Some(TOUCH_W + LABEL_GAP_RIGHT),
                Some(bubble_top),
                None,
                None,
            )
            .px(10.0)
            .py(6.0)
            .gap(2.0)
            .radius(radius::M)
            .fill(theme.raised)
            .border(1.0, theme.hairline)
            .shadow(
                8.0,
                28.0,
                Color::srgb_u8(0, 0, 0).alpha(if theme.dark { 0.5 } else { 0.18 }),
            )
            .child(line1);
        if !turn.preview.is_empty() {
            bubble = bubble.child(
                text(turn.preview.clone())
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.muted)
                    .nowrap(),
            );
        }
        wrap = wrap.child(bubble);
    }

    Some(wrap)
}
