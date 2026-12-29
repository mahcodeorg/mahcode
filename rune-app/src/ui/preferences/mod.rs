//! The bot preferences dialog: shell, navigation, and per-opening isolated session state.

mod actions;
mod avatar;
mod general;
mod mailbox;
mod permissions;
mod schedules;
mod telegram;
mod utility;

use std::sync::mpsc::{Receiver, Sender};

use rune::{El, SecretInput, TextEdit, col, text};

use super::kit::picker::PickerState;
use super::kit::{
    self, NavGroup, NavItem, SaveFooter, SettingsShell, Theme, Tone, avatar as kit_avatar, icons,
};
use super::state::State;
use crate::model::overview::types::{Automation, MailboxInfo};
use crate::model::settings::draft::BotDraft;
use crate::model::settings::schedule::BuilderState;
use crate::model::settings::types::{
    BotAccess, Command, PermissionInfo, PersonalTelegramStatus, SchedulePreview, SettingsPage,
    StampedCommand, StampedReply,
};
use crate::model::settings::worker;
use crate::model::source::Source;
use crate::model::types::Bot;

pub use actions::serve_pending;

/// Editable text-field buffers mirrored into `BotDraft`.
#[derive(Default)]
pub struct GeneralFields {
    pub name: TextEdit,
    pub description: TextEdit,
    pub belongs_to: TextEdit,
    pub instructions: TextEdit,
    pub keep_turns: TextEdit,
    pub telegram_emoji: TextEdit,
    pub private_typed: TextEdit,
}

impl GeneralFields {
    pub fn from_draft(draft: &BotDraft) -> GeneralFields {
        GeneralFields {
            name: TextEdit::new(draft.name.clone()),
            description: TextEdit::new(draft.description.clone()),
            belongs_to: TextEdit::new(draft.belongs_to.clone()),
            instructions: TextEdit::new(draft.instructions.clone()),
            keep_turns: TextEdit::new(draft.keep_recent_turns.clone()),
            telegram_emoji: TextEdit::new(draft.telegram_emoji.clone()),
            private_typed: TextEdit::default(),
        }
    }
}

/// Mailbox page draft & status.
#[derive(Default)]
pub struct MailboxState {
    pub info: Option<MailboxInfo>,
    pub loading: bool,
    pub load_error: Option<String>,
    pub supported: bool,
    pub enabled: bool,
    pub file: TextEdit,
    pub branch: TextEdit,
    pub instructions: TextEdit,
    pub saving: bool,
    pub checking: bool,
    pub check_result: Option<String>,
    pub error: Option<String>,
    pub taken_by: Option<String>,
    pub take_over: bool,
}

impl MailboxState {
    /// What differs from the daemon's record, as `useAgentMailbox.ts` decides it. Without a
    /// mailbox only switching it on is a change.
    pub fn dirty(&self) -> bool {
        let Some(info) = &self.info else {
            return false;
        };
        let Some(saved) = &info.mailbox else {
            return self.enabled;
        };
        self.enabled != saved.enabled
            || self.file.text.trim() != saved.file
            || self.branch.text.trim() != saved.branch
            || self.instructions.text.trim() != saved.instructions
            || self.take_over
    }

    /// Fills the fields from the daemon's record.
    pub fn reset_fields(&mut self, info: &MailboxInfo) {
        let mailbox = info.mailbox.as_ref();
        self.enabled = mailbox.is_some_and(|m| m.enabled);
        self.file = TextEdit::new(
            mailbox
                .map(|m| m.file.clone())
                .or_else(|| info.suggested_file.clone())
                .unwrap_or_default(),
        );
        self.branch = TextEdit::new(mailbox.map(|m| m.branch.clone()).unwrap_or_default());
        self.instructions =
            TextEdit::new(mailbox.map(|m| m.instructions.clone()).unwrap_or_default());
    }
}

/// Schedule editor modal state.
pub struct ScheduleEditor {
    pub editing_id: Option<String>,
    pub name: TextEdit,
    pub prompt: TextEdit,
    pub enabled: bool,
    pub builder: BuilderState,
    pub every: TextEdit,
    pub time: TextEdit,
    pub month_day: TextEdit,
    pub once_at: TextEdit,
    pub cron_expr: TextEdit,
    pub timezone: TextEdit,
    pub tz_query: TextEdit,
    pub mode_open: bool,
    pub unit_open: bool,
    pub weekday_open: bool,
    pub tz_open: bool,
    pub cal_open: bool,
    pub cal_year: i32,
    pub cal_month: u32,
    pub submitted: bool,
    pub saving: bool,
    pub error: Option<String>,
    pub preview_seq: u64,
    pub preview_loading: bool,
    pub preview: Option<SchedulePreview>,
    pub preview_error: Option<String>,
}

