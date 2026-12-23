//! Test seam for code that depends on which engine CLIs the host has installed.

use std::cell::Cell;

thread_local! {
    static ASSUME_INSTALLED: Cell<bool> = const { Cell::new(false) };
}

/// While alive, `ExternalEngineKind::is_installed` reports `true` on this
/// thread, so a test does not depend on `agy`, `claude` or `codex` being on the
/// machine. Thread-local: parallel tests are unaffected, and it only covers
/// code running on the test's own thread (the default `#[tokio::test]` runtime).
/// It does not make `find_binary` return a path.
pub(crate) struct AssumeEnginesInstalled {
    previous: bool,
}

impl AssumeEnginesInstalled {
    pub(crate) fn new() -> Self {
        Self {
            previous: ASSUME_INSTALLED.replace(true),
        }
    }
}

impl Drop for AssumeEnginesInstalled {
    fn drop(&mut self) {
        ASSUME_INSTALLED.set(self.previous);
    }
}

pub(crate) fn assumed_installed() -> bool {
    ASSUME_INSTALLED.get()
}
