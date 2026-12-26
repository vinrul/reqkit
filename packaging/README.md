# Panduan Packaging `ReqKit` (Android Tablet & iPadOS)

Panduan langkah demi langkah untuk mem-build, menandatangani, dan memaketkan aplikasi **ReqKit** (`crates/reqkit-app`) untuk **Android Tablet** dan **iPadOS (iPad)**.

---

## Ringkasan Platform

| Platform | Mesin Host Build | Script Packaging | Output di `dist/` | Signing |
| --- | --- | --- | --- | --- |
| **Android Tablet (`universal` / `arm64-v8a` / `x86_64`)** | Windows / macOS / Linux | `packaging/android/package-android.bat` (Win)<br>`packaging/android/package-android.sh` (macOS/Linux) | `ReqKit-android-tablet-<abi>-v<ver>.apk` | `keystore.properties` (atau env var `REQKIT_ANDROID_KEYSTORE_*`) |
| **iPadOS (`arm64`)** | macOS + Xcode 15/16+ | `packaging/ios/package-ios.sh` | `ReqKit-ipad-arm64-v<ver>.ipa` (signed)<br>`ReqKit-ipad-arm64-unsigned-v<ver>.xcarchive.zip` (unsigned) | `--team-id` + `--export-method release-testing` / `ad-hoc` |

---

## Persiapan Umum

1. **Rust Toolchain terbaru** (`rustup`, `cargo`):
   ```bash
   rustc --version
   cargo --version
   ```
2. **Verifikasi test & lint sebelum rilis**:
   ```bash
   cargo test -p reqkit-app --lib --locked
   cargo clippy --workspace --all-targets -- -D warnings
   ```
3. **Output packaging** selalu ditulis ke folder `dist/` (otomatis diabaikan oleh `.gitignore`) beserta checksum **SHA-256**.

---

## 1. Android Tablet (`.apk` Release & Debug)

### Prasyarat (1× Setup)
1. **Android SDK (API 36)** + **Build-Tools** + **Android NDK r27 (`27.0.12077973`)** — bisa dipasang via Android Studio *SDK Manager*.
2. **CMake & Ninja** (diperlukan oleh `aws-lc-sys` saat cross-compile NDK).
3. **JDK 17 atau JDK 21** — pastikan `JAVA_HOME` mengarah ke JDK 17/21.
4. **Target Rust Android & `cargo-ndk`**:
   ```bash
   rustup target add aarch64-linux-android
   rustup target add x86_64-linux-android
   cargo install cargo-ndk
   ```

### Konfigurasi File Lokal (Tidak Masuk Git)

Salin 2 template berikut di dalam folder `packaging/android/`:

1. **`packaging/android/local.properties`** *(opsional jika `ANDROID_HOME` & `ANDROID_NDK_HOME` sudah diset di sistem)* — salin dari `local.properties.example`:
   ```properties
   # Windows (escape : dan \ sesuai format Java .properties):
   sdk.dir=C\:\\Users\\NAMA_USER\\AppData\\Local\\Android\\Sdk
   ndk.version=27.0.12077973

   # macOS / Linux:
   # sdk.dir=/Users/NAMA_USER/Library/Android/sdk
   # ndk.version=27.0.12077973
   ```

2. **`packaging/android/keystore.properties`** *(wajib untuk build release)* — salin dari `keystore.properties.example`:
   ```properties
   storeFile=F:/port-android/release.jks
   storePassword=PASSWORD_KEYSTORE
   keyAlias=ALIAS_KEY
   keyPassword=PASSWORD_KEY
   ```
   > **Keamanan:** `local.properties`, `keystore.properties`, `*.jks`, dan `*.keystore` sudah terdaftar di `.gitignore` sehingga kredensial tidak pernah ter-commit ke Git.
   > Script juga otomatis mencari `keystore.properties` di `packaging/android/`, root repo, atau folder induk repo (atau berikan lewat `--keystore <path>`).
   > Untuk CI/CD tanpa file, Anda dapat mengatur environment variable: `REQKIT_ANDROID_KEYSTORE_PATH`, `REQKIT_ANDROID_KEYSTORE_PASSWORD`, `REQKIT_ANDROID_KEY_ALIAS`, dan `REQKIT_ANDROID_KEY_PASSWORD`.

   Jika belum memiliki keystore release, buat sekali dengan `keytool`:
   ```bash
   keytool -genkeypair -v -keystore release.jks -keyalg RSA -keysize 2048 -validity 10000 -alias reqkit-release
   ```

### Cara Build APK

**Di Windows (`CMD` / `PowerShell`):**
```bat
packaging\android\package-android.bat ^
  --abi universal ^
  --version 0.15.0 ^
  --version-code 19
```

**Di macOS / Linux / Git Bash:**
```bash
bash packaging/android/package-android.sh \
  --abi universal \
  --version 0.15.0 \
  --version-code 19
```

**Opsi yang didukung:**
- `--abi <universal|arm64-v8a|x86_64>` — default `universal` (ARM64 tablet + x86_64 emulator). Gunakan `--abi arm64-v8a` untuk ukuran APK lebih kecil khusus tablet fisik, atau `--abi x86_64` khusus emulator Intel/Windows.
- `--version <semver>` — override `versionName` (default otomatis membaca `Cargo.toml`).
- `--version-code <angka>` — override `versionCode` (default dari `platforms/android/build.gradle`).
- `--keystore <path>` — path kustom ke `keystore.properties`.
- `--debug` — build APK debug tanpa signing keystore (`ReqKit-android-tablet-<abi>-v<ver>-debug.apk`).
- `--skip-rust` — lewati `cargo-ndk` jika `libreqkit.so` sudah terbaru.
- `--no-pause` *(khusus Windows `.bat`)* — jangan pause di akhir eksekusi.

