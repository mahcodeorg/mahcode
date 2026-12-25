//! Plain notices from the daemon to the owner, on the system bot.

use super::TelegramHandle;

impl TelegramHandle {
    /// Tell the owner `text`. Does nothing while the system bot is off or
    /// unlinked; a failed send is only logged.
    pub(crate) async fn notify_owner(&self, text: &str) {
        let (api, chats) = {
            let shared = self.lock();
            if !shared.active() {
                return;
            }
            let chats: Vec<i64> = shared.stored.links.values().map(|l| l.chat_id).collect();
            let Ok(api) = shared.api() else { return };
            (api, chats)
        };
        for chat_id in chats {
            if let Err(error) = api.send_message(chat_id, text).await {
                tracing::warn!(%error, "telegram: could not send a notice to the owner");
            }
        }
    }
}
