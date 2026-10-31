use serde_json::{Map, Value};

use super::types::*;

const MAX_TEXT: usize = 8 * 1024 * 1024;
const MAX_IMAGE: usize = 12 * 1024 * 1024;

pub(super) fn search(raw: Value) -> Result<SearchResponse, super::ProviderUnavailable> {
    let parts = parts(&raw);
    ensure_success(&raw, parts.payload, &parts.metadata)?;
    let payload = parts.payload;
    let debug_results = raw
        .get("_meta")
        .and_then(|meta| meta.get("com.donsetch/search-debug"))
        .and_then(|debug| debug.get("results"))
        .and_then(Value::as_array);
    let result_values = debug_results
        .or_else(|| payload.get("results").and_then(Value::as_array))
        .or_else(|| parts.metadata.get("results").and_then(Value::as_array))
        .or_else(|| payload.get("items").and_then(Value::as_array))
        .or_else(|| payload.get("web_results").and_then(Value::as_array));
    let results = result_values
        .map(|values| values.iter().filter_map(search_result).collect())
        .unwrap_or_default();
    let metadata = reported_metadata(&raw, payload, &parts.metadata);
    let next_cursor = string(
        payload,
        &["next_cursor", "nextCursor", "cursor", "continuation"],
    )
    .or_else(|| string(&metadata, &["next_cursor", "nextCursor", "cursor"]));
    Ok(SearchResponse {
        results,
        metadata,
        next_cursor,
        text: bounded(&parts.text)?,
    })
}

pub(super) fn fetch(raw: Value) -> Result<FetchResponse, super::ProviderUnavailable> {
    let parts = parts(&raw);
    ensure_success(&raw, parts.payload, &parts.metadata)?;
    let payload = parts.payload;
    let markdown = string(payload, &["markdown", "content", "body", "text"]).unwrap_or(parts.text);
    let mut read_status = string(payload, &["read_status", "readStatus", "status"])
        .or_else(|| string(&parts.metadata, &["read_status", "readStatus", "status"]));
    let content_ok = bool_value(payload, &["content_ok"])
        .or_else(|| bool_value(&parts.metadata, &["content_ok"]));
    let thin = bool_value(payload, &["thin"]).unwrap_or(false)
        || bool_value(&parts.metadata, &["thin"]).unwrap_or(false);
    if read_status.is_none() {
        read_status = if content_ok == Some(false) {
            Some("unresolved".into())
        } else if thin {
            Some("thin".into())
        } else {
            None
        };
    }
    let partial = bool_value(payload, &["partial", "truncated", "incomplete"]).unwrap_or(false)
        || bool_value(&parts.metadata, &["partial", "truncated", "incomplete"]).unwrap_or(false)
        || bool_value(payload, &["content_complete"]) == Some(false)
        || bool_value(&parts.metadata, &["content_complete"]) == Some(false)
        || content_ok == Some(false)
        || thin
        || read_status.as_deref().is_some_and(|status| {
            matches!(
                status.to_ascii_lowercase().as_str(),
                "partial" | "truncated" | "incomplete" | "unresolved" | "thin"
            )
        });
    let mut warnings = strings(
        payload
            .get("warnings")
            .or_else(|| parts.metadata.get("warnings")),
    );
    if let Some(next_action) = payload
        .get("next_action")
        .or_else(|| parts.metadata.get("next_action"))
        .and_then(warning_text)
    {
        warnings.push(format!("Next action: {next_action}"));
    }
    let next_offset = number(payload, &["next_offset", "nextOffset", "offset"])
        .or_else(|| number(&parts.metadata, &["next_offset", "nextOffset"]));
    Ok(FetchResponse {
        url: string(payload, &["url", "source_url", "sourceUrl"])
            .or_else(|| string(&parts.metadata, &["url", "source_url", "sourceUrl"])),
        title: string(payload, &["title"]).or_else(|| string(&parts.metadata, &["title"])),
        markdown: bounded(&markdown)?,
        partial,
        content_complete: !partial,
        read_status,
        warnings,
        metadata: reported_metadata(&raw, payload, &parts.metadata),
        next_cursor: string(payload, &["next_cursor", "nextCursor", "cursor"])
            .or_else(|| string(&parts.metadata, &["next_cursor", "nextCursor", "cursor"])),
        next_offset,
    })
}

pub(super) fn crawl(raw: Value) -> Result<CrawlResponse, super::ProviderUnavailable> {
    let parts = parts(&raw);
    ensure_success(&raw, parts.payload, &parts.metadata)?;
    let payload = parts.payload;
    let pages = payload
        .get("pages")
        .or_else(|| payload.get("results"))
        .or_else(|| parts.metadata.get("pages"))
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(crawl_page).collect())
        .unwrap_or_default();
    let next_cursor =
        string(payload, &["next_cursor", "nextCursor", "resume", "cursor"]).or_else(|| {
            string(
                &parts.metadata,
                &["next_cursor", "nextCursor", "resume", "cursor"],
            )
        });
    let complete = bool_value(payload, &["complete", "finished", "done"])
        .or_else(|| bool_value(&parts.metadata, &["complete", "finished", "done"]))
        .unwrap_or(next_cursor.is_none());
    Ok(CrawlResponse {
        pages,
        metadata: reported_metadata(&raw, payload, &parts.metadata),
        next_cursor,
        complete,
        text: bounded(&parts.text)?,
    })
}

