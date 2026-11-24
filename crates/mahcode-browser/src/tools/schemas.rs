//! Descriptions and JSON schemas of the extension-executed browser tools.
//! Parameters follow Claude in Chrome so existing prompts and skills apply.

use serde_json::{Value, json};

/// One relay tool: agent name suffix, extension tool name, docs, schema.
pub struct RelaySpec {
    pub name: &'static str,
    pub remote: &'static str,
    pub description: &'static str,
    pub schema: fn() -> Value,
}

fn tab_id() -> Value {
    json!({"type": "integer", "description": "Tab to act on (from browser_tabs_context). Omit for the session's active tab."})
}

pub const RELAY_TOOLS: &[RelaySpec] = &[
    RelaySpec {
        name: "tabs_context",
        remote: "tabs_context_mcp",
        description: "List the tabs in this session's mahcode tab group (id, title, url). Call first. \
            With createIfEmpty the group is created in a new window. Tools act only on tabs in the group.",
        schema: || json!({"type": "object", "properties": {
            "createIfEmpty": {"type": "boolean", "description": "Create the tab group (new window, blank tab) when it does not exist."}
        }}),
    },
    RelaySpec {
        name: "tabs_create",
        remote: "tabs_create_mcp",
        description: "Open a new empty tab in the session's tab group. By default the tab is created active; pass active: false to make it inactive.",
        schema: || json!({"type": "object", "properties": {
            "active": {"type": "boolean", "description": "Whether the new tab should be active (default true)."}
        }}),
    },
    RelaySpec {
        name: "tabs_close",
        remote: "tabs_close_mcp",
        description: "Close a tab of the session's tab group.",
        schema: || json!({"type": "object", "properties": {"tabId": tab_id()}, "required": ["tabId"]}),
    },
    RelaySpec {
        name: "navigate",
        remote: "navigate",
        description: "Load a URL in a tab (protocol optional, https assumed), or \"back\" / \"forward\" in history. Waits for the load.",
        schema: || json!({"type": "object", "properties": {
            "url": {"type": "string", "description": "URL, or \"back\" / \"forward\"."},
            "tabId": tab_id()
        }, "required": ["url"]}),
    },
    RelaySpec {
        name: "computer",
        remote: "computer",
        description: "Mouse and keyboard in a tab, plus screenshots. Coordinates are CSS pixels of the latest screenshot; \
            `ref` (from browser_read_page/browser_find) may replace `coordinate` for clicks. Actions: left_click, right_click, \
            double_click, triple_click, hover, left_click_drag (start_coordinate → coordinate), type (text), key (space-separated \
            keys/chords such as \"Enter\", \"cmd+a\"), scroll (scroll_direction, scroll_amount), scroll_to (ref), wait (duration s), \
            screenshot, zoom (region x0,y0,x1,y1). Take a screenshot before clicking by coordinate. \
            With `save_to`, a screenshot/zoom image is also written to that file (workspace-relative path; \
            outside the workspace asks permission) so it can be shown to the user.",
        schema: || json!({"type": "object", "properties": {
            "action": {"type": "string", "enum": ["left_click", "right_click", "double_click", "triple_click", "hover",
                "left_click_drag", "type", "key", "scroll", "scroll_to", "wait", "screenshot", "zoom"]},
            "coordinate": {"type": "array", "items": {"type": "number"}, "description": "[x, y] in CSS pixels."},
            "start_coordinate": {"type": "array", "items": {"type": "number"}, "description": "Drag start [x, y]."},
            "ref": {"type": "string", "description": "Element ref such as ref_12."},
            "text": {"type": "string", "description": "Text to type, or keys for `key`."},
            "modifiers": {"type": "string", "description": "Click modifiers: ctrl, shift, alt, cmd, joined with +."},
            "scroll_direction": {"type": "string", "enum": ["up", "down", "left", "right"]},
            "scroll_amount": {"type": "number", "description": "Wheel ticks, default 3."},
            "duration": {"type": "number", "description": "Seconds for `wait` (max 10)."},
            "repeat": {"type": "number", "description": "Repeat count for `key`."},
            "region": {"type": "array", "items": {"type": "number"}, "description": "[x0, y0, x1, y1] for `zoom`."},
            "save_to": {"type": "string", "description": "screenshot/zoom: also save the image to this file (extension added from the format when missing)."},
            "tabId": tab_id()
        }, "required": ["action"]}),
    },
    RelaySpec {
        name: "read_page",
        remote: "read_page",
        description: "Accessibility-style outline of the page; interactive elements carry ref_N ids usable by other tools. \
            Prefer this over screenshots for reading structure.",
        schema: || json!({"type": "object", "properties": {
            "filter": {"type": "string", "enum": ["all", "interactive"], "description": "\"interactive\": only visible controls."},
            "depth": {"type": "number", "description": "Max tree depth (default 15)."},
            "ref_id": {"type": "string", "description": "Only the subtree of this ref."},
            "max_chars": {"type": "number", "description": "Output cap (default 50000)."},
            "tabId": tab_id()
        }}),
    },
    RelaySpec {
        name: "find",
        remote: "find",
        description: "Find up to 20 page elements matching a description (\"login button\", \"search box\") and return their refs.",
        schema: || json!({"type": "object", "properties": {
            "query": {"type": "string"}, "tabId": tab_id()
        }, "required": ["query"]}),
    },
    RelaySpec {
        name: "form_input",
        remote: "form_input",
        description: "Set the value of an input, textarea, select (option value or text), checkbox (boolean) or contenteditable by ref.",
        schema: || json!({"type": "object", "properties": {
            "ref": {"type": "string"},
            "value": {"description": "String, number or boolean."},
            "tabId": tab_id()
        }, "required": ["ref", "value"]}),
    },
    RelaySpec {
        name: "get_page_text",
        remote: "get_page_text",
        description: "Visible text of the page, main/article content first.",
        schema: || json!({"type": "object", "properties": {
            "max_chars": {"type": "number", "description": "Output cap (default 50000)."}, "tabId": tab_id()
        }}),
    },
    RelaySpec {
        name: "javascript",
        remote: "javascript_tool",
        description: "Run JavaScript in the page for inspection (REPL semantics: top-level await, the last expression is returned as JSON).",
        schema: || json!({"type": "object", "properties": {
            "text": {"type": "string", "description": "Code to evaluate."}, "tabId": tab_id()
        }, "required": ["text"]}),
    },
    RelaySpec {
        name: "console",
        remote: "read_console_messages",
        description: "Console messages of a tab (since the tab's domain last changed).",
        schema: || json!({"type": "object", "properties": {
            "onlyErrors": {"type": "boolean"},
            "pattern": {"type": "string", "description": "Substring filter."},
            "limit": {"type": "number", "description": "Default 50."},
            "clear": {"type": "boolean", "description": "Clear the buffer after reading."},
            "tabId": tab_id()
        }}),
    },
    RelaySpec {
        name: "network",
        remote: "read_network_requests",
        description: "Network requests of a tab (method, URL, status, type), or one response body by requestId.",
        schema: || json!({"type": "object", "properties": {
            "urlPattern": {"type": "string", "description": "Substring filter on the URL."},
            "requestId": {"type": "string", "description": "Return this request's response body."},
            "limit": {"type": "number", "description": "Default 50."},
            "clear": {"type": "boolean"},
            "tabId": tab_id()
        }}),
    },
    RelaySpec {
        name: "resize_window",
        remote: "resize_window",
        description: "Resize the window holding a tab to width × height (CSS pixels).",
        schema: || json!({"type": "object", "properties": {
            "width": {"type": "number"}, "height": {"type": "number"}, "tabId": tab_id()
        }, "required": ["width", "height"]}),
    },
    RelaySpec {
        name: "file_upload",
        remote: "file_upload",
        description: "Attach local files (absolute paths) to a file input by ref.",
        schema: || json!({"type": "object", "properties": {
            "paths": {"type": "array", "items": {"type": "string"}},
            "ref": {"type": "string"},
            "tabId": tab_id()
        }, "required": ["paths", "ref"]}),
    },
    RelaySpec {
        name: "batch",
        remote: "browser_batch",
        description: "Run several browser tool calls in one round trip, in order, stopping at the first error. Each item is \
            {name, input} where name is the tool without the browser_ prefix (e.g. \"computer\", \"navigate\") and input is \
            its usual arguments. Use when you can predict two or more steps.",
        schema: || json!({"type": "object", "properties": {
            "actions": {"type": "array", "items": {"type": "object", "properties": {
                "name": {"type": "string"}, "input": {"type": "object"}
            }, "required": ["name", "input"]}}
        }, "required": ["actions"]}),
    },
];
