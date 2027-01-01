//! Data, API requests, store, worker and pure logic for the projects sidebar. No UI code.

pub mod api;
pub mod bot_sessions;
pub mod detail;
pub mod model_info;
pub mod order;
pub mod selection;
pub mod space;
pub mod status;
pub mod store;
pub mod time;
pub mod tree;
pub mod types;
pub mod worker;

#[cfg(test)]
mod api_tests;
#[cfg(test)]
mod bot_sessions_tests;
#[cfg(test)]
mod model_info_tests;
#[cfg(test)]
mod order_tests;
#[cfg(test)]
mod selection_tests;
#[cfg(test)]
mod status_tests;
#[cfg(test)]
mod store_tests;
#[cfg(test)]
mod tree_tests;
#[cfg(test)]
mod tree_web_tests;
