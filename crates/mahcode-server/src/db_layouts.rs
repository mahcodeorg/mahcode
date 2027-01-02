//! Persistence for synced UI state (`app_preferences["ui_state"]`) and
//! per-workspace tab/split layouts (`workspace_layouts`), matching
//! `frontend/src/api/uiState.ts` (tag v1.12.0) (§4.7).

use chrono::{SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db::Database;
use crate::error::ServerError;

pub const UI_STATE_PREF_KEY: &str = "ui_state";
pub const PINNED_TABS_MAX_ITEMS: usize = 50;
pub const PINNED_TAB_KINDS: &[&str] = &[
    "session",
    "terminal",
    "diff",
    "file",
    "memories",
    "automations",
];
/// Cap on the user-defined bot order (`bot_order`, bot ids).
pub const BOT_ORDER_MAX_ITEMS: usize = 512;
pub const LAYOUT_MAX_BYTES: usize = 64 * 1024;
pub const LAYOUT_MAX_GROUPS: usize = 16;
pub const LAYOUT_MAX_TABS: usize = 200;
pub const LAYOUT_MIN_RATIO: f64 = 0.1;
pub const LAYOUT_MAX_RATIO: f64 = 0.9;

const LAYOUT_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS workspace_layouts (
    workspace_id TEXT PRIMARY KEY REFERENCES workspaces(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    layout_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
";

/// A single server-synced pinned tab item shared across all connected devices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedTabItem {
    pub id: String,
    pub kind: String,
    #[serde(rename = "ref")]
    pub tab_ref: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiStateDocument {
    pub revision: u64,
    pub prefs: Value,
    pub active_workspace_id: Option<String>,
    #[serde(default)]
    pub pinned_tabs: Vec<PinnedTabItem>,
    /// Bot ids in the order the user arranged them in the Bots view. Bots not
    /// listed follow in creation order.
    #[serde(default)]
    pub bot_order: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutDocument {
    pub workspace_id: String,
    pub revision: u64,
    pub layout: Option<Value>,
}

pub fn default_ui_prefs() -> Value {
    json!({
        "sidebar": {
            "view": "projects",
            "group_by": "project",
            "sort": "manual",
            "filter": "all",
            "show_archived": false,
            "show_external_worktrees": false,
            "show_empty_primary": true,
            "show_models": true,
            "host_filter": [],
            "collapsed": []
        },
        "panels": {
            "sidebar_open": true,
            "sidebar_width": 420,
            "right_panel_open": false,
            "right_panel_tab": "changes",
            "right_panel_width": 420,
            "status_bar_visible": true
        },
        "usage": {
            "mode": "used",
            "hidden": [],
            "order": ["claude", "codex", "antigravity", "opencode-go"]
        }
    })
}

impl Default for UiStateDocument {
    fn default() -> Self {
        Self {
            revision: 0,
            prefs: default_ui_prefs(),
            active_workspace_id: None,
            pinned_tabs: Vec::new(),
            bot_order: Vec::new(),
        }
    }
}

pub(crate) fn migrate_layouts(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(LAYOUT_SCHEMA)?;
    Ok(())
}

fn now_ts() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn merge_object_level(target: &mut Value, patch: &Value) -> Result<(), String> {
    let Some(patch_map) = patch.as_object() else {
        return Err("expected object".to_string());
    };
    if !target.is_object() {
        *target = json!({});
    }
    let dst = target.as_object_mut().expect("object ensured");
    for (key, value) in patch_map {
        dst.insert(key.clone(), value.clone());
    }
    Ok(())
}

/// Serialized `UiStateDocument` cap (64 KiB).
pub(crate) const UI_STATE_MAX_BYTES: usize = 64 * 1024;
const UI_STRING_ARRAY_MAX_ITEMS: usize = 512;
const UI_STRING_MAX_LEN: usize = 256;
const UI_WIDTH_MAX: i64 = 4000;

enum UiPref {
    Bool,
    Enum(&'static [&'static str]),
    Strings,
    Width,
}

fn ui_pref_schema(section: &str, key: &str) -> Option<UiPref> {
    use UiPref::*;
    Some(match (section, key) {
        ("sidebar", "view") => Enum(&["projects", "bots", "personal"]),
        ("sidebar", "group_by") => Enum(&["project", "status", "none"]),
        ("sidebar", "sort") => Enum(&["recent", "name", "manual"]),
        ("sidebar", "filter") => Enum(&["all", "active", "unread"]),
        (
            "sidebar",
            "show_archived" | "show_external_worktrees" | "show_empty_primary" | "show_models",
        ) => Bool,
        ("sidebar", "host_filter" | "collapsed") => Strings,
        ("panels", "sidebar_open" | "right_panel_open" | "status_bar_visible") => Bool,
        ("panels", "right_panel_tab") => Enum(&["changes", "checks", "notes"]),
        ("panels", "sidebar_width" | "right_panel_width") => Width,
        ("panels", "status_bar_hidden") => Strings,
        ("usage", "mode") => Enum(&["used", "left"]),
        ("usage", "hidden" | "order") => Strings,
        _ => return None,
    })
}

fn validate_ui_pref(section: &str, key: &str, value: &Value) -> Result<(), String> {
    let Some(kind) = ui_pref_schema(section, key) else {
        return Err(format!("unknown pref: prefs.{section}.{key}"));
    };
    let ok = match kind {
        UiPref::Bool => value.is_boolean(),
        UiPref::Enum(allowed) => value.as_str().is_some_and(|v| allowed.contains(&v)),
        UiPref::Width => value
            .as_i64()
            .is_some_and(|n| (0..=UI_WIDTH_MAX).contains(&n)),
        UiPref::Strings => value.as_array().is_some_and(|items| {
            items.len() <= UI_STRING_ARRAY_MAX_ITEMS
                && items
                    .iter()
                    .all(|i| i.as_str().is_some_and(|s| s.len() <= UI_STRING_MAX_LEN))
        }),
    };
    if ok {
        Ok(())
    } else {
        Err(format!("invalid value for prefs.{section}.{key}"))
    }
}

fn validate_optional_str(
    obj: &serde_json::Map<String, Value>,
    field: &str,
    index: usize,
) -> Result<Option<String>, String> {
    match obj.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.len() <= UI_STRING_MAX_LEN => Ok(Some(s.clone())),
        _ => Err(format!(
            "patch.pinned_tabs[{index}].{field} must be a string <= {UI_STRING_MAX_LEN} chars or null"
        )),
    }
}

pub(crate) fn validate_pinned_tabs(value: &Value) -> Result<Vec<PinnedTabItem>, String> {
    use std::collections::HashSet;

    let Some(items) = value.as_array() else {
        return Err("patch.pinned_tabs must be an array".to_string());
    };
    if items.len() > PINNED_TABS_MAX_ITEMS {
        return Err(format!(
            "patch.pinned_tabs exceeds max {PINNED_TABS_MAX_ITEMS} items"
        ));
    }

    let mut seen_ids = HashSet::with_capacity(items.len());
    let mut seen_refs = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len());

    for (index, item) in items.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            return Err(format!("patch.pinned_tabs[{index}] must be an object"));
        };
        for key in obj.keys() {
            if !matches!(
                key.as_str(),
                "id" | "kind" | "ref" | "title" | "workspace_id" | "project_id"
            ) {
                return Err(format!("unknown key in patch.pinned_tabs[{index}]: {key}"));
            }
        }
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= UI_STRING_MAX_LEN)
            .ok_or_else(|| {
                format!("patch.pinned_tabs[{index}].id must be a non-empty string <= {UI_STRING_MAX_LEN} chars")
            })?;
        if !seen_ids.insert(id.to_string()) {
            return Err(format!("duplicate pinned tab id: {id}"));
        }
        let kind = obj
            .get("kind")
            .and_then(Value::as_str)
            .filter(|s| PINNED_TAB_KINDS.contains(s))
            .ok_or_else(|| format!("invalid pinned tab kind at index {index}"))?;
        let tab_ref = obj
            .get("ref")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= UI_STRING_MAX_LEN)
            .ok_or_else(|| {
                format!("patch.pinned_tabs[{index}].ref must be a non-empty string <= {UI_STRING_MAX_LEN} chars")
            })?;
        if !seen_refs.insert((kind.to_string(), tab_ref.to_string())) {
            return Err(format!("duplicate pinned tab ref: {kind}:{tab_ref}"));
        }
        out.push(PinnedTabItem {
            id: id.to_string(),
            kind: kind.to_string(),
            tab_ref: tab_ref.to_string(),
            title: validate_optional_str(obj, "title", index)?,
            workspace_id: validate_optional_str(obj, "workspace_id", index)?,
            project_id: validate_optional_str(obj, "project_id", index)?,
        });
    }
    Ok(out)
}

