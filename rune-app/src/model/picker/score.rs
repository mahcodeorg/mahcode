//! How well a model matches what was typed, as `scoreModelMatch` in `lib/models.ts`: several
//! words, separators ignored (`glm52`), acronyms and skipped letters.

use crate::model::types::Model;

const SEPARATORS: [char; 8] = ['-', '_', '.', '/', ':', ' ', '(', ')'];

fn normalized(text: &str) -> Vec<char> {
    text.chars().filter(|c| !SEPARATORS.contains(c)).collect()
}

/// Whether a word starts at `at`.
fn boundary(raw: &[char], at: usize) -> bool {
    if at == 0 {
        return true;
    }
    let (prev, curr) = (raw[at - 1], raw[at]);
    matches!(prev, '-' | '_' | '.' | '/' | ':' | ' ' | '(')
        || (prev.is_ascii_lowercase() && curr.is_ascii_uppercase())
        || prev.is_ascii_digit() != curr.is_ascii_digit()
}

fn position(hay: &[char], needle: &[char]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// The best in-order match of `token`'s letters spread over `field`.
fn spread(token: &[char], raw: &[char], field: &[char]) -> f32 {
    let mut best = 0.0_f32;
    for start in (0..field.len()).filter(|&i| field[i] == token[0]) {
        let (mut at, mut previous, mut last) = (0, None::<usize>, start);
        let (mut boundaries, mut runs, mut points) = (0, 0, 0.0_f32);
        for (i, &letter) in field.iter().enumerate().skip(start) {
            if at == token.len() {
                break;
            }
            if letter != token[at] {
                continue;
            }
            points += 12.0;
            if boundary(raw, i) {
                boundaries += 1;
                points += 24.0;
            }
            match previous {
                Some(p) if i == p + 1 => {
                    runs += 1;
                    points += 22.0;
                }
                Some(p) => points -= (((i - p - 1) * 2) as f32).min(12.0),
                None => {}
            }
            previous = Some(i);
            last = i;
            at += 1;
        }
        if at != token.len()
            || last - start + 1 > token.len() * 4 + 4
            || (token.len() >= 3 && runs == 0 && boundaries < 2)
        {
            continue;
        }
        best = best.max((points - (start as f32).min(30.0)).max(1.0));
    }
    best
}

fn field_score(token: &str, raw: &str, may_spread: bool) -> f32 {
    let raw: Vec<char> = raw.chars().collect();
    // One lowercase letter per letter, so that positions in both agree.
    let field: Vec<char> = raw
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let letters: Vec<char> = token.chars().collect();
    if letters.is_empty() || field.is_empty() {
        return 0.0;
    }
    if field == letters {
        return 1000.0;
    }
    if field.starts_with(&letters) {
        return 850.0 - (((field.len() - letters.len()) as f32) * 0.5).min(100.0);
    }
    if let Some(at) = position(&field, &letters) {
        let base = if boundary(&raw, at) { 700.0 } else { 550.0 };
        return base - at as f32 * 2.0;
    }
    let letters = normalized(token);
    if letters.is_empty() {
        return 0.0;
    }
    let joined: Vec<char> = field
        .iter()
        .copied()
        .filter(|c| !SEPARATORS.contains(c))
        .collect();
    if let Some(at) = position(&joined, &letters) {
        return if at == 0 {
            500.0
        } else {
            420.0 - at as f32 * 2.0
        };
    }
    if may_spread {
        spread(&letters, &raw, &field)
    } else {
        0.0
    }
}

/// Zero when some word of `query` matches nothing. `label` is the provider's shown name.
pub fn score(model: &Model, query: &str, label: &str) -> f32 {
    let query = query.trim().to_lowercase();
    let slash = model.id.split_once('/');
    let short = slash.map_or(model.id.as_str(), |(_, rest)| rest);
    let fields = [
        (model.name.as_str(), 1.2, true),
        (short, 1.1, true),
        // Letters never spread across the `provider/model` slash.
        (model.id.as_str(), 1.0, slash.is_none()),
        (model.provider.as_str(), 0.9, true),
        (label, 0.9, true),
    ];
    let tokens: Vec<&str> = query.split_whitespace().collect();
    let mut total = 0.0;
    for token in &tokens {
        let best = fields
            .iter()
            .map(|(raw, weight, may)| field_score(token, raw, *may) * weight)
            .fold(0.0_f32, f32::max);
        if best <= 0.0 {
            return 0.0;
        }
        total += best;
    }
    if tokens.len() > 1 {
        let name = model.name.to_lowercase();
        let joined: String = normalized(&query).into_iter().collect();
        let name_joined: String = normalized(&name).into_iter().collect();
        if name.contains(&query)
            || short.to_lowercase().contains(&query)
            || (!joined.is_empty() && name_joined.contains(&joined))
        {
            total += 150.0;
        }
    }
    total + if model.is_default { 5.0 } else { 0.0 }
}
