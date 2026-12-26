#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$SCRIPT_DIR/../.." && pwd)"
IOS_DIR="$REPO/platforms/ios"
XCODEPROJ="$IOS_DIR/ReqKit.xcodeproj"
DIST_DIR="$REPO/dist"

VERSION=""
BUILD_NUMBER=""
BUNDLE_ID="dev.vinrul.reqkit"
TEAM_ID=""
EXPORT_METHOD="release-testing"
SKIP_RUST=0

usage() {
  cat <<EOF
Penggunaan:
  bash packaging/ios/package-ios.sh [opsi]

Opsi:
  --version <semver>           Override MARKETING_VERSION (default: dari Cargo.toml)
  --build-number <angka>       Override CURRENT_PROJECT_VERSION (default: dari project.pbxproj)
  --bundle-id <id>             Override PRODUCT_BUNDLE_IDENTIFIER (default: dev.vinrul.reqkit)
  --team-id <APPLE_TEAM_ID>    Apple Developer Team ID untuk signed .ipa (jika kosong -> unsigned .xcarchive.zip)
  --export-method <metode>     Metode ekspor IPA saat --team-id diisi (default: release-testing)
                               Didukung: release-testing, ad-hoc, development, debugging, app-store-connect
  --skip-rust                  Lewati kompilasi Rust jika target/aarch64-apple-ios/release/libreqkit.a sudah ada
  -h, --help                   Tampilkan bantuan ini
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) VERSION="${2:?}"; shift 2 ;;
    --build-number) BUILD_NUMBER="${2:?}"; shift 2 ;;
    --bundle-id) BUNDLE_ID="${2:?}"; shift 2 ;;
    --team-id) TEAM_ID="${2:?}"; shift 2 ;;
    --export-method) EXPORT_METHOD="${2:?}"; shift 2 ;;
    --skip-rust) SKIP_RUST=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "error: Opsi tidak dikenal: $1" >&2; usage; exit 1 ;;
  esac
done

case "$EXPORT_METHOD" in
  release-testing|ad-hoc|development|debugging|app-store-connect) ;;
  *)
    echo "error: --export-method tidak valid: $EXPORT_METHOD" >&2
    echo "Pilihan: release-testing, ad-hoc, development, debugging, app-store-connect" >&2
    exit 1
    ;;
esac

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "error: Packaging iPadOS/iOS wajib dijalankan di macOS dengan Xcode." >&2
  exit 1
fi

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

if ! xcrun --sdk iphoneos --show-sdk-path >/dev/null 2>&1; then
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi
command -v xcodebuild >/dev/null || { echo "error: Xcode belum terpasang." >&2; exit 1; }
xcrun --sdk iphoneos --show-sdk-path >/dev/null || { echo "error: iOS Platform SDK belum terpasang di Xcode." >&2; exit 1; }

