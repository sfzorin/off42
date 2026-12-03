#!/bin/sh
# Build AppKit with the Rust image codec statically linked into IMG42.
# All arguments are forwarded to SwiftPM (for example, --product IMG42 or -c release).
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
cargo rustc --manifest-path rust/Cargo.toml --locked --profile mobile-release \
    --target-dir "$root/rust/target" -p img42-core --features mac-bridge --lib --crate-type staticlib
export OFF42_MAC_IMAGE_LIBRARY="$root/rust/target/mobile-release/libimg42_core.a"
exec swift build "$@"
