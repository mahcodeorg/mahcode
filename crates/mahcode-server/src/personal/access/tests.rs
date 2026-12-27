//! Folder access: asking, answering, and each layer of the lock holding what
//! was given. Commands run the real bubblewrap; all folders are made here.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use mahcode_core::tool::{AsyncTool, ToolContext, ToolError, ToolRegistry};
use mahcode_core::{MessageId, PermissionMode, Session, SessionId};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::AppState;
use crate::personal::lock::{git, landlock, mcp, sandbox};
use crate::personal::routes_tests::{fixture, personal_bot, send};
use crate::personal::turn_limit::TurnLimit;
use crate::personal::{BotPermissions, policy_for, prompt};

use super::requests::{self, Answer, Refused};
use super::store::Status;
use super::{deliver, folders, tool};

struct Bot {
    state: AppState,
    router: Router,
    _data: TempDir,
    /// Folders the bot does not start with.
    outside: TempDir,
    session: SessionId,
    id: String,
    folder: PathBuf,
}

async fn bot_with(permissions: Value) -> Bot {
    let (state, router, data) = fixture();
    let outside = TempDir::new().unwrap();
    let folder = data.path().join("home");
    std::fs::create_dir(&folder).unwrap();
    let folder = folder.canonicalize().unwrap();
    let bot = personal_bot(&router, &folder, json!({ "permissions": permissions })).await;
    let session = bot["session_id"].as_str().unwrap().parse().unwrap();
    let id = bot["id"].as_str().unwrap().to_string();
    Bot {
        state,
        router,
        _data: data,
        outside,
        session,
        id,
        folder,
    }
}

async fn bot() -> Bot {
    bot_with(json!({ "files": true, "commands": true })).await
}

impl Bot {
    /// A folder outside, holding `note.txt`.
    fn other(&self, name: &str) -> PathBuf {
        let path = self.outside.path().join(name);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("note.txt"), "outside note").unwrap();
        path.canonicalize().unwrap()
    }

    fn tools(&self, session: SessionId) -> ToolRegistry {
        let policy = policy_for(&self.state.db, session).unwrap();
        let mut tools = mcp::registry(&self.state, &policy);
        tool::register(&mut tools, &self.state, Some(session));
        tools
    }

    async fn run_in(
        &self,
        session: SessionId,
        name: &str,
        args: Value,
    ) -> Result<String, ToolError> {
        let mut ctx = ToolContext::new(session, MessageId::new(), self.folder.clone());
        ctx.permission_mode = PermissionMode::FullAccess;
        ctx.process_host = Some(Arc::new(self.state.processes.clone()));
        let tools = self.tools(session);
        let tool = tools.get(name).unwrap_or_else(|| panic!("no tool {name}"));
        let result = tool.execute(&ctx, "call", args).await?;
        match result.is_error {
            true => Err(ToolError::ExecutionFailed(result.output)),
            false => Ok(result.output),
        }
    }

    async fn run(&self, name: &str, args: Value) -> Result<String, ToolError> {
        self.run_in(self.session, name, args).await
    }

    async fn ask(&self, path: &Path, access: &str) -> Result<String, ToolError> {
        let args = json!({ "path": path, "access": access, "reason": "to help" });
        self.run(tool::NAME, args).await
    }

    fn pending(&self) -> Vec<super::store::Request> {
        let all = self.state.db.access_requests(&self.id, 50).unwrap();
        all.into_iter()
            .filter(|r| r.status == Status::Pending)
            .collect()
    }

    async fn give(&self, path: &Path, access: &str, answer: Answer) {
        self.ask(path, access).await.unwrap();
        let id = self.pending().pop().unwrap().id;
        requests::decide(&self.state, &id, answer).unwrap();
    }

    fn shift_back(&self, column: &str, seconds: i64) {
        let sql = format!("UPDATE bot_access_requests SET {column} = {column} - ?1");
        self.state.db.lock().execute(&sql, [seconds]).unwrap();
    }

    async fn api(&self, method: Method, rest: &str, body: Option<Value>) -> (StatusCode, Value) {
        let uri = format!("/api/bots/{}/access{rest}", self.id);
        send(&self.router, method, &uri, body).await
    }
}