pub(super) fn screenshot(raw: Value) -> Result<ScreenshotResponse, super::ProviderUnavailable> {
    let parts = parts(&raw);
    ensure_success(&raw, parts.payload, &parts.metadata)?;
    let payload = parts.payload;
    let image = payload.get("image").unwrap_or(payload);
    let mime_type = string(image, &["mimeType", "mime_type", "mime"])
        .or_else(|| string(payload, &["mimeType", "mime_type"]))
        .unwrap_or_else(|| "image/png".to_owned());
    if !mime_type.starts_with("image/") || mime_type.len() > 64 {
        return Err(super::ProviderUnavailable(
            "DonSeTch screenshot returned an invalid image MIME type".into(),
        ));
    }
    let data = image
        .get("data")
        .and_then(Value::as_str)
        .or_else(|| payload.get("data").and_then(Value::as_str))
        .or_else(|| {
            raw.get("content")
                .and_then(Value::as_array)
                .and_then(|items| {
                    items.iter().find_map(|item| {
                        (item.get("type").and_then(Value::as_str) == Some("image"))
                            .then(|| item.get("data").and_then(Value::as_str))
                            .flatten()
                    })
                })
        })
        .ok_or_else(|| {
            super::ProviderUnavailable(
                "DonSeTch screenshot response contained no image bytes".into(),
            )
        })?;
    if data.len() > MAX_IMAGE * 2 {
        return Err(super::ProviderUnavailable(
            "DonSeTch screenshot exceeded size limit".into(),
        ));
    }
    let bytes =
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, data).map_err(|_| {
            super::ProviderUnavailable("DonSeTch screenshot contained invalid base64".into())
        })?;
    if bytes.len() > MAX_IMAGE {
        return Err(super::ProviderUnavailable(
            "DonSeTch screenshot exceeded size limit".into(),
        ));
    }
    Ok(ScreenshotResponse {
        url: string(payload, &["url", "source_url"]),
        mime_type,
        bytes,
        metadata: reported_metadata(&raw, payload, &parts.metadata),
    })
}

fn ensure_success(
    raw: &Value,
    payload: &Value,
    metadata: &Value,
) -> Result<(), super::ProviderUnavailable> {
    if [payload, metadata]
        .iter()
        .any(|value| value.get("ok").and_then(Value::as_bool) == Some(false))
        || raw
            .get("result")
            .and_then(|result| result.get("ok"))
            .and_then(Value::as_bool)
            == Some(false)
    {
        let code = failure_code(raw, payload, metadata);
        return Err(tool_failure(code, raw, payload, metadata));
    }
    if let Some(code) = failure_code(raw, payload, metadata) {
        return Err(tool_failure(Some(code), raw, payload, metadata));
    }
    Ok(())
}

fn failure_code(raw: &Value, payload: &Value, metadata: &Value) -> Option<String> {
    let candidates = [
        metadata.get("code"),
        payload.get("code"),
        payload.get("result").and_then(|result| result.get("code")),
        raw.get("code"),
        raw.get("result").and_then(|result| result.get("code")),
    ];
    candidates.into_iter().flatten().find_map(|value| {
        if let Some(code) = value.as_i64() {
            return (code >= 400).then(|| code.to_string());
        }
        let code = value.as_str()?;
        let normalized = code.to_ascii_lowercase();
        let indicates_failure = normalized.contains("error")
            || normalized.contains("fail")
            || normalized.contains("invalid")
            || normalized.contains("timeout")
            || normalized.contains("unauthor")
            || normalized.contains("forbidden")
            || normalized.starts_with("err_");
        indicates_failure.then(|| code.to_owned())
    })
}

fn tool_failure(
    code: Option<String>,
    raw: &Value,
    payload: &Value,
    metadata: &Value,
) -> super::ProviderUnavailable {
    let message = [metadata, payload, raw]
        .iter()
        .find_map(|value| {
            value
                .get("error")
                .or_else(|| value.get("message"))
                .and_then(Value::as_str)
        })
        .filter(|message| !message.is_empty())
        .map(|message| truncate(message, 240));
    let details = match (code, message) {
        (Some(code), Some(message)) => format!(" (code {code}): {message}"),
        (Some(code), None) => format!(" (code {code})"),
        (None, Some(message)) => format!(": {message}"),
        (None, None) => String::new(),
    };
    super::ProviderUnavailable(format!("DonSeTch web operation failed{details}"))
}

