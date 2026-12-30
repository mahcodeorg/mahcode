//! HTTP requests for bot preferences. Every write is refused on saved fixture sources.

use std::path::Path;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::types::{
    AutomationInput, AutomationPatch, BotAccess, FullAutomationInput, MailboxInput,
    ModelCatalogItem, PermissionInfo, PersonalTelegramStatus, QuotaWarmupSettings, Refusal,
    RelayStatus, SchedulePreview, UsageHistory, UsageOverview, UsageProviderItem,
};
use crate::model::api::{self, Client};
use crate::model::overview::types::{Automation, MailboxInfo, McpServer, ProjectRecord, Run};
use crate::model::sidebar::types::UiState;
use crate::model::source::Source;
use crate::model::types::Bot;

pub(crate) fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub(crate) fn read_only() -> Refusal {
    Refusal::unreached("Saved responses are read only.".to_owned())
}

pub(crate) fn parse_refusal(status: u16, body: &str) -> Refusal {
    let value: Value = serde_json::from_str(body).unwrap_or_default();
    let code = value
        .get("error")
        .and_then(Value::as_str)
        .filter(|s| !s.contains(' '))
        .map(str::to_owned);
    let message = ["message", "detail", "error"]
        .iter()
        .find_map(|k| value.get(*k).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("The daemon answered {status}"));
    Refusal {
        status,
        code,
        message,
    }
}

fn parse_json<T: DeserializeOwned>(body: &str, what: &str) -> Result<T, Refusal> {
    serde_json::from_str(body).map_err(|e| Refusal::unreached(format!("unexpected {what}: {e}")))
}

pub(crate) fn request_json(
    client: &Client,
    method: &str,
    path: &str,
    body: Option<&Value>,
    timeout_secs: u64,
) -> Result<(u16, String), Refusal> {
    let url = format!("{}{path}", client.base);
    let timeout = Some(Duration::from_secs(timeout_secs));
    let payload = body
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| Refusal::unreached(e.to_string()))?;
    let response = match method {
        "GET" => client
            .agent
            .get(&url)
            .config()
            .http_status_as_error(false)
            .timeout_global(timeout)
            .build()
            .call(),
        "DELETE" => client
            .agent
            .delete(&url)
            .config()
            .http_status_as_error(false)
            .timeout_global(timeout)
            .build()
            .call(),
        "POST" => {
            let req = client
                .agent
                .post(&url)
                .config()
                .http_status_as_error(false)
                .timeout_global(timeout)
                .build();
            match payload {
                Some(s) => req.content_type("application/json").send(s),
                None => req.send_empty(),
            }
        }
        "PUT" => {
            let req = client
                .agent
                .put(&url)
                .config()
                .http_status_as_error(false)
                .timeout_global(timeout)
                .build();
            match payload {
                Some(s) => req.content_type("application/json").send(s),
                None => req.send_empty(),
            }
        }
        "PATCH" => {
            let req = client
                .agent
                .patch(&url)
                .config()
                .http_status_as_error(false)
                .timeout_global(timeout)
                .build();
            match payload {
                Some(s) => req.content_type("application/json").send(s),
                None => req.send_empty(),
            }
        }
        _ => return Err(Refusal::unreached(format!("unsupported method {method}"))),
    };
    let mut response = response.map_err(|e| {
        let msg = e.to_string();
        Refusal::unreached(msg)
    })?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    Ok((status, text))
}

pub(crate) fn call_json<T: DeserializeOwned>(
    client: &Client,
    method: &str,
    path: &str,
    body: Option<&Value>,
    timeout_secs: u64,
    what: &str,
) -> Result<T, Refusal> {
    let (status, text) = request_json(client, method, path, body, timeout_secs)?;
    if !(200..300).contains(&status) {
        return Err(parse_refusal(status, &text));
    }
    parse_json(&text, what)
}

pub(crate) fn fixture_read<T: DeserializeOwned>(
    dir: &Path,
    name: &str,
    empty: &str,
) -> Result<T, Refusal> {
    if let Ok(err) = std::fs::read_to_string(dir.join(format!("{name}.error"))) {
        return Err(Refusal::unreached(err.trim().to_owned()));
    }
    let body = std::fs::read_to_string(dir.join(format!("{name}.json")))
        .unwrap_or_else(|_| empty.to_owned());
    parse_json(&body, name)
}

