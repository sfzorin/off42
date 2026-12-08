#!/bin/zsh
# Builds the sandboxed Mac App Store variant of the seven apps into build/app-store/<App>.app (and .pkg).
# The DMG build (./build.sh without SUITE42_APP_STORE) is not affected: this variant has its own Swift build
# folder (.build/app-store), its own output folder and the compile condition APP_STORE.
#
#   scripts/build-app-store.sh                 # all apps, ad-hoc signed: a local check of the sandbox setup
#   scripts/build-app-store.sh PDF42 SCN42     # some apps
#
# Signing for App Store Connect (see appstore/README.md):
#   APP_STORE_TEAM_ID=ABCDE12345                                     # Team ID for the application identifiers
#   APP_STORE_IDENTITY="3rd Party Mac Developer Application: Name (ABCDE12345)"   # or "Apple Distribution: …"
#   APP_STORE_INSTALLER_IDENTITY="3rd Party Mac Developer Installer: Name (ABCDE12345)"
#   APP_STORE_PROFILES=dir     # <App>.provisionprofile, <App>.preview.provisionprofile, <App>.thumbnail.provisionprofile
# Optional:
#   APP_STORE_BUNDLE_PREFIX=cc.off42   # bundle ids cc.off42.pdf42 …; must match the ids registered in the account
#   APP_STORE_BUILD_NUMBER=7           # CFBundleVersion; App Store Connect needs a higher number for every upload
#   APP_STORE_OUTPUT=build/store-mac-signed  # separate destination for distribution packages
#   APP_STORE_VALIDATE=1 / APP_STORE_UPLOAD=1 with APP_STORE_API_KEY + APP_STORE_API_ISSUER (App Store Connect API
#   key; the .p8 file in ~/.appstoreconnect/private_keys/): runs `xcrun altool --validate-app` / `--upload-app`.
set -euo pipefail
cd "$(dirname "$0")/.."

ALL=(PDF42 DOC42 XLS42 IMG42 PPT42 SCN42 LBL42)
APPS=(${@:-$ALL})
OUT=${APP_STORE_OUTPUT:-build/app-store}
TEAM=${APP_STORE_TEAM_ID:-}
PREFIX=${APP_STORE_BUNDLE_PREFIX:-cc.off42}
GROUP=group.cc.off42
IDENTITY=${APP_STORE_IDENTITY:--}
INSTALLER=${APP_STORE_INSTALLER_IDENTITY:-}
if [[ "$IDENTITY" != "-" || -n "$INSTALLER" || "${APP_STORE_VALIDATE:-}" == 1 || "${APP_STORE_UPLOAD:-}" == 1 ]]; then
  [[ "$IDENTITY" != "-" && -n "$TEAM" && -d "${APP_STORE_PROFILES:-}" ]] || {
    echo "A distribution build needs APP_STORE_IDENTITY, APP_STORE_TEAM_ID and APP_STORE_PROFILES." >&2; exit 1
  }
  if [[ "${APP_STORE_VALIDATE:-}" == 1 || "${APP_STORE_UPLOAD:-}" == 1 ]]; then
    : "${APP_STORE_INSTALLER_IDENTITY:?App Store Connect requires a signed installer}"
    : "${APP_STORE_API_KEY:?Set the App Store Connect API key ID}"
    : "${APP_STORE_API_ISSUER:?Set the App Store Connect issuer ID}"
  fi
fi

