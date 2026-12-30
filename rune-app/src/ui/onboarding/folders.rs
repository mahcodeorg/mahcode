//! "Choose a folder" (`onboarding/FolderBrowser.tsx`): folders of the computer running mahcode.

use rune::{El, ScrollSpec, Tx, col, row, text};

use super::{Browser, parts};
use crate::ui::State;
use crate::ui::kit::{self, Dialog, Theme, Tone, focusable, icons};

fn line(theme: &Theme, key: String, icon: El, words: &str, muted: bool, label: String) -> El {
    focusable(row(), theme)
        .key(key)
        .w_full()
        .min_h(40.0)
        .shrink_by(0.0)
        .px(8.0)
        .gap(8.0)
        .radius(8.0)
        .center_y()
        .hover_fill(theme.raised)
        .role("button")
        .label(label)
        .child(icon)
        .child(
            text(words.to_owned())
                .font(theme.text(14.0, 400.0))
                .color(if muted { theme.muted } else { theme.fg })
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
}

fn body(theme: &Theme, browser: &Browser, reduced_motion: bool) -> El {
    let mut body = col()
        .key("setup-folder-list")
        .w_full()
        .h(360.0)
        .min_h(0.0)
        .shrink_by(1.0)
        .px(16.0)
        .py(12.0)
        .gap(2.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if browser.listing.is_none() && browser.error.is_none() {
        body = body.child(row().w_full().justify_center().child(kit::spinner_ring(
            theme,
            20.0,
            theme.accent,
            reduced_motion,
        )));
    }
    if let Some(listing) = &browser.listing {
        body = body.child(
            text(listing.path.clone())
                .font(theme.mono(12.0))
                .color(theme.muted)
                .wrap_anywhere()
                .w_full()
                .mb(6.0),
        );
        if let Some(parent) = listing.parent.clone() {
            let up = line(
                theme,
                "setup-folder-up".to_owned(),
                icons::view(&icons::ARROW_UP, 16.0, theme.muted),
                "Up one folder",
                true,
                "Up one folder".to_owned(),
            )
            .on_press(move |s: &mut State| s.setup_open_folder(parent.clone()));
            body = body.child(up);
        }
        for (i, folder) in listing.folders.iter().enumerate() {
            let (icon, label) = if folder.git {
                (
                    icons::view(&icons::GIT_BRANCH, 16.0, theme.accent),
                    format!("{} (git repository)", folder.name),
                )
            } else {
                (
                    icons::view(&icons::FOLDER, 16.0, theme.muted),
                    folder.name.clone(),
                )
            };
            let path = folder.path.clone();
            body = body.child(
                line(
                    theme,
                    format!("setup-folder-{i}"),
                    icon,
                    &folder.name,
                    false,
                    label,
                )
                .on_press(move |s: &mut State| s.setup_open_folder(path.clone())),
            );
        }
        if listing.truncated {
            body = body.child(parts::note(
                theme,
                Tone::Neutral,
                "Only the first 500 folders are shown. Type the path instead.",
                12.0,
            ));
        }
    }
    if let Some(error) = &browser.error {
        body = body.child(parts::note(theme, Tone::Danger, error, 14.0).role("alert"));
    }
    body
}

pub(super) fn view(theme: &Theme, browser: &Browser, narrow: bool, reduced_motion: bool) -> El {
    let nothing = browser.listing.as_ref().is_none_or(|l| l.path.is_empty());
    let footer = row()
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .shrink_by(0.0)
        .justify_end()
        .child(parts::button(
            theme,
            "setup-folder-cancel",
            "Cancel",
            parts::Kind::Ghost,
            false,
            |s: &mut State| s.setup_close_browser(),
        ))
        .child(parts::button(
            theme,
            "setup-folder-use",
            "Use this folder",
            parts::Kind::Primary,
            nothing,
            |s: &mut State| s.setup_use_folder(),
        ));
    kit::sheet_dialog_tx(
        theme,
        Dialog {
            key: "setup-folders",
            title: "Choose a folder",
            subtitle: None,
            width: 480.0,
            body: body(theme, browser, reduced_motion),
            footer: Some(footer),
        },
        narrow,
        |s: &mut State, _: &mut Tx| s.setup_close_browser(),
    )
}