pub(crate) fn daemon(source: &Source) -> Result<&Client, Refusal> {
    match source {
        Source::Daemon(client) => Ok(client),
        Source::Fixtures(_) => Err(read_only()),
    }
}

pub fn patch_bot(source: &Source, bot_id: &str, patch: &Value) -> Result<Bot, Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/bots/{}", encode(bot_id));
    call_json(client, "PATCH", &path, Some(patch), 30, "bot")
}

pub fn delete_bot(source: &Source, bot_id: &str, delete_folder: bool) -> Result<(), Refusal> {
    let client = daemon(source)?;
    let path = if delete_folder {
        format!("/api/bots/{}?delete_folder=true", encode(bot_id))
    } else {
        format!("/api/bots/{}", encode(bot_id))
    };
    let (status, text) = request_json(client, "DELETE", &path, None, 30)?;
    if !(200..300).contains(&status) && status != 404 {
        return Err(parse_refusal(status, &text));
    }
    Ok(())
}

pub fn set_bot_private(
    source: &Source,
    bot_id: &str,
    is_private: bool,
    confirm_name: Option<&str>,
) -> Result<Bot, Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/bots/{}/private", encode(bot_id));
    let mut body = json!({ "private": is_private });
    if let Some(name) = confirm_name {
        body["confirm_name"] = Value::String(name.to_owned());
    }
    call_json(client, "PUT", &path, Some(&body), 90, "bot")
}

pub fn list_permissions(
    source: &Source,
    model: Option<&str>,
) -> Result<Vec<PermissionInfo>, Refusal> {
    match source {
        Source::Fixtures(dir) => fixture_read(dir, "bot-permissions", "[]"),
        Source::Daemon(client) => {
            let path = match model.filter(|m| !m.is_empty()) {
                Some(m) => format!("/api/bot-permissions?model={}", encode(m)),
                None => "/api/bot-permissions".to_owned(),
            };
            call_json(client, "GET", &path, None, 30, "permissions")
        }
    }
}

pub fn get_access(source: &Source, bot_id: &str) -> Result<BotAccess, Refusal> {
    match source {
        Source::Fixtures(dir) => fixture_read(dir, &format!("access_{bot_id}"), "{}"),
        Source::Daemon(client) => {
            let path = format!("/api/bots/{}/access", encode(bot_id));
            call_json(client, "GET", &path, None, 30, "access")
        }
    }
}

pub fn add_folder(
    source: &Source,
    bot_id: &str,
    folder_path: &str,
    write: bool,
) -> Result<BotAccess, Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/bots/{}/access/folders", encode(bot_id));
    let body = json!({ "path": folder_path, "write": write });
    call_json(client, "POST", &path, Some(&body), 30, "access")
}

pub fn remove_folder(source: &Source, bot_id: &str, folder_id: &str) -> Result<BotAccess, Refusal> {
    let client = daemon(source)?;
    let path = format!(
        "/api/bots/{}/access/folders/{}",
        encode(bot_id),
        encode(folder_id)
    );
    call_json(client, "DELETE", &path, None, 30, "access")
}

pub fn set_access_send_to(
    source: &Source,
    bot_id: &str,
    via_bot_id: Option<&str>,
) -> Result<BotAccess, Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/bots/{}/access/send-to", encode(bot_id));
    let body = json!({ "bot_id": via_bot_id });
    call_json(client, "PUT", &path, Some(&body), 30, "access")
}

pub fn answer_access_request(
    source: &Source,
    bot_id: &str,
    request_id: &str,
    answer: &str,
) -> Result<BotAccess, Refusal> {
    let client = daemon(source)?;
    let path = format!(
        "/api/bots/{}/access/requests/{}",
        encode(bot_id),
        encode(request_id)
    );
    let body = json!({ "answer": answer });
    call_json(client, "POST", &path, Some(&body), 30, "access")
}

pub fn get_mailbox(source: &Source, bot_id: &str) -> Result<MailboxInfo, Refusal> {
    match source {
        Source::Fixtures(dir) => fixture_read(dir, &format!("mailbox_{bot_id}"), "{}"),
        Source::Daemon(client) => {
            let path = format!("/api/bots/{}/mailbox", encode(bot_id));
            call_json(client, "GET", &path, None, 30, "mailbox")
        }
    }
}

