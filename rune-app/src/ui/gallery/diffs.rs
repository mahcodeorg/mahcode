//! Gallery page "Diffs": every diff card state on invented data.

use std::collections::HashSet;

use rune::{Cx, El, ScrollSpec, col, row, text};

use super::diffs_samples::{LABELS, build_samples};
use crate::ui::kit::diff::{DiffCardData, DiffCardView, diff_card};
use crate::ui::kit::{Theme, size, space};

/// State for the interactive Diffs gallery page.
pub struct DiffsSamples {
    pub cards: Vec<DiffCardData>,
    pub closed: HashSet<usize>,
    pub raw_open: HashSet<usize>,
    pub show_all: HashSet<(usize, usize)>,
    pub show_all_patch_files: HashSet<usize>,
}

impl Default for DiffsSamples {
    fn default() -> Self {
        Self::new()
    }
}

impl DiffsSamples {
    pub fn new() -> DiffsSamples {
        let mut raw_open = HashSet::new();
        raw_open.insert(8);
        DiffsSamples {
            cards: build_samples(),
            closed: HashSet::new(),
            raw_open,
            show_all: HashSet::new(),
            show_all_patch_files: HashSet::new(),
        }
    }

    pub fn toggle_open(&mut self, idx: usize) {
        if !self.closed.remove(&idx) {
            self.closed.insert(idx);
        }
    }

    pub fn toggle_raw(&mut self, idx: usize) {
        if !self.raw_open.remove(&idx) {
            self.raw_open.insert(idx);
        }
    }

    pub fn expand_file(&mut self, card_idx: usize, file_idx: usize) {
        let key = (card_idx, file_idx);
        if !self.show_all.remove(&key) {
            self.show_all.insert(key);
        }
    }

    pub fn toggle_show_more_files(&mut self, card_idx: usize) {
        if !self.show_all_patch_files.remove(&card_idx) {
            self.show_all_patch_files.insert(card_idx);
        }
    }

    fn render_card<M: 'static>(
        &self,
        theme: &Theme,
        idx: usize,
        map_mut: impl Fn(&mut M) -> &mut DiffsSamples + Copy + 'static,
    ) -> El {
        let data = &self.cards[idx];
        let open = !self.closed.contains(&idx);
        let raw_open = self.raw_open.contains(&idx);
        let show_all_files: Vec<bool> = (0..data.files.len())
            .map(|fi| self.show_all.contains(&(idx, fi)))
            .collect();
        let show_all_patch_files = self.show_all_patch_files.contains(&idx);
        let is_narrow = idx == 11;
        diff_card(
            theme,
            DiffCardView {
                data,
                open,
                animating: false,
                reduced_motion: false,
                raw_open,
                show_all_files: &show_all_files,
                show_all_patch_files,
                touch: false,
                show_all_badge: !is_narrow,
                placeholder_rows: None,
                hide_stats: false,
                output_override: None,
                own_selection_group: true,
            },
            move |state: &mut M| map_mut(state).toggle_open(idx),
            move |state: &mut M| map_mut(state).toggle_raw(idx),
            move |state: &mut M, file_idx, _| map_mut(state).expand_file(idx, file_idx),
            move |state: &mut M| map_mut(state).toggle_show_more_files(idx),
        )
    }

    pub fn cards_view<M: 'static>(
        &self,
        theme: &Theme,
        map_mut: impl Fn(&mut M) -> &mut DiffsSamples + Copy + 'static,
    ) -> El {
        let mut out = col().w_full().gap(space::L);
        for (idx, label) in LABELS.iter().enumerate() {
            let holder = if idx == 11 {
                col()
                    .w(360.0)
                    .max_w(360.0)
                    .child(self.render_card(theme, idx, map_mut))
            } else {
                col().w_full().child(self.render_card(theme, idx, map_mut))
            };
            out = out.child(
                col()
                    .w_full()
                    .gap(space::XS)
                    .child(
                        text(*label)
                            .font(theme.text(size::SMALL, 500.0))
                            .color(theme.muted),
                    )
                    .child(holder),
            );
        }
        out
    }
}

/// Embeddable "Diffs" section inside the main gallery.
pub fn view(g: &super::Gallery, theme: &Theme) -> El {
    let body = g
        .diffs
        .cards_view(theme, |gallery: &mut super::Gallery| &mut gallery.diffs);
    col()
        .w_full()
        .gap(space::M)
        .child(
            text("Diffs")
                .font(theme.text(size::UI, 600.0))
                .color(theme.fg),
        )
        .child(body)
}

/// Standalone scrollable Diffs gallery page (used by headless tests and `--diffs`).
pub fn standalone_view(samples: &DiffsSamples, cx: &mut Cx<DiffsSamples>) -> El {
    let theme = Theme::new(cx.env().system_dark);
    let (w, _) = cx.window_size();
    let max_w = w.clamp(320.0, 920.0);
    let page = col()
        .w(max_w)
        .px(if w <= 400.0 { space::XS } else { space::XL })
        .py(space::L)
        .gap(space::L)
        .child(
            row().w_full().center_y().child(
                text("Diffs")
                    .font(theme.text(size::TITLE, 600.0))
                    .color(theme.fg),
            ),
        )
        .child(samples.cards_view(&theme, |s: &mut DiffsSamples| s));
    col().w_full().h_full().fill(theme.canvas).child(
        col()
            .key("diffs-gallery")
            .w_full()
            .h_full()
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .items_center()
            .child(page),
    )
}
