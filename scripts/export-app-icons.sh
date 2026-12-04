#!/bin/sh
# Exports the app icons drawn by scripts/make_icon.swift (the macOS icons) for every other platform, so the web app,
# the website, Windows and Linux show exactly the same icons:
#   rust/resources/app-icons/<app>-<px>.png and <app>.ico   window icons, Windows executables, Linux desktop entries
#   web/public/app-icons/<app>-<64|128>.png                 the web app (logos in the bar, drawer and start page)
#   <site>/public/assets/apps/<app>-<128|256>.png           the website, when its checkout is given as $1
# Re-run after changing make_icon.swift.
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
SITE=${1:-}
cd "$ROOT"
OUT=rust/resources/app-icons
mkdir -p "$OUT" web/public/app-icons
for APP in PDF42 DOC42 XLS42 PPT42 IMG42 SCN42 LBL42 SIG42; do
  swift scripts/make_icon.swift --png "$OUT" "$APP"
  app=$(printf '%s' "$APP" | tr '[:upper:]' '[:lower:]')
  python3 scripts/make_ico.py "$OUT/$app.ico" "$OUT/$app-16.png" "$OUT/$app-32.png" "$OUT/$app-48.png" "$OUT/$app-256.png"
  cp "$OUT/$app-64.png" "$OUT/$app-128.png" web/public/app-icons/
  if [ -n "$SITE" ]; then
    mkdir -p "$SITE/public/assets/apps"
    cp "$OUT/$app-128.png" "$OUT/$app-256.png" "$SITE/public/assets/apps/"
  fi
done
rm -f "$OUT"/*-512.png
echo "App icons exported to $OUT and web/public/app-icons${SITE:+ and $SITE/public/assets/apps}"
