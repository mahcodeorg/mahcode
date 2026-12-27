//! Unit tests for centralized path resolution (`path.rs`).

use super::*;

use std::fs;
use std::sync::{Arc, Mutex};

use mahcode_core::tool::{PermissionGrant, ToolPermissionService};
use mahcode_core::{MessageId, SessionId};

fn fresh_workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mahcode-path-tests-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create test workspace");
    // Canonical form: on macOS the temp dir lives behind `/var` -> `/private/var`.
    fs::canonicalize(&dir).expect("canonicalize test workspace")
}

#[test]
fn resolve_relative_path_inside_workspace() {
    let workspace = fresh_workspace("relative");
    fs::write(workspace.join("notes.txt"), "hello\n").expect("write fixture");

    let resolved = resolve_path(&workspace, "notes.txt", PermissionCapability::Read)
        .expect("resolve should succeed");
    assert_eq!(
        resolved,
        fs::canonicalize(&workspace).unwrap().join("notes.txt")
    );
    assert!(resolved.is_absolute());
}

#[test]
fn resolve_absolute_path_inside_workspace() {
    let workspace = fresh_workspace("absolute");
    fs::write(workspace.join("notes.txt"), "hello\n").expect("write fixture");

    let abs = fs::canonicalize(&workspace).unwrap().join("notes.txt");
    let resolved = resolve_path(
        &workspace,
        &abs.to_string_lossy(),
        PermissionCapability::Read,
    )
    .expect("resolve should succeed");
    assert_eq!(resolved, abs);
}

#[test]
fn resolve_dot_refers_to_workspace_itself() {
    let workspace = fresh_workspace("dot");
    let resolved =
        resolve_path(&workspace, ".", PermissionCapability::Read).expect("resolve should succeed");
    assert_eq!(resolved, fs::canonicalize(&workspace).unwrap());
}

#[test]
fn resolve_nonexistent_file_in_existing_parent_does_not_create_it() {
    let workspace = fresh_workspace("nonexistent");
    fs::create_dir_all(workspace.join("src")).expect("create fixture dir");

    let resolved = resolve_path(&workspace, "src/new_file.rs", PermissionCapability::Write)
        .expect("resolve should succeed");
    assert_eq!(
        resolved,
        fs::canonicalize(workspace.join("src"))
            .unwrap()
            .join("new_file.rs")
    );
    assert!(
        !resolved.exists(),
        "resolve_path must not create anything on disk"
    );
}

#[test]
fn resolve_deeply_nested_nonexistent_path() {
    let workspace = fresh_workspace("deep");
    let resolved = resolve_path(&workspace, "a/b/c/deep.txt", PermissionCapability::Write)
        .expect("resolve should succeed");
    assert_eq!(
        resolved,
        fs::canonicalize(&workspace).unwrap().join("a/b/c/deep.txt")
    );
    assert!(!resolved.exists());
}

#[test]
fn normalize_dotdot_in_missing_suffix_before_checking_workspace_boundary() {
    let workspace = fresh_workspace("missing-dotdot");

    let inside = resolve_path(&workspace, "new/../inside.txt", PermissionCapability::Write)
        .expect("normalized path should remain inside workspace");
    assert_eq!(
        inside,
        fs::canonicalize(&workspace).unwrap().join("inside.txt")
    );

    let error = resolve_path(
        &workspace,
        "new/../../outside.txt",
        PermissionCapability::Write,
    )
    .expect_err("normalized path should request permission outside workspace");
    assert!(matches!(error, ToolError::PermissionRequired { .. }));
}

#[test]
fn outside_path_returns_canonical_permission_request() {
    let workspace = fresh_workspace("outside");
    let outside = fresh_workspace("outside-target");
    let target = outside.join("nested").join("file.txt");
    fs::create_dir_all(target.parent().unwrap()).expect("create outside target directory");

    let error = resolve_path(
        &workspace,
        &target.to_string_lossy(),
        PermissionCapability::Read,
    )
    .expect_err("outside path should request permission");
    let ToolError::PermissionRequired {
        canonical_path,
        suggested_directory,
        capability,
    } = error
    else {
        panic!("expected permission request, got {error:?}");
    };
    assert_eq!(canonical_path, target.to_string_lossy());
    assert_eq!(
        suggested_directory,
        fs::canonicalize(target.parent().unwrap())
            .unwrap()
            .to_string_lossy()
    );
    assert_eq!(capability, PermissionCapability::Read);
}

#[test]
fn relative_path_escaping_workspace_requests_permission() {
    let workspace = fresh_workspace("traversal-relative");
    let target = workspace.parent().unwrap().join("outside.txt");

    let error = resolve_path(&workspace, "../outside.txt", PermissionCapability::Write)
        .expect_err("traversal should require permission");
    assert!(matches!(
        error,
        ToolError::PermissionRequired {
            capability: PermissionCapability::Write,
            ..
        }
    ));
    assert!(!target.exists());
}

