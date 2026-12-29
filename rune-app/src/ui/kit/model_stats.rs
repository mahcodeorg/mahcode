//! Compact Intelligence Index badge and fixed-height detail strip for the model picker.
//!
//! All matching happens off the draw path; the kit receives a pre-resolved [`ResolvedStats`]
//! lookup table and only reads values by `(base_id, effort)`.

use std::collections::BTreeMap;

use rune::{El, col, el, row, text};

use super::Theme;
use super::theme::{Tone, radius, size, space};
use crate::model::picker::Effort;

/// Fixed height reserved for the detail strip when model stats are enabled,
/// so hovering different models never resizes the picker.
pub const DETAIL_HEIGHT: f32 = 58.0;

/// Pre-resolved benchmark metrics for one model variant.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedStat {
    pub name: String,
    pub intelligence_index: Option<f64>,
    pub coding_index: Option<f64>,
    pub agentic_index: Option<f64>,
    pub output_tokens_per_second: Option<f64>,
    pub ttft_seconds: Option<f64>,
    pub price_in: Option<f64>,
    pub price_out: Option<f64>,
    pub release_date: Option<String>,
}

/// Pre-resolved lookup table passed to the picker UI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedStats {
    pub fetched_at: Option<String>,
    pub entries: Vec<ResolvedStat>,
    pub by_key: BTreeMap<(String, Option<Effort>), usize>,
}

impl ResolvedStats {
    /// Look up the pre-resolved stat for `base_id` and optional `effort`.
    pub fn get(&self, base_id: &str, effort: Option<Effort>) -> Option<&ResolvedStat> {
        if let Some(&idx) = self.by_key.get(&(base_id.to_owned(), effort)) {
            return self.entries.get(idx);
        }
        if effort.is_some()
            && let Some(&idx) = self.by_key.get(&(base_id.to_owned(), None))
        {
            return self.entries.get(idx);
        }
        None
    }
}

fn fmt_index(v: f64) -> String {
    let rounded = (v * 10.0).round() / 10.0;
    if (rounded.fract()).abs() < 0.05 {
        format!("{:.0}", rounded)
    } else {
        format!("{:.1}", rounded)
    }
}

fn fmt_price(v: f64) -> String {
    if v >= 1.0 {
        format!("${v:.2}")
    } else if v >= 0.01 {
        format!("${v:.3}")
    } else {
        format!("${v:.4}")
    }
}

fn fmt_updated(fetched_at: Option<&str>) -> String {
    let Some(raw) = fetched_at else {
        return "Not fetched yet".to_owned();
    };
    let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw) else {
        return format!("Updated {raw}");
    };
    let secs = (chrono::Utc::now() - dt.with_timezone(&chrono::Utc))
        .num_seconds()
        .max(0);
    if secs < 60 {
        "Updated just now".to_owned()
    } else if secs < 3600 {
        format!("Updated {}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("Updated {}h ago", secs / 3600)
    } else {
        format!("Updated {}d ago", secs / 86_400)
    }
}

/// Compact Intelligence Index pill shown on each model row when available.
pub fn index_badge(theme: &Theme, score: f64) -> El {
    let shades = theme.shades(Tone::Accent);
    row()
        .shrink_by(0.0)
        .h(18.0)
        .px(space::XS + 2.0)
        .center()
        .radius(radius::S)
        .fill(shades.pill)
        .border(1.0, shades.pill_border)
        .child(
            text(format!("II {}", fmt_index(score)))
                .font(theme.mono(size::TINY))
                .color(shades.ink),
        )
}

/// Fixed-height detail strip for the selected or hovered model.
/// Always reserves [`DETAIL_HEIGHT`] when stats are enabled so hover never shifts layout.
pub fn detail_strip(theme: &Theme, stat: Option<&ResolvedStat>, fetched_at: Option<&str>) -> El {
    let mut parts: Vec<String> = Vec::new();
    if let Some(s) = stat {
        if let Some(v) = s.intelligence_index {
            parts.push(format!("Index {}", fmt_index(v)));
        }
        if let Some(v) = s.coding_index {
            parts.push(format!("Coding {}", fmt_index(v)));
        }
        if let Some(v) = s.agentic_index {
            parts.push(format!("Agentic {}", fmt_index(v)));
        }
        if let Some(v) = s.output_tokens_per_second {
            parts.push(format!("{:.0} tok/s", v));
        }
        if let Some(v) = s.ttft_seconds {
            parts.push(format!("TTFT {:.2}s", v));
        }
        match (s.price_in, s.price_out) {
            (Some(pin), Some(pout)) => {
                parts.push(format!("{}/{} /1M", fmt_price(pin), fmt_price(pout)));
            }
            (Some(pin), None) => parts.push(format!("In {} /1M", fmt_price(pin))),
            (None, Some(pout)) => parts.push(format!("Out {} /1M", fmt_price(pout))),
            (None, None) => {}
        }
        if let Some(date) = s.release_date.as_deref().filter(|d| !d.is_empty()) {
            parts.push(date.to_owned());
        }
    }

    let metrics_line = if let Some(s) = stat {
        if parts.is_empty() {
            format!("{} — No benchmark metrics on free tier", s.name)
        } else {
            parts.join(" · ")
        }
    } else {
        "No Artificial Analysis benchmark match for this model".to_owned()
    };

    let footer_left = fmt_updated(fetched_at);

    col()
        .key("picker-model-stats")
        .w_full()
        .h(DETAIL_HEIGHT)
        .shrink_by(0.0)
        .px(space::M)
        .py(space::XS + 2.0)
        .gap(space::HAIR)
        .justify_center()
        .child(
            text(metrics_line)
                .font(theme.text(size::SMALL, 500.0))
                .color(if stat.is_some() {
                    theme.fg
                } else {
                    theme.muted
                })
                .truncate(),
        )
        .child(
            row()
                .w_full()
                .gap(space::M)
                .center_y()
                .child(
                    text(footer_left)
                        .font(theme.text(size::TINY, 400.0))
                        .color(theme.faint)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    text("Data: Artificial Analysis")
                        .font(theme.text(size::TINY, 400.0))
                        .color(theme.faint)
                        .shrink_by(0.0),
                ),
        )
        .child(el().h(0.0))
}
