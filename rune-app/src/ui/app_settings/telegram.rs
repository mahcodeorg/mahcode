//! Telegram settings page, matching `TelegramSection.tsx`, `PersonalTelegramPart.tsx`,
//! `BotPairing.tsx`, and `VoiceMessagesLine.tsx`.

use std::fmt;

use chrono::{DateTime, Local};
use rune::{El, TextEdit, Tx, col, el, row, text, text_input};

use crate::model::app_prefs::SettingsSection;
use crate::model::settings::telegram::{
    TelegramAccount, TelegramBotInfo, TelegramPersonalAction, TelegramStatus, TelegramSystemAction,
};
use crate::model::settings::types::{
    Command, InviteInfo, PersonalTelegramBot, PersonalTelegramStatus, TelegramError,
};
use crate::ui::State;
use crate::ui::kit::avatar as kit_avatar;
use crate::ui::kit::{self, Confirm, Look, Theme, Tone, focusable, icons, radius, size, space};

const POLL_FAST_SECS: f64 = 2.0;
const POLL_SLOW_SECS: f64 = 10.0;
const POLL_WAKE_KEY: rune::WakeKey = rune::WakeKey::new(0x7467_706f_6c6c_0001_u64);

const STEPS: [&str; 4] = [
    "1. Open @BotFather in Telegram.",
    "2. Send /newbot.",
    "3. Choose a name, then a username ending in “bot”.",
    "4. Copy the token it sends you and paste it below.",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TelegramConfirm {
    DisconnectSystem,
    UnlinkSystem {
        user_id: String,
    },
    DisconnectPersonal,
    UnpairPersonal {
        bot_id: String,
        bot_name: String,
        paired_name: String,
    },
}

pub struct TelegramSettingsState {
    pub system_status: Option<TelegramStatus>,
    pub system_loading: bool,
    pub system_busy: bool,
    pub system_failure: Option<String>,
    pub system_notice: Option<String>,
    pub system_token: TextEdit,
    pub system_seq: u64,
    pub system_next_poll_at: f64,
    pub personal_status: Option<PersonalTelegramStatus>,
    pub personal_loading: bool,
    pub personal_busy: bool,
    pub personal_failure: Option<String>,
    pub personal_token: TextEdit,
    pub personal_seq: u64,
    pub personal_next_poll_at: f64,
    pub voice_state: Option<String>,
    pub voice_seq: u64,
    pub copied_bot_id: Option<String>,
    pub confirm: Option<TelegramConfirm>,
}

impl Default for TelegramSettingsState {
    fn default() -> Self {
        Self {
            system_status: None,
            system_loading: false,
            system_busy: false,
            system_failure: None,
            system_notice: None,
            system_token: TextEdit::default().secure(),
            system_seq: 0,
            system_next_poll_at: 0.0,
            personal_status: None,
            personal_loading: false,
            personal_busy: false,
            personal_failure: None,
            personal_token: TextEdit::default().secure(),
            personal_seq: 0,
            personal_next_poll_at: 0.0,
            voice_state: None,
            voice_seq: 0,
            copied_bot_id: None,
            confirm: None,
        }
    }
}

impl fmt::Debug for TelegramSettingsState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelegramSettingsState")
            .field("system_loading", &self.system_loading)
            .field("system_busy", &self.system_busy)
            .field("system_seq", &self.system_seq)
            .field("system_token", &"<redacted>")
            .field("personal_loading", &self.personal_loading)
            .field("personal_busy", &self.personal_busy)
            .field("personal_seq", &self.personal_seq)
            .field("personal_token", &"<redacted>")
            .field("voice_state", &self.voice_state)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy)]
enum Variant {
    System,
    Personal,
}

impl Variant {
    fn title(self) -> &'static str {
        match self {
            Variant::System => "System bot",
            Variant::Personal => "Personal bots",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Variant::System => "Your own Telegram bot, in front of your mahcode Project Bots.",
            Variant::Personal => {
                "A second Telegram bot, shared by your personal bots. Each invited person reaches only their own."
            }
        }
    }

    fn disconnect_hint(self) -> &'static str {
        match self {
            Variant::System => "Removes the token and every linked account from this computer.",
            Variant::Personal => "Removes the token, every pairing and every invitation.",
        }
    }

    fn key_prefix(self) -> &'static str {
        match self {
            Variant::System => "app-settings-tg-sys",
            Variant::Personal => "app-settings-tg-per",
        }
    }
}

