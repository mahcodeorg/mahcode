//! The bot overview's data: what it reads, the few actions it offers, and what is held of the
//! answers. No UI code.

pub mod api;
pub mod quota;
pub mod store;
pub mod text;
pub mod types;
pub mod worker;

#[cfg(test)]
mod api_tests;
#[cfg(test)]
mod store_tests;
#[cfg(test)]
mod text_tests;
