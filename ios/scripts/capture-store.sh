#!/bin/bash
# Capture two screens of each installed editor on a dedicated iPhone or iPad simulator.
#   ios/scripts/capture-store.sh <simulator-UDID> <output-folder> [derived-data-folder]
set -euo pipefail
cd "$(dirname "$0")/../.."
device=${1:?Pass an iPhone or iPad simulator UDID}
output=${2:?Pass an output folder}
data=${3:-build/store-ios/simulator}
mkdir -p "$output" "$data"
output=$(cd "$output" && pwd)
data=$(cd "$data" && pwd)
xcrun simctl bootstatus "$device" -b
xcrun simctl status_bar "$device" override --time 9:41 --batteryState charged --batteryLevel 100
xcrun simctl ui "$device" appearance light
args=(-project ios/OFF42.xcodeproj -destination "id=$device" -configuration Debug -derivedDataPath "$data" -jobs 4)
xcodebuild "${args[@]}" -scheme StoreEditors build
checks=(-only-testing:OFF42Tests/EngineTests/testScanPDFKeepsPageOrderAndRejectsUnreadableImages)
for app in DOC42 XLS42 PPT42 PDF42 IMG42 SCN42 LBL42; do
  checks+=("-only-testing:OFF42UITests/AppUITests/testStore$app")
  xcrun simctl install "$device" "$data/Build/Products/Debug-iphonesimulator/$app.app"
done
TEST_RUNNER_OFF42_STORE_GALLERY="$output" xcodebuild "${args[@]}" -scheme OFF42 -parallel-testing-enabled NO \
  "${checks[@]}" test
