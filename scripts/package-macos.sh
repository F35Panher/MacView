#!/bin/bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

ARCH="${MACVIEW_ARCH:-$(uname -m)}"
BUNDLE_ID="${MACVIEW_BUNDLE_ID:-com.example.macview}"
OUTPUT_DIR="${MACVIEW_OUTPUT_DIR:-$ROOT_DIR/target/package}"
VERSION="$(awk -F '"' '/^version = / { print $2; exit }' Cargo.toml)"

case "$BUNDLE_ID" in
    ""|.*|*.|*..*|*[!A-Za-z0-9.-]*)
        echo "Invalid MACVIEW_BUNDLE_ID: $BUNDLE_ID" >&2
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

case "$VERSION" in
    ""|*[!0-9.]*)
        echo "Cargo.toml package version must contain only digits and dots." >&2
        exit 2
        ;;
esac

case "$ARCH" in
    arm64|aarch64)
        ARCH_TAG="arm64"
        TARGETS=("aarch64-apple-darwin")
        ;;
    x86_64)
        ARCH_TAG="x86_64"
        TARGETS=("x86_64-apple-darwin")
        ;;
    universal)
        ARCH_TAG="universal"
        TARGETS=("aarch64-apple-darwin" "x86_64-apple-darwin")
        ;;
    *)
        echo "MACVIEW_ARCH must be arm64, x86_64, or universal (got: $ARCH)." >&2
        exit 2
        ;;
esac

for target in "${TARGETS[@]}"; do
    if ! rustup target list --installed | grep -Fxq "$target"; then
        echo "Rust target $target is missing. Install it with: rustup target add $target" >&2
        exit 2
    fi
    cargo build --release --target "$target"
done

mkdir -p "$OUTPUT_DIR/MacView.app/Contents/MacOS" "$OUTPUT_DIR/MacView.app/Contents/Resources"
APP_PATH="$OUTPUT_DIR/MacView.app"
APP_EXECUTABLE="$APP_PATH/Contents/MacOS/MacView"

if [[ "$ARCH_TAG" == "universal" ]]; then
    lipo -create \
        "$ROOT_DIR/target/aarch64-apple-darwin/release/macview" \
        "$ROOT_DIR/target/x86_64-apple-darwin/release/macview" \
        -output "$APP_EXECUTABLE"
else
    cp "$ROOT_DIR/target/${TARGETS[0]}/release/macview" "$APP_EXECUTABLE"
fi
chmod 755 "$APP_EXECUTABLE"

cat > "$APP_PATH/Contents/Info.plist" <<PLIST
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
    <string>$VERSION</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
PLIST

plutil -lint "$APP_PATH/Contents/Info.plist"

if [[ -n "${MACVIEW_SIGN_IDENTITY:-}" ]]; then
    case "$BUNDLE_ID" in
        com.example.*)
        echo "Set a unique MACVIEW_BUNDLE_ID before signing a release." >&2
        exit 2
        ;;
    esac
    codesign --force --options runtime --timestamp \
        --sign "$MACVIEW_SIGN_IDENTITY" "$APP_PATH"
    codesign --verify --deep --strict --verbose=2 "$APP_PATH"
else
    if [[ -d "$APP_PATH/Contents/_CodeSignature" ]]; then
        codesign --remove-signature "$APP_PATH"
    fi
    echo "Packaging unsigned app. Set MACVIEW_SIGN_IDENTITY to sign for distribution."
fi

if [[ -n "${MACVIEW_NOTARY_PROFILE:-}" ]]; then
    if [[ -z "${MACVIEW_SIGN_IDENTITY:-}" ]]; then
        echo "Notarization requires MACVIEW_SIGN_IDENTITY." >&2
        exit 2
    fi
    NOTARY_DIR="$(mktemp -d "${TMPDIR:-/tmp}/macview-notary.XXXXXX")"
    trap 'rm -rf "$NOTARY_DIR"' EXIT
    ditto -c -k --sequesterRsrc --keepParent \
        "$APP_PATH" "$NOTARY_DIR/MacView.zip"
    xcrun notarytool submit "$NOTARY_DIR/MacView.zip" \
        --keychain-profile "$MACVIEW_NOTARY_PROFILE" --wait
    xcrun stapler staple "$APP_PATH"
    xcrun stapler validate "$APP_PATH"
fi

ZIP_PATH="$OUTPUT_DIR/MacView-$VERSION-$ARCH_TAG.zip"
ditto -c -k --sequesterRsrc --keepParent "$APP_PATH" "$ZIP_PATH"
echo "App bundle: $APP_PATH"
echo "Distribution archive: $ZIP_PATH"
