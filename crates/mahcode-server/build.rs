//! Rebuild `mahcode-server` when the embedded Web UI bundle changes.
//!
//! `rust-embed` embeds `frontend/dist` with `include_bytes!` in release
//! builds, so edits to files that were embedded are already tracked. It does
//! not track the folder itself: new hashed files, or a bundle built *after* a
//! compile that found no `frontend/dist`, would otherwise be ignored until
//! something else forced a rebuild. Watching the directory makes Cargo rescan
//! it and recompile this crate whenever its contents change.
//!
//! Cargo treats a missing watched path as permanently stale, which would
//! recompile this crate on every build of a checkout without a frontend
//! build. To avoid that, an empty (git-ignored) `frontend/dist` directory is
//! created when absent; `npm run build` later fills it, which Cargo notices.

use std::path::Path;

const DIST: &str = "../../frontend/dist";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let dist = Path::new(DIST);
    if !dist.exists() && dist.parent().is_some_and(Path::is_dir) {
        // Best effort: a read-only source tree just falls back to rebuilding.
        let _ = std::fs::create_dir(dist);
    }
    println!("cargo:rerun-if-changed={DIST}");
}
