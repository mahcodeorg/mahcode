//! What the live stream says about the steps of the agent's answers: which one is arriving,
//! whether it is still thinking, and how long each took. The daemon stores none of it, so it is
//! kept here, as the web app's reducer keeps `streaming`, `thinkingDone` and `durationMs`.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub started_ms: i64,
    /// Set when the next step or the end of the turn closed it.
    pub duration_ms: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct Steps {
    pub timed: HashMap<String, Step>,
    open: Option<String>,
    thinking: bool,
}

impl Steps {
    /// Output of step `id` arrived; `thinking` tells which kind. A step that was open before it
    /// is closed.
    pub fn heard(&mut self, id: &str, now_ms: i64, thinking: bool) {
        if self.open.as_deref() != Some(id) {
            self.finish(now_ms);
            self.timed
                .entry(id.to_owned())
                .and_modify(|step| step.duration_ms = None)
                .or_insert(Step {
                    started_ms: now_ms,
                    duration_ms: None,
                });
            self.open = Some(id.to_owned());
        }
        self.thinking = thinking;
    }

    /// The open step is over now.
    pub fn finish(&mut self, now_ms: i64) {
        if let Some(step) = self.open.take().and_then(|id| self.timed.get_mut(&id)) {
            step.duration_ms = Some((now_ms - step.started_ms).max(0));
        }
    }

    /// The open step is closed without knowing how long it took: its end was not seen.
    pub fn lose(&mut self) {
        self.open = None;
    }

    pub fn open(&self) -> Option<&str> {
        self.open.as_deref()
    }

    pub fn is_thinking(&self, id: &str) -> bool {
        self.thinking && self.open() == Some(id)
    }

    pub fn duration_ms(&self, id: &str) -> Option<i64> {
        self.timed.get(id).and_then(|step| step.duration_ms)
    }
}

#[cfg(test)]
#[path = "steps_tests.rs"]
mod tests;
