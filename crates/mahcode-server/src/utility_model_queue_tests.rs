//! One utility queue per test server.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};

use mahcode_agent::utility_queue::{DEFAULT_UTILITY_CONCURRENCY, UtilityQueue};

use crate::{AppState, Database};

type Queues = Mutex<HashMap<usize, (Weak<Database>, Arc<UtilityQueue>)>>;

static QUEUES: LazyLock<Queues> = LazyLock::new(Mutex::default);

pub(crate) fn of(state: &AppState) -> Arc<UtilityQueue> {
    let mut queues = QUEUES.lock().unwrap_or_else(|e| e.into_inner());
    queues.retain(|_, (db, _)| db.strong_count() > 0);
    let (_, queue) = queues
        .entry(Arc::as_ptr(&state.db) as usize)
        .or_insert_with(|| {
            (
                Arc::downgrade(&state.db),
                UtilityQueue::new(DEFAULT_UTILITY_CONCURRENCY),
            )
        });
    Arc::clone(queue)
}
