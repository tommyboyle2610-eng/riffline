#!/usr/bin/env bash
# Builds, signs and collects one release in release/. Usage: ./release.sh "What changed"
# The signing key stays outside the project, at ~/.tauri/riffline.key. Installed copies only accept updates signed with it.
set -euo pipefail
cd "$(dirname "$0")"; notes="${1:?Say what changed}"; v=$(node -p "require('./src-tauri/tauri.conf.json').version")
export TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/riffline.key)" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""
export RUSTFLAGS="--remap-path-prefix=$(cygpath -w "$HOME")=~"
npx tauri build
b="src-tauri/target/release/bundle/nsis/Riffline_${v}_x64-setup.exe"; rm -rf release; mkdir release
cp "$b" release/Riffline-Setup.exe; cp src-tauri/target/release/riffline.exe release/Riffline.exe
V="$v" NOTES="$notes" SIG="$(cat "$b.sig")" node -e 'const e=process.env;require("fs").writeFileSync("release/latest.json",JSON.stringify({version:e.V,notes:e.NOTES,pub_date:new Date().toISOString(),platforms:{"windows-x86_64":{signature:e.SIG,url:`https://github.com/tommyboyle2610-eng/riffline/releases/download/v${e.V}/Riffline-Setup.exe`}}},null,2))'
echo "Ready in release/. Publish with: gh release create v$v release/* --title \"Riffline $v\" --notes \"...\""
