#!/bin/sh
# Build AppKit with the Rust cores statically linked: the image codec into IMG42, the document markup core into DOC42,
# the label core into LBL42 (which has no Swift fallback: without it SwiftPM leaves LBL42 out).
# All arguments are forwarded to SwiftPM (for example, --product IMG42 or -c release).
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
target_dir=${OFF42_MAC_CARGO_TARGET_DIR:-"$root/rust/target"}
mkdir -p "$target_dir"
target_dir=$(cd "$target_dir" && pwd)
cargo rustc --manifest-path rust/Cargo.toml --locked --profile mobile-release \
    --target-dir "$target_dir" -p img42-core --features mac-bridge --lib --crate-type staticlib
cargo rustc --manifest-path rust/Cargo.toml --locked --profile mobile-release \
    --target-dir "$target_dir" -p doc42-core --features mac-bridge --lib --crate-type staticlib
label_manifest="$root/rust/Cargo.toml"
label_target="$target_dir"
if [ "${SUITE42_APP_STORE:-}" = "1" ]; then
    export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-$(/usr/libexec/PlistBuddy -c "Print :LSMinimumSystemVersion" Resources/LBL42/Info.plist)}
    stage=$(mktemp -d "${TMPDIR:-/tmp}/off42-mac-label.XXXXXX")
    trap 'rm -rf "$stage"' EXIT
    python3 rust/scripts/prepare-apple-store-engine.py mac-label "$stage/rust"
    label_manifest="$stage/rust/Cargo.toml"
    label_target="$target_dir/store-label42"
fi
cargo rustc --manifest-path "$label_manifest" --locked --profile mobile-release \
    --target-dir "$label_target" -p label42 --features mac-bridge --lib --crate-type staticlib
export OFF42_MAC_LABEL_LIBRARY="$label_target/mobile-release/liblabel42.a"
export OFF42_MAC_IMAGE_LIBRARY="$target_dir/mobile-release/libimg42_core.a"
export OFF42_MAC_MARKUP_LIBRARY="$target_dir/mobile-release/libdoc42_core.a"
swift build "$@"
