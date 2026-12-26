#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavigationDecision {
    AllowInApp,
    OpenExternal,
    Deny,
}

/// Extract `(scheme, authority)` in lowercase from an HTTP(S) URL.
pub fn url_origin(raw: &str) -> Option<(String, String)> {
    let (scheme, rest) = raw.split_once("://")?;
    let scheme_lower = scheme.to_ascii_lowercase();
    if scheme_lower != "http" && scheme_lower != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
    if authority.is_empty() {
        return None;
    }
    Some((scheme_lower, authority))
}

fn is_loopback_http(scheme: &str, authority: &str) -> bool {
    if scheme != "http" {
        return false;
    }
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

pub fn classify_navigation(
    uri: &str,
    app_url: &str,
    is_main_frame: bool,
) -> NavigationDecision {
    let lower = uri.trim().to_ascii_lowercase();
    if lower == "about:blank" || lower.starts_with("data:text/html") {
        return NavigationDecision::AllowInApp;
    }
    if !is_main_frame
        && (lower.starts_with("about:")
            || lower.starts_with("blob:")
            || lower.starts_with("data:"))
    {
        return NavigationDecision::AllowInApp;
    }

    let Some((scheme, authority)) = url_origin(uri) else {
        return NavigationDecision::Deny;
    };

    if let Some((app_scheme, app_authority)) = url_origin(app_url)
        && scheme == app_scheme
        && authority == app_authority
    {
        return NavigationDecision::AllowInApp;
    }

    if is_loopback_http(&scheme, &authority) {
        return NavigationDecision::AllowInApp;
    }

    NavigationDecision::OpenExternal
}

/// Whether `uri` matches the exact configured app origin (scheme + authority).
pub fn is_same_app_origin(uri: &str, app_url: &str) -> bool {
    matches!(
        (url_origin(uri), url_origin(app_url)),
        (Some(uri_origin), Some(app_origin)) if uri_origin == app_origin
    )
}

pub fn is_trusted_origin(uri: &str, app_url: &str) -> bool {
    let Some((scheme, authority)) = url_origin(uri) else {
        return false;
    };
    if let Some((app_scheme, app_authority)) = url_origin(app_url)
        && scheme == app_scheme
        && authority == app_authority
    {
        return true;
    }
    is_loopback_http(&scheme, &authority)
}

/// Whether a load failure should replace the view with the offline retry screen.
/// Ignores cancelled navigations, `data:` URLs, and non-target URIs.
pub fn should_show_offline_page(failed_uri: &str, app_url: &str, is_cancelled: bool) -> bool {
    if is_cancelled || failed_uri.trim().to_ascii_lowercase().starts_with("data:") {
        return false;
    }
    is_trusted_origin(failed_uri, app_url)
}

pub const MAX_CRASHES_IN_WINDOW: usize = 3;
pub const CRASH_WINDOW: std::time::Duration = std::time::Duration::from_secs(30);

/// Tracks web process crashes within a rolling time window to stop reload loops.
#[derive(Debug, Default)]
pub struct CrashTracker {
    timestamps: Vec<std::time::Instant>,
}

impl CrashTracker {
    /// Record a crash at `now`. Returns `true` if automatic reload is still
    /// allowed, or `false` once the retry cap within `CRASH_WINDOW` is reached.
    pub fn record_and_should_reload(&mut self, now: std::time::Instant) -> bool {
        self.timestamps
            .retain(|ts| now.saturating_duration_since(*ts) < CRASH_WINDOW);
        self.timestamps.push(now);
        self.timestamps.len() < MAX_CRASHES_IN_WINDOW
    }
}

pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn offline_html(target_url: &str, reason: &str) -> String {
    let safe_url = escape_html(target_url);
    let safe_reason = escape_html(reason);
    let js_url = serde_json_string(target_url);
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>mahcode</title>
<style>
  :root {{ color-scheme: dark; }}
  body {{
    margin: 0; min-height: 100vh; display: grid; place-items: center;
    background: #0d1117; color: #e6edf3; font-family: system-ui, -apple-system, sans-serif;
  }}
  .card {{
    max-width: 440px; padding: 28px; border-radius: 12px;
    background: #161b22; border: 1px solid #30363d; box-shadow: 0 12px 32px rgba(0,0,0,.45);
  }}
  h1 {{ margin: 0 0 8px; font-size: 18px; font-weight: 600; }}
  p {{ margin: 0 0 14px; font-size: 13px; line-height: 1.5; color: #8b949e; word-break: break-word; }}
  code {{ color: #c9d1d9; background: #0d1117; padding: 2px 6px; border-radius: 4px; }}
  button {{
    background: #238636; color: #fff; border: 0; border-radius: 6px;
    padding: 8px 14px; font-size: 13px; font-weight: 500; cursor: pointer;
  }}
  button:hover {{ background: #2ea043; }}
</style>
</head>
<body>
  <div class="card">
    <h1>Waiting for mahcode daemon</h1>
    <p>Could not reach <code>{safe_url}</code> ({safe_reason}).</p>
    <p>Retrying automatically every 2 seconds…</p>
    <button onclick="window.location.replace({js_url})">Retry now</button>
  </div>
  <script>
    setTimeout(function() {{ window.location.replace({js_url}); }}, 2000);
  </script>
</body>
</html>"#
    )
}

pub fn crash_html(target_url: &str) -> String {
    let safe_url = escape_html(target_url);
    let js_url = serde_json_string(target_url);
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>mahcode</title>
<style>
  :root {{ color-scheme: dark; }}
  body {{
    margin: 0; min-height: 100vh; display: grid; place-items: center;
    background: #0d1117; color: #e6edf3; font-family: system-ui, -apple-system, sans-serif;
  }}
  .card {{
    max-width: 440px; padding: 28px; border-radius: 12px;
    background: #161b22; border: 1px solid #30363d; box-shadow: 0 12px 32px rgba(0,0,0,.45);
  }}
  h1 {{ margin: 0 0 8px; font-size: 18px; font-weight: 600; }}
  p {{ margin: 0 0 14px; font-size: 13px; line-height: 1.5; color: #8b949e; word-break: break-word; }}
  code {{ color: #c9d1d9; background: #0d1117; padding: 2px 6px; border-radius: 4px; }}
  button {{
    background: #238636; color: #fff; border: 0; border-radius: 6px;
    padding: 8px 14px; font-size: 13px; font-weight: 500; cursor: pointer;
  }}
  button:hover {{ background: #2ea043; }}
</style>
</head>
<body>
  <div class="card">
    <h1>mahcode stopped unexpectedly</h1>
    <p>The page at <code>{safe_url}</code> crashed repeatedly, so automatic reload was paused.</p>
    <button onclick="window.location.replace({js_url})">Reload</button>
  </div>
</body>
</html>"#
    )
}

fn serde_json_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
