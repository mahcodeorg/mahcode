//! The native mahcode app.
//!
//! [`model`] is the data side (types, API client, transcript paging) and holds no UI code, so it
//! can be tested on its own and reused on phones. [`ui`] is the Rune view, and [`loader`] runs
//! the reads off the UI thread.

pub mod connection;
pub mod loader;
pub mod model;
pub mod ui;
