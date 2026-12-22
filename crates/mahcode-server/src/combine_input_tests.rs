//! Deterministic tests for the combine input of a single session.

use chrono::Utc;
use mahcode_core::{Message, Session, SessionId, SessionStatus};
use uuid::Uuid;

use super::*;
use crate::db_bots::BotCheckpointRecord;
use crate::db_combine::{NewCombineJob, NewCombineJobItem};
use crate::reflection::digest::{DEFAULT_DIGEST_MAX_CHARS, build_session_digest};
use crate::{Database, ProjectRecord};

fn database() -> (Database, String) {
    let db = Database::open_in_memory().expect("open db");
    let project = ProjectRecord {
        id: "proj".into(),
        path: "/work/demo".into(),
        name: "demo".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).expect("insert project");
    (db, project.id)
}

fn session(db: &Database, project: &str) -> SessionId {
    let mut s = Session::new("coder", project, None);
    s.status = SessionStatus::Idle;
    s.title = Some("Source".into());
    db.insert_session(&s).expect("insert session");
    s.id
}

fn say(db: &Database, sid: SessionId, user: &str, assistant: &str) {
    db.insert_message(&Message::user(sid, user)).expect("user");
    db.insert_message(&Message::assistant(sid, assistant))
        .expect("assistant");
}

fn long_briefing() -> String {
    format!(
        "{}\nMARKER-AT-THE-END",
        "- durable fact line\n".repeat(1_200)
    )
}

#[test]
fn handoff_and_combine_briefings_are_kept_whole_and_later_turns_separated() {
    let (db, project) = database();
    let briefing = long_briefing();
    assert!(briefing.len() > 20_000);
    for seed in [
        "Combined Collective Knowledge briefing from 17 sessions:",
        "Session handoff from `abc`:",
    ] {
        let sid = session(&db, &project);
        say(&db, sid, seed, &briefing);
        let source = load_combine_source(&db, sid).expect("load");
        assert_eq!(source.briefing.len(), 1);
        assert!(source.briefing[0].contains("MARKER-AT-THE-END"));
        assert!(source.chunks.is_empty(), "nothing happened afterwards");

        say(&db, sid, "now add retries", "added retries in src/retry.rs");
        let source = load_combine_source(&db, sid).expect("load");
        assert!(source.briefing[0].contains("MARKER-AT-THE-END"));
        assert_eq!(source.chunks.len(), 1);
        assert!(source.chunks[0].contains("added retries"));
        assert!(!source.chunks[0].contains("durable fact line"));
    }
}

#[test]
fn combine_target_is_detected_without_the_seed_prefix() {
    let (db, project) = database();
    let sid = session(&db, &project);
    say(&db, sid, "reworded seed", "the old briefing");
    assert!(load_combine_source(&db, sid).unwrap().briefing.is_empty());

    db.create_combine_job(
        &NewCombineJob {
            id: "job".into(),
            project_id: project,
            workspace_id: None,
            title: None,
            model: None,
            delete_sources: true,
            save_memory: false,
        },
        &[NewCombineJobItem {
            session_id: SessionId::new(),
            position: 0,
            session_title: "x".into(),
            session_created_at: "2026-01-01".into(),
        }],
    )
    .expect("job");
    db.set_combine_job_target_session("job", &sid)
        .expect("target");

    let source = load_combine_source(&db, sid).expect("load");
    assert!(source.briefing[0].contains("the old briefing"));
}

fn bot_checkpoint(db: &Database, sid: SessionId, summary: &str, tail_start: &Message) {
    let divider = Message::system(sid, "[mahcode:bot-checkpoint] compacted");
    db.insert_message(&divider).expect("divider");
    db.insert_bot_checkpoint(&BotCheckpointRecord {
        id: Uuid::new_v4().to_string(),
        bot_id: None,
        session_id: sid,
        summary: summary.into(),
        tail_start_message_id: Some(tail_start.id.to_string()),
        divider_message_id: Some(divider.id.to_string()),
        compactor_model: "test/model".into(),
        context_tokens_before: None,
        pending_external_seed: false,
        created_at: Utc::now().timestamp_millis(),
    })
    .expect("checkpoint");
}