#[test]
fn symlink_escaping_workspace_requests_permission_for_canonical_target() {
    let workspace = fresh_workspace("symlink");
    let outside = fresh_workspace("symlink-outside").join("secret.txt");
    fs::write(&outside, "secret\n").expect("write outside fixture");
    symlink_for_test(&outside, &workspace.join("escape"));

    let error = resolve_path(&workspace, "escape", PermissionCapability::Read)
        .expect_err("symlink escape should request permission");
    assert!(matches!(
        error,
        ToolError::PermissionRequired { canonical_path, .. }
            if canonical_path == fs::canonicalize(outside).unwrap().to_string_lossy()
    ));
}

#[test]
fn directory_permission_grant_uses_component_containment() {
    let grant = PermissionGrant {
        canonical_directory: PathBuf::from("/Users/nc/.codex/skills"),
        capability: PermissionCapability::Read,
    };
    assert!(grant.covers(
        Path::new("/Users/nc/.codex/skills/typescript-review/SKILL.md"),
        PermissionCapability::Read
    ));
    assert!(!grant.covers(
        Path::new("/Users/nc/.codex/skills-other/SKILL.md"),
        PermissionCapability::Read
    ));
    assert!(!grant.covers(
        Path::new("/Users/nc/.codex/skills/SKILL.md"),
        PermissionCapability::Write
    ));
}

#[cfg(unix)]
fn symlink_for_test(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).expect("create symlink");
}

#[cfg(windows)]
fn symlink_for_test(target: &Path, link: &Path) {
    std::os::windows::fs::symlink_file(target, link).expect("create symlink");
}

#[derive(Clone)]
struct FixedPermissionService {
    decision: PermissionDecision,
    received: Arc<Mutex<Option<PermissionRequest>>>,
}

impl ToolPermissionService for FixedPermissionService {
    fn request_permission<'a>(
        &'a self,
        request: PermissionRequest,
        cancellation_flag: Arc<std::sync::atomic::AtomicBool>,
    ) -> mahcode_core::tool::BoxFuture<'a, Result<PermissionDecision, ToolError>> {
        *self.received.lock().unwrap() = Some(request);
        Box::pin(async move {
            if cancellation_flag.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(ToolError::Cancelled);
            }
            Ok(self.decision)
        })
    }
}

#[tokio::test]
async fn permission_service_receives_exact_call_and_can_allow_once() {
    let workspace = fresh_workspace("service");
    let outside = fresh_workspace("service-outside").join("file.txt");
    let service = Arc::new(FixedPermissionService {
        decision: PermissionDecision::AllowOnce,
        received: Arc::new(Mutex::new(None)),
    });
    let session_id = SessionId::new();
    let message_id = MessageId::new();
    let ctx = ToolContext::new(session_id, message_id, workspace.clone())
        .with_permission_service(service.clone());

    let args = serde_json::json!({"path": outside, "limit": 12});
    let resolved = resolve_path_with_permission(
        &ctx,
        "call-42",
        "read",
        args.clone(),
        args["path"].as_str().unwrap(),
        PermissionCapability::Read,
    )
    .await
    .expect("permission should allow this call");
    assert_eq!(resolved, outside);

    let request = service
        .received
        .lock()
        .unwrap()
        .clone()
        .expect("request captured");
    assert_eq!(request.session_id, session_id);
    assert_eq!(request.prompt_session_id, session_id);
    assert_eq!(request.message_id, message_id);
    assert_eq!(request.call_id, "call-42");
    assert_eq!(request.tool_name, "read");
    assert_eq!(request.arguments, args);
    assert_eq!(request.capability, PermissionCapability::Read);
    assert!(!request.protected_path);
    assert_eq!(request.canonical_target, outside);
}

#[tokio::test]
async fn permission_service_denial_stops_operation() {
    let workspace = fresh_workspace("deny-service");
    let outside = fresh_workspace("deny-outside").join("file.txt");
    let service = Arc::new(FixedPermissionService {
        decision: PermissionDecision::Deny,
        received: Arc::new(Mutex::new(None)),
    });
    let ctx = ToolContext::new(SessionId::new(), MessageId::new(), workspace)
        .with_permission_service(service);

    let error = resolve_path_with_permission(
        &ctx,
        "call-denied",
        "write",
        serde_json::json!({"path": outside}),
        &outside.to_string_lossy(),
        PermissionCapability::Write,
    )
    .await
    .expect_err("denied permission must stop the operation");
    assert!(matches!(error, ToolError::PermissionDenied { .. }));
}

