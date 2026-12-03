#!/bin/sh
# Assemble a verified, self-contained input for the OFF42 site repository.
set -eu
cd "$(dirname "$0")/.."
[ -f node_modules/.package-lock.json ] || npm ci
if [ "${SKIP_WASM:-}" != 1 ] || [ ! -f src/wasm/off42_wasm_bg.wasm ]; then
  npm run build:wasm
fi
npm run build
npm test
stage=$(mktemp -d "${TMPDIR:-/tmp}/off42-web-release.XXXXXX")
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/assistant/prompt" "$stage/assistant/tools" "$stage/assistant/eval/lib"
cp -R dist "$stage/app"
cp ../assistant/prompt/system.md "$stage/assistant/prompt/"
cp ../assistant/tools/document.json ../assistant/tools/spreadsheet.json ../assistant/tools/editor.json "$stage/assistant/tools/"
cp ../assistant/eval/lib/schema.mjs "$stage/assistant/eval/lib/"
node scripts/site-build.mjs record "$stage" > /dev/null
node scripts/site-build.mjs check "$stage"
rm -rf release
mv "$stage" release
echo 'Web distribution ready in web/release.'
