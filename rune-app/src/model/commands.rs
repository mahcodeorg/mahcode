//! Slash-command catalog and parsing, mirroring `frontend/src/lib/commands.ts`
//! (with commands that have no target in `rune-app` yet left out).

/// Canonical slash command identifiers supported in `rune-app`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandName {
    Model,
    New,
    Rename,
    Delete,
    Compact,
    Handoff,
    Watchdog,
    RefreshModels,
}

impl CommandName {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::New => "new",
            Self::Rename => "rename",
            Self::Delete => "delete",
            Self::Compact => "compact",
            Self::Handoff => "handoff",
            Self::Watchdog => "watchdog",
            Self::RefreshModels => "refresh-models",
        }
    }
}

/// One entry in the `/` command menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandSuggestion {
    /// Primary trigger, with the leading `/`.
    pub command: &'static str,
    pub name: CommandName,
    /// Alternative triggers resolving to the same command.
    pub aliases: &'static [&'static str],
    pub description: &'static str,
    /// Enter fills `"/cmd "` into the composer instead of executing.
    pub prefill_on_enter: bool,
}

/// Display order matches the web/TUI; the first entry is the top match for a bare `/`.
/// Left out until their targets exist: `/sessions` (item 27),
/// `/clear` (no local-clear transcript action), `/help` (no HelpSheet), `/exit` (no server list page).
pub const COMMAND_CATALOG: &[CommandSuggestion] = &[
    CommandSuggestion {
        command: "/model",
        name: CommandName::Model,
        aliases: &["/models"],
        description: "Select active LLM model",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/new",
        name: CommandName::New,
        aliases: &[],
        description: "Start a new session",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/rename",
        name: CommandName::Rename,
        aliases: &[],
        description: "Rename current session",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/delete",
        name: CommandName::Delete,
        aliases: &["/delete-session"],
        description: "Delete current session",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/compact",
        name: CommandName::Compact,
        aliases: &[],
        description: "Trigger context compaction",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/handoff",
        name: CommandName::Handoff,
        aliases: &[],
        description: "Summarize session and hand off to a new session",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/watchdog",
        name: CommandName::Watchdog,
        aliases: &[],
        description: "Enable or disable the watchdog for this session",
        prefill_on_enter: true,
    },
    CommandSuggestion {
        command: "/refresh-models",
        name: CommandName::RefreshModels,
        aliases: &["/refresh-providers"],
        description: "Force refresh remote model providers and model cache",
        prefill_on_enter: false,
    },
];

fn bare(trigger: &str) -> &str {
    trigger.strip_prefix('/').unwrap_or(trigger)
}

fn matches_trigger(s: &CommandSuggestion, pred: impl Fn(&str) -> bool) -> bool {
    pred(&bare(s.command).to_lowercase())
        || s.aliases
            .iter()
            .any(|alias| pred(&bare(alias).to_lowercase()))
}

/// Commands matching `query` (text after `/`): prefix match on the command or
/// any alias, falling back to substring match when nothing has the prefix.
pub fn filter_commands(query: &str) -> Vec<&'static CommandSuggestion> {
    if query.is_empty() {
        return COMMAND_CATALOG.iter().collect();
    }
    let needle = query.to_lowercase();
    let prefix: Vec<&'static CommandSuggestion> = COMMAND_CATALOG
        .iter()
        .filter(|s| matches_trigger(s, |t| t.starts_with(&needle)))
        .collect();
    if !prefix.is_empty() {
        return prefix;
    }
    COMMAND_CATALOG
        .iter()
        .filter(|s| matches_trigger(s, |t| t.contains(&needle)))
        .collect()
}

/// The popup is shown while the buffer is `/` followed by a single word (no whitespace yet).
pub fn suggestion_query(buffer: &str) -> Option<&str> {
    let rest = buffer.strip_prefix('/')?;
    if rest.chars().any(char::is_whitespace) {
        None
    } else {
        Some(rest)
    }
}

/// Result of parsing submitted composer text as a slash command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParsedCommand<'a> {
    Command {
        name: CommandName,
        arg: &'a str,
        raw: &'a str,
    },
    Unknown {
        raw: &'a str,
    },
}

fn lookup_command(cmd: &str) -> Option<CommandName> {
    for entry in COMMAND_CATALOG {
        if bare(entry.command) == cmd || entry.aliases.iter().any(|a| bare(a) == cmd) {
            return Some(entry.name);
        }
    }
    None
}

/// Parses submitted composer text. Returns `None` when it is not a slash
/// command and must be sent as a normal message (e.g. `/Users/me/file.rs`,
/// or a first token with characters outside `[A-Za-z0-9_-]`).
pub fn parse_slash_command(content: &str) -> Option<ParsedCommand<'_>> {
    let trimmed = content.trim_start();
    let first = trimmed.split_whitespace().next()?;
    let cmd = first.strip_prefix('/')?;
    if cmd.is_empty()
        || !cmd
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    let raw = content.trim();
    match lookup_command(cmd) {
        Some(name) => Some(ParsedCommand::Command {
            name,
            arg: trimmed[first.len()..].trim(),
            raw,
        }),
        None => Some(ParsedCommand::Unknown { raw }),
    }
}

/// Watchdog option: `on` / `off`; anything else (including empty) is a usage error.
pub fn parse_watchdog_arg(arg: &str) -> Option<bool> {
    match arg {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// What Enter does with the highlighted suggestion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnterAction {
    Prefill(String),
    Execute(&'static str),
}

pub fn accept_on_enter(suggestion: &CommandSuggestion) -> EnterAction {
    if suggestion.prefill_on_enter {
        EnterAction::Prefill(format!("{} ", suggestion.command))
    } else {
        EnterAction::Execute(suggestion.command)
    }
}

/// Highlighted row, remembered together with the query it was chosen for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlashSelection {
    pub query: Option<String>,
    pub index: usize,
}

/// Index Enter/Tab act on: top match for a new query, clamped to the list otherwise.
pub fn resolve_selection(selection: &SlashSelection, query: Option<&str>, count: usize) -> usize {
    if count == 0 || selection.query.as_deref() != query {
        return 0;
    }
    selection.index.min(count - 1)
}
