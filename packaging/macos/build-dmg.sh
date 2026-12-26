#!/usr/bin/env bash
# Builds dist/AgentCTX-macos-universal.dmg (Intel + Apple Silicon). Run from the repository root.
set -euo pipefail
version="${1:?usage: build-dmg.sh <version>}"

export MACOSX_DEPLOYMENT_TARGET=11.0
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
app="$stage/AgentCTX.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" dist

for target in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo build --release --locked --target "$target"
done
for bin in agentctx agentctx-gui; do
  lipo -create -output "$app/Contents/MacOS/$bin" \
    "target/aarch64-apple-darwin/release/$bin" "target/x86_64-apple-darwin/release/$bin"
done
cp assets/icon.icns "$app/Contents/Resources/icon.icns"
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"

# Ad-hoc signature: Apple Silicon refuses to run unsigned code. This is not notarization.
codesign --force --sign - "$app/Contents/MacOS/agentctx"
codesign --force --sign - "$app"

ln -s /Applications "$stage/Applications"
hdiutil create -volname AgentCTX -srcfolder "$stage" -ov -format UDZO dist/AgentCTX-macos-universal.dmg
