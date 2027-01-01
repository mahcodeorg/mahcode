//! Reads what the view asks for, off the UI thread.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::model::api::ForkBotRequest;
use crate::model::onboarding;
use crate::model::source::Source;
use crate::model::store;
use crate::model::types::Bot;
use crate::ui::{Reply, Request, State};

/// How often the bots list is read again in case an event was missed.
const REFRESH: Duration = Duration::from_secs(15);

const UNKNOWN_OUTCOME: &str = "The connection was lost, so it is not known whether the bot was created. Check the bot list before creating it again.";

/// `None` for a request that has no answer.
pub fn fetch(source: &Source, request: Request) -> Option<Reply> {
    Some(match request {
        Request::Combine { ticket, query } => Reply::Combine {
            ticket,
            result: crate::model::combine::fetch(source, &query),
            query,
        },
        Request::Bots => {
            let started = Instant::now();
            Reply::BotsFetched(started, source.bots())
        }
        Request::Health => Reply::Health(source.health()),
        Request::UtilityModels => Reply::UtilityModels(source.utility_models()),
        Request::PutUtilityModels { area, patch } => Reply::UtilityModelsSaved {
            area,
            result: source.put_utility_models(&patch),
        },
        Request::UtilityConcurrency => Reply::UtilityConcurrency(source.utility_concurrency()),
        Request::SetUtilityConcurrency { limit } => {
            Reply::UtilityConcurrencySaved(source.set_utility_concurrency(limit))
        }
        Request::BotOrder => Reply::BotOrder(source.ui_state()),
        Request::SaveBotOrder {
            base_revision,
            base_order,
            batch,
        } => Reply::BotOrderSaved {
            batch_len: batch.len(),
            result: source.write_bot_order(base_revision, &base_order, &batch),
        },
        Request::Permissions { model } => Reply::Permissions {
            result: source.permissions(&model),
            model,
        },
        Request::ForkBot {
            bot_id,
            request,
            ticket,
        } => Reply::BotMade {
            result: source.fork_bot(&bot_id, &request).map(Box::new),
            ticket,
        },
        Request::CreateBot {
            project_id,
            request,
            ticket,
        } => Reply::BotMade {
            result: create_bot(source, project_id.as_deref(), &request),
            ticket,
        },
        Request::Models => Reply::Models(source.models()),
        Request::RefreshModels => {
            let res = crate::model::onboarding::api::refresh_models(source)
                .map_err(|r| r.message)
                .and_then(|()| source.models());
            Reply::ModelsRefreshed(res)
        }
        Request::MentionCatalog { session_id, token } => Reply::MentionCatalog {
            result: crate::model::mentions::fetch_mention_catalog(source, &session_id),
            session_id,
            token,
        },
        Request::MentionFiles {
            session_id,
            workspace_id,
            query,
            limit,
            token,
        } => Reply::MentionFiles {
            result: crate::model::mentions::search_workspace_files(
                source,
                &workspace_id,
                &query,
                limit,
            ),
            session_id,
            token,
        },
        Request::PatchWorkspace {
            workspace_id,
            patch,
            seq,
        } => Reply::WorkspacePatched {
            result: crate::model::sidebar::space::patch_workspace(source, &workspace_id, &patch)
                .map(Box::new)
                .map_err(|e| e.message),
            workspace_id,
            seq,
        },
        Request::DeleteWorkspace {
            workspace_id,
            force,
            token,
        } => Reply::WorkspaceDeleted {
            result: crate::model::sidebar::space::delete_workspace(source, &workspace_id, force),
            workspace_id,
            token,
        },
        Request::DeleteProject { project_id, token } => Reply::ProjectDeleted {
            result: crate::model::sidebar::space::delete_project(source, &project_id),
            project_id,
            token,
        },
        Request::CreateProject { token, path, name } => Reply::ProjectCreated {
            result: crate::model::create::api::create_project(source, &path, &name).map(Box::new),
            token,
        },
        Request::CreateWorkspace {
            token,
            project_id,
            fields,
        } => Reply::WorkspaceCreated {
            result: crate::model::create::api::create_workspace(source, &project_id, &fields)
                .map(Box::new),
            token,
        },
        Request::CreateSession {
            key,
            token,
            target,
            model,
            permission_mode,
            existing,
        } => Reply::SessionCreated {
            result: crate::model::create::api::create_session(
                source,
                &target,
                model.as_deref(),
                permission_mode,
                existing.as_deref(),
            )
            .map(Box::new),
            key,
            token,
        },
        Request::SessionPermission { session_id } => Reply::SessionPermission {
            result: crate::model::permissions::fetch_session_permission(source, &session_id),
            session_id,
        },
        Request::SetSessionPermission {
            session_id,
            permission_mode,
            seq,
        } => Reply::SessionPermissionSet {
            result: crate::model::permissions::patch_session_permission(
                source,
                &session_id,
                permission_mode,
            ),
            session_id,
            permission_mode,
            seq,
        },
        Request::Favorites => Reply::Favorites(source.favorites()),
        Request::Engines => Reply::Engines(source.engines()),
        Request::SetFavorites { ids, previous } => Reply::FavoritesSet {
            result: source.set_favorites(&ids),
            previous,
        },
        Request::PinSession {
            session_id,
            pinned,
            seq,
        } => Reply::SessionPinned {
            result: source.pin_session(&session_id, pinned).map(Box::new),
            session_id,
            seq,
        },
        Request::RenameSession {
            session_id,
            title,
            seq,
        } => Reply::SessionRenamed {
            result: crate::model::session_actions::api::rename_session(source, &session_id, &title)
                .map(Box::new)
                .map_err(|e| e.message),
            session_id,
            seq,
        },
        Request::ArchiveSession {
            session_id,
            archived,
            seq,
        } => Reply::SessionArchived {
            result: crate::model::session_actions::api::archive_session(
                source,
                &session_id,
                archived,
            )
            .map(Box::new)
            .map_err(|e| e.message),
            session_id,
            archived,
            seq,
        },
        Request::MoveSession {
            session_id,
            workspace_id,
            seq,
        } => Reply::SessionMoved {
            result: crate::model::session_actions::api::move_session(
                source,
                &session_id,
                &workspace_id,
            )
            .map(Box::new)
            .map_err(|e| e.message),
            session_id,
            seq,
        },
        Request::SetSessionRead {
            session_id,
            unread,
            seq,
        } => Reply::SessionReadSet {
            result: crate::model::session_actions::api::set_session_read(
                source,
                &session_id,
                unread,
            )
            .map_err(|e| e.message),
            session_id,
            unread,
            seq,
        },
        Request::ForkSession { session_id, seq } => Reply::SessionForked {
            result: crate::model::session_actions::api::fork_session(source, &session_id)
                .map(Box::new)
                .map_err(|e| e.message),
            seq,
        },
        Request::DeleteSession {
            session_id,
            bulk_id,
        } => Reply::SessionDeleted {
            result: crate::model::session_actions::api::delete_session(source, &session_id)
                .map_err(|e| e.message),
            session_id,
            bulk_id,
        },
        Request::SetModel {
            session_id,
            model,
            previous,
            strategy,
        } => Reply::ModelSet {
            result: source.set_model(&session_id, &model, strategy),
            session_id,
            model,
            previous,
            strategy,
        },
        Request::Preview {
            session_id,
            message_id,
            model,
        } => Reply::Preview {
            preview: source.switch_preview(&session_id, &model),
            session_id,
            message_id,
        },
        Request::Migration { session_id } => Reply::Migration {
            record: source.migration_record(&session_id),
            session_id,
        },
        Request::HandoffModel { session_id, ticket } => Reply::HandoffModel {
            result: source.handoff_preference(&session_id),
            ticket,
        },
        Request::HandoffRecord { session_id } => Reply::HandoffRecord {
            record: source.handoff_record(&session_id),
            session_id,
        },
        Request::Branch { session_id, seq } => Reply::Branch {
            status: source.git(&session_id).map(Some),
            seq,
            session_id,
        },
        Request::Access { bot_id, session_id } => Reply::Access {
            requests: source.access(&bot_id),
            session_id,
        },
        Request::Processes { session_id } => Reply::Processes {
            processes: source.processes(&session_id),
            session_id,
        },
        Request::ProcessLog {
            process_id,
            tail_bytes,
        } => Reply::ProcessLog {
            result: source.process_log(&process_id, tail_bytes),
            process_id,
        },
        Request::ProcessKill { process_id } => Reply::ProcessKill {
            result: source.kill_process(&process_id),
            process_id,
        },
        Request::Messages { session_id, before } => {
            let page = source.messages(&session_id, before.as_deref());
            Reply::Messages {
                session_id,
                before,
                page,
            }
        }
        Request::MarkRead { session_id } => {
            // Lost on failure: the next look at the chat marks it again.
            let _ = source.mark_read(&session_id);
            return None;
        }
        Request::WorkspaceLayout { workspace_id, seq } => Reply::WorkspaceLayout {
            result: source.workspace_layout(&workspace_id),
            workspace_id,
            seq,
        },
        Request::SaveWorkspaceLayout {
            workspace_id,
            seq,
            request,
        } => Reply::WorkspaceLayoutSaved {
            result: source.put_workspace_layout(&workspace_id, &request),
            workspace_id,
            seq,
        },
        Request::ChildSession {
            session_id,
            generation,
            seq,
            replace_only_when_persisted,
        } => Reply::ChildSession {
            result: source.messages(&session_id, None).map(|page| {
                let session = source.session(&session_id).ok().flatten().map(Box::new);
                (page, session)
            }),
            session_id,
            generation,
            seq,
            replace_only_when_persisted,
        },
        Request::ChildOlder {
            session_id,
            generation,
            seq,
            before,
        } => Reply::ChildOlder {
            result: source.messages(&session_id, Some(&before)),
            session_id,
            generation,
            seq,
        },
        Request::Save(_) | Request::SaveHistory(_) => return None,
    })
}

