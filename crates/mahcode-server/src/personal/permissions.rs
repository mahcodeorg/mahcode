//! The bot kind and the permission switches of a personal bot.

use serde::{Deserialize, Serialize};

/// What a bot is. Stored by name, so more kinds can follow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotKind {
    /// Manages a project and delegates to sessions.
    #[default]
    Project,
    /// A personal assistant of one person, with its own folder.
    Personal,
}

impl BotKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Personal => "personal",
        }
    }

    /// Unknown stored values read as `Personal`: the restricted kind.
    pub fn parse(raw: &str) -> Self {
        match raw {
            "project" => Self::Project,
            _ => Self::Personal,
        }
    }
}

/// One switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    Files,
    FilesElsewhere,
    Commands,
    Web,
    Browser,
    Schedules,
    Memory,
    Mahcode,
    Mcp,
}

/// Every switch in the order the apps show them.
pub const ALL: [Permission; 9] = [
    Permission::Files,
    Permission::FilesElsewhere,
    Permission::Commands,
    Permission::Web,
    Permission::Browser,
    Permission::Schedules,
    Permission::Memory,
    Permission::Mahcode,
    Permission::Mcp,
];

impl Permission {
    pub fn key(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::FilesElsewhere => "files_elsewhere",
            Self::Commands => "commands",
            Self::Web => "web",
            Self::Browser => "browser",
            Self::Schedules => "schedules",
            Self::Memory => "memory",
            Self::Mahcode => "mahcode",
            Self::Mcp => "mcp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Files => "Files in its own folder",
            Self::FilesElsewhere => "Files elsewhere on the computer",
            Self::Commands => "Run commands",
            Self::Web => "Search and read the web",
            Self::Browser => "Control the browser",
            Self::Schedules => "Reminders and schedules",
            Self::Memory => "Remember things",
            Self::Mahcode => "Work with mahcode",
            Self::Mcp => "Other MCP servers",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Self::Files => "Read and write files in this bot's folder.",
            Self::FilesElsewhere => "Read and write any file you can.",
            Self::Commands => "Run programs on this computer.",
            Self::Web => "Search the web and read pages.",
            Self::Browser => "Click and type in your browser, which is signed in to your accounts.",
            Self::Schedules => "Its own reminders and repeated tasks.",
            Self::Memory => "Its own notes and Bot Context.",
            Self::Mahcode => "Your projects, sessions, other bots and shared memories.",
            Self::Mcp => "Tools from other MCP servers you have set up.",
        }
    }
}

/// The switches of one personal bot. A missing field reads as off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotPermissions {
    pub files: bool,
    pub files_elsewhere: bool,
    pub commands: bool,
    pub web: bool,
    pub browser: bool,
    pub schedules: bool,
    pub memory: bool,
    pub mahcode: bool,
    pub mcp: bool,
}

impl BotPermissions {
    /// What a new personal bot starts with.
    pub fn new_bot() -> Self {
        Self { files: true, web: true, schedules: true, memory: true, ..Self::default() }
    }

    pub fn allows(&self, permission: Permission) -> bool {
        match permission {
            Permission::Files => self.files,
            Permission::FilesElsewhere => self.files_elsewhere,
            Permission::Commands => self.commands,
            Permission::Web => self.web,
            Permission::Browser => self.browser,
            Permission::Schedules => self.schedules,
            Permission::Memory => self.memory,
            Permission::Mahcode => self.mahcode,
            Permission::Mcp => self.mcp,
        }
    }

    /// Locked to its own folder: "Files elsewhere on the computer" is off.
    pub fn locked(&self) -> bool {
        !(self.files && self.files_elsewhere)
    }

    /// What is in force. The stored switches stay, but while locked, those
    /// that reach unrestricted programs or sessions have no effect.
    pub fn effective(mut self) -> Self {
        self = self.normalized();
        if self.locked() {
            self.mahcode = false;
            self.mcp = false;
        }
        self
    }

    /// Only what both allow.
    pub fn intersect(self, other: Self) -> Self {
        Self {
            files: self.files && other.files,
            files_elsewhere: self.files_elsewhere && other.files_elsewhere,
            commands: self.commands && other.commands,
            web: self.web && other.web,
            browser: self.browser && other.browser,
            schedules: self.schedules && other.schedules,
            memory: self.memory && other.memory,
            mahcode: self.mahcode && other.mahcode,
            mcp: self.mcp && other.mcp,
        }
    }

    /// Files elsewhere without files at all is meaningless.
    pub fn normalized(mut self) -> Self {
        self.files_elsewhere &= self.files;
        self
    }
}
