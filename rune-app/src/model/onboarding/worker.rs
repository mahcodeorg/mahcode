//! Runs the guide's requests off the UI thread, each on a thread of its own: a model check or a
//! refresh can take a minute and must not hold up a folder list or a poll.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use super::api;
use super::types::{
    CheckResult, CliEngine, Code, ConnectView, FolderListing, Mark, NewBot, NewProject, Progress,
    Setup,
};
use crate::model::api::UtilityModelsPatch;
use crate::model::overview::types::UtilityModels;
use crate::model::settings::types::Refusal;
use crate::model::source::Source;
use crate::model::types::{Bot, Model};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Progress,
    Mark(Mark),
    /// The setup, the models and the saved utility models; `refresh` asks the daemon to
    /// discover the models again first.
    Load {
        refresh: bool,
    },
    Connect(CliEngine),
    ConnectStatus(CliEngine),
    ConnectCode(CliEngine, Code),
    CheckModel {
        model: String,
        round: u64,
    },
    SaveUtility(UtilityModelsPatch),
    /// The folder browser's list.
    Folders(Option<String>),
    /// Whether the typed folder can be used.
    FolderNote(String),
    CreateProject {
        key: String,
        body: NewProject,
    },
    CreateBot {
        project: Option<String>,
        body: NewBot,
    },
}

pub struct Facts {
    pub setup: Setup,
    pub models: Vec<Model>,
    pub utility: UtilityModels,
}

pub enum Reply {
    Progress(Result<Progress, Refusal>),
    Loaded {
        refresh: bool,
        result: Box<Result<Facts, String>>,
    },
    Connect {
        engine: CliEngine,
        /// Whether this answers a poll rather than the start.
        polled: bool,
        result: Result<ConnectView, Refusal>,
    },
    Code {
        engine: CliEngine,
        result: Result<ConnectView, Refusal>,
    },
    Checked {
        model: String,
        round: u64,
        result: Result<CheckResult, Refusal>,
    },
    UtilitySaved(Result<UtilityModels, String>),
    Folders {
        path: Option<String>,
        result: Result<FolderListing, Refusal>,
    },
    FolderNote {
        path: String,
        result: Result<FolderListing, Refusal>,
    },
    ProjectMade {
        key: String,
        result: Result<String, Refusal>,
    },
    BotMade(Box<Result<Bot, Refusal>>),
}

/// A command and the guide that asked: closing or reopening the guide drops the answers.
pub struct Asked {
    pub epoch: u64,
    pub command: Command,
}

pub struct Answered {
    pub epoch: u64,
    pub reply: Reply,
}

fn facts(source: &Source, refresh: bool) -> Result<Facts, String> {
    if refresh {
        // A failed discovery still leaves the known list to read.
        let _ = api::refresh_models(source);
    }
    Ok(Facts {
        setup: api::setup(source).map_err(|e| e.message)?,
        models: source.models()?,
        utility: source.utility_models()?,
    })
}

/// `None` for a command nobody waits for.
pub fn execute(source: &Source, command: Command) -> Option<Reply> {
    Some(match command {
        Command::Progress => Reply::Progress(api::progress(source)),
        Command::Mark(mark) => {
            // Lost on failure: the daemon asks again next time.
            let _ = api::mark(source, mark);
            return None;
        }
        Command::Load { refresh } => Reply::Loaded {
            refresh,
            result: Box::new(facts(source, refresh)),
        },
        Command::Connect(engine) => Reply::Connect {
            engine,
            polled: false,
            result: api::connect(source, engine),
        },
        Command::ConnectStatus(engine) => Reply::Connect {
            engine,
            polled: true,
            result: api::connect_status(source, engine),
        },
        Command::ConnectCode(engine, code) => Reply::Code {
            engine,
            result: api::connect_code(source, engine, &code),
        },
        Command::CheckModel { model, round } => Reply::Checked {
            result: api::check_model(source, &model),
            model,
            round,
        },
        Command::SaveUtility(patch) => Reply::UtilitySaved(source.put_utility_models(&patch)),
        Command::Folders(path) => Reply::Folders {
            result: api::folders(source, path.as_deref()),
            path,
        },
        Command::FolderNote(path) => Reply::FolderNote {
            result: api::folders(source, Some(&path)),
            path,
        },
        Command::CreateProject { key, body } => Reply::ProjectMade {
            result: api::create_project(source, &body),
            key,
        },
        Command::CreateBot { project, body } => {
            Reply::BotMade(Box::new(api::create_bot(source, project.as_deref(), &body)))
        }
    })
}

pub fn run(
    source: Source,
    commands: Receiver<Asked>,
    deliver: impl Fn(Answered) + Send + Sync + 'static,
) {
    let deliver = Arc::new(deliver);
    while let Ok(asked) = commands.recv() {
        let (source, deliver) = (source.clone(), Arc::clone(&deliver));
        std::thread::spawn(move || {
            if let Some(reply) = execute(&source, asked.command) {
                deliver(Answered {
                    epoch: asked.epoch,
                    reply,
                });
            }
        });
    }
}