pub fn save_mailbox(
    source: &Source,
    bot_id: &str,
    input: &MailboxInput,
) -> Result<MailboxInfo, Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/bots/{}/mailbox", encode(bot_id));
    let body = serde_json::to_value(input).map_err(|e| Refusal::unreached(e.to_string()))?;
    call_json(client, "PUT", &path, Some(&body), 100, "mailbox")
}

pub fn check_mailbox(
    source: &Source,
    bot_id: &str,
) -> Result<(String, Option<MailboxInfo>), Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/bots/{}/mailbox/check", encode(bot_id));
    let value: Value = call_json(client, "POST", &path, None, 100, "mailbox check")?;
    let summary = value
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let info = value
        .get("info")
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    Ok((summary, info))
}

pub fn list_schedules(source: &Source, bot_id: &str) -> Result<Vec<Automation>, Refusal> {
    #[derive(serde::Deserialize)]
    struct List {
        #[serde(default)]
        automations: Vec<Automation>,
    }
    let list: List = match source {
        Source::Fixtures(dir) => fixture_read(dir, &format!("automations_{bot_id}"), "{}")?,
        Source::Daemon(client) => {
            let path = format!("/api/automations?target_bot_id={}", encode(bot_id));
            call_json(client, "GET", &path, None, 30, "schedules")?
        }
    };
    Ok(list
        .automations
        .into_iter()
        .filter(|a| a.target_bot_id.as_deref() == Some(bot_id))
        .collect())
}

pub fn create_schedule(source: &Source, input: &AutomationInput) -> Result<Automation, Refusal> {
    let client = daemon(source)?;
    let body = serde_json::to_value(input).map_err(|e| Refusal::unreached(e.to_string()))?;
    call_json(
        client,
        "POST",
        "/api/automations",
        Some(&body),
        30,
        "schedule",
    )
}

pub fn update_schedule(
    source: &Source,
    id: &str,
    patch: &AutomationPatch,
) -> Result<Automation, Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/automations/{}", encode(id));
    let body = serde_json::to_value(patch).map_err(|e| Refusal::unreached(e.to_string()))?;
    call_json(client, "PATCH", &path, Some(&body), 30, "schedule")
}

pub fn delete_schedule(source: &Source, id: &str) -> Result<(), Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/automations/{}", encode(id));
    let (status, text) = request_json(client, "DELETE", &path, None, 30)?;
    if !(200..300).contains(&status) && status != 404 {
        return Err(parse_refusal(status, &text));
    }
    Ok(())
}

pub fn run_schedule(source: &Source, id: &str) -> Result<(), Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/automations/{}/run", encode(id));
    let (status, text) = request_json(client, "POST", &path, None, 30)?;
    if !(200..300).contains(&status) {
        return Err(parse_refusal(status, &text));
    }
    Ok(())
}

pub fn preview_schedule(source: &Source, schedule: &Value) -> Result<SchedulePreview, Refusal> {
    let client = daemon(source)?;
    let body = json!({ "schedule": schedule });
    call_json(
        client,
        "POST",
        "/api/automations/preview",
        Some(&body),
        30,
        "schedule preview",
    )
}

pub fn list_all_automations(source: &Source) -> Result<Vec<Automation>, Refusal> {
    #[derive(serde::Deserialize)]
    struct List {
        #[serde(default)]
        automations: Vec<Automation>,
    }
    let list: List = match source {
        Source::Fixtures(dir) => fixture_read(dir, "automations", "{}")?,
        Source::Daemon(client) => {
            call_json(client, "GET", "/api/automations", None, 30, "automations")?
        }
    };
    Ok(list.automations)
}

pub fn list_projects(source: &Source) -> Result<Vec<ProjectRecord>, Refusal> {
    match source {
        Source::Fixtures(dir) => fixture_read(dir, "projects", "[]"),
        Source::Daemon(client) => call_json(client, "GET", "/api/projects", None, 30, "projects"),
    }
}

pub fn create_full_automation(
    source: &Source,
    input: &FullAutomationInput,
) -> Result<Automation, Refusal> {
    let client = daemon(source)?;
    let body = serde_json::to_value(input).map_err(|e| Refusal::unreached(e.to_string()))?;
    call_json(
        client,
        "POST",
        "/api/automations",
        Some(&body),
        30,
        "automation",
    )
}

pub fn update_full_automation(
    source: &Source,
    id: &str,
    input: &FullAutomationInput,
) -> Result<Automation, Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/automations/{}", encode(id));
    let body = serde_json::to_value(input).map_err(|e| Refusal::unreached(e.to_string()))?;
    call_json(client, "PATCH", &path, Some(&body), 30, "automation")
}

