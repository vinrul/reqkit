#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$SCRIPT_DIR/../.." && pwd)"
ANDROID_DIR="$REPO/platforms/android"
DIST_DIR="$REPO/dist"
JNI_DIR="$ANDROID_DIR/src/main/jniLibs"

ABI="universal"
VERSION=""
VERSION_CODE=""
KEY_CONFIG=""
BUILD_MODE="release"
SKIP_RUST=0

usage() {
  cat <<EOF
Penggunaan:
  bash packaging/android/package-android.sh [opsi]

Opsi:
  --abi <arm64-v8a|x86_64|universal>   Target ABI (default: universal)
  --version <semver>                   Override versionName (default: dari Cargo.toml)
  --version-code <angka>               Override versionCode (default: dari build.gradle)
  --keystore <path>                    Path ke keystore.properties
  --debug                              Build APK debug tanpa signing keystore
  --skip-rust                          Lewati kompilasi cargo-ndk (pakai .so yang ada)
  -h, --help                           Tampilkan bantuan ini
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --abi) ABI="${2:?}"; shift 2 ;;
    --version) VERSION="${2:?}"; shift 2 ;;
    --version-code) VERSION_CODE="${2:?}"; shift 2 ;;
    --keystore) KEY_CONFIG="${2:?}"; shift 2 ;;
    --debug) BUILD_MODE="debug"; shift ;;
    --skip-rust) SKIP_RUST=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "error: Opsi tidak dikenal: $1" >&2; usage; exit 1 ;;
  esac
done

case "$ABI" in
  arm64-v8a|x86_64|universal) ;;
  *) echo "error: --abi harus salah satu dari: arm64-v8a, x86_64, universal." >&2; exit 1 ;;
esac

if [[ -n "${JAVA_HOME:-}" ]]; then
  export PATH="$JAVA_HOME/bin:$PATH"
fi

