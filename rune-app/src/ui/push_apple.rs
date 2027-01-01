//! iPhone and Mac: the system side of [`PushNative`]. The device token comes
//! through Rune's remote notification hooks; the permission through
//! `rune-notify`. The notification centre's delegate is the app's own, because
//! Rune's always shows a banner and the session in front must not get one.

#![allow(unsafe_code)]

use std::ffi::CStr;
use std::panic::AssertUnwindSafe;
use std::sync::mpsc;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use rune_notify::Permission;
use rune_objc::runtime::objc_getProtocol;
use rune_objc::{
    AnyObject, BOOL, Block, Class, ClassBuilder, Imp, Sel, autoreleasepool, class, from_objc_bool,
    lookup_class, msg_send, sel,
};

use crate::connection::Updater;
use crate::model::push::{PushInfo, PushNative, PushPermission, profile_environment};

#[link(name = "UserNotifications", kind = "framework")]
unsafe extern "C" {}

const DEFAULT_ACTION: &str = "com.apple.UNNotificationDefaultActionIdentifier";
/// `UNNotificationPresentationOptions`: sound, list and banner.
const BANNER: usize = (1 << 1) | (1 << 3) | (1 << 4);
const FIELDS: [&str; 3] = ["session_id", "kind", "machine_id"];

type TapSink = Box<dyn Fn(Vec<(String, String)>) + Send>;

static TAPS: OnceLock<Mutex<TapSink>> = OnceLock::new();
static OPEN_SESSION: Mutex<Option<String>> = Mutex::new(None);

pub struct AppleNative {
    updater: Updater,
    info: PushInfo,
}

impl AppleNative {
    /// Call on the main thread.
    pub fn new(updater: Updater) -> Self {
        Self {
            updater,
            info: read_info(),
        }
    }
}

fn answer(permission: Permission) -> PushPermission {
    match permission {
        Permission::Allowed | Permission::Provisional => PushPermission::Granted,
        Permission::Denied => PushPermission::Denied,
        _ => PushPermission::Prompt,
    }
}

fn wait(ask: impl FnOnce(mpsc::Sender<Permission>), limit: Duration) -> PushPermission {
    let (tx, rx) = mpsc::channel();
    ask(tx);
    rx.recv_timeout(limit)
        .map_or(PushPermission::Prompt, answer)
}

impl PushNative for AppleNative {
    fn is_mac(&self) -> bool {
        cfg!(target_os = "macos")
    }

    fn info(&self) -> PushInfo {
        self.info.clone()
    }

    fn permission(&self) -> PushPermission {
        wait(
            |tx| {
                rune_notify::permission(move |p| {
                    let _ = tx.send(p);
                });
            },
            Duration::from_secs(10),
        )
    }

    fn request_permission(&self) -> PushPermission {
        // The person may take their time with the system's question.
        wait(
            |tx| {
                let options = rune_notify::PermissionOptions::new().sound(true);
                rune_notify::request_permission_with_options(options, move |p| {
                    let _ = tx.send(p);
                });
            },
            Duration::from_secs(300),
        )
    }

    fn register(&self) {
        self.updater.update(|_, tx| {
            if let Some(tx) = tx {
                tx.register_remote_notifications();
            }
        });
    }

    fn unregister(&self) {
        // State updates run on the main thread, where UIKit and AppKit want the call.
        self.updater.update(|_, _| unregister_on_main());
    }

    fn set_open_session(&self, session_id: Option<&str>) {
        *OPEN_SESSION.lock().unwrap_or_else(PoisonError::into_inner) =
            session_id.map(str::to_owned);
    }
}

fn unregister_on_main() {
    // SAFETY: called on the main thread; the shared application exists while the app runs and
    // `unregisterForRemoteNotifications` takes and returns nothing.
    autoreleasepool(|| unsafe {
        let name = if cfg!(target_os = "macos") {
            c"NSApplication"
        } else {
            c"UIApplication"
        };
        let Some(cls) = lookup_class(name) else {
            return;
        };
        let app: *mut AnyObject = msg_send![cls, sharedApplication];
        if !app.is_null() {
            let _: () = msg_send![app, unregisterForRemoteNotifications];
        }
    });
}

