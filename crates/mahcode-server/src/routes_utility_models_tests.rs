//! Saving the two utility models and the defaults for new bots.

use axum::Json;
use axum::extract::State;

use super::{UtilityModelsPatch, default_section, put_utility_models};
use crate::bot_context_test_support::{Fixture, PROJECT, fixture};
use crate::db_utility::Section;
use crate::personal::BotKind;
use crate::routes::ConfiguredModel;
use crate::routes_bots::{CreateBotRequest, create_bot_in};

const FREE: &str = "kilo/nvidia/some-model:free";

fn with_free() -> Fixture {
    let mut fx = fixture();
    fx.state.models.insert(
        FREE.into(),
        ConfiguredModel {
            name: None,
            context_window_tokens: None,
            vision: None,
        },
    );
    fx
}

async fn put(fx: &Fixture, body: &str) -> Result<super::UtilityModels, String> {
    let patch: UtilityModelsPatch = serde_json::from_str(body).unwrap();
    put_utility_models(State(fx.state.clone()), Json(patch))
        .await
        .map(|Json(view)| view)
        .map_err(|err| err.to_string())
}

#[tokio::test]
async fn fields_are_saved_and_cleared_one_at_a_time() {
    let fx = with_free();
    let saved = put(&fx, r#"{"general":"mock/model","private":"mock/model"}"#)
        .await
        .unwrap();
    assert_eq!(saved.general.as_deref(), Some("mock/model"));
    assert_eq!(saved.private.as_deref(), Some("mock/model"));
    let saved = put(&fx, r#"{"private":null}"#).await.unwrap();
    assert_eq!(saved.general.as_deref(), Some("mock/model"));
    assert_eq!(saved.private, None);
    assert_eq!(saved.new_project_bots, Section::General);
}

#[tokio::test]
async fn a_recording_model_is_refused_for_private_and_nothing_is_saved() {
    let fx = with_free();
    let refused = put(
        &fx,
        &format!(r#"{{"general":"mock/model","private":"{FREE}"}}"#),
    )
    .await
    .unwrap_err();
    assert!(refused.contains("can't be the Private utility model"), "{refused}");
    assert_eq!(crate::utility_choice::setting(&fx.state), None);
    let saved = put(&fx, &format!(r#"{{"general":"{FREE}"}}"#)).await.unwrap();
    assert_eq!(saved.general.as_deref(), Some(FREE));
}

fn new_bot(fx: &Fixture, name: &str, utility: Option<Section>) -> Section {
    let project = fx.state.db.get_project_by_id(PROJECT).unwrap().unwrap();
    let request: CreateBotRequest = serde_json::from_value(serde_json::json!({
        "name": name,
        "utility": utility,
    }))
    .unwrap();
    let response = create_bot_in(&fx.state, &project, request, None);
    assert_eq!(response.status(), axum::http::StatusCode::CREATED);
    let bots = fx.state.db.list_bots(Some(PROJECT)).unwrap();
    let bot = bots.iter().find(|b| b.name == name).unwrap();
    fx.state.db.bot_section(&bot.id).unwrap()
}

#[tokio::test]
async fn defaults_apply_to_bots_created_later_only() {
    let fx = fixture();
    assert_eq!(new_bot(&fx, "early", None), Section::General);
    put(&fx, r#"{"new_project_bots":"private"}"#).await.unwrap();
    assert_eq!(default_section(&fx.state, BotKind::Personal), Section::General);
    assert_eq!(new_bot(&fx, "later", None), Section::Private);
    assert_eq!(new_bot(&fx, "asked", Some(Section::General)), Section::General);
    let bots = fx.state.db.list_bots(Some(PROJECT)).unwrap();
    let early = bots.iter().find(|b| b.name == "early").unwrap();
    assert_eq!(fx.state.db.bot_section(&early.id).unwrap(), Section::General);
}
