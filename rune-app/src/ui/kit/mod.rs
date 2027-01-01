//! Reusable parts. They take plain data and callbacks and know nothing about bots, chats or the
//! app's state, so another screen can use them unchanged.

mod activity_line;
pub mod avatar;
mod basics;
mod calendar;
mod card;
mod choice;
mod composer;
mod controls;
mod copy_button;
mod dialog;
pub mod diff;
mod disclosure;
mod dropdown;
mod fold;
mod format;
pub mod icons;
mod items;
mod list;
mod markdown;
mod menu;
mod motion;
mod notice;
pub mod picker;
mod popover;
mod progress_card;
mod provider_icon;
mod quiet_line;
mod rows;
mod search;
pub mod section;
mod segmented;
mod settings;
pub mod sheet;
mod sidebar_items;
mod slider;
mod summary;
mod theme;
mod timeline_row;
mod toast;

pub use activity_line::{ActivityLine, activity_line};
pub use basics::{
    Look, badge, button, centered_note, chip, disabled_small_button, dot, focusable, icon_button,
    small_button, small_button_unless, status,
};
pub use calendar::{Calendar, calendar, days_in_month, first_weekday_monday};
pub use card::{Card, card_title, clamped, footer, stamp};
pub use choice::{Choice, Choices, Hint, choice_card};
pub use composer::{
    Field, branch_button, field, model_label, panel, running_glow, send_button, stop_button,
};
pub use controls::{
    Select, SelectOption, TextArea, TextField, TextFieldCb, checkbox_row, select, select_menu,
    switch, text_area, text_field, text_field_cb,
};
pub use copy_button::{Copy, CopyLook, copy_button};
pub use dialog::{Confirm, Dialog, confirm, dialog, dialog_tx, sheet_dialog_tx};
pub use disclosure::{Disclosure, code_block, code_block_with};
pub use dropdown::dropdown;
pub use fold::{divider, fold_line, meta_line, progress};
pub use format::{WAITING_FOR_SLOT, format_duration, retry_text};
pub use items::{Meter, Profile, Schedule, meter, meter_compact, profile, schedule, title_bar};
pub use list::{Row, key_hint, list_row, section_title};
pub use markdown::{Prose, alt_text, markdown, markdown_decorated, markdown_with_images};
pub use menu::{MenuAnchor, MenuEntry, MenuItem, MenuSpec, menu, menu_preview};
pub use motion::{
    CONDENSE_FINISH_SECS, CONDENSE_READ_SECS, CONDENSE_THINK_SECS, CONDENSE_WAIT_SECS,
    CONDENSE_WRITE_SECS, Condense, CondenseStage, LOADING_DELAY_SECS, PULSE_DOT_SECS, RingVariant,
    SHIMMER_SECS, SLIDE_SECS, SNAKE_CALM_SECS, SNAKE_SECS, STAGE_IN_SECS, Shimmer, SnakeBorder,
    SnakeRing, Sweep, calm_ring_stops, condense, loading_block, loading_line, loading_pane,
    pulse_dot, shimmer, slide_in, slide_in_fraction, snake_border, snake_ring, spinner_ring,
    stage_in, sweep,
};
pub use notice::{ask_card, banner, delivery_line, jump_button, link_button, notice, notice_box};
pub use popover::{Popover, popover};
pub use progress_card::{ProgressCard, progress_card, progress_error};
pub use provider_icon::{antigravity_pixels, engine_key, provider_icon};
pub use quiet_line::{QuietLine, QuietRow, detail_rail};
pub use rows::{
    Entry, EntryLive, bar, bar_sized, entry, entry_compact, error, info_row, note, skeleton,
    switch_mark,
};
pub use search::{Search, search_field};
pub use section::{Head, card, count_pill, rule, section, section_compact};
pub use segmented::{Segment, segmented, segmented_motion};
pub use settings::{
    NavGroup, NavItem, SETTINGS_PHONE_BREAK, SaveFooter, SettingsShell, save_footer,
    section_header, section_header_opt, setting_row, settings_group, settings_shell,
};
pub use sidebar_items::{
    BotNotice, BotRowData, GaugeTone, GitSummary, HeaderFrame, ProjectCard, RingState,
    SessionRowData, WorkspaceLine, bot_row, context_gauge, empty_line, face_button, face_strip,
    fold_heading, indented, model_pill, more_row, project_card, section_heading, session_row,
    state_ring, workspace_line, worktree_row,
};
pub use sidebar_items::{add_button, heading_with_add};
pub use slider::step_slider;
pub use summary::{format_commas, stage_label, words_text};
pub use theme::{Insets, Shades, Theme, Tone, radius, size, space};
pub use timeline_row::{TimelineRow, TimelineTone};
pub use toast::{Toast, ToastTone, toast, toast_layer};

/// A field's placeholder, set off so that the caret of an empty field does not cover its first
/// letter.
pub(crate) fn placeholder(words: &str) -> String {
    format!("\u{2009}{words}")
}