fn truncate(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

struct Parts<'a> {
    payload: &'a Value,
    metadata: Value,
    text: String,
}

fn parts(raw: &Value) -> Parts<'_> {
    if let Some(payload) = raw.get("structuredContent") {
        let mut text = content_text(raw);
        if text.is_empty() {
            text = string(payload, &["text", "markdown", "content"]).unwrap_or_default();
        }
        return Parts {
            payload,
            metadata: payload.get("metadata").cloned().unwrap_or(Value::Null),
            text,
        };
    }
    let mut metadata = Value::Null;
    let mut text = Vec::new();
    if let Some(content) = raw.get("content").and_then(Value::as_array) {
        for item in content {
            let Some(body) = item.get("text").and_then(Value::as_str) else {
                continue;
            };
            let (meta, remainder) = parse_meta(body);
            if !meta.is_null() {
                metadata = meta;
            }
            if !remainder.is_empty() {
                text.push(remainder.to_owned());
            }
        }
    }
    let text = text.join("\n\n");
    Parts {
        payload: raw,
        metadata,
        text,
    }
}

fn parse_meta(body: &str) -> (Value, &str) {
    let Some(rest) = body.strip_prefix("[meta]") else {
        return (Value::Null, body);
    };
    let rest = rest.trim_start_matches(['\r', '\n', ' ', '\t']);
    for (index, _) in rest.match_indices('{') {
        if let Some(end) = json_object_end(&rest[index..])
            && let Ok(meta) = serde_json::from_str::<Value>(&rest[index..index + end])
        {
            return (meta, rest[index + end..].trim());
        }
    }
    (Value::Null, body)
}

fn json_object_end(text: &str) -> Option<usize> {
    let mut depth = 0;
    let mut quoted = false;
    let mut escape = false;
    for (index, byte) in text.bytes().enumerate() {
        if quoted {
            if escape {
                escape = false;
            } else if byte == b'\\' {
                escape = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else if byte == b'"' {
            quoted = true;
        } else if byte == b'{' {
            depth += 1;
        } else if byte == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(index + 1);
            }
        }
    }
    None
}

fn content_text(raw: &Value) -> String {
    raw.get("content")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n\n")
        })
        .unwrap_or_default()
}

fn search_result(value: &Value) -> Option<SearchResult> {
    Some(SearchResult {
        title: string(value, &["title"]).unwrap_or_default(),
        url: string(value, &["url", "link"]).unwrap_or_default(),
        snippet: string(value, &["snippet", "description", "summary"]).unwrap_or_default(),
        source: string(value, &["source", "engine", "provider"]),
        score: value.get("score").and_then(Value::as_f64),
        consensus: string(value, &["consensus", "agreement"]),
    })
}

fn crawl_page(value: &Value) -> Option<CrawlPage> {
    let partial = bool_value(value, &["partial", "truncated"]).unwrap_or(false)
        || bool_value(value, &["content_complete"]) == Some(false)
        || value
            .get("next_offset")
            .is_some_and(|next_offset| !next_offset.is_null());
    Some(CrawlPage {
        url: string(value, &["url"]).unwrap_or_default(),
        title: string(value, &["title"]),
        markdown: string(value, &["markdown", "content", "text"]).unwrap_or_default(),
        partial,
    })
}

fn metadata(raw: &Value, payload: &Value) -> Value {
    payload
        .get("metadata")
        .cloned()
        .or_else(|| raw.get("metadata").cloned())
        .unwrap_or_else(|| {
            let mut selected = Map::new();
            for key in [
                "available_sources",
                "unavailable_sources",
                "sources",
                "warnings",
                "partial",
                "truncated",
                "next_cursor",
                "nextCursor",
            ] {
                if let Some(value) = payload.get(key) {
                    selected.insert(key.into(), value.clone());
                }
            }
            Value::Object(selected)
        })
}

fn reported_metadata(raw: &Value, payload: &Value, envelope_metadata: &Value) -> Value {
    if !envelope_metadata.is_null() {
        envelope_metadata.clone()
    } else {
        metadata(raw, payload)
    }
}

fn string(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str).map(str::to_owned))
}
fn bool_value(value: &Value, keys: &[&str]) -> Option<bool> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_bool))
}
fn number(value: &Value, keys: &[&str]) -> Option<usize> {
    keys.iter().find_map(|key| {
        value
            .get(*key)
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
    })
}
fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn warning_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Array(items) => {
            let texts: Vec<_> = items.iter().filter_map(Value::as_str).collect();
            (!texts.is_empty()).then(|| texts.join("; "))
        }
        Value::Object(_) => Some(value.to_string()),
        _ => None,
    }
}
fn bounded(value: &str) -> Result<String, super::ProviderUnavailable> {
    if value.len() > MAX_TEXT {
        return Err(super::ProviderUnavailable(
            "DonSeTch response text exceeded size limit".into(),
        ));
    }
    Ok(value.to_owned())
}