struct ViewData<'a> {
    state: &'a str,
    enabled: bool,
    can_manage: bool,
    bot: Option<&'a TelegramBotInfo>,
    accounts: &'a [TelegramAccount],
    link: Option<&'a InviteInfo>,
    error: Option<&'a TelegramError>,
}

impl State {
    pub fn load_telegram_settings(&mut self) {
        let tg = &mut self.app_settings.telegram;
        tg.system_loading = true;
        tg.system_failure = None;
        tg.system_seq = tg.system_seq.wrapping_add(1);
        tg.system_next_poll_at = 0.0;
        let sys_seq = tg.system_seq;

        tg.personal_loading = true;
        tg.personal_failure = None;
        tg.personal_seq = tg.personal_seq.wrapping_add(1);
        tg.personal_next_poll_at = 0.0;
        let per_seq = tg.personal_seq;

        tg.voice_seq = tg.voice_seq.wrapping_add(1);
        let voice_seq = tg.voice_seq;

        self.preferences
            .send_global(Command::LoadTelegramSystem { seq: sys_seq });
        self.preferences
            .send_global(Command::LoadTelegramPersonalGlobal { seq: per_seq });
        self.preferences
            .send_global(Command::LoadVoiceMessagesState { seq: voice_seq });
    }

    pub fn invalidate_telegram_requests(&mut self) {
        let tg = &mut self.app_settings.telegram;
        tg.system_seq = tg.system_seq.wrapping_add(1);
        tg.personal_seq = tg.personal_seq.wrapping_add(1);
        tg.voice_seq = tg.voice_seq.wrapping_add(1);
        tg.confirm = None;
    }

    pub(super) fn run_telegram_system(&mut self, action: TelegramSystemAction) {
        let tg = &mut self.app_settings.telegram;
        tg.system_seq = tg.system_seq.wrapping_add(1);
        let seq = tg.system_seq;
        tg.system_busy = true;
        tg.system_failure = None;
        tg.system_notice = None;
        tg.confirm = None;
        self.preferences
            .send_global(Command::RunTelegramSystem { seq, action });
    }

    pub(super) fn run_telegram_personal(&mut self, action: TelegramPersonalAction) {
        let tg = &mut self.app_settings.telegram;
        tg.personal_seq = tg.personal_seq.wrapping_add(1);
        let seq = tg.personal_seq;
        tg.personal_busy = true;
        tg.personal_failure = None;
        tg.confirm = None;
        self.preferences
            .send_global(Command::RunTelegramPersonalGlobal { seq, action });
    }

    pub fn poll_telegram_settings(&mut self, clock: f64, tx: &mut Tx) -> bool {
        if !self.app_settings.open || self.app_settings.section != SettingsSection::Telegram {
            return false;
        }
        let tg = &mut self.app_settings.telegram;
        let sys_interval = if tg
            .system_status
            .as_ref()
            .is_some_and(|s| s.state == "linked")
        {
            POLL_SLOW_SECS
        } else {
            POLL_FAST_SECS
        };
        let per_waiting = tg
            .personal_status
            .as_ref()
            .is_none_or(|s| s.state == "connecting" || s.bots.iter().any(|b| b.invite.is_some()));
        let per_interval = if per_waiting {
            POLL_FAST_SECS
        } else {
            POLL_SLOW_SECS
        };

        if tg.system_next_poll_at == 0.0 {
            tg.system_next_poll_at = clock + sys_interval;
        }
        if tg.personal_next_poll_at == 0.0 {
            tg.personal_next_poll_at = clock + per_interval;
        }

        if clock >= tg.system_next_poll_at && !tg.system_busy && !tg.system_loading {
            tg.system_next_poll_at = clock + sys_interval;
            let seq = tg.system_seq;
            self.preferences
                .send_global(Command::LoadTelegramSystem { seq });
        }
        if clock >= tg.personal_next_poll_at && !tg.personal_busy && !tg.personal_loading {
            tg.personal_next_poll_at = clock + per_interval;
            let seq = tg.personal_seq;
            self.preferences
                .send_global(Command::LoadTelegramPersonalGlobal { seq });
        }

        let next_wake = tg.system_next_poll_at.min(tg.personal_next_poll_at);
        tx.wake_at_key(POLL_WAKE_KEY, next_wake);
        false
    }
}

