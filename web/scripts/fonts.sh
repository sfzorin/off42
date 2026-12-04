#!/bin/sh
# Copies the suite font library (rust/crates/fonts42/dist, built by its scripts/build-fonts.py from pinned sources)
# next to the page as public/fonts/suite: manifest.json, previews.json, web/*.woff2 for the browser, pack/*.ttf for
# the desktop apps' optional font pack, and every font's licence. None of it is built into the wasm module.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
dist="$here/../rust/crates/fonts42/dist"
if [ ! -f "$dist/manifest.json" ]; then
  python3 -E "$here/../rust/crates/fonts42/scripts/build-fonts.py"
fi
rm -rf "$here/public/fonts/suite"
mkdir -p "$here/public/fonts/suite"
cp -R "$dist/manifest.json" "$dist/previews.json" "$dist/web" "$dist/pack" "$dist/licences" "$here/public/fonts/suite/"
