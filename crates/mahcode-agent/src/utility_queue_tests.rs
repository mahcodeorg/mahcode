//! Paused-time tests of the utility call queue, with fake providers.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use mahcode_core::{Message, SessionId};
use mahcode_provider::{BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk};
use tokio::task::JoinHandle;

use super::{Removed, Urgency, UtilityQueue};
use crate::retry::RetryPolicy;
use crate::runner::CancellationToken;
use crate::utility::{UtilityCall, UtilityError, UtilityEvent, UtilityReply};

/// Answers after `takes`, counting the requests in flight.
#[derive(Default)]
struct Slow {
    takes: Duration,
    /// The first requests fail this many times.
    failures: AtomicUsize,
    panics: bool,
    now: AtomicUsize,
    most: AtomicUsize,
}

struct InFlight<'a>(&'a AtomicUsize);

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[async_trait]
impl LlmProvider for Slow {
    fn provider_name(&self) -> &'static str {
        "slow"
    }

    async fn stream(&self, _: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        let _in_flight = InFlight(&self.now);
        self.most.fetch_max(now, Ordering::SeqCst);
        tokio::time::sleep(self.takes).await;
        assert!(!self.panics, "provider panicked");
        if self
            .failures
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            return Err(ProviderError::ApiError {
                status: 503,
                message: "overloaded".into(),
            });
        }
        Ok(Box::pin(futures_util::stream::iter(vec![
            Ok(StreamChunk::Content("done".into())),
            Ok(StreamChunk::Done(None)),
        ])))
    }
}

fn slow(takes: u64) -> Arc<Slow> {
    Arc::new(Slow {
        takes: Duration::from_secs(takes),
        ..Default::default()
    })
}

fn call(provider: &Arc<Slow>, queue: &Arc<UtilityQueue>) -> UtilityCall {
    UtilityCall::new(
        Arc::clone(provider) as Arc<dyn LlmProvider>,
        "model",
        vec![Message::user(SessionId::new(), "hi")],
    )
    .in_queue(Arc::clone(queue))
}

fn spawn(call: UtilityCall) -> JoinHandle<Result<UtilityReply, UtilityError>> {
    tokio::spawn(call.run(|_| {}))
}

/// Let every spawned task run until it is blocked.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(1)).await;
}

type Order = Arc<Mutex<Vec<&'static str>>>;

/// Queue for a slot and record `name` when it is granted.
async fn waiter(
    queue: &Arc<UtilityQueue>,
    order: &Order,
    name: &'static str,
    urgency: Urgency,
) -> JoinHandle<()> {
    let (queue, order) = (Arc::clone(queue), Arc::clone(order));
    let task = tokio::spawn(async move {
        let _permit = queue.acquire(SessionId::new(), urgency).await.unwrap();
        order.lock().unwrap().push(name);
        tokio::time::sleep(Duration::from_secs(1)).await;
    });
    settle().await;
    task
}