fn submit_system_token(s: &mut State) {
    let token = s.app_settings.telegram.system_token.text.trim().to_owned();
    if token.is_empty() || s.app_settings.telegram.system_busy {
        return;
    }
    s.app_settings.telegram.system_token = TextEdit::default().secure();
    s.run_telegram_system(TelegramSystemAction::Connect(token));
}

fn submit_personal_token(s: &mut State) {
    let token = s
        .app_settings
        .telegram
        .personal_token
        .text
        .trim()
        .to_owned();
    if token.is_empty() || s.app_settings.telegram.personal_busy {
        return;
    }
    s.app_settings.telegram.personal_token = TextEdit::default().secure();
    s.run_telegram_personal(TelegramPersonalAction::Connect(token));
}

fn clock_of_seconds(seconds: i64) -> Option<String> {
    DateTime::from_timestamp(seconds, 0)
        .map(|t| t.with_timezone(&Local).format("%H:%M").to_string())
}

fn qr_code(key: &str, rows: &[String]) -> El {
    let side = rows.len().max(1);
    let cell = (160.0 / side as f32).clamp(2.0, 6.0);
    let mut grid = col()
        .key(key.to_owned())
        .padding(8.0)
        .radius(radius::L)
        .fill(rune::Color::WHITE)
        .shrink_by(0.0)
        .role("img")
        .label("QR code that opens the bot in Telegram");
    for line in rows {
        let mut r = row();
        for ch in line.chars() {
            let dark = matches!(ch, '1' | '#' | 'X' | 'x');
            r = r.child(el().size(cell, cell).fill(if dark {
                rune::Color::BLACK
            } else {
                rune::Color::WHITE
            }));
        }
        grid = grid.child(r);
    }
    grid
}

fn part_header(theme: &Theme, variant: Variant) -> El {
    col()
        .w_full()
        .px(space::XS)
        .gap(space::HAIR)
        .child(
            text(variant.title())
                .font(theme.text(size::BODY, 600.0))
                .color(theme.fg)
                .wrap()
                .w_full(),
        )
        .child(
            text(variant.description())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        )
}

fn token_form(
    theme: &Theme,
    variant: Variant,
    phone: bool,
    value: &TextEdit,
    busy: bool,
    label: &'static str,
) -> El {
    let prefix = variant.key_prefix();
    let empty = value.text.trim().is_empty();
    let input = text_input(value, theme.text(size::UI, 400.0))
        .key(format!("{prefix}-token-input"))
        .placeholder("Paste the bot token", theme.faint)
        .color(theme.fg)
        .label("Bot token")
        .grow(1.0)
        .min_w(0.0)
        .on_edit(move |s: &mut State| match variant {
            Variant::System => &mut s.app_settings.telegram.system_token,
            Variant::Personal => &mut s.app_settings.telegram.personal_token,
        })
        .on_submit(move |s: &mut State, _: &mut Tx| match variant {
            Variant::System => submit_system_token(s),
            Variant::Personal => submit_personal_token(s),
        });
    let field = row()
        .w_full()
        .min_h(38.0)
        .px(space::M)
        .center_y()
        .radius(radius::S)
        .fill(theme.canvas)
        .border(
            1.0,
            if value.focused {
                theme.accent
            } else {
                theme.border
            },
        )
        .child(input);

    let btn = if busy || empty {
        super::disabled_small_button(theme, &format!("{prefix}-connect-btn"), None, label)
            .h(38.0)
            .px(space::L)
    } else {
        kit::small_button(
            theme,
            &format!("{prefix}-connect-btn"),
            None,
            label,
            Look::Accent,
            move |s: &mut State| match variant {
                Variant::System => submit_system_token(s),
                Variant::Personal => submit_personal_token(s),
            },
        )
        .h(38.0)
        .px(space::L)
    };

    if phone {
        col()
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
            .gap(space::M)
            .child(field)
            .child(row().w_full().items_start().child(btn))
    } else {
        row()
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
            .gap(space::M)
            .center_y()
            .child(col().grow(1.0).min_w(0.0).child(field))
            .child(row().shrink_by(0.0).child(btn))
    }
}

