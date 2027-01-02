#!/bin/sh
# Check that a macOS disk image has an app that another Mac opens without a warning: every program
# in it signed with a Developer ID and the hardened runtime, and the app notarized, with Apple's
# ticket in it so that it also opens offline.
#   scripts/release/check-macos-app.sh gittem-desktop-0.3.0-macos-arm64.dmg
set -eu
dmg=$1
fail() { echo "::error::$1" >&2; exit 1; }
at=$(mktemp -d)
hdiutil attach "$dmg" -nobrowse -readonly -mountpoint "$at" >/dev/null
trap 'hdiutil detach "$at" >/dev/null; rmdir "$at"' EXIT
app=$at/gittem.app

codesign --verify --deep --strict --verbose=2 "$app"
for program in "$app" "$app/Contents/Resources/bin/gm" "$app"/Contents/Frameworks/*.app; do
  about=$(codesign --display --verbose=4 "$program" 2>&1)
  echo "$about" | grep -q '^Authority=Developer ID Application: ' || fail "$program isn't signed with a Developer ID"
  echo "$about" | grep -q '^CodeDirectory .*flags=.*runtime' || fail "$program has no hardened runtime"
  echo "$about" | grep -q '^Timestamp=' || fail "$program's signature has no timestamp"
done
xcrun stapler validate "$app" || fail "Apple's notarization ticket isn't in the app"
# What Gatekeeper answers for an app that was downloaded.
said=$(spctl --assess --type execute --verbose=2 "$app" 2>&1) || fail "Gatekeeper refuses the app: $said"
echo "$said"
echo "$said" | grep -q 'source=Notarized Developer ID' || fail "Gatekeeper doesn't see it as notarized: $said"
