//! State machine for pairing this device with a computer through a relay.
//!
//! Mirrors the logic of `frontend/src/components/servers/PairScreen.tsx`. No drawing code lives
//! here; a link passed in externally only pre-fills the `Confirm` step and never connects on its
//! own.

use std::any::Any;
use std::fmt;
use std::sync::Arc;

use rune::TextEdit;

use super::State;
use crate::model::auth::now_ms;
use crate::model::qr_scan::ScanEvent;
use crate::model::relay::{
    PairingEvent, PairingHandle, PairingLink, PairingResult, parse_pairing_link, start_pairing,
};
use crate::model::servers;

const LINK_EXPIRED_MESSAGE: &str =
    "This pairing link has expired. Start a new pairing on your computer.";

/// Current step of the pairing flow.
#[derive(Clone, PartialEq, Eq)]
pub enum PairStep {
    Enter,
    Confirm(PairingLink),
    Connecting(PairingLink),
    Approve {
        link: PairingLink,
        sas: String,
        fingerprint: String,
    },
    Success {
        name: String,
    },
    Failed {
        message: String,
    },
}

impl fmt::Debug for PairStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PairStep::Enter => f.write_str("PairStep::Enter"),
            PairStep::Confirm(link) => f
                .debug_tuple("PairStep::Confirm")
                .field(&link.name)
                .finish(),
            PairStep::Connecting(link) => f
                .debug_tuple("PairStep::Connecting")
                .field(&link.name)
                .finish(),
            PairStep::Approve {
                link, fingerprint, ..
            } => f
                .debug_struct("PairStep::Approve")
                .field("name", &link.name)
                .field("sas", &"<redacted>")
                .field("fingerprint", fingerprint)
                .finish(),
            PairStep::Success { name } => f
                .debug_struct("PairStep::Success")
                .field("name", name)
                .finish(),
            PairStep::Failed { message } => f
                .debug_struct("PairStep::Failed")
                .field("message", message)
                .finish(),
        }
    }
}

/// A camera scan that has not ended. Dropping it closes the scanner, so it goes with the flow.
struct QrScan {
    attempt: Arc<()>,
    _scanner: Box<dyn Any + Send>,
}

/// Active pairing flow state held on [`State::pairing`].
/// `Debug` redacts both the pasted link text and the verification code.
pub struct PairingFlow {
    pub step: PairStep,
    pub link_input: TextEdit,
    pub device_name: TextEdit,
    pub error: Option<String>,
    pub from_manage: bool,
    attempt: Option<Arc<()>>,
    handle: Option<PairingHandle>,
    scan: Option<QrScan>,
}

impl fmt::Debug for PairingFlow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingFlow")
            .field("step", &self.step)
            .field("link_input", &"<redacted>")
            .field("device_name", &self.device_name.text)
            .field("error", &self.error)
            .finish()
    }
}

impl PairingFlow {
    /// Returns the active link's remaining lifetime formatted as `"M:SS"`, if a link is active.
    pub fn seconds_left(&self, now_ms: i64) -> Option<String> {
        let expires_at = match &self.step {
            PairStep::Confirm(link)
            | PairStep::Connecting(link)
            | PairStep::Approve { link, .. } => link.expires_at,
            PairStep::Enter | PairStep::Success { .. } | PairStep::Failed { .. } => return None,
        };
        let secs = ((expires_at - now_ms) as f64 / 1000.0).ceil().max(0.0) as i64;
        Some(format!("{}:{:02}", secs / 60, secs % 60))
    }

    /// Whether the camera scanner is open or on its way.
    pub fn is_scanning(&self) -> bool {
        self.scan.is_some()
    }

    #[doc(hidden)]
    pub fn set_step_for_test(&mut self, step: PairStep) {
        self.step = step;
    }

    fn cancel_handle(&mut self) {
        self.attempt = None;
        if let Some(handle) = self.handle.take() {
            handle.cancel();
        }
    }
}

impl Drop for PairingFlow {
    fn drop(&mut self) {
        self.cancel_handle();
    }
}

/// Default device name shown on the computer when approving a pairing.
pub fn default_device_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "Mac"
    } else if cfg!(target_os = "linux") {
        "Linux computer"
    } else if cfg!(target_os = "windows") {
        "Windows computer"
    } else if cfg!(target_os = "android") {
        "Android phone"
    } else if cfg!(target_os = "ios") {
        "iPhone"
    } else {
        "mahcode device"
    }
}

