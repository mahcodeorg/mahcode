//! Live model switch quota refresh/watch and shared provider brand icons.

use std::sync::mpsc::{self, Receiver};

use mahcode_app::model::overview::api::Want;
use mahcode_app::model::overview::quota::Provider;
use mahcode_app::model::overview::types::BotDetails;
use mahcode_app::model::overview::worker::Command as OverviewCommand;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::types::{Bot, Model, Page};
use mahcode_app::ui::{self, Reply, Request, State, kit};
use rune::{App, AppSpec, Env, Runtime};

fn model(id: &str, name: &str) -> Model {
    Model {
        id: id.into(),
        name: name.into(),
        provider: id.split('/').next().unwrap_or_default().into(),
        ..Model::default()
    }
}

fn setup_state() -> (State, Receiver<Request>, Receiver<OverviewCommand>) {
    let (send, requests) = mpsc::channel();
    let (ov_send, ov_cmds) = mpsc::channel();
    let mut state = State::new("test".into(), send);
    state.overview.connect(ov_send);
    state.apply(Reply::Bots(Ok(vec![Bot {
        id: "b1".into(),
        session_id: "s1".into(),
        name: "Gardener".into(),
        status: "idle".into(),
        selected_model: Some("claude-code/sonnet".into()),
        details: BotDetails {
            context_enabled: true,
            ..BotDetails::default()
        },
        ..Bot::default()
    }])));
    state.apply(Reply::Models(Ok(vec![
        model("claude-code/sonnet", "Claude Sonnet"),
        model("claude-code/opus", "Claude Opus"),
        model("antigravity/gemini-neon", "Gemini Neon"),
        model("codex/gpt-5", "GPT-5"),
        model("openrouter/llama", "Llama"),
    ])));
    state.apply(Reply::Favorites(Ok(Vec::new())));
    state.live(Incoming::Up);
    state.select("b1");
    state.apply(Reply::Messages {
        session_id: "s1".into(),
        before: None,
        page: Ok(Page::default()),
    });
    requests.try_iter().for_each(drop);
    ov_cmds.try_iter().for_each(drop);
    (state, requests, ov_cmds)
}

#[test]
fn switching_model_fetches_new_quota_and_updates_watch_and_rollback_restores_it() {
    let (mut state, requests, ov_cmds) = setup_state();
    state.overview_shown("b1");
    let initial: Vec<OverviewCommand> = ov_cmds.try_iter().collect();
    assert!(initial.iter().any(|c| matches!(
        c,
        OverviewCommand::Fetch(Want::Quota {
            provider: Provider::Claude,
            force: false,
            ..
        })
    )));
    assert!(initial.iter().any(|c| matches!(
        c,
        OverviewCommand::Watch(list)
            if list.iter().any(|(w, _)| matches!(w, Want::Quota { provider: Provider::Claude, .. }))
                && list.iter().any(|(w, _)| matches!(w, Want::Context(id) if id == "b1"))
    )));

    // Same provider: no redundant quota fetch or watch resend.
    state.change_model("claude-code/opus".into());
    assert!(ov_cmds.try_iter().next().is_none());
    requests.try_iter().for_each(drop);

    // Claude -> Antigravity: fetches Antigravity quota and updates watch list while keeping Context.
    state.change_model("antigravity/gemini-neon".into());
    let prev = match requests.try_iter().next() {
        Some(Request::SetModel { previous, .. }) => previous,
        other => panic!("expected SetModel, got {other:?}"),
    };
    let switched: Vec<OverviewCommand> = ov_cmds.try_iter().collect();
    assert!(
        switched.iter().any(|c| matches!(
            c,
            OverviewCommand::Fetch(Want::Quota {
                provider: Provider::Antigravity,
                force: false,
                ..
            })
        )),
        "expected Fetch(Want::Quota(Antigravity)), got {switched:?}"
    );
    let watch = switched
        .iter()
        .find_map(|c| match c {
            OverviewCommand::Watch(list) => Some(list),
            _ => None,
        })
        .expect("expected Watch command on model switch");
    assert!(watch.iter().any(|(w, _)| matches!(
        w,
        Want::Quota {
            provider: Provider::Antigravity,
            ..
        }
    )));
    assert!(
        !watch.iter().any(|(w, _)| matches!(
            w,
            Want::Quota {
                provider: Provider::Claude,
                ..
            }
        )),
        "old provider quota watch should be replaced"
    );
    assert!(
        watch
            .iter()
            .any(|(w, _)| matches!(w, Want::Context(id) if id == "b1")),
        "existing context watch must stay intact"
    );

    // Failed SetModel rollback: restores Claude quota fetch and watch.
    state.apply(Reply::ModelSet {
        session_id: "s1".into(),
        model: "antigravity/gemini-neon".into(),
        previous: prev,
        strategy: None,
        result: Err("boom".into()),
    });
    let rolled_back: Vec<OverviewCommand> = ov_cmds.try_iter().collect();
    assert!(
        rolled_back.iter().any(|c| matches!(
            c,
            OverviewCommand::Fetch(Want::Quota {
                provider: Provider::Claude,
                force: false,
                ..
            })
        )),
        "expected rollback Fetch(Want::Quota(Claude)), got {rolled_back:?}"
    );
    let watch = rolled_back
        .iter()
        .find_map(|c| match c {
            OverviewCommand::Watch(list) => Some(list),
            _ => None,
        })
        .expect("expected Watch command on rollback");
    assert!(watch.iter().any(|(w, _)| matches!(
        w,
        Want::Quota {
            provider: Provider::Claude,
            ..
        }
    )));
    assert!(
        watch
            .iter()
            .any(|(w, _)| matches!(w, Want::Context(id) if id == "b1")),
        "existing context watch must stay intact after rollback"
    );

    // Switching to a model with no quota drops the quota watch without fetching quota.
    state.change_model("openrouter/llama".into());
    let to_native: Vec<OverviewCommand> = ov_cmds.try_iter().collect();
    assert!(
        !to_native
            .iter()
            .any(|c| matches!(c, OverviewCommand::Fetch(Want::Quota { .. })))
    );
    let watch = to_native
        .iter()
        .find_map(|c| match c {
            OverviewCommand::Watch(list) => Some(list),
            _ => None,
        })
        .expect("expected Watch command when dropping quota");
    assert!(
        !watch.iter().any(|(w, _)| matches!(w, Want::Quota { .. })),
        "quota watch should be removed for non-quota models"
    );
    assert!(
        watch
            .iter()
            .any(|(w, _)| matches!(w, Want::Context(id) if id == "b1"))
    );
}

