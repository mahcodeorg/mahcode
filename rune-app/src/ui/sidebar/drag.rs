//! Drag-to-reorder for sidebar bot rows: within Personal or within one project, as the web
//! allows (`frontend/src/components/sidebar/useDragReorder.ts`, `BotSection.tsx`,
//! `BotsSidebarView.tsx`). Instead of the web's native drag image and drop line, the row is
//! lifted and follows the pointer, its neighbours slide aside and a landing slot shows where it
//! will go.
//!
//! Every move re-reads where the rows are laid out, so scrolling, rows of different heights and
//! an order or list changed by someone else need no bookkeeping of their own.

use rune::{Drag, Phase, Tx};

use super::super::State;
use super::Tab;
use super::menu::{known_bot_ids, section_bot_ids};
use crate::model::sidebar::order::{DropPlace, OrderMove};

/// Pointer travel before a mouse press becomes a drag, so a click still selects.
pub const DRAG_THRESHOLD: f32 = 6.0;
/// The same for a finger that has already held still long enough.
const TOUCH_THRESHOLD: f32 = 8.0;
/// Depth of the zones at the list's top and bottom that scroll it.
const EDGE: f32 = 48.0;
const MAX_STEP: f32 = 14.0;
/// How far past the first and last row the lifted row may be pulled.
const OVERSHOOT: f32 = 10.0;

pub const SCROLL_KEY: &str = "sidebar-scroll";

pub fn wrap_key(bot_id: &str) -> String {
    format!("bot-wrap-{bot_id}")
}

/// Where one row of the section is laid out, in window points.
#[derive(Clone, Debug, PartialEq)]
pub struct RowBox {
    pub id: String,
    pub top: f32,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BotDragState {
    /// `"section:personal"` or `"bots:<project_id>"`.
    pub section_key: String,
    pub bot_id: String,
    /// The pointer's distance below the row's top at the press.
    pub grab: f32,
    pub start: [f32; 2],
    pub pointer: [f32; 2],
    /// False while a finger holds the row without having moved it.
    pub moved: bool,
    /// The section as last measured, in the order shown.
    pub rows: Vec<RowBox>,
    measuring: Vec<RowBox>,
    /// The lifted row's offset from where it is laid out.
    pub dy: f32,
    pub drop_move: Option<OrderMove>,
}

/// Rows gliding into place after the order changed or a row was let go. For one frame each is
/// held where it was drawn, then it springs home.
#[derive(Clone, Debug, PartialEq)]
pub struct Settle {
    /// `(bot id, offset from where the row is now laid out)`.
    pub offsets: Vec<(String, f32)>,
    /// The row that was let go, which keeps its lifted look on the way.
    pub lifted: Option<String>,
    /// The drop changed the order, so the neighbours are already where they were drawn.
    pub dropped: bool,
}

impl Settle {
    pub fn offset(&self, bot_id: &str) -> Option<f32> {
        self.offsets
            .iter()
            .find(|(id, _)| id == bot_id)
            .map(|(_, y)| *y)
    }
}

/// The slot the row at `from` would take with its top edge at `top`: past a neighbour once the
/// leading edge crosses that neighbour's middle.
pub fn target_slot(rows: &[RowBox], from: usize, top: f32) -> usize {
    let Some(row) = rows.get(from) else {
        return from;
    };
    let bottom = top + row.height;
    let middle = |r: &RowBox| r.top + r.height / 2.0;
    if top > row.top {
        rows.iter()
            .rposition(|r| middle(r) < bottom)
            .map_or(from, |i| i.max(from))
    } else {
        rows.iter()
            .position(|r| middle(r) > top)
            .map_or(from, |i| i.min(from))
    }
}

/// The move that puts the row at `from` into slot `target`.
pub fn move_to(rows: &[RowBox], from: usize, target: usize) -> Option<OrderMove> {
    if from == target {
        return None;
    }
    Some(OrderMove {
        id: rows.get(from)?.id.clone(),
        target_id: rows.get(target)?.id.clone(),
        place: if target < from {
            DropPlace::Before
        } else {
            DropPlace::After
        },
    })
}

impl BotDragState {
    fn origin(&self) -> Option<usize> {
        self.rows.iter().position(|r| r.id == self.bot_id)
    }

    fn target_index(&self) -> Option<usize> {
        let from = self.origin()?;
        Some(match &self.drop_move {
            Some(mv) => self.rows.iter().position(|r| r.id == mv.target_id)?,
            None => from,
        })
    }

    /// Where the landing slot is, as `(offset below the first row, height)`.
    pub fn slot(&self) -> Option<(f32, f32)> {
        if !self.moved {
            return None;
        }
        let from = self.origin()?;
        let target = self.target_index()?;
        let height = self.rows[from].height;
        let at = &self.rows[target];
        let top = if target > from {
            at.top + at.height - height
        } else {
            at.top
        };
        Some((top - self.rows.first()?.top, height))
    }

