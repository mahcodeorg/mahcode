use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use mahcode_core::tool::{
    PermissionCapability, PermissionDecision, PermissionRequest, ToolError, ToolPermissionService,
};
use mahcode_core::{MessageId, SessionId};
use tempfile::tempdir;

use super::PermissionCoordinator;

fn request(
    workspace: &std::path::Path,
    session_id: SessionId,
    prompt_session_id: SessionId,
    target: &std::path::Path,
) -> PermissionRequest {
    PermissionRequest {
        session_id,
        prompt_session_id,
        message_id: MessageId::new(),
        call_id: "call-1".into(),
        workspace_root: workspace.to_path_buf(),
        tool_name: "read".into(),
        arguments: serde_json::json!({"path": target}),
        canonical_target: target.to_path_buf(),
        suggested_directory: target.parent().expect("target has parent").to_path_buf(),
        capability: PermissionCapability::Read,
        protected_path: target.file_name().is_some_and(|name| name == ".env"),
        detail: None,
    }
}

#[tokio::test]
async fn allow_once_resumes_exact_waiting_request_without_persisting_grant() {
    let workspace = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let target = outside.path().join("secret.txt");
    let session_id = SessionId::new();
    let coordinator = Arc::new(PermissionCoordinator::new());
    let mut prompts = coordinator.subscribe();
    let service = Arc::clone(&coordinator);
    let workspace_path = workspace.path().to_path_buf();

    let waiting = tokio::spawn(async move {
        service
            .request_permission(
                request(&workspace_path, session_id, session_id, &target),
                Arc::new(AtomicBool::new(false)),
            )
            .await
    });
    let prompt = prompts.recv().await.unwrap();
    assert_eq!(prompt.session_id, session_id);
    assert_eq!(prompt.prompt_session_id, session_id);
    let wire = serde_json::to_value(&prompt).unwrap();
    assert!(
        wire.get("arguments").is_none(),
        "prompt must omit tool arguments"
    );
    coordinator
        .resolve(
            session_id,
            &prompt.request_id,
            PermissionDecision::AllowOnce,
        )
        .unwrap();

    assert_eq!(
        waiting.await.unwrap().unwrap(),
        PermissionDecision::AllowOnce
    );
    let policy = std::fs::read_to_string(workspace.path().join(".mc/permissions.local.toml"))
        .expect("first request initializes project policy");
    assert!(policy.contains("schema_version = 1"));
    assert!(policy.contains("protected_files = [\".env\"]"));
}

