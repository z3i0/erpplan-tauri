# Madar Desktop (Tauri v2)

Desktop application built with **Tauri v2** for [https://erpplan.xyz/home](https://erpplan.xyz/home), supporting **Windows** and **Linux**.

## Local Development

```bash
cd src-tauri
cargo run
```

Or using the Tauri CLI (if installed):

```bash
cargo tauri dev
```

## Build for Current OS

```bash
cd src-tauri
cargo build --release
```

To generate platform installers (`.deb`, `.rpm`, `.AppImage`, `.msi`, `.exe`):

```bash
cargo install tauri-cli --version "^2"
cargo tauri build
```

## Automated Releases (Windows & Linux)

The GitHub Actions workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) automatically builds desktop installers for:

- **Windows** (`.msi` and `.exe`)
- **Linux** (`.deb`, `.rpm`, `.AppImage`)

Push a version tag such as `v1.0.0` (or trigger **Build Madar (Windows & Linux)** manually from the **Actions** tab) to create a draft release with all installers attached.
