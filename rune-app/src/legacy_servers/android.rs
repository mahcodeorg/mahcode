use std::collections::HashMap;
use std::sync::Mutex;

use rune_core::android_ffi::{JNIEnv, jbyteArray, jobject};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Snapshot(
    pub Option<String>,
    pub Option<String>,
    pub HashMap<String, Option<String>>,
);

static SNAPSHOT: Mutex<Option<Snapshot>> = Mutex::new(None);

pub(super) fn snapshot() -> Option<Snapshot> {
    SNAPSHOT.lock().ok()?.take()
}

#[unsafe(no_mangle)]
unsafe extern "system" fn Java_dev_mahcode_migration_LegacyActivity_submit(
    env: *mut JNIEnv,
    _activity: jobject,
    payload: jbyteArray,
) {
    // SAFETY: the JVM supplies valid handles for this native call.
    let snapshot = unsafe { decode(env, payload) };
    if let Ok(mut slot) = SNAPSHOT.lock() {
        *slot = snapshot;
    }
}

unsafe fn decode(env: *mut JNIEnv, payload: jbyteArray) -> Option<Snapshot> {
    if payload.is_null() {
        return None;
    }
    // SAFETY: this is a live JNI environment and payload is a byte array for the call's duration.
    unsafe {
        let api = &**env;
        let size = api.GetArrayLength?(env, payload);
        if !(1..=16 * 1024 * 1024).contains(&size) {
            return None;
        }
        let mut bytes = vec![0_u8; size as usize];
        api.GetByteArrayRegion?(env, payload, 0, size, bytes.as_mut_ptr().cast());
        if api.ExceptionCheck?(env) != 0 {
            api.ExceptionClear?(env);
            return None;
        }
        serde_json::from_slice(&bytes).ok()
    }
}