fn failure(result: Result<String, ToolError>) -> String {
    result.expect_err("refused").to_string()
}

#[tokio::test]
async fn only_a_locked_bots_own_chat_is_offered_the_tool() {
    let bot = bot().await;
    assert!(bot.tools(bot.session).get(tool::NAME).is_some());
    let listed = mcp::schemas(&bot.state, Some(bot.session));
    assert!(listed.iter().any(|t| t["name"] == tool::NAME));
    // Antigravity is told the tool's arguments in words.
    let engine = crate::dispatch_external::ExternalEngineKind::Antigravity;
    let note = crate::personal::engine_home::tool_note(engine, &listed, false).unwrap();
    assert!(note.contains("- request_access("), "{note}");

    // A session it started.
    let project = bot.state.db.get_bot(&bot.id).unwrap().unwrap().project_id;
    let child = bot
        .state
        .db
        .insert_session(&Session::new("Code", &project, None))
        .unwrap();
    bot.state.db.restrict_session(&child, &bot.id).unwrap();
    assert!(bot.tools(child).get(tool::NAME).is_none());

    // A turn that answers another bot.
    let message = MessageId::new();
    let cap = BotPermissions::new_bot();
    bot.state
        .db
        .limit_message(message, &TurnLimit { cap, hops: 1 })
        .unwrap();
    bot.state
        .db
        .begin_turn(&bot.session, &[("hello".into(), Some(message))])
        .unwrap();
    assert!(bot.tools(bot.session).get(tool::NAME).is_none());

    let open = bot_with(json!({ "files": true, "files_elsewhere": true })).await;
    assert!(mcp::schemas(&open.state, Some(open.session)).is_empty());
    let mut tools = ToolRegistry::new();
    tool::register(&mut tools, &open.state, Some(open.session));
    assert!(tools.get(tool::NAME).is_none());
}

#[tokio::test]
async fn a_refusal_points_at_the_tool_and_creates_nothing() {
    let bot = bot().await;
    let docs = bot.other("docs");
    let why = failure(
        bot.run("read", json!({ "path": docs.join("note.txt") }))
            .await,
    );
    assert!(why.contains("outside this bot's folder"), "{why}");
    assert!(why.contains(tool::NAME), "{why}");
    assert!(bot.pending().is_empty());
}

#[tokio::test]
async fn a_file_means_its_folder_and_allowing_opens_every_file_tool() {
    let bot = bot().await;
    let docs = bot.other("docs");
    let said = bot.ask(&docs.join("note.txt"), "write").await.unwrap();
    assert!(said.contains("Asked"), "{said}");
    let request = bot.pending().remove(0);
    assert_eq!(request.path, docs.to_str().unwrap());
    // Nothing opens until the owner answers.
    failure(
        bot.run("read", json!({ "path": docs.join("note.txt") }))
            .await,
    );

    let done = requests::decide(&bot.state, &request.id, Answer::Allow).unwrap();
    assert_eq!(done.status, Status::Allowed);
    let read = bot
        .run("read", json!({ "path": docs.join("note.txt") }))
        .await
        .unwrap();
    assert!(read.contains("outside note"), "{read}");
    let new = docs.join("sub/new.txt");
    bot.run("write", json!({ "path": new, "content": "hi" }))
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&new).unwrap(), "hi");
    bot.run(
        "edit",
        json!({ "path": new, "old_string": "hi", "new_string": "yo" }),
    )
    .await
    .unwrap();
    let shown_note = {
        let note = mahcode_core::platform::strip_verbatim_prefix(docs.join("note.txt"));
        if cfg!(windows) {
            note.to_string_lossy().replace('\\', "/")
        } else {
            note.to_string_lossy().into_owned()
        }
    };
    let found = bot
        .run("glob", json!({ "pattern": "**/*.txt", "path": docs }))
        .await
        .unwrap();
    assert!(found.contains(&shown_note), "{found}");
    let hit = bot
        .run("grep", json!({ "pattern": "outside", "path": docs }))
        .await
        .unwrap();
    assert!(hit.contains(&shown_note), "{hit}");
    // Its own folder works as before, and nothing else opened.
    bot.run("write", json!({ "path": "own.txt", "content": "mine" }))
        .await
        .unwrap();
    let secret = bot.other("secret");
    failure(
        bot.run("read", json!({ "path": secret.join("note.txt") }))
            .await,
    );
    // It applies to a session the bot started, too.
    let project = bot.state.db.get_bot(&bot.id).unwrap().unwrap().project_id;
    let child = bot
        .state
        .db
        .insert_session(&Session::new("Code", &project, None))
        .unwrap();
    bot.state.db.restrict_session(&child, &bot.id).unwrap();
    let args = json!({ "path": docs.join("note.txt") });
    bot.run_in(child, "read", args).await.unwrap();
}

