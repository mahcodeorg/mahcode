//! What the guide's routes answer and take. Unknown fields are ignored.

use std::fmt;

use serde::{Deserialize, Serialize};

/// `GET /api/onboarding`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub state: Option<String>,
    /// Open the guide without being asked.
    pub show: bool,
    pub has_bots: bool,
}

/// What `PUT /api/onboarding` may say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Started,
    Completed,
    Skipped,
}

impl Mark {
    pub fn as_str(self) -> &'static str {
        match self {
            Mark::Started => "started",
            Mark::Completed => "completed",
            Mark::Skipped => "skipped",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CliEngine {
    ClaudeCode,
    Codex,
    Antigravity,
}

impl CliEngine {
    pub fn as_str(self) -> &'static str {
        match self {
            CliEngine::ClaudeCode => "claude-code",
            CliEngine::Codex => "codex",
            CliEngine::Antigravity => "antigravity",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineStatus {
    Ready,
    SignedOut,
    Installed,
    #[default]
    #[serde(other)]
    NotFound,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Engine {
    pub id: CliEngine,
    #[serde(default)]
    pub status: EngineStatus,
    /// A terminal login command the daemon can run (a full path if off `PATH`).
    #[serde(default)]
    pub login_command: Option<String>,
}

/// `GET /api/onboarding/setup`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Setup {
    pub engines: Vec<Engine>,
    /// What background jobs use while no utility model is chosen.
    pub default_model: Option<String>,
    pub utility_model: Option<String>,
    /// Free models that answer without a key, best first.
    pub free_models: Vec<String>,
}

/// `POST /api/onboarding/check-model`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CheckResult {
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Folder {
    pub name: String,
    pub path: String,
    pub git: bool,
}

/// `GET /api/onboarding/folders`. An empty `path` is the list of drives on Windows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct FolderListing {
    pub path: String,
    pub parent: Option<String>,
    pub git: bool,
    pub folders: Vec<Folder>,
    pub truncated: bool,
}

/// `POST /api/onboarding/project`; without `path` the daemon makes a new folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct NewProject {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// Body of `POST /api/projects/{id}/bots` and `POST /api/personal-bots`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct NewBot {
    pub name: String,
    pub icon: String,
    pub color: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectPhase {
    Installing,
    SigningIn,
    Connected,
    Failed,
    #[default]
    #[serde(other)]
    Idle,
}

impl ConnectPhase {
    /// Still going: read again shortly.
    pub fn running(self) -> bool {
        matches!(self, ConnectPhase::Installing | ConnectPhase::SigningIn)
    }
}

/// What the person needs to finish a sign-in the daemon cannot finish alone. Its `Debug` never
/// prints the link or the code.
#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct SignIn {
    pub url: String,
    pub user_code: Option<String>,
    /// The page shows a code the CLI waits for.
    pub accepts_code: bool,
    /// The link only works in a browser on the daemon's computer.
    pub this_computer_only: bool,
}

impl SignIn {
    /// Only `https://` links are shown or opened.
    pub fn safe(&self) -> bool {
        self.url.starts_with("https://")
    }
}

impl fmt::Debug for SignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SignIn(<redacted>)")
    }
}

/// A connect job (`/api/models/engines/{id}/connect`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ConnectView {
    pub engine: CliEngine,
    #[serde(default)]
    pub phase: ConnectPhase,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub sign_in: Option<SignIn>,
}

impl ConnectView {
    pub fn new(engine: CliEngine, phase: ConnectPhase, message: impl Into<String>) -> Self {
        ConnectView {
            engine,
            phase,
            message: Some(message.into()),
            sign_in: None,
        }
    }
}

/// A sign-in code on its way to the daemon. Never printed or saved.
#[derive(Clone, PartialEq, Eq)]
pub struct Code(pub String);

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Code(<redacted>)")
    }
}
