//! Model family colours, short model names and context-window gauge calculations.

pub const GAUGE_WARN_RATIO: f32 = 0.7;
pub const GAUGE_DANGER_RATIO: f32 = 0.9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelFamily {
    Claude,
    Gemini,
    OpenAi,
    DeepSeek,
    Other,
    Neutral,
}

/// Map a model id (`anthropic/claude-opus-4-5`, `gpt-5`, ...) to a provider family.
pub fn model_family(model: Option<&str>) -> ModelFamily {
    let Some(raw) = model else {
        return ModelFamily::Neutral;
    };
    let id = raw.to_ascii_lowercase();
    if ["claude", "anthropic", "opus", "sonnet", "haiku"]
        .iter()
        .any(|k| id.contains(k))
    {
        return ModelFamily::Claude;
    }
    if ["gemini", "google", "gemma", "antigravity"]
        .iter()
        .any(|k| id.contains(k))
    {
        return ModelFamily::Gemini;
    }
    if ["gpt", "openai", "codex"].iter().any(|k| id.contains(k)) || has_o_series_token(&id) {
        return ModelFamily::OpenAi;
    }
    if id.contains("deepseek") {
        return ModelFamily::DeepSeek;
    }
    if [
        "glm", "qwen", "kimi", "moonshot", "minimax", "zhipu", "mistral", "llama", "grok",
    ]
    .iter()
    .any(|k| id.contains(k))
    {
        return ModelFamily::Other;
    }
    ModelFamily::Neutral
}

fn has_o_series_token(id: &str) -> bool {
    let bytes = id.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'o'
            && i + 1 < bytes.len()
            && bytes[i + 1].is_ascii_digit()
            && (i == 0 || matches!(bytes[i - 1], b'/' | b'-' | b'_'))
        {
            return true;
        }
    }
    false
}

/// Short model label for a pill: drops provider prefix, effort suffix, date stamps and vendor prefix.
pub fn short_model_name(model: Option<&str>) -> Option<String> {
    let raw = model?.trim();
    if raw.is_empty() {
        return None;
    }
    let mut id = raw.rsplit('/').next().unwrap_or(raw).to_owned();
    // Strip effort suffix: -low, #medium, :high, etc.
    for sep in ['-', ':', '#'] {
        if let Some((head, tail)) = id.rsplit_once(sep) {
            let lower = tail.to_ascii_lowercase();
            if matches!(lower.as_str(), "low" | "medium" | "high" | "xhigh" | "max") {
                id = head.to_owned();
                break;
            }
        }
    }
    // Strip -YYYYMMDD or @YYYYMMDD.
    if id.len() > 9 {
        let bytes = id.as_bytes();
        let tail = &bytes[bytes.len() - 8..];
        let sep = bytes[bytes.len() - 9];
        if (sep == b'-' || sep == b'@') && tail.iter().all(u8::is_ascii_digit) {
            id.truncate(id.len() - 9);
        }
    }
    // Strip -latest.
    if id.to_ascii_lowercase().ends_with("-latest") {
        id.truncate(id.len() - 7);
    }
    // Strip leading claude- / anthropic-.
    let lower = id.to_ascii_lowercase();
    for prefix in [
        "claude-",
        "claude_",
        "claude ",
        "anthropic-",
        "anthropic_",
        "anthropic ",
    ] {
        if lower.starts_with(prefix) {
            id = id[prefix.len()..].to_owned();
            break;
        }
    }
    // Replace digit-digit with digit.digit (e.g. 5-5 -> 5.5).
    let chars: Vec<char> = id.chars().collect();
    let mut dotted = String::with_capacity(id.len());
    for i in 0..chars.len() {
        let c = chars[i];
        if c == '-'
            && i > 0
            && i + 1 < chars.len()
            && chars[i - 1].is_ascii_digit()
            && chars[i + 1].is_ascii_digit()
            && !(i + 2 < chars.len() && chars[i + 2].is_ascii_digit())
        {
            dotted.push('.');
        } else if c == '-' || c == '_' {
            dotted.push(' ');
        } else {
            dotted.push(c);
        }
    }
    let cleaned = dotted.split_whitespace().collect::<Vec<_>>().join(" ");
    (!cleaned.is_empty()).then_some(cleaned)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GaugeLevel {
    Ok,
    Warn,
    Danger,
}

pub fn gauge_level(ratio: f32) -> GaugeLevel {
    if ratio >= GAUGE_DANGER_RATIO {
        GaugeLevel::Danger
    } else if ratio >= GAUGE_WARN_RATIO {
        GaugeLevel::Warn
    } else {
        GaugeLevel::Ok
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextGauge {
    pub used: Option<u64>,
    pub window: Option<u64>,
    pub ratio: Option<f32>,
    pub percent: Option<u32>,
    pub level: GaugeLevel,
    pub percent_label: String,
}

pub fn format_tokens(n: u64) -> String {
    if n < 1_000 {
        n.to_string()
    } else if n < 10_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else if n < 1_000_000 {
        format!("{}k", (n as f64 / 1_000.0).round() as u64)
    } else {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    }
}

/// Context usage calculation matching `sessionCardStats.ts`.
pub fn context_gauge(context_tokens: Option<u64>, context_window: Option<u64>) -> ContextGauge {
    let used = context_tokens.filter(|&v| v > 0);
    let window = context_window.filter(|&v| v > 0);
    match (used, window) {
        (Some(u), Some(w)) if u <= w => {
            let ratio = u as f32 / w as f32;
            let percent = (ratio * 100.0).round() as u32;
            ContextGauge {
                used: Some(u),
                window: Some(w),
                ratio: Some(ratio),
                percent: Some(percent),
                level: gauge_level(ratio),
                percent_label: format!("{percent}%"),
            }
        }
        (Some(u), Some(w)) => ContextGauge {
            used: Some(u),
            window: Some(w),
            ratio: Some(1.0),
            percent: None,
            level: GaugeLevel::Danger,
            percent_label: ">100%".to_owned(),
        },
        (Some(u), None) => ContextGauge {
            used: Some(u),
            window: None,
            ratio: None,
            percent: None,
            level: GaugeLevel::Ok,
            percent_label: format_tokens(u),
        },
        (None, w) => ContextGauge {
            used: None,
            window: w,
            ratio: None,
            percent: None,
            level: GaugeLevel::Ok,
            percent_label: "—".to_owned(),
        },
    }
}