if [[ -z "$VERSION" ]]; then
  VERSION="$(sed -nE 's/^version = "([^"]+)"/\1/p' "$REPO/Cargo.toml" | head -n 1)"
  VERSION="${VERSION:-0.15.0}"
fi
if [[ -z "$BUILD_NUMBER" ]]; then
  BUILD_NUMBER="$(sed -nE 's/.*CURRENT_PROJECT_VERSION = ([0-9]+);/\1/p' "$XCODEPROJ/project.pbxproj" | head -n 1)"
  BUILD_NUMBER="${BUILD_NUMBER:-19}"
fi

RUST_LIB="$REPO/target/aarch64-apple-ios/release/libreqkit.a"

echo "=================================================="
echo "ReqKit iPadOS Packaging"
echo "  Version      : $VERSION (build $BUILD_NUMBER)"
echo "  Bundle ID    : $BUNDLE_ID"
if [[ -n "$TEAM_ID" ]]; then
  echo "  Signing      : Signed IPA (Team: $TEAM_ID, Method: $EXPORT_METHOD)"
else
  echo "  Signing      : Unsigned .xcarchive.zip"
fi
echo "=================================================="

cd "$REPO"

if [[ "$SKIP_RUST" -eq 1 ]]; then
  echo "[1/3] Melewati kompilasi Rust (--skip-rust)..."
  if [[ ! -f "$RUST_LIB" ]]; then
    echo "error: $RUST_LIB belum tersedia. Jalankan tanpa --skip-rust terlebih dahulu." >&2
    exit 1
  fi
else
  command -v cargo >/dev/null || { echo "error: Rust/cargo belum terpasang." >&2; exit 1; }
  echo "[1/3] Kompilasi Rust reqkit-app (aarch64-apple-ios release)..."
  if command -v rustup >/dev/null; then
    rustup target add aarch64-apple-ios >/dev/null 2>&1 || true
  fi
  unset CC CXX CFLAGS CXXFLAGS CPPFLAGS LDFLAGS AR
  cargo rustc -p reqkit-app --lib --crate-type staticlib --locked --release --target aarch64-apple-ios
  [[ -f "$RUST_LIB" ]] || { echo "error: Kompilasi gagal, $RUST_LIB tidak terbentuk." >&2; exit 1; }
fi

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/reqkit-ios-pkg.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT

ARCHIVE_PATH="$WORK_DIR/ReqKit.xcarchive"
mkdir -p "$DIST_DIR"

COMMON_XCODE_ARGS=(
  -project "$XCODEPROJ"
  -scheme ReqKit
  -configuration Release
  -destination "generic/platform=iOS"
  -archivePath "$ARCHIVE_PATH"
  "REQKIT_PREBUILT_RUST_LIB=$RUST_LIB"
  "MARKETING_VERSION=$VERSION"
  "CURRENT_PROJECT_VERSION=$BUILD_NUMBER"
  "PRODUCT_BUNDLE_IDENTIFIER=$BUNDLE_ID"
)

if [[ -n "$TEAM_ID" ]]; then
  echo "[2/3] Membuat signed Xcode Archive..."
  xcodebuild archive \
    "${COMMON_XCODE_ARGS[@]}" \
    "DEVELOPMENT_TEAM=$TEAM_ID" \
    "CODE_SIGN_STYLE=Automatic" \
    -allowProvisioningUpdates

  EXPORT_PLIST="$WORK_DIR/ExportOptions.plist"
  EXPORT_OUT="$WORK_DIR/export"
  cat > "$EXPORT_PLIST" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>method</key>
  <string>${EXPORT_METHOD}</string>
  <key>teamID</key>
  <string>${TEAM_ID}</string>
  <key>signingStyle</key>
  <string>automatic</string>
  <key>compileBitcode</key>
  <false/>
</dict>
</plist>
EOF

  echo "[3/3] Mengekspor .ipa (method: $EXPORT_METHOD)..."
  xcodebuild -exportArchive \
    -archivePath "$ARCHIVE_PATH" \
    -exportOptionsPlist "$EXPORT_PLIST" \
    -exportPath "$EXPORT_OUT" \
    -allowProvisioningUpdates

  IPA_SRC="$(find "$EXPORT_OUT" -maxdepth 1 -name '*.ipa' | head -n 1)"
  if [[ -z "$IPA_SRC" || ! -f "$IPA_SRC" ]]; then
    echo "error: File .ipa tidak ditemukan di hasil exportArchive." >&2
    exit 1
  fi

  DEST="$DIST_DIR/ReqKit-ipad-arm64-v${VERSION}.ipa"
  cp -f "$IPA_SRC" "$DEST"
  HASH="$(shasum -a 256 "$DEST" | awk '{print $1}')"
  echo "IPA   : $DEST"
  echo "SHA256: $HASH"
else
  echo "[2/3] Membuat unsigned Xcode Archive..."
  xcodebuild archive \
    "${COMMON_XCODE_ARGS[@]}" \
    "CODE_SIGNING_ALLOWED=NO" \
    "CODE_SIGNING_REQUIRED=NO"

  echo "[3/3] Mengarsipkan .xcarchive ke dist/..."
  DEST="$DIST_DIR/ReqKit-ipad-arm64-unsigned-v${VERSION}.xcarchive.zip"
  rm -f "$DEST"
  (cd "$WORK_DIR" && ditto -c -k --sequesterRsrc --keepParent "ReqKit.xcarchive" "$DEST")
  HASH="$(shasum -a 256 "$DEST" | awk '{print $1}')"
  echo "ARCHIVE: $DEST"
  echo "SHA256 : $HASH"
fi

echo "BERHASIL: Packaging iPadOS selesai."