/// Schedules page state.
#[derive(Default)]
pub struct SchedulesState {
    pub items: Vec<Automation>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub busy_id: Option<String>,
    pub deleting_id: Option<String>,
    pub editor: Option<ScheduleEditor>,
}

/// Permissions & folder access page state.
#[derive(Default)]
pub struct PermissionsState {
    pub items: Vec<PermissionInfo>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub unlock_asking: bool,
    pub access: Option<BotAccess>,
    pub access_error: Option<String>,
    pub access_busy: bool,
    pub add_folder_open: bool,
    pub add_folder_path: TextEdit,
    pub add_folder_write: bool,
}

/// Personal Telegram page state. Token lives only in a `SecretInput` and is wiped on drop/submit.
pub struct TelegramState {
    pub status: Option<PersonalTelegramStatus>,
    pub loading: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub connect_error: Option<String>,
    pub token: SecretInput,
    pub unpair_confirm: bool,
}

impl Default for TelegramState {
    fn default() -> TelegramState {
        TelegramState {
            status: None,
            loading: false,
            busy: false,
            error: None,
            connect_error: None,
            token: SecretInput::default().single_line(),
            unpair_confirm: false,
        }
    }
}

/// Everything belonging to one open dialog session. Created fresh on every `open_preferences`
/// and dropped on close, so no state can ever leak between bots or reopenings.
pub struct OpenSession {
    pub generation: u64,
    pub bot_id: String,
    pub page: SettingsPage,
    pub phone_menu: bool,
    pub draft: BotDraft,
    pub fields: GeneralFields,
    pub saving: bool,
    /// The bot's changes of a save that waits for the mailbox to be saved first.
    pub queued_patch: Option<serde_json::Value>,
    pub error: Option<String>,
    pub confirm_delete: bool,
    pub delete_folder: bool,
    pub deleting: bool,
    pub delete_error: Option<String>,
    pub private_confirming: bool,
    pub private_busy: bool,
    pub private_error: Option<String>,
    pub avatar_filter: &'static str,
    pub utility_picker: PickerState,
    pub schedules: SchedulesState,
    pub mailbox: MailboxState,
    pub permissions: PermissionsState,
    pub telegram: TelegramState,
}

impl OpenSession {
    pub fn new(generation: u64, bot: &Bot, page: SettingsPage) -> OpenSession {
        let draft = BotDraft::from_bot(bot);
        let fields = GeneralFields::from_draft(&draft);
        OpenSession {
            generation,
            bot_id: bot.id.clone(),
            page,
            phone_menu: false,
            draft,
            fields,
            saving: false,
            queued_patch: None,
            error: None,
            confirm_delete: false,
            delete_folder: false,
            deleting: false,
            delete_error: None,
            private_confirming: false,
            private_busy: false,
            private_error: None,
            avatar_filter: "all",
            utility_picker: PickerState::default(),
            schedules: SchedulesState::default(),
            mailbox: MailboxState::default(),
            permissions: PermissionsState::default(),
            telegram: TelegramState::default(),
        }
    }

    pub fn busy(&self) -> bool {
        self.saving || self.deleting || self.mailbox.saving
    }

    pub fn sync_draft_from_fields(&mut self) {
        self.draft.name = self.fields.name.text.clone();
        self.draft.description = self.fields.description.text.clone();
        self.draft.belongs_to = self.fields.belongs_to.text.clone();
        self.draft.instructions = self.fields.instructions.text.clone();
        self.draft.keep_recent_turns = self.fields.keep_turns.text.clone();
        self.draft.telegram_emoji = self.fields.telegram_emoji.text.clone();
    }