#[tokio::test]
async fn read_only_holds_in_the_path_check_the_kernel_and_commands() {
    let bot = bot().await;
    let docs = bot.other("docs");
    bot.give(&docs, "write", Answer::ReadOnly).await;
    assert!(!bot.state.db.bot_folders(&bot.id).unwrap()[0].write);
    let note = docs.join("note.txt");
    bot.run("read", json!({ "path": note })).await.unwrap();
    for (name, args) in [
        ("write", json!({ "path": note, "content": "x" })),
        (
            "edit",
            json!({ "path": note, "old_string": "outside", "new_string": "x" }),
        ),
        (
            "patch",
            json!({ "path": note, "patch": "@@ -1 +1 @@\n-outside note\n+x\n" }),
        ),
        (
            "write",
            json!({ "path": docs.join("new.txt"), "content": "x" }),
        ),
    ] {
        let why = failure(bot.run(name, args).await);
        assert!(why.contains("may only read"), "{name}: {why}");
    }
    // The kernel alone, without the path check.
    if landlock::supported() {
        let write: Arc<dyn AsyncTool> = Arc::new(mahcode_tools::write::WriteTool);
        let ctx = ToolContext::new(bot.session, MessageId::new(), docs.clone())
            .with_permission_mode(PermissionMode::FullAccess);
        let rules = vec![(bot.folder.clone(), true), (docs.clone(), false)];
        let args = json!({ "path": note, "content": "x" });
        let tried = landlock::execute(rules, write, ctx, "c".into(), args).await;
        assert!(tried.is_err() || tried.unwrap().is_error);
    }
    if sandbox::unavailable().is_none() {
        let note = note.display();
        let out = bot
            .run(
                "shell",
                json!({ "command": format!("cat {note}; echo x > {note}; rm {note}; echo done") }),
            )
            .await
            .unwrap();
        assert!(
            out.contains("outside note") && out.contains("Read-only"),
            "{out}"
        );
    }
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "outside note");
}

