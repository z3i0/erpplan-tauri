# Erp Plan Desktop (Tauri v2)

تطبيق سطح مكتب مبني بـ **Tauri v2** لموقع [https://erpplan.xyz/home](https://erpplan.xyz/home) يعمل على **Windows** و **macOS** و **Linux**.

## التشغيل محلياً (Development)

```bash
cd src-tauri
cargo run
```

أو باستخدام Tauri CLI (لو مثبّت):

```bash
cargo tauri dev
```

## البناء لنظامك الحالي

```bash
cd src-tauri
cargo build --release
```

ولإنشاء حزم التثبيت (`.deb`, `.AppImage`, `.msi`, `.exe`, `.dmg`):

```bash
cargo install tauri-cli --version "^2"
cargo tauri build
```

## البناء لكل أنظمة التشغيل (Windows / macOS / Linux)

تم تضمين ملف [`.github/workflows/release.yml`](.github/workflows/release.yml) الذي يبني التطبيق تلقائياً على GitHub Actions لكل من:
- **Windows** (`.msi` و `.exe`)
- **macOS** (Apple Silicon `aarch64` و Intel `x86_64` بصيغة `.dmg`)
- **Linux** (`.deb`, `.rpm`, `.AppImage`)

ارفع المشروع إلى GitHub ثم شغّل الـ Workflow من تبويب **Actions** أو اعمل push لـ tag مثل `v1.0.0`.
