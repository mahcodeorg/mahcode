//! Download state for sent message chips and the system save interaction.

use rune::{El, Tx, col, row, text};
use uuid::Uuid;

use crate::connection::Updater;
use crate::model::attachments::SentFileRef;
use crate::model::file_download;
use crate::model::source::Source;

use super::composer_attachments::{file_icon, file_name};
use super::kit::{self, Theme, ToastTone, icons, radius, size, space};
use super::{ActivePage, State};

const CAN_SAVE: bool = cfg!(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "ios",
    target_os = "android"
));

const SHARE_ANCHOR: &str = "share-anchor";

/// Where the iPad share popover points: always on screen, unlike the pressed chip.
pub(super) fn share_anchor(width: f32, height: f32) -> El {
    rune::el()
        .key(SHARE_ANCHOR)
        .absolute(width * 0.5, height * 0.5)
        .size(1.0, 1.0)
}

#[derive(Default)]
pub(crate) struct Downloads {
    connection: Option<(Source, Updater)>,
    pending: Option<Pending>,
}

struct Pending {
    id: Uuid,
    key: String,
}

impl Downloads {
    pub(crate) fn connect(&mut self, source: Source, updater: Updater) {
        self.connection = Some((source, updater));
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
    state
        .downloads
        .pending
        .as_ref()
        .is_some_and(|pending| pending.id == id)
}

fn finish(state: &mut State, id: Uuid, name: &str, result: Result<(), String>) {
    if still_waiting(state, id) {
        state.downloads.pending = None;
    }
    if let Err(error) = result {
        state.show_toast(
            format!("Could not download {name}: {error}"),
            ToastTone::Error,
        );
    }
}

fn start(state: &mut State, key: &str, file: &SentFileRef) {
    if state.downloads.pending.is_some() {
        return;
    }
    let Some((source, updater)) = state.downloads.connection.clone() else {
        return;
    };
    let id = Uuid::new_v4();
    state.downloads.pending = Some(Pending {
        id,
        key: key.to_owned(),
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
                    save(tx, id, file.name, bytes, save_updater);
                }
                (Err(error), _) => finish(state, id, &file.name, Err(error)),
                (Ok(_), None) => finish(state, id, &file.name, Ok(())),
            }
            true
        });
    });
}

#[cfg(not(target_os = "ios"))]
fn save(tx: &mut Tx, id: Uuid, name: String, bytes: Vec<u8>, updater: Updater) {
    let suggested = file_download::suggested_name(&name);
    let options = rune::FileDialogOptions {
        title: format!("Save {suggested}"),
        file_name: Some(suggested.to_owned()),
        ..Default::default()
    };
    #[cfg(target_os = "android")]
    tx.pick_save_file(options, move |state: &mut State, result, _| {
        write_chosen(state, id, name, result, updater, move |target| {
            target.write_bytes(&bytes)
        });
    });
    #[cfg(not(target_os = "android"))]
    tx.save_file(options, move |state: &mut State, result, _| {
        write_chosen(state, id, name, result, updater, move |target| {
            file_download::save_selected(target, &bytes)
        });
    });
}

/// Handles the answer of the system dialog. A server switch before it drops the
/// download; once a target is chosen the write always ends or reports an error.
#[cfg(not(target_os = "ios"))]
fn write_chosen<T: Send + 'static, E: std::fmt::Display>(
    state: &mut State,
    id: Uuid,
    name: String,
    result: Result<Option<T>, E>,
    updater: Updater,
    write: impl FnOnce(&T) -> std::io::Result<()> + Send + 'static,
) {
    if !still_waiting(state, id) {
        return;
    }
    let target = match result {
        Ok(Some(target)) => target,
        Ok(None) => return finish(state, id, &name, Ok(())),
        Err(error) => return finish(state, id, &name, Err(error.to_string())),
    };
    std::thread::spawn(move || {
        let result = write(&target);
        updater.update(move |state, _| {
            finish(state, id, &name, result.map_err(|error| error.to_string()));
        });
    });
}

#[cfg(target_os = "ios")]
fn save(_: &mut Tx, id: Uuid, name: String, bytes: Vec<u8>, updater: Updater) {
    std::thread::spawn(move || {
        let result = file_download::StagedFile::write(&name, &bytes);
        updater.update_if(move |state, tx| {
            if !still_waiting(state, id) {
                return false;
            }
            match (result, tx) {
                (Ok(file), Some(tx)) => {
                    tx.share(
                        rune::Share::new().file(file.path()),
                        SHARE_ANCHOR,
                        move |state: &mut State, result, _| {
                            drop(file);
                            finish(
                                state,
                                id,
                                &name,
                                result.map(|_| ()).map_err(|error| error.to_string()),
                            );
                        },
                    );
                }
                (Err(error), _) => finish(state, id, &name, Err(error.to_string())),
                (Ok(_), None) => finish(state, id, &name, Ok(())),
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
        let ink = if active.is_some() {
            theme.faint.alpha(0.35)
        } else {
            theme.faint
        };
        icons::view(&icons::DOWNLOAD, 14.0, ink)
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
        return chip.disabled(true).hit();
    }
    let file = file.clone();
    kit::focusable(chip, theme)
        .hover(theme.fg.alpha(0.07))
        .on_press(move |state: &mut State| start(state, &key, &file))
}