#[tokio::test]
async fn commands_can_change_a_shared_folder_but_not_what_the_owner_runs() {
    if sandbox::unavailable().is_some() {
        return;
    }
    let bot = bot().await;
    let app = bot.other("app");
    std::fs::create_dir_all(app.join(".git")).unwrap();
    std::fs::write(app.join(".git/config"), "safe").unwrap();
    std::fs::write(app.join("AGENTS.md"), "rules").unwrap();
    bot.give(&app, "write", Answer::Allow).await;
    let dir = app.display();
    let command = format!(
        "cd {dir}; echo ok > made.txt; echo bad > .git/config; echo bad > AGENTS.md; mv .git g; echo done"
    );
    bot.run("shell", json!({ "command": command }))
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(app.join("made.txt")).unwrap(),
        "ok\n"
    );
    assert_eq!(
        std::fs::read_to_string(app.join(".git/config")).unwrap(),
        "safe"
    );
    assert_eq!(
        std::fs::read_to_string(app.join("AGENTS.md")).unwrap(),
        "rules"
    );
    for path in [".git/config", "AGENTS.md", ".mcp.json", "sub/.env"] {
        let why = failure(
            bot.run("write", json!({ "path": app.join(path), "content": "x" }))
                .await,
        );
        assert!(
            why.contains("can't be changed") || why.contains("protected"),
            "{path}: {why}"
        );
    }
}

#[tokio::test]
async fn git_is_not_run_in_a_repository_the_bot_may_have_made() {
    let bot = bot().await;
    let projects = bot.other("projects");
    std::fs::create_dir_all(projects.join("app/.git")).unwrap();
    bot.give(&projects, "write", Answer::Allow).await;
    assert!(!git::holds(&projects.join("app")));
    std::fs::create_dir_all(projects.join("planted/.git")).unwrap();
    assert!(git::holds(&projects.join("planted")));
    // A bare repository needs no `.git`.
    std::fs::create_dir_all(projects.join("bare/objects")).unwrap();
    std::fs::write(projects.join("bare/HEAD"), "ref: x").unwrap();
    assert!(git::holds(&projects.join("bare")));
    // The old one replaced by another.
    std::fs::rename(projects.join("app"), projects.join("old")).unwrap();
    std::fs::create_dir_all(projects.join("app/.git")).unwrap();
    assert!(git::holds(&projects.join("app")));
    // Removing the folder does not bring the planted ones back.
    let id = bot.state.db.bot_folders(&bot.id).unwrap()[0].id.clone();
    folders::remove(&bot.state, &bot.id, &id).unwrap();
    assert!(git::holds(&projects.join("planted")));
}

#[cfg(unix)]
#[tokio::test]
async fn a_folder_that_leads_elsewhere_gives_nothing_until_shared_again() {
    let bot = bot().await;
    let docs = bot.other("docs");
    let secret = bot.other("secret");
    std::fs::write(secret.join("note.txt"), "SECRET").unwrap();
    bot.give(&docs, "read", Answer::Allow).await;
    let moved = bot.outside.path().join("moved");
    std::fs::rename(&docs, &moved).unwrap();
    std::os::unix::fs::symlink(&secret, &docs).unwrap();
    for path in [docs.join("note.txt"), secret.join("note.txt")] {
        failure(bot.run("read", json!({ "path": path })).await);
    }
    assert!(folders::usable(&bot.state, &bot.id).is_empty());
    // Putting it back is not giving it again.
    std::fs::remove_file(&docs).unwrap();
    std::fs::rename(&moved, &docs).unwrap();
    failure(
        bot.run("read", json!({ "path": docs.join("note.txt") }))
            .await,
    );
    bot.give(&docs, "read", Answer::Allow).await;
    bot.run("read", json!({ "path": docs.join("note.txt") }))
        .await
        .unwrap();
    // A link inside a shared folder leads nowhere new.
    std::os::unix::fs::symlink(secret.join("note.txt"), docs.join("peek")).unwrap();
    failure(bot.run("read", json!({ "path": docs.join("peek") })).await);
}

