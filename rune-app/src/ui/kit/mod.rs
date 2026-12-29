//! Reusable parts. They take plain data and callbacks and know nothing about bots, chats or the
//! app's state, so another screen can use them unchanged.

pub mod avatar;
mod basics;
mod card;
mod composer;
mod dialog;
mod disclosure;
mod fold;
pub mod icons;
mod items;
mod markdown;
mod notice;
mod rows;
mod search;
mod section;
mod sidebar_items;
mod theme;

pub use basics::{
    Look, badge, button, centered_note, chip, dot, focusable, icon_button, small_button, status,
};
pub use card::{Card, card_title, clamped, footer, stamp};
pub use composer::{Field, branch_label, field, model_label, panel, send_button, stop_button};
pub use dialog::{Confirm, Dialog, confirm, dialog};
pub use disclosure::{Disclosure, code_block};
pub use fold::{divider, fold_line, meta_line, progress};
pub use items::{Meter, Profile, Schedule, meter, profile, schedule, title_bar};
pub use markdown::{Prose, markdown};
pub use notice::{ask_card, banner, delivery_line, jump_button, link_button};
pub use rows::{Entry, bar, entry, error, info_row, note, skeleton, switch_mark};
pub use search::search_field;
pub use section::{Head, card, count_pill, section};
pub use sidebar_items::{
    BotNotice, BotRowData, GaugeTone, ProjectCard, RingState, SessionRowData, bot_row,
    context_gauge, face_button, face_strip, fold_heading, indented, model_pill, more_row,
    project_card, section_heading, session_row, state_ring, worktree_row,
};
pub use theme::{Shades, Theme, Tone, radius, size, space};