# Baca local.properties di packaging/android/ jika ada
LOCAL_PROPS="$SCRIPT_DIR/local.properties"
NDK_VER=""
if [[ -f "$LOCAL_PROPS" ]]; then
  while IFS='=' read -r k v; do
    k="$(echo "${k:-}" | tr -d '\r' | xargs)"
    v="$(echo "${v:-}" | tr -d '\r' | xargs)"
    [[ -z "$k" || "$k" == \#* ]] && continue
    if [[ "$k" == "sdk.dir" ]]; then
      v="${v//\\\\/\\}"
      v="${v//\\:/:}"
      export ANDROID_HOME="$v"
    elif [[ "$k" == "ndk.version" ]]; then
      NDK_VER="$v"
    fi
  done < "$LOCAL_PROPS"
fi

if [[ -z "${ANDROID_HOME:-}" ]]; then
  ANDROID_HOME="${ANDROID_SDK_ROOT:-}"
fi
if [[ -z "${ANDROID_HOME:-}" ]]; then
  if [[ "$(uname -s)" == Darwin ]]; then
    ANDROID_HOME="$HOME/Library/Android/sdk"
  else
    ANDROID_HOME="$HOME/Android/Sdk"
  fi
fi
if [[ ! -d "$ANDROID_HOME" ]]; then
  echo "error: Android SDK tidak ditemukan. Atur ANDROID_HOME atau packaging/android/local.properties." >&2
  exit 1
fi
export ANDROID_HOME
export ANDROID_SDK_ROOT="$ANDROID_HOME"

if [[ -n "$NDK_VER" ]]; then
  ANDROID_NDK_HOME="$ANDROID_HOME/ndk/$NDK_VER"
elif [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
  if [[ -f "$ANDROID_HOME/ndk/27.0.12077973/source.properties" ]]; then
    ANDROID_NDK_HOME="$ANDROID_HOME/ndk/27.0.12077973"
  elif [[ -d "$ANDROID_HOME/ndk" ]]; then
    latest_ndk="$(ls -1 "$ANDROID_HOME/ndk" | sort -V | tail -n 1 || true)"
    [[ -n "$latest_ndk" ]] && ANDROID_NDK_HOME="$ANDROID_HOME/ndk/$latest_ndk"
  fi
fi
if [[ -z "${ANDROID_NDK_HOME:-}" || ! -f "$ANDROID_NDK_HOME/source.properties" ]]; then
  echo "error: Android NDK tidak ditemukan. Pasang NDK r27 atau atur ANDROID_NDK_HOME / local.properties." >&2
  exit 1
fi
export ANDROID_NDK_HOME

if [[ -z "$VERSION" ]]; then
  VERSION="$(sed -nE 's/^version = "([^"]+)"/\1/p' "$REPO/Cargo.toml" | head -n 1)"
  VERSION="${VERSION:-0.15.0}"
fi

GRADLE_ARGS=("-PreqkitVersionName=$VERSION")
if [[ -n "$VERSION_CODE" ]]; then
  GRADLE_ARGS+=("-PreqkitVersionCode=$VERSION_CODE")
fi

if [[ "$BUILD_MODE" == "release" && -z "${REQKIT_ANDROID_KEYSTORE_PATH:-}" ]]; then
  if [[ -z "$KEY_CONFIG" ]]; then
    for candidate in "$SCRIPT_DIR/keystore.properties" "$REPO/keystore.properties" "$(dirname "$REPO")/keystore.properties"; do
      if [[ -f "$candidate" ]]; then
        KEY_CONFIG="$candidate"
        break
      fi
    done
  fi
  if [[ -z "$KEY_CONFIG" || ! -f "$KEY_CONFIG" ]]; then
    echo "error: keystore.properties tidak ditemukan." >&2
    echo "Salin packaging/android/keystore.properties.example menjadi packaging/android/keystore.properties," >&2
    echo "atau berikan --keystore <path>, atau atur REQKIT_ANDROID_KEYSTORE_PATH/PASSWORD/ALIAS." >&2
    exit 1
  fi
  GRADLE_ARGS+=("-PreqkitSigningFile=$KEY_CONFIG")
fi

SIGNER=""
if [[ -d "$ANDROID_HOME/build-tools" ]]; then
  for bt in $(ls -1 "$ANDROID_HOME/build-tools" | sort -rV); do
    if [[ -x "$ANDROID_HOME/build-tools/$bt/apksigner" ]]; then
      SIGNER="$ANDROID_HOME/build-tools/$bt/apksigner"
      break
    elif [[ -f "$ANDROID_HOME/build-tools/$bt/apksigner.bat" ]]; then
      SIGNER="$ANDROID_HOME/build-tools/$bt/apksigner.bat"
      break
    fi
  done
fi
if [[ "$BUILD_MODE" == "release" && -z "$SIGNER" ]]; then
  echo "error: apksigner tidak ditemukan di $ANDROID_HOME/build-tools." >&2
  exit 1
fi

echo "=================================================="
echo "ReqKit Android Tablet Packaging"
echo "  Mode    : $BUILD_MODE"
echo "  Version : $VERSION"
echo "  ABI     : $ABI"
echo "  SDK     : $ANDROID_HOME"
echo "  NDK     : $ANDROID_NDK_HOME"
[[ -n "$KEY_CONFIG" ]] && echo "  Keystore: $KEY_CONFIG"
echo "=================================================="

cd "$REPO"

if [[ "$SKIP_RUST" -eq 1 ]]; then
  echo "[1/3] Melewati kompilasi Rust (--skip-rust)..."
else
  command -v cargo-ndk >/dev/null || { echo "error: cargo-ndk belum terpasang. Jalankan: cargo install cargo-ndk" >&2; exit 1; }
  rm -rf "$JNI_DIR"
  mkdir -p "$JNI_DIR"

  export CMAKE_GENERATOR="Ninja"
  export CMAKE_TOOLCHAIN_FILE="$ANDROID_NDK_HOME/build/cmake/android.toolchain.cmake"
  export ANDROID_NDK="$ANDROID_NDK_HOME"
  export ANDROID_PLATFORM="android-26"

  CARGO_ARGS=(-p reqkit-app --locked)
  [[ "$BUILD_MODE" == "release" ]] && CARGO_ARGS+=(--release)

  if [[ "$ABI" == "universal" ]]; then
    echo "[1/3] Kompilasi Rust reqkit-app untuk arm64-v8a dan x86_64..."
    cargo ndk -P 26 -t arm64-v8a -t x86_64 -o platforms/android/src/main/jniLibs build "${CARGO_ARGS[@]}"
  else
    echo "[1/3] Kompilasi Rust reqkit-app untuk $ABI..."
    cargo ndk -P 26 -t "$ABI" -o platforms/android/src/main/jniLibs build "${CARGO_ARGS[@]}"
  fi
fi

if [[ "$ABI" == "universal" ]]; then
  [[ -f "$JNI_DIR/arm64-v8a/libreqkit.so" && -f "$JNI_DIR/x86_64/libreqkit.so" ]] || { echo "error: libreqkit.so tidak lengkap." >&2; exit 1; }
else
  [[ -f "$JNI_DIR/$ABI/libreqkit.so" ]] || { echo "error: libreqkit.so untuk $ABI tidak ditemukan." >&2; exit 1; }
fi

GRADLE_TASK="assembleRelease"
[[ "$BUILD_MODE" == "debug" ]] && GRADLE_TASK="assembleDebug"

echo "[2/3] Menjalankan Gradle $GRADLE_TASK..."
"$ANDROID_DIR/gradlew" -p "$ANDROID_DIR" --console=plain --no-configuration-cache "${GRADLE_ARGS[@]}" "$GRADLE_TASK"

echo "[3/3] Memverifikasi dan menyalin APK ke dist/..."
APK_DIR="$ANDROID_DIR/build/outputs/apk/$BUILD_MODE"
APK_FILE="$(find "$APK_DIR" -maxdepth 1 -name '*.apk' | head -n 1)"
if [[ -z "$APK_FILE" || ! -f "$APK_FILE" ]]; then
  echo "error: APK hasil build tidak ditemukan di $APK_DIR." >&2
  exit 1
fi
if [[ "$BUILD_MODE" == "release" ]]; then
  if [[ "$APK_FILE" == *unsigned* ]]; then
    echo "error: APK release belum ditandatangani. Periksa keystore.properties." >&2
    exit 1
  fi
  "$SIGNER" verify --verbose "$APK_FILE"
fi

ABI_LABEL="$ABI"
[[ "$ABI" == "arm64-v8a" ]] && ABI_LABEL="arm64"
SUFFIX=""
[[ "$BUILD_MODE" == "debug" ]] && SUFFIX="-debug"

mkdir -p "$DIST_DIR"
DEST="$DIST_DIR/ReqKit-android-tablet-${ABI_LABEL}-v${VERSION}${SUFFIX}.apk"
cp -f "$APK_FILE" "$DEST"

if command -v sha256sum >/dev/null; then
  HASH="$(sha256sum "$DEST" | awk '{print $1}')"
elif command -v shasum >/dev/null; then
  HASH="$(shasum -a 256 "$DEST" | awk '{print $1}')"
else
  HASH="(sha256 tool tidak tersedia)"
fi

echo "APK   : $DEST"
echo "SHA256: $HASH"
echo "BERHASIL: Packaging Android selesai."