    /// How far `bot_id` stands from where it is laid out.
    pub fn shift(&self, bot_id: &str) -> f32 {
        if bot_id == self.bot_id {
            return self.dy;
        }
        let (Some(from), Some(target)) = (self.origin(), self.target_index()) else {
            return 0.0;
        };
        let Some(idx) = self.rows.iter().position(|r| r.id == bot_id) else {
            return 0.0;
        };
        let gap = self
            .rows
            .windows(2)
            .next()
            .map_or(0.0, |w| w[1].top - w[0].top - w[0].height);
        let room = self.rows[from].height + gap;
        if idx > from && idx <= target {
            -room
        } else if idx < from && idx >= target {
            room
        } else {
            0.0
        }
    }

    /// Takes the rows as just measured and follows the pointer.
    fn follow(&mut self) {
        let Some(from) = self.origin() else {
            self.dy = 0.0;
            self.drop_move = None;
            return;
        };
        if !self.moved {
            return;
        }
        let row = self.rows[from].clone();
        let first = self.rows[0].top;
        let last = self.rows.last().map_or(first, |r| r.top + r.height);
        let top =
            (self.pointer[1] - self.grab).clamp(first - OVERSHOOT, last - row.height + OVERSHOOT);
        self.dy = top - row.top;
        let target = target_slot(&self.rows, from, top);
        self.drop_move = move_to(&self.rows, from, target);
    }

    /// How far to scroll this frame, for a pointer near an edge of the list `view` that the
    /// section runs past.
    fn scroll_step(&self, view: [f32; 4]) -> f32 {
        let (Some(first), Some(last)) = (self.rows.first(), self.rows.last()) else {
            return 0.0;
        };
        let (top, bottom) = (view[1], view[1] + view[3]);
        let speed = |depth: f32| 2.0 + MAX_STEP * (depth / EDGE).clamp(0.0, 1.0);
        let y = self.pointer[1];
        if self.moved && y < top + EDGE && y < self.start[1] && first.top < top {
            -speed(top + EDGE - y)
        } else if self.moved
            && y > bottom - EDGE
            && y > self.start[1]
            && last.top + last.height > bottom
        {
            speed(y - (bottom - EDGE))
        } else {
            0.0
        }
    }
}

/// One gesture on a row: a mouse drag, or (`held`) a finger that stayed long enough.
pub fn gesture(s: &mut State, drag: &mut Drag, tx: &mut Tx, row: (&str, &str), held: bool) {
    // A finger scrolls the list unless it first holds still; only then does it move a row.
    if drag.touch() != held {
        return;
    }
    let (section_key, bot_id) = row;
    let pointer = drag.window;
    let mine = s.sidebar.drag.as_ref().is_some_and(|d| d.bot_id == bot_id);
    match drag.phase {
        Phase::Down => {
            if held {
                s.begin_bot_drag(section_key, bot_id, drag.start_y, pointer, false, tx);
            }
        }
        Phase::Move => {
            let travel = drag.dx.hypot(drag.dy);
            if !mine {
                if !held && travel >= DRAG_THRESHOLD {
                    let start = [pointer[0] - drag.dx, pointer[1] - drag.dy];
                    s.begin_bot_drag(section_key, bot_id, drag.start_y, start, true, tx);
                    s.drag_to(pointer, tx);
                }
                return;
            }
            if let Some(state) = &mut s.sidebar.drag
                && held
                && travel >= TOUCH_THRESHOLD
            {
                state.moved = true;
            }
            s.drag_to(pointer, tx);
        }
        Phase::Up => {
            if !mine {
                return;
            }
            let moved = s.sidebar.drag.as_ref().is_some_and(|d| d.moved);
            if moved {
                s.finish_bot_drag(drag.cancelled || drag.escaped, tx);
            } else {
                s.sidebar.drag = None;
                if !drag.cancelled {
                    s.open_bot_menu(
                        bot_id.to_owned(),
                        super::super::kit::MenuAnchor::Point(pointer),
                        Some(format!("bot-{bot_id}")),
                    );
                }
            }
        }
    }
}

impl State {
    fn begin_bot_drag(
        &mut self,
        section_key: &str,
        bot_id: &str,
        grab: f32,
        start: [f32; 2],
        moved: bool,
        tx: &mut Tx,
    ) {
        self.sidebar.menu = None;
        self.sidebar.settle = None;
        self.sidebar.drag = Some(BotDragState {
            section_key: section_key.to_owned(),
            bot_id: bot_id.to_owned(),
            grab,
            start,
            pointer: start,
            moved,
            rows: Vec::new(),
            measuring: Vec::new(),
            dy: 0.0,
            drop_move: None,
        });
        self.measure_drag(tx);
    }