async fn finish(tasks: Vec<JoinHandle<()>>) {
    for task in tasks {
        task.await.unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn ten_jobs_never_exceed_the_limit() {
    let queue = UtilityQueue::new(3);
    let provider = slow(5);
    let calls: Vec<_> = (0..10)
        .map(|_| spawn(call(&provider, &queue).urgency(Urgency::waiting())))
        .collect();
    for task in calls {
        task.await.unwrap().unwrap();
    }
    assert_eq!(provider.most.load(Ordering::SeqCst), 3);
    assert_eq!((queue.running(), queue.queued()), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn waiting_calls_go_first_and_each_group_in_arrival_order() {
    let queue = UtilityQueue::new(1);
    let order = Order::default();
    let tasks = vec![
        waiter(&queue, &order, "holder", Urgency::waiting()).await,
        waiter(&queue, &order, "background 1", Urgency::background()).await,
        waiter(&queue, &order, "waiting 1", Urgency::waiting()).await,
        waiter(&queue, &order, "background 2", Urgency::background()).await,
        waiter(&queue, &order, "waiting 2", Urgency::waiting()).await,
    ];
    finish(tasks).await;
    assert_eq!(
        *order.lock().unwrap(),
        ["holder", "waiting 1", "waiting 2", "background 1", "background 2"]
    );
}

#[tokio::test(start_paused = true)]
async fn background_calls_leave_one_slot_free() {
    let queue = UtilityQueue::new(3);
    let provider = slow(60);
    // Unmarked calls are background ones, and still take a slot.
    let tasks: Vec<_> = (0..5).map(|_| spawn(call(&provider, &queue))).collect();
    settle().await;
    assert_eq!((queue.running(), queue.queued()), (2, 3));
    let urgent = spawn(call(&provider, &queue).urgency(Urgency::waiting()));
    settle().await;
    assert_eq!((queue.running(), queue.queued()), (3, 3));
    urgent.await.unwrap().unwrap();
    for task in tasks {
        task.await.unwrap().unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn one_slot_still_lets_background_work_through() {
    let queue = UtilityQueue::new(1);
    let order = Order::default();
    let mut tasks = vec![
        waiter(&queue, &order, "waiting", Urgency::waiting()).await,
        waiter(&queue, &order, "background", Urgency::background()).await,
    ];
    for _ in 0..6 {
        tasks.push(waiter(&queue, &order, "waiting", Urgency::waiting()).await);
    }
    finish(tasks).await;
    assert_eq!(order.lock().unwrap().iter().position(|n| *n == "background"), Some(4));
}

#[tokio::test(start_paused = true)]
async fn a_queued_background_call_moves_up_when_someone_waits() {
    let queue = UtilityQueue::new(1);
    let order = Order::default();
    let moved = Urgency::background();
    let tasks = vec![
        waiter(&queue, &order, "holder", Urgency::waiting()).await,
        waiter(&queue, &order, "background", Urgency::background()).await,
        waiter(&queue, &order, "moved", moved.clone()).await,
    ];
    moved.raise();
    finish(tasks).await;
    assert_eq!(*order.lock().unwrap(), ["holder", "moved", "background"]);
}

#[tokio::test(start_paused = true)]
async fn moving_up_gives_the_reserved_slot_at_once() {
    let queue = UtilityQueue::new(2);
    let order = Order::default();
    let moved = Urgency::background();
    let tasks = vec![
        waiter(&queue, &order, "background", Urgency::background()).await,
        waiter(&queue, &order, "moved", moved.clone()).await,
    ];
    assert_eq!(queue.queued(), 1);
    moved.raise();
    settle().await;
    assert_eq!(*order.lock().unwrap(), ["background", "moved"]);
    finish(tasks).await;
}

#[tokio::test(start_paused = true)]
async fn a_scope_marks_the_calls_made_inside_it() {
    let queue = UtilityQueue::new(2);
    let provider = slow(60);
    let _background = spawn(call(&provider, &queue));
    let scoped = call(&provider, &queue);
    let _waiting = tokio::spawn(Urgency::waiting().scope(scoped.run(|_| {})));
    settle().await;
    assert_eq!(queue.running(), 2);
}

#[tokio::test(start_paused = true)]
async fn cancelling_removes_a_queued_call_at_once() {
    let queue = UtilityQueue::new(1);
    let provider = slow(60);
    let holder = spawn(call(&provider, &queue));
    let token = CancellationToken::new();
    let queued = spawn(call(&provider, &queue).cancel(token.clone()));
    settle().await;
    assert_eq!(queue.queued(), 1);
    token.cancel();
    assert!(matches!(queued.await.unwrap(), Err(UtilityError::Cancelled)));
    assert_eq!(queue.queued(), 0);
    holder.abort();
}

#[tokio::test(start_paused = true)]
async fn a_stopped_or_deleted_chat_leaves_the_queue() {
    let queue = UtilityQueue::new(1);
    let session = SessionId::new();
    let holder = queue
        .acquire(SessionId::new(), Urgency::waiting())
        .await
        .unwrap();
    let queue_one = |urgency: Urgency| {
        let queue = Arc::clone(&queue);
        tokio::spawn(async move { queue.acquire(session, urgency).await.map(|_| ()) })
    };
    let plain = queue_one(Urgency::waiting());
    let survivor = queue_one(Urgency::waiting().outliving_stop());
    settle().await;

    queue.remove_stopped(session);
    assert_eq!(plain.await.unwrap(), Err(Removed));
    assert_eq!(queue.queued(), 1);
    queue.remove_deleted(session);
    assert_eq!(survivor.await.unwrap(), Err(Removed));
    drop(holder);
    assert_eq!(queue.running(), 0);
}

#[tokio::test(start_paused = true)]
async fn failure_panic_and_drop_release_the_slot() {
    let queue = UtilityQueue::new(1);

    let failing = slow(1);
    failing.failures.store(usize::MAX, Ordering::SeqCst);
    let failed = call(&failing, &queue).retry(RetryPolicy::new(0)).run(|_| {}).await;
    assert!(failed.is_err());
    assert_eq!(queue.running(), 0);

    let panicking = Arc::new(Slow {
        panics: true,
        ..Default::default()
    });
    assert!(spawn(call(&panicking, &queue)).await.unwrap_err().is_panic());
    assert_eq!(queue.running(), 0);

    let provider = slow(60);
    let mut running = Box::pin(call(&provider, &queue).run(|_| {}));
    assert!(futures_util::poll!(&mut running).is_pending());
    let mut waiting = Box::pin(call(&provider, &queue).run(|_| {}));
    assert!(futures_util::poll!(&mut waiting).is_pending());
    assert_eq!((queue.running(), queue.queued()), (1, 1));
    drop(waiting);
    assert_eq!(queue.queued(), 0);
    drop(running);
    assert_eq!(queue.running(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_retry_delay_holds_no_slot() {
    let queue = UtilityQueue::new(1);
    let failing = slow(0);
    failing.failures.store(1, Ordering::SeqCst);
    let retried = spawn(call(&failing, &queue));
    settle().await;
    assert_eq!(queue.running(), 0, "the first retry delay is running");
    retried.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn time_in_the_queue_is_not_a_timeout_or_a_retry() {
    let queue = UtilityQueue::new(1);
    let holder = queue
        .acquire(SessionId::new(), Urgency::waiting())
        .await
        .unwrap();
    let provider = slow(1);
    let call = call(&provider, &queue)
        .idle_timeout(Duration::from_secs(5))
        .attempt_timeout(Duration::from_secs(5))
        .retry(RetryPolicy::new(0));
    let task = spawn(call);
    tokio::time::sleep(Duration::from_secs(600)).await;
    drop(holder);
    task.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn only_a_noticeable_wait_is_reported() {
    let queue = UtilityQueue::new(1);
    let report = |takes: u64| {
        let queue = Arc::clone(&queue);
        async move {
            let holder = queue
                .acquire(SessionId::new(), Urgency::waiting())
                .await
                .unwrap();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(takes)).await;
                drop(holder);
            });
            let mut seen = Vec::new();
            call(&slow(0), &queue)
                .run(|event| match event {
                    UtilityEvent::Queued => seen.push("queued"),
                    UtilityEvent::Dequeued => seen.push("dequeued"),
                    _ => {}
                })
                .await
                .unwrap();
            seen
        }
    };
    assert!(report(500).await.is_empty());
    assert_eq!(report(2_000).await, ["queued", "dequeued"]);
    // A long wait is repeated for views opened meanwhile.
    assert_eq!(report(5_000).await, ["queued", "queued", "dequeued"]);
}

#[tokio::test(start_paused = true)]
async fn the_limit_changes_while_calls_wait() {
    let queue = UtilityQueue::new(1);
    let provider = slow(10);
    let tasks: Vec<_> = (0..6)
        .map(|_| spawn(call(&provider, &queue).urgency(Urgency::waiting())))
        .collect();
    settle().await;
    assert_eq!(queue.running(), 1);
    queue.set_limit(4);
    settle().await;
    assert_eq!((queue.running(), queue.queued()), (4, 2));
    queue.set_limit(1);
    // Running calls finish; nothing new starts until under the limit.
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!((queue.running(), queue.queued()), (1, 1));
    for task in tasks {
        task.await.unwrap().unwrap();
    }
    queue.set_limit(0);
    assert_eq!(queue.limit(), 1);
}