unsafe fn string(value: *mut AnyObject) -> Option<String> {
    if value.is_null() {
        return None;
    }
    // SAFETY: caller passes a live object inside an autorelease pool; `UTF8String` is only sent
    // to an `NSString`, and its buffer lives as long as the string.
    unsafe {
        let is_string: BOOL = msg_send![value, isKindOfClass: std::ptr::from_ref(class!(NSString))];
        if !from_objc_bool(is_string) {
            return None;
        }
        let utf8: *const std::ffi::c_char = msg_send![value, UTF8String];
        (!utf8.is_null()).then(|| CStr::from_ptr(utf8).to_string_lossy().into_owned())
    }
}

unsafe fn ns(value: &CStr) -> *mut AnyObject {
    // SAFETY: `value` is NUL terminated; the caller holds an autorelease pool.
    unsafe { msg_send![class!(NSString), stringWithUTF8String: value.as_ptr()] }
}

/// The custom fields of a `UNNotification`.
unsafe fn fields(notification: *mut AnyObject) -> Vec<(String, String)> {
    // SAFETY: caller passes a live `UNNotification` (or null) inside an autorelease pool.
    unsafe {
        if notification.is_null() {
            return Vec::new();
        }
        let request: *mut AnyObject = msg_send![notification, request];
        if request.is_null() {
            return Vec::new();
        }
        let content: *mut AnyObject = msg_send![request, content];
        if content.is_null() {
            return Vec::new();
        }
        let info: *mut AnyObject = msg_send![content, userInfo];
        if info.is_null() {
            return Vec::new();
        }
        FIELDS
            .iter()
            .filter_map(|key| {
                let name = std::ffi::CString::new(*key).ok()?;
                let value: *mut AnyObject = msg_send![info, objectForKey: ns(&name)];
                Some(((*key).to_owned(), string(value)?))
            })
            .collect()
    }
}

unsafe extern "C-unwind" fn did_receive(
    _this: *mut AnyObject,
    _cmd: Sel,
    _center: *mut AnyObject,
    response: *mut AnyObject,
    done: &Block<dyn Fn()>,
) {
    // A panic must not unwind into the system, and `done` must run.
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the centre passes a live `UNNotificationResponse`.
        let tapped = autoreleasepool(|| unsafe {
            if response.is_null() {
                return None;
            }
            let action: *mut AnyObject = msg_send![response, actionIdentifier];
            if string(action).as_deref() != Some(DEFAULT_ACTION) {
                return None;
            }
            let notification: *mut AnyObject = msg_send![response, notification];
            Some(fields(notification))
        });
        if let (Some(fields), Some(sink)) = (tapped, TAPS.get()) {
            (sink.lock().unwrap_or_else(PoisonError::into_inner))(fields);
        }
    }));
    done.call(());
}

unsafe extern "C-unwind" fn will_present(
    _this: *mut AnyObject,
    _cmd: Sel,
    _center: *mut AnyObject,
    notification: *mut AnyObject,
    done: &Block<dyn Fn(usize)>,
) {
    let options = std::panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the centre passes a live `UNNotification`.
        let fields = autoreleasepool(|| unsafe { fields(notification) });
        let open = OPEN_SESSION.lock().unwrap_or_else(PoisonError::into_inner);
        let shown = fields.iter().any(|(k, v)| {
            k == "session_id" && open.as_deref().is_some_and(|o| o.eq_ignore_ascii_case(v))
        });
        if shown { 0 } else { BANNER }
    }))
    .unwrap_or(BANNER);
    done.call((options,));
}

