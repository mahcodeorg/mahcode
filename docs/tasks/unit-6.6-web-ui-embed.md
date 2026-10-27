# Unit 6.6 Task: Embed Web UI into mahcode-server

## Objective
Wire the production React SPA bundle (`frontend/dist`) into `crates/mahcode-server` so that when `mahcode-server` is built with `--features web-ui`, it serves the high-fidelity Web UI assets at `http://localhost:4040` with SPA fallback.

## Files to Modify
1. `crates/mahcode-server/src/assets.rs`:
   - Change `#[folder = "frontend/dist"]` to `#[folder = "../../frontend/dist"]` because `rust-embed` resolves paths relative to the crate's `Cargo.toml` directory.
2. `crates/mahcode-server/src/assets_tests.rs`:
   - Support both default (no `web-ui` feature) and `web-ui` feature modes:
     - When `cfg(not(feature = "web-ui"))`: test that `/` serves `DEFAULT_HTML`.
     - When `cfg(feature = "web-ui")`: test that `/` serves the embedded `index.html` (containing `<div id="root"></div>`), and that an asset request like `/assets/...` or a client route like `/sessions/123` serves `index.html` or the asset with proper content-type.
3. Verification:
   - Run `cargo check --workspace`
   - Run `cargo test -p mahcode-server`
   - Run `cargo test -p mahcode-server --features web-ui`
   - Run `cargo clippy --workspace -- -D warnings`