#[tokio::test]
async fn permission_service_waiter_observes_cancellation_flag() {
    let workspace = fresh_workspace("cancel-service");
    let outside = fresh_workspace("cancel-outside").join("file.txt");
    let service = Arc::new(FixedPermissionService {
        decision: PermissionDecision::AllowOnce,
        received: Arc::new(Mutex::new(None)),
    });
    let ctx = ToolContext::new(SessionId::new(), MessageId::new(), workspace)
        .with_permission_service(service);
    ctx.cancel();

    let error = resolve_path_with_permission(
        &ctx,
        "call-cancelled",
        "read",
        serde_json::json!({"path": outside}),
        &outside.to_string_lossy(),
        PermissionCapability::Read,
    )
    .await
    .expect_err("cancelled operations should not proceed");
    assert_eq!(error, ToolError::Cancelled);
}

#[tokio::test]
async fn workspace_env_requires_read_and_write_permission_without_service() {
    let workspace = fresh_workspace("env-permission-required");
    let env_path = workspace.join(".env");
    fs::write(&env_path, "SECRET=value\n").expect("write fixture");
    let ctx = ToolContext::new(SessionId::new(), MessageId::new(), workspace);

    for capability in [PermissionCapability::Read, PermissionCapability::Write] {
        let error = resolve_path_with_permission(
            &ctx,
            "env-call",
            "read",
            serde_json::json!({"path": ".env"}),
            ".env",
            capability,
        )
        .await
        .expect_err("protected env access requires explicit permission");
        assert!(matches!(
            error,
            ToolError::PermissionRequired { capability: actual, .. } if actual == capability
        ));
    }
}

#[tokio::test]
async fn workspace_env_permission_request_is_marked_protected() {
    let workspace = fresh_workspace("env-service");
    let env_path = workspace.join(".env");
    fs::write(&env_path, "SECRET=value\n").expect("write fixture");
    let service = Arc::new(FixedPermissionService {
        decision: PermissionDecision::AllowOnce,
        received: Arc::new(Mutex::new(None)),
    });
    let ctx = ToolContext::new(SessionId::new(), MessageId::new(), workspace.clone())
        .with_permission_service(service.clone());

    let resolved = resolve_path_with_permission(
        &ctx,
        "env-call",
        "read",
        serde_json::json!({"path": ".env"}),
        ".env",
        PermissionCapability::Read,
    )
    .await
    .expect("explicit approval should permit the current operation");
    assert_eq!(resolved, fs::canonicalize(env_path).unwrap());
    let request = service
        .received
        .lock()
        .unwrap()
        .clone()
        .expect("request captured");
    assert!(request.protected_path);
    assert_eq!(
        request.suggested_directory,
        fs::canonicalize(workspace).unwrap()
    );
}

#[cfg(unix)]
#[test]
fn mistyped_path_never_suggests_a_top_level_directory() {
    let workspace = fresh_workspace("mistyped");
    // Only `/Users` (or `/`) exists along this path, like a model dropping the
    // user name from `/Users/<name>/work/...`.
    let target = "/Users/mahcode-missing-user/work/project/AGENTS.md";
    let error = resolve_path(&workspace, target, PermissionCapability::Write)
        .expect_err("outside path should request permission");
    let ToolError::PermissionRequired { suggested_directory, .. } = error else {
        panic!("expected permission request, got {error:?}");
    };
    assert_eq!(suggested_directory, "/Users/mahcode-missing-user/work/project");
}

#[test]
fn broad_directories_are_detected() {
    assert!(is_too_broad_for_grant(Path::new("/")));
    assert!(is_too_broad_for_grant(Path::new("/Users")));
    assert!(!is_too_broad_for_grant(Path::new("/private/tmp")));
    if let Some(home) = home_directory() {
        assert!(is_too_broad_for_grant(Path::new(&home)));
    }
}

#[tokio::test]
async fn in_workspace_write_prompts_in_ask_mode_only() {
    let workspace = fresh_workspace("ask-write");
    let received = Arc::new(Mutex::new(None));
    let service = Arc::new(FixedPermissionService {
        decision: PermissionDecision::AllowOnce,
        received: Arc::clone(&received),
    });

    let accept_ctx = ToolContext::new(SessionId::new(), MessageId::new(), workspace.clone())
        .with_permission_service(service.clone())
        .with_permission_mode(mahcode_core::PermissionMode::AcceptEdits);
    resolve_path_with_permission(
        &accept_ctx,
        "c1",
        "write",
        serde_json::json!({ "file_path": "a.txt" }),
        "a.txt",
        PermissionCapability::Write,
    )
    .await
    .expect("accept-edits allows in-workspace write");
    assert!(received.lock().unwrap().is_none());

    let ask_ctx = ToolContext::new(SessionId::new(), MessageId::new(), workspace.clone())
        .with_permission_service(service)
        .with_permission_mode(mahcode_core::PermissionMode::Ask);
    resolve_path_with_permission(
        &ask_ctx,
        "c2",
        "write",
        serde_json::json!({ "file_path": "a.txt" }),
        "a.txt",
        PermissionCapability::Write,
    )
    .await
    .expect("ask allows when coordinator approves");
    assert!(received.lock().unwrap().is_some());
}

