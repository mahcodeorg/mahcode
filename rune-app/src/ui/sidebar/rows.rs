//! Mapping sidebar model types onto `ui::kit` rows.

use rune::{Color, El};

use super::super::State;
use super::super::kit::{self, BotNotice, BotRowData, GaugeTone, RingState, SessionRowData, Theme};
use super::face;
use crate::model::overview::types::Session;
use crate::model::sidebar::model_info::{
    GaugeLevel, ModelFamily, context_gauge, model_family, short_model_name,
};
use crate::model::sidebar::status::{
    BotStatusTone, SessionUiState, bot_counts_text, bot_role, bot_row_status, session_ui_state,
};
use crate::model::sidebar::time::format_ago;
use crate::model::sidebar::tree::WorkspaceNode;
use crate::model::types::Bot;

pub fn ring_state(state: SessionUiState) -> RingState {
    match state {
        SessionUiState::NeedsYou => RingState::NeedsYou,
        SessionUiState::Working => RingState::Working,
        SessionUiState::Failed => RingState::Failed,
        SessionUiState::DoneUnread => RingState::DoneUnread,
        SessionUiState::Done => RingState::Done,
        SessionUiState::Idle => RingState::Idle,
    }
}

pub fn gauge_tone(level: GaugeLevel) -> GaugeTone {
    match level {
        GaugeLevel::Ok => GaugeTone::Ok,
        GaugeLevel::Warn => GaugeTone::Warn,
        GaugeLevel::Danger => GaugeTone::Danger,
    }
}

pub fn family_slug(family: ModelFamily) -> &'static str {
    match family {
        ModelFamily::Claude => "claude",
        ModelFamily::Gemini => "gemini",
        ModelFamily::OpenAi => "openai",
        ModelFamily::DeepSeek => "deepseek",
        ModelFamily::Other => "other",
        ModelFamily::Neutral => "neutral",
    }
}

fn status_color(theme: &Theme, tone: BotStatusTone) -> Color {
    match tone {
        BotStatusTone::Accent | BotStatusTone::Compacted => theme.accent,
        BotStatusTone::Working => theme.working,
        BotStatusTone::Warn => theme.warn,
        BotStatusTone::Danger => theme.danger,
        BotStatusTone::Success => theme.success,
    }
}

pub fn bot_row_el(
    s: &State,
    bot: &Bot,
    session: Option<&Session>,
    running_managed_count: usize,
    now_ms: i64,
    theme: &Theme,
) -> El {
    let selected = s.selected.as_deref() == Some(bot.id.as_str()) && s.managed.is_none();
    let status = bot_row_status(bot, running_managed_count, false);
    let status_ref = status
        .as_ref()
        .map(|st| (st.label.as_str(), status_color(theme, st.tone)));
    let notice = if bot.compacting {
        BotNotice::None
    } else if bot.attention.is_some() || bot.details.access_waiting > 0 {
        BotNotice::Attention
    } else if bot.running() {
        BotNotice::Working
    } else if bot.details.quota_blocked.is_some() || bot.status == "faulted" {
        BotNotice::None
    } else if running_managed_count > 0 {
        BotNotice::Waiting
    } else if bot.unread {
        BotNotice::Unread
    } else if bot.details.compacted_since_read {
        BotNotice::Compacted
    } else {
        BotNotice::None
    };

    let role = bot_role(bot);
    let model_id = bot
        .details
        .selected_model
        .as_deref()
        .or_else(|| session.and_then(|x| x.selected_model.as_deref()));
    let short_model = short_model_name(model_id);
    let family = family_slug(model_family(model_id));
    let model_ref = short_model.as_deref().map(|m| (m, family));

    let ctx_tokens = bot
        .details
        .context_tokens
        .or_else(|| session.and_then(|x| x.context_tokens));
    let ctx_window = session
        .and_then(|x| x.context_window)
        .or(bot.details.auto_compact_tokens);
    let gauge = context_gauge(ctx_tokens, ctx_window);

    let counts = bot_counts_text(
        bot.details.managed_session_count,
        bot.details.schedule_count,
    );
    let last_at =
        session.and_then(|x| x.last_message_at.as_deref().or(Some(x.updated_at.as_str())));
    let ago = format_ago(last_at, now_ms);

    let bot_id = bot.id.clone();
    kit::bot_row(
        theme,
        &format!("bot-{}", bot.id),
        BotRowData {
            face: face(bot),
            name: &bot.name,
            status: status_ref,
            role: role.as_deref(),
            gauge_ratio: gauge.ratio,
            gauge_label: &gauge.percent_label,
            gauge_tone: gauge_tone(gauge.level),
            model: model_ref,
            counts: &counts,
            ago: &ago,
            notice,
            selected,
        },
        move |state: &mut State| state.select(&bot_id),
    )
}

pub fn session_row_el(s: &State, session: &Session, now_ms: i64, theme: &Theme) -> El {
    let selected = s.managed.as_deref() == Some(session.id.as_str());
    let has_turns = session.message_count > 0 || session.last_message_at.is_some();
    let state = session_ui_state(session, has_turns);
    let title = session.label();
    let gauge = context_gauge(session.context_tokens, session.context_window);
    let last_at = session
        .last_message_at
        .as_deref()
        .or(Some(session.updated_at.as_str()));
    let ago = format_ago(last_at, now_ms);
    let session_id = session.id.clone();

    kit::session_row(
        theme,
        &format!("sess-{}", session.id),
        SessionRowData {
            title: &title,
            state: ring_state(state),
            subtitle: Some(&gauge.percent_label),
            ago: &ago,
            selected,
        },
        move |st: &mut State| st.open_session(&session_id),
    )
}

pub fn worktree_row_el(s: &State, node: &WorkspaceNode, theme: &Theme) -> El {
    let branch = node
        .workspace
        .git
        .as_ref()
        .and_then(|g| g.branch.as_deref());
    let first_session = node.sessions.first().map(|x| x.id.clone());
    let selected = first_session
        .as_deref()
        .is_some_and(|id| s.managed.as_deref() == Some(id));
    let on_press = first_session.map(|id| move |st: &mut State| st.open_session(&id));

    kit::worktree_row(
        theme,
        &format!("wt-{}", node.workspace.id),
        &node.label,
        branch,
        ring_state(node.state),
        selected,
        on_press,
    )
}