    pub fn sync_from_bots(&mut self, bots: &[Bot]) {
        let Some(bot) = bots.iter().find(|b| b.id == self.bot_id) else {
            return;
        };
        let old_name = self.draft.name.clone();
        let old_desc = self.draft.description.clone();
        let old_owner = self.draft.belongs_to.clone();
        let old_inst = self.draft.instructions.clone();
        let old_turns = self.draft.keep_recent_turns.clone();
        let old_emoji = self.draft.telegram_emoji.clone();
        self.draft.sync_from_bot(bot);
        if self.fields.name.text == old_name && self.draft.name != old_name {
            self.fields.name = TextEdit::new(self.draft.name.clone());
        }
        if self.fields.description.text == old_desc && self.draft.description != old_desc {
            self.fields.description = TextEdit::new(self.draft.description.clone());
        }
        if self.fields.belongs_to.text == old_owner && self.draft.belongs_to != old_owner {
            self.fields.belongs_to = TextEdit::new(self.draft.belongs_to.clone());
        }
        if self.fields.instructions.text == old_inst && self.draft.instructions != old_inst {
            self.fields.instructions = TextEdit::new(self.draft.instructions.clone());
        }
        if self.fields.keep_turns.text == old_turns && self.draft.keep_recent_turns != old_turns {
            self.fields.keep_turns = TextEdit::new(self.draft.keep_recent_turns.clone());
        }
        if self.fields.telegram_emoji.text == old_emoji && self.draft.telegram_emoji != old_emoji {
            self.fields.telegram_emoji = TextEdit::new(self.draft.telegram_emoji.clone());
        }
    }
}

/// Top-level preferences holder: only the current open session (if any), the monotonic opening
/// generation counter, and the background command channel.
#[derive(Default)]
pub struct Preferences {
    pub session: Option<OpenSession>,
    next_generation: u64,
    commands: Option<Sender<StampedCommand>>,
}

impl Preferences {
    pub fn connect(&mut self, commands: Sender<StampedCommand>) {
        self.commands = Some(commands);
    }

    pub fn is_open(&self) -> bool {
        self.session.is_some()
    }

    pub fn busy(&self) -> bool {
        self.session.as_ref().is_some_and(OpenSession::busy)
    }

    pub(super) fn next_gen(&mut self) -> u64 {
        self.next_generation = self.next_generation.wrapping_add(1);
        self.next_generation
    }

    pub(super) fn send(&self, cmd: Command) {
        let Some(ses) = &self.session else {
            return;
        };
        if let Some(tx) = &self.commands {
            let _ = tx.send(StampedCommand {
                generation: ses.generation,
                command: cmd,
            });
        }
    }

    pub fn sync_from_bots(&mut self, bots: &[Bot]) {
        // A bot deleted elsewhere takes its dialog with it.
        if self.session.as_ref().is_some_and(|ses| {
            !ses.busy() && !bots.iter().any(|bot| bot.id == ses.bot_id)
        }) {
            self.session = None;
        }
        if let Some(ses) = self.session.as_mut() {
            ses.sync_from_bots(bots);
        }
    }

    pub fn sync_draft_from_fields(&mut self) {
        if let Some(ses) = self.session.as_mut() {
            ses.sync_draft_from_fields();
        }
    }
}

/// Runs any queued preference commands synchronously (for tests and fixtures).
#[allow(dead_code)]
pub fn serve_all(state: &mut State, rx: &Receiver<StampedCommand>, source: &Source) {
    while let Ok(stamped) = rx.try_recv() {
        let reply = worker::execute(source, stamped.command);
        state.apply_preferences(StampedReply {
            generation: stamped.generation,
            reply,
        });
    }
}

fn nav_items(draft: &BotDraft, has_mailbox: bool) -> Vec<NavItem<'static, SettingsPage>> {
    let mut items = vec![
        NavItem {
            id: SettingsPage::General,
            label: "General",
            icon: &icons::FILE_TEXT,
            tone: Tone::Unread,
        },
        NavItem {
            id: SettingsPage::Avatar,
            label: "Avatar",
            icon: &icons::PALETTE,
            tone: Tone::Accent,
        },
        NavItem {
            id: SettingsPage::Utility,
            label: "Utility model",
            icon: &icons::CHIP,
            tone: Tone::Worker,
        },
        NavItem {
            id: SettingsPage::Schedules,
            label: "Schedules",
            icon: &icons::CALENDAR,
            tone: Tone::Success,
        },
    ];
    if draft.personal {
        items.push(NavItem {
            id: SettingsPage::Permissions,
            label: "Permissions",
            icon: &icons::SHIELD,
            tone: Tone::Success,
        });
    }
    if !draft.personal && has_mailbox {
        items.push(NavItem {
            id: SettingsPage::Mailbox,
            label: "Agent mailbox",
            icon: &icons::MAIL,
            tone: Tone::Danger,
        });
    }
    if draft.telegram_supported || draft.personal {
        items.push(NavItem {
            id: SettingsPage::Telegram,
            label: "Telegram",
            icon: &icons::PLANE,
            tone: Tone::Unread,
        });
    }
    items
}

