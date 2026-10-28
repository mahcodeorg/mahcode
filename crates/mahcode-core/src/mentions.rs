//! Shared parsing for skill mentions used by input completion and dispatch.

/// An `@skill` token under the cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillMention {
    /// Byte offset of the `@` character.
    pub start: usize,
    /// Byte offset immediately after the token.
    pub end: usize,
    /// Text following `@` (possibly empty while completing).
    pub query: String,
}

/// Return the active `@` token containing the byte cursor, excluding email
/// addresses and tokens embedded in another word.
pub fn active_skill_mention(text: &str, cursor: usize) -> Option<SkillMention> {
    if cursor > text.len() || !text.is_char_boundary(cursor) {
        return None;
    }
    let prefix = &text[..cursor];
    let start = prefix.rfind('@')?;
    let before = text[..start].chars().next_back();
    if before.is_some_and(|ch| is_word_char(ch) || ch == '.') {
        return None;
    }
    let suffix = &text[cursor..];
    let suffix_len = suffix
        .char_indices()
        .find_map(|(index, ch)| (!is_name_char(ch)).then_some(index))
        .unwrap_or(suffix.len());
    let end = cursor + suffix_len;
    let query = &text[start + 1..end];
    if !query.chars().all(is_name_char) {
        return None;
    }
    Some(SkillMention {
        start,
        end,
        query: query.to_string(),
    })
}

/// Check names accepted by the registry fallback and mention parser.
pub fn skill_name_is_safe(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && name.chars().all(is_name_char)
        && name != "."
        && name != ".."
}

fn is_name_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_')
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

#[cfg(test)]
#[path = "mentions_tests.rs"]
mod tests;
