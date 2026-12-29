#!/bin/bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

BUNDLE_ID="${MACVIEW_BUNDLE_ID:-}"
APP_IDENTITY="${MACVIEW_APP_SIGN_IDENTITY:-}"
INSTALLER_IDENTITY="${MACVIEW_INSTALLER_IDENTITY:-}"
PROVISION_PROFILE="${MACVIEW_PROVISION_PROFILE:-}"
OUTPUT_DIR="${MACVIEW_OUTPUT_DIR:-$ROOT_DIR/target/mas}"
VERSION="$(awk -F '"' '/^version = / { print $2; exit }' Cargo.toml)"
BUILD_NUMBER="${MACVIEW_BUILD_NUMBER:-$VERSION}"
ENTITLEMENTS="$ROOT_DIR/Entitlements.plist"
TARGETS=("aarch64-apple-darwin" "x86_64-apple-darwin")

if [[ -z "$BUNDLE_ID" || -z "$APP_IDENTITY" || -z "$INSTALLER_IDENTITY" || -z "$PROVISION_PROFILE" ]]; then
    echo "Set MACVIEW_BUNDLE_ID, MACVIEW_APP_SIGN_IDENTITY, MACVIEW_INSTALLER_IDENTITY, and MACVIEW_PROVISION_PROFILE." >&2
    exit 2
fi

case "$BUNDLE_ID" in
    ""|.*|*.|*..*|*[!A-Za-z0-9.-]*|com.example.*)
        echo "Set MACVIEW_BUNDLE_ID to a valid, non-placeholder reverse-DNS identifier." >&2
        exit 2
        ;;
esac
case "$BUNDLE_ID" in
    *.*) ;;
    *)
        echo "MACVIEW_BUNDLE_ID must be a reverse-DNS identifier." >&2
        exit 2
        ;;
esac
case "$VERSION:$BUILD_NUMBER" in
    *[!0-9.:]*|:*|*:)
        echo "Cargo version and MACVIEW_BUILD_NUMBER must contain only digits and dots." >&2
        exit 2
        ;;
esac

if [[ ! -f "$PROVISION_PROFILE" ]]; then
    echo "Provisioning profile not found: $PROVISION_PROFILE" >&2
    exit 2
fi
if [[ ! -f "$ENTITLEMENTS" ]]; then
    echo "Entitlements file not found: $ENTITLEMENTS" >&2
    exit 2
fi

for target in "${TARGETS[@]}"; do
    if ! rustup target list --installed | grep -Fxq "$target"; then
        echo "Rust target $target is missing. Install both targets with: rustup target add aarch64-apple-darwin x86_64-apple-darwin" >&2
        exit 2
    fi
done

TEMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/macview-mas.XXXXXX")"
trap 'rm -rf "$TEMP_DIR"' EXIT
PROFILE_PLIST="$TEMP_DIR/profile.plist"
security cms -D -i "$PROVISION_PROFILE" > "$PROFILE_PLIST"
PROFILE_APP_ID="$(/usr/libexec/PlistBuddy -c 'Print :Entitlements:application-identifier' "$PROFILE_PLIST")"
if [[ "${PROFILE_APP_ID#*.}" != "$BUNDLE_ID" ]]; then
    echo "Provisioning profile application identifier does not match $BUNDLE_ID: $PROFILE_APP_ID" >&2
    exit 2
fi

for target in "${TARGETS[@]}"; do
    cargo build --release --target "$target"
done

APP_PATH="$OUTPUT_DIR/MacView.app"
APP_CONTENTS="$APP_PATH/Contents"
APP_EXECUTABLE="$APP_CONTENTS/MacOS/MacView"
mkdir -p "$APP_CONTENTS/MacOS" "$APP_CONTENTS/Resources"
lipo -create \
    "$ROOT_DIR/target/aarch64-apple-darwin/release/macview" \
    "$ROOT_DIR/target/x86_64-apple-darwin/release/macview" \
    -output "$APP_EXECUTABLE"
chmod 755 "$APP_EXECUTABLE"
cp "$PROVISION_PROFILE" "$APP_CONTENTS/embedded.provisionprofile"

cat > "$APP_CONTENTS/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>MacView</string>
    <key>CFBundleIdentifier</key>
    <string>$BUNDLE_ID</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>MacView</string>
    <key>CFBundleDisplayName</key>
    <string>MacView</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$VERSION</string>
    <key>CFBundleVersion</key>
    <string>$BUILD_NUMBER</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
PLIST
plutil -lint "$APP_CONTENTS/Info.plist"
plutil -lint "$ENTITLEMENTS"

while IFS= read -r -d '' candidate; do
    if [[ "$candidate" != "$APP_EXECUTABLE" ]] && /usr/bin/file -b "$candidate" | /usr/bin/grep -q 'Mach-O'; then
        codesign --force --options runtime --sign "$APP_IDENTITY" "$candidate"
    fi
done < <(find "$APP_CONTENTS" -type f -print0)

while IFS= read -r -d '' nested_bundle; do
    codesign --force --options runtime --sign "$APP_IDENTITY" "$nested_bundle"
done < <(
    find "$APP_CONTENTS" -depth -type d \
        \( -name '*.app' -o -name '*.appex' -o -name '*.framework' -o -name '*.plugin' -o -name '*.xpc' \) \
        -print0
)

codesign --force --options runtime \
    --entitlements "$ENTITLEMENTS" \
    --sign "$APP_IDENTITY" "$APP_PATH"
codesign --verify --deep --strict --verbose=2 "$APP_PATH"

PKG_PATH="$OUTPUT_DIR/MacView-$VERSION-$BUILD_NUMBER.pkg"
productbuild --component "$APP_PATH" /Applications \
    --sign "$INSTALLER_IDENTITY" "$PKG_PATH"
pkgutil --check-signature "$PKG_PATH"

echo "Signed app bundle: $APP_PATH"
echo "Mac App Store package: $PKG_PATH"
