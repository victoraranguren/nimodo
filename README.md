<p align="center">
  <img src="assets/banners/nimodo-16x9-en.png" alt="nimodo — VS Code inside your terminal. Zero Vim modes." width="100%" />
</p>

<p align="center">
  <strong>VS Code inside your terminal, written in Rust. Zero Vim modes.</strong><br/>
  100% Free &amp; Open Source. VS Code color &amp; icon themes, multi-cursor, split panes, GitLens diffs, multi-session PTY terminal with aliases, incremental LSP, Bun linters, and built-in Blockchain Mode for Solana/Anchor &amp; Solidity.
</p>

<p align="center">
  <a href="https://nimodo.vercel.app">Website</a> ·
  <a href="#installation">Install</a> ·
  <a href="https://github.com/victoraranguren/nimodo/releases">Releases</a> ·
  <a href="#benchmarks">Benchmarks</a> ·
  <a href="#two-modes-standard-and-blockchain">Blockchain Mode</a> ·
  <a href="#keybindings">Keybindings</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

---

## Why nimodo?

Many engineers love the speed and look of terminal editors like Neovim (Telescope, Neo-tree, GitSigns, Lualine, Error Lens), without wanting to memorize modal Vim keybindings or get stuck in `:wq`.

**nimodo** delivers authentic VS Code ergonomics straight in your terminal in a single **6.5 MB** static Rust binary, completely free and open source (MIT / Apache-2.0):

- **100% Modeless Editing**: open a file and start typing immediately.
- **Native VS Code Editing & Layout**:
  - `Ctrl+S`, `Ctrl+C/X/V` (X11/Wayland + OSC 52), atomic grouped `Ctrl+Z/Y`, **Multi-Cursor (`Ctrl+D`, `Alt+Click`, `Esc`)**, **50/50 Split Editor Panes (`Ctrl+\`, `Alt+\`)**, and **Visual Word Wrap (`Alt+Z`)** with accurate mouse hit-testing.
  - **Resizable File Explorer Sidebar** (drag the right border `16..=64` cols or `Alt+Shift+←/→`, persisted in `~/.config/nimodo/config.json`).
  - **Independent Editor & Terminal Zoom** (`Ctrl+Scroll` or `Ctrl+=`/`Ctrl+-`/`Ctrl+0`) with live Alacritty/Kitty font IPC and automatic focus-aware profile switching.
- **Full VS Code & Antigravity Color & Icon Theme Compatibility**:
  - Loads UI `colors` and syntax `tokenColors` (with `"include"` inheritance) plus VS Code `contributes.iconThemes` (including authentic SVG accent color extraction for **Material Icon Theme**, **vscode-icons**, and **Symbols**).
  - Auto-discovers installed extensions from `~/.antigravity/extensions/` and `~/.vscode/extensions/`, ships with **One Dark Pro** & **One Dark Pro Darker** syntax palettes, and downloads new `.vsix` packs live from Open VSX (`Ctrl+Shift+X`) with live-preview pickers.
- **Built-in JSX / TSX Highlight (`nimodo.jsx-highlight` Core Extension)**:
  - Native, zero-dependency syntax highlighting enabled by default for **JSX, TSX, TypeScript, and modern JavaScript/React** (`.jsx`, `.tsx`, `.ts`, `.mts`, `.cts`, `.js`, `.mjs`, `.cjs`) with authentic Antigravity / VS Code TextMate scopes (`entity.name.tag`, `support.class.component`, `entity.other.attribute-name`, `punctuation.section.embedded`, template interpolations, TS generics, fragments, and nested expressions).
- **Native Incremental LSP + Bun-Accelerated Linters**:
  - Built-in JSON-RPC LSP client (`rust-analyzer`, `vtsls`/`typescript-language-server`, `gopls`, `solidity-language-server`, `pyright`) with incremental `didChange`, 80 ms debounce, UTF-16 column mapping, **Autocomplete (`Ctrl+Space / Alt+/`)**, **Go to Definition (`F12` / `Ctrl+Click`)**, and **Hover (`F3` / `Alt+H`)**.
  - Background linters for **TypeScript/JS/Next.js via Bun** (`oxlint`, `biome`, `tsc --noEmit`, `eslint`, `bun build`), **Rust** (`cargo check` / `clippy`), **Go** (`golangci-lint` / `go vet`), **Solidity** (`forge build`), and **JSON**, surfaced inline via Error Lens and `PROBLEMS` (`Ctrl+Shift+M`).
- **GitLens Blame & Unified Diff Viewer**:
  - Inline commit blame on the active line, Source Control panel (`Ctrl+Shift+G`), Unified Diff viewer (`Alt+D`), and live per-line git gutter markers.
- **VS Code Multi-Session PTY Terminal (`Ctrl+\`` / `Ctrl+J`)**:
  - Multiple independent `portable-pty` + `vt100` shells with clickable `[ + New ]` (`Alt+N`), inline `[ ✎ Alias ]` renaming (`F2`), right-side session switcher (`Alt+↑/↓`), 500-line interactive scrollback (`Shift+PgUp/PgDn/End` or mouse wheel), and smart mouse text selection (drag, double-click to select complete wrapped hashes, triple-click line, `Ctrl+C` / right-click / `[ ⎘ Copy ]` to copy, `Ctrl+V` / right-click to paste).