fn validate_bot_order(value: &Value) -> Result<Vec<String>, String> {
    let ids = value
        .as_array()
        .filter(|items| items.len() <= BOT_ORDER_MAX_ITEMS)
        .ok_or_else(|| {
            format!("patch.bot_order must be an array of at most {BOT_ORDER_MAX_ITEMS} ids")
        })?;
    let mut seen = std::collections::HashSet::with_capacity(ids.len());
    ids.iter()
        .map(|id| {
            id.as_str()
                .filter(|s| !s.is_empty() && s.len() <= UI_STRING_MAX_LEN && seen.insert(*s))
                .map(str::to_string)
                .ok_or_else(|| "patch.bot_order ids must be unique non-empty strings".to_string())
        })
        .collect()
}

/// The removed `smart` sort, from stored state or an older client, is `manual`.
fn retire_smart_sort(sort: &mut Value) {
    if sort == "smart" {
        *sort = json!("manual");
    }
}

pub(crate) fn apply_ui_state_patch(
    doc: &mut UiStateDocument,
    patch: &Value,
) -> Result<(), String> {
    let Some(map) = patch.as_object() else {
        return Err("patch must be a JSON object".to_string());
    };
    for key in map.keys() {
        if !matches!(
            key.as_str(),
            "prefs" | "active_workspace_id" | "pinned_tabs" | "bot_order"
        ) {
            return Err(format!("unknown patch key: {key}"));
        }
    }
    if let Some(prefs_patch) = map.get("prefs") {
        let Some(prefs_map) = prefs_patch.as_object() else {
            return Err("patch.prefs must be a JSON object".to_string());
        };
        if !doc.prefs.is_object() {
            doc.prefs = default_ui_prefs();
        }
        for (section, section_patch) in prefs_map {
            if section != "sidebar" && section != "panels" && section != "usage" {
                return Err(format!("unknown prefs section: {section}"));
            }
            if !section_patch.is_object() {
                return Err(format!("patch.prefs.{section}: expected object"));
            };
            let mut section_patch = section_patch.clone();
            if section == "sidebar"
                && let Some(sort) = section_patch.get_mut("sort")
            {
                retire_smart_sort(sort);
            }
            for (key, value) in section_patch.as_object().into_iter().flatten() {
                validate_ui_pref(section, key, value)?;
            }
            let target = doc
                .prefs
                .as_object_mut()
                .expect("prefs object")
                .entry(section.clone())
                .or_insert_with(|| json!({}));
            merge_object_level(target, &section_patch)
                .map_err(|e| format!("patch.prefs.{section}: {e}"))?;
        }
    }
    if let Some(ws_id) = map.get("active_workspace_id") {
        match ws_id {
            Value::Null => doc.active_workspace_id = None,
            Value::String(id) => doc.active_workspace_id = Some(id.clone()),
            _ => return Err("patch.active_workspace_id must be a string or null".to_string()),
        }
    }
    if let Some(pinned_tabs) = map.get("pinned_tabs") {
        doc.pinned_tabs = validate_pinned_tabs(pinned_tabs)?;
    }
    if let Some(bot_order) = map.get("bot_order") {
        doc.bot_order = validate_bot_order(bot_order)?;
    }
    Ok(())
}

