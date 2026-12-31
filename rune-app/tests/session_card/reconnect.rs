use super::*;
use mahcode_app::model::overview::api::{McpMode, Want};
use mahcode_app::model::overview::worker::Command;
use mahcode_app::model::socket::Incoming;

#[test]
fn reconnect_refreshes_open_session_card_and_never_treats_session_as_bot() {
    let mut h = Harness::new("card-reconnect", WIDE);
    // Give `plain` a model with a quota meter so we verify quota is re-read too.
    h.rt.update(|state, _| {
        let mut sessions = state
            .overview
            .store
            .sessions()
            .data
            .unwrap_or_default()
            .to_vec();
        if let Some(s) = sessions.iter_mut().find(|s| s.id == "plain") {
            s.selected_model = Some("claude-code/claude-sonnet-4-5".into());
        }
        state.overview.store.apply(
            &Want::Sessions,
            Ok(mahcode_app::model::overview::api::Data::Sessions(sessions)),
        );
    });
    h.open("plain");
    assert_eq!(
        h.rt.state.overview.watching_bot(),
        None,
        "watching a session must not report as watching_bot"
    );

    // Drain initial commands, then simulate socket reconnect.
    let _ = h.commands.try_iter().count();
    h.rt.update(|state, _| {
        state.live(Incoming::Down);
        state.live(Incoming::Up);
    });
    let fetched: Vec<Want> = h
        .commands
        .try_iter()
        .filter_map(|c| match c {
            Command::Fetch(w) => Some(w),
            _ => None,
        })
        .collect();
    assert!(
        fetched.contains(&Want::Models),
        "reconnect should re-read models: {fetched:?}"
    );
    assert!(
        fetched.contains(&Want::Sessions),
        "reconnect should re-read sessions: {fetched:?}"
    );
    assert!(
        fetched.contains(&Want::Mcp {
            session: "plain".into(),
            mode: McpMode::Cached,
        }),
        "reconnect should re-read MCP for the open session: {fetched:?}"
    );
    assert!(
        fetched
            .iter()
            .any(|w| matches!(w, Want::Quota { .. })),
        "reconnect should re-read quota for the open session's model: {fetched:?}"
    );
}
