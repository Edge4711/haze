#!/bin/sh
# Builds Haze.app (and haze-macos-<arch>.zip next to it) under target/.
#
#   packaging/macos/make-app.sh               # this Mac's architecture
#   packaging/macos/make-app.sh --universal   # arm64 + x86_64 in one binary (rustup targets needed)
#
# Signing: ad-hoc by default (runs on this Mac; on another one Gatekeeper asks once: System
# Settings > Privacy & Security > Open Anyway). With a Developer ID:
#   HAZE_SIGN_ID="Developer ID Application: Name (TEAMID)"   hardened runtime + timestamp
#   HAZE_NOTARY_PROFILE=<profile>   also notarize and staple (xcrun notarytool store-credentials)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$root"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ "${1:-}" = "--universal" ]; then
    arch=universal
    for t in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo build --release --locked -p katana-studio --target "$t"
    done
    bin=target/haze-universal
    lipo -create -output "$bin" target/aarch64-apple-darwin/release/haze target/x86_64-apple-darwin/release/haze
else
    arch=$(uname -m)
    cargo build --release --locked -p katana-studio
    bin=target/release/haze
fi

app=target/Haze.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/haze"
cp crates/haze-dsp/kit/LICENSE.txt "$app/Contents/Resources/LICENSE-Haze-Acoustic.txt"
sed "s/@VERSION@/$version/g" "$here/Info.plist" > "$app/Contents/Info.plist"

# icon: the committed PNGs into an .icns
set_dir=target/haze.iconset
rm -rf "$set_dir" && mkdir -p "$set_dir"
p=packaging
sips -z 16 16 "$p/haze-32.png" --out "$set_dir/icon_16x16.png" >/dev/null
cp "$p/haze-32.png" "$set_dir/icon_16x16@2x.png"
cp "$p/haze-32.png" "$set_dir/icon_32x32.png"
cp "$p/haze-64.png" "$set_dir/icon_32x32@2x.png"
cp "$p/haze-128.png" "$set_dir/icon_128x128.png"
cp "$p/haze-256.png" "$set_dir/icon_128x128@2x.png"
cp "$p/haze-256.png" "$set_dir/icon_256x256.png"
cp "$p/haze-512.png" "$set_dir/icon_256x256@2x.png"
cp "$p/haze-512.png" "$set_dir/icon_512x512.png"
iconutil -c icns "$set_dir" -o "$app/Contents/Resources/haze.icns"

ent="$here/haze.entitlements"
if [ -n "${HAZE_SIGN_ID:-}" ]; then
    codesign --force --options runtime --timestamp --entitlements "$ent" --sign "$HAZE_SIGN_ID" "$app"
else
    codesign --force --entitlements "$ent" --sign - "$app"
fi
codesign --verify --strict "$app"

zip="target/haze-macos-$arch.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
if [ -n "${HAZE_SIGN_ID:-}" ] && [ -n "${HAZE_NOTARY_PROFILE:-}" ]; then
    xcrun notarytool submit "$zip" --keychain-profile "$HAZE_NOTARY_PROFILE" --wait
    xcrun stapler staple "$app"
    rm -f "$zip" && ditto -c -k --keepParent "$app" "$zip"
fi
echo "$app"
echo "$zip"
