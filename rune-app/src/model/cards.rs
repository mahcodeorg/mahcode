//! Messages that are not plain chat: worker reports, scheduled pings, quota limits and mailbox
//! mail. The daemon writes them as text with a fixed header; these are the web app's parsers.

use serde::Deserialize;

const QUOTA_MARKER: &str = "[[mahcode:quota-limit]]";

#[derive(Clone, Debug, PartialEq)]
pub struct WorkerReport {
    pub title: String,
    pub session_id: String,
    pub short_id: String,
    pub workspace: Option<String>,
    /// `completed`, `faulted`, `needs input (question)` …
    pub outcome: String,
    pub body: String,
}

/// `[worker "<title>" (<id>[, workspace: <w>]) finished: <outcome>]` and the report, or
/// `[worker "<title>" (<id>) needs input (<reason>): <summary>]`.
pub fn worker_report(content: &str) -> Option<WorkerReport> {
    let rest = content.strip_prefix("[worker \"")?;
    let (title, after) = rest
        .match_indices("\" (")
        .map(|(i, _)| (&rest[..i], &rest[i + 3..]))
        .find(|(_, after)| {
            after.split_once(')').is_some_and(|(_, tail)| {
                let tail = tail.trim_start();
                tail.starts_with("finished:") || tail.starts_with("needs input")
            })
        })?;
    let (inside, tail) = after.split_once(')')?;
    let (session_id, workspace) = match inside.split_once(',') {
        Some((id, more)) => (id, Some(more.trim().strip_prefix("workspace:")?.trim())),
        None => (inside, None),
    };
    if title.trim().is_empty() || session_id.is_empty() || session_id.contains(['(', ' ']) {
        return None;
    }
    let tail = tail.trim_start();
    let (outcome, body) = if let Some(finished) = tail.strip_prefix("finished:") {
        let (outcome, after) = finished.trim_start().split_once(']')?;
        let body = match after {
            "" => "",
            _ => after
                .strip_prefix('\r')
                .unwrap_or(after)
                .strip_prefix('\n')?,
        };
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        if outcome.is_empty() || !outcome.chars().all(word) {
            return None;
        }
        (outcome.to_lowercase(), body)
    } else {
        let asked = tail.strip_prefix("needs input")?.trim_start();
        let (reason, summary) = asked.strip_prefix('(')?.split_once("):")?;
        let body = summary.trim_end().strip_suffix(']')?;
        (format!("needs input ({})", reason.to_lowercase()), body)
    };
    Some(WorkerReport {
        title: title.trim().to_owned(),
        session_id: session_id.to_owned(),
        short_id: session_id.chars().take(8).collect(),
        workspace: workspace.filter(|w| !w.is_empty()).map(str::to_owned),
        outcome,
        body: body.trim().to_owned(),
    })
}

/// `[Scheduled ping — "<name>"]` and the prompt. Also en dash, hyphen and unquoted names.
pub fn scheduled_ping(content: &str) -> Option<(String, String)> {
    let rest = content.strip_prefix("[Scheduled ping")?;
    let dash = rest.trim_start();
    if dash.len() == rest.len() {
        return None;
    }
    let dash = dash.strip_prefix(['—', '–', '-'])?;
    let named = dash.trim_start();
    if named.len() == dash.len() {
        return None;
    }
    let (header, body) = named.split_once('\n').unwrap_or((named, ""));
    let name = header.trim_end_matches('\r').strip_suffix(']')?;
    let name = match name.strip_prefix('"').and_then(|n| n.strip_suffix('"')) {
        Some(quoted) => quoted,
        None if name.contains(']') => return None,
        None => name,
    }
    .trim();
    (!name.is_empty()).then(|| (name.to_owned(), body.trim().to_owned()))
}

/// What the daemon records when a provider's usage limit stops a bot.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct QuotaLimit {
    pub provider: String,
    pub provider_label: String,
    pub group_label: Option<String>,
    pub window_label: Option<String>,
    pub resets_at: Option<String>,
    pub resume_at: Option<String>,
    pub raw_message: String,
    pub auto_resume_scheduled: bool,
    pub auto_resume_at: Option<String>,
}

