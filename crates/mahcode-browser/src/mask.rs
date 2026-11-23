//! Secret masking for browser tool output (defense in depth; the extension
//! masks first with `extension/lib/mask.js`, which uses the same catalogue).
//!
//! Pattern catalogue ported from whg517/browser-bridge
//! `extension/src/shared/masking.ts` (Apache-2.0; source tarball retrieved
//! 2026-11-23, newest release 0.7.1); see `NOTICE`.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::{Captures, Regex};

/// `(pattern, replacement)`, applied in order: issuer-prefixed keys first so
/// they claim the whole token, then generic shapes.
static PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (r"\bsk[-_][A-Za-z0-9_-]{16,}", "••••[key]"), // OpenAI / Anthropic / Stripe
        (r"\bgh[pousr]_[A-Za-z0-9]{16,}", "••••[key]"), // GitHub
        (r"\bxox[baprs]-[A-Za-z0-9-]{10,}", "••••[key]"), // Slack
        (r"\bAKIA[0-9A-Z]{16}\b", "••••[key]"),        // AWS access key id
        (r"\bAIza[0-9A-Za-z_-]{35}", "••••[key]"),     // Google API key
        (r"\bey[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{4,}\.[A-Za-z0-9_-]{4,}", "••••[jwt]"),
        (r"\b[a-fA-F0-9]{32,}\b", "••••[hex]"),
        (r"\b[0-9]{12,}\b", "••••[num]"),
        (r"(?i)\bbearer\s+[A-Za-z0-9._~+/-]{8,}=*", "Bearer ••••[redacted]"),
    ]
    .into_iter()
    .map(|(p, r)| (Regex::new(p).expect("mask pattern"), r))
    .collect()
});

/// `name = value` / `"name": "value"` where the name says it is a secret.
static SENSITIVE_PAIR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b([\w.-]*(?:token|password|passwd|secret|api[_-]?key|authorization|cookie|session[_-]?id|sessid|credential)[\w.-]*)("?\s*[:=]\s*)("[^"]*"|'[^']*'|[^\s"',;&#})\]]+)"#,
    )
    .expect("sensitive pair pattern")
});

/// Mask credentials in free text: provider API keys, JWTs, long hex (≥32)
/// and digit (≥12) runs, bearer tokens, and values of secret-named keys.
pub fn mask_secrets(text: &str) -> Cow<'_, str> {
    let mut out = Cow::Borrowed(text);
    for (pattern, replacement) in PATTERNS.iter() {
        if let Cow::Owned(s) = pattern.replace_all(&out, *replacement) {
            out = Cow::Owned(s);
        }
    }
    if let Cow::Owned(s) = SENSITIVE_PAIR.replace_all(&out, |c: &Captures<'_>| {
        let value = &c[3];
        let masked = if value.starts_with('"') {
            "\"••••[sensitive]\""
        } else if value.starts_with('\'') {
            "'••••[sensitive]'"
        } else {
            "••••[sensitive]"
        };
        format!("{}{}{masked}", &c[1], &c[2])
    }) {
        out = Cow::Owned(s);
    }
    out
}
