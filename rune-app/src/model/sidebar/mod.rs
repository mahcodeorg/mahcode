//! Data, API requests, store and worker for the projects sidebar. No UI code.

pub mod api;
pub mod store;
pub mod types;
pub mod worker;

#[cfg(test)]
mod api_tests;
#[cfg(test)]
mod store_tests;