# With no explicit selection, build.sh packages every editor from one SwiftPM build.
if (( $# == 0 )); then
  SUITE42_APP_STORE=1 SUITE42_BUILD_DIR=$OUT ./build.sh
else
  for APP_NAME in $APPS; do SUITE42_APP_STORE=1 SUITE42_BUILD_DIR=$OUT ./build.sh "$APP_NAME"; done
fi

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
PB=/usr/libexec/PlistBuddy
SDK_VERSION=$(xcrun --sdk macosx --show-sdk-version)
SDK_BUILD=$(xcrun --sdk macosx --show-sdk-build-version)
XCODE_VERSION=$(xcodebuild -version 2>/dev/null || true)

# SwiftPM supplies the executables while build.sh assembles the bundles manually.
# Check the actual load command before recording the toolchain in the bundle metadata.
stamp_sdk() {
  python3 - "$1" "$SDK_VERSION" "$SDK_BUILD" "$XCODE_VERSION" <<'PY'
import pathlib, plistlib, re, subprocess, sys
bundle, sdk, sdk_build, xcode = pathlib.Path(sys.argv[1]), *sys.argv[2:5]
path = bundle / "Contents/Info.plist"
info = plistlib.loads(path.read_bytes())
binary = bundle / "Contents/MacOS" / info["CFBundleExecutable"]
load = subprocess.check_output(["xcrun", "vtool", "-show-build", str(binary)], text=True)
versions = re.findall(r"^\s*sdk ([0-9.]+)$", load, re.MULTILINE)
if not versions or any(version != sdk for version in versions):
    sys.exit(f"{binary}: Mach-O declares SDK {versions}, expected {sdk}")
info.update(CFBundleSupportedPlatforms=["MacOSX"], DTPlatformName="macosx", DTPlatformVersion=sdk,
            DTPlatformBuild=sdk_build, DTSDKName="macosx" + sdk, DTSDKBuild=sdk_build)
version = re.search(r"^Xcode (\d+)\.(\d+)(?:\.(\d+))?", xcode, re.MULTILINE)
build = re.search(r"^Build version (\S+)", xcode, re.MULTILINE)
if version and build:
    major, minor, patch = version.groups()
    info.update(DTXcode=major + minor + (patch or "0"), DTXcodeBuild=build[1])
path.write_bytes(plistlib.dumps(info, sort_keys=False))
PY
}

# Each provisioned executable also declares its application and team identifiers.
entitlements() {
  cp "$1" "$3"
  if [[ -n "$TEAM" ]]; then
    $PB -c "Add :com.apple.application-identifier string $TEAM.$2" "$3"
    $PB -c "Add :com.apple.developer.team-identifier string $TEAM" "$3"
  fi
  plutil -lint -s "$3"
}

profile() {  # profile <bundle> <name> <bundle id>
  if [[ -n "${APP_STORE_PROFILES:-}" ]]; then
    local P="$APP_STORE_PROFILES/$2.provisionprofile"
    [[ -f "$P" ]] || { echo "Missing provisioning profile $P" >&2; exit 1; }
    security cms -D -i "$P" > "$WORK/profile.plist"
    local application=$($PB -c 'Print :Entitlements:com.apple.application-identifier' "$WORK/profile.plist")
    [[ "$application" == "$TEAM.$3" ]] || { echo "$2 profile is for $application, expected $TEAM.$3" >&2; exit 1; }
    python3 - "$WORK/profile.plist" "$2" "$GROUP" <<'PY'
import datetime, plistlib, sys
with open(sys.argv[1], "rb") as source:
    profile = plistlib.load(source)
expiration = profile["ExpirationDate"].replace(tzinfo=datetime.timezone.utc)
if expiration <= datetime.datetime.now(datetime.timezone.utc):
    sys.exit(f"{sys.argv[2]} provisioning profile expired on {expiration.date()}")
if not ({"OSX", "macOS"} & set(profile["Platform"])) or profile.get("ProvisionedDevices") or profile.get("ProvisionsAllDevices"):
    sys.exit(f"{sys.argv[2]} needs a Mac App Store distribution profile")
if "." not in sys.argv[2] and sys.argv[3] not in profile["Entitlements"].get("com.apple.security.application-groups", []):
    sys.exit(f"{sys.argv[2]} provisioning profile does not authorize {sys.argv[3]}")
PY
    cp "$P" "$1/Contents/embedded.provisionprofile"
  fi
}

for APP_NAME in $APPS; do
  APP="$OUT/$APP_NAME.app"
  LOWER=${APP_NAME:l}
  ID="$PREFIX.$LOWER"
  PLIST="$APP/Contents/Info.plist"
  [[ -d "$APP/Contents/Helpers" ]] && { echo "$APP contains helpers; the App Store variant must not" >&2; exit 1; }

  $PB -c "Set :CFBundleIdentifier $ID" "$PLIST"
  $PB -c "Add :Suite42AppGroup string $GROUP" "$PLIST"
  $PB -c "Print :LSApplicationCategoryType" "$PLIST" >/dev/null 2>&1 \
    || $PB -c "Add :LSApplicationCategoryType string public.app-category.productivity" "$PLIST"
  [[ -n "${APP_STORE_BUILD_NUMBER:-}" ]] && $PB -c "Set :CFBundleVersion $APP_STORE_BUILD_NUMBER" "$PLIST"
  cp "Resources/$APP_NAME/PrivacyInfo.xcprivacy" "$APP/Contents/Resources/"
  stamp_sdk "$APP"
  plutil -lint -s "$PLIST"

  # Quick Look extensions: own bundle ids, App Store entitlements (no temporary exceptions), signed first.
  for X in "$APP"/Contents/PlugIns/*.appex(N); do
    KIND=${${X:t:r}#QL}; KIND=${${KIND%42}:l}            # QLPreview42 → preview
    XPLIST="$X/Contents/Info.plist"
    $PB -c "Set :CFBundleIdentifier $ID.$KIND" "$XPLIST"
    [[ -n "${APP_STORE_BUILD_NUMBER:-}" ]] && $PB -c "Set :CFBundleVersion $APP_STORE_BUILD_NUMBER" "$XPLIST"
    stamp_sdk "$X"
    profile "$X" "$APP_NAME.$KIND" "$ID.$KIND"
    entitlements Resources/QuickLook/AppStore.entitlements "$ID.$KIND" "$WORK/$APP_NAME.$KIND.entitlements"
    codesign --force --sign "$IDENTITY" --entitlements "$WORK/$APP_NAME.$KIND.entitlements" "$X"
  done

  profile "$APP" "$APP_NAME" "$ID"
  entitlements "Resources/$APP_NAME/AppStore.entitlements" "$ID" "$WORK/$APP_NAME.entitlements"
  # Not --deep: that would re-sign the extensions with the app's entitlements.
  codesign --force --sign "$IDENTITY" --entitlements "$WORK/$APP_NAME.entitlements" "$APP"
  codesign --verify --deep --strict --verbose=1 "$APP"
  codesign --verify --strict --test-requirement \
    "=identifier \"$ID\" and entitlement[\"com.apple.security.app-sandbox\"] and entitlement[\"com.apple.security.application-groups\"] = \"$GROUP\"" "$APP"
  if [[ "$IDENTITY" != "-" ]]; then
    details=$(codesign --display --verbose=4 "$APP" 2>&1)
    print -r -- "$details" | grep -qx "TeamIdentifier=$TEAM"
    print -r -- "$details" | grep -Eq '^Authority=(Apple Distribution|3rd Party Mac Developer Application|Mac App Distribution):'
  fi
  echo "Signed $APP ($ID, ${IDENTITY/#-/ad-hoc})"

  PKG="$OUT/$APP_NAME.pkg"
  if [[ -n "$INSTALLER" ]]; then
    productbuild --component "$APP" /Applications --sign "$INSTALLER" "$PKG"
    package_signature=$(pkgutil --check-signature "$PKG")
    print -r -- "$package_signature"
    print -r -- "$package_signature" | grep -E '^ *1\. (3rd Party Mac Developer Installer|Mac Installer Distribution):' | grep -Fq "($TEAM)" || {
      echo "$PKG has no Mac Installer Distribution signature for team $TEAM" >&2; exit 1
    }
  else
    productbuild --component "$APP" /Applications "$PKG"   # unsigned: structure check only, not uploadable
  fi
  echo "Built $PKG"

  if [[ "${APP_STORE_VALIDATE:-}" == "1" || "${APP_STORE_UPLOAD:-}" == "1" ]]; then
    : "${APP_STORE_API_KEY:?Set APP_STORE_API_KEY (App Store Connect API key id)}"
    : "${APP_STORE_API_ISSUER:?Set APP_STORE_API_ISSUER (App Store Connect issuer id)}"
    [[ -n "$INSTALLER" ]] || { echo "Validation needs a signed .pkg (APP_STORE_INSTALLER_IDENTITY)" >&2; exit 1; }
    xcrun altool --validate-app -f "$PKG" -t macos --apiKey "$APP_STORE_API_KEY" --apiIssuer "$APP_STORE_API_ISSUER"
    if [[ "${APP_STORE_UPLOAD:-}" == "1" ]]; then
      xcrun altool --upload-app -f "$PKG" -t macos --apiKey "$APP_STORE_API_KEY" --apiIssuer "$APP_STORE_API_ISSUER"
    fi
  fi
done
