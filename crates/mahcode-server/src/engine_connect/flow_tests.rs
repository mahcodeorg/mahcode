//! Whole connect jobs against fake CLIs in a real pseudo-terminal.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::super::install::tests::{gone, script};
use super::super::{ConnectView, Registry, spawn};
use super::*;
use ExternalEngineKind::{Antigravity, ClaudeCode, Codex};

const URL: &str = "https://accounts.google.com/o/oauth2/auth?state=s";
const TOKEN: &str = "sk-ant-oat01-AbCdEf1234567890_xyz-9876543210";

struct Fake {
    dir: tempfile::TempDir,
    saved: Arc<std::sync::Mutex<Vec<String>>>,
    installs: Arc<AtomicUsize>,
}

impl Fake {
    fn new() -> Self {
        Self { dir: tempfile::tempdir().unwrap(), saved: Arc::default(), installs: Arc::default() }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap_or_default()
    }

    /// A CLI that records its pid and a background child's, then runs `body`.
    /// `$D` is the test folder; `$D/signed-in` is what the status check reads.
    fn cli(&self, body: &str) {
        let d = self.dir.path().display();
        script(
            &self.path("cli"),
            &format!("D='{d}'\necho \"$@\" >> \"$D/args\"\necho $$ > \"$D/pid\"\nsleep 60 &\necho $! > \"$D/child\"\n{body}"),
        );
    }

    fn host(&self, engine: ExternalEngineKind) -> Host {
        let (bin, ready) = (self.path("cli"), self.path("signed-in"));
        let saved = self.saved.clone();
        Host {
            engine,
            find_binary: Box::new(move || bin.exists().then(|| bin.clone())),
            install: Box::new(|_| Box::pin(async { Err("no installer".to_string()) })),
            status: Box::new(move || {
                let ready = ready.exists();
                Box::pin(async move { if ready { EngineStatus::Ready } else { EngineStatus::SignedOut } })
            }),
            save_token: Box::new(move |token| {
                saved.lock().unwrap().push(token);
                Box::pin(async { Ok(None) })
            }),
            headless: false,
            timeouts: Timeouts {
                install: Duration::from_secs(10),
                auth: Duration::from_secs(20),
                link: Duration::from_secs(20),
                poll: Duration::from_millis(100),
                overall: Duration::from_secs(60),
            },
        }
    }

    /// An installer that writes a CLI which signs in at once.
    fn installer(&self, host: &mut Host) {
        let (cli, done, installs) = (self.path("cli"), self.path("signed-in"), self.installs.clone());
        host.install = Box::new(move |_| {
            installs.fetch_add(1, Ordering::SeqCst);
            script(&cli, &format!("touch '{}'", done.display()));
            Box::pin(async { Ok(()) })
        });
    }

    async fn cleaned_up(&self) {
        for name in ["pid", "child"] {
            assert!(gone(&self.read(name)).await, "{name} is still running");
        }
    }
}

fn job(host: Host) -> (Arc<Registry>, tokio::task::JoinHandle<()>) {
    let registry: Arc<Registry> = Arc::default();
    let (_, task) = spawn(&registry, "engine", host, || async {});
    (registry, task.expect("a new job"))
}

