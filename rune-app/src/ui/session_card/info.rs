//! The facts at the top of a session's card (`overview/SessionInfoRows.tsx`): whose it is, its
//! context, its folder and where it came from.

use rune::{El, Icon, col, el, row, text};

use super::super::State;
use super::super::kit::{self, Theme, avatar, icons, radius, size, space};
use super::super::{sidebar, telemetry};
use crate::model::sidebar::model_info::format_tokens;
use crate::model::types::Bot;

/// One row of the card: icon, label, quiet words, and a chevron for a row that unfolds.
pub(super) fn line(
    theme: &Theme,
    key: &str,
    icon: &'static Icon,
    label: &str,
    meta: Vec<El>,
    unfolded: Option<bool>,
) -> El {
    line_h(theme, key, icon, label, meta, unfolded, 32.0)
}

pub(super) fn line_h(
    theme: &Theme,
    key: &str,
    icon: &'static Icon,
    label: &str,
    meta: Vec<El>,
    unfolded: Option<bool>,
    min_h: f32,
) -> El {
    let mut words = row().grow(1.0).min_w(0.0).gap(6.0).center_y();
    for item in meta {
        words = words.child(item);
    }
    let mut line = row()
        .key(key.to_owned())
        .w_full()
        .min_h(min_h)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(radius::L)
        .child(
            row()
                .size(16.0, 16.0)
                .shrink_by(0.0)
                .center()
                .child(icons::view(icon, 14.0, theme.muted)),
        )
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.fg)
                .truncate()
                .min_w(0.0)
                .max_w(150.0)
                .shrink_by(0.0),
        )
        .child(words);
    if let Some(open) = unfolded {
        let chevron = if open {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        };
        line = line.child(icons::view(chevron, 14.0, theme.faint));
    }
    line
}

/// A row that does something.
pub(super) fn pressable<M>(
    theme: &Theme,
    row_of: El,
    label: String,
    on_press: impl rune::IntoPressHandler<M>,
) -> El {
    kit::focusable(row_of, theme)
        .role("button")
        .label(label)
        .hover_fill(theme.fg.alpha(0.05))
        .on_press(on_press)
}

pub(super) fn meta(theme: &Theme, words: impl Into<String>, color: rune::Color) -> El {
    text(words.into())
        .font(theme.text(size::TINY, 400.0))
        .font_features([(*b"tnum", 1)])
        .color(color)
        .truncate()
        .min_w(0.0)
}

/// Who a session is managed by.
enum Owner<'a> {
    Bot(&'a Bot),
    Session(String),
}

fn owner<'a>(s: &'a State, session_id: &str) -> Option<Owner<'a>> {
    let id = s
        .overview
        .store
        .session(session_id)?
        .owner_session_id
        .as_deref()?;
    if let Some(bot) = s.bots.iter().find(|b| b.session_id == id) {
        return Some(Owner::Bot(bot));
    }
    // An owner that was deleted: no row that opens nothing.
    s.overview
        .store
        .session(id)
        .map(|x| Owner::Session(x.label()))
}

/// The bot's large card: "Managed by … / Back to bot".
fn owner_card(theme: &Theme, bot: &Bot) -> El {
    let picture = avatar::tile(
        sidebar::face(bot),
        72.0,
        (1.0, theme.border.alpha(0.6)),
        theme,
    );
    let back = row()
        .h(28.0)
        .px(space::M)
        .gap(6.0)
        .center_y()
        .radius(radius::M)
        .fill(theme.accent)
        .child(icons::view(
            &icons::BACK,
            12.0,
            rune::Color::srgb_u8(255, 255, 255),
        ))
        .child(
            text("Back to bot")
                .font(theme.text(size::TINY, 600.0))
                .color(rune::Color::srgb_u8(255, 255, 255)),
        );
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::S)
        .items_start()
        .child(
            col()
                .w_full()
                .min_w(0.0)
                .child(
                    text("MANAGED BY")
                        .font(theme.text(size::MICRO, 500.0))
                        .color(theme.muted),
                )
                .child(
                    text(bot.name.clone())
                        .font(theme.text(size::UI, 600.0))
                        .color(theme.fg)
                        .truncate()
                        .w_full()
                        .min_w(0.0),
                ),
        )
        .child(back);
    let card = row()
        .key("session-card-owner")
        .w_full()
        .padding(10.0)
        .gap(space::M)
        .center_y()
        .radius(radius::L)
        .fill(theme.fg.alpha(0.035))
        .border(1.0, theme.fg.alpha(0.08))
        .child(picture)
        .child(words);
    pressable(
        theme,
        card,
        format!("Back to {}", bot.name),
        State::back_to_owner,
    )
}