pub fn run_automation(source: &Source, id: &str) -> Result<Run, Refusal> {
    #[derive(serde::Deserialize)]
    struct Resp {
        run: Run,
    }
    let client = daemon(source)?;
    let path = format!("/api/automations/{}/run", encode(id));
    let resp: Resp = call_json(client, "POST", &path, None, 30, "automation run")?;
    Ok(resp.run)
}

pub fn list_automation_runs(source: &Source, id: &str, limit: usize) -> Result<Vec<Run>, Refusal> {
    #[derive(serde::Deserialize)]
    struct List {
        #[serde(default)]
        runs: Vec<Run>,
    }
    let list: List = match source {
        Source::Fixtures(dir) => fixture_read(dir, &format!("automation_runs_{id}"), "{}")?,
        Source::Daemon(client) => {
            let path = format!("/api/automations/{}/runs?limit={limit}", encode(id));
            call_json(client, "GET", &path, None, 30, "automation runs")?
        }
    };
    Ok(list.runs)
}

pub fn telegram_status(source: &Source) -> Result<PersonalTelegramStatus, Refusal> {
    match source {
        Source::Fixtures(dir) => fixture_read(dir, "telegram", "{}"),
        Source::Daemon(client) => call_json(
            client,
            "GET",
            "/api/v1/telegram/personal/status",
            None,
            30,
            "telegram status",
        ),
    }
}

pub fn telegram_invite(source: &Source, bot_id: &str) -> Result<PersonalTelegramStatus, Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/v1/telegram/personal/bots/{}/invite", encode(bot_id));
    call_json(client, "POST", &path, None, 30, "telegram status")
}

pub fn telegram_cancel_invite(
    source: &Source,
    bot_id: &str,
) -> Result<PersonalTelegramStatus, Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/v1/telegram/personal/bots/{}/invite", encode(bot_id));
    call_json(client, "DELETE", &path, None, 30, "telegram status")
}

pub fn telegram_unpair(source: &Source, bot_id: &str) -> Result<PersonalTelegramStatus, Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/v1/telegram/personal/bots/{}/pairing", encode(bot_id));
    call_json(client, "DELETE", &path, None, 30, "telegram status")
}

pub fn load_ui_state(source: &Source) -> Result<UiState, Refusal> {
    match source {
        Source::Fixtures(dir) => {
            let path = dir.join("ui-state.json");
            let raw = match std::fs::read_to_string(path) {
                Ok(text) => text,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => "{}".to_owned(),
                Err(e) => return Err(Refusal::unreached(e.to_string())),
            };
            api::parse_ui_state(&raw).map_err(Refusal::unreached)
        }
        Source::Daemon(client) => {
            let (status, text) = request_json(client, "GET", "/api/ui-state", None, 10)?;
            if !(200..300).contains(&status) {
                return Err(parse_refusal(status, &text));
            }
            api::parse_ui_state(&text).map_err(Refusal::unreached)
        }
    }
}

pub fn put_ui_state(
    source: &Source,
    base_revision: u64,
    patch: &Value,
) -> Result<UiState, Refusal> {
    let client = daemon(source)?;
    let mut rev = base_revision;
    for attempt in 0..2 {
        let body = json!({
            "base_revision": rev,
            "patch": patch,
        });
        let (status, text) = request_json(client, "PUT", "/api/ui-state", Some(&body), 10)?;
        if (200..300).contains(&status) {
            return api::parse_ui_state(&text).map_err(Refusal::unreached);
        }
        if status == 409 && attempt == 0 {
            let fresh = load_ui_state(source)?;
            rev = fresh.revision;
            continue;
        }
        return Err(parse_refusal(status, &text));
    }
    Err(Refusal::unreached("conflict retrying ui-state".to_owned()))
}