async fn until(registry: &Registry, wanted: impl Fn(&ConnectView) -> bool) -> ConnectView {
    for _ in 0..600 {
        let view = registry.view("engine");
        if wanted(&view) {
            return view;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never: {:?}", registry.view("engine"));
}

async fn end(registry: &Registry, task: tokio::task::JoinHandle<()>) -> ConnectView {
    tokio::time::timeout(Duration::from_secs(30), task).await.unwrap().unwrap();
    registry.view("engine")
}

#[tokio::test]
async fn installs_a_missing_cli_then_connects() {
    let fake = Fake::new();
    let mut host = fake.host(Codex);
    fake.installer(&mut host);
    let registry: Arc<Registry> = Arc::default();
    let (first, task) = spawn(&registry, "engine", host, || async {});
    assert_eq!(first.phase, ConnectPhase::Installing);
    let view = end(&registry, task.unwrap()).await;
    assert_eq!(view.phase, ConnectPhase::Connected, "{view:?}");
    assert_eq!(fake.installs.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_failed_install_is_reported() {
    let fake = Fake::new();
    let (registry, task) = job(fake.host(Codex));
    let view = end(&registry, task).await;
    assert_eq!(view.phase, ConnectPhase::Failed);
    assert_eq!(view.message.as_deref(), Some("no installer"));
}

#[tokio::test]
async fn shows_the_link_and_passes_the_pasted_code() {
    let fake = Fake::new();
    fake.cli(&format!(
        "printf 'visit:\\r\\n{URL}\\r\\nPaste the authorization code:\\r\\n'\nread code\necho \"$code\" > \"$D/code\"\ntouch \"$D/signed-in\"\nsleep 60"
    ));
    let (registry, task) = job(fake.host(Antigravity));
    let view = until(&registry, |v| v.sign_in.is_some()).await;
    let sign_in = view.sign_in.unwrap();
    assert_eq!(sign_in.url, URL);
    assert!(sign_in.accepts_code);

    assert!(registry.submit_code("engine", "two words").is_err());
    registry.submit_code("engine", " code#123 \n").unwrap();
    assert!(registry.submit_code("engine", "code#456").is_err(), "one code per link");
    let view = end(&registry, task).await;
    assert_eq!(view.phase, ConnectPhase::Connected, "{view:?}");
    assert!(view.sign_in.is_none());
    assert_eq!(fake.read("code").trim(), "code#123");
    fake.cleaned_up().await;
    assert!(registry.submit_code("engine", "code#789").is_err());
}

#[tokio::test]
async fn a_refused_code_fails_the_job_at_once() {
    let fake = Fake::new();
    fake.cli("printf 'https://claude.ai/oauth/authorize?s \\r\\nPaste code here if prompted > '\nread code\necho \"OAuth error: That code wasn't accepted.\"\nread retry");
    let (registry, task) = job(fake.host(ClaudeCode));
    until(&registry, |v| v.sign_in.is_some()).await;
    registry.submit_code("engine", "wrong-code").unwrap();
    let view = end(&registry, task).await;
    assert_eq!(view.phase, ConnectPhase::Failed);
    assert!(view.message.unwrap().contains("wasn't accepted"));
    assert_eq!(fake.read("args").lines().count(), 1, "no second command with a new link");
    fake.cleaned_up().await;
}

#[tokio::test]
async fn saves_claudes_token_and_never_returns_it() {
    let fake = Fake::new();
    fake.cli(&format!("trap '' HUP\necho 'https://claude.ai/oauth/authorize?s '\necho '{TOKEN}'\nsleep 60"));
    let (registry, task) = job(fake.host(ClaudeCode));
    let view = end(&registry, task).await;
    assert_eq!(view.phase, ConnectPhase::Connected, "{view:?}");
    assert_eq!(*fake.saved.lock().unwrap(), [TOKEN]);
    assert!(!format!("{view:?}").contains("sk-ant-"));
    // Even one that ignores the hang-up is gone.
    fake.cleaned_up().await;
}

#[tokio::test]
async fn a_failing_cli_fails_with_the_manual_command() {
    let fake = Fake::new();
    fake.cli("echo boom; exit 1");
    let (registry, task) = job(fake.host(ClaudeCode));
    let view = end(&registry, task).await;
    assert_eq!(view.phase, ConnectPhase::Failed);
    assert!(view.message.unwrap().contains("auth login"));
    assert_eq!(fake.read("args"), "setup-token\nauth login\n");
    fake.cleaned_up().await;
}

#[tokio::test]
async fn a_timeout_ends_every_process() {
    let fake = Fake::new();
    fake.cli("trap '' HUP\nsleep 60");
    let mut host = fake.host(Antigravity);
    host.timeouts.auth = Duration::from_secs(1);
    let (registry, task) = job(host);
    let view = end(&registry, task).await;
    assert_eq!(view.phase, ConnectPhase::Failed);
    assert!(view.message.unwrap().starts_with("Timed out"));
    fake.cleaned_up().await;
}

#[tokio::test]
async fn without_a_browser_and_a_link_it_fails_soon() {
    let fake = Fake::new();
    fake.cli("echo 'Opening browser…'; sleep 60");
    let mut host = fake.host(Antigravity);
    host.headless = true;
    host.timeouts.link = Duration::from_secs(1);
    let (registry, task) = job(host);
    let view = end(&registry, task).await;
    assert_eq!(view.phase, ConnectPhase::Failed);
    let message = view.message.unwrap();
    assert!(message.contains("can't open a browser") && message.contains("login`"), "{message}");
    fake.cleaned_up().await;
}

#[tokio::test]
async fn codex_without_a_browser_uses_a_device_code() {
    let fake = Fake::new();
    fake.cli("echo 'https://auth.openai.com/codex/device '\necho 'Enter this one-time code'\necho 'AB12-CDE34'\nwhile [ ! -f \"$D/approved\" ]; do sleep 0.1; done\ntouch \"$D/signed-in\"");
    let mut host = fake.host(Codex);
    host.headless = true;
    let (registry, task) = job(host);
    let view = until(&registry, |v| v.sign_in.is_some()).await;
    assert_eq!(view.sign_in.unwrap().user_code.as_deref(), Some("AB12-CDE34"));
    std::fs::write(fake.path("approved"), "").unwrap();
    assert_eq!(end(&registry, task).await.phase, ConnectPhase::Connected);
    assert_eq!(fake.read("args"), "login --device-auth\n");
    fake.cleaned_up().await;
}

#[tokio::test]
async fn a_second_click_starts_no_second_job() {
    let fake = Fake::new();
    fake.cli("sleep 60");
    let mut host = fake.host(Antigravity);
    host.timeouts.auth = Duration::from_secs(2);
    let (registry, task) = job(host);
    let (view, second) = spawn(&registry, "engine", fake.host(Antigravity), || async {});
    assert!(second.is_none());
    assert_eq!(view.phase, ConnectPhase::SigningIn);
    assert_eq!(end(&registry, task).await.phase, ConnectPhase::Failed);
    assert_eq!(fake.read("args").lines().count(), 1);
    // An ended job can be started again.
    fake.cli("touch \"$D/signed-in\"");
    let (_, third) = spawn(&registry, "engine", fake.host(Antigravity), || async {});
    assert_eq!(end(&registry, third.unwrap()).await.phase, ConnectPhase::Connected);
}

#[tokio::test]
async fn a_job_that_panics_is_not_left_signing_in() {
    let fake = Fake::new();
    fake.cli("sleep 60");
    let mut host = fake.host(Antigravity);
    let calls = Arc::new(AtomicUsize::new(0));
    host.status = Box::new(move || {
        // The first check passes; the one while the terminal is open panics.
        assert!(calls.fetch_add(1, Ordering::SeqCst) == 0, "boom");
        Box::pin(async { EngineStatus::SignedOut })
    });
    // Give the CLI time to record its processes before the panic.
    host.timeouts.poll = Duration::from_secs(1);
    let (registry, task) = job(host);
    assert!(task.await.is_err());
    let view = registry.view("engine");
    assert_eq!(view.phase, ConnectPhase::Failed, "{view:?}");
    fake.cleaned_up().await;
}

#[test]
fn a_display_means_a_browser_may_open() {
    assert!(no_display(None, None));
    assert!(no_display(Some(""), None));
    assert!(!no_display(Some(":0"), None));
    assert!(!no_display(None, Some("wayland-1")));
}