impl QuotaLimit {
    fn read(json: &str) -> Option<QuotaLimit> {
        let q: QuotaLimit = serde_json::from_str(json).ok()?;
        (!q.provider.trim().is_empty() && !q.provider_label.trim().is_empty()).then_some(q)
    }

    /// `Quota limit · Claude 5h`, or `Antigravity · Gemini 5h` for a named group.
    pub fn badge(&self) -> String {
        let window = match self.window_label.as_deref().map(str::trim) {
            Some(w) if !w.is_empty() => format!(" {w}"),
            _ => String::new(),
        };
        match self.group_label.as_deref().map(str::trim) {
            Some(g) if !g.is_empty() && !g.eq_ignore_ascii_case(&self.provider_label) => {
                format!("{} · {g}{window}", self.provider_label)
            }
            _ => format!("Quota limit · {}{window}", self.provider_label),
        }
    }

    pub fn resume_stamp(&self) -> Option<&str> {
        self.auto_resume_at
            .as_deref()
            .or(self.resume_at.as_deref())
            .or(self.resets_at.as_deref())
    }
}

/// An assistant message that is a quota limit: the marker, a newline, the JSON.
pub fn quota_limit(content: &str) -> Option<QuotaLimit> {
    let after = content.strip_prefix(QUOTA_MARKER)?;
    if !after.starts_with('\n') && !after.starts_with("\r\n") {
        return None;
    }
    QuotaLimit::read(after.trim())
}

/// Replaces every quota marker and its JSON inside a longer text with one readable line.
/// `time` writes a stamp as a person reads it.
pub fn readable_quota(text: &str, time: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(QUOTA_MARKER) {
        let after = rest[at + QUOTA_MARKER.len()..].trim_start();
        let mut values = serde_json::Deserializer::from_str(after).into_iter::<QuotaLimit>();
        let Some(Ok(q)) = values.next() else {
            out.push_str(&rest[..at + QUOTA_MARKER.len()]);
            rest = &rest[at + QUOTA_MARKER.len()..];
            continue;
        };
        out.push_str(&rest[..at]);
        let provider = match q.provider_label.trim() {
            "" => "provider",
            label => label,
        };
        out.push_str(&format!("Hit the {provider} limit"));
        match q.resume_stamp().map(&time).filter(|t| !t.is_empty()) {
            Some(when) => out.push_str(&format!(", resumes at {when}.")),
            None => out.push('.'),
        }
        rest = &after[values.byte_offset()..];
    }
    out.push_str(rest);
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct MailEntry {
    /// `From …, commit …` without the `From`.
    pub from: String,
    pub rewrote: bool,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mailbox {
    pub file: String,
    pub branch: String,
    pub entries: Vec<MailEntry>,
    /// The message without its header line, as the bot got it.
    pub body: String,
}

/// `[Agent mailbox — <file> on <branch>]`. Entry lines all start with `> `, so nothing in them
/// is taken for a heading.
pub fn mailbox(content: &str) -> Option<Mailbox> {
    const ENTRIES: &str = "\n\nNew from others (quoted):\n";
    let rest = content.strip_prefix("[Agent mailbox — ")?;
    let (header, body) = rest.split_once('\n').unwrap_or((rest, ""));
    let (file, branch) = header.strip_suffix(']')?.rsplit_once(" on ")?;
    if file.is_empty() || branch.is_empty() || branch.contains(' ') {
        return None;
    }
    let mut entries: Vec<MailEntry> = Vec::new();
    // The header's newline is the first of the two the heading starts with.
    let whole = &rest[header.len()..];
    if let Some(at) = whole.rfind(ENTRIES) {
        for line in whole[at + ENTRIES.len()..].split('\n') {
            if let Some(from) = line.strip_prefix("From ") {
                entries.push(MailEntry {
                    from: from.to_owned(),
                    rewrote: false,
                    text: String::new(),
                });
            } else if let Some(current) = entries.last_mut() {
                if line.starts_with("(This commit also") {
                    current.rewrote = true;
                } else if let Some(quoted) = line.strip_prefix("> ") {
                    if !current.text.is_empty() {
                        current.text.push('\n');
                    }
                    current.text.push_str(quoted);
                }
            }
        }
    }
    Some(Mailbox {
        file: file.to_owned(),
        branch: branch.to_owned(),
        entries,
        body: body.trim().to_owned(),
    })
}
