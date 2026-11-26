//! # `mahcode-browser`
//!
//! Optional module (cargo feature `browser` of `mahcode-server` /
//! `mahcode-cli`, off by default). Browser control: drive the user's real Chromium browser through the
//! mahcode extension (Claude-in-Chrome-compatible tool surface).
//!
//! ```text
//! agent tool ─► BrowserBridge ─► <config>/browser/<pid>.sock ─► `mahcode browser host`
//!            ─► native messaging (stdio) ─► MV3 extension ─► CDP / chrome.scripting
//! ```
//!
//! The native host is the mahcode binary itself (Chrome launches it when the
//! extension calls `connectNative`). It listens on a private Unix socket; the
//! daemon connects per tool call, so daemon restarts never break the browser
//! link and several browsers can be connected at once.
//!
//! The MV3 extension lives in `extension/` and is embedded in the binary.

#![cfg(unix)]

pub mod bridge;
pub mod extension;
pub mod guard;
pub mod host;
pub mod install;
pub mod mask;
pub mod policy;
pub mod process_info;
pub mod protocol;
pub mod reload;
pub mod save;
pub mod tools;

pub use policy::configure;

#[cfg(test)]
#[path = "bridge_tests.rs"]
mod bridge_tests;
#[cfg(test)]
#[path = "guard_tests.rs"]
mod guard_tests;
#[cfg(test)]
#[path = "host_tests.rs"]
mod host_tests;
#[cfg(test)]
#[path = "install_tests.rs"]
mod install_tests;
#[cfg(test)]
#[path = "mask_tests.rs"]
mod mask_tests;
#[cfg(test)]
#[path = "policy_tests.rs"]
mod policy_tests;
#[cfg(test)]
#[path = "process_info_tests.rs"]
mod process_info_tests;
#[cfg(test)]
#[path = "protocol_tests.rs"]
mod protocol_tests;
#[cfg(test)]
#[path = "reload_tests.rs"]
mod reload_tests;
#[cfg(test)]
#[path = "save_tests.rs"]
mod save_tests;
#[cfg(test)]
#[path = "tools_tests.rs"]
mod tools_tests;
