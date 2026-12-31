//! Completion and attached-session refresh timers.

use rune::{Tx, WakeKey};

use crate::model::subagent::ChildStatus;
use crate::ui::state::{ChildKind, State};

const RELOAD_DELAY_SECS: f64 = 0.25;
const ATTACHED_POLL_SECS: f64 = 4.0;
const CHILD_OVERLAY_WAKE: WakeKey = WakeKey::new(0x6368_696c_646f_u64);

impl State {
    pub(in crate::ui) fn poll_child_overlay(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(top) = self.child_stack.last().cloned() else {
            return false;
        };
        let Some(overlay) = self.child_overlay.as_mut() else {
            return false;
        };
        if let Some(at) = overlay.completed_at.take() {
            // Convert the remaining delay since receipt to the current Rune clock.
            let delay = (RELOAD_DELAY_SECS - at.elapsed().as_secs_f64()).max(0.0);
            overlay.reload_at = Some(clock + delay);
        }
        let mut reload = false;
        let mut poll = false;

        if overlay.reload_at.is_some_and(|due| clock >= due) {
            overlay.reload_at = None;
            reload = true;
        }

        let running = overlay.status(top.status) == ChildStatus::Running;
        if top.kind == ChildKind::Attached && running && overlay.live_events == 0 {
            let due = *overlay.poll_at.get_or_insert(clock + ATTACHED_POLL_SECS);
            if clock >= due {
                overlay.poll_at = Some(clock + ATTACHED_POLL_SECS);
                poll = true;
            }
        } else {
            overlay.poll_at = None;
        }
        if let Some(due) = overlay
            .reload_at
            .into_iter()
            .chain(overlay.poll_at)
            .reduce(f64::min)
        {
            tx.wake_at_key(CHILD_OVERLAY_WAKE, due);
        } else {
            tx.cancel_wake(CHILD_OVERLAY_WAKE);
        }
        if reload || poll {
            self.request_child_page(reload && !poll);
        }
        reload || poll
    }
}
