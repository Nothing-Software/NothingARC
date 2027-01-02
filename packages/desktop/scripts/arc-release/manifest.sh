#!/usr/bin/env bash
set -euo pipefail

version=$OPENCODE_RUNE_VERSION
[[ "$version" == "$(tr -d '\r\n' < ../../arc/version.txt)" ]]
[[ "$version" =~ ^f([0-9]{1,5})\.([0-9]{1,3})\.([0-9]{1,3})$ ]]
sequence=$((10#${BASH_REMATCH[1]} * 1000000 + 10#${BASH_REMATCH[2]} * 1000 + 10#${BASH_REMATCH[3]}))
node --input-type=module <<'JS'
import { createPrivateKey, createPublicKey } from "node:crypto"
const seed = Buffer.from(process.env.ARC_UPDATE_SEED.trim(), "base64")
const key = createPrivateKey({
  key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), seed]),
  format: "der",
  type: "pkcs8",
})
const publicKey = createPublicKey(key).export({ format: "jwk" })
if (Buffer.from(publicKey.x, "base64url").toString("hex") !== process.env.ARC_UPDATE_PUBLIC_KEY.toLowerCase()) {
  throw new Error("The release key does not match the public key embedded in ARC")
}
JS

cd target/arc-release
base="https://github.com/Nothing-Software/NothingARC/releases/download/$version"
stem="Nothing-ARC-$version"
targets=()
for arch in arm64 x64; do
  win="$stem-windows-$arch"
  mac="$stem-macos-$arch"
  [[ -s "$win-setup.exe" && -s "$win.tar.zst" && -s "$mac.dmg" && -s "$mac.zip" ]]
  triple=darwin-aarch64
  if [[ "$arch" == x64 ]]; then triple=darwin-x86_64; fi
  targets+=(--target "windows-$arch-zst=$win.tar.zst@$base/$win.tar.zst")
  targets+=(--target "$triple=$mac.zip@$base/$mac.zip")
done

rune-update-sign manifest --app nothing-arc --artifact desktop --channel stable \
  --version "$version" --sequence "$sequence" --key-env ARC_UPDATE_SEED \
  "${targets[@]}" --out latest.json
unset ARC_UPDATE_SEED
printf '{"releases":[{"tag":"%s","highlights":[]}]}\n' "$version" > changelog.json
