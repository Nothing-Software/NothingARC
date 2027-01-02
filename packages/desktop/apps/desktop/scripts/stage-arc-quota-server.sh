#!/usr/bin/env bash
# Stage the official App Server next to a native ARC executable on macOS.
set -euo pipefail

stage=$(cd "${1:?usage: stage-arc-quota-server.sh STAGE [TARGET]}" && pwd)
target=${2:-$(uname -m)}
case "$target" in
  arm64|aarch64-apple-darwin)
    platform=darwin-arm64
    ;;
  x86_64|x86_64-apple-darwin)
    platform=darwin-x64
    ;;
  *) echo "Unsupported macOS target: $target" >&2; exit 1 ;;
esac
destination=$stage/arc-quota-server
if [[ -e "$destination" || -L "$destination" ]]; then
  echo "ARC quota server staging directory already exists." >&2
  exit 1
fi

release="$(cd "$(dirname "$0")/../../../scripts" && pwd)/arc-codex.json"
field() { plutil -extract "$1" raw "$release"; }
version=rust-v$(field version)
variant=$(field variant)
triple=$(field "targets.$platform.triple")
digest=$(field "targets.$platform.sha256")
archive=$variant-package-$triple.tar.zst
work=$(mktemp -d "$stage/.arc-quota.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
cd "$work"
download() {
  curl --proto '=https' --fail --silent --show-error --location --output "$1" "$2"
  printf '%s  %s\n' "$3" "$1" | shasum -a 256 -c -
}

download "$archive" "https://github.com/openai/codex/releases/download/$version/$archive" "$digest"
download LICENSE "https://raw.githubusercontent.com/openai/codex/$version/LICENSE" "$(field license)"
download NOTICE "https://raw.githubusercontent.com/openai/codex/$version/NOTICE" "$(field notice)"
mkdir package
tar -xf "$archive" -C package
manifest=package/codex-package.json
[[ $(plutil -extract version raw "$manifest") == "${version#rust-v}" ]]
[[ $(plutil -extract target raw "$manifest") == "$triple" ]]
[[ $(plutil -extract variant raw "$manifest") == "$variant" ]]
[[ $(plutil -extract entrypoint raw "$manifest") == bin/codex-app-server ]]
[[ -x package/bin/codex-app-server ]]
mv LICENSE NOTICE package/
mv package "$destination"
