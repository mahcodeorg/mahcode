use std::time::{Duration, Instant};

use mahcode_core::SessionId;

use crate::scoped_tokens::{DEFAULT_SCOPED_TOKEN_TTL, ScopedTokenRegistry, issue, lookup};

#[test]
fn issue_lookup_and_revoke_on_drop() {
    let sid = SessionId::new();
    let guard = issue(sid, &["permission_prompt"], DEFAULT_SCOPED_TOKEN_TTL);
    let raw = guard.as_str().to_string();

    assert!(raw.starts_with("mcs_"));
    assert!(raw.len() > 40);

    let scope = lookup(&raw).expect("freshly issued token should resolve");
    assert_eq!(scope.session_id, sid);
    assert_eq!(*scope.allowed_tools, ["permission_prompt".to_string()]);

    assert!(lookup("mcs_nonexistent").is_none());
    assert!(lookup("invalid_prefix_token").is_none());

    drop(guard);
    assert!(lookup(&raw).is_none(), "dropping guard must revoke token");
}

#[test]
fn tokens_are_distinct_and_redacted_in_debug() {
    let sid = SessionId::new();
    let a = issue(sid, &["permission_prompt"], DEFAULT_SCOPED_TOKEN_TTL);
    let b = issue(sid, &["permission_prompt"], DEFAULT_SCOPED_TOKEN_TTL);

    assert_ne!(a.as_str(), b.as_str());
    let dbg = format!("{a:?}");
    assert!(!dbg.contains(a.as_str()));
    assert!(dbg.contains("REDACTED"));
}

#[test]
fn expired_tokens_are_rejected_and_pruned() {
    let registry = ScopedTokenRegistry::new();
    let sid = SessionId::new();
    let t0 = Instant::now();

    let (tok_short, _) = registry.insert_at(sid, crate::scoped_tokens::owned(&["permission_prompt"]), Duration::from_secs(5), t0);
    let (tok_long, _) =
        registry.insert_at(sid, crate::scoped_tokens::owned(&["permission_prompt"]), Duration::from_secs(60), t0);
    assert_eq!(registry.len(), 2);

    // Before expiry: both valid.
    assert!(
        registry
            .lookup_at(&tok_short, t0 + Duration::from_secs(4))
            .is_some()
    );

    // At/after expiry: short is rejected and pruned, long remains.
    assert!(
        registry
            .lookup_at(&tok_short, t0 + Duration::from_secs(5))
            .is_none()
    );
    assert_eq!(registry.len(), 1);
    assert!(
        registry
            .lookup_at(&tok_long, t0 + Duration::from_secs(5))
            .is_some()
    );
}
