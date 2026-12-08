#!/bin/sh
# Exports the app icons drawn by scripts/make_icon.swift (the macOS icons) for every other platform, so the web app,
# the website, Windows and Linux show exactly the same icons:
#   rust/resources/app-icons/<app>-<px>.png and <app>.ico   window icons, Windows executables, Linux desktop entries
#   web/public/app-icons/<app>-<64|128>.png                 the web app (logos in the bar, drawer and start page)
#   ios/OFF42/Assets.xcassets/Product<APP>.imageset/        native editor navigation on iPhone and iPad
#   android/app/src/main/res/drawable-nodpi/                native editor navigation on Android
#   android/app/src/<app>/res/drawable-nodpi/app_symbol.png Android launcher for the individual editor
#   <site>/public/assets/apps/<app>-<128|256>.png           the website, when its checkout is given as $1
# Re-run after changing make_icon.swift. Pass --check to compare the checked-in images without rendering.
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
SITE=${1:-}
cd "$ROOT"
OUT=rust/resources/app-icons
for APP in PDF42 DOC42 XLS42 PPT42 IMG42 SCN42 LBL42; do
  app=$(printf '%s' "$APP" | tr '[:upper:]' '[:lower:]')
  ios_set="ios/OFF42/Assets.xcassets/Product$APP.imageset"
  android_menu="android/app/src/main/res/drawable-nodpi"
  android_launcher="android/app/src/$app/res/drawable-nodpi"
  if [ "$SITE" = "--check" ]; then
    cmp "$OUT/$app-64.png" "web/public/app-icons/$app-64.png"
    cmp "$OUT/$app-128.png" "web/public/app-icons/$app-128.png"
    cmp "$OUT/$app-128.png" "$ios_set/icon.png"
    cmp "$OUT/$app-128.png" "$android_menu/${app}_128.png"
    cmp "$OUT/$app-256.png" "$android_launcher/app_symbol.png"
    continue
  fi
  mkdir -p "$OUT" web/public/app-icons "$ios_set" "$android_menu" "$android_launcher"
  swift scripts/make_icon.swift --png "$OUT" "$APP"
  python3 scripts/make_ico.py "$OUT/$app.ico" "$OUT/$app-16.png" "$OUT/$app-32.png" "$OUT/$app-48.png" "$OUT/$app-256.png"
  cp "$OUT/$app-64.png" "$OUT/$app-128.png" web/public/app-icons/
  cp "$OUT/$app-128.png" "$ios_set/icon.png"
  cp "$OUT/$app-128.png" "$android_menu/${app}_128.png"
  cp "$OUT/$app-256.png" "$android_launcher/app_symbol.png"
  if [ -n "$SITE" ]; then
    mkdir -p "$SITE/public/assets/apps"
    cp "$OUT/$app-128.png" "$OUT/$app-256.png" "$SITE/public/assets/apps/"
  fi
done
if [ "$SITE" = "--check" ]; then
  echo "All seven editor icon sets match."
  exit 0
fi
rm -f "$OUT"/*-512.png
echo "App icons exported for desktop, web, iOS and Android${SITE:+ and $SITE/public/assets/apps}"
