//! The lists: managed sessions, MCP servers and quota.

use chrono::Utc;
use rune::{El, col, row, text as words};

use super::super::State;
use super::super::kit::{self, Head, Look, Theme, Tone, icons, size, space};
use super::actions::{quota_want_for_model, shows_mcp};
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
    compact: bool,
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
    let detail_text = detail.join(" · ");
    let entry_data = kit::Entry {
        dot,
        title: &title,
        title_color,
        detail: (!compact).then_some(detail_text.clone()),
        trailing: Some(trailing),
        selected: s.managed_session_id() == Some(session.id.as_str()),
        live: kit::EntryLive {
            dot: is_live && attention.is_none(),
            title: is_live,
            reduced_motion,
        },
    };
    let key = format!("{prefix}session-{}", session.id);
    let on_press = Some(move |s: &mut State| s.open_managed(&id));
    if compact {
        let help = (!detail_text.is_empty()).then_some(detail_text);
        kit::entry_compact(theme, &key, entry_data, on_press, stop, help)
    } else {
        kit::entry(theme, &key, entry_data, on_press, stop)
    }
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
    let mut header = row()
        .w_full()
        .h(28.0)
        .px(4.0)
        .gap(space::S)
        .center_y()
        .child(icons::view(&icons::MESSAGE, 14.0, theme.muted))
        .child(
            words("MANAGED SESSIONS")
                .font(theme.text(size::TINY, 650.0))
                .color(theme.muted)
                .shrink_by(0.0),
        );
    if data.data.is_some() {
        header = header.child(kit::count_pill(
            theme,
            Tone::Neutral,
            &managed.len().to_string(),
        ));
    }
    if running > 0 {
        header = header.child(
            words(format!("{running} running"))
                .font(theme.text(size::TINY, 500.0))
                .color(theme.accent)
                .shrink_by(0.0),
        );
    }
    let body = loaded(
        theme,
        "sessions",
        &data,
        Want::Sessions,
        reduced_motion,
        |_| {
            if managed.is_empty() {
                return kit::note(theme, "No worker sessions yet.", theme.faint).px(4.0);
            }
            let mut body = col().w_full().gap(space::HAIR);
            if let Some((about, said, true)) = &s.overview.said
                && managed.iter().any(|x| &x.id == about)
            {
                body = body.child(
                    kit::note(theme, said, theme.danger)
                        .px(4.0)
                        .key("sessions-said"),
                );
            }
            for session in managed.iter().take(SESSIONS_SHOWN) {
                let entry = session_entry(s, theme, session, "", reduced_motion, true);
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
        },
    );
    Some(
        col()
            .key("section-sessions")
            .w_full()
            .gap(2.0)
            .child(header)
            .child(body),
    )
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
    let line = kit::entry_compact(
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
    shows_mcp(bot).then(|| mcp_of(s, &bot.session_id, "mcp", theme, reduced_motion))
}

/// The MCP servers of one session as `(summary_note, optional_action, body)`.
pub(crate) fn mcp_parts(
    s: &State,
    session_id: &str,
    theme: &Theme,
    reduced_motion: bool,
) -> ((String, rune::Color), Option<El>, El) {
    let data = s.overview.store.mcp(session_id);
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
    let check = Want::Mcp {
        session: session_id.to_owned(),
        mode: crate::model::overview::api::McpMode::Refresh,
    };
    let action = (idle > 0 && !checking).then(|| {
        head_button(theme, "mcp-check", "Check now", move |s: &mut State| {
            s.request(check.clone())
        })
    });
    let retry = Want::Mcp {
        session: session_id.to_owned(),
        mode: crate::model::overview::api::McpMode::Cached,
    };
    let body = loaded(theme, "mcp", &data, retry, reduced_motion, |_| {
        if rows.is_empty() {
            return kit::note(theme, "No servers configured", theme.faint).px(4.0);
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
    (note, action, body)
}

/// The MCP servers of one session; `fold` names the section's open state.
pub(crate) fn mcp_of(
    s: &State,
    session_id: &str,
    fold: &'static str,
    theme: &Theme,
    reduced_motion: bool,
) -> El {
    let open = s.overview.is_open(fold);
    let (note, action, body) = mcp_parts(s, session_id, theme, reduced_motion || !open);
    let loading = s.overview.store.mcp(session_id).loading && note.0 == "Loading…";
    section(
        s,
        theme,
        fold,
        Head {
            icon: &icons::PLUG,
            title: "MCP servers",
            count: None,
            extra: loading.then(|| {
                kit::loading_line(
                    theme,
                    &format!("section-{fold}-loading"),
                    &note.0,
                    reduced_motion,
                )
            }),
            note: None,
            summary: (!loading).then_some(note),
        },
        action,
        body,
    )
}

/// Only for a model whose provider has a meter.
pub fn quota(s: &State, model: &str, theme: &Theme) -> Option<El> {
    let want = quota_want_for_model(model, false)?;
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
        let want = quota_want_for_model(model, true)?;
        let title = format!("Refresh {}", provider.title());
        if data.loading {
            rune::row()
                .key("quota-refresh")
                .size(24.0, 24.0)
                .shrink_by(0.0)
                .center()
                .role("button")
                .label(title)
                .disabled(true)
                .child(icons::view(&icons::REFRESH, 16.0, theme.faint))
        } else {
            kit::icon_button(
                theme,
                "quota-refresh",
                &icons::REFRESH,
                &title,
                move |s: &mut State| s.request(want.clone()),
            )
            .size(24.0, 24.0)
        }
    };
    let body = loaded(
        theme,
        "quota",
        &data,
        want.clone(),
        !theme.avatar_motion,
        |figures| {
            if !figures.available || figures.groups.is_empty() {
                return kit::note(theme, "No quota figures available.", theme.faint).px(4.0);
            }
            let stale = figures.stale;
            let mut body = col().w_full().px(4.0).gap(10.0);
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
                let mut block = col().w_full().gap(6.0).child(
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
                        kit::meter_compact(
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
                let link_color = if s.overview.quota_link_hovered {
                    theme.accent
                } else {
                    theme.faint
                };
                body = body.child(
                    row().w_full().pt(2.0).child(
                        kit::focusable(row(), theme)
                            .key("claude-usage")
                            .gap(4.0)
                            .center_y()
                            .cursor(rune::Cursor::Pointer)
                            .role("link")
                            .label("claude.ai/settings/usage")
                            .on_hover_change(|s: &mut State, hovered, _| {
                                s.overview.quota_link_hovered = hovered;
                            })
                            .on_press(|_: &mut State, tx: &mut rune::Tx| {
                                // Without a browser to hand it to there is nothing to say.
                                let _ = tx.open_url("https://claude.ai/settings/usage");
                            })
                            .child(
                                words("claude.ai/settings/usage")
                                    .font(theme.text(size::MICRO, 450.0))
                                    .color(link_color),
                            )
                            .child(icons::view(&icons::EXTERNAL, 11.0, link_color)),
                    ),
                );
            }
            body
        },
    );
    let header_icon = kit::provider_icon(theme, provider.key(), 14.0)
        .unwrap_or_else(|| icons::view(&icons::GAUGE, 14.0, theme.muted));
    let mut header = row()
        .w_full()
        .h(28.0)
        .pl(4.0)
        .gap(space::S)
        .center_y()
        .child(header_icon)
        .child(
            words(provider.title().to_uppercase())
                .font(theme.text(size::TINY, 650.0))
                .color(theme.muted)
                .shrink_by(0.0),
        )
        .child(rune::el().grow(1.0));
    if let Some((status_words, color)) = note {
        header = header.child(
            words(status_words)
                .font(theme.text(size::TINY, 500.0))
                .color(color)
                .truncate(),
        );
    }
    header = header.child(refresh);
    Some(
        col()
            .key("section-quota")
            .w_full()
            .gap(2.0)
            .child(header)
            .child(body),
    )
}