/// Platform identifier sent in `pair_request` (must be in the daemon's `PLATFORMS` list).
pub fn pairing_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else {
        "cli"
    }
}

impl State {
    /// Handles pairing URLs delivered by the OS, including ones buffered during startup.
    pub fn open_pairing_url(&mut self, url: &str) -> bool {
        let url = url.trim();
        let prefix = "mahcode://pair";
        let Some((head, tail)) = url.split_at_checked(prefix.len()) else {
            return false;
        };
        if !head.eq_ignore_ascii_case(prefix) || !(tail.is_empty() || tail.starts_with(['/', '?']))
        {
            return false;
        }
        let from_manage = self.servers_ui.manage_open
            || self.pairing.as_ref().is_some_and(|flow| flow.from_manage);
        if !self
            .pairing
            .as_ref()
            .is_some_and(|flow| flow.link_input.text == url)
        {
            self.open_pairing_from(Some(url.to_owned()), from_manage);
        }
        true
    }

    /// Opens the pairing flow. An `initial` link only fills in the `Confirm` step and never
    /// starts connecting automatically.
    pub fn open_pairing(&mut self, initial: Option<String>) {
        self.open_pairing_from(initial, false);
    }

    /// Opens the pairing flow, closing the server menu (and the Manage dialog when `from_manage`
    /// is true so closing before success returns to it).
    pub fn open_pairing_from(&mut self, initial: Option<String>, from_manage: bool) {
        self.servers_ui.menu_open = false;
        if from_manage {
            self.servers_ui.manage_open = false;
        }
        let prefilled = initial.is_some();
        let flow = PairingFlow {
            step: PairStep::Enter,
            link_input: TextEdit::new(initial.unwrap_or_default()),
            device_name: TextEdit::new(default_device_name().to_owned()),
            error: None,
            from_manage,
            attempt: None,
            handle: None,
            scan: None,
        };
        self.pairing = Some(flow);
        if prefilled {
            self.review_pairing_link();
        }
    }

    /// Parses `pairing.link_input` and moves to `Confirm` on success, or sets `error` on `Enter`.
    pub fn review_pairing_link(&mut self) {
        let Some(flow) = self.pairing.as_mut() else {
            return;
        };
        flow.scan = None;
        match parse_pairing_link(&flow.link_input.text, now_ms()) {
            Ok(link) => {
                flow.error = None;
                flow.step = PairStep::Confirm(link);
            }
            Err(err) => {
                flow.error = Some(err.message);
                flow.step = PairStep::Enter;
            }
        }
    }

    /// Opens the camera scanner over the link step. Nothing happens where there is no scanner
    /// or while one is already open.
    pub fn start_qr_scan(&mut self) {
        let (Some(scanner), Some(updater)) = (self.qr_scanner.clone(), self.updater.clone()) else {
            return;
        };
        let Some(flow) = self.pairing.as_mut() else {
            return;
        };
        if flow.step != PairStep::Enter || flow.scan.is_some() {
            return;
        }
        flow.error = None;
        let attempt = Arc::new(());
        let mine = Arc::clone(&attempt);
        let open = scanner.scan(Box::new(move |event| {
            updater.update(move |state, _| state.apply_scan_event(&mine, event));
        }));
        flow.scan = Some(QrScan {
            attempt,
            _scanner: open,
        });
    }

    /// Closes the scanner, if one is open; what it still reports is ignored.
    pub(super) fn cancel_qr_scan(&mut self) {
        if let Some(flow) = self.pairing.as_mut() {
            flow.scan = None;
        }
    }

    /// A scanned link goes the way of a pasted one: the person still presses Pair.
    fn apply_scan_event(&mut self, attempt: &Arc<()>, event: ScanEvent) {
        let Some(flow) = self.pairing.as_mut() else {
            return;
        };
        if !flow
            .scan
            .as_ref()
            .is_some_and(|scan| Arc::ptr_eq(&scan.attempt, attempt))
        {
            return;
        }
        flow.scan = None;
        match event {
            ScanEvent::Scanned(text) => {
                flow.link_input = TextEdit::new(text.into_string());
                self.review_pairing_link();
            }
            ScanEvent::Closed => {}
            ScanEvent::Problem(problem) => flow.error = Some(problem.message()),
        }
    }

    /// Returns from `Confirm` or `Failed` back to the `Enter` step, clearing the pasted link.
    pub fn pairing_back(&mut self) {
        let Some(flow) = self.pairing.as_mut() else {
            return;
        };
        flow.cancel_handle();
        flow.link_input = TextEdit::default();
        flow.error = None;
        flow.step = PairStep::Enter;
    }

