use std::sync::atomic::{AtomicUsize, Ordering};

use chrono::TimeDelta;

use super::*;

/// A release source that counts requests and records their headers.
async fn source(
    tag: &'static str,
) -> (String, Arc<AtomicUsize>, Arc<std::sync::Mutex<Vec<String>>>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (count, headers_seen) = (hits.clone(), seen.clone());
    let app = Router::new().route(
        "/latest",
        get(move |headers: axum::http::HeaderMap| {
            count.fetch_add(1, Ordering::SeqCst);
            headers_seen
                .lock()
                .unwrap()
                .extend(headers.keys().map(|k| k.to_string()));
            async move { Json(serde_json::json!({ "tag_name": tag })) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/latest", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (url, hits, seen)
}

fn db() -> Database {
    Database::open_in_memory().unwrap()
}

#[tokio::test]
async fn asks_at_most_once_a_day_and_sends_only_the_request() {
    let db = db();
    let (url, hits, seen) = source("v99.0.0").await;
    let now = Utc::now();

    check_if_due(&db, &url, now).await.unwrap();
    check_if_due(&db, &url, now + TimeDelta::hours(23)).await.unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    check_if_due(&db, &url, now + TimeDelta::hours(25)).await.unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 2);

    let found = status(&Saved::load(&db), "1.0.0", InstallKind::Release);
    assert_eq!(found.available.as_deref(), Some("99.0.0"));
    assert_eq!(found.command, "mahcode update");
    let mut headers = seen.lock().unwrap().clone();
    headers.sort();
    headers.dedup();
    assert_eq!(headers, ["accept", "host", "user-agent"]);
}

#[tokio::test]
async fn turned_off_it_asks_nothing_and_shows_nothing() {
    let db = db();
    let (url, hits, _) = source("v99.0.0").await;
    let saved = Saved {
        enabled: false,
        latest: Some("v99.0.0".into()),
        checked_at: None,
    };
    saved.save(&db).unwrap();

    check_if_due(&db, &url, Utc::now()).await.unwrap();

    assert_eq!(hits.load(Ordering::SeqCst), 0);
    assert_eq!(status(&Saved::load(&db), "1.0.0", InstallKind::Source).available, None);
}

#[tokio::test]
async fn a_failed_check_is_not_retried_the_same_day() {
    let db = db();
    let now = Utc::now();
    check_if_due(&db, "http://127.0.0.1:1/latest", now).await.unwrap();
    assert_eq!(Saved::load(&db).checked_at, Some(now));
    assert!(!Saved::load(&db).due(now + TimeDelta::hours(1)));
}

#[test]
fn the_same_or_an_older_release_is_not_news() {
    let saved = Saved {
        latest: Some("v1.6.0".into()),
        ..Saved::default()
    };
    assert_eq!(status(&saved, "1.6.0", InstallKind::Release).available, None);
    assert_eq!(status(&saved, "1.7.0", InstallKind::Release).available, None);
    assert!(disabled_by_env(Some("0")));
    assert!(!disabled_by_env(None));
}