fn validate_layout_node(
    node: &Value,
    groups: &serde_json::Map<String, Value>,
) -> Result<(), String> {
    let Some(obj) = node.as_object() else {
        return Err("layout node must be an object".to_string());
    };
    match obj.get("type").and_then(Value::as_str) {
        Some("leaf") => {
            let group_id = obj
                .get("group_id")
                .and_then(Value::as_str)
                .ok_or_else(|| "leaf node missing group_id".to_string())?;
            if !groups.contains_key(group_id) {
                return Err(format!("dangling group_id in root: {group_id}"));
            }
            Ok(())
        }
        Some("split") => {
            let dir = obj.get("dir").and_then(Value::as_str);
            if dir != Some("row") && dir != Some("column") {
                return Err("split dir must be 'row' or 'column'".to_string());
            }
            let ratio = obj
                .get("ratio")
                .and_then(Value::as_f64)
                .ok_or_else(|| "split node missing numeric ratio".to_string())?;
            if !(LAYOUT_MIN_RATIO..=LAYOUT_MAX_RATIO).contains(&ratio) {
                return Err(format!(
                    "split ratio {ratio} out of range [{LAYOUT_MIN_RATIO}, {LAYOUT_MAX_RATIO}]"
                ));
            }
            let a = obj
                .get("a")
                .ok_or_else(|| "split node missing child 'a'".to_string())?;
            let b = obj
                .get("b")
                .ok_or_else(|| "split node missing child 'b'".to_string())?;
            validate_layout_node(a, groups)?;
            validate_layout_node(b, groups)
        }
        _ => Err("layout node type must be 'leaf' or 'split'".to_string()),
    }
}

