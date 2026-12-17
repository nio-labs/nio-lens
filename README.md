# NioLens

<p align="center">
  <strong>Lightweight Standalone Desktop Screen-to-AI Overlay</strong><br>
  Built with Rust + Vue 3 + Tauri v2 + Shadcn-Vue · Local-First &amp; Offline-Ready
</p>

<p align="center">
  <a href="https://nio-labs.github.io/nio-lens/"><img src="https://img.shields.io/badge/Docs-GitHub%20Pages-10b981?style=flat-square" alt="GitHub Pages"></a>
  <a href="https://github.com/nio-labs/nio-lens/actions/workflows/ci.yml"><img src="https://github.com/nio-labs/nio-lens/actions/workflows/ci.yml/badge.svg" alt="CI Status"></a>
  <a href="https://github.com/nio-labs/nio-lens/releases/latest"><img src="https://img.shields.io/github/v/release/nio-labs/nio-lens?style=flat-square" alt="Latest Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue.svg?style=flat-square" alt="License: MIT"></a>
</p>

---

## Screenshots

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/workspace.png" alt="NioLens Workspace and Watch Mode" />
      <br /><sub><b>Workspace &amp; Watch Mode</b> — Collapsible sidebar, live watcher, and Markdown code blocks</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/overlay.png" alt="NioLens Freeze-Frame Overlay" />
      <br /><sub><b>Freeze-Frame Overlay</b> — Drag-select, OCR, Watch, and AGY / Mink streaming popup</sub>
    </td>
  </tr>
</table>

---

## Features

- **Hotkey → Freeze-Frame Overlay (`Ctrl+Shift+L`):** Captures the monitor under your cursor immediately so hover menus and tooltips stay frozen while you drag-select.
- **Diff-Aware Watch Mode + Auto-Pin:** Select any terminal, test runner, or log region and click **Watch** — polls pixels locally every 2s, filters whitespace flicker, diagnoses only newly changed lines, and optionally auto-pins alerts to a floating card.
- **Local Models (`Mink S` & `Mink`):** Auto-downloads `Mink S` (`~280 MB` + LoRAs) or `Mink` (`~1.32 GB` + LoRAs) into `~/.nioxs/models`, with managed `nioxs` auto-spawn and idle-unload.
- **CLI Agent Bridges with Vision:** Auto-detects `nio`, `agy` (with model picker), `claude`, `codex`, `opencode`, `kilo`, and `gemini`, passing native image flags (`-i`/`-f`) on initial captures and follow-up chats.
- **Floating Pin Card & Custom Presets:** Float any capture or chat answer in an always-on-top draggable Pin Card, and customize your overlay quick-action presets in Settings.
- **Cross-OS Capture & Updates:** Guided Screen Recording / Wayland diagnostics, in-app GitHub Release update check, **Copy OCR**, **Copy Image**, native **Save As**, and Push-to-Talk voice (`Ctrl+Space`).

---

## Supported Platforms

| OS | Installers | One-Line Install |
|---|---|---|
| **macOS** (Apple Silicon) | `.dmg`, `.app.tar.gz` | `curl -fsSL https://raw.githubusercontent.com/nio-labs/nio-lens/main/install.sh \| bash` |
| **Linux** (`x86_64`) | `.deb`, `.AppImage`, `.rpm` | `curl -fsSL https://raw.githubusercontent.com/nio-labs/nio-lens/main/install.sh \| bash` |
| **Windows** (`x86_64`) | `.msi`, `.exe` | `irm https://raw.githubusercontent.com/nio-labs/nio-lens/main/install.ps1 \| iex` |

Or launch via `npx`:

```bash
npx @nio-labs/nio-lens
```

---

## Development

```bash
npm install
npm run tauri dev
```

## Tests & Checks

```bash
npm test
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```