fn link_group(theme: &Theme, prefix: &str, phone: bool, status: &ViewData<'_>, busy: bool) -> El {
    let body = if !status.can_manage {
        text("To link an account, open these settings on the computer running mahcode or over a direct connection.")
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted)
            .wrap()
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
    } else if !status.enabled {
        text("Switch the bot on to link an account.")
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted)
            .wrap()
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
    } else {
        let mut details = col().grow(1.0).min_w(0.0).gap(space::M);
        details = details.child(
            text(if status.link.is_some() {
                "Open the bot on this device, or scan the code with your phone, then press Start."
            } else {
                "The linking code has expired or was not created yet."
            })
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted)
            .wrap()
            .w_full(),
        );
        if let Some(link) = status.link {
            let url = link.url.clone();
            details = details.child(kit::small_button(
                theme,
                &format!("{prefix}-open-tg"),
                Some(&icons::EXTERNAL),
                "Open in Telegram",
                Look::Accent,
                move |_: &mut State, tx: &mut Tx| {
                    let _ = tx.open_url(&url);
                },
            ));
            if let Some(clock) = clock_of_seconds(link.expires_at) {
                details = details.child(
                    text(format!("Works once, until {clock}"))
                        .font(theme.text(size::TINY, 400.0))
                        .color(theme.faint),
                );
            }
        }
        let renew_btn = if busy {
            super::disabled_small_button(theme, &format!("{prefix}-new-code"), None, "New code")
        } else {
            kit::button(
                theme,
                &format!("{prefix}-new-code"),
                "New code",
                |s: &mut State| {
                    s.run_telegram_system(TelegramSystemAction::RenewCode);
                },
            )
        };
        details = details.child(row().items_start().child(renew_btn));

        let mut content = if phone {
            col().w_full().gap(space::L).items_center()
        } else {
            row().w_full().gap(space::L).items_start()
        };
        if let Some(link) = status.link
            && !link.qr.is_empty()
        {
            content = content.child(qr_code(&format!("{prefix}-qr"), &link.qr));
        }
        content.child(details).px(space::L).py(space::L)
    };
    kit::settings_group(theme, "Link your account", None, vec![body])
}

