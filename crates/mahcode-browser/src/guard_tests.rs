//! Policy enforcement against a fake host socket that records every request.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use mahcode_core::BrowserSettings;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

use super::bridge::BrowserBridge;
use super::guard::Guarded;
use super::policy::BrowserPolicy;
use super::protocol::BrowserResult;

type Log = Arc<Mutex<Vec<(String, Value)>>>;

/// A host socket whose "tab" sits on `url` until a navigate moves it.
fn fake_host(dir: &std::path::Path, url: &str, redirect_to: Option<&str>) -> Log {
    let listener = UnixListener::bind(dir.join("1.sock")).unwrap();
    let log: Log = Arc::default();
    let seen = Arc::clone(&log);
    let tab = Arc::new(Mutex::new(url.to_owned()));
    let redirect = redirect_to.map(str::to_owned);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else { return };
            let (read, mut write) = stream.into_split();
            let Ok(Some(line)) = BufReader::new(read).lines().next_line().await else { continue };
            let request: Value = serde_json::from_str(&line).unwrap();
            let reply = if request["type"] == "info" {
                json!({"id": request["id"], "info": {"name": "Fake", "pid": 1}})
            } else {
                let tool = request["tool"].as_str().unwrap().to_owned();
                let args = request["args"].clone();
                seen.lock().unwrap().push((tool.clone(), args.clone()));
                let text = match tool.as_str() {
                    "tab_url" => json!({"tabId": 7, "url": *tab.lock().unwrap()}).to_string(),
                    "navigate" => {
                        let target = args["url"].as_str().unwrap_or_default();
                        let landed = match (&redirect, target) {
                            (_, "about:blank") | (None, _) => target.to_owned(),
                            (Some(r), _) => r.clone(),
                        };
                        *tab.lock().unwrap() = landed.clone();
                        format!("Tab 7: page — {landed}")
                    }
                    other => format!("{other} ok"),
                };
                json!({"id": request["id"], "result": {"content": [{"type": "text", "text": text}]}})
            };
            let _ = write.write_all(format!("{reply}\n").as_bytes()).await;
        }
    });
    log
}

fn policy(allow: &[&str], deny: &[&str], disabled: &[&str]) -> BrowserPolicy {
    let own = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect();
    BrowserPolicy::from_settings(&BrowserSettings {
        disabled_tools: own(disabled),
        direct_disabled_tools: Vec::new(),
        direct_upload_dirs: Vec::new(),
        allow_domains: own(allow),
        deny_domains: own(deny),
    })
}

async fn run(dir: &std::path::Path, policy: &BrowserPolicy, tool: &str, args: Value) -> BrowserResult {
    let bridge = BrowserBridge::new(dir.to_owned());
    let guarded = Guarded { bridge: &bridge, policy, session: "s", cancel: Arc::new(AtomicBool::new(false)) };
    guarded.run(tool, args).await.unwrap()
}

fn text(result: &BrowserResult) -> String {
    result.content.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n")
}

fn tools(log: &Log) -> Vec<String> {
    log.lock().unwrap().iter().map(|(t, _)| t.clone()).collect()
}

#[tokio::test]
async fn denied_navigate_never_reaches_the_socket() {
    let dir = tempfile::tempdir().unwrap();
    let log = fake_host(dir.path(), "about:blank", None);
    let p = policy(&[], &["bank.example.com"], &[]);
    let result = run(dir.path(), &p, "navigate", json!({"url": "https://bank.example.com/login"})).await;
    assert!(result.is_error);
    assert_eq!(text(&result), "blocked by browser.deny_domains/allow_domains: bank.example.com");
    assert!(tools(&log).is_empty(), "{:?}", tools(&log));
}