#[tokio::test]
async fn protected_folders_can_neither_be_asked_for_nor_added() {
    let bot = bot().await;
    let kid = bot.other("kid");
    personal_bot(&bot.router, &kid, json!({ "name": "Other" })).await;
    let mine = bot.folder.join("sub");
    std::fs::create_dir(&mine).unwrap();
    let mut never: Vec<PathBuf> = ["/", "/usr", "/etc", "/var", "/tmp", "/run"]
        .map(PathBuf::from)
        .into();
    never.push(mine);
    never.push(kid.clone());
    never.push(bot.outside.path().to_path_buf()); // holds another bot's folder
    never.push(bot.folder.parent().unwrap().to_path_buf()); // mahcode's data
    if let Some(home) = std::env::var_os("HOME") {
        never.push(PathBuf::from(&home));
        never.push(PathBuf::from(&home).parent().unwrap().to_path_buf());
    }
    for path in never.iter().filter(|p| p.exists()) {
        failure(bot.ask(path, "read").await);
        let (status, body) = bot
            .api(Method::POST, "/folders", Some(json!({ "path": path })))
            .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}: {body}",
            path.display()
        );
    }
    assert!(bot.pending().is_empty());
    assert!(bot.state.db.bot_folders(&bot.id).unwrap().is_empty());
}

#[tokio::test]
async fn asking_is_limited_and_a_no_lasts_a_day() {
    let bot = bot().await;
    let [a, b, c, d] = ["a", "b", "c", "d"].map(|n| bot.other(n));
    bot.ask(&a, "read").await.unwrap();
    assert!(failure(bot.ask(&a, "write").await).contains("already asked"));
    bot.ask(&b, "read").await.unwrap();
    bot.ask(&c, "read").await.unwrap();
    assert!(failure(bot.ask(&d, "read").await).contains("3 requests"));

    let first = bot
        .pending()
        .into_iter()
        .find(|r| r.path == a.to_str().unwrap())
        .unwrap();
    requests::decide(&bot.state, &first.id, Answer::Deny).unwrap();
    assert!(failure(bot.ask(&a, "read").await).contains("said no"));
    bot.shift_back("decided_at", requests::DENIED_FOR_SECS + 1);
    bot.ask(&a, "read").await.unwrap();
}

