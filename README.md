# NioLens

Lightweight standalone desktop screen-to-AI overlay for **Nio** — 100% local & offline by default, with optional CLI Agent Bridges (`nio`, `agy`, `claude`, `codex`, `opencode`, `kilo`, `gemini`).

- **Shell:** Tauri v2 + Vue 3 + TypeScript + Shadcn-Vue (`Google Sans Code` + Heroicons)
- **Backends:** `Mink S` (`~280 MB` + LoRAs), `Mink` (`~1.32 GB` + LoRAs), and installed CLI Agent Bridges (with AGY model picker)
- **Features:** System tray + global hotkey (`Ctrl+Shift+L`), freeze-frame drag overlay, local OCR, Result Popup, **Continue in Chat** with SQLite history, and Push-to-Talk voice input (`Ctrl+Space`)
- **Platforms:** Windows, macOS, Linux

## Installation

```bash
# macOS & Linux
curl -fsSL https://raw.githubusercontent.com/nio-labs/nio-lens/main/install.sh | bash

# Windows (PowerShell)
irm https://raw.githubusercontent.com/nio-labs/nio-lens/main/install.ps1 | iex

# Or via npx
npx @nio-labs/nio-lens
```

## Development

```bash
npm install
npm run tauri dev
```

## Tests & Checks

```bash
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```
