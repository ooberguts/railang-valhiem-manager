#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/.."
binary=railang-valhiem-manager
bundle="Railang Valhiem Manager.app"
release="railang-valhiem-manager-macos-universal.zip"
export MACOSX_DEPLOYMENT_TARGET=12.0
export RAILANG_GITHUB_REPOSITORY="${RAILANG_GITHUB_REPOSITORY:-ooberguts/railang-valhiem-manager}"
target_dir="${CARGO_TARGET_DIR:-target}"
output="$target_dir/macos-release"

cargo build --locked --release --target aarch64-apple-darwin
cargo build --locked --release --target x86_64-apple-darwin
case "$(uname -m)" in
    arm64) native_target=aarch64-apple-darwin ;;
    x86_64) native_target=x86_64-apple-darwin ;;
    *) echo 'Run this script on an Apple Silicon or Intel Mac.' >&2; exit 1 ;;
esac
version=$("$target_dir/$native_target/release/$binary" --version)
version=${version##* }
if [[ -n ${GITHUB_REF_NAME:-} && ${GITHUB_REF_TYPE:-} == tag && ${GITHUB_EVENT_NAME:-} == push ]]; then
    if [[ "$GITHUB_REF_NAME" != "v$version" ]]; then
        echo "Tag $GITHUB_REF_NAME does not match Cargo version $version" >&2
        exit 1
    fi
fi

app="$output/$bundle"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp assets/AppIcon.icns "$app/Contents/Resources/AppIcon.icns"
xcrun lipo -create -output "$app/Contents/MacOS/$binary" \
    "$target_dir/aarch64-apple-darwin/release/$binary" \
    "$target_dir/x86_64-apple-darwin/release/$binary"
xcrun lipo "$app/Contents/MacOS/$binary" -verify_arch arm64
xcrun lipo "$app/Contents/MacOS/$binary" -verify_arch x86_64
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key><string>$binary</string>
    <key>CFBundleIdentifier</key><string>com.ooberguts.railang-valhiem-manager</string>
    <key>CFBundleName</key><string>Railang Valhiem Manager</string>
    <key>CFBundleDisplayName</key><string>Railang Valhiem Manager</string>
    <key>CFBundleIconFile</key><string>AppIcon.icns</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
/usr/bin/plutil -lint "$app/Contents/Info.plist"
/usr/bin/codesign --force --sign - "$app"
/usr/bin/codesign --verify --strict "$app"
"$app/Contents/MacOS/$binary" --version
rm -f "$output/$release"
/usr/bin/ditto -c -k --keepParent "$app" "$output/$release"
