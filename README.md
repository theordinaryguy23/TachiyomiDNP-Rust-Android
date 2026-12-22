# TachiyomiDNP Rust Android

Separate native **Rust** Android port of [TachiyomiDNP](https://github.com/theordinaryguy23/TachiyomiDNP), built with **eframe / egui** (`glow` OpenGL ES backend + `NativeActivity`), **wasmi** (pure-Rust Aidoku `.aix` WASM runtime), **scraper** (HTML5/CSS selectors), **reqwest** (`rustls` + embedded Mozilla root CAs), and bundled **SQLite** (`rusqlite`).

## Features
- **Aidoku Community Sources (Default, Indonesia-Friendly)** — Uses [`Aidoku-Community/sources`](https://github.com/Aidoku-Community/sources) (`https://aidoku-community.github.io/sources/index.min.json`) instead of MangaDex (blocked in Indonesia). Includes a built-in `.aix` installer and pure-Rust `wasmi` runtime supporting Indonesian (`id.*` such as Komiku.com, Komiktap, Manhwalist, Mangasusu, Kanzenin, Natsu) and English sources.
- **Adaptive Mobile & Tablet UI** — Bottom navigation bar with touch-friendly targets on phones (`width < 720dp`), sidebar navigation on tablets/landscape.
- **Library & Categories** — Add/remove favorites, create/delete custom categories, assign manga to categories, live search filter, persisted in local SQLite (`internal_data_path()/library.db`).
- **Touch-Friendly Online Reader** — Single-page mode (left/right tap zones, slider, adjacent page preloading) and continuous Vertical Scroll mode (default), keyboard support, `Referer` image headers, and auto-saved reading progress.
- **Reading History** — Chronological recently read chapters with progress badges and clear history.
- **Optional Suwayomi / Companion Server Bridge** — Connect a local or remote Suwayomi-Server in **Settings** to also browse Android Tachiyomi/Keiyoushi `.apk` extension sources over HTTP.
- **Diagnostics** — Writes startup and panic logs to `logcat` (tag `TachiyomiDNPRust`) and `<internal_data_path>/logs/startup.log`.

## Development

Run unit tests and phone-sized preview on host Linux/macOS/Windows:
```bash
cargo test --lib
cargo run --bin tachiyomidnp-rust-preview
```

Build the Android APK (`arm64-v8a`):
```bash
rustup target add aarch64-linux-android
cargo install cargo-apk
cargo apk build --release --lib
```

GitHub Actions (`.github/workflows/android-apk.yml`) automatically runs host unit tests, builds the `arm64-v8a` APK, and uploads it as an artifact.
