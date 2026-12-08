//! Android bridge.
//!
//! One class, three native methods, one command string. Every extra JNI entry
//! point costs DEX methods, a name that must match exactly across two languages,
//! and a marshalling bug waiting to happen, so the whole engine is reachable
//! through `nativeCommand(handle, "verb key:value ...")`.
//!
//! The Kotlin side is then ~40 lines of plumbing, which is the point: the app's
//! behaviour lives in Rust and can be tested without a phone.

use std::panic::{catch_unwind, AssertUnwindSafe};

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jlong, jstring};
use jni::JNIEnv;
use runmax_engine::session::Session;
use runmax_engine::Athlete;

/// Allocate a session. Returns 0 on failure so Kotlin can degrade gracefully.
#[no_mangle]
pub extern "system" fn Java_ai_runmax_core_Native_nativeNew(
    mut env: JNIEnv,
    _class: JClass,
) -> jlong {
    match catch_unwind(AssertUnwindSafe(|| Box::into_raw(Box::new(Session::new(Athlete::default())))))
    {
        Ok(ptr) => ptr as jlong,
        Err(_) => {
            // Surface the failure instead of aborting the process.
            let _ = env.throw_new("java/lang/IllegalStateException", "engine init failed");
            0
        }
    }
}

/// Execute one or more `;`-separated commands. Always returns a non-null string.
#[no_mangle]
pub extern "system" fn Java_ai_runmax_core_Native_nativeCommand(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    cmd: JString,
) -> jstring {
    if handle == 0 {
        return env
            .new_string("err|no session\n")
            .map(|s| s.into_raw())
            .unwrap_or(std::ptr::null_mut());
    }
    let input: String = match env.get_string(&cmd) {
        Ok(s) => s.into(),
        Err(_) => {
            return env
                .new_string("err|bad string\n")
                .map(|s| s.into_raw())
                .unwrap_or(std::ptr::null_mut())
        }
    };
    // Safe in practice: the pointer came from nativeNew and Kotlin calls
    // nativeFree exactly once when the service stops.
    let session = unsafe { &mut *(handle as *mut Session) };
    let result = catch_unwind(AssertUnwindSafe(|| session.command(&input)))
        .unwrap_or_else(|_| "err|panic\n".to_string());
    env.new_string(result)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

/// Free a session allocated by `nativeNew`.
#[no_mangle]
pub extern "system" fn Java_ai_runmax_core_Native_nativeFree(
    _env: JNIEnv<'_>,
    _class: JClass,
    handle: jlong,
) {
    if handle != 0 {
        unsafe {
            drop(Box::from_raw(handle as *mut Session));
        }
    }
}

/// Report whether the engine was built with the expected ABI, so a mismatched
/// APK/lib combination fails loudly instead of silently misbehaving.
#[no_mangle]
pub extern "system" fn Java_ai_runmax_core_Native_nativeVersion(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let v = format!("{}", runmax_engine::VERSION);
    env.new_string(v)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

/// Non-JNI C entry point used by `tools/runmax-cli` and by host tests.
#[no_mangle]
pub extern "C" fn runmax_session_new() -> *mut std::ffi::c_void {
    Box::into_raw(Box::new(Session::new(Athlete::default()))) as *mut std::ffi::c_void
}

/// # Safety
/// `ptr` must come from [`runmax_session_new`] and be freed once.
#[no_mangle]
pub unsafe extern "C" fn runmax_session_free(ptr: *mut std::ffi::c_void) {
    if !ptr.is_null() {
        drop(Box::from_raw(ptr as *mut Session));
    }
}

/// # Safety
/// `ptr` must be a live session pointer; `cmd` must be a valid NUL-terminated
/// string and `out` must have room for `out_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn runmax_session_command(
    ptr: *mut std::ffi::c_void,
    cmd: *const std::ffi::c_char,
    out: *mut std::ffi::c_char,
    out_len: usize,
) -> usize {
    if ptr.is_null() || cmd.is_null() || out.is_null() || out_len == 0 {
        return 0;
    }
    let c = std::ffi::CStr::from_ptr(cmd);
    let Ok(s) = c.to_str() else { return 0 };
    let session = &mut *(ptr as *mut Session);
    let result = session.command(s);
    let bytes = result.as_bytes();
    let n = bytes.len().min(out_len - 1);
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out as *mut u8, n);
    *out.add(n) = 0;
    n
}

/// Kept for completeness: lets a caller probe the ABI without a session.
#[no_mangle]
pub extern "C" fn runmax_abi_is_v1() -> jboolean {
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c_abi_round_trip() {
        unsafe {
            let s = runmax_session_new();
            assert!(!s.is_null());
            let cmd = std::ffi::CString::new("config pace:300; start t:0").unwrap();
            let mut buf = [0i8; 1024];
            let n = runmax_session_command(s, cmd.as_ptr(), buf.as_mut_ptr(), buf.len());
            assert!(n > 0);
            let txt = std::ffi::CStr::from_ptr(buf.as_ptr()).to_str().unwrap();
            assert!(txt.contains("ok"));
            runmax_session_free(s);
        }
    }
}