fn telegram_view(
    theme: &Theme,
    variant: Variant,
    phone: bool,
    status: Option<&ViewData<'_>>,
    busy: bool,
    failure: Option<&str>,
    notice: Option<&str>,
    token: &TextEdit,
    children: Option<El>,
) -> El {
    let prefix = variant.key_prefix();
    let mut section = col()
        .key(format!("{prefix}-section"))
        .w_full()
        .gap(space::L)
        .child(part_header(theme, variant).key(format!("{prefix}-part-header")));

    let Some(status) = status else {
        if let Some(err) = failure {
            let retry = kit::button(
                theme,
                &format!("{prefix}-retry"),
                "Retry",
                |s: &mut State| {
                    s.load_telegram_settings();
                },
            );
            return section
                .child(kit::notice(
                    theme,
                    &format!("{prefix}-error"),
                    Tone::Danger,
                    err.to_owned(),
                ))
                .child(
                    row()
                        .key(format!("{prefix}-retry-row"))
                        .items_start()
                        .child(retry),
                );
        }
        return section.child(
            row()
                .key(format!("{prefix}-loading"))
                .gap(space::S)
                .center_y()
                .child(kit::spinner_ring(
                    theme,
                    14.0,
                    theme.muted,
                    !theme.avatar_motion,
                ))
                .child(
                    text("Loading…")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted),
                ),
        );
    };

    if let Some(err) = failure {
        section = section.child(kit::notice(
            theme,
            &format!("{prefix}-failure"),
            Tone::Danger,
            err.to_owned(),
        ));
    }
    if let Some(err) = status.error
        && failure != Some(err.message.as_str())
        && !err.message.is_empty()
    {
        section = section.child(kit::notice(
            theme,
            &format!("{prefix}-status-error"),
            Tone::Danger,
            err.message.clone(),
        ));
    }
    if let Some(msg) = notice {
        section = section.child(kit::notice(
            theme,
            &format!("{prefix}-notice"),
            Tone::Neutral,
            msg.to_owned(),
        ));
    }

    if status.state == "not_connected" {
        let mut steps_col = col()
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
            .gap(space::XS);
        for step in STEPS {
            steps_col = steps_col.child(
                text(step)
                    .font(theme.text(size::CARD, 400.0))
                    .color(theme.muted)
                    .wrap()
                    .w_full(),
            );
        }
        steps_col = steps_col.child(row().pt(space::S).child(kit::link_button(
            theme,
            &format!("{prefix}-botfather"),
            "Open @BotFather",
            |_: &mut State, tx: &mut Tx| {
                let _ = tx.open_url("https://t.me/BotFather");
            },
        )));
        let bottom = if status.can_manage {
            token_form(theme, variant, phone, token, busy, "Connect")
        } else {
            text("For safety the token cannot be set over the relay. Connect on the computer running mahcode or over a direct connection.")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full()
                .px(space::L)
                .py(space::M + 2.0)
        };
        section = section.child(
            kit::settings_group(theme, "Connect a bot", None, vec![steps_col, bottom])
                .key(format!("{prefix}-connect-group")),
        );
    }

    if let Some(bot) = status.bot
        && status.state != "not_connected"
    {
        let status_el = if status.state == "connecting" {
            row()
                .gap(space::S)
                .center_y()
                .child(kit::spinner_ring(
                    theme,
                    13.0,
                    theme.muted,
                    !theme.avatar_motion,
                ))
                .child(
                    text("Connecting to Telegram…")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted),
                )
        } else {
            let label = if !status.enabled {
                "Switched off"
            } else if status.state == "error" {
                "Not receiving"
            } else {
                "Connected"
            };
            text(label)
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
        };
        let handle = format!("@{}", bot.username);
        let next_enabled = !status.enabled;
        let toggle = kit::switch(
            theme,
            &format!("{prefix}-enabled"),
            "Telegram bot switched on",
            status.enabled,
            busy || (!status.can_manage && !status.enabled),
            move |s: &mut State| match variant {
                Variant::System => {
                    s.run_telegram_system(TelegramSystemAction::SetEnabled(next_enabled));
                }
                Variant::Personal => {
                    s.run_telegram_personal(TelegramPersonalAction::SetEnabled(next_enabled));
                }
            },
        );
        let mut items = vec![
            kit::setting_row(theme, &bot.name, Some(&handle), Some(status_el)),
            kit::setting_row(
                theme,
                "Bot switched on",
                Some("When off, mahcode neither reads nor sends Telegram messages."),
                Some(toggle),
            ),
        ];
        if status.error.is_some_and(|e| e.code == "token_rejected") && status.can_manage {
            items.push(token_form(
                theme,
                variant,
                phone,
                token,
                busy,
                "Replace token",
            ));
        }
        section = section.child(
            kit::settings_group(theme, "Bot", None, items).key(format!("{prefix}-bot-group")),
        );
    }

    if matches!(variant, Variant::System)
        && status.bot.is_some()
        && status.state != "not_connected"
        && status.accounts.is_empty()
        && status.state != "connecting"
    {
        section = section.child(
            link_group(theme, prefix, phone, status, busy).key(format!("{prefix}-link-group")),
        );
    }

    if !status.accounts.is_empty() {
        let mut items: Vec<El> = status
            .accounts
            .iter()
            .enumerate()
            .map(|(i, acc)| {
                let hint = acc
                    .username
                    .as_deref()
                    .map(|u| format!("@{u}"))
                    .unwrap_or_else(|| format!("Telegram id {}", acc.user_id));
                let uid = acc.user_id.clone();
                let unlink_btn = if busy {
                    super::disabled_small_button(
                        theme,
                        &format!("{prefix}-unlink-{i}"),
                        None,
                        "Unlink",
                    )
                } else {
                    kit::button(
                        theme,
                        &format!("{prefix}-unlink-{i}"),
                        "Unlink",
                        move |s: &mut State| {
                            s.app_settings.telegram.confirm = Some(TelegramConfirm::UnlinkSystem {
                                user_id: uid.clone(),
                            });
                        },
                    )
                };
                kit::setting_row(theme, &acc.name, Some(&hint), Some(unlink_btn))
            })
            .collect();
        let test_btn = if busy || !status.enabled {
            super::disabled_small_button(
                theme,
                &format!("{prefix}-test"),
                None,
                "Send test message",
            )
        } else {
            kit::button(
                theme,
                &format!("{prefix}-test"),
                "Send test message",
                |s: &mut State| {
                    s.run_telegram_system(TelegramSystemAction::Test);
                },
            )
        };
        items.push(kit::setting_row(
            theme,
            "Check the connection",
            None,
            Some(test_btn),
        ));
        section = section.child(
            kit::settings_group(theme, "Linked account", None, items)
                .key(format!("{prefix}-linked-group")),
        );
    }

    if let Some(extra) = children {
        section = section.child(extra.key(format!("{prefix}-extra")));
    }

    if status.bot.is_some() && status.state != "not_connected" && status.can_manage {
        let disconnect_btn = if busy {
            super::disabled_small_button(theme, &format!("{prefix}-disconnect"), None, "Disconnect")
        } else {
            kit::small_button(
                theme,
                &format!("{prefix}-disconnect"),
                None,
                "Disconnect",
                Look::Danger,
                move |s: &mut State| {
                    s.app_settings.telegram.confirm = Some(match variant {
                        Variant::System => TelegramConfirm::DisconnectSystem,
                        Variant::Personal => TelegramConfirm::DisconnectPersonal,
                    });
                },
            )
        };
        section = section.child(
            kit::settings_group(
                theme,
                "Remove",
                None,
                vec![kit::setting_row(
                    theme,
                    "Disconnect",
                    Some(variant.disconnect_hint()),
                    Some(disconnect_btn),
                )],
            )
            .key(format!("{prefix}-remove-group")),
        );
    }

    section
}

