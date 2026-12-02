#!/bin/sh
# Populate the Tauri bundle from pinned release v0.3.0; CLAUDETTE_ENGINE_DIR is an optional verified cache.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
dest="$here/../src-tauri/resources/claudette"
tmp=$(mktemp -d "$dest/.fetch.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT HUP INT TERM
cp "$dest/SHA256SUMS" "$tmp/SHA256SUMS"
for file in claudette-darwin-arm64 claudette-darwin-x64 claudette-linux-arm64 claudette-linux-x64; do
  if [ -n "${CLAUDETTE_ENGINE_DIR:-}" ]; then
    cp "$CLAUDETTE_ENGINE_DIR/$file" "$tmp/$file"
  else
    curl -fLSs --proto '=https' --tlsv1.2 --connect-timeout 15 --max-time 120 --retry 2 \
      "https://github.com/oshinop/claudette/releases/download/v0.3.0/$file" -o "$tmp/$file"
  fi
  chmod 0755 "$tmp/$file"
done
(cd "$tmp"; if command -v shasum >/dev/null 2>&1; then shasum -a 256 -c SHA256SUMS; else sha256sum -c SHA256SUMS; fi)
for file in claudette-darwin-arm64 claudette-darwin-x64 claudette-linux-arm64 claudette-linux-x64; do
  mv -f "$tmp/$file" "$dest/$file"
done