pub(crate) fn validate_layout_json(layout: &Value) -> Result<String, String> {
    let encoded = serde_json::to_string(layout).map_err(|e| format!("encode layout: {e}"))?;
    if encoded.len() > LAYOUT_MAX_BYTES {
        return Err(format!(
            "layout exceeds max size of {LAYOUT_MAX_BYTES} bytes"
        ));
    }
    let Some(obj) = layout.as_object() else {
        return Err("layout must be a JSON object".to_string());
    };
    let tabs = obj
        .get("tabs")
        .and_then(Value::as_object)
        .ok_or_else(|| "layout.tabs must be an object".to_string())?;
    if tabs.len() > LAYOUT_MAX_TABS {
        return Err(format!("layout exceeds max {LAYOUT_MAX_TABS} tabs"));
    }
    let groups = obj
        .get("groups")
        .and_then(Value::as_object)
        .ok_or_else(|| "layout.groups must be an object".to_string())?;
    if groups.is_empty() || groups.len() > LAYOUT_MAX_GROUPS {
        return Err(format!(
            "layout groups count must be in 1..={LAYOUT_MAX_GROUPS}"
        ));
    }
    let active_group_id = obj
        .get("active_group_id")
        .and_then(Value::as_str)
        .ok_or_else(|| "layout.active_group_id must be a string".to_string())?;
    if !groups.contains_key(active_group_id) {
        return Err(format!("dangling active_group_id: {active_group_id}"));
    }
    let root = obj
        .get("root")
        .ok_or_else(|| "layout.root is required".to_string())?;
    validate_layout_node(root, groups)?;
    Ok(encoded)
}

fn read_ui_state_locked(conn: &Connection) -> Result<UiStateDocument, ServerError> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS app_preferences (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
        [],
    )?;
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_preferences WHERE key = ?1",
            params![UI_STATE_PREF_KEY],
            |row| row.get(0),
        )
        .optional()?;
    let Some(raw) = raw else {
        return Ok(UiStateDocument::default());
    };
    let mut doc: UiStateDocument = serde_json::from_str(&raw).unwrap_or_default();
    if let Some(sort) = doc.prefs.pointer_mut("/sidebar/sort") {
        retire_smart_sort(sort);
    }
    Ok(doc)
}

fn read_layout_locked(
    conn: &Connection,
    workspace_id: &str,
) -> Result<LayoutDocument, ServerError> {
    let row: Option<(i64, String)> = conn
        .query_row(
            "SELECT revision, layout_json FROM workspace_layouts WHERE workspace_id = ?1",
            params![workspace_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match row {
        Some((revision, json_str)) => Ok(LayoutDocument {
            workspace_id: workspace_id.to_string(),
            revision: revision.max(0) as u64,
            layout: Some(serde_json::from_str(&json_str)?),
        }),
        None => Ok(LayoutDocument {
            workspace_id: workspace_id.to_string(),
            revision: 0,
            layout: None,
        }),
    }
}

impl Database {
    pub fn get_ui_state(&self) -> Result<UiStateDocument, ServerError> {
        let conn = self.lock();
        read_ui_state_locked(&conn)
    }

    /// Returns `Ok(Ok(updated))` on success, or `Ok(Err(current))` on revision conflict.
    pub fn put_ui_state(
        &self,
        base_revision: u64,
        patch: &Value,
    ) -> Result<Result<UiStateDocument, UiStateDocument>, ServerError> {
        let conn = self.lock();
        let mut current = read_ui_state_locked(&conn)?;
        if current.revision != base_revision {
            return Ok(Err(current));
        }
        apply_ui_state_patch(&mut current, patch).map_err(ServerError::BadRequest)?;
        current.revision += 1;
        let encoded = serde_json::to_string(&current)?;
        if encoded.len() > UI_STATE_MAX_BYTES {
            return Err(ServerError::BadRequest(format!(
                "ui state exceeds {UI_STATE_MAX_BYTES} bytes"
            )));
        }
        conn.execute(
            "INSERT INTO app_preferences (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![UI_STATE_PREF_KEY, encoded],
        )?;
        Ok(Ok(current))
    }

    pub fn get_workspace_layout(&self, workspace_id: &str) -> Result<LayoutDocument, ServerError> {
        let conn = self.lock();
        read_layout_locked(&conn, workspace_id)
    }

    /// Returns `Ok(Ok(updated))` on success, or `Ok(Err(current))` on revision conflict.
    pub fn put_workspace_layout(
        &self,
        workspace_id: &str,
        base_revision: u64,
        layout_json: &str,
        layout_value: &Value,
    ) -> Result<Result<LayoutDocument, LayoutDocument>, ServerError> {
        let conn = self.lock();
        let current = read_layout_locked(&conn, workspace_id)?;
        if current.revision != base_revision {
            return Ok(Err(current));
        }
        let next_rev = current.revision + 1;
        let now = now_ts();
        conn.execute(
            "INSERT INTO workspace_layouts (workspace_id, revision, layout_json, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(workspace_id) DO UPDATE SET
               revision = excluded.revision,
               layout_json = excluded.layout_json,
               updated_at = excluded.updated_at",
            params![workspace_id, next_rev as i64, layout_json, now],
        )?;
        Ok(Ok(LayoutDocument {
            workspace_id: workspace_id.to_string(),
            revision: next_rev,
            layout: Some(layout_value.clone()),
        }))
    }
}
