//! The lists: managed sessions, MCP servers and quota.

use chrono::Utc;
use rune::{El, col, row, text as words};

use super::super::State;
use super::super::kit::{self, Head, Look, Theme, Tone, icons, size, space};
use super::actions::{quota_want, shows_mcp};
use super::panel::head_button;
use super::sections::{loaded, section};
use crate::model::overview::api::Want;
use crate::model::overview::quota::{self, Level};
use crate::model::overview::text::{self, McpKind};
use crate::model::overview::types::{McpServer, Session};
use crate::model::types::Bot;

/// Sessions and MCP servers listed before "See all".
const SESSIONS_SHOWN: usize = 5;
const SERVERS_SHOWN: usize = 4;

/// One session's line. `prefix` keeps the keys of the panel and the full list apart.
pub(super) fn session_entry(
    s: &State,
    theme: &Theme,
    session: &Session,
    prefix: &str,
    reduced_motion: bool,
) -> El {
    let attention = session.attention();
    let dot = if attention.is_some() {
        theme.shades(Tone::Warn).ink
    } else if session.running() {
        theme.accent
    } else if session.status == "faulted" {
        theme.danger
    } else {
        theme.success.alpha(0.8)
    };
    let title = session.label();
    let title_color = if session.status == "faulted" {
        theme.danger
    } else if session.running() {
        theme.fg
    } else {
        theme.chat_fg
    };
    let models = s.overview.store.models().data.unwrap_or_default();
    let mut detail: Vec<String> = Vec::new();
    if let Some(model) = &session.selected_model {
        // The provider is left off so the time and workspace fit.
        let name = text::model_name(model, models);
        detail.push(name.rsplit(" · ").next().unwrap_or(&name).to_owned());
    } else if !session.agent.is_empty() && session.agent != title {
        detail.push(session.agent.clone());
    }
    if let Some(at) = text::parse_time(&session.updated_at) {
        detail.push(text::ago(at, Utc::now()));
    }
    detail.extend(session.workspace().map(str::to_owned));
    let trailing = match attention {
        Some(kind) => kit::status(theme, Tone::Warn, kind),
        None => words(session.status.clone())
            .font(theme.text(size::TINY, 500.0))
            .color(if session.running() {
                theme.accent
            } else {
                theme.faint
            }),
    };
    let stop = session.running().then(|| {
        let id = session.id.clone();
        let stopping = s.overview.stopping.contains(&session.id);
        let mut stop = kit::icon_button(
            theme,
            &format!("{prefix}stop-{}", session.id),
            &icons::STOP,
            &format!("Stop {title}"),
            move |s: &mut State| s.stop_session(&id),
        )
        .help("Stop session");
        if stopping {
            stop = stop.disabled(true).opacity(0.4);
        }
        stop
    });
    let id = session.id.clone();
    let is_live = session.running() && session.status != "faulted";
    kit::entry(
        theme,
        &format!("{prefix}session-{}", session.id),
        kit::Entry {
            dot,
            title: &title,
            title_color,
            detail: Some(detail.join(" · ")),
            trailing: Some(trailing),
            selected: s.managed.as_deref() == Some(session.id.as_str()),
            live: kit::EntryLive {
                dot: is_live && attention.is_none(),
                title: is_live,
                reduced_motion,
            },
        },
        Some(move |s: &mut State| s.open_managed(&id)),
        stop,
    )
}

pub fn sessions(s: &State, bot: &Bot, theme: &Theme, reduced_motion: bool) -> Option<El> {
    let data = s.overview.store.sessions();
    let managed = s.overview.store.managed(&bot.session_id);
    // A personal bot without the switch has none to speak of.
    if bot.personal() && bot.details.permissions.get("mahcode") != Some(&true) && managed.is_empty()
    {
        return None;
    }
    let running = managed.iter().filter(|x| x.running()).count();
    let body = loaded(theme, "sessions", &data, Want::Sessions, |_| {
        if managed.is_empty() {
            return kit::note(theme, "No worker sessions yet.", theme.faint);
        }
        let mut body = col().w_full().gap(space::HAIR);
        if let Some((about, said, true)) = &s.overview.said
            && managed.iter().any(|x| &x.id == about)
        {
            body = body.child(kit::note(theme, said, theme.danger).key("sessions-said"));
        }
        for session in managed.iter().take(SESSIONS_SHOWN) {
            let entry = session_entry(s, theme, session, "", reduced_motion);
            body = body.child(entry.key(format!("entry-{}", session.id)));
        }
        if managed.len() > SESSIONS_SHOWN {
            body = body.child(kit::small_button(
                theme,
                "sessions-all",
                None,
                &format!("Show all ({})", managed.len()),
                Look::Quiet,
                |s: &mut State| {
                    s.overview.query = Default::default();
                    s.overview.list_open = true;
                },
            ));
        }
        body
    });
    Some(section(
        s,
        theme,
        "sessions",
        Head {
            icon: &icons::MESSAGE,
            title: "Managed sessions",
            count: data
                .data
                .map(|_| (managed.len().to_string(), Tone::Neutral)),
            note: (running > 0).then(|| (format!("{running} running"), theme.accent)),
            summary: None,
        },
        None,
        body,
    ))
}

