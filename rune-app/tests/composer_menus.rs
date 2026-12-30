//! Integration tests for composer slash commands, `@` mentions, and prompt history
//! (PARITY items 12, 13, 14).

#[path = "composer_menus/history.rs"]
mod history;
#[path = "composer_menus/mentions.rs"]
mod mentions;
#[path = "composer_menus/slash.rs"]
mod slash;
#[path = "composer_menus/support.rs"]
mod support;