fn personal_bot_row(
    theme: &Theme,
    bot: &PersonalTelegramBot,
    ready: bool,
    busy: bool,
    copied: bool,
    phone: bool,
) -> El {
    let avatar = kit_avatar::view(
        kit_avatar::Face {
            name: &bot.name,
            icon: &bot.icon,
            color: &bot.color,
            lively: false,
            mood: kit_avatar::Mood::Idle,
        },
        24.0,
        theme,
    );
    let header = row().w_full().gap(space::S).center_y().child(avatar).child(
        text(bot.name.clone())
            .font(theme.text(size::CARD, 550.0))
            .color(theme.fg)
            .truncate()
            .grow(1.0)
            .min_w(0.0),
    );

    let mut card = col()
        .key(format!("app-settings-tg-bot-{}", bot.bot_id))
        .w_full()
        .px(space::L)
        .py(space::M + 2.0)
        .gap(space::M)
        .child(header);

    if let Some(paired) = &bot.paired {
        let label = match &paired.username {
            Some(u) if !u.is_empty() => format!("Paired with {} (@{u})", paired.name),
            _ => format!("Paired with {}", paired.name),
        };
        let bot_id = bot.bot_id.clone();
        let bot_name = bot.name.clone();
        let paired_name = paired.name.clone();
        let unpair_btn = if busy {
            super::disabled_small_button(
                theme,
                &format!("app-settings-tg-unpair-{}", bot.bot_id),
                None,
                "Unpair",
            )
        } else {
            kit::button(
                theme,
                &format!("app-settings-tg-unpair-{}", bot.bot_id),
                "Unpair",
                move |s: &mut State| {
                    s.app_settings.telegram.confirm = Some(TelegramConfirm::UnpairPersonal {
                        bot_id: bot_id.clone(),
                        bot_name: bot_name.clone(),
                        paired_name: paired_name.clone(),
                    });
                },
            )
        };
        return card.child(
            row()
                .w_full()
                .gap(space::M)
                .center_y()
                .flex_wrap()
                .child(
                    text(label)
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(unpair_btn),
        );
    }

    if let Some(invite) = &bot.invite {
        let url_copy = invite.url.clone();
        let url_open = invite.url.clone();
        let bot_id_copy = bot.bot_id.clone();
        let copy_btn = kit::small_button(
            theme,
            &format!("app-settings-tg-copy-{}", bot.bot_id),
            Some(if copied { &icons::CHECK } else { &icons::COPY }),
            if copied { "Copied" } else { "Copy" },
            Look::Quiet,
            move |s: &mut State, tx: &mut Tx| {
                tx.copy(url_copy.clone());
                s.app_settings.telegram.copied_bot_id = Some(bot_id_copy.clone());
            },
        );
        let open_btn = kit::small_button(
            theme,
            &format!("app-settings-tg-open-invite-{}", bot.bot_id),
            Some(&icons::EXTERNAL),
            "Open in Telegram",
            Look::Quiet,
            move |_: &mut State, tx: &mut Tx| {
                let _ = tx.open_url(&url_open);
            },
        );
        let mut info = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(space::S)
            .child(
                text("Send this link to the person, or have them scan the code. They press Start in Telegram. To use it yourself, open it on your phone.")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .wrap()
                    .w_full(),
            )
            .child(
                el()
                    .w_full()
                    .px(space::M)
                    .py(space::XS + 2.0)
                    .radius(radius::M)
                    .fill(theme.fg.alpha(0.05))
                    .child(
                        text(invite.url.clone())
                            .font(theme.mono(size::TINY))
                            .color(theme.fg)
                            .wrap()
                            .w_full(),
                    ),
            )
            .child(row().w_full().gap(space::S).flex_wrap().child(copy_btn).child(open_btn));
        if let Some(until) = crate::ui::time::day_of_seconds(invite.expires_at) {
            info = info.child(
                text(format!("Works once, until {until}."))
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.faint),
            );
        }
        let mut invite_box = if phone {
            col().w_full().gap(space::M).items_center()
        } else {
            row().w_full().gap(space::M).items_start()
        };
        if !invite.qr.is_empty() {
            invite_box = invite_box.child(qr_code(
                &format!("app-settings-tg-invite-qr-{}", bot.bot_id),
                &invite.qr,
            ));
        }
        card = card.child(invite_box.child(info));
    }

    let status_text = if bot.invite.is_some() {
        "Waiting for them to press Start."
    } else if ready {
        "Nobody is paired yet."
    } else {
        "Connect and switch on the personal bots’ Telegram bot to invite."
    };

    let mut actions = row().gap(space::S).shrink_by(0.0);
    if bot.invite.is_some() {
        let bot_id = bot.bot_id.clone();
        let cancel = if busy {
            super::disabled_small_button(
                theme,
                &format!("app-settings-tg-cancel-{}", bot.bot_id),
                None,
                "Cancel link",
            )
        } else {
            kit::button(
                theme,
                &format!("app-settings-tg-cancel-{}", bot.bot_id),
                "Cancel link",
                move |s: &mut State| {
                    s.run_telegram_personal(TelegramPersonalAction::CancelInvite(bot_id.clone()));
                },
            )
        };
        actions = actions.child(cancel);
    }
    let bot_id = bot.bot_id.clone();
    let invite_label = if bot.invite.is_some() {
        "New link"
    } else {
        "Invite"
    };
    let invite_look = if bot.invite.is_some() {
        Look::Quiet
    } else {
        Look::Accent
    };
    let invite_btn = if busy || !ready {
        super::disabled_small_button(
            theme,
            &format!("app-settings-tg-invite-{}", bot.bot_id),
            None,
            invite_label,
        )
    } else {
        kit::small_button(
            theme,
            &format!("app-settings-tg-invite-{}", bot.bot_id),
            None,
            invite_label,
            invite_look,
            move |s: &mut State| {
                s.run_telegram_personal(TelegramPersonalAction::Invite(bot_id.clone()));
            },
        )
    };
    actions = actions.child(invite_btn);

    card.child(
        row()
            .w_full()
            .gap(space::M)
            .center_y()
            .flex_wrap()
            .child(
                text(status_text)
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(actions),
    )
}

fn personal_bot_list(
    theme: &Theme,
    status: &PersonalTelegramStatus,
    busy: bool,
    copied_bot_id: Option<&str>,
    phone: bool,
) -> El {
    let ready = status.state != "not_connected" && status.enabled;
    let items: Vec<El> = if status.bots.is_empty() {
        vec![
            text("No personal bots yet. Create one in the Personal tab.")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full()
                .px(space::L)
                .py(space::M + 2.0),
        ]
    } else {
        status
            .bots
            .iter()
            .map(|bot| {
                let copied = copied_bot_id == Some(bot.bot_id.as_str());
                personal_bot_row(theme, bot, ready, busy, copied, phone)
            })
            .collect()
    };
    kit::settings_group(theme, "Who can chat", None, items)
}

fn voice_messages_line(theme: &Theme, state: &str) -> El {
    let works = state == "ready";
    let control = if works {
        text("On")
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted)
    } else {
        focusable(row(), theme)
            .key("app-settings-tg-voice-setup")
            .px(space::XS)
            .py(space::XS)
            .radius(radius::S)
            .role("button")
            .label("Set up speech recognition")
            .hover(theme.accent.alpha(0.08))
            .on_press(|s: &mut State| {
                s.select_app_settings_section(SettingsSection::Speech);
            })
            .child(
                text("Set up speech recognition")
                    .font(theme.text(size::SMALL, 500.0))
                    .color(theme.accent),
            )
    };
    kit::settings_group(
        theme,
        "Voice messages",
        None,
        vec![kit::setting_row(
            theme,
            "Telegram bots",
            Some(if works {
                "Bots understand them."
            } else {
                "Not working: speech recognition is not set up."
            }),
            Some(control),
        )],
    )
}

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let tg = &s.app_settings.telegram;
    let sys_data = tg.system_status.as_ref().map(|st| ViewData {
        state: &st.state,
        enabled: st.enabled,
        can_manage: st.can_manage,
        bot: st.bot.as_ref(),
        accounts: &st.accounts,
        link: st.link.as_ref(),
        error: st.error.as_ref(),
    });
    let sys_view = telegram_view(
        theme,
        Variant::System,
        phone,
        sys_data.as_ref(),
        tg.system_busy,
        tg.system_failure.as_deref(),
        tg.system_notice.as_deref(),
        &tg.system_token,
        None,
    );

    let per_data = tg.personal_status.as_ref().map(|st| ViewData {
        state: &st.state,
        enabled: st.enabled,
        can_manage: st.can_manage,
        bot: st.bot.as_ref(),
        accounts: &st.accounts,
        link: st.link.as_ref(),
        error: st.error.as_ref(),
    });
    let per_list = tg.personal_status.as_ref().map(|st| {
        personal_bot_list(
            theme,
            st,
            tg.personal_busy,
            tg.copied_bot_id.as_deref(),
            phone,
        )
    });
    let per_view = col()
        .key("app-settings-tg-per-wrap")
        .w_full()
        .pt(space::L)
        .child(el().w_full().h(1.0).fill(theme.hairline))
        .child(col().w_full().pt(space::XL).child(telegram_view(
            theme,
            Variant::Personal,
            phone,
            per_data.as_ref(),
            tg.personal_busy,
            tg.personal_failure.as_deref(),
            None,
            &tg.personal_token,
            per_list,
        )));

    let mut page = col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "Telegram",
            Some("Chat with your bots from Telegram."),
            !phone,
        ))
        .child(sys_view)
        .child(per_view);

    if let Some(voice) = tg.voice_state.as_deref() {
        page = page.child(voice_messages_line(theme, voice).key("app-settings-tg-voice-group"));
    }
    page
}

