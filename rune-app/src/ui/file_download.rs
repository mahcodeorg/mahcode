//! Download state for sent message chips and the system save interaction.

use std::io;

use rune::{El, Tx, col, row, text};
use uuid::Uuid;

use crate::connection::Updater;
use crate::model::attachments::SentFileRef;
use crate::model::file_download::{self, StagedFile};
use crate::model::source::Source;

use super::composer_attachments::{file_icon, file_name};
use super::kit::{self, Theme, ToastTone, icons, radius, size, space};
use super::{ActivePage, State};

const CAN_SAVE: bool = cfg!(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "ios"
));

#[derive(Default)]
pub(crate) struct Downloads {
    connection: Option<(Source, Updater)>,
    pending: Option<Pending>,
}

struct Pending {
    id: Uuid,
    session: String,
    key: String,
    name: String,
}

impl Downloads {
    pub(crate) fn connect(&mut self, source: Source, updater: Updater) {
        self.pending = None;
        self.connection = Some((source, updater));
    }

    pub(crate) fn cancel(&mut self) {
        self.pending = None;
    }
}

fn current_session(state: &State) -> Option<&str> {
    if state.active_page != ActivePage::Chat || state.app_settings.open {
        return None;
    }
    state
        .child_overlay
        .as_ref()
        .map(|overlay| overlay.session_id.as_str())
        .or_else(|| state.focused_session_id())
}

fn still_waiting(state: &State, id: Uuid) -> bool {
    state.downloads.pending.as_ref().is_some_and(|pending| {
        pending.id == id && current_session(state) == Some(pending.session.as_str())
    })
}

pub(super) fn poll(state: &mut State) -> bool {
    let stale = state
        .downloads
        .pending
        .as_ref()
        .is_some_and(|pending| !still_waiting(state, pending.id));
    if stale {
        state.downloads.cancel();
    }
    stale
}

fn finish(state: &mut State, id: Uuid, result: Result<(), String>) {
    if !still_waiting(state, id) {
        return;
    }
    if let Some(pending) = state.downloads.pending.take()
        && let Err(error) = result
    {
        state.show_toast(
            format!("Could not download {}: {error}", pending.name),
            ToastTone::Error,
        );
    }
}

fn start(state: &mut State, session: &str, key: &str, file: &SentFileRef) {
    if state.downloads.pending.is_some() || current_session(state) != Some(session) {
        return;
    }
    let Some((source, updater)) = state.downloads.connection.clone() else {
        return;
    };
    let id = Uuid::new_v4();
    state.downloads.pending = Some(Pending {
        id,
        session: session.to_owned(),
        key: key.to_owned(),
        name: file.name.clone(),
    });
    let file = file.clone();
    std::thread::spawn(move || {
        let result = file_download::download(&source, &file);
        let save_updater = updater.clone();
        updater.update_if(move |state, tx| {
            if !still_waiting(state, id) {
                return false;
            }
            match (result, tx) {
                (Ok(bytes), Some(tx)) => {
                    let name = file_download::suggested_name(&file.name).to_owned();
                    save(tx, id, name, bytes, save_updater);
                }
                (Err(error), _) => finish(state, id, Err(error)),
                (Ok(_), None) => finish(state, id, Ok(())),
            }
            true
        });
    });
}

#[cfg(not(target_os = "ios"))]
fn save(tx: &mut Tx, id: Uuid, name: String, bytes: Vec<u8>, updater: Updater) {
    let options = rune::FileDialogOptions {
        title: "Save file".into(),
        file_name: Some(name.clone()),
        ..Default::default()
    };
    tx.save_file(options, move |state: &mut State, result, _| {
        if !still_waiting(state, id) {
            return;
        }
        let target = match result {
            Ok(Some(target)) => target,
            Ok(None) => return finish(state, id, Ok(())),
            Err(error) => return finish(state, id, Err(error.to_string())),
        };
        std::thread::spawn(move || {
            let result = stage_at_destination(&target, &name, &bytes);
            updater.update_if(move |state, _| {
                if !still_waiting(state, id) {
                    return false;
                }
                let result =
                    result.and_then(|(file, replace)| file.publish(&target, replace.as_ref()));
                finish(state, id, result.map_err(|error| error.to_string()));
                true
            });
        });
    });
}

