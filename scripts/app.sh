#!/usr/bin/env bash
# Builds dist/Rim.app and dist/Rim.zip for Apple silicon and Intel.
# On a Mac this uses Xcode's command line tools. On Linux it uses LLVM's linker and rcodesign.
set -euo pipefail
cd "$(dirname "$0")/.."
mac=$([ "$(uname)" = Darwin ] && echo 1 || echo)
if [ -n "$mac" ]; then export MACOSX_DEPLOYMENT_TARGET=13.0; else . scripts/env-mac.sh; fi
rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null 2>&1 || true
cargo build --release -p rim --target aarch64-apple-darwin --target x86_64-apple-darwin

app=dist/Rim.app
rm -rf "$app" dist/Rim.zip; mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
arm=target/aarch64-apple-darwin/release/rim; intel=target/x86_64-apple-darwin/release/rim
cp app/Info.plist "$app/Contents/"; cp app/assets/Rim.icns "$app/Contents/Resources/"; printf 'APPL????' > "$app/Contents/PkgInfo"
if [ -n "$mac" ]; then
  lipo -create "$arm" "$intel" -output "$app/Contents/MacOS/Rim"
  codesign --force --sign "${SIGN_AS:--}" "$app"
  ditto -c -k --keepParent "$app" dist/Rim.zip
else
  rcodesign macho-universal-create -o "$app/Contents/MacOS/Rim" "$arm" "$intel"
  chmod 755 "$app/Contents/MacOS/Rim"
  rcodesign sign "$app"
  (cd dist && zip -qry Rim.zip Rim.app)
fi
echo "Built $app"