    fn drag_to(&mut self, pointer: [f32; 2], tx: &mut Tx) {
        if let Some(drag) = &mut self.sidebar.drag {
            drag.pointer = pointer;
            self.measure_drag(tx);
        }
    }

    /// Reads where the section's rows are now, then follows the pointer. Also called when the
    /// list scrolls under a pointer that stands still.
    pub(super) fn measure_drag(&mut self, tx: &mut Tx) {
        let Some(drag) = &mut self.sidebar.drag else {
            return;
        };
        drag.measuring.clear();
        let bot_id = drag.bot_id.clone();
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id) else {
            self.sidebar.drag = None;
            return;
        };
        for id in section_bot_ids(self, bot) {
            tx.read_layout(wrap_key(&id), move |s: &mut State, rect, _| {
                if let (Some(drag), Some(rect)) = (&mut s.sidebar.drag, rect) {
                    drag.measuring.push(RowBox {
                        id,
                        top: rect[1],
                        height: rect[3],
                    });
                }
            });
        }
        tx.read_layout(SCROLL_KEY, |s: &mut State, view, tx| {
            let Some(drag) = &mut s.sidebar.drag else {
                return;
            };
            drag.rows = std::mem::take(&mut drag.measuring);
            drag.follow();
            let step = view.map_or(0.0, |v| drag.scroll_step(v));
            if step != 0.0 {
                tx.scroll_by_f64(SCROLL_KEY, None, Some(f64::from(step)));
                tx.drag_repeat_next_frame();
            }
        });
    }

    fn finish_bot_drag(&mut self, cancelled: bool, tx: &mut Tx) {
        let Some(drag) = self.sidebar.drag.take() else {
            return;
        };
        let section_of = |id: &str| {
            self.bots.iter().find(|b| b.id == id).map(|b| {
                if self.sidebar.tab == Tab::Bots && !b.personal() {
                    "section:bots".to_owned()
                } else if b.personal() {
                    "section:personal".to_owned()
                } else {
                    format!("bots:{}", b.details.project_id)
                }
            })
        };
        // A live update may have removed or moved either bot since the last measure.
        let mv = drag.drop_move.clone().filter(|mv| {
            !cancelled
                && section_of(&mv.id).as_deref() == Some(drag.section_key.as_str())
                && section_of(&mv.target_id).as_deref() == Some(drag.section_key.as_str())
        });
        let slot = drag.slot();
        let from = match (&mv, slot, drag.origin()) {
            (Some(_), Some((slot_top, _)), Some(from)) => {
                drag.rows[from].top + drag.dy - (drag.rows[0].top + slot_top)
            }
            _ => drag.dy,
        };
        let dropped = mv.is_some();
        if let Some(mv) = mv {
            let known = known_bot_ids(self);
            self.move_bot(mv, known);
        }
        self.settle_rows(
            Settle {
                offsets: vec![(drag.bot_id.clone(), from)],
                lifted: Some(drag.bot_id),
                dropped,
            },
            tx,
        );
    }

    pub(super) fn settle_rows(&mut self, settle: Settle, tx: &mut Tx) {
        self.sidebar.settle = Some(settle);
        // The rows move in layout at once; their offsets carry the motion.
        tx.instant();
        // The first read runs before this change is drawn, the second a frame later.
        tx.read_layout(SCROLL_KEY, |_: &mut State, _, tx| {
            tx.read_layout(SCROLL_KEY, |s: &mut State, _, tx| {
                s.sidebar.settle = None;
                tx.animated();
            });
        });
    }

    /// Moves a bot one step from the menu and slides it and its neighbour into each other's
    /// places.
    pub(super) fn step_bot(&mut self, mv: OrderMove, known: Vec<String>, tx: &mut Tx) {
        let (id, other) = (mv.id.clone(), mv.target_id.clone());
        let down = mv.place == DropPlace::After;
        tx.read_layout(wrap_key(&id), move |_: &mut State, moved, tx| {
            tx.read_layout(wrap_key(&other), move |s: &mut State, passed, tx| {
                let (Some(moved), Some(passed)) = (moved, passed) else {
                    s.move_bot(mv, known);
                    return;
                };
                let gap = if down {
                    passed[1] - moved[1] - moved[3]
                } else {
                    moved[1] - passed[1] - passed[3]
                };
                let (mine, theirs) = if down {
                    (-(passed[3] + gap), moved[3] + gap)
                } else {
                    (passed[3] + gap, -(moved[3] + gap))
                };
                s.move_bot(mv, known);
                s.settle_rows(
                    Settle {
                        offsets: vec![(id, mine), (other, theirs)],
                        lifted: None,
                        dropped: false,
                    },
                    tx,
                );
            });
        });
    }
}
