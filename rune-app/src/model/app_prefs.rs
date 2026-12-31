//! Client-side app preferences, daemon health info, and global settings navigation model.

use serde::{Deserialize, Serialize};

/// Theme choice for the app, matching `ThemePreference` in the web app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePref {
    /// Converts to `State::dark` (`None` follows the OS).
    pub fn as_dark(self) -> Option<bool> {
        match self {
            ThemePref::System => None,
            ThemePref::Light => Some(false),
            ThemePref::Dark => Some(true),
        }
    }
}

/// Text size choice for the app, matching `FontSizePreference` in the web app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontSizePref {
    Compact,
    #[default]
    Default,
    Large,
}

impl FontSizePref {
    /// Scale factor relative to the default 15 px body scale (`14`, `15`, `16` on the web).
    pub fn scale(self) -> f32 {
        match self {
            FontSizePref::Compact => 14.0 / 15.0,
            FontSizePref::Default => 1.0,
            FontSizePref::Large => 16.0 / 15.0,
        }
    }
}

/// Visual preset for the person's own message bubbles in the chat transcript.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserBubbleStyle {
    #[default]
    Neutral,
    Tinted,
    Accent,
    Outline,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(default)]
struct AppPrefsDe {
    theme: ThemePref,
    font_size: FontSizePref,
    #[serde(default = "default_true")]
    send_on_enter: bool,
    #[serde(default = "default_true")]
    sidebar_open: bool,
    overview_open: Option<bool>,
    right_panel_open: Option<bool>,
    #[serde(default)]
    sidebar_width: Option<u16>,
    #[serde(default = "default_true")]
    message_animations: bool,
    #[serde(default)]
    user_bubble_style: UserBubbleStyle,
    #[serde(default)]
    handoff_model: Option<String>,
}

impl Default for AppPrefsDe {
    fn default() -> Self {
        Self {
            theme: ThemePref::default(),
            font_size: FontSizePref::default(),
            send_on_enter: true,
            sidebar_open: true,
            overview_open: None,
            right_panel_open: None,
            sidebar_width: None,
            message_animations: true,
            user_bubble_style: UserBubbleStyle::default(),
            handoff_model: None,
        }
    }
}

impl From<AppPrefsDe> for AppPrefs {
    fn from(raw: AppPrefsDe) -> Self {
        let AppPrefsDe {
            theme,
            font_size,
            send_on_enter,
            sidebar_open,
            overview_open,
            right_panel_open,
            sidebar_width,
            message_animations,
            user_bubble_style,
            handoff_model,
        } = raw;
        Self {
            theme,
            font_size,
            send_on_enter,
            sidebar_open,
            overview_open: overview_open.or(right_panel_open).unwrap_or(true),
            sidebar_width,
            message_animations,
            user_bubble_style,
            handoff_model,
        }
    }
}

/// Persisted client-side preferences, stored alongside drafts/outbox in `Saved`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "AppPrefsDe")]
pub struct AppPrefs {
    pub theme: ThemePref,
    pub font_size: FontSizePref,
    pub send_on_enter: bool,
    pub sidebar_open: bool,
    pub overview_open: bool,
    pub sidebar_width: Option<u16>,
    #[serde(default = "default_true")]
    pub message_animations: bool,
    #[serde(default)]
    pub user_bubble_style: UserBubbleStyle,
    /// The model picked for the last hand off of a General chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff_model: Option<String>,
}

impl Default for AppPrefs {
    fn default() -> Self {
        Self {
            theme: ThemePref::default(),
            font_size: FontSizePref::default(),
            send_on_enter: true,
            sidebar_open: true,
            overview_open: true,
            sidebar_width: None,
            message_animations: true,
            user_bubble_style: UserBubbleStyle::default(),
            handoff_model: None,
        }
    }
}

/// Response from `GET /api/health`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HealthInfo {
    pub version: String,
    pub os: String,
}

/// Every section in the global Settings dialog, matching `settingsNav.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsSection {
    #[default]
    General,
    Appearance,
    /// Listed only where push can work.
    Notifications,
    Keyboard,
    Models,
    Utility,
    Speech,
    Permissions,
    Automations,
    Mcp,
    Telegram,
    Server,
    Devices,
    Quota,
    About,
}

#[derive(Clone, Copy, Debug)]
pub struct SectionMeta {
    pub id: SettingsSection,
    pub label: &'static str,
    pub keywords: &'static str,
}

