//! The diff of one edited file (`FileDiffModal`).

use rune::{El, ScrollSpec, Tx, col, row, text};

use super::super::State;
use super::super::kit::diff::{DiffViewProps, diff_view};
use super::super::kit::{self, Look, Theme, icons, size, space};

pub fn view(s: &State, theme: &Theme, narrow: bool, reduced_motion: bool) -> Option<El> {
    let file = s.session_card.file.as_ref()?;
    // Another chat came to the front: its diff is not this one.
    if s.chat_id().as_deref() != Some(file.session_id.as_str()) {
        return None;
    }
    let name = file
        .path
        .rsplit(['/', '\\'])
        .find(|x| !x.is_empty())
        .unwrap_or(&file.path)
        .to_owned();
    let total_added: usize = file.diffs.iter().map(|d| d.stats.added).sum();
    let total_removed: usize = file.diffs.iter().map(|d| d.stats.removed).sum();
    let mut body = col()
        .key("file-diff-body")
        .w_full()
        .px(space::L)
        .pb(space::M)
        .gap(space::M)
        .child(
            row()
                .w_full()
                .px(space::M)
                .py(space::S)
                .gap(space::S)
                .center_y()
                .radius(super::super::kit::radius::L)
                .fill(theme.fg.alpha(0.04))
                .border(1.0, theme.border.alpha(0.6))
                .child(
                    text(file.path.clone())
                        .font(theme.mono(size::TINY))
                        .color(theme.muted)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    row()
                        .key("file-diff-total")
                        .shrink_by(0.0)
                        .gap(space::XS)
                        .child(
                            text(format!("+{total_added}"))
                                .font(theme.mono(size::TINY))
                                .color(theme.success),
                        )
                        .child(
                            text(format!("−{total_removed}"))
                                .font(theme.mono(size::TINY))
                                .color(theme.danger),
                        ),
                ),
        );
    for (i, diff) in file.diffs.iter().enumerate() {
        let mut part = col().w_full().gap(space::XS);
        if file.diffs.len() > 1 {
            part = part.child(
                text(format!(
                    "Edit {} of {}   +{} −{}",
                    i + 1,
                    file.diffs.len(),
                    diff.stats.added,
                    diff.stats.removed
                ))
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint),
            );
        }
        body = body.child(part.child(diff_view::<State, _>(
            theme,
            DiffViewProps {
                key: &format!("file-diff-{i}"),
                file: diff,
                show_all: true,
                dimmed: false,
                reduced_motion,
                own_selection_group: true,
            },
            |_: &mut State| {},
        )));
    }
    let (session, call) = (file.session_id.clone(), file.last_call.clone());
    let footer = row()
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .center_y()
        .child(kit::small_button(
            theme,
            "file-diff-jump",
            Some(&icons::OPEN),
            "Jump to latest in chat",
            Look::Quiet,
            move |s: &mut State, tx: &mut Tx| s.jump_to_call(&session, &call, tx),
        ))
        .child(rune::el().grow(1.0))
        .child(kit::small_button(
            theme,
            "file-diff-done",
            None,
            "Close",
            Look::Quiet,
            |s: &mut State| s.session_card.file = None,
        ));
    Some(kit::sheet_dialog_tx(
        theme,
        kit::Dialog {
            key: "file-diff",
            title: &name,
            subtitle: None,
            width: 720.0,
            body: body.min_h(0.0).shrink_by(1.0).scroll(ScrollSpec {
                stick_bottom: false,
            }),
            footer: Some(footer),
        },
        narrow,
        |s: &mut State, _: &mut Tx| s.session_card.file = None,
    ))
}