#[tokio::test]
async fn allow_directory_persists_grant_and_skips_later_prompt() {
    let workspace = tempdir().unwrap();
    let target = workspace.path().join("secret.txt");
    let session_id = SessionId::new();
    let coordinator = Arc::new(PermissionCoordinator::new());
    let mut prompts = coordinator.subscribe();
    let service = Arc::clone(&coordinator);
    let request_workspace = workspace.path().to_path_buf();
    let request_target = target.clone();

    let waiting = tokio::spawn(async move {
        service
            .request_permission(
                request(&request_workspace, session_id, session_id, &request_target),
                Arc::new(AtomicBool::new(false)),
            )
            .await
    });
    let prompt = prompts.recv().await.unwrap();
    coordinator
        .resolve(
            session_id,
            &prompt.request_id,
            PermissionDecision::AllowDirectory,
        )
        .unwrap();
    assert_eq!(
        waiting.await.unwrap().unwrap(),
        PermissionDecision::AllowDirectory
    );

    let file = workspace.path().join(".mc/permissions.local.toml");
    let contents = std::fs::read_to_string(&file).unwrap();
    assert!(contents.contains(workspace.path().to_str().unwrap()));

    let later = coordinator
        .request_permission(
            request(workspace.path(), session_id, session_id, &target),
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();
    assert_eq!(later, PermissionDecision::AllowDirectory);
    assert!(matches!(
        prompts.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));

    let env_target = workspace.path().join(".env");
    let service = Arc::clone(&coordinator);
    let root = workspace.path().to_path_buf();
    let waiting = tokio::spawn(async move {
        service
            .request_permission(
                request(&root, session_id, session_id, &env_target),
                Arc::new(AtomicBool::new(false)),
            )
            .await
    });
    let protected_prompt = prompts.recv().await.unwrap();
    coordinator
        .resolve(
            session_id,
            &protected_prompt.request_id,
            PermissionDecision::Deny,
        )
        .unwrap();
    assert_eq!(waiting.await.unwrap().unwrap(), PermissionDecision::Deny);
}

#[tokio::test]
async fn protected_target_grant_is_exact_and_preserves_read_write_scope() {
    let workspace = tempdir().unwrap();
    let target = workspace.path().join(".env");
    let session_id = SessionId::new();
    let coordinator = Arc::new(PermissionCoordinator::new());
    let mut prompts = coordinator.subscribe();
    let service = Arc::clone(&coordinator);
    let root = workspace.path().to_path_buf();
    let path = target.clone();
    let read_waiting = tokio::spawn(async move {
        service
            .request_permission(
                request(&root, session_id, session_id, &path),
                Arc::new(AtomicBool::new(false)),
            )
            .await
    });
    let read_prompt = prompts.recv().await.unwrap();
    coordinator
        .resolve(
            session_id,
            &read_prompt.request_id,
            PermissionDecision::AllowDirectory,
        )
        .unwrap();
    assert_eq!(
        read_waiting.await.unwrap().unwrap(),
        PermissionDecision::AllowDirectory
    );

    let mut write_request = request(workspace.path(), session_id, session_id, &target);
    write_request.capability = PermissionCapability::Write;
    let service = Arc::clone(&coordinator);
    let write_waiting = tokio::spawn(async move {
        service
            .request_permission(write_request, Arc::new(AtomicBool::new(false)))
            .await
    });
    let write_prompt = prompts.recv().await.unwrap();
    coordinator
        .resolve(
            session_id,
            &write_prompt.request_id,
            PermissionDecision::Deny,
        )
        .unwrap();
    assert_eq!(
        write_waiting.await.unwrap().unwrap(),
        PermissionDecision::Deny
    );

    let policy = std::fs::read_to_string(workspace.path().join(".mc/permissions.local.toml"))
        .expect("policy file exists");
    assert!(policy.contains("protected_grants"));
}

#[tokio::test]
async fn deny_resolves_waiter_as_deny_and_cleans_pending_prompt() {
    let workspace = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let target = outside.path().join("secret.txt");
    let session_id = SessionId::new();
    let coordinator = Arc::new(PermissionCoordinator::new());
    let mut prompts = coordinator.subscribe();
    let service = Arc::clone(&coordinator);
    let root = workspace.path().to_path_buf();
    let path = target.clone();
    let waiting = tokio::spawn(async move {
        service
            .request_permission(
                request(&root, session_id, session_id, &path),
                Arc::new(AtomicBool::new(false)),
            )
            .await
    });
    let prompt = prompts.recv().await.unwrap();
    coordinator
        .resolve(session_id, &prompt.request_id, PermissionDecision::Deny)
        .unwrap();
    assert_eq!(waiting.await.unwrap().unwrap(), PermissionDecision::Deny);
    assert!(coordinator.pending_for_session(session_id).is_empty());
}

#[tokio::test]
async fn child_prompt_can_be_answered_by_parent_or_child_session() {
    let workspace = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let target = outside.path().join("secret.txt");
    let child_id = SessionId::new();
    let parent_id = SessionId::new();
    let other_id = SessionId::new();
    let coordinator = Arc::new(PermissionCoordinator::new());
    let mut prompts = coordinator.subscribe();
    let service = Arc::clone(&coordinator);
    let root = workspace.path().to_path_buf();
    let path = target.clone();
    let waiting = tokio::spawn(async move {
        service
            .request_permission(
                request(&root, child_id, parent_id, &path),
                Arc::new(AtomicBool::new(false)),
            )
            .await
    });
    let prompt = prompts.recv().await.unwrap();

    assert_eq!(prompt.session_id, child_id);
    assert_eq!(prompt.prompt_session_id, parent_id);
    assert_eq!(coordinator.pending_for_session(child_id).len(), 1);
    assert_eq!(coordinator.pending_for_session(parent_id).len(), 1);
    assert_eq!(coordinator.pending_for_session(other_id).len(), 0);
    assert!(coordinator.is_session_authorized(child_id, &prompt.request_id));
    assert!(coordinator.is_session_authorized(parent_id, &prompt.request_id));
    assert!(!coordinator.is_session_authorized(other_id, &prompt.request_id));
    assert!(
        coordinator
            .resolve(other_id, &prompt.request_id, PermissionDecision::AllowOnce)
            .is_err()
    );
    coordinator
        .resolve(child_id, &prompt.request_id, PermissionDecision::AllowOnce)
        .unwrap();
    assert_eq!(
        waiting.await.unwrap().unwrap(),
        PermissionDecision::AllowOnce
    );
}

#[tokio::test]
async fn cancellation_removes_the_waiting_prompt() {
    let workspace = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let target = outside.path().join("secret.txt");
    let session_id = SessionId::new();
    let coordinator = Arc::new(PermissionCoordinator::new());
    let mut prompts = coordinator.subscribe();
    let service = Arc::clone(&coordinator);
    let flag = Arc::new(AtomicBool::new(false));
    let cancel = Arc::clone(&flag);
    let root = workspace.path().to_path_buf();
    let path = target.clone();
    let waiting = tokio::spawn(async move {
        service
            .request_permission(request(&root, session_id, session_id, &path), flag)
            .await
    });
    let prompt = prompts.recv().await.unwrap();
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(matches!(waiting.await.unwrap(), Err(ToolError::Cancelled)));
    assert!(coordinator.pending_for_session(session_id).is_empty());
    assert!(
        coordinator
            .resolve(
                session_id,
                &prompt.request_id,
                PermissionDecision::AllowOnce
            )
            .is_err()
    );
}