pub fn overlays(s: &State, theme: &Theme) -> Vec<El> {
    let Some(confirm) = s.app_settings.telegram.confirm.as_ref() else {
        return Vec::new();
    };
    let modal = match confirm {
        TelegramConfirm::DisconnectSystem => kit::confirm(
            theme,
            Confirm {
                key: "app-settings-tg-confirm-disconnect-sys",
                title: "Disconnect Telegram?",
                message: "Disconnect Telegram? The bot token and linked accounts are removed from this computer.".to_owned(),
                confirm: "Disconnect",
                busy: s.app_settings.telegram.system_busy,
                error: None,
            },
            |s: &mut State| s.app_settings.telegram.confirm = None,
            |s: &mut State| s.run_telegram_system(TelegramSystemAction::Disconnect),
        ),
        TelegramConfirm::UnlinkSystem { user_id } => {
            let uid = user_id.clone();
            kit::confirm(
                theme,
                Confirm {
                    key: "app-settings-tg-confirm-unlink-sys",
                    title: "Unlink Telegram account?",
                    message: "Unlink this Telegram account? It can no longer use the bot.".to_owned(),
                    confirm: "Unlink",
                    busy: s.app_settings.telegram.system_busy,
                    error: None,
                },
                |s: &mut State| s.app_settings.telegram.confirm = None,
                move |s: &mut State| s.run_telegram_system(TelegramSystemAction::Unlink(uid.clone())),
            )
        }
        TelegramConfirm::DisconnectPersonal => kit::confirm(
            theme,
            Confirm {
                key: "app-settings-tg-confirm-disconnect-per",
                title: "Disconnect personal Telegram bot?",
                message: "Disconnect the personal bots’ Telegram bot? The token and every pairing are removed.".to_owned(),
                confirm: "Disconnect",
                busy: s.app_settings.telegram.personal_busy,
                error: None,
            },
            |s: &mut State| s.app_settings.telegram.confirm = None,
            |s: &mut State| s.run_telegram_personal(TelegramPersonalAction::Disconnect),
        ),
        TelegramConfirm::UnpairPersonal {
            bot_id,
            bot_name,
            paired_name,
        } => {
            let id = bot_id.clone();
            kit::confirm(
                theme,
                Confirm {
                    key: "app-settings-tg-confirm-unpair-per",
                    title: "Unpair",
                    message: format!("Unpair {paired_name}? They can no longer reach {bot_name}."),
                    confirm: "Unpair",
                    busy: s.app_settings.telegram.personal_busy,
                    error: None,
                },
                |s: &mut State| s.app_settings.telegram.confirm = None,
                move |s: &mut State| s.run_telegram_personal(TelegramPersonalAction::Unpair(id.clone())),
            )
        }
    };
    vec![modal]
}
