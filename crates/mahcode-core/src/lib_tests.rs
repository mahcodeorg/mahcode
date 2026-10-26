//! Unit tests for crate-level `mahcode-core` exports.
//!
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of the implementation file.

use super::VERSION;

#[test]
fn version_matches_cargo_pkg_version() {
    assert!(!VERSION.is_empty());
    assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
}
