#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
[[ "$(uname -s)" == Darwin ]] || { echo "Jalankan di Mac dengan Xcode."; exit 1; }
if ! xcrun --sdk iphoneos --show-sdk-path >/dev/null 2>&1; then
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi
xcodebuild -version
xcrun --sdk iphoneos --show-sdk-path
command -v rustup >/dev/null || { echo "Pasang Rust lewat https://rustup.rs lalu jalankan kembali."; exit 1; }
rustup target add aarch64-apple-ios
case "$(uname -m)" in
  arm64) rustup target add aarch64-apple-ios-sim ;;
  x86_64) rustup target add x86_64-apple-ios ;;
esac
cargo test -p reqkit-app --lib --locked --manifest-path ../../Cargo.toml
xcodebuild -project ReqKit.xcodeproj -scheme ReqKit -configuration Debug \
  -destination 'generic/platform=iOS' CODE_SIGNING_ALLOWED=NO build
echo "Build tanpa tanda tangan berhasil. Pilih Team di Xcode untuk menjalankan di iPad."
open ReqKit.xcodeproj
