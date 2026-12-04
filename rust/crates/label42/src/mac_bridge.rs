//! C interface for the macOS LBL42 app: one call per JSON request (see `api::call`).
use std::ffi::c_void;

type Receive = extern "C" fn(*mut c_void, *const u8, usize);

/// Runs request `name` with JSON `request`. On success receives the response JSON and returns true; on failure
/// receives the message for the person and returns false.
///
/// # Safety
/// `name` and `request` must point to readable UTF-8 of the given lengths for the duration of the call; `receive`
/// copies the bytes before returning.
#[no_mangle]
pub unsafe extern "C" fn off42_label_call(
    name: *const u8,
    name_length: usize,
    request: *const u8,
    request_length: usize,
    context: *mut c_void,
    receive: Option<Receive>,
) -> bool {
    let Some(receive) = receive else { return false };
    let read = |p: *const u8, n: usize| -> Option<&str> {
        if n == 0 {
            return Some("");
        }
        if p.is_null() {
            return None;
        }
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(p, n) }).ok()
    };
    let result = match (read(name, name_length), read(request, request_length)) {
        (Some(name), Some(request)) => std::panic::catch_unwind(|| crate::api::call(name, request))
            .unwrap_or_else(|_| Err("LBL42 could not finish this request.".into())),
        _ => Err("The request is not UTF-8.".into()),
    };
    let ok = result.is_ok();
    let bytes = result.unwrap_or_else(|e| e);
    receive(context, bytes.as_ptr(), bytes.len());
    ok
}