/// The context meter: a small gauge, the percent in the level's colour and the tokens.
fn context(s: &State, theme: &Theme, session_id: &str) -> El {
    let view = telemetry::data(s, session_id).view;
    let color = telemetry::level_color(theme, view.level, theme.muted);
    let mut words = Vec::new();
    match view.percent_label() {
        Some(percent) => {
            let fill = telemetry::level_color(theme, view.level, theme.accent);
            words.push(
                row()
                    .key("session-card-gauge")
                    .size(40.0, 4.0)
                    .shrink_by(0.0)
                    .radius(2.0)
                    .fill(theme.fg.alpha(0.1))
                    .child(
                        el().w((40.0 * view.ratio.clamp(0.06, 1.0)).round())
                            .h(4.0)
                            .radius(2.0)
                            .fill(fill),
                    ),
            );
            words.push(meta(theme, percent, color).shrink_by(0.0));
        }
        None if view.used.is_none() => {
            words.push(meta(theme, "not reported yet", theme.faint));
        }
        None => {}
    }
    if let Some(used) = view.used {
        words.push(meta(
            theme,
            format!("{} tokens", format_tokens(used)),
            theme.faint,
        ));
    }
    pressable(
        theme,
        line(
            theme,
            "session-card-context",
            &icons::GAUGE,
            "Context",
            words,
            None,
        ),
        "Context, tokens and compaction".to_owned(),
        State::toggle_telemetry,
    )
}

fn base_name(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|x| !x.is_empty())
        .unwrap_or(path)
}

/// The project folder, the server's name and its connection.
fn project(s: &State, theme: &Theme, session_id: &str) -> Option<El> {
    let session = s.overview.store.session(session_id)?;
    let path = s
        .sidebar
        .store
        .projects
        .iter()
        .find(|p| p.id == session.project_id)
        .map(|p| p.path.clone());
    let server = crate::model::server_rows::server_rows(s)
        .into_iter()
        .find(|r| r.active)
        .map(|r| r.name)
        .unwrap_or_else(|| s.source_name.clone());
    if path.is_none() && server.is_empty() {
        return None;
    }
    let mut words = Vec::new();
    if !server.is_empty() {
        let dot = if s.lost {
            theme.danger
        } else if s.online {
            theme.success
        } else {
            theme.warn
        };
        words.push(super::dot(dot));
        words.push(meta(theme, server, theme.faint));
    }
    let label = path.as_deref().map_or("Project", base_name);
    let mut row_of = line(
        theme,
        "session-card-project",
        &icons::FOLDER,
        label,
        words,
        None,
    );
    if let Some(path) = path {
        row_of = row_of.help(path);
    }
    Some(row_of)
}

fn run_of(s: &State, theme: &Theme, session_id: &str) -> Option<El> {
    let id = s
        .overview
        .store
        .session(session_id)?
        .automation_id
        .as_deref()?;
    // A removed schedule has no page left to link to.
    let automation = s.automations.find(id)?;
    let name = automation.name.clone();
    let id = id.to_owned();
    let words = vec![meta(theme, name.clone(), theme.muted)];
    Some(pressable(
        theme,
        line(
            theme,
            "session-card-run-of",
            &icons::CALENDAR,
            "Run of",
            words,
            None,
        ),
        format!("Run of {name}"),
        move |s: &mut State| s.open_run_automation(&id),
    ))
}

/// The session's permission mode: non-bot sessions have no Bot Settings dialog, so the
/// overview card carries the same picker button and popover the composer used to.
fn permission_mode(s: &State, theme: &Theme, session_id: &str) -> Option<El> {
    let session = s.overview.store.session(session_id)?;
    if session.private {
        return None;
    }
    let info = s.session_permissions.get(session_id)?;
    if info.permission_modes.is_empty() {
        return None;
    }
    let disabled = s.session_permission_disabled(session_id);
    let button = super::super::permission_picker::button(
        theme,
        info.permission_mode,
        info.effective(),
        disabled,
        State::open_permission_picker,
    );
    Some(
        row()
            .key("session-card-permission")
            .w_full()
            .min_h(32.0)
            .px(10.0)
            .gap(10.0)
            .center_y()
            .child(button),
    )
}

/// The rows in the web's order.
pub(super) fn rows(s: &State, theme: &Theme, session_id: &str) -> Vec<El> {
    let mut out = Vec::new();
    let owner = owner(s, session_id);
    if let Some(Owner::Bot(bot)) = &owner {
        out.push(col().w_full().pb(6.0).child(owner_card(theme, bot)));
    }
    out.push(context(s, theme, session_id));
    out.extend(permission_mode(s, theme, session_id));
    out.extend(project(s, theme, session_id));
    out.extend(run_of(s, theme, session_id));
    if let Some(Owner::Session(title)) = owner {
        let words = vec![meta(theme, title.clone(), theme.muted)];
        out.push(pressable(
            theme,
            line(
                theme,
                "session-card-back",
                &icons::BACK,
                "Back to",
                words,
                None,
            ),
            format!("Back to {title}"),
            State::back_to_owner,
        ));
    }
    out
}

impl State {
    /// The "Run of" row.
    pub fn open_run_automation(&mut self, automation_id: &str) {
        self.open_automations_page();
        crate::ui::automations::actions::navigate(
            self,
            crate::ui::automations::AutomationRoute::Detail {
                id: automation_id.to_owned(),
            },
        );
    }
}
