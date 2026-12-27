//! Unit tests for the service module root plus a shared fake [`Runner`].

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::*;

type Responder = Box<dyn Fn(&str, &[&str]) -> CmdOutput + Send + Sync>;

/// Records every invocation and answers through a closure.
pub struct FakeRunner {
    pub calls: Mutex<Vec<String>>,
    respond: Responder,
}

impl FakeRunner {
    pub fn new(respond: impl Fn(&str, &[&str]) -> CmdOutput + Send + Sync + 'static) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            respond: Box::new(respond),
        }
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl Runner for FakeRunner {
    fn run(&self, program: &str, args: &[&str]) -> std::io::Result<CmdOutput> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("{program} {}", args.join(" ")));
        Ok((self.respond)(program, args))
    }
}

pub fn ok(stdout: &str) -> CmdOutput {
    CmdOutput {
        code: 0,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

pub fn fail(code: i32) -> CmdOutput {
    CmdOutput {
        code,
        stdout: String::new(),
        stderr: "failed".to_string(),
    }
}

pub fn spec(home: &Path) -> ServiceSpec {
    let base = home.display().to_string();
    let base = base.trim_end_matches('/');
    ServiceSpec {
        binary: PathBuf::from(format!("{base}/.cargo/bin/mahcode")),
        host: "127.0.0.1".to_string(),
        port: 4040,
        home: home.to_path_buf(),
        env: vec![(
            "MAHCODE_ALLOWED_ORIGINS".to_string(),
            "mahcode-app://app".to_string(),
        )],
        log_file: PathBuf::from(format!("{base}/.local/share/mahcode/logs/daemon.log")),
        bundle_id: None,
    }
}

#[test]
fn paths_follow_documented_locations() {
    let paths = ServicePaths::new(Path::new("/Users/me"));
    assert_eq!(
        paths.env_file,
        PathBuf::from("/Users/me/.config/mahcode/daemon.env")
    );
    assert_eq!(
        paths.plist,
        PathBuf::from("/Users/me/Library/LaunchAgents/dev.mahcode.daemon.plist")
    );
    assert_eq!(
        paths.unit,
        PathBuf::from("/Users/me/.config/systemd/user/mahcode.service")
    );
    assert_eq!(
        paths.agent_bundle,
        PathBuf::from("/Users/me/Library/Application Support/mahcode/mahcode Agent.app")
    );
    assert_eq!(
        paths.log_file(&[]),
        PathBuf::from("/Users/me/.local/share/mahcode/logs/daemon.log")
    );
    let env = vec![("MAHCODE_DATA_DIR".to_string(), "/data".to_string())];
    assert_eq!(paths.log_file(&env), PathBuf::from("/data/logs/daemon.log"));
}

#[test]
fn default_path_covers_homebrew_cargo_and_system_dirs() {
    let s = spec(Path::new("/Users/me"));
    let path = s.path_var();
    for dir in [
        "/opt/homebrew/bin",
        "/Users/me/.cargo/bin",
        "/usr/local/bin",
        "/usr/bin",
        "/bin",
    ] {
        assert!(
            path.split(':').any(|p| p == dir),
            "{dir} missing from {path}"
        );
    }
    let mut custom = s.clone();
    custom
        .env
        .push(("PATH".to_string(), "/only/here".to_string()));
    assert_eq!(custom.path_var(), "/only/here");
}

#[test]
fn build_dir_binaries_are_detected() {
    assert!(is_build_dir_binary(Path::new(
        "/w/mahcode/target/release/mahcode"
    )));
    assert!(is_build_dir_binary(Path::new(
        "/w/mahcode/target/debug/mahcode"
    )));
    assert!(!is_build_dir_binary(Path::new(
        "/Users/me/.cargo/bin/mahcode"
    )));
    assert!(!is_build_dir_binary(Path::new("/opt/target/bin/mahcode")));
}

#[test]
fn resolve_binary_prefers_installed_then_non_build_exe() {
    let home = tempfile::tempdir().unwrap();
    let build = PathBuf::from("/w/target/release/mahcode");
    assert!(resolve_binary(None, home.path(), Some(build.clone())).is_err());
    let other = PathBuf::from("/usr/local/bin/mahcode");
    assert_eq!(
        resolve_binary(None, home.path(), Some(other.clone())).unwrap(),
        other
    );

    let installed = home.path().join(".cargo/bin/mahcode");
    std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
    std::fs::write(&installed, "bin").unwrap();
    assert_eq!(
        resolve_binary(None, home.path(), Some(build)).unwrap(),
        installed
    );

    let explicit = home.path().join("custom");
    std::fs::write(&explicit, "bin").unwrap();
    let got = resolve_binary(Some(&explicit), home.path(), None).unwrap();
    assert_eq!(got, std::fs::canonicalize(&explicit).unwrap());
    assert!(resolve_binary(Some(Path::new("/nope/missing")), home.path(), None).is_err());
}

#[test]
fn definition_args_parse_from_plist_and_unit() {
    let home = Path::new("/Users/me");
    let plist = launchd::render_plist(&spec(home));
    assert_eq!(definition_port(&plist), Some(4040));
    assert_eq!(
        definition_arg(&plist, "--host").as_deref(),
        Some("127.0.0.1")
    );
    let unit = systemd::render_unit(
        &spec(home),
        Path::new("/Users/me/.config/mahcode/daemon.env"),
    );
    assert_eq!(definition_port(&unit), Some(4040));
    assert_eq!(
        definition_arg(&unit, "--host").as_deref(),
        Some("127.0.0.1")
    );
    assert_eq!(definition_port("no flags here"), None);
}

#[test]
fn definition_arg_matches_exact_flags_only() {
    let unit = "# ExecStart=/old --port 9999\n\
                [Service]\n\
                ExecStart=\"/opt/my apps/mahcode\" serve --portal 1234 --port 4242 --host \"127.0.0.1\"\n";
    assert_eq!(definition_port(unit), Some(4242));
    assert_eq!(definition_arg(unit, "--host").as_deref(), Some("127.0.0.1"));
    assert_eq!(definition_arg(unit, "--por"), None);

    let plist = "<array>\n\
                   <string>--portal</string>\n\
                   <string>1234</string>\n\
                   <string>--port</string>\n\
                   <string>4343</string>\n\
                 </array>";
    assert_eq!(definition_port(plist), Some(4343));
    assert_eq!(definition_arg(plist, "--por"), None);
}

#[test]
fn run_checked_reports_failures() {
    let runner = FakeRunner::new(|_, _| fail(5));
    let err = run_checked(&runner, "launchctl", &["bootstrap", "gui/1"]).unwrap_err();
    assert!(err.to_string().contains("exit 5"), "{err}");
    let runner = FakeRunner::new(|_, _| ok("fine"));
    assert_eq!(run_checked(&runner, "x", &[]).unwrap().stdout, "fine");
}
