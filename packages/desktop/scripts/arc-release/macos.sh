#!/usr/bin/env bash
set -euo pipefail

app="$PWD/target/arc-stage/ARC.app"
stem="Nothing-ARC-$OPENCODE_RUNE_VERSION-macos-$1"
out="$PWD/target/arc-release"
mkdir -p "$out"
keychain="$RUNNER_TEMP/arc.keychain-db"
p12="$RUNNER_TEMP/arc.p12"
password=$(openssl rand -hex 32)
trap 'security delete-keychain "$keychain" || true; rm -f "$p12"' EXIT
printf %s "$ARC_MAC_P12" | base64 -D > "$p12"
security create-keychain -p "$password" "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$p12" -k "$keychain" -P "$ARC_MAC_PASSWORD" -T /usr/bin/codesign
unset ARC_MAC_PASSWORD ARC_MAC_P12
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null
security list-keychains -d user -s "$keychain"
identity=$(security find-identity -v -p codesigning "$keychain" | awk -v team="($ARC_MAC_TEAM_ID)" '/Developer ID Application:/ && index($0,team) {print $2; exit}')
[[ -n "$identity" ]]
sign() {
  codesign --force --timestamp --options runtime --sign "$identity" "$@"
}
notarize() {
  xcrun notarytool submit "$1" --apple-id "$ARC_APPLE_ID" --password "$ARC_APPLE_PASSWORD" --team-id "$ARC_MAC_TEAM_ID" --wait
}
# The bundled Bun CLI requires JIT. Only the desktop application needs microphone access.
for permission in allow-jit device.audio-input; do
  key="com.apple.security.$permission"
  if [[ "$permission" == allow-jit ]]; then key=com.apple.security.cs.allow-jit; fi
  printf '<plist version="1.0"><dict><key>%s</key><true/></dict></plist>\n' "$key" > "$RUNNER_TEMP/$permission.plist"
done
while IFS= read -r -d '' binary; do
  if file -b "$binary" | grep -q 'Mach-O'; then
    if [[ "$binary" == */opencode-cli ]]; then
      sign --entitlements "$RUNNER_TEMP/allow-jit.plist" "$binary"
    else
      sign "$binary"
    fi
  fi
done < <(find "$app/Contents" -type f -print0)
sign --entitlements "$RUNNER_TEMP/device.audio-input.plist" "$app"
codesign --verify --deep --strict "$app"
ditto -c -k --keepParent "$app" "$RUNNER_TEMP/notarize.zip"
notarize "$RUNNER_TEMP/notarize.zip"
xcrun stapler staple "$app"
spctl --assess --type execute "$app"
ditto -c -k --keepParent "$app" "$out/$stem.zip"
mkdir "$RUNNER_TEMP/image"
ditto "$app" "$RUNNER_TEMP/image/ARC.app"
ln -s /Applications "$RUNNER_TEMP/image/Applications"
hdiutil create -fs HFS+ -volname ARC -srcfolder "$RUNNER_TEMP/image" -format UDZO "$out/$stem.dmg"
sign "$out/$stem.dmg"
notarize "$out/$stem.dmg"
xcrun stapler staple "$out/$stem.dmg"