fn delegate_class() -> Option<&'static Class> {
    const NAME: &CStr = c"MahcodeNotificationDelegate";
    if let Some(class) = lookup_class(NAME) {
        return Some(class);
    }
    let mut builder = ClassBuilder::new(class!(NSObject), NAME)?;
    // SAFETY: the name is NUL terminated; the answer is null or a process-wide protocol.
    if let Some(protocol) =
        unsafe { objc_getProtocol(c"UNUserNotificationCenterDelegate".as_ptr()).as_ref() }
    {
        builder.add_protocol(protocol);
    }
    type DidReceive = unsafe extern "C-unwind" fn(
        *mut AnyObject,
        Sel,
        *mut AnyObject,
        *mut AnyObject,
        &Block<dyn Fn()>,
    );
    type WillPresent = unsafe extern "C-unwind" fn(
        *mut AnyObject,
        Sel,
        *mut AnyObject,
        *mut AnyObject,
        &Block<dyn Fn(usize)>,
    );
    // SAFETY: both functions have the ABI and parameters of the delegate's methods.
    unsafe {
        builder.add_method(
            sel!(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:),
            std::mem::transmute::<DidReceive, Imp>(did_receive),
            c"v@:@@@?",
        );
        builder.add_method(
            sel!(userNotificationCenter:willPresentNotification:withCompletionHandler:),
            std::mem::transmute::<WillPresent, Imp>(will_present),
            c"v@:@@@?",
        );
    }
    Some(builder.register())
}

/// Takes the notification centre's delegate. Must run before the app finished launching, or
/// the tap that started it is lost.
pub fn listen_for_taps(sink: impl Fn(Vec<(String, String)>) + Send + 'static) {
    // Outside a bundled app the notification centre throws.
    if !rune_notify::available() || TAPS.set(Mutex::new(Box::new(sink))).is_err() {
        return;
    }
    let Some(class) = delegate_class() else {
        return;
    };
    // SAFETY: the app is bundled, so the centre exists; the delegate is retained by `new` and
    // never released, as the centre holds it weakly.
    autoreleasepool(|| unsafe {
        let delegate: *mut AnyObject = msg_send![class, new];
        let center: *mut AnyObject =
            msg_send![class!(UNUserNotificationCenter), currentNotificationCenter];
        if !delegate.is_null() && !center.is_null() {
            let _: () = msg_send![center, setDelegate: delegate];
        }
    });
}

fn read_info() -> PushInfo {
    // SAFETY: thread-safe Foundation getters on the main bundle, inside an autorelease pool.
    let (app_id, bundle) = autoreleasepool(|| unsafe {
        let main: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
        let id: *mut AnyObject = msg_send![main, bundleIdentifier];
        let path: *mut AnyObject = msg_send![main, bundlePath];
        (
            string(id).unwrap_or_default(),
            string(path).unwrap_or_default(),
        )
    });
    let profile = if cfg!(target_os = "macos") {
        "Contents/embedded.provisionprofile"
    } else {
        "embedded.mobileprovision"
    };
    let environment = match std::fs::read(std::path::Path::new(&bundle).join(profile)) {
        Ok(bytes) => profile_environment(&bytes),
        // The App Store and TestFlight leave no profile on an iPhone; a Mac build
        // without one is not signed for push.
        Err(_) if cfg!(target_os = "ios") => Some("production"),
        Err(_) => None,
    };
    let environment = if cfg!(all(target_os = "ios", target_abi = "sim")) {
        Some("sandbox")
    } else {
        environment
    };
    PushInfo {
        configured: rune_notify::available() && !app_id.is_empty() && environment.is_some(),
        environment: environment.unwrap_or("production").to_owned(),
        app_id,
        device_name: device_name(),
    }
}

fn device_name() -> String {
    // SAFETY: called on the main thread; the classes exist on their platform.
    let name = autoreleasepool(|| unsafe {
        let (cls, shared, name) = if cfg!(target_os = "macos") {
            (c"NSHost", sel!(currentHost), sel!(localizedName))
        } else {
            (c"UIDevice", sel!(currentDevice), sel!(name))
        };
        let cls = lookup_class(cls)?;
        let device: *mut AnyObject = msg_send![cls, performSelector: shared];
        if device.is_null() {
            return None;
        }
        let name: *mut AnyObject = msg_send![device, performSelector: name];
        string(name)
    });
    name.unwrap_or_else(|| {
        if cfg!(target_os = "macos") {
            "Mac".to_owned()
        } else {
            "iPhone".to_owned()
        }
    })
}
