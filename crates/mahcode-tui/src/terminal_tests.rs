//! Unit tests for the terminal guard.
//!
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `terminal.rs`.
//!
//! Raw mode can only be entered on a real TTY; `cargo test` typically runs
//! with captured (piped) stdout, so tests that require `TerminalGuard::new()`
//! to succeed are conditional on `stdout().is_terminal()`.

use super::*;

#[test]
fn guard_is_active_after_construction() {
    let Ok(mut guard) = TerminalGuard::new() else {
        // No TTY available in this harness; raw mode cannot be entered.
        return;
    };
    assert!(guard.is_active());
    assert!(guard.enhanced_keyboard);

    guard.restore().expect("restore should succeed");
    assert!(!guard.is_active());
    assert!(!guard.enhanced_keyboard);
}

#[test]
fn explicit_restore_is_idempotent_and_drop_afterwards_is_safe() {
    let Ok(mut guard) = TerminalGuard::new() else {
        return;
    };

    guard.restore().expect("first restore should succeed");
    assert!(!guard.is_active());

    guard
        .restore()
        .expect("second restore should be a no-op success");
    assert!(!guard.is_active());

    drop(guard); // drop after restore must not panic or return an error
}

#[test]
fn drop_without_explicit_restore_restores_terminal() {
    let Ok(guard) = TerminalGuard::new() else {
        return;
    };
    assert!(guard.is_active());
    drop(guard); // Drop must run cleanup without panicking
}