**Yang dilakukan script secara otomatis:**
1. Membaca `packaging/android/local.properties` dan `keystore.properties` (serta memprioritaskan `%JAVA_HOME%\bin`).
2. Membersihkan `platforms/android/src/main/jniLibs/` agar tidak ada `.so` sisa ABI lain, lalu mengompilasi `libreqkit.so` via `cargo-ndk` (API 26).
3. Menjalankan Gradle `assembleRelease` (atau `assembleDebug`) pada `platforms/android/`.
4. Memverifikasi tanda tangan APK release memakai `apksigner verify --verbose`.
5. Menyalin APK final ke `dist/` dan mencetak checksum **SHA-256**:
   - `--abi universal`: `dist/ReqKit-android-tablet-universal-v<ver>.apk`
   - `--abi arm64-v8a`: `dist/ReqKit-android-tablet-arm64-v<ver>.apk`
   - `--abi x86_64`: `dist/ReqKit-android-tablet-x86_64-v<ver>.apk`

**Instalasi ke Tablet / Emulator via `adb`:**
```bash
adb install -r dist/ReqKit-android-tablet-arm64-v0.15.0.apk
```

---

## 2. iPadOS / iOS (`arm64` — `.ipa` & `.xcarchive`)

Aplikasi iPad menggunakan `GLKView` (OpenGL ES 3) + `egui` dan mendukung orientasi penuh iPad (Portrait & Landscape).

### Prasyarat (Wajib di macOS)
1. **macOS** dengan **Xcode 15/16+** terinstal (buka Xcode minimal 1× untuk menyetujui lisensi dan memasang iOS Platform SDK).
2. **Target Rust iOS `arm64`**:
   ```bash
   rustup target add aarch64-apple-ios
   ```
3. **Akun Apple Developer** yang sudah login di **Xcode → Settings → Accounts** (wajib untuk signed `.ipa`). Pastikan UDID iPad target sudah terdaftar di portal Apple Developer untuk metode `release-testing` / `ad-hoc`.

### Cara Build di macOS

#### Opsi A: Build Signed `.ipa` (`release-testing` / `ad-hoc`)
```bash
bash packaging/ios/package-ios.sh \
  --version 0.15.0 \
  --build-number 19 \
  --bundle-id dev.vinrul.reqkit \
  --team-id YOUR_APPLE_TEAM_ID \
  --export-method release-testing
```

> **Catatan `--export-method`:**
> - `release-testing` *(default)* — nama standar Xcode 15.4+/16+ untuk distribusi Ad-Hoc ke daftar UDID iPad terdaftar.
> - `ad-hoc` — alias klasik untuk Xcode versi lebih lama (juga diterima oleh script).
> - `development` / `debugging` — instalasi langsung untuk pengembangan.
> - `app-store-connect` — paket untuk TestFlight / App Store.

**Output:** `dist/ReqKit-ipad-arm64-v0.15.0.ipa` (+ SHA-256).

#### Opsi B: Build Unsigned `.xcarchive` (Signing Manual di Xcode Organizer)
Jika `--team-id` tidak diisi, script akan membangun arsip unsigned:
```bash
bash packaging/ios/package-ios.sh \
  --version 0.15.0 \
  --build-number 19
```
**Output:** `dist/ReqKit-ipad-arm64-unsigned-v0.15.0.xcarchive.zip`.

Anda juga bisa membuka [platforms/ios/ReqKit.xcodeproj](../platforms/ios/ReqKit.xcodeproj) langsung di Xcode, pilih **Team** di *Signing & Capabilities*, lalu klik **Run (▶)** atau **Product → Archive**.

**Opsi berguna:**
- `--skip-rust` — lewati kompilasi `cargo rustc --target aarch64-apple-ios` bila `target/aarch64-apple-ios/release/libreqkit.a` sudah terbaru (mempercepat iterasi signing/export Xcode).

---

## Troubleshooting Cepat

| Platform | Masalah | Solusi |
| --- | --- | --- |
| **Android** | `cargo-ndk belum terpasang` | Jalankan `rustup target add aarch64-linux-android x86_64-linux-android` lalu `cargo install cargo-ndk`. |
| **Android** | Error kompilasi `aws-lc-sys` / CMake | Pastikan `Ninja` dan `CMake` ada di `PATH` dan `ANDROID_NDK_HOME` mengarah ke NDK r27. |
| **Android** | Error versi Java (`Unsupported class file major version`) | Atur `JAVA_HOME` ke JDK 17 atau JDK 21. |
| **Android** | `keystore.properties tidak ditemukan` / APK unsigned | Salin `packaging/android/keystore.properties.example` ke `packaging/android/keystore.properties` dan isi path `.jks` yang valid, atau jalankan dengan `--debug`. |
| **Android** | `INSTALL_FAILED_NO_MATCHING_ABIS` di Emulator | Gunakan `--abi x86_64` atau `--abi universal` (default). |
| **iPadOS** | Provisioning profile / signing error saat `xcodebuild` | Login Apple ID di **Xcode → Settings → Accounts**, pastikan `--team-id` benar dan UDID iPad sudah terdaftar, lalu ulangi dengan `--skip-rust`. |
| **iPadOS** | Xcode lama menolak `release-testing` | Ganti `--export-method ad-hoc` saat menjalankan `packaging/ios/package-ios.sh`. |
