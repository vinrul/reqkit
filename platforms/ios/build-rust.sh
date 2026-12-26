#!/bin/bash
set -euo pipefail
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
cd "$SRCROOT/../.."

dest="$BUILT_PRODUCTS_DIR/libreqkit.a"

# When invoked by packaging/ios/package-ios.sh with a prebuilt static library,
# reuse it directly instead of compiling Rust twice.
if [[ -n "${REQKIT_PREBUILT_RUST_LIB:-}" && -f "$REQKIT_PREBUILT_RUST_LIB" ]]; then
  cp "$REQKIT_PREBUILT_RUST_LIB" "$dest"
  xcrun lipo -info "$dest"
  exit 0
fi

command -v cargo >/dev/null || { echo "error: Jalankan bash platforms/ios/prepare.sh terlebih dahulu."; exit 1; }
export CARGO_TARGET_DIR="$PROJECT_TEMP_DIR/rust"
unset CC CXX CFLAGS CXXFLAGS CPPFLAGS LDFLAGS AR
libs=()
for arch in $ARCHS; do
  case "$PLATFORM_NAME/$arch" in
    iphoneos/arm64) target=aarch64-apple-ios ;;
    iphonesimulator/arm64) target=aarch64-apple-ios-sim ;;
    iphonesimulator/x86_64) target=x86_64-apple-ios ;;
    *) echo "error: Target belum didukung: $PLATFORM_NAME/$arch"; exit 1 ;;
  esac
  cargo rustc -p reqkit-app --lib --crate-type staticlib --locked --release --target "$target"
  libs+=("$CARGO_TARGET_DIR/$target/release/libreqkit.a")
done
if [[ ${#libs[@]} -eq 1 ]]; then
  cp "${libs[0]}" "$dest"
else
  xcrun lipo -create "${libs[@]}" -output "$dest"
fi
xcrun lipo -info "$dest"
