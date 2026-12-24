//! Light argument checks and the `tool_call` wrapper.

use mahcode_core::tool_deferral::TOOL_CALL;
use serde_json::{Value, json};

/// The real call inside `tool_call` arguments. `None` when malformed.
pub(super) fn unwrap_call(wrapper: &Value) -> Option<(String, Value)> {
    let name = wrapper.get("name")?.as_str()?.trim();
    if name.is_empty() || name == TOOL_CALL {
        return None;
    }
    let arguments = match wrapper.get("arguments") {
        None | Some(Value::Null) => json!({}),
        // Some models send the object as a JSON string.
        Some(Value::String(text)) => serde_json::from_str::<Value>(text)
            .ok()
            .filter(Value::is_object)
            .unwrap_or_else(|| Value::String(text.clone())),
        Some(other) => other.clone(),
    };
    Some((name.to_string(), arguments))
}

/// Problems certain to make the call invalid: reported without running it.
pub(super) fn blocking_problems(schema: &Value, arguments: &Value) -> Vec<String> {
    let Some(map) = arguments.as_object() else {
        return vec!["arguments must be a JSON object".into()];
    };
    schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|key| !map.contains_key(*key))
        .map(|key| format!("missing required argument '{key}'"))
        .collect()
}

fn is_a(value: &Value, kind: &str) -> bool {
    match kind {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "null" => value.is_null(),
        _ => true,
    }
}

/// Every mismatch worth explaining after a tool has already failed.
pub(super) fn problems(schema: &Value, arguments: &Value) -> Vec<String> {
    let mut problems = blocking_problems(schema, arguments);
    let (Some(map), Some(properties)) = (arguments.as_object(), schema["properties"].as_object()) else {
        return problems;
    };
    for (key, value) in map {
        let Some(property) = properties.get(key) else {
            if schema["additionalProperties"] == false {
                problems.push(format!("unknown argument '{key}'"));
            }
            continue;
        };
        let kinds: Vec<&str> = match &property["type"] {
            Value::String(kind) => vec![kind],
            Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        if !kinds.is_empty() && !kinds.iter().any(|kind| is_a(value, kind)) {
            problems.push(format!("argument '{key}' must be {}", kinds.join(" or ")));
        } else if let Some(options) = property["enum"].as_array()
            && !options.contains(value)
        {
            problems.push(format!("argument '{key}' must be one of {}", property["enum"]));
        }
    }
    problems
}