#[test]
fn engine_key_maps_aliases_and_excludes_native_models() {
    assert_eq!(kit::engine_key("claude-code/sonnet"), Some("claude-code"));
    assert_eq!(kit::engine_key("claude-cli/sonnet"), Some("claude-code"));
    assert_eq!(kit::engine_key("claude"), Some("claude-code"));
    assert_eq!(
        kit::engine_key("antigravity/gemini-neon"),
        Some("antigravity")
    );
    assert_eq!(kit::engine_key("agy/gemini-neon"), Some("antigravity"));
    assert_eq!(kit::engine_key("codex/gpt-5"), Some("codex"));
    assert_eq!(kit::engine_key("codex-cli/gpt-5"), Some("codex"));
    assert_eq!(kit::engine_key("openrouter/llama"), None);
    assert_eq!(kit::engine_key("opencode-go"), None);
}

fn runtime_with_state() -> Runtime<State> {
    let (state, _, _) = setup_state();
    let spec = AppSpec::without_init("test", (1200.0, 800.0), ui::view);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((1200.0, 800.0), Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn provider_row_sublabels(nodes: &[serde_json::Value], provider: &str) -> Vec<String> {
    let suffix = format!("/provider:{provider}");
    let row = nodes
        .iter()
        .find(|n| {
            n.get("p")
                .and_then(|v| v.as_str())
                .is_some_and(|p| p.ends_with(&suffix))
        })
        .unwrap_or_else(|| panic!("missing picker row for {provider}"));
    row.get("u")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("t").and_then(|v| v.as_str()).map(str::to_owned))
        .collect()
}

#[test]
fn composer_model_chip_shows_provider_icon_for_each_engine_and_native() {
    let mut rt = runtime_with_state();
    for (selected, expected_key) in [
        ("antigravity/gemini-neon", "model-icon-antigravity"),
        ("claude-code/sonnet", "model-icon-claude-code"),
        ("codex/gpt-5", "model-icon-codex"),
        ("openrouter/llama", "model-icon-native"),
    ] {
        rt.update(|state, _| {
            state.bots[0].selected_model = Some(selected.into());
        });
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(
            rt.presented(expected_key).is_some(),
            "expected icon {expected_key:?} for {selected}"
        );
    }
}

#[test]
fn model_picker_renders_brand_icons_instead_of_letter_badges() {
    let mut rt = runtime_with_state();
    rt.click("model");
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    let a11y = rt.a11y_json();
    let nodes: Vec<serde_json::Value> = serde_json::from_str(&a11y).expect("valid a11y array");

    let claude = provider_row_sublabels(&nodes, "claude-code");
    assert!(
        !claude.iter().any(|t| t == "C"),
        "claude-code should render its brand icon, not 'C': {claude:?}"
    );
    let agy = provider_row_sublabels(&nodes, "antigravity");
    assert!(
        !agy.iter().any(|t| t == "A"),
        "antigravity should render its brand icon, not 'A': {agy:?}"
    );
    let codex = provider_row_sublabels(&nodes, "codex");
    assert!(
        !codex.iter().any(|t| t == "C"),
        "codex should render its brand icon, not 'C': {codex:?}"
    );
    let openrouter = provider_row_sublabels(&nodes, "openrouter");
    assert!(
        openrouter.iter().any(|t| t == "O"),
        "other providers should keep their first-letter monogram 'O': {openrouter:?}"
    );
}
