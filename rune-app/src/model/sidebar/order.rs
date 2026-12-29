//! User-defined ordering of sidebar items by id, ported from `frontend/src/sidebar/order.ts`
//! and `replayMoves` from `frontend/src/workspace/useBotOrder.ts`.

use std::collections::HashSet;

pub use super::tree::sort_by_order;

/// Daemon limit on `bot_order` (`BOT_ORDER_MAX_ITEMS` in `frontend/src/api/uiState.ts` and
/// `crates/mahcode-server/src/db_layouts.rs`).
pub const BOT_ORDER_MAX_ITEMS: usize = 512;

/// Which side of a target item a moved item lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropPlace {
    Before,
    After,
}

/// One relative reorder operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderMove {
    pub id: String,
    pub target_id: String,
    pub place: DropPlace,
}

/// A queued move together with every bot id known to the client in creation order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingMove {
    pub mv: OrderMove,
    pub known: Vec<String>,
}

/// `ids` with one move applied; unchanged when either id is missing or equal.
pub fn apply_move(ids: &[String], mv: &OrderMove) -> Vec<String> {
    if mv.id == mv.target_id
        || !ids.iter().any(|x| x == &mv.id)
        || !ids.iter().any(|x| x == &mv.target_id)
    {
        return ids.to_vec();
    }
    let mut rest: Vec<String> = ids.iter().filter(|x| *x != &mv.id).cloned().collect();
    if let Some(pos) = rest.iter().position(|x| x == &mv.target_id) {
        let insert_at = pos + usize::from(mv.place == DropPlace::After);
        rest.insert(insert_at, mv.id.clone());
    }
    rest
}

/// The move that swaps `id` with its visible neighbour (`delta` `-1` or `1`), or `None` at the
/// end of the list.
pub fn step_move(visible: &[String], id: &str, delta: isize) -> Option<OrderMove> {
    let index = visible.iter().position(|x| x == id)?;
    let target_index = index.checked_add_signed(delta)?;
    let target_id = visible.get(target_index)?;
    Some(OrderMove {
        id: id.to_owned(),
        target_id: target_id.clone(),
        place: if delta < 0 {
            DropPlace::Before
        } else {
            DropPlace::After
        },
    })
}

/// The complete order: the saved ids, then the `known` ids it does not list (in the order
/// given). Saved ids this client does not know are kept so another device's newer item does not
/// lose its place; over `max` they go first.
pub fn full_order(saved: &[String], known: &[String], max: usize) -> Vec<String> {
    let listed: HashSet<&str> = saved.iter().map(String::as_str).collect();
    let mut all: Vec<String> = saved.to_vec();
    for id in known {
        if !listed.contains(id.as_str()) {
            all.push(id.clone());
        }
    }
    let mut excess = all.len() as isize - max as isize;
    if excess <= 0 {
        return all;
    }
    let live: HashSet<&str> = known.iter().map(String::as_str).collect();
    all.retain(|id| {
        if live.contains(id.as_str()) {
            return true;
        }
        let drop = excess > 0;
        excess -= 1;
        !drop
    });
    all.truncate(max);
    all
}

/// Replays queued moves on top of `saved`, matching `replayMoves` in `useBotOrder.ts`.
pub fn replay_moves(saved: &[String], pending: &[PendingMove]) -> Vec<String> {
    pending.iter().fold(saved.to_vec(), |order, item| {
        let base = full_order(&order, &item.known, BOT_ORDER_MAX_ITEMS);
        apply_move(&base, &item.mv)
    })
}
