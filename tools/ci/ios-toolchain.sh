#!/usr/bin/env bash
# Adapted from horizon-pocket-edition-ios (MIT); see THIRD_PARTY_NOTICES.md.
# Fail before compiling when the selected Xcode cannot build for this port.
set -euo pipefail
xcodebuild -version
sdk=$(xcrun --sdk iphoneos --show-sdk-version)
printf 'iPhoneOS SDK: %s\n' "$sdk"
major=${sdk%%.*}
# Match packaging/ios/Info.plist and IPHONEOS_DEPLOYMENT_TARGET in ios-build.yml.
if ! [[ "$major" =~ ^[0-9]+$ ]] || (( major < 16 )); then
  echo '::error::The selected iPhoneOS SDK must be 16 or newer. Check DEVELOPER_DIR and xcode-select.' >&2
  exit 1
fi
xcrun --sdk iphoneos --find clang
