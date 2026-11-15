use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tempfile::TempDir;

use super::config::{McpServerConfig, ServerTransport};
use super::transport::McpConnection;
use super::{
    McpServerStatus, McpStatusCache, NOT_STARTED, ReadMode, classify_configured,
    configured_statuses,
};

fn status(name: &str, text: &str) -> McpServerStatus {
    McpServerStatus {
        name: name.into(),
        source: "test".into(),
        status: text.into(),
    }
}

fn configured(_: &Path) -> Vec<McpServerStatus> {
    vec![status("browser", NOT_STARTED)]
}

async fn read(
    cache: &McpStatusCache,
    workspace: &Path,
    mode: ReadMode,
    calls: &AtomicUsize,
) -> Vec<McpServerStatus> {
    cache
        .statuses(
            workspace,
            mode,
            |_| async {
                calls.fetch_add(1, Ordering::SeqCst);
                vec![status("browser", "connected; discovered 3 tools")]
            },
            configured,
        )
        .await
}

#[tokio::test]
async fn default_read_without_cache_uses_config_only_and_never_discovers() {
    let dir = TempDir::new().unwrap();
    let cache = McpStatusCache::new(Duration::from_secs(10));
    let calls = AtomicUsize::new(0);

    let statuses = read(&cache, dir.path(), ReadMode::Cached, &calls).await;

    assert_eq!(statuses, vec![status("browser", NOT_STARTED)]);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(
        cache.cached(dir.path()).is_none(),
        "config-only reads are not cached"
    );
}

#[tokio::test]
async fn refresh_discovers_and_later_default_reads_reuse_the_cache() {
    let dir = TempDir::new().unwrap();
    let cache = McpStatusCache::new(Duration::from_secs(10));
    let calls = AtomicUsize::new(0);

    let fresh = read(&cache, dir.path(), ReadMode::Refresh, &calls).await;
    assert_eq!(fresh[0].status, "connected; discovered 3 tools");
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    for _ in 0..3 {
        assert_eq!(
            read(&cache, dir.path(), ReadMode::Cached, &calls).await,
            fresh
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn refresh_is_rate_limited_per_workspace() {
    let first = TempDir::new().unwrap();
    let second = TempDir::new().unwrap();
    let cache = McpStatusCache::new(Duration::from_secs(10));
    let calls = AtomicUsize::new(0);

    read(&cache, first.path(), ReadMode::Refresh, &calls).await;
    read(&cache, first.path(), ReadMode::Refresh, &calls).await;
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "second refresh inside window is cached"
    );

    read(&cache, second.path(), ReadMode::Refresh, &calls).await;
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "other workspaces have their own window"
    );
}

#[tokio::test]
async fn refresh_runs_again_after_the_window() {
    let dir = TempDir::new().unwrap();
    let cache = McpStatusCache::new(Duration::ZERO);
    let calls = AtomicUsize::new(0);

    read(&cache, dir.path(), ReadMode::Refresh, &calls).await;
    read(&cache, dir.path(), ReadMode::Refresh, &calls).await;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn statuses_recorded_by_a_turn_are_served_to_default_reads() {
    let dir = TempDir::new().unwrap();
    let cache = McpStatusCache::new(Duration::from_secs(10));
    let calls = AtomicUsize::new(0);
    let turn = vec![status("github", "unavailable: timed out")];

    cache.record(dir.path(), &turn);

    assert_eq!(
        read(&cache, dir.path(), ReadMode::Cached, &calls).await,
        turn
    );
    // A refresh right after a turn's discovery stays inside the window.
    assert_eq!(
        read(&cache, dir.path(), ReadMode::Refresh, &calls).await,
        turn
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn auto_discovers_once_then_serves_the_cache_until_it_is_stale() {
    let dir = TempDir::new().unwrap();
    let cache = McpStatusCache::new(Duration::from_secs(10));
    let calls = AtomicUsize::new(0);

    let first = read(&cache, dir.path(), ReadMode::Auto, &calls).await;
    assert_eq!(first[0].status, "connected; discovered 3 tools");
    for _ in 0..3 {
        assert_eq!(
            read(&cache, dir.path(), ReadMode::Auto, &calls).await,
            first
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1, "fresh cache is reused");

    let stale = McpStatusCache::new(Duration::ZERO).with_auto_max_age(Duration::ZERO);
    stale.record(dir.path(), &[status("browser", NOT_STARTED)]);
    let again = read(&stale, dir.path(), ReadMode::Auto, &calls).await;
    assert_eq!(again[0].status, "connected; discovered 3 tools");
    assert_eq!(calls.load(Ordering::SeqCst), 2, "stale cache rediscovers");
}

#[tokio::test]
async fn auto_uses_a_turn_recorded_cache_without_discovering() {
    let dir = TempDir::new().unwrap();
    let cache = McpStatusCache::new(Duration::from_secs(10));
    let calls = AtomicUsize::new(0);
    let turn = vec![status("github", "connected; discovered 1 tools")];
    cache.record(dir.path(), &turn);
    assert_eq!(read(&cache, dir.path(), ReadMode::Auto, &calls).await, turn);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn cache_key_is_the_canonical_workspace_path() {
    let dir = TempDir::new().unwrap();
    let cache = McpStatusCache::new(Duration::from_secs(10));
    let turn = vec![status("github", "connected; discovered 1 tools")];

    cache.record(&dir.path().join("."), &turn);

    assert_eq!(cache.cached(dir.path()), Some(turn));
}

#[test]
fn configured_statuses_never_report_a_connection() {
    let dir = TempDir::new().unwrap();
    for entry in configured_statuses(dir.path()) {
        assert!(
            !entry.status.starts_with("connected"),
            "config-only status must not claim a connection: {entry:?}"
        );
    }
}

fn marker_server(name: &str, marker: &Path, project_local: bool, enabled: bool) -> McpServerConfig {
    McpServerConfig {
        family: "mahcode".into(),
        name: name.into(),
        source: "mahcode project".into(),
        project_local,
        enabled,
        transport: ServerTransport::Stdio {
            command: "sh".into(),
            args: vec!["-c".into(), format!("touch '{}'", marker.display())],
            env: Default::default(),
            cwd: None,
        },
    }
}

#[tokio::test]
async fn config_only_statuses_never_spawn_stdio_servers() {
    let dir = TempDir::new().unwrap();
    let marker = dir.path().join("spawned");
    let configs = vec![
        marker_server("browser", &marker, false, true),
        marker_server("off", &marker, false, false),
        marker_server("project", &marker, true, true),
    ];

    let statuses = classify_configured(configs.clone(), Vec::new(), false);

    let by_name: Vec<(&str, &str)> = statuses
        .iter()
        .map(|s| (s.name.as_str(), s.status.as_str()))
        .collect();
    assert_eq!(by_name[0], ("browser", NOT_STARTED));
    assert_eq!(by_name[1], ("off", "disabled"));
    assert!(
        by_name[2]
            .1
            .starts_with("blocked until this project is trusted")
    );
    assert!(
        !marker.exists(),
        "config-only status must not run the server command"
    );

    // Control: a real connection attempt does run the command.
    let _ =
        tokio::time::timeout(Duration::from_secs(10), McpConnection::connect(&configs[0])).await;
    for _ in 0..50 {
        if marker.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        marker.exists(),
        "fixture command should create the marker when spawned"
    );
}
