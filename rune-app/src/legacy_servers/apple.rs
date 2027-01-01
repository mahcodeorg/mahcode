use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use crate::model::{legacy_servers::Credential, servers::Token};

type Receive = unsafe extern "C" fn(*mut c_void, *const u8, usize);

unsafe extern "C" {
    fn legacy_apple_list(context: *mut c_void, receive: Receive);
    fn legacy_apple_credential(
        account: *const c_char,
        service: *const c_char,
        protection: bool,
        context: *mut c_void,
        receive: Receive,
    ) -> i32;
}

unsafe extern "C" fn receive(context: *mut c_void, bytes: *const u8, len: usize) {
    if !bytes.is_null() && len <= 16 * 1024 * 1024 {
        // SAFETY: the bridge calls back synchronously and grants access to the bytes for this call.
        let bytes = unsafe { std::slice::from_raw_parts(bytes, len) };
        let text = std::str::from_utf8(bytes).ok().map(str::to_owned);
        // SAFETY: context is an exclusive pointer to our result slot.
        unsafe { *context.cast::<Option<String>>() = text };
    }
}

pub(super) fn list() -> Option<(Option<String>, Option<String>)> {
    let mut result: Option<String> = None;
    // SAFETY: the result slot stays live until the native reader returns.
    unsafe { legacy_apple_list((&mut result as *mut Option<String>).cast(), receive) };
    serde_json::from_str(result.as_deref()?).ok()
}

fn get(account: &str, service: Option<&CStr>, protection: bool) -> (i32, Option<String>) {
    let Ok(account) = CString::new(account) else {
        return (-50, None);
    };
    let mut result: Option<String> = None;
    // SAFETY: strings are nul terminated and the result slot is exclusive for the synchronous call.
    let status = unsafe {
        legacy_apple_credential(
            account.as_ptr(),
            service.map_or(std::ptr::null(), CStr::as_ptr),
            protection,
            (&mut result as *mut Option<String>).cast(),
            receive,
        )
    };
    (status, result)
}

pub(super) fn credential(account: &str, deadline: Instant) -> Credential {
    let timeout = deadline.saturating_duration_since(Instant::now());
    if timeout.is_zero() {
        return Credential::Retry;
    }
    let account = account.to_owned();
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let response = read_credential(&account);
        let _ = tx.send(response);
    });
    wait_for_credential(rx, timeout)
}

fn wait_for_credential(rx: Receiver<Credential>, timeout: Duration) -> Credential {
    // A login-keychain dialog can outlive startup. Do not trigger it again next launch.
    rx.recv_timeout(timeout)
        .unwrap_or(if cfg!(target_os = "macos") {
            Credential::Missing
        } else {
            Credential::Retry
        })
}

fn read_credential(account: &str) -> Credential {
    #[cfg(target_os = "macos")]
    let (status, result) = {
        let service = Some(c"dev.mahcode.app");
        let protection = get(account, service, true);
        match protection.0 {
            -25300 | -34018 => get(account, service, false),
            _ => protection,
        }
    };
    #[cfg(target_os = "ios")]
    let (status, result) = get(&format!("capacitor-storage_{account}"), None, false);

    match status {
        0 => result.map_or(Credential::Missing, |token| {
            Credential::Found(Token::new(token))
        }),
        // Item not found, user canceled, or authorization refused.
        -25300 | -128 | -25293 | -50 => Credential::Missing,
        _ => Credential::Retry,
    }
}