#[tokio::test]
async fn in_workspace_write_denies_without_permission_service_in_ask_mode() {
    let workspace = fresh_workspace("ask-no-svc");
    let ask_ctx = ToolContext::new(SessionId::new(), MessageId::new(), workspace)
        .with_permission_mode(mahcode_core::PermissionMode::Ask);
    let err = resolve_path_with_permission(
        &ask_ctx,
        "c-no-svc",
        "write",
        serde_json::json!({ "file_path": "a.txt" }),
        "a.txt",
        PermissionCapability::Write,
    )
    .await
    .unwrap_err();
    match err {
        ToolError::PermissionDenied { canonical_path, .. } => {
            assert!(
                canonical_path.contains("no approval channel available for ask"),
                "unexpected message: {canonical_path}"
            );
        }
        other => panic!("expected PermissionDenied, got {other:?}"),
    }
}

/// `..` after a missing name must not skip the links it lands on.
#[cfg(unix)]
#[test]
fn a_link_reached_back_through_a_missing_directory_is_followed() {
    use std::os::unix::fs::symlink;
    let workspace = fresh_workspace("link-after-dotdot");
    let outside = fresh_workspace("link-after-dotdot-outside");
    fs::write(outside.join("secret"), "s").unwrap();
    fs::write(workspace.join("plain.txt"), "p").unwrap();
    fs::write(workspace.join(".env"), "k").unwrap();
    symlink(&outside, workspace.join("dir")).unwrap();
    symlink(outside.join("secret"), workspace.join("file")).unwrap();
    symlink(outside.join("not-yet"), workspace.join("dangling")).unwrap();
    symlink("nope/../dir", workspace.join("chained")).unwrap();
    symlink(".env", workspace.join("settings")).unwrap();
    let resolve = |input: &str| resolve_path(&workspace, input, PermissionCapability::Read);
    let asked = |input: &str| match resolve(input) {
        Err(ToolError::PermissionRequired { canonical_path, .. }) => PathBuf::from(canonical_path),
        other => panic!("{input}: {other:?}"),
    };

    assert_eq!(asked("nope/../dir/secret"), outside.join("secret"));
    assert_eq!(asked("nope/../file"), outside.join("secret"));
    assert_eq!(asked("nope/../dangling"), outside.join("not-yet"));
    assert_eq!(asked("plain.txt/../file"), outside.join("secret"));
    assert_eq!(asked("a/b/../../dir/new"), outside.join("new"));
    assert_eq!(asked("chained/secret"), outside.join("secret"));
    assert_eq!(asked("nope/../settings"), workspace.join(".env"));
    // As before where no link is involved.
    assert_eq!(resolve("nope/../plain.txt").unwrap(), workspace.join("plain.txt"));
    assert_eq!(resolve("nope/../new/file").unwrap(), workspace.join("new/file"));
    assert_eq!(resolve("nope/..").unwrap(), workspace);
}

#[cfg(windows)]
#[test]
fn resolve_path_canonicalizes_windows_8_3_short_name_before_env_check() {
    let workspace = fresh_workspace("windows-short-name");
    let long_dir = workspace.join("LongDirectoryNameForShortTest");
    fs::create_dir_all(&long_dir).expect("create long dir");
    let env_file = long_dir.join(".env");
    fs::write(&env_file, "SECRET=1\n").expect("write .env");

    use std::os::windows::process::CommandExt;
    let output = std::process::Command::new("cmd")
        .raw_arg(format!(
            "/C for %I in (\"{}\") do @echo %~sI",
            long_dir.display()
        ))
        .output()
        .expect("query 8.3 short name");
    assert!(output.status.success(), "cmd failed: {output:?}");
    let short_dir = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if short_dir.is_empty() || short_dir.eq_ignore_ascii_case(&long_dir.display().to_string()) {
        eprintln!("skipping 8.3 short-name test: short names disabled on this volume");
        return;
    }

    let short_env = format!(r"{short_dir}\.env");
    let err = resolve_path(&workspace, &short_env, PermissionCapability::Read)
        .expect_err("8.3 path to .env must still be protected");
    match err {
        ToolError::PermissionRequired { canonical_path, .. } => {
            assert_eq!(
                PathBuf::from(canonical_path),
                fs::canonicalize(&env_file).unwrap()
            );
        }
        other => panic!("expected PermissionRequired for 8.3 .env, got {other:?}"),
    }
}
