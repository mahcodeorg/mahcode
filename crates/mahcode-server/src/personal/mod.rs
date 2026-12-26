//! Personal bots: a bot that belongs to a person, not to a project.
//!
//! It is an ordinary bot with its own marked project (a folder), plus a set of
//! permission switches that the daemon enforces on every tool it offers.

pub(crate) mod access;
pub(crate) mod agy;
pub(crate) mod codex;
pub(crate) mod engine_home;
pub(crate) mod engines;
pub(crate) mod guard;
pub(crate) mod home;
pub(crate) mod lock;
pub(crate) mod messages;
pub(crate) mod native;
pub mod permissions;
pub(crate) mod policy;
pub(crate) mod prompt;
pub(crate) mod routes;
pub(crate) mod skills;
pub(crate) mod turn_limit;

pub use permissions::{BotKind, BotPermissions};
pub(crate) use policy::policy_for;

#[cfg(test)]
#[path = "routes_tests.rs"]
pub(crate) mod routes_tests;
#[cfg(test)]
#[path = "policy_tests.rs"]
mod policy_tests;
#[cfg(test)]
#[path = "engines_tests.rs"]
mod engines_tests;
#[cfg(test)]
#[path = "engine_home_tests.rs"]
mod engine_home_tests;
