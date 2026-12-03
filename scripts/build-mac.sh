#!/bin/sh
# Build AppKit with the Rust cores statically linked: the image codec into IMG42, the document markup core into DOC42,
# the label core into LBL42 (which has no Swift fallback: without it SwiftPM leaves LBL42 out).
# All arguments are forwarded to SwiftPM (for example, --product IMG42 or -c release).
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
cargo rustc --manifest-path rust/Cargo.toml --locked --profile mobile-release \
    --target-dir "$root/rust/target" -p img42-core --features mac-bridge --lib --crate-type staticlib
cargo rustc --manifest-path rust/Cargo.toml --locked --profile mobile-release \
    --target-dir "$root/rust/target" -p doc42-core --features mac-bridge --lib --crate-type staticlib
cargo rustc --manifest-path rust/Cargo.toml --locked --profile mobile-release \
    --target-dir "$root/rust/target" -p label42 --features mac-bridge --lib --crate-type staticlib
export OFF42_MAC_LABEL_LIBRARY="$root/rust/target/mobile-release/liblabel42.a"
export OFF42_MAC_IMAGE_LIBRARY="$root/rust/target/mobile-release/libimg42_core.a"
export OFF42_MAC_MARKUP_LIBRARY="$root/rust/target/mobile-release/libdoc42_core.a"
exec swift build "$@"
