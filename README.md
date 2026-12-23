<p align="center">
  <img src="assets/logo-wordmark.svg" alt="vcode logo" width="440" />
</p>

<p align="center">
  <strong>VS Code workflow inside your terminal, written in Rust.</strong><br/>
  100% Free &amp; Open Source. Zero Vim modes. Full VS Code themes, Open VSX extensions, Bun-accelerated linters, and built-in Blockchain Mode for Solana/Anchor &amp; Solidity.
</p>

<p align="center">
  <a href="#installation">Install</a> ·
  <a href="#two-modes-standard-and-blockchain">Blockchain Mode</a> ·
  <a href="#keybindings">Keybindings</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

---

## Why vcode?

Many engineers love the speed and look of terminal editors like Neovim (Telescope, Neo-tree, GitSigns, Lualine, Error Lens), without wanting to memorize modal Vim keybindings.

**vcode** delivers authentic VS Code ergonomics straight in your terminal, completely free and open source (MIT / Apache-2.0):

- **100% Modeless Editing**: open a file and start typing immediately.
- **Native VS Code Shortcuts & Mouse**: `Ctrl+S`, `Ctrl+C/X/V` (X11/Wayland + OSC 52), `Ctrl+Z/Y`, `Ctrl+P`, `Ctrl+Shift+P`, `Ctrl+Shift+F`, `Ctrl+B`, `Ctrl+F/H`, `Ctrl+/`, `Alt+Up/Down`, free mouse-wheel scrolling with vertical scrollbar, drag-to-select, double/triple-click, middle-click close tabs, and always-visible `[× Quit]` / `⏻` controls.
- **Full VS Code Theme Compatibility**: loads both UI `colors` and syntax `tokenColors` (including `"include"` inheritance) from Open VSX (`Ctrl+Shift+X`) and auto-discovers themes installed in `~/.vscode/extensions/`.
- **Native LSP Client (`rust-analyzer`, `vtsls`/`typescript-language-server`, `gopls`, `solidity-language-server`, `pyright`)**:
  - Live **Autocomplete (`Ctrl+Space` + auto-trigger on `.` / `::`)** with kind badges, type signatures, and buffer fallback.
  - **Go to Definition (`F12` or `Ctrl+Click`)** + **Jump Back (`Alt+Backspace` / `Ctrl+-`)**.
  - **Hover Documentation (`F3` / `Alt+H`)** and real-time `publishDiagnostics` merged straight into Error Lens and `PROBLEMS`.
- **Fast Background Linters + Error Lens + Problems Panel (`Ctrl+Shift+M`)**:
  - **TypeScript / JS / React / Next.js**: powered by **Bun** (`oxlint`, `biome`, `tsc --noEmit`, `eslint`, and instant `bun build` syntax checking).
  - **Rust**: `cargo check` and `cargo clippy --message-format=json`.
  - **Go**: `golangci-lint` and `go vet`.
  - **Solidity**: Foundry `forge build --format-json`.
  - **JSON**: instant in-process validation.
- **Integrated PTY Terminal (`Ctrl+\`` / `Ctrl+J`)**: real interactive `$SHELL` in the bottom dock (`portable-pty` + `vt100`).

---

## Two Modes: Standard and Blockchain

Everything is unlocked and 100% open source. Switch live anytime with **`Alt+B`**, click the status bar mode indicator (`STD` / `WEB3`), or launch with `vcode --web3 .`.

| Capability | Standard Mode (`STD`) | Blockchain Mode (`WEB3`) |
|---|---|---|
| Full VS Code TUI Editor, Tabs, Explorer, Terminal, GitSigns | Yes | Yes |
| Open VSX Marketplace + VS Code `colors` & `tokenColors` Themes | Yes | Yes |
| Multi-language Linters (Bun/TS/JS/Next.js, Rust, Go, JSON) | Yes | Yes |
| Live Solana/Anchor Security Shield (`SOL-001`..`SOL-007`) | Off | Active |
| Live Solidity/EVM Security Shield (`EVM-001`..`EVM-007`) | Off | Active |
| Inline Anchor `#[account]` Byte Size & Solana Rent Lens | Off | Active |
| Inline Solidity Storage Slot Packing & Gas Optimization Lens | Off | Active |
| Web3 Security & Layout Inspector (`Ctrl+Shift+B`) | On demand | Active |
| Headless Pre-Audit Export & CI Gate (`vcode audit --ci`) | Yes | Yes |

---

## Installation

Requires Rust 1.85+ (Rust 2024 edition).

```bash
cargo install --git https://github.com/victoraranguren/vcode
```

Or build from source:

```bash
git clone https://github.com/victoraranguren/vcode.git
cd vcode
cargo install --path .
```

### Usage

```bash
# Open current workspace
vcode .

# Launch directly in Blockchain Mode (Solana/Anchor + Solidity shield)
vcode --web3 .

# Choose a built-in theme or icon set
vcode src/main.rs --theme dark-plus
vcode --icons unicode .

# Run a headless smart contract security pre-audit report
vcode audit .
vcode audit . --format json
vcode audit . --ci
```

---

## Keybindings

| Shortcut | Action |
|---|---|
| `Ctrl+P` | Quick Open File (fuzzy + live syntax preview) |
| `Ctrl+Shift+P` / `F1` | Command Palette (commands, built-in & VS Code/Open VSX themes) |
| `Ctrl+Space` | LSP Autocomplete (also auto-triggers on `.` and `::`) |
| `F12` / `Ctrl+Click` | LSP Go to Definition |
| `F3` / `Alt+H` | LSP Hover Documentation |
| `Alt+Backspace` / `Ctrl+-` | Jump Back to Previous Location |
| `Ctrl+Shift+X` | Open VSX Extensions Marketplace & Bun LSP/Linter Installer |
| `Ctrl+Shift+M` | Toggle `PROBLEMS` Diagnostics Panel |
| `Alt+B` | Toggle Standard / Blockchain Mode |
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

`vcode` follows **Screaming Architecture** (`src/core`, `src/features`, `src/shared`). See [CONTRIBUTING.md](CONTRIBUTING.md).

**Open Source Roadmap:**
- Vertical editor splits & multi-cursor editing
- Interactive PDA / ABI decoder & on-chain account diff viewer (Foundry & Solana/Surfpool)
- Code actions (`Ctrl+.`) & rename symbol (`F2`) via LSP

---

## License

Dual-licensed under either of [MIT License](LICENSE-MIT) or [Apache License 2.0](LICENSE-APACHE), at your option.