#[tokio::test]
async fn allowed_navigate_is_relayed_and_rechecked() {
    let dir = tempfile::tempdir().unwrap();
    let log = fake_host(dir.path(), "about:blank", None);
    let p = policy(&["example.com"], &[], &[]);
    let result = run(dir.path(), &p, "navigate", json!({"url": "example.com"})).await;
    assert!(!result.is_error, "{}", text(&result));
    assert_eq!(tools(&log), ["navigate", "tab_url"]);
}

#[tokio::test]
async fn redirect_to_a_denied_host_blanks_the_tab() {
    let dir = tempfile::tempdir().unwrap();
    let log = fake_host(dir.path(), "about:blank", Some("https://bank.example.com/"));
    let p = policy(&[], &["bank.example.com"], &[]);
    let result = run(dir.path(), &p, "navigate", json!({"url": "https://short.link/x"})).await;
    assert!(result.is_error);
    assert!(text(&result).ends_with("bank.example.com"), "{}", text(&result));
    let log = log.lock().unwrap();
    let last = log.last().unwrap();
    assert_eq!(last.0, "navigate");
    assert_eq!(last.1, json!({"url": "about:blank", "tabId": 7}));
}

#[tokio::test]
async fn tools_on_a_denied_tab_are_refused_before_relay() {
    let dir = tempfile::tempdir().unwrap();
    let log = fake_host(dir.path(), "https://bank.example.com/account", None);
    let p = policy(&[], &["bank.example.com"], &[]);
    let result = run(dir.path(), &p, "get_page_text", json!({})).await;
    assert!(result.is_error);
    assert_eq!(tools(&log), ["tab_url"]);
    // Closing the tab is still possible.
    let closed = run(dir.path(), &p, "tabs_close_mcp", json!({"tabId": 7})).await;
    assert!(!closed.is_error);
}

#[tokio::test]
async fn without_a_policy_calls_go_straight_through() {
    let dir = tempfile::tempdir().unwrap();
    let log = fake_host(dir.path(), "https://bank.example.com/", None);
    let result = run(dir.path(), &BrowserPolicy::default(), "read_page", json!({})).await;
    assert!(!result.is_error);
    assert_eq!(tools(&log), ["read_page"]);
}

#[tokio::test]
async fn batch_applies_policy_per_step() {
    let dir = tempfile::tempdir().unwrap();
    let log = fake_host(dir.path(), "about:blank", None);
    let p = policy(&[], &["bank.example.com"], &["javascript_tool"]);
    let actions = json!({"actions": [
        {"name": "navigate", "input": {"url": "https://example.com"}},
        {"name": "javascript", "input": {"text": "document.cookie"}},
        {"name": "get_page_text", "input": {}},
    ]});
    let result = run(dir.path(), &p, "browser_batch", actions).await;
    assert!(result.is_error);
    let out = text(&result);
    assert!(out.contains("[2] javascript:\nbrowser_javascript is disabled by browser.disabled_tools"), "{out}");
    assert!(out.ends_with("Stopped at step 2 of 3."), "{out}");
    assert_eq!(tools(&log), ["navigate", "tab_url"]);

    let denied = json!({"actions": [{"name": "navigate", "input": {"url": "bank.example.com"}}]});
    let result = run(dir.path(), &p, "browser_batch", denied).await;
    assert!(text(&result).contains("blocked by browser.deny_domains/allow_domains: bank.example.com"));
    assert_eq!(tools(&log).len(), 2, "denied step was relayed");
}

#[tokio::test]
async fn batch_rejects_disabled_steps_without_a_domain_policy() {
    let dir = tempfile::tempdir().unwrap();
    let log = fake_host(dir.path(), "about:blank", None);
    let p = policy(&[], &[], &["read_network_requests"]);
    let actions = json!({"actions": [{"name": "browser_network", "input": {}}, {"name": "batch", "input": {}}]});
    let result = run(dir.path(), &p, "browser_batch", actions).await;
    assert!(result.is_error);
    assert!(text(&result).contains("browser_network is disabled"), "{}", text(&result));
    assert!(tools(&log).is_empty());
}