#[test]
fn compaction_checkpoints_replace_the_turns_they_cover() {
    let (db, project) = database();
    let sid = session(&db, &project);
    say(&db, sid, "old question", "old answer");
    let tail = Message::user(sid, "kept question");
    db.insert_message(&tail).expect("tail");
    db.insert_message(&Message::assistant(sid, "kept answer"))
        .expect("answer");
    bot_checkpoint(&db, sid, "CHECKPOINT sha 9fceb02a", &tail);

    let source = load_combine_source(&db, sid).expect("load");
    assert!(source.briefing[0].contains("CHECKPOINT sha 9fceb02a"));
    assert!(source.chunks[0].contains("kept answer"));
    assert!(!source.chunks[0].contains("old answer"));

    let native = session(&db, &project);
    say(&db, native, "old question", "old answer");
    db.insert_message(&Message::system(
        native,
        "<conversation-checkpoint>\nNATIVE CHECKPOINT\n</conversation-checkpoint>",
    ))
    .expect("checkpoint");
    say(&db, native, "after", "after answer");
    let source = load_combine_source(&db, native).expect("load");
    assert!(source.briefing[0].contains("NATIVE CHECKPOINT"));
    assert!(!source.chunks[0].contains("old answer"));
    assert!(source.chunks[0].contains("after answer"));
}

#[test]
fn a_checkpoint_without_its_divider_does_not_hide_an_inline_one() {
    let (db, project) = database();
    let sid = session(&db, &project);
    db.insert_message(&Message::system(
        sid,
        "<conversation-checkpoint>\nINLINE\n</conversation-checkpoint>",
    ))
    .expect("checkpoint");
    say(&db, sid, "after", "after answer");
    db.insert_bot_checkpoint(&BotCheckpointRecord {
        id: "stale".into(),
        bot_id: None,
        session_id: sid,
        summary: "STALE".into(),
        tail_start_message_id: None,
        divider_message_id: Some("gone".into()),
        compactor_model: "test/model".into(),
        context_tokens_before: None,
        pending_external_seed: false,
        created_at: 0,
    })
    .expect("stale checkpoint");

    let source = load_combine_source(&db, sid).expect("load");
    assert!(source.briefing[0].contains("INLINE"));
    assert!(source.chunks[0].contains("after answer"));
}

#[test]
fn long_messages_are_chunked_not_cut_and_secrets_redacted() {
    let (db, project) = database();
    let sid = session(&db, &project);
    let huge = format!(
        "{}TAIL-MARKER sk-abcdefghij0123456789",
        "word ".repeat(COMBINE_CHUNK_MAX_CHARS / 2)
    );
    say(&db, sid, "go", &huge);
    let source = load_combine_source(&db, sid).expect("load");
    assert!(source.chunks.len() > 1);
    assert!(
        source
            .chunks
            .iter()
            .all(|c| c.chars().count() <= COMBINE_CHUNK_MAX_CHARS)
    );
    let joined = source.chunks.concat();
    assert!(joined.matches("word ").count() >= COMBINE_CHUNK_MAX_CHARS / 2);
    assert!(joined.contains("TAIL-MARKER [REDACTED]"));
    assert!(!joined.contains("sk-abcdefghij"));
}

#[test]
fn memory_reflection_digest_still_truncates_assistant_messages() {
    let (db, project) = database();
    let sid = session(&db, &project);
    say(&db, sid, "hello", &"a".repeat(2_000));
    let digest = build_session_digest(&db, sid, DEFAULT_DIGEST_MAX_CHARS).expect("digest");
    assert_eq!(
        digest.text,
        format!(
            "Project: demo (/work/demo)\nSession Title: Source\n\nUSER: hello\n\nASSISTANT: {}...",
            "a".repeat(600)
        )
    );
}