#[derive(Clone, Debug)]
pub struct NavGroupMeta {
    pub heading: &'static str,
    pub sections: Vec<SectionMeta>,
}

const APP_SECTIONS: &[SectionMeta] = &[
    SectionMeta {
        id: SettingsSection::General,
        label: "General",
        keywords: "composer send enter message status bar",
    },
    SectionMeta {
        id: SettingsSection::Appearance,
        label: "Appearance",
        keywords: "theme dark light text size font sidebar panel layout animation slide bubble style chat",
    },
    SectionMeta {
        id: SettingsSection::Notifications,
        label: "Notifications",
        keywords: "push alerts finished questions permission banner test",
    },
    SectionMeta {
        id: SettingsSection::Keyboard,
        label: "Keyboard",
        keywords: "shortcuts keys hotkeys bindings",
    },
];

const AGENT_SECTIONS: &[SectionMeta] = &[
    SectionMeta {
        id: SettingsSection::Models,
        label: "Models & providers",
        keywords: "llm provider api key context reasoning",
    },
    SectionMeta {
        id: SettingsSection::Utility,
        label: "Utility models",
        keywords: "general private background compact compaction shorten handoff summary notes defaults new bots parallel calls",
    },
    SectionMeta {
        id: SettingsSection::Speech,
        label: "Speech recognition",
        keywords: "voice messages transcription audio microphone parakeet",
    },
    SectionMeta {
        id: SettingsSection::Permissions,
        label: "Permissions",
        keywords: "approval access edits ask full",
    },
    SectionMeta {
        id: SettingsSection::Automations,
        label: "Automations",
        keywords: "schedule cron prompts",
    },
    SectionMeta {
        id: SettingsSection::Mcp,
        label: "MCP servers",
        keywords: "tools model context protocol",
    },
];

const INTEGRATION_SECTIONS: &[SectionMeta] = &[SectionMeta {
    id: SettingsSection::Telegram,
    label: "Telegram",
    keywords: "integrations bot botfather chat phone messages link",
}];

const DAEMON_SECTIONS: &[SectionMeta] = &[
    SectionMeta {
        id: SettingsSection::Server,
        label: "Server",
        keywords: "daemon connection host machine switch",
    },
    SectionMeta {
        id: SettingsSection::Devices,
        label: "Devices & relay",
        keywords: "paired phone revoke relay",
    },
    SectionMeta {
        id: SettingsSection::Quota,
        label: "Quota",
        keywords: "usage limits warmup",
    },
];

const ABOUT_SECTIONS: &[SectionMeta] = &[SectionMeta {
    id: SettingsSection::About,
    label: "About",
    keywords: "version build host",
}];

const ALL_GROUPS: &[(&str, &[SectionMeta])] = &[
    ("App", APP_SECTIONS),
    ("Agents", AGENT_SECTIONS),
    ("Integrations", INTEGRATION_SECTIONS),
    ("Daemon", DAEMON_SECTIONS),
    ("About", ABOUT_SECTIONS),
];

/// Returns the metadata for a single section.
pub fn section_meta(id: SettingsSection) -> SectionMeta {
    for (_, sections) in ALL_GROUPS {
        if let Some(meta) = sections.iter().find(|s| s.id == id) {
            return *meta;
        }
    }
    APP_SECTIONS[0]
}

/// Filters navigation groups by `query` (matching label or keywords, case-insensitive) and
/// drops empty groups, matching `filterNav` in `settingsNav.ts`.
pub fn filter_groups(query: &str) -> Vec<NavGroupMeta> {
    filter_nav(query, false)
}

/// [`filter_groups`] with the Notifications page where the platform has push.
pub fn filter_nav(query: &str, has_push: bool) -> Vec<NavGroupMeta> {
    let needle = query.trim().to_lowercase();
    ALL_GROUPS
        .iter()
        .filter_map(|(heading, sections)| {
            let matched: Vec<SectionMeta> = sections
                .iter()
                .copied()
                .filter(|s| has_push || s.id != SettingsSection::Notifications)
                .filter(|s| {
                    needle.is_empty()
                        || s.label.to_lowercase().contains(&needle)
                        || s.keywords.to_lowercase().contains(&needle)
                })
                .collect();
            if matched.is_empty() {
                None
            } else {
                Some(NavGroupMeta {
                    heading,
                    sections: matched,
                })
            }
        })
        .collect()
}
