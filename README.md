# vcode

> **VS Code workflow inside your terminal, written in Rust.**  
> Neovim speed and exotic aesthetics — **zero Vim modes**, full **VS Code theme compatibility (`colors` + `tokenColors`)**, **Open VSX extensions**, **Bun-accelerated linters**, and a built-in **Blockchain Mode** for **Solana/Anchor & Solidity** builders.

[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Rust](https://img.shields.io/badge/rust-2024%20edition-orange.svg)](https://www.rust-lang.org/)

---

## Why vcode?

Many developers love the look, speed, and keyboard flow of modern Neovim setups (Telescope, Neo-tree, GitSigns, Lualine, Error Lens), **without** wanting to learn modal Vim bindings (`:wq`, `diw`, `Esc`).

**vcode** brings authentic VS Code ergonomics straight into your terminal:
- **100% Modeless**: open a file and start typing immediately.
- **Full VS Code Shortcuts & Mouse**: `Ctrl+S`, `Ctrl+C/X/V` (X11/Wayland + OSC 52), `Ctrl+Z/Y`, `Ctrl+P`, `Ctrl+Shift+P`, `Ctrl+Shift+F`, `Ctrl+B`, `Ctrl+F/H`, `Ctrl+/`, `Alt+Up/Down`, drag-to-select, double/triple-click, middle-click close tabs, and always-visible `[× Quit]` / `⏻` exit controls.
- **100% VS Code Theme Compatibility**: loads both UI `colors` **and** syntax `tokenColors` (including `"include"` inheritance) from any theme installed via **Open VSX (`Ctrl+Shift+X`)** *or* automatically discovered from your existing `~/.vscode/extensions/`.
- **Blazing-Fast Background Linters**: runs in background threads with inline **Error Lens** + bottom **`PROBLEMS` (`Ctrl+Shift+M`)** panel:
  - **TypeScript / JS / React / Next.js**: powered by **Bun** (`oxlint`, `biome`, `tsc --noEmit`, `eslint`, and instant `bun build` syntax check).
  - **Rust**: `cargo check` / `cargo clippy --message-format=json`.
  - **Go**: `golangci-lint` / `go vet`.
  - **Solidity**: Foundry `forge build --format-json`.
  - **JSON**: instant in-process validation.
- **Integrated PTY Terminal (`Ctrl+\`` / `Ctrl+J`)**: real interactive `$SHELL` docked in the bottom panel (`portable-pty` + `vt100`).

---

## Two Modes: Standard & Blockchain (`--web3`)

Switch live anytime with **`Alt+B`**, clicking the status bar pill (`STD` ↔ `WEB3`), or from the Command Palette.

| Capability | Standard Mode (`STD`) | Blockchain Mode (`WEB3`) |
|---|---|---|
| Full VS Code TUI Editor, Tabs, Explorer, Terminal, GitSigns | Yes | Yes |
| Open VSX Marketplace + VS Code `colors` & `tokenColors` Themes | Yes | Yes |
| Multi-language Linters (Bun/TS/JS/Next.js, Rust, Go, JSON) | Yes | Yes |
| **Live Solana/Anchor Security Shield (`SOL-001`..`SOL-007`)** | — | Yes |
| **Live Solidity/EVM Security Shield (`EVM-001`..`EVM-007`)** | — | Yes |
| **Inline Anchor `#[account]` Byte Size & Solana Rent Lens** | — | Yes |
| **Inline Solidity Storage Slot Packing & Gas Optimization Lens** | — | Yes |
| **Web3 Security & Layout Inspector (`Ctrl+Shift+B`)** | — | Yes |
| **CLI Pre-Audit Export & CI Gate (`vcode audit --ci`)** | — | Yes |

---

## Installation

Requires Rust 1.85+ (Rust 2024 edition).

```bash
git clone https://github.com/<your-username>/vcode.git
cd vcode
cargo install --path .
```

### Usage

```bash
# Open current workspace in Standard Mode (or last saved mode)
vcode .

# Launch directly in Blockchain Mode (Solana/Anchor + Solidity shield)
vcode --web3 .

# Open a specific file with a built-in theme or Unicode/ASCII icons
vcode src/main.rs --theme dark-plus
vcode --icons unicode .

# Run a headless Blockchain pre-audit report (great for CI pipelines)
vcode audit .
vcode audit . --format json
vcode audit . --ci   # exits non-zero if Critical or High findings exist
```

---

## Keybindings (100% VS Code)

| Shortcut | Action |
|---|---|
| `Ctrl+P` | Quick Open File (fuzzy + live syntax preview) |
| `Ctrl+Shift+P` / `F1` | Command Palette (commands, built-in & VS Code/Open VSX themes) |
| `Ctrl+Shift+X` | Open VSX Extensions Marketplace & Bun Linter Installer |
| `Ctrl+Shift+M` | Toggle `PROBLEMS` Diagnostics Panel |
| `Alt+B` | Toggle **Standard** ↔ **Blockchain** Mode |
| `Ctrl+Shift+B` | Open Blockchain Security, Rent & Storage Slot Inspector |
| `F6` | Run Linters Now |
| `Ctrl+Shift+F` | Search Across Workspace (Grep + live preview) |
| `Ctrl+F` / `Ctrl+H` | Find / Replace in Current File |
| `Ctrl+G` | Go to Line |
| `Ctrl+B` | Toggle Explorer Sidebar |
| `Ctrl+\`` / `Ctrl+J` | Toggle Integrated Terminal (`Esc` returns to editor) |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / Save All |
| `Ctrl+N` / `Ctrl+W` | New File / Close Tab |
| `Alt+Left` / `Alt+Right` | Previous / Next Tab |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / Cut / Paste (system clipboard + OSC 52) |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo |
| `Ctrl+/` | Toggle Line/Block Comment |
| `Alt+Up` / `Alt+Down` | Move Line Up / Down |
| `Shift+Alt+Down` | Duplicate Line Down |
| `Ctrl+Shift+K` | Delete Current Line |
| `Alt+T` | Cycle Color Theme |
| `F2` | Open Shortcuts Reference |
| `Ctrl+Q` / `Alt+F4` | Quit (or click `[× Quit]` / `⏻`) |

---

## Architecture & Roadmap

`vcode` follows **Screaming Architecture** (`src/core`, `src/features`, `src/shared`). See [CONTRIBUTING.md](CONTRIBUTING.md) for details.

**Upcoming milestones:**
- [ ] Native LSP client (`rust-analyzer`, `vtsls`, `gopls`, `solidity-language-server`) for autocomplete, hover docs & go-to-definition
- [ ] Vertical editor splits & multi-cursor editing
- [ ] Interactive PDA / ABI decoder & on-chain account diff viewer (Foundry & Solana/Surfpool)

---

## License

Dual-licensed under either of:
- [MIT License](LICENSE-MIT)
- [Apache License, Version 2.0](LICENSE-APACHE)

at your option.