    /// Starts the relay pairing handshake for the link currently in `PairStep::Confirm`.
    pub fn begin_pairing(&mut self) {
        let Some(updater) = self.updater.clone() else {
            return;
        };
        let (link, device_name, attempt) = {
            let Some(flow) = self.pairing.as_mut() else {
                return;
            };
            let PairStep::Confirm(link) = flow.step.clone() else {
                return;
            };
            if link.expires_at <= now_ms() {
                flow.step = PairStep::Failed {
                    message: LINK_EXPIRED_MESSAGE.to_owned(),
                };
                return;
            }
            flow.cancel_handle();
            let attempt = Arc::new(());
            flow.attempt = Some(Arc::clone(&attempt));
            flow.error = None;
            flow.step = PairStep::Connecting(link.clone());
            (link, flow.device_name.text.clone(), attempt)
        };

        let link_for_events = link.clone();
        let handle = start_pairing(
            link,
            device_name,
            pairing_platform().to_owned(),
            None,
            move |event| {
                let link_ev = link_for_events.clone();
                let attempt = Arc::clone(&attempt);
                updater.update(move |state, _| {
                    state.apply_pairing_event(&attempt, link_ev, event);
                });
            },
        );
        if let Some(flow) = self.pairing.as_mut() {
            flow.handle = Some(handle);
        } else {
            handle.cancel();
        }
    }

    /// Cancels any in-flight pairing attempt and closes the pairing flow.
    pub fn close_pairing(&mut self) {
        let reopen_manage = self
            .pairing
            .take()
            .is_some_and(|flow| flow.from_manage && !matches!(flow.step, PairStep::Success { .. }));
        if reopen_manage {
            self.servers_ui.manage_open = true;
        }
        // The chat under the dialog is in sight again.
        self.mark_read_if_unread();
    }

    /// Formatted remaining lifetime of the active pairing link (`"4:59"`).
    pub fn pairing_seconds_left(&self, now_ms: i64) -> Option<String> {
        self.pairing.as_ref()?.seconds_left(now_ms)
    }

    fn apply_pairing_event(&mut self, attempt: &Arc<()>, link: PairingLink, event: PairingEvent) {
        let Some(flow) = self.pairing.as_mut() else {
            return;
        };
        if !flow
            .attempt
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, attempt))
        {
            return;
        }
        match event {
            PairingEvent::WaitingApproval { sas, fingerprint } => {
                flow.step = PairStep::Approve {
                    link,
                    sas,
                    fingerprint,
                };
            }
            PairingEvent::Done(Ok(result)) => {
                flow.attempt = None;
                flow.handle = None;
                self.finish_pairing(result);
            }
            PairingEvent::Done(Err(failure)) => {
                flow.attempt = None;
                flow.handle = None;
                flow.step = PairStep::Failed {
                    message: failure.message,
                };
            }
        }
    }

    fn finish_pairing(&mut self, result: PairingResult) {
        let token = match result.secrets.to_token() {
            Ok(t) => t,
            Err(err) => {
                if let Some(flow) = self.pairing.as_mut() {
                    flow.step = PairStep::Failed { message: err };
                }
                return;
            }
        };

        let snapshot = self.servers.clone();
        let new_id = uuid::Uuid::new_v4().to_string();
        let server_id = self
            .servers
            .upsert_relay(&result.machine_name, result.relay, new_id);

        if let Some(path) = self.servers_path.clone()
            && let Err(err) = servers::save(&path, &self.servers)
        {
            self.servers = snapshot;
            let msg = format!("Couldn't save servers: {err}");
            if let Some(flow) = self.pairing.as_mut() {
                flow.step = PairStep::Failed { message: msg };
            }
            return;
        }

        self.session_tokens.insert(server_id.clone(), token.clone());
        if let Some(worker) = self.ensure_vault_worker() {
            worker.write(server_id.clone(), token);
        }

        if let Some(flow) = self.pairing.as_mut() {
            flow.step = PairStep::Success {
                name: result.machine_name,
            };
        }

        // Invalidate any in-flight keychain read from an earlier server switch.
        self.connect_seq = self.connect_seq.wrapping_add(1);
        self.connecting_to = None;

        if self.active_server_id.as_deref() == Some(server_id.as_str()) {
            self.reconnect();
        } else {
            self.finish_connect(&server_id);
        }
    }
}