pub fn load_usage_overview(source: &Source) -> Result<UsageOverview, Refusal> {
    match source {
        Source::Fixtures(dir) => fixture_read(dir, "usage", r#"{"providers":[]}"#),
        Source::Daemon(client) => call_json(client, "GET", "/api/usage", None, 10, "usage"),
    }
}

pub fn refresh_usage_all(source: &Source) -> Result<UsageOverview, Refusal> {
    match source {
        Source::Fixtures(dir) => fixture_read(dir, "usage", r#"{"providers":[]}"#),
        Source::Daemon(client) => {
            call_json(client, "POST", "/api/usage/refresh", None, 30, "usage")
        }
    }
}

pub fn refresh_usage_provider(
    source: &Source,
    provider: &str,
) -> Result<UsageProviderItem, Refusal> {
    match source {
        Source::Fixtures(dir) => {
            let overview = load_usage_overview(source)?;
            overview
                .providers
                .into_iter()
                .find(|p| p.id == provider)
                .ok_or_else(|| {
                    Refusal::unreached(format!(
                        "provider '{provider}' missing in {}",
                        dir.display()
                    ))
                })
        }
        Source::Daemon(client) => {
            let path = format!("/api/usage/{}/refresh", encode(provider));
            call_json(client, "POST", &path, None, 30, "usage")
        }
    }
}

pub fn load_usage_history(
    source: &Source,
    provider: &str,
    window: &str,
    since: Option<&str>,
) -> Result<UsageHistory, Refusal> {
    match source {
        Source::Fixtures(dir) => {
            let scoped = format!("usage-history_{provider}_{window}");
            if dir.join(format!("{scoped}.json")).exists()
                || dir.join(format!("{scoped}.error")).exists()
            {
                fixture_read(dir, &scoped, r#"{"points":[]}"#)
            } else {
                fixture_read(dir, "usage-history", r#"{"points":[]}"#)
            }
        }
        Source::Daemon(client) => {
            let mut path = format!(
                "/api/usage/history?provider={}&window={}",
                encode(provider),
                encode(window)
            );
            if let Some(since) = since {
                path.push_str("&since=");
                path.push_str(&encode(since));
            }
            let (status, text) = request_json(client, "GET", &path, None, 10)?;
            if status == 404 {
                return Ok(UsageHistory::default());
            }
            if !(200..300).contains(&status) {
                return Err(parse_refusal(status, &text));
            }
            serde_json::from_str(&text)
                .map_err(|e| Refusal::unreached(format!("unexpected usage history response: {e}")))
        }
    }
}

pub fn load_relay_status(source: &Source) -> Result<RelayStatus, Refusal> {
    match source {
        Source::Fixtures(dir) => fixture_read(dir, "relay-status", r#"{"state":"disabled"}"#),
        Source::Daemon(client) => call_json(
            client,
            "GET",
            "/api/v1/relay/status",
            None,
            10,
            "relay status",
        ),
    }
}

pub fn load_quota_warmup(source: &Source) -> Result<QuotaWarmupSettings, Refusal> {
    match source {
        Source::Fixtures(dir) => {
            fixture_read(dir, "quota-warmup", r#"{"enabled":false,"model":null}"#)
        }
        Source::Daemon(client) => call_json(
            client,
            "GET",
            "/api/antigravity/quota-warmup",
            None,
            10,
            "quota warm-up settings",
        ),
    }
}

pub fn save_quota_warmup(
    source: &Source,
    settings: &QuotaWarmupSettings,
) -> Result<QuotaWarmupSettings, Refusal> {
    let client = daemon(source)?;
    let body = serde_json::to_value(settings).map_err(|e| Refusal::unreached(e.to_string()))?;
    call_json(
        client,
        "PUT",
        "/api/antigravity/quota-warmup",
        Some(&body),
        10,
        "quota warm-up settings",
    )
}

pub fn load_models_catalog(source: &Source) -> Result<Vec<ModelCatalogItem>, Refusal> {
    match source {
        Source::Fixtures(dir) => fixture_read(dir, "models", "[]"),
        Source::Daemon(client) => call_json(client, "GET", "/api/models", None, 10, "models"),
    }
}

pub fn list_session_mcp(
    source: &Source,
    session_id: &str,
    refresh: bool,
) -> Result<Vec<McpServer>, Refusal> {
    match source {
        Source::Fixtures(dir) => {
            let scoped = format!("mcp_{session_id}");
            if dir.join(format!("{scoped}.error")).exists()
                || dir.join(format!("{scoped}.json")).exists()
            {
                fixture_read(dir, &scoped, "[]")
            } else {
                fixture_read(dir, "mcp", "[]")
            }
        }
        Source::Daemon(client) => {
            let path = super::mcp::session_mcp_path(session_id, refresh);
            let timeout = if refresh { 60 } else { 15 };
            call_json(client, "GET", &path, None, timeout, "MCP servers")
        }
    }
}