struct Server<'a> {
    server: &'a McpServer,
    kind: McpKind,
    meta: String,
}

fn server_row(s: &State, theme: &Theme, row_of: &Server<'_>, reduced_motion: bool) -> El {
    let Server { server, kind, meta } = row_of;
    let color = match kind {
        McpKind::Connected => theme.success,
        McpKind::Connecting | McpKind::Blocked => theme.shades(Tone::Warn).ink,
        McpKind::Failed => theme.danger,
        McpKind::Idle => theme.faint,
        McpKind::Disabled => theme.faint.alpha(0.6),
    };
    let meta_color = match kind {
        McpKind::Failed => theme.danger,
        McpKind::Blocked => color,
        _ => theme.faint,
    };
    let id = format!("{}|{}", server.source, server.name);
    let open = s.overview.mcp_open.as_deref() == Some(&id);
    let toggle = id.clone();
    let line = kit::entry(
        theme,
        &format!("mcp-{id}"),
        kit::Entry {
            dot: color,
            title: &server.name,
            title_color: if *kind == McpKind::Disabled {
                theme.faint
            } else {
                theme.chat_fg
            },
            detail: None,
            trailing: Some(
                words(meta.clone())
                    .font(theme.text(size::TINY, 500.0))
                    .color(meta_color),
            ),
            selected: open,
            live: kit::EntryLive {
                dot: *kind == McpKind::Connecting,
                title: false,
                reduced_motion,
            },
        },
        Some(move |s: &mut State| {
            s.overview.mcp_open =
                (s.overview.mcp_open.as_deref() != Some(&toggle)).then(|| toggle.clone());
        }),
        None,
    );
    if !open {
        return line;
    }
    let said = if server.status.is_empty() {
        kind.label()
    } else {
        &server.status
    };
    col().w_full().gap(space::HAIR).child(line).child(
        col()
            .w_full()
            .pl(space::XL)
            .pr(space::S)
            .pb(space::XS)
            .child(kit::note(
                theme,
                said,
                if *kind == McpKind::Failed {
                    theme.danger
                } else {
                    theme.muted
                },
            ))
            .child(kit::note(
                theme,
                &format!("Source: {}", server.source),
                theme.faint,
            )),
    )
}

pub fn mcp(s: &State, bot: &Bot, theme: &Theme, reduced_motion: bool) -> Option<El> {
    if !shows_mcp(bot) {
        return None;
    }
    let data = s.overview.store.mcp(&bot.session_id);
    let rows: Vec<Server<'_>> = data
        .data
        .unwrap_or_default()
        .iter()
        .map(|server| {
            let (kind, meta) = text::mcp_state(server);
            Server { server, kind, meta }
        })
        .collect();
    let count = |kind: McpKind| rows.iter().filter(|r| r.kind == kind).count();
    let enabled = rows.len() - count(McpKind::Disabled);
    let idle = count(McpKind::Idle);
    let checking = data.loading;

    // The header's line: problems show while the list is folded.
    let note = if data.data.is_none() {
        match data.error {
            Some(_) if !data.loading => ("Couldn’t load".to_owned(), theme.danger),
            _ => ("Loading…".to_owned(), theme.faint),
        }
    } else if rows.is_empty() {
        ("none configured".to_owned(), theme.faint)
    } else if enabled == 0 {
        ("all disabled".to_owned(), theme.faint)
    } else {
        let mut line = if checking && idle > 0 {
            "Checking…".to_owned()
        } else {
            format!("{}/{enabled} connected", count(McpKind::Connected))
        };
        let mut color = theme.faint;
        for (kind, word, ink) in [
            (
                McpKind::Connecting,
                "connecting",
                theme.shades(Tone::Warn).ink,
            ),
            (McpKind::Blocked, "blocked", theme.shades(Tone::Warn).ink),
            (McpKind::Failed, "failed", theme.danger),
        ] {
            let n = count(kind);
            if n > 0 {
                line.push_str(&format!(" · {n} {word}"));
                color = ink;
            }
        }
        (line, color)
    };
    let action = (idle > 0 && !checking)
        .then(|| head_button(theme, "mcp-check", "Check now", State::check_mcp));
    let retry = Want::Mcp {
        session: bot.session_id.clone(),
        mode: crate::model::overview::api::McpMode::Cached,
    };
    let body = loaded(theme, "mcp", &data, retry, |_| {
        if rows.is_empty() {
            return kit::note(theme, "No servers configured", theme.faint);
        }
        let mut ordered: Vec<&Server<'_>> = rows.iter().collect();
        ordered.sort_by_key(|r| r.kind == McpKind::Disabled);
        let all = s.overview.mcp_all;
        let shown = if all {
            ordered.len()
        } else {
            enabled.min(SERVERS_SHOWN)
        };
        let mut body = col().w_full().gap(space::HAIR);
        if enabled == 0 && !all {
            body = body.child(kit::note(theme, "All servers disabled", theme.faint));
        }
        for server in &ordered[..shown] {
            body = body.child(server_row(s, theme, server, reduced_motion));
        }
        if all || shown < rows.len() {
            let label = if all {
                "Show less".to_owned()
            } else {
                format!("See all ({})", rows.len())
            };
            body = body.child(kit::small_button(
                theme,
                "mcp-all",
                None,
                &label,
                Look::Quiet,
                |s: &mut State| s.overview.mcp_all = !s.overview.mcp_all,
            ));
        }
        body
    });
    Some(section(
        s,
        theme,
        "mcp",
        Head {
            icon: &icons::PLUG,
            title: "MCP servers",
            count: None,
            note: None,
            summary: Some(note),
        },
        action,
        body,
    ))
}

