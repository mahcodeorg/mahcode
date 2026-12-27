//! The clean-up and ask-other-bots lines reach every chat and Project Bot
//! exactly once, and no personal bot.

use mahcode_agent::system_prompts::{TEMP_FILES_NOTE, WORK_NOTES};
use serde_json::json;

use super::{ENGINES, send, world};
use crate::engine_first_message::with_identity_note;
use crate::engine_prompt::{bot_prompt_context, engine_identity_note_with_bot};
use crate::external_turn::identity_note_in_stdin;

const CLEAN_UP: &str = "Clean up when your work is done:";
const OTHER_BOTS: &str = "Other bots across mahcode can help:";

fn assert_once(text: &str, what: &str) {
    for line in [CLEAN_UP, OTHER_BOTS, "Temporary files:"] {
        assert_eq!(text.matches(line).count(), 1, "{what}: {line}\n{text}");
    }
    assert!(!text.contains("delete that folder"), "{what} says it twice: {text}");
}

fn assert_personal(text: &str, what: &str) {
    assert!(!text.contains(CLEAN_UP) && !text.contains(OTHER_BOTS), "{what}: {text}");
    assert!(text.contains(TEMP_FILES_NOTE), "{what}: {text}");
}

#[test]
fn the_lines_are_two() {
    let added: Vec<&str> = WORK_NOTES.lines().skip(1).collect();
    assert_eq!(added.len(), 2);
    assert!(added[0].starts_with(CLEAN_UP) && added[1].starts_with(OTHER_BOTS));
}

#[tokio::test]
async fn every_engine_and_api_model_gets_the_lines_once() {
    let world = world().await;
    let state = &world.harness.state;
    let folder = tempfile::TempDir::new().unwrap();
    let nova = send(
        state,
        "POST",
        "/api/personal-bots",
        json!({ "name": "Nova", "folder": folder.path() }),
    )
    .await;
    let personal = nova["session_id"].as_str().unwrap().parse().unwrap();

    for (engine, _) in ENGINES {
        for (session, is_personal) in
            [(world.plain_session, false), (world.bot_session, false), (personal, true)]
        {
            let bot = bot_prompt_context(state, session);
            let note = engine_identity_note_with_bot(engine, session, None, true, bot.as_ref());
            let mut texts = vec![note];
            if identity_note_in_stdin(engine) {
                texts.push(with_identity_note(state, session, engine, "hello", bot.as_ref()));
            }
            for text in texts {
                let what = format!("{engine:?} {session}");
                match is_personal {
                    true => assert_personal(&text, &what),
                    false => assert_once(&text, &what),
                }
            }
        }
    }

    for session in [world.plain_session, world.bot_session] {
        let request = world.api_request(session).await;
        assert_once(&request, "api model");
        // The tools the second line names are reachable.
        assert!(request.contains("\"name\":\"mcp__local-mahcode__send_message\""), "{request}");
        assert!(request.contains("\"name\":\"tool_search\""), "{request}");
        let index = request
            .lines()
            .find(|line| line.starts_with("mcp__local-mahcode__: "))
            .expect("mahcode's deferred tools are listed");
        assert!(index.contains(" list_bots,"), "{index}");
    }
    // Windows refuses a locked bot's turn, so no request is made there.
    if cfg!(unix) {
        assert_personal(&world.api_request(personal).await, "personal api model");
    }
}
