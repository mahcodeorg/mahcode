//! 3D characters for personal bots.
//!
//! Models are not shipped with mahcode. The daemon downloads one from the public
//! repository the first time a bot needs it, checks its size and SHA-256 against
//! the catalog built into the binary, keeps it in the data directory and serves
//! it to every client from there. Only catalog ids can be asked for.

pub(crate) mod routes;
mod store;

pub(crate) use store::{ANIMATIONS, animation_file, model_id_of_icon, prefetch};

#[cfg(test)]
#[path = "store_tests.rs"]
mod store_tests;