/// Answers everything asked so far on this thread: for fixtures and tests.
pub fn serve_pending(state: &mut State, requests: &Receiver<Request>, source: &Source) {
    while let Ok(request) = requests.try_recv() {
        if let Request::SaveHistory(ref history) = request {
            if let Some(saved) = &state.saved_path {
                let path = crate::model::prompt_history::history_path(saved);
                let _ = crate::model::prompt_history::save_unless(
                    &path,
                    history,
                    &std::sync::atomic::AtomicBool::new(false),
                );
            }
            continue;
        }
        if let Some(reply) = fetch(source, request) {
            state.apply(reply);
        }
    }
}

/// Serves requests until the window is gone, refreshing the bots list in between. `deliver`
/// hands a reply to the UI thread; drafts are written to `saved`.
pub fn run(
    source: Source,
    requests: Receiver<Request>,
    saved: Option<PathBuf>,
    deliver: impl Fn(Reply),
) {
    run_with_stop(
        source,
        requests,
        saved,
        Arc::new(AtomicBool::new(false)),
        deliver,
    );
}

/// Same as [`run`], but stops processing queued requests (including stale saves) once `stop` is
/// set by [`Connection::drop`](crate::connection::Connection).
pub fn run_with_stop(
    source: Source,
    requests: Receiver<Request>,
    saved: Option<PathBuf>,
    stop: Arc<AtomicBool>,
    deliver: impl Fn(Reply),
) {
    let mut shown = None;
    let mut due = Instant::now() + REFRESH;
    loop {
        if stop.load(Ordering::Acquire) {
            return;
        }
        let reply = match requests.recv_timeout(due.saturating_duration_since(Instant::now())) {
            Ok(Request::Save(data)) => {
                if let Some(path) = &saved
                    && let Err(error) = store::save_unless(path, &data, &stop)
                {
                    eprintln!("could not save drafts to {}: {error}", path.display());
                }
                continue;
            }
            Ok(Request::SaveHistory(history)) => {
                if let Some(path) = saved
                    .as_ref()
                    .map(|p| crate::model::prompt_history::history_path(p))
                    && let Err(error) =
                        crate::model::prompt_history::save_unless(&path, &history, &stop)
                {
                    eprintln!(
                        "could not save prompt history to {}: {error}",
                        path.display()
                    );
                }
                continue;
            }
            Ok(request) => {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                if request == Request::Bots {
                    shown = None;
                }
                match fetch(&source, request) {
                    Some(reply) => reply,
                    None => continue,
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                due = Instant::now() + REFRESH;
                let started = Instant::now();
                let bots = source.bots();
                // An unchanged answer must not redraw the window.
                if shown.as_ref() == Some(&bots) {
                    continue;
                }
                shown = Some(bots.clone());
                Reply::BotsFetched(started, bots)
            }
        };
        if stop.load(Ordering::Acquire) {
            return;
        }
        deliver(reply);
    }
}

/// Sent once. Without a reply from the daemon the bot may or may not exist, and the words say so.
fn create_bot(
    source: &Source,
    project: Option<&str>,
    body: &ForkBotRequest,
) -> Result<Box<Bot>, String> {
    onboarding::api::create_bot(source, project, body)
        .map(Box::new)
        .map_err(|refusal| match source {
            Source::Daemon(_) if refusal.status == 0 => UNKNOWN_OUTCOME.to_owned(),
            _ => refusal.message,
        })
}