pub fn view(s: &State, theme: &Theme, width: f32, _height: f32) -> Option<El> {
    let ses = s.preferences.session.as_ref()?;
    let draft = &ses.draft;
    let bot = s.bots.iter().find(|b| b.id == ses.bot_id)?;
    let busy = ses.busy();
    let display_name = if draft.name.trim().is_empty() {
        bot.name.as_str()
    } else {
        draft.name.trim()
    };
    let header = rune::row()
        .gap(kit::space::S + 2.0)
        .center_y()
        .child(kit_avatar::view(
            kit_avatar::Face {
                name: display_name,
                icon: &draft.icon,
                color: &bot.color,
                mood: kit_avatar::Mood::Idle,
            },
            32.0,
            theme,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(display_name.to_owned())
                        .font(theme.text(kit::size::CARD, 600.0))
                        .color(theme.fg)
                        .truncate(),
                )
                .child(
                    text("Bot settings")
                        .font(theme.text(kit::size::TINY, 450.0))
                        .color(theme.faint)
                        .truncate(),
                ),
        );

    let items = nav_items(draft, ses.mailbox.supported);
    let groups = [NavGroup {
        heading: None,
        items: &items,
    }];

    let phone = width < kit::SETTINGS_PHONE_BREAK;
    let mut content = col().w_full().gap(kit::space::L);
    if let Some(err) = &ses.error {
        content = content.child(kit::notice(theme, "prefs-error", Tone::Danger, err.clone()));
    }
    content = content.child(
        col()
            .key(format!("prefs-page-{:?}", ses.page))
            .w_full()
            .child(match ses.page {
                SettingsPage::General => general::view(ses, bot, draft, theme, phone),
                SettingsPage::Avatar => avatar::view(ses, bot, draft, theme),
                SettingsPage::Utility => utility::view(s, ses, draft, theme),
                SettingsPage::Schedules => schedules::view(ses, bot, theme),
                SettingsPage::Permissions => permissions::view(ses, bot, draft, theme),
                SettingsPage::Mailbox => mailbox::view(ses, bot, theme),
                SettingsPage::Telegram => telegram::view(ses, bot, draft, theme),
            }),
    );

    let dirty = draft.is_dirty() || ses.mailbox.dirty();
    let done_only = matches!(ses.page, SettingsPage::Schedules | SettingsPage::Mailbox) && !dirty;
    let can_save = !busy && draft.validation_error().is_none() && dirty;
    let footer = kit::save_footer(
        theme,
        SaveFooter {
            key: "prefs",
            done_only,
            can_save,
            saving: ses.saving || ses.mailbox.saving,
            busy,
            save_label: "Save settings",
        },
        State::close_preferences,
        State::save_preferences,
    );

    Some(kit::settings_shell(
        theme,
        SettingsShell {
            key: "prefs",
            aria_label: "Bot settings",
            header,
            groups: &groups,
            active: ses.page,
            phone,
            phone_menu: ses.phone_menu,
            phone_context: display_name,
            close_disabled: busy,
            footer: Some(footer),
            content,
        },
        |s: &mut State, page| s.select_preferences_page(page),
        |s: &mut State| {
            if let Some(ses) = s.preferences.session.as_mut() {
                ses.phone_menu = true;
            }
        },
        State::close_preferences,
    ))
}

/// Overlays rendered above the preferences dialog (schedules editor / delete confirm, utility picker).
pub fn overlays(s: &State, theme: &Theme, width: f32, height: f32) -> Vec<El> {
    let Some(ses) = s.preferences.session.as_ref() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(ov) = schedules::overlays(ses, theme) {
        out.push(ov);
    }
    if ses.utility_picker.open {
        out.push(kit::picker::view(
            theme,
            &ses.utility_picker,
            utility::picker_data(s),
            utility::picker_host(),
            kit::picker::Frame {
                anchor: utility::PICKER_ANCHOR,
                width: width.min(520.0) - 2.0 * kit::space::L,
                window_height: height,
                sheet: width < kit::SETTINGS_PHONE_BREAK,
            },
        ));
    }
    out
}
