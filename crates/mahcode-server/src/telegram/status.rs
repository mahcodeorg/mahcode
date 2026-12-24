//! The status object the settings page reads.

use std::time::Instant;

use serde_json::{Value, json};

use super::{Role, TelegramHandle};

impl TelegramHandle {
    /// Settings view. `can_manage` is false for relay callers, who never see
    /// the linking code.
    pub fn status_json(&self, can_manage: bool) -> Value {
        let shared = self.lock();
        let connected = shared.connected();
        let enabled = connected && shared.stored.enabled;
        let linked = !shared.stored.links.is_empty();
        let state = if !connected {
            "not_connected"
        } else if enabled && shared.problem.as_ref().is_some_and(|p| p.receiving) {
            "error"
        } else if enabled && !shared.polling {
            "connecting"
        } else if linked {
            "linked"
        } else {
            "connected"
        };
        let bot = shared
            .stored
            .bot
            .as_ref()
            .filter(|_| connected)
            .map(|b| json!({ "name": b.name, "username": b.username }));
        let accounts: Vec<Value> = shared
            .stored
            .links
            .iter()
            // Personal pairings are listed per bot.
            .filter(|_| connected && shared.role == Role::System)
            .map(|(id, link)| {
                json!({
                    "user_id": id.to_string(),
                    "name": link.name,
                    "username": link.username,
                    "linked_at": link.linked_at,
                })
            })
            .collect();
        let link = shared
            .pending
            .as_ref()
            .filter(|p| can_manage && connected && !linked && p.expires > Instant::now())
            .zip(shared.stored.bot.as_ref())
            .map(|(pending, bot)| {
                let url = format!("https://t.me/{}?start={}", bot.username, pending.code);
                json!({ "qr": qr_rows(&url), "url": url, "expires_at": pending.expires_at })
            });
        json!({
            "state": state,
            "enabled": enabled,
            "can_manage": can_manage,
            "bot": bot,
            "accounts": accounts,
            "link": link,
            "error": shared.problem.as_ref().filter(|_| connected)
                .map(|p| json!({ "code": p.code, "message": p.message })),
        })
    }
}

/// QR modules as rows of `0`/`1`, drawn by the client.
pub(super) fn qr_rows(text: &str) -> Vec<String> {
    let Ok(code) = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::M) else {
        return Vec::new();
    };
    code.to_colors()
        .chunks(code.width())
        .map(|row| {
            row.iter()
                .map(|c| if *c == qrcode::Color::Dark { '1' } else { '0' })
                .collect()
        })
        .collect()
}
