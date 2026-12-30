//! The web's `setupModel.ts`: what can be picked and what each choice starts with.

use serde::{Deserialize, Serialize};

use super::types::{CliEngine, EngineStatus, Setup};
use crate::model::settings::draft::is_native_model;
use crate::model::types::Model;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChoiceId {
    ClaudeCode,
    Codex,
    Antigravity,
    Api,
    Free,
}

impl ChoiceId {
    pub fn as_str(self) -> &'static str {
        match self {
            ChoiceId::Api => "api",
            ChoiceId::Free => "free",
            _ => self.engine().map_or("", CliEngine::as_str),
        }
    }

    pub fn engine(self) -> Option<CliEngine> {
        match self {
            ChoiceId::ClaudeCode => Some(CliEngine::ClaudeCode),
            ChoiceId::Codex => Some(CliEngine::Codex),
            ChoiceId::Antigravity => Some(CliEngine::Antigravity),
            ChoiceId::Api | ChoiceId::Free => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            ChoiceId::ClaudeCode => "Claude Code",
            ChoiceId::Codex => "Codex",
            ChoiceId::Antigravity => "Antigravity",
            ChoiceId::Api => "Your API providers",
            ChoiceId::Free => "Free models",
        }
    }
}

impl From<CliEngine> for ChoiceId {
    fn from(engine: CliEngine) -> Self {
        match engine {
            CliEngine::ClaudeCode => ChoiceId::ClaudeCode,
            CliEngine::Codex => ChoiceId::Codex,
            CliEngine::Antigravity => ChoiceId::Antigravity,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub id: ChoiceId,
    pub status: EngineStatus,
    pub models: Vec<Model>,
    /// Can be picked: something to run on is known.
    pub usable: bool,
    pub login_command: Option<String>,
}

/// Models of the person's own providers: not a CLI engine, not the built-in gateway.
pub fn api_models(models: &[Model]) -> Vec<Model> {
    models
        .iter()
        .filter(|m| is_native_model(&m.id) && !m.id.starts_with("kilo/"))
        .cloned()
        .collect()
}

pub fn choices(setup: &Setup, models: &[Model]) -> Vec<Choice> {
    let mut all: Vec<Choice> = setup
        .engines
        .iter()
        .map(|engine| {
            let prefix = format!("{}/", engine.id.as_str());
            let own: Vec<Model> = models
                .iter()
                .filter(|m| m.id.starts_with(&prefix))
                .cloned()
                .collect();
            Choice {
                id: engine.id.into(),
                status: engine.status,
                usable: matches!(engine.status, EngineStatus::Ready | EngineStatus::Installed)
                    && !own.is_empty(),
                models: own,
                login_command: engine.login_command.clone().filter(|c| !c.is_empty()),
            }
        })
        .collect();
    let free: Vec<Model> = models
        .iter()
        .filter(|m| setup.free_models.contains(&m.id))
        .cloned()
        .collect();
    for (id, own) in [(ChoiceId::Api, api_models(models)), (ChoiceId::Free, free)] {
        all.push(Choice {
            id,
            status: if own.is_empty() {
                EngineStatus::NotFound
            } else {
                EngineStatus::Ready
            },
            usable: !own.is_empty(),
            models: own,
            login_command: None,
        });
    }
    all
}

/// Something of the person's own that is ready, else installed; free models last.
pub fn default_choice(all: &[Choice]) -> Option<ChoiceId> {
    let own = || all.iter().filter(|c| c.usable && c.id != ChoiceId::Free);
    own()
        .find(|c| c.status == EngineStatus::Ready)
        .or_else(|| own().next())
        .or_else(|| all.iter().find(|c| c.usable))
        .map(|c| c.id)
}

pub fn default_model_for(choice: &Choice, setup: &Setup) -> Option<String> {
    let has = |id: &str| choice.models.iter().any(|m| m.id == id);
    let first = |wanted: &dyn Fn(&str) -> bool| {
        choice
            .models
            .iter()
            .find(|m| wanted(&m.id))
            .map(|m| m.id.clone())
    };
    let preferred = match choice.id {
        ChoiceId::ClaudeCode => Some("claude-code/sonnet".to_owned()),
        ChoiceId::Antigravity => first(&|id| id.ends_with("gemini-helium-medium"))
            .or_else(|| {
                first(&|id| {
                    id.strip_suffix("-medium")
                        .is_some_and(|s| s.contains("gemini"))
                })
            })
            .or_else(|| first(&|id| id.ends_with("-medium"))),
        ChoiceId::Api => setup.default_model.clone(),
        ChoiceId::Free => setup.free_models.iter().find(|id| has(id)).cloned(),
        ChoiceId::Codex => None,
    };
    preferred
        .filter(|id| has(id))
        .or_else(|| choice.models.first().map(|m| m.id.clone()))
}

pub const EXAMPLES: [&str; 3] = [
    "Look after this project and help me ship changes.",
    "Keep the docs up to date and answer questions about the code.",
    "Find bugs, explain them, and fix the ones I pick.",
];

pub const PERSONAL_EXAMPLES: [&str; 3] = [
    "Help me plan my week and remind me what matters.",
    "Draft and tidy up the things I write.",
    "Keep notes on what I am learning and quiz me.",
];

/// Folder name the daemon gives a new project (`onboarding::slug`).
pub fn folder_slug(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let slug: String = words.join("-").chars().take(40).collect();
    if slug.is_empty() {
        "project".to_owned()
    } else {
        slug
    }
}
