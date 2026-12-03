//! Documents: engine calls for the web editor that go beyond the shared office conversions. Logic lives in plain functions
//! (tested natively in this module); the JavaScript exports sit in the `js` submodule, which only builds for wasm32.
//! Each web app stream owns its module so parallel work does not touch `bindings.rs` or `lib.rs`.

#[cfg(target_arch = "wasm32")]
mod js {
    #[allow(unused_imports)]
    use wasm_bindgen::prelude::*;
}
