//! The locked browser gate, with a stand-in browser.

use std::sync::{Arc, Mutex};

use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use mahcode_core::{MessageId, SessionId, ToolResult};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::blocks::BlockLog;
use super::browser::{LockedBrowserTool, Tabs};
#[cfg(unix)]
use super::browser::stage_uploads;
use super::tools::Lock;

/// Records what reached the browser; `tab` is where its tab is.
#[derive(Clone, Default)]
struct Fake {
    tab: Arc<Mutex<String>>,
    seen: Arc<Mutex<Vec<Value>>>,
    lands_on: Option<&'static str>,
    name: &'static str,
}

impl AsyncTool for Fake {
    fn name(&self) -> &str {
        self.name
    }
    fn description(&self) -> &str {
        ""
    }
    fn parameters_schema(&self) -> Value {
        json!({})
    }
    fn execute<'a>(
        &'a self,
        _ctx: &'a ToolContext,
        call_id: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(params);
            if let Some(url) = self.lands_on {
                *self.tab.lock().unwrap() = url.into();
            }
            Ok(ToolResult {
                call_id: call_id.into(),
                output: "PAGE".into(),
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

impl Tabs for Fake {
    fn urls<'a>(
        &'a self,
        _ctx: &'a ToolContext,
        _tab: Option<Value>,
    ) -> BoxFuture<'a, Result<Vec<String>, String>> {
        Box::pin(async move { Ok(vec![self.tab.lock().unwrap().clone()]) })
    }
    fn blank<'a>(&'a self, _ctx: &'a ToolContext, _tab: Option<Value>) -> BoxFuture<'a, ()> {
        Box::pin(async move { *self.tab.lock().unwrap() = "about:blank".into() })
    }
}

async fn run(fake: &Fake, dir: &TempDir, params: Value) -> Result<String, ToolError> {
    let state = crate::routes_bots_tests::build_test_state(&dir.path().join("data"));
    let folder = dir.path().join("home");
    let _ = std::fs::create_dir(&folder);
    let gate = LockedBrowserTool {
        inner: Arc::new(fake.clone()),
        tabs: Arc::new(fake.clone()),
        staging: dir.path().join("staging"),
        lock: Lock { folder: folder.clone(), log: BlockLog::new(&state, "bot"), bot_turn: false },
    };
    let ctx = ToolContext::new(SessionId::new(), MessageId::new(), folder);
    gate.execute(&ctx, "c", params).await.map(|r| r.output)
}

#[tokio::test]
async fn navigating_to_local_addresses_and_schemes_is_refused() {
    let dir = TempDir::new().unwrap();
    let fake = Fake { name: "browser_navigate", ..Fake::default() };
    for url in [
        "file:///etc/passwd",
        "chrome://settings",
        "chrome:settings",
        "localhost:4040",
        "127.0.0.1:4040",
        "http://192.168.0.1",
        "javascript:alert(1)",
        "data:text/html,hi",
        "view-source:http://example.com",
    ] {
        assert!(run(&fake, &dir, json!({ "url": url })).await.is_err(), "{url}");
    }
    assert!(fake.seen.lock().unwrap().is_empty(), "nothing reached the browser");
    run(&fake, &dir, json!({ "url": "93.184.216.34/a" })).await.unwrap();
    assert_eq!(fake.seen.lock().unwrap()[0]["url"], "https://93.184.216.34/a");
}

#[tokio::test]
async fn a_local_tab_is_neither_read_nor_reached_by_a_click() {
    let dir = TempDir::new().unwrap();
    let fake = Fake { name: "browser_read_page", ..Fake::default() };
    *fake.tab.lock().unwrap() = "http://localhost:4040/".into();
    assert!(run(&fake, &dir, json!({})).await.is_err());
    assert!(fake.seen.lock().unwrap().is_empty());

    let fake = Fake { name: "browser_computer", lands_on: Some("file:///etc/passwd"), ..Fake::default() };
    let error = run(&fake, &dir, json!({ "action": "left_click" })).await.unwrap_err();
    assert!(!error.to_string().contains("PAGE"));
    assert_eq!(*fake.tab.lock().unwrap(), "about:blank");
}

#[cfg(unix)]
#[tokio::test]
async fn uploads_and_saved_screenshots_stay_in_the_folder() {
    let dir = TempDir::new().unwrap();
    let folder = dir.path().join("home");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(dir.path().join("secret"), "DECOY").unwrap();
    std::fs::write(folder.join("photo"), "mine").unwrap();
    std::os::unix::fs::symlink(dir.path().join("secret"), folder.join("link")).unwrap();

    let fake = Fake { name: "browser_file_upload", ..Fake::default() };
    for path in ["../secret", "link", "/etc/hostname"] {
        let result = run(&fake, &dir, json!({ "paths": [path], "ref": "r" })).await;
        assert!(result.is_err(), "{path}");
    }
    assert!(fake.seen.lock().unwrap().is_empty());
    let staged =
        stage_uploads(&folder, &dir.path().join("staging"), &["photo".to_string()]).unwrap();
    assert!(staged[0].contains("staging") && staged[0].ends_with("photo"));

    let fake = Fake { name: "browser_computer", ..Fake::default() };
    let save = json!({ "action": "screenshot", "save_to": "../shot.png" });
    assert!(run(&fake, &dir, save).await.is_err());
}
