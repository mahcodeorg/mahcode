//! Drag-to-reorder state and geometry for sidebar bot rows.
//! Follows `frontend/src/components/sidebar/useDragReorder.ts`, `DropLine.tsx` and
//! `BotSection.tsx` / `BotsSidebarView.tsx`.

use rune::Tx;

use super::super::State;
use super::menu::known_bot_ids;
use crate::model::sidebar::order::{DropPlace, OrderMove};

/// Movement threshold before a pointer press becomes a drag, so normal clicks still select.
pub const DRAG_THRESHOLD: f32 = 6.0;
const EDGE_TOP: f32 = 88.0;
const EDGE_BOTTOM_MARGIN: f32 = 56.0;
const AUTO_SCROLL_STEP: f64 = 10.0;

#[derive(Clone, Debug, PartialEq)]
pub struct BotDragState {
    /// `"section:personal"` or `"bots:<project_id>"`.
    pub section_key: String,
    pub bot_id: String,
    /// Snapshot of visible ids in this section when the drag began.
    pub start_ids: Vec<String>,
    pub from_index: usize,
    pub row_height: f32,
    pub dy: f32,
    pub target_index: usize,
    pub drop_move: Option<OrderMove>,
}

/// Computes the target slot index and resulting [`OrderMove`] from vertical drag travel.
pub fn compute_target(
    from_index: usize,
    start_ids: &[String],
    dy: f32,
    row_height: f32,
) -> (usize, Option<OrderMove>) {
    if start_ids.len() <= 1 || from_index >= start_ids.len() {
        return (from_index, None);
    }
    let step = row_height.max(1.0);
    let max_idx = (start_ids.len() - 1) as f32;
    let target = (from_index as f32 + dy / step).round().clamp(0.0, max_idx) as usize;
    if target == from_index {
        return (from_index, None);
    }
    let place = if target < from_index {
        DropPlace::Before
    } else {
        DropPlace::After
    };
    (
        target,
        Some(OrderMove {
            id: start_ids[from_index].clone(),
            target_id: start_ids[target].clone(),
            place,
        }),
    )
}

/// Visual Y offset for a row while a drag is active in its section.
pub fn row_shift_y(drag: &BotDragState, section_key: &str, bot_id: &str) -> f32 {
    if drag.section_key != section_key {
        return 0.0;
    }
    if drag.bot_id == bot_id {
        return drag.dy;
    }
    let Some(idx) = drag.start_ids.iter().position(|id| id == bot_id) else {
        return 0.0;
    };
    if drag.from_index < drag.target_index && idx > drag.from_index && idx <= drag.target_index {
        -drag.row_height
    } else if drag.from_index > drag.target_index
        && idx >= drag.target_index
        && idx < drag.from_index
    {
        drag.row_height
    } else {
        0.0
    }
}

/// Which edge of `bot_id` shows the drop indicator line, if any.
pub fn drop_place_for(drag: &BotDragState, section_key: &str, bot_id: &str) -> Option<DropPlace> {
    if drag.section_key != section_key {
        return None;
    }
    drag.drop_move
        .as_ref()
        .filter(|m| m.target_id == bot_id)
        .map(|m| m.place)
}

/// Returns the section key (`"section:personal"` or `"bots:<project_id>"`) a bot currently
/// belongs to, if it exists in `state`.
fn bot_section_of(state: &State, bot_id: &str) -> Option<String> {
    let bot = state.bots.iter().find(|b| b.id == bot_id)?;
    Some(if bot.personal() {
        "section:personal".to_owned()
    } else {
        format!("bots:{}", bot.details.project_id)
    })
}

impl State {
    pub fn begin_bot_drag(
        &mut self,
        section_key: String,
        bot_id: String,
        start_ids: Vec<String>,
        row_height: f32,
    ) {
        if start_ids.len() <= 1 {
            return;
        }
        let Some(from_index) = start_ids.iter().position(|id| id == &bot_id) else {
            return;
        };
        self.sidebar.menu = None;
        self.sidebar.drag = Some(BotDragState {
            section_key,
            bot_id,
            start_ids,
            from_index,
            row_height: row_height.max(36.0),
            dy: 0.0,
            target_index: from_index,
            drop_move: None,
        });
    }

    pub fn update_bot_drag(&mut self, dy: f32, window_y: f32, window_h: f32, tx: &mut Tx) {
        let Some(drag) = self.sidebar.drag.as_mut() else {
            return;
        };
        drag.dy = dy;
        let (target_index, drop_move) =
            compute_target(drag.from_index, &drag.start_ids, dy, drag.row_height);
        drag.target_index = target_index;
        drag.drop_move = drop_move;

        // Auto-scroll the sidebar list near the top or bottom edges.
        if window_y < EDGE_TOP {
            tx.scroll_by_f64("sidebar-scroll", None, Some(-AUTO_SCROLL_STEP));
            tx.drag_repeat_next_frame();
        } else if window_h > 0.0 && window_y > window_h - EDGE_BOTTOM_MARGIN {
            tx.scroll_by_f64("sidebar-scroll", None, Some(AUTO_SCROLL_STEP));
            tx.drag_repeat_next_frame();
        }
    }

    pub fn finish_bot_drag(&mut self, cancelled: bool, reduced_motion: bool, tx: &mut Tx) {
        let Some(drag) = self.sidebar.drag.take() else {
            return;
        };
        if cancelled {
            return;
        }
        let Some(mv) = drag.drop_move else {
            return;
        };
        // Guard against live updates that removed or moved either bot mid-drag.
        if bot_section_of(self, &mv.id).as_deref() != Some(drag.section_key.as_str())
            || bot_section_of(self, &mv.target_id).as_deref() != Some(drag.section_key.as_str())
        {
            return;
        }
        let known = known_bot_ids(self);
        if !reduced_motion {
            tx.animated();
        }
        self.move_bot(mv, known);
    }
}
