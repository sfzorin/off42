#!/bin/bash
# Verify the exported App Store package, including its embedded distribution profile.
set -euo pipefail
ipa=${1:?Pass the exported IPA}
app=${2:?Pass the edition name}
team=${3:?Pass the developer team ID}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
ditto -x -k "$ipa" "$work"
bundle="$work/Payload/$app.app"
id="cc.off42.$(echo "$app" | tr '[:upper:]' '[:lower:]')"
# Let Security.framework evaluate the signed entitlements, including DER-only signatures.
requirement="=anchor apple generic and identifier \"$id\" and entitlement[\"application-identifier\"] = \"$team.$id\" and entitlement[\"com.apple.developer.team-identifier\"] = \"$team\" and ! entitlement[\"get-task-allow\"]"
codesign --verify --deep --strict --test-requirement "$requirement" "$bundle"
details=$(codesign --display --verbose=4 "$bundle" 2>&1)
grep -Fqx "TeamIdentifier=$team" <<<"$details"
grep -Eq '^Authority=Apple Distribution:' <<<"$details"
security cms -D -i "$bundle/embedded.mobileprovision" > "$work/profile.plist"
python3 - "$work" "$bundle" "$team" "$app" <<'PY'
import datetime, pathlib, plistlib, sys

work, bundle = map(pathlib.Path, sys.argv[1:3])
team, app = sys.argv[3:5]
expected = f"cc.off42.{app.lower()}"
info = plistlib.loads((bundle / "Info.plist").read_bytes())
profile = plistlib.loads((work / "profile.plist").read_bytes())
if info["CFBundleIdentifier"] != expected or profile["TeamIdentifier"] != [team]:
    sys.exit(f"{app}: wrong application or development team")
entitlements = profile["Entitlements"]
if entitlements.get("application-identifier") != f"{team}.{expected}" or entitlements.get("get-task-allow", False):
    sys.exit(f"{app}: provisioning entitlements do not match App Store distribution")
if profile.get("ProvisionedDevices") or profile.get("ProvisionsAllDevices") or "iOS" not in profile["Platform"]:
    sys.exit(f"{app}: expected an iOS App Store distribution profile")
expiry = profile["ExpirationDate"].replace(tzinfo=datetime.timezone.utc)
if expiry <= datetime.datetime.now(datetime.timezone.utc):
    sys.exit(f"{app}: distribution profile expired on {expiry.date()}")
print(f"{app}: Apple Distribution signature verified for {expected}, profile valid through {expiry.date()}")
PY