#[cfg(not(target_os = "ios"))]
fn stage_at_destination(
    target: &std::path::Path,
    name: &str,
    bytes: &[u8],
) -> io::Result<(StagedFile, Option<std::fs::Metadata>)> {
    let replace = match target.symlink_metadata() {
        Ok(meta) if meta.is_file() => Some(meta),
        Ok(_) => return Err(io::Error::other("The destination is not a regular file")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::other("Invalid save location"))?;
    Ok((StagedFile::write(parent, name, bytes)?, replace))
}

#[cfg(target_os = "ios")]
fn save(_: &mut Tx, id: Uuid, name: String, bytes: Vec<u8>, updater: Updater) {
    std::thread::spawn(move || {
        let result = (|| {
            let dir = crate::model::store::state_dir()
                .ok_or_else(|| io::Error::other("No app storage directory"))?;
            std::fs::create_dir_all(&dir)?;
            StagedFile::write(&dir, &name, &bytes)
        })();
        updater.update_if(move |state, tx| {
            if !still_waiting(state, id) {
                return false;
            }
            match (result, tx) {
                (Ok(file), Some(tx)) => {
                    let anchor = state.downloads.pending.as_ref().unwrap().key.clone();
                    tx.share(
                        rune::Share::new().file(file.path()),
                        anchor,
                        move |state: &mut State, result, _| {
                            drop(file);
                            finish(
                                state,
                                id,
                                result.map(|_| ()).map_err(|error| error.to_string()),
                            );
                        },
                    );
                }
                (Err(error), _) => finish(state, id, Err(error.to_string())),
                (Ok(_), None) => finish(state, id, Ok(())),
            }
            true
        });
    });
}

pub(super) fn chip(
    state: &State,
    theme: &Theme,
    session: &str,
    message_key: &str,
    file: &SentFileRef,
) -> El {
    let key = format!("sent-file-{message_key}-{}", file.stored);
    let touch = state.touch_primary();
    let mut chip = row()
        .key(key.clone())
        .h(if touch { 56.0 } else { 48.0 })
        .w(224.0)
        .max_w_full()
        .px(space::M)
        .gap(space::S)
        .radius(radius::M)
        .border(1.0, theme.border)
        .fill(theme.raised)
        .center_y()
        .child(icons::view(file_icon(&file.name), 16.0, theme.muted))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(file_name(theme, &file.name))
                .child(
                    text(file.size.clone())
                        .font(theme.text(size::SMALL - 1.0, 400.0))
                        .color(theme.faint),
                ),
        );
    if !CAN_SAVE || state.downloads.connection.is_none() || current_session(state) != Some(session)
    {
        return chip;
    }
    let active = state.downloads.pending.as_ref();
    let busy = active.is_some_and(|pending| pending.key == key);
    let indicator = if busy {
        kit::spinner_ring(theme, 14.0, theme.faint, !theme.avatar_motion)
    } else {
        icons::view(&icons::DOWNLOAD, 14.0, theme.faint)
    };
    chip = chip
        .role("button")
        .label(format!("Download {}, {}", file.name, file.size))
        .child(
            row()
                .size(14.0, 14.0)
                .shrink_by(0.0)
                .center()
                .child(indicator),
        );
    if active.is_some() {
        return chip.disabled(true);
    }
    let session = session.to_owned();
    let file = file.clone();
    kit::focusable(chip, theme)
        .hover(theme.fg.alpha(0.07))
        .on_press(move |state: &mut State| start(state, &session, &key, &file))
}
