//! The message box's `+` button (`Composer.tsx`). A computer goes straight to the file picker; a
//! phone first gets a menu with "Photos" and "Files". The web app also offers "Take photo": Rune
//! has no camera API, so it is left out.

use rune::{
    El, FileDialogOptions, HasPopup, PhotoFilter, PhotoPickerOptions, PhotoRepresentation, Tx,
};

use super::kit::{self, Theme, icons};
use super::{ActivePage, State};

const BUTTON: &str = "attach";

impl State {
    /// The web app's `(pointer: coarse)`: a phone or tablet. A narrow window on a computer is not.
    pub fn touch_primary(&self) -> bool {
        self.touch_override
            .unwrap_or(cfg!(any(target_os = "android", target_os = "ios")))
    }
}

/// `+` button at the left of the composer toolbar.
pub(super) fn button(s: &State, theme: &Theme, enabled: bool) -> El {
    let button = kit::icon_button(
        theme,
        BUTTON,
        &icons::PLUS,
        "Attach files",
        |s: &mut State, tx: &mut Tx| {
            if !s.touch_primary() {
                pick_files(tx);
            } else if s.attach_menu.take().is_none() {
                s.attach_menu = s.attach_key();
            }
        },
    )
    .disabled(!enabled);
    if s.touch_primary() {
        button.has_popup(HasPopup::Menu)
    } else {
        button
    }
}

/// Whether the menu still belongs to what is on screen: the same chat or draft, and a `+` button
/// that is there and enabled.
pub(super) fn menu_shown(s: &State) -> bool {
    let Some(key) = s.attach_menu.as_deref() else {
        return false;
    };
    if !s.touch_primary() || s.attach_key().as_deref() != Some(key) {
        return false;
    }
    if s.new_session_target().is_some() {
        s.can_attach()
    } else {
        s.active_page == ActivePage::Chat && !s.session_private(key) && !s.handoff_locked(key)
    }
}

/// The open menu, rendered in the window root.
pub(super) fn menu(s: &State, theme: &Theme) -> Option<El> {
    if !menu_shown(s) {
        return None;
    }
    Some(kit::menu(
        theme,
        kit::MenuSpec {
            key: "attach-menu",
            label: "Attach",
            anchor: kit::MenuAnchor::Key(BUTTON.to_owned()),
            width: 200.0,
        },
        vec![
            kit::MenuEntry::item(
                "attach-photos",
                "Photos",
                Some(&icons::IMAGES),
                |s: &mut State, tx: &mut Tx| {
                    s.attach_menu = None;
                    pick_photos(tx);
                },
            ),
            kit::MenuEntry::item(
                "attach-files",
                "Files",
                Some(&icons::PAPERCLIP),
                |s: &mut State, tx: &mut Tx| {
                    s.attach_menu = None;
                    pick_files(tx);
                },
            ),
        ],
        |s: &mut State, _: &mut Tx| s.attach_menu = None,
    ))
}

/// A multi-file picker that delivers [`rune::FileHandle`]s, so it works on desktop and Android
/// SAF (`content://` URIs).
fn pick_files(tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Attach files".into(),
        ..Default::default()
    };
    tx.pick_files(options, |s: &mut State, res, _| match res {
        Ok(Some(handles)) => s.attach_handles(&handles),
        Ok(None) => {}
        Err(err) => s.record_attachment_error(format!("Could not open files: {err}")),
    });
}

/// The phone's photo library: pictures only, any number. `Compatible` turns HEIC into JPEG.
fn pick_photos(tx: &mut Tx) {
    let options = PhotoPickerOptions::new()
        .filter(PhotoFilter::Images)
        .selection_limit(None)
        .representation(PhotoRepresentation::Compatible);
    tx.pick_photos(options, |s: &mut State, res, _| match res {
        Ok(Some(handles)) => s.attach_handles(&handles),
        Ok(None) => {}
        Err(err) => s.record_attachment_error(format!("Could not open files: {err}")),
    });
}