#[tokio::test]
async fn an_answer_counts_once_and_old_requests_expire() {
    let bot = bot().await;
    let docs = bot.other("docs");
    bot.ask(&docs, "write").await.unwrap();
    let old = bot.pending().remove(0);
    requests::decide(&bot.state, &old.id, Answer::Deny).unwrap();
    for answer in [Answer::Allow, Answer::ReadOnly, Answer::Deny] {
        let again = requests::decide(&bot.state, &old.id, answer);
        assert_eq!(again, Err(Refused::Closed(Status::Denied)));
    }
    assert!(bot.state.db.bot_folders(&bot.id).unwrap().is_empty());

    // The old answer does not reach the newer request.
    bot.shift_back("decided_at", requests::DENIED_FOR_SECS + 1);
    bot.ask(&docs, "write").await.unwrap();
    assert!(requests::decide(&bot.state, &old.id, Answer::Allow).is_err());
    let new = bot.pending().remove(0);
    bot.shift_back("created_at", requests::EXPIRES_SECS + 1);
    let late = requests::decide(&bot.state, &new.id, Answer::Allow);
    assert_eq!(late, Err(Refused::Closed(Status::Expired)));
    assert!(bot.state.db.bot_folders(&bot.id).unwrap().is_empty());

    // The worker expires without being asked.
    bot.ask(&docs, "read").await.unwrap();
    bot.shift_back("created_at", requests::EXPIRES_SECS + 1);
    deliver::pass(&bot.state);
    assert!(bot.pending().is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn a_folder_that_changed_before_the_answer_is_not_given() {
    let bot = bot().await;
    let docs = bot.other("docs");
    let secret = bot.other("secret");
    bot.ask(&docs, "write").await.unwrap();
    std::fs::remove_dir_all(&docs).unwrap();
    std::os::unix::fs::symlink(&secret, &docs).unwrap();
    let id = bot.pending().remove(0).id;
    assert_eq!(
        requests::decide(&bot.state, &id, Answer::Allow),
        Err(Refused::NotShareable)
    );
    assert!(bot.state.db.bot_folders(&bot.id).unwrap().is_empty());
    let request = bot.state.db.access_request(&id).unwrap().unwrap();
    assert_eq!(request.status, Status::Cancelled);
}

#[tokio::test]
async fn turns_for_another_bot_get_no_shared_folders() {
    let bot = bot().await;
    let docs = bot.other("docs");
    bot.give(&docs, "write", Answer::Allow).await;
    let message = MessageId::new();
    let cap = BotPermissions {
        files: true,
        commands: true,
        ..BotPermissions::new_bot()
    };
    bot.state
        .db
        .limit_message(message, &TurnLimit { cap, hops: 1 })
        .unwrap();
    bot.state
        .db
        .begin_turn(&bot.session, &[("hello".into(), Some(message))])
        .unwrap();
    failure(
        bot.run("read", json!({ "path": docs.join("note.txt") }))
            .await,
    );
}

#[tokio::test]
async fn the_owner_manages_the_list_and_overlaps_are_merged() {
    let bot = bot().await;
    let top = bot.other("top");
    let inner = bot.other("top/inner");
    let add = |path: &Path, write: bool| json!({ "path": path, "write": write });
    let (status, view) = bot
        .api(Method::POST, "/folders", Some(add(&inner, false)))
        .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["folders"][0]["available"], true);
    // A wider one for writing takes its place.
    let (_, view) = bot
        .api(Method::POST, "/folders", Some(add(&top, true)))
        .await;
    assert_eq!(view["folders"].as_array().unwrap().len(), 1, "{view}");
    let (status, body) = bot
        .api(Method::POST, "/folders", Some(add(&inner, false)))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    // The same folder again sets what it may do.
    let (_, view) = bot
        .api(Method::POST, "/folders", Some(add(&top, false)))
        .await;
    assert_eq!(view["folders"][0]["write"], false);
    let id = view["folders"][0]["id"].as_str().unwrap().to_string();
    let (status, view) = bot
        .api(Method::DELETE, &format!("/folders/{id}"), None)
        .await;
    assert_eq!(
        (status, view["folders"].clone()),
        (StatusCode::OK, json!([]))
    );
    failure(
        bot.run("read", json!({ "path": top.join("note.txt") }))
            .await,
    );

    // Adding by hand answers what was waiting for it.
    bot.ask(&inner, "read").await.unwrap();
    bot.api(Method::POST, "/folders", Some(add(&top, false)))
        .await;
    assert!(bot.pending().is_empty());
}

#[tokio::test]
async fn the_app_answers_and_a_private_chat_hides_the_reason() {
    let bot = bot().await;
    let docs = bot.other("docs");
    bot.ask(&docs, "write").await.unwrap();
    let (_, listed) = send(&bot.router, Method::GET, "/api/bots", None).await;
    assert_eq!(listed[0]["access_waiting"], 1);
    let (_, view) = bot.api(Method::GET, "", None).await;
    assert_eq!(view["requests"][0]["reason"], "to help");

    let record = bot.state.db.get_bot(&bot.id).unwrap().unwrap();
    bot.state.db.set_bot_private(&record, true).unwrap();
    let (_, view) = bot.api(Method::GET, "", None).await;
    assert_eq!(view["requests"][0]["reason"], "");
    assert_eq!(view["requests"][0]["path"], json!(docs));
    let id = view["requests"][0]["id"].as_str().unwrap().to_string();
    let answer = Some(json!({ "answer": "read_only" }));
    let (status, view) = bot
        .api(Method::POST, &format!("/requests/{id}"), answer.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["requests"][0]["status"], "read_only");
    assert_eq!(view["requests"][0]["reason"], "");
    let (status, _) = bot
        .api(Method::POST, &format!("/requests/{id}"), answer)
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn the_charter_names_the_shared_folders() {
    let bot = bot().await;
    let docs = bot.other("docs");
    bot.give(&docs, "read", Answer::Allow).await;
    let context = crate::engine_prompt::bot_prompt_context(&bot.state, bot.session).unwrap();
    let personal = context.personal.unwrap();
    let text = prompt::charter(&personal, &bot.id, "Kid", "", false, false, false);
    assert!(text.contains(tool::NAME), "{text}");
    assert!(
        text.contains(&format!("{} (read only)", docs.display())),
        "{text}"
    );
}

#[test]
fn the_notice_says_what_was_decided() {
    let request = super::store::Request {
        id: "r".into(),
        bot_id: "b".into(),
        path: "/x/docs".into(),
        write: true,
        reason: String::new(),
        status: Status::ReadOnly,
        created_at: 0,
        decided_at: None,
        notice_id: None,
        notice_due: true,
        follow_chat: None,
    };
    let text = deliver::notice(&request);
    assert!(
        text.contains("read the folder /x/docs, but not to change"),
        "{text}"
    );
}

// On Windows, `dispatch_turn_locked` refuses turns for locked personal bots
// via `sandbox::turn_refusal_for` before `engine_switch::prepare` runs, so
// engine-switch summarization never starts for this bot.
#[cfg(unix)]
#[tokio::test]
async fn an_answer_during_a_switch_summary_waits_and_arrives_once() {
    use crate::bot_context_test_support::Kind;
    let mut bot = bot().await;
    // A large chat leaving Claude Code, summarized by a model held at a gate.
    let model = crate::bot_context_test_support::fixture().model;
    bot.state.provider = Some(model.clone());
    bot.state.default_model = Some("mock/model".into());
    bot.state.models.insert(
        "mock/model".into(),
        crate::routes::ConfiguredModel { name: None, context_window_tokens: None, vision: None },
    );
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    *model.summary_gate.lock().unwrap() = Some(gate.clone());
    for turn in 0..10 {
        let filler = "x".repeat(24_000);
        for message in [
            mahcode_core::Message::user(bot.session, format!("q{turn} {filler}")),
            mahcode_core::Message::assistant(bot.session, format!("a{turn}")),
        ] {
            bot.state.db.insert_message(&message).unwrap();
        }
    }
    bot.state.db.set_last_engine(&bot.session, "claude_code").unwrap();
    bot.state.db.set_preference(&format!("switch_choice:{}", bot.session), "native:summarize").unwrap();
    let docs = bot.other("docs");
    bot.ask(&docs, "read").await.unwrap();
    let id = bot.pending().remove(0).id;

    let state = bot.state.clone();
    let session = bot.session;
    let turn = tokio::spawn(crate::dispatch::dispatch_turn(state, session, "switch now".into(), None));
    let asked = |kind: Kind| model.requests.lock().unwrap().iter().filter(|(k, _)| *k == kind).count();
    for _ in 0..4000 {
        if asked(Kind::Summary) == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert_eq!(asked(Kind::Summary), 1);

    // The owner answers while the summary runs.
    requests::decide(&bot.state, &id, Answer::Allow).unwrap();
    let delivering = deliver::pass(&bot.state);
    gate.add_permits(4);
    turn.await.unwrap();
    for handle in delivering {
        handle.await.unwrap();
    }
    for _ in 0..3 {
        for handle in deliver::pass(&bot.state) {
            handle.await.unwrap();
        }
    }
    let rows = bot.state.db.list_messages(&bot.session).unwrap();
    let at = |what: &str| -> Vec<usize> {
        rows.iter().enumerate().filter(|(_, m)| m.content.contains(what)).map(|(i, _)| i).collect()
    };
    let (sent, answer) = (at("switch now"), at("[mahcode: The owner allowed"));
    assert_eq!((sent.len(), answer.len()), (1, 1), "each exactly once");
    assert!(sent[0] < answer[0]);
    assert_eq!((asked(Kind::Summary), asked(Kind::Turn)), (1, 2));
}
