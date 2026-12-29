//! What the composer calls the model of a chat, as the web's picker button does: the model's
//! name, and the reasoning effort its id ends with.

use super::types::Model;

const EFFORTS: [(&str, &str); 5] = [
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
    ("xhigh", "X-High"),
    ("max", "Max"),
];

/// An id without its effort suffix (`#high`, `-high`, `:high`), and the effort's label.
pub fn split_effort(id: &str) -> (&str, Option<&'static str>) {
    let at = id.rfind(['#', ':', '-']);
    let found = at.and_then(|at| {
        let tail = &id[at + 1..];
        EFFORTS
            .iter()
            .find(|(word, _)| tail.eq_ignore_ascii_case(word))
            .map(|(_, label)| (&id[..at], *label))
    });
    match found {
        Some((base, label)) => (base, Some(label)),
        None => (id, None),
    }
}

/// A model name without the effort the catalog repeats in it: `(High)` or `-high`.
pub(super) fn clean(name: &str) -> &str {
    let name = name.trim();
    if let Some(open) = name.rfind('(')
        && let Some(inside) = name[open + 1..].strip_suffix(')')
        && EFFORTS.iter().any(|(word, label)| {
            inside.eq_ignore_ascii_case(word) || inside.eq_ignore_ascii_case(label)
        })
    {
        return name[..open].trim_end();
    }
    split_effort(name).0.trim_end()
}

/// The name and effort shown for `selected`.
pub fn label(selected: Option<&str>, models: &[Model]) -> (String, Option<&'static str>) {
    let Some(id) = selected.filter(|id| !id.is_empty()) else {
        return ("Default model".into(), None);
    };
    let (base, effort) = split_effort(id);
    let named = |m: &&Model| !m.name.is_empty() && m.name != m.id;
    let model = models
        .iter()
        .filter(named)
        .find(|m| m.id == id)
        .or_else(|| {
            models
                .iter()
                .filter(named)
                .find(|m| split_effort(&m.id).0 == base)
        });
    let name = match model {
        Some(model) => clean(&model.name),
        None => base.split_once('/').map_or(base, |(_, rest)| rest),
    };
    (name.to_owned(), effort)
}