/// Only for a model whose provider has a meter.
pub fn quota(s: &State, bot: &Bot, theme: &Theme) -> Option<El> {
    let want = quota_want(bot, false)?;
    let Want::Quota { provider, .. } = &want else {
        return None;
    };
    let provider = *provider;
    let data = s.overview.store.quota(&want);
    let now = Utc::now();
    let warn = theme.shades(Tone::Warn).ink;
    let note = data.data.filter(|q| q.available).map(|q| {
        if !q.stale {
            return ("fresh".to_owned(), theme.faint);
        }
        let age = q
            .fetched_at
            .as_deref()
            .and_then(text::parse_time)
            .map(|at| format!(" {}", text::cache_age(at, now)));
        (format!("cached{}", age.unwrap_or_default()), warn)
    });
    let refresh = {
        let want = quota_want(bot, true)?;
        let mut button = kit::icon_button(
            theme,
            "quota-refresh",
            &icons::REFRESH,
            &format!("Refresh {}", provider.title()),
            move |s: &mut State| s.request(want.clone()),
        );
        if data.loading {
            button = button.disabled(true).opacity(0.4);
        }
        button
    };
    let body = loaded(theme, "quota", &data, want.clone(), |figures| {
        if !figures.available || figures.groups.is_empty() {
            return kit::note(theme, "No quota figures available.", theme.faint);
        }
        let stale = figures.stale;
        let mut body = col().w_full().gap(space::S);
        if let Some(error) = figures
            .error
            .as_deref()
            .filter(|e| stale && e.to_lowercase().contains("expired"))
        {
            body = body.child(kit::note(theme, error, warn));
        }
        for group in &figures.groups {
            if group.buckets.is_empty() {
                continue;
            }
            let mut block = col().w_full().gap(space::XS).child(
                words(group.display_name.to_uppercase())
                    .font(theme.text(size::TINY, 650.0))
                    .color(theme.faint),
            );
            for bucket in &group.buckets {
                let line = quota::row(bucket, now);
                // Exhausted, but the reset has passed and the figures are old.
                let passed = stale && line.reset_passed && line.fraction >= 1.0;
                let (ink, fill) = match line.level {
                    _ if passed => (theme.muted, warn.alpha(0.6)),
                    Level::Good => (theme.fg, theme.accent),
                    Level::Warn => (warn, warn),
                    Level::Low => (theme.danger, theme.danger),
                };
                block = block.child(
                    kit::meter(
                        theme,
                        kit::Meter {
                            label: &line.label,
                            mark: line.multiplier.as_deref(),
                            aside: if passed {
                                Some("reset passed".to_owned())
                            } else {
                                line.reset_in.as_deref().map(|t| format!("resets {t}"))
                            },
                            figure: &line.percent,
                            figure_color: ink,
                            fraction: Some(line.fraction),
                            color: fill,
                        },
                    )
                    .help(line.description.unwrap_or(line.name)),
                );
            }
            body = body.child(block);
        }
        for note in &figures.notes {
            let detail = note.detail.as_deref().unwrap_or("");
            let expires = note
                .expires_at
                .as_deref()
                .and_then(text::parse_time)
                .filter(|at| *at > now)
                .map(|at| text::duration_left(at, now))
                .unwrap_or_default();
            body = body.child(kit::info_row(
                theme,
                &icons::GAUGE,
                format!("{} {detail}", note.label).trim(),
                &expires,
                theme.muted,
            ));
        }
        if provider == quota::Provider::Claude {
            body = body.child(row().w_full().child(kit::small_button(
                theme,
                "claude-usage",
                Some(&icons::EXTERNAL),
                "claude.ai/settings/usage",
                Look::Quiet,
                |_: &mut State, tx: &mut rune::Tx| {
                    // Without a browser to hand it to there is nothing to say.
                    let _ = tx.open_url("https://claude.ai/settings/usage");
                },
            )));
        }
        body
    });
    Some(section(
        s,
        theme,
        "quota",
        Head {
            icon: &icons::GAUGE,
            title: provider.title(),
            count: None,
            note,
            summary: None,
        },
        Some(refresh),
        body,
    ))
}