- **Built-in Media Viewer (`nimodo.media-viewer` Core Extension)**:
  - Open **Images** (`PNG`, `JPG`, `WebP`, `BMP`, `ICO`), **SVGs** (vector raster preview via `rsvg-convert`/`magick` + instant `E`/`Alt+V` toggle to edit XML source with auto-reload on save), **Animated GIFs**, and **Videos** (`MP4`, `WebM`, `MKV`, `MOV`, `AVI` via `ffmpeg`/`ffprobe`) directly inside an editor tab using a TrueColor half-block (`▀`) canvas with zoom (`+`/`-`/`0`), pan, alpha checkerboard (`G`), and interactive playback timeline (`Space`, `←`/`→`).
- **Async Cancelable Grep & Fuzzy Finder**:
  - `Ctrl+P` fuzzy finder with live syntax preview and `Ctrl+Shift+F` background cancelable workspace search with `Alt+R` regex toggle.

---

## Two Modes: Standard and Blockchain

Everything is unlocked and 100% open source. Switch live anytime with **`Alt+B`**, click the status bar mode pill (`STD` / `WEB3`), or launch with `nimodo --web3 .`.

| Capability | Standard Mode (`STD`) | Blockchain Mode (`WEB3`) |
|---|---|---|
| Full VS Code TUI Editor, Multi-Cursor, Split Panes, GitLens, Multi-Terminal | Yes | Yes |
| Open VSX Marketplace + VS Code Color & Icon Themes | Yes | Yes |
| Incremental LSP + Multi-language Linters (Bun/TS/Next.js, Rust, Go, Forge, JSON) | Yes | Yes |
| Native Solidity 0.8.x Syntax Highlighting | Yes | Yes |
| Comment & Test-Aware Solana/Anchor Security Shield (`SOL-001`..`SOL-007`) | Off | Active |
| Comment-Aware Solidity/EVM Security Shield (`EVM-001`..`EVM-007`) | Off | Active |
| Inline Anchor `#[account]` Byte Size & Solana Rent Lens | Off | Active |
| Inline Solidity Storage Slot Packing & Gas Optimization Lens | Off | Active |
| Web3 Security & Layout Inspector (`Ctrl+Shift+B`) | On demand | Active |
| Headless Pre-Audit Export & CI Gate (`nimodo audit --ci`) | Yes | Yes |

---

## Benchmarks

Measured with the built-in release stress suite (`cargo test --release bench_nimodo_stress -- --ignored --nocapture`) on an AMD Ryzen 5 8600G (Linux):

| Workload | Result | Memory |
|---|---|---|
| Cold boot | **105.41 ms** | 20.14 MB RSS |
| 250 open tabs simultaneously (109,000 lines) | **494.00 ms** | 26.46 MB RSS |
| 50-file batch edit (10,118 replacements) | **55.81 ms** | 31.20 MB RSS |
| 10,000-line Solidity Replace All (4,000 matches) | **15.98 ms** (atomic Undo: **7.00 ms**) | 33.40 MB RSS |
| 10,000 sequential rope edits | **25.67 ms** (389k ops/sec) | 34.10 MB RSS |
| 200 viewport scroll frames | **0.44 ms/frame** (2,267 FPS) | 34.50 MB RSS |
| Fuzzy search across 10,000 paths | **2.70 ms** | 35.00 MB RSS |
| Web3 security audit across 251 Rust & Solidity files | **16.73 ms** | 35.80 MB RSS |
| Full stress suite peak memory (`VmHWM`) | **6.5 MB** static binary | **36.15 MB** peak |

---

## Installation

### Quick Install (Linux x86_64, no Rust required)

```bash
curl -fsSL https://raw.githubusercontent.com/victoraranguren/nimodo/main/install.sh | sh
```

### Via Cargo (Linux / macOS, requires Rust 1.85+)

```bash
cargo install --git https://github.com/victoraranguren/nimodo
```

