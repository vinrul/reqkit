# ReqKit

**ReqKit** (`v0.15.0`) adalah aplikasi pengujian API (*HTTP, GraphQL, WebSocket, Collection Runner, Scripting*) berbasis Rust dan `egui` + OpenGL ES 3 yang dirancang khusus untuk **tablet Android** dan **iPad**.

ReqKit dibangun di atas sebagian crate inti dari [Rustman](https://github.com/rust-man-org/rustman) (MIT) dengan antarmuka sentuh native dan shell platform sendiri untuk Android dan iOS/iPadOS.

## Struktur Proyek

```text
reqkit/
├── Cargo.toml                  # Root Cargo workspace
├── assets/
│   ├── fonts/                  # Noto Sans & JetBrains Mono (+ LICENSE)
│   └── icons/                  # Logo ReqKit & skrip pembuat aset ikon
├── crates/
│   ├── reqkit-app/             # Kode aplikasi ReqKit (UI egui, engine, runner, JNI/C-FFI)
│   └── upstream/               # Crate upstream Rustman yang digunakan (MIT)
│       ├── rustman-core/
│       ├── rustman-formats/
│       ├── rustman-http/       # + patch mobile connect_with_client()
│       ├── rustman-script/
│       ├── rustman-store/
│       └── rustman-testkit/
├── platforms/
│   ├── android/                # Proyek Gradle Android (dev.vinrul.reqkit)
│   └── ios/                    # Proyek Xcode iPad (dev.vinrul.reqkit)
├── packaging/                  # Script & panduan packaging Android Tablet & iPadOS
│   ├── README.md
│   ├── android/                # package-android.bat/.sh + template local & keystore
│   └── ios/                    # package-ios.sh (--team-id, --export-method)
├── scripts/
│   └── build-android-release.bat
├── docs/changelog/             # Catatan rilis
├── LICENSE
└── NOTICE.md                   # Atribusi kode upstream Rustman & font
```

## Fitur Utama (v0.15.0)

- **HTTP & GraphQL Client**: GET/POST/PUT/PATCH/DELETE/HEAD/OPTIONS, JSON, teks, GraphQL (+ variabel), form URL-encoded & multipart file upload.
- **Autentikasi**: Bearer, Basic, API Key (header/query), Cookie, dan JWT HS256.
- **WebSocket**: Koneksi `ws://` / `wss://` dengan log pesan dan kirim teks interaktif.
- **gRPC Client (`grpc://` & `grpcs://`)**: Unary, Server Streaming, Client Streaming, dan Bidirectional Streaming (pure-Rust HTTP/2 + TLS), mendukung **Server Reflection (`v1`/`v1alpha`)**, impor file `.proto` / `.binpb` tanpa `protoc`, editor JSON dinamis + contoh payload otomatis, metadata, auth, dan trailers.
- **Collection Runner**: Eksekusi berurutan per koleksi/folder dengan iterasi, jeda, penyaringan gagal, dan ekspor laporan JSON/CSV.
- **Skrip Pra-request & Tes**: Skrip per request dan skrip global (opt-in) menggunakan `rustman-engine`.
- **Impor & Ekspor**: Postman v2, Rustman JSON, OpenAPI 3 / Swagger 2, Bruno, cURL, dan HTTPie.
- **Workspace Lokal**: Penyimpanan SQLite lokal, koleksi, folder bersarang, environment, riwayat, undo/redo, cari cepat (`Ctrl+K`/`Ctrl+P`), dan 6 pilihan tema.

## Pengembangan & Pengujian

### Menjalankan Unit Test & Lint

```bash
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
```

### Build Android (Debug)

Prasyarat: Rust target `aarch64-linux-android` & `x86_64-linux-android`, `cargo-ndk`, Android SDK & NDK r27, dan Ninja/CMake.

```bash
cargo ndk -P 26 -t arm64-v8a -t x86_64 -o platforms/android/src/main/jniLibs build -p reqkit-app --locked
platforms/android/gradlew -p platforms/android assembleDebug
```

### Packaging Release (Android Tablet & iPadOS)

Lihat panduan lengkap di [packaging/README.md](packaging/README.md).

**Android Tablet (Release APK bertanda tangan via `keystore.properties`):**

```bat
packaging\android\package-android.bat --abi universal --version 0.15.0 --version-code 19
```

**iPadOS (Signed `.ipa` via `--team-id` & `--export-method`):**

```bash
bash packaging/ios/package-ios.sh --version 0.15.0 --build-number 19 --team-id YOUR_TEAM_ID --export-method release-testing
```

## Lisensi & Atribusi

Dirilis di bawah lisensi **MIT** (lihat [LICENSE](LICENSE)). Rincian kode upstream Rustman dan lisensi font tercantum di [NOTICE.md](NOTICE.md).