Or build from source:

```bash
git clone https://github.com/victoraranguren/nimodo.git
cd nimodo
cargo install --path .
```

### Usage

```bash
# Open current workspace
nimodo .

# Launch directly in Blockchain Mode (Solana/Anchor + Solidity shield)
nimodo --web3 .

# Choose a built-in theme or icon set
nimodo src/main.rs --theme one-dark
nimodo --icons unicode .

# Run a headless smart contract security pre-audit report
nimodo audit .
nimodo audit . --format json
nimodo audit . --ci
```

---

## Keybindings

| Shortcut | Action |
|---|---|
| `Ctrl+P` | Quick Open File (fuzzy + live syntax preview) |
| `Ctrl+Shift+P` / `F1` | Command Palette, Color Themes & VS Code Icon Themes |
| `Ctrl+Shift+F` (`Alt+R`) | Async Cancelable Workspace Search (`Alt+R` toggles Regex) |
| `Ctrl+D` / `Alt+Click` | Multi-Cursor: add next occurrence or cursor at click (`Esc` resets) |
| `Ctrl+\` / `Alt+\` | Toggle 50/50 Split Editor Pane / Switch Active Pane |
| `Alt+Z` | Toggle Visual Word Wrap |
| `Ctrl+Z` / `Ctrl+Y` | Atomic Grouped Undo / Redo |
| `Ctrl+Space / Alt+/` | LSP Autocomplete (also auto-triggers on `.` and `::`) |
| `F12` / `Ctrl+Click` | LSP Go to Definition |
| `F3` / `Alt+H` | LSP Hover Documentation |
| `Mouse Back / Forward` (`Alt+,` / `Alt+.` / `Alt+Backspace`) | Navigate Back / Forward in History (also closes modals on Back) |
| `Ctrl+Shift+G` / `Alt+D` | Open Git Source Control / Unified Diff Viewer |
| `Ctrl+Shift+X` | Open VSX Marketplace (Color Themes, Icon Themes, Bun Linters) |
| `Ctrl+Shift+M` / `F6` | Toggle `PROBLEMS` Panel / Run Linters Manually |
| `Alt+B` / `Ctrl+Shift+B` | Toggle Blockchain Mode / Open Web3 Security & Rent/Slot Inspector |
| `Ctrl+B` / `Alt+Shift+←/→` | Toggle Explorer Sidebar / Resize Sidebar Width (or drag border) |
| `Ctrl+Shift+T` | Toggle Tasks & Focus Sidebar (local per-project checklist, strikethrough, attach git commits) |
| `Alt+Shift+F` | Format Document (Biome / Prettier / `rustfmt`) |
| `Ctrl+Scroll` / `Ctrl+=`/`-`/`0` | Independent Editor & Terminal Zoom (live Alacritty & Kitty IPC) |
| `Ctrl+\`` / `Ctrl+J` | Toggle Integrated Multi-Session Terminal (`Esc` clears selection / returns to editor) |
| `Alt+N` / `F2` / `Alt+↑↓` | New Terminal / Rename Alias Inline / Switch Session (in Terminal) |
| `Drag` / `Double-Click` / `Ctrl+C` | Select text or wrapped hashes in Terminal & copy (`Right-click` copies/pastes) |
| `Shift+PgUp` / `PgDn` / `End` | Browse 500-Line Terminal Scrollback / Snap to Live |
| `Space` / `←` `→` / `+/-` / `0` / `G` | Media Viewer: Play/Pause GIF & Video, Step Frame, Zoom/Fit, Alpha Grid |
| `E` / `Alt+V` (on `.svg`) | Toggle SVG Visual Preview ↔ XML Source Editor (auto-reloads on save) |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / Save All |
| `Ctrl+N` / `Ctrl+W` | New File / Close Tab |
| `Alt+Left` / `Alt+Right` | Previous / Next Tab |
| `Ctrl+F` / `Ctrl+H` / `Ctrl+G` | Find / Replace / Go to Line |
| `Ctrl+/` | Toggle Line/Block Comment |
| `Alt+Up` / `Alt+Down` / `Shift+Alt+Down` | Move Line Up/Down / Duplicate Line Down |
| `Alt+T` / `F2` | Open Color Theme Picker (live preview) / Shortcuts Help |
| `Ctrl+Q` / `Alt+F4` | Quit (or click `[× Quit]` / `⏻`) |

---

## Architecture

`nimodo` follows **Screaming Architecture** (`src/core`, `src/features`, `src/shared`). See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Dual-licensed under either of [MIT License](LICENSE-MIT) or [Apache License 2.0](LICENSE-APACHE), at your option.
