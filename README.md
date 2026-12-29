<p align="center">
  <img src="assets/banners/nimodo-16x9-en.png" alt="nimodo — VS Code inside your terminal. Zero Vim modes." width="100%" />
</p>

<p align="center">
  <strong>VS Code inside your terminal, written in Rust. Zero Vim modes.</strong><br/>
  100% Free &amp; Open Source. VS Code color &amp; icon themes, multi-cursor, split panes, horizontal scrolling, Markdown Tasks &amp; Focus with priorities, React Native / Expo toolkit, GitLens diffs, multi-session PTY terminal, incremental LSP, Kitty HD media viewer, and built-in Blockchain Mode for Solana/Anchor &amp; Solidity.
</p>

<p align="center">
  <a href="https://nimodo.vercel.app">Website</a> ·
  <a href="#real-terminal-captures">Screenshots</a> ·
  <a href="#installation">Install</a> ·
  <a href="https://github.com/victoraranguren/nimodo/releases">Releases</a> ·
  <a href="#benchmarks">Benchmarks</a> ·
  <a href="#two-modes-standard-and-blockchain">Blockchain Mode</a> ·
  <a href="#keybindings">Keybindings</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

---

## Real Terminal Captures

All captures are generated directly from the live `nimodo` binary running inside a PTY with **One Dark Pro** and **Material Icon Theme**:

### React Native / Expo TSX (`autovia`)
Built-in JSX/TSX highlighting, full folder tree with nested Git `U` status badges, inline GitLens blame, `tsc: 0 issues ✓`, and live TypeScript LSP.

<p align="center">
  <img src="assets/captures/nimodo-autovia-tsx.webp" alt="nimodo editing React Native Expo TSX in autovia with Material Icon Theme and GitLens inline blame" width="100%" />
</p>

### Solidity Hello World in Blockchain Mode (`hello_foundry`)
Native Solidity 0.8.x syntax highlighting, inline Storage Slot lens, 4-byte function selectors, low-severity floating pragma hint, and `forge + web3-shield: 0 issues ✓`.

<p align="center">
  <img src="assets/captures/nimodo-solidity-hello.webp" alt="nimodo in WEB3 mode editing Counter.sol Hello World with inline storage slots and 4-byte selectors" width="100%" />
</p>

### Focus & Tasks Sidebar (Markdown + Priorities)
Local per-project task board with live Markdown rendering (headings, checklists, inline code, bold, underlined links, strikethrough), priority levels (`Baja`, `Media`, `Alta`, `Urgente`), and attached Git commits.

<p align="center">
  <img src="assets/captures/nimodo-tasks-markdown.webp" alt="nimodo Focus and Tasks sidebar rendering Markdown cards with priorities and attached Git commits" width="100%" />
</p>

---

## Why nimodo?

Many engineers love the speed and look of terminal editors like Neovim (Telescope, Neo-tree, GitSigns, Lualine, Error Lens), without wanting to memorize modal Vim keybindings or get stuck in `:wq`.

**nimodo** delivers authentic VS Code ergonomics straight in your terminal in a single native Rust binary, completely free and open source (MIT / Apache-2.0):

- **100% Modeless Editing**: open a file and start typing immediately.
- **Native VS Code Editing & Horizontal Scrolling**:
  - `Ctrl+S`, `Ctrl+C/X/V` (X11/Wayland + OSC 52), atomic grouped `Ctrl+Z/Y`, **Multi-Cursor (`Ctrl+D`, `Alt+Click`, `Esc`)**, **50/50 Split Editor Panes (`Ctrl+\`, `Alt+\`)**, **Visual Word Wrap (`Alt+Z`)**, and global **`Ctrl+W`** tab closing with accurate clickable `×` buttons.
  - **Automatic Horizontal Scrollbar & Horizontal Wheel**: appears when lines exceed the visible width (`!word_wrap`), supports click & drag, native touchpad/tilt wheel (`ScrollLeft`/`ScrollRight`), **`Shift + Wheel`** (terminals that forward it), and **`Alt + Wheel`** or scrolling directly over the bottom scrollbar (for **Konsole/KDE**).
  - **Browser-Style Mouse Back/Forward Navigation**: side buttons (SGR buttons 8 & 9) plus `Alt+,` / `Alt+.` / `Alt+Backspace` jump through file/line history, fall back to previous/next open tab when history is empty, and dismiss open modals on Back.
  - **Resizable File Explorer Sidebar** (drag the right border `16..=64` cols or `Alt+Shift+←/→`, persisted in `~/.config/nimodo/config.json`) with **native Open Folder / Open File dialogs (`Ctrl+Shift+O`, `Ctrl+O`)**.
  - **Independent Editor & Terminal Zoom** (`Ctrl+Scroll` or `Ctrl+=`/`Ctrl+-`/`Ctrl+0`) with live Alacritty/Kitty font IPC and automatic focus-aware profile switching.
- **Focus & Tasks Sidebar (`Ctrl+Shift+T`)**:
  - Persistent per-project checklist stored locally on disk.
  - **Rich Markdown cards**: headings (`#`, `##`, `###`), bold/italic/strikethrough, inline & fenced code, bullet/ordered lists, interactive-style checklists (`- [x]`, `- [ ]`), blockquotes, horizontal rules, `[label](url)` links, and bare URLs.
  - **Priorities**: `Baja`, `Media`, `Alta`, `Urgente` (pending tasks automatically sort Urgent → Low). Cycle with `Tab`/`Shift+Tab` inside the prompt, `p` or `1`–`4` on the list, or click the priority badge directly.
  - **Upward-growing Markdown input box**: `Enter` saves, **`Ctrl+Enter`** (or `Shift+Enter` / `Alt+Enter` / `Ctrl+J`) inserts a newline, with explicit inline hints right below the input box.
  - **Git Commit Links**: attach recent commits (`c`) or detach (`u`) directly on each task card.
- **React Native & Expo Toolkit (`nimodo.expo-tools`)**:
  - Built-in Expo CLI commands (`Start`, `Start -c`, `Android`, `iOS`, `Web`, `Doctor` → Problems) and fuzzy **Expo Route Map** over `src/app/` or `app/`.
  - Multi-LSP sync supporting **Tailwind / NativeWind LSP** alongside TypeScript/JavaScript.
  - **ESLint** integrated alongside `tsc`, plus **Format Document (`Alt+Shift+F`)** and **Toggle Format on Save** (Biome, Prettier, or `rustfmt`).
- **Full VS Code & Antigravity Color & Icon Theme Compatibility**:
  - Loads UI `colors` and syntax `tokenColors` (with `"include"` inheritance) plus VS Code `contributes.iconThemes` (including authentic SVG accent color extraction for **Material Icon Theme**, **vscode-icons**, and **Symbols**).
  - Auto-discovers installed extensions from `~/.antigravity/extensions/` and `~/.vscode/extensions/`, ships with **One Dark Pro** & **One Dark Pro Darker** syntax palettes, and downloads new `.vsix` packs live from Open VSX (`Ctrl+Shift+X`) with live-preview pickers.
- **Built-in JSX / TSX Highlight (`nimodo.jsx-highlight` Core Extension)**:
  - Zero-dependency syntax highlighting enabled by default for **JSX, TSX, TypeScript, and modern JavaScript/React** (`.jsx`, `.tsx`, `.ts`, `.mts`, `.cts`, `.js`, `.mjs`, `.cjs`) with authentic Antigravity / VS Code TextMate scopes (generics, fragments, self-closing tags, attributes, and nested expressions).
- **Native Incremental LSP + Bun-Accelerated Linters**:
  - Built-in JSON-RPC LSP client (`rust-analyzer`, `vtsls`/`typescript-language-server`, `gopls`, `solidity-language-server`, `pyright`, `tailwindcss-language-server`) with incremental `didChange`, 80 ms debounce, UTF-16 column mapping, **Autocomplete (`Ctrl+Space` / `Alt+/`)**, **Go to Definition (`F12` / `Ctrl+Click`)**, and **Hover (`F3` / `Alt+H`)**.
  - Background linters for **TypeScript/JS/Next.js via Bun** (`oxlint`, `biome`, `tsc --noEmit`, `eslint`, `bun build`), **Rust** (`cargo check` / `clippy`), **Go** (`golangci-lint` / `go vet`), **Solidity** (`forge build`), and **JSON**, surfaced inline via Error Lens and `PROBLEMS` (`Ctrl+Shift+M`).
- **GitLens Blame, Unified Diff Viewer & Nested Untracked Status**:
  - Inline commit blame on the active line, Source Control panel (`Ctrl+Shift+G`), Unified Diff viewer (`Alt+D`), live per-line git gutter markers, and nested untracked **`U`** propagation (`git status --porcelain -uall`) so new files inside new folders highlight every parent directory.
- **VS Code Multi-Session PTY Terminal (`Ctrl+\`` / `Ctrl+J`)**:
  - Works reliably in both Kitty Keyboard Protocol terminals and classic terminals (like Konsole, with `Alt+/` as autocomplete fallback).
  - Multiple independent `portable-pty` + `vt100` shells with clickable `[ + New ]` (`Alt+N`), inline `[ ✎ Alias ]` renaming (`F2`), right-side session switcher (`Alt+↑/↓`), 500-line interactive scrollback (`Shift+PgUp/PgDn/End` or mouse wheel), smart mouse selection (drag, double-click wrapped hashes, triple-click line, `Ctrl+C`/right-click copy, `Ctrl+V`/right-click paste).
- **Native Kitty HD Media Viewer (`nimodo.media-viewer` Core Extension)**:
  - Open **Images** (`PNG`, `JPG`, `WebP`, `AVIF`, `BMP`, `ICO`), **SVGs** (vector raster preview via `rsvg-convert`/`magick` + instant `E`/`Alt+V` toggle to edit XML source with auto-reload on save), **Animated GIFs/WebP/AVIF**, and **Videos** (`MP4`, `WebM`, `MKV`, `MOV`, `AVI` via `ffmpeg`/`ffprobe`) inside an editor tab.
  - Uses **native Kitty Graphics Protocol (`f=100` lossless PNG)** in Kitty, Konsole, Ghostty, and WezTerm for razor-sharp original-pixel rendering, with automatic TrueColor half-block (`▀`) fallback, zoom (`+`/`-`/`0`), pan, alpha checkerboard (`G`), and interactive playback timeline (`Space`, `←`/`→`).
- **Right-Click Context Menus & Async Cancelable Search**:
  - Context menus in Editor, Explorer, and Terminal, plus `Ctrl+P` fuzzy finder with live syntax preview and `Ctrl+Shift+F` background cancelable workspace search with `Alt+R` regex toggle.

---

## Two Modes: Standard and Blockchain

Everything is unlocked and 100% open source. Switch live anytime with **`Alt+B`**, click the status bar mode pill (`STD` / `WEB3`), or launch with `nimodo --web3 .`.

| Capability | Standard Mode (`STD`) | Blockchain Mode (`WEB3`) |
|---|---|---|
| Full VS Code TUI Editor, Multi-Cursor, Split Panes, Horizontal Scroll, GitLens, Multi-Terminal | Yes | Yes |
| Focus & Tasks Sidebar (Markdown, Priorities, Git Commit Links) | Yes | Yes |
| React Native / Expo Toolkit, Tailwind LSP, ESLint & Format on Save | Yes | Yes |
| Open VSX Marketplace + VS Code Color & Icon Themes + Kitty HD Media Viewer | Yes | Yes |
| Incremental LSP + Multi-language Linters (Bun/TS/Next.js, Rust, Go, Forge, JSON) | Yes | Yes |
| Native Solidity 0.8.x Syntax Highlighting | Yes | Yes |
| Comment & Test-Aware Solana/Anchor Security Shield (`SOL-001`..`SOL-007`) | Off | Active |
| Comment-Aware Solidity/EVM Security Shield (`EVM-001`..`EVM-007`) | Off | Active |
| Inline Anchor `#[account]` Byte Size & Solana Rent Lens | Off | Active |
| Inline Solidity Storage Slot Packing, 4-Byte Selectors & Gas Lens | Off | Active |
| Web3 Security Inspector v2 (4 tabs: Security, Layout, PDA/ABI/Keccak Converter, Quick-Fixes `Alt+Enter`) | On demand | Active |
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
| Full stress suite peak memory (`VmHWM`) | Single native Rust binary | **36.15 MB** peak |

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
| `Ctrl+O` / `Ctrl+Shift+O` | Open File / Open Folder Dialog |
| `Ctrl+Shift+P` / `F1` | Command Palette, Color Themes, VS Code Icon Themes & Expo Commands |
| `Ctrl+Shift+F` (`Alt+R`) | Async Cancelable Workspace Search (`Alt+R` toggles Regex) |
| `Ctrl+D` / `Alt+Click` | Multi-Cursor: add next occurrence or cursor at click (`Esc` resets) |
| `Ctrl+\` / `Alt+\` | Toggle 50/50 Split Editor Pane / Switch Active Pane |
| `Alt+Z` | Toggle Visual Word Wrap |
| `Shift+Wheel` / `Alt+Wheel` / Wheel on Scrollbar | Horizontal Scroll (`ScrollLeft`/`ScrollRight` & drag also supported) |
| `Ctrl+Z` / `Ctrl+Y` | Atomic Grouped Undo / Redo |
| `Ctrl+Space` / `Alt+/` | LSP Autocomplete (also auto-triggers on `.` and `::`) |
| `F12` / `Ctrl+Click` | LSP Go to Definition |
| `F3` / `Alt+H` | LSP Hover Documentation |
| `Mouse Back / Forward` (`Alt+,` / `Alt+.` / `Alt+Backspace`) | Navigate Back / Forward (file history, open-tab fallback, dismiss modal) |
| `Ctrl+Shift+G` / `Alt+D` | Open Git Source Control / Unified Diff Viewer |
| `Ctrl+Shift+X` | Open VSX Marketplace (Color Themes, Icon Themes, Bun Linters, Expo & Tailwind) |
| `Ctrl+Shift+M` / `F6` | Toggle `PROBLEMS` Panel / Run Linters Manually |
| `Alt+Shift+F` | Format Document (Biome / Prettier / `rustfmt`) |
| `Alt+B` / `Ctrl+Shift+B` | Toggle Blockchain Mode / Open Web3 Security Inspector v2 (4 tabs) |
| `Alt+Enter` (Web3) | Apply Web3 Quick-Fix / Auto-Pack Solidity Storage |
| `Ctrl+B` / `Alt+Shift+←/→` | Toggle Explorer Sidebar / Resize Sidebar Width (or drag border) |
| `Ctrl+Shift+T` | Toggle Focus & Tasks Sidebar (Markdown cards, priorities, commit links) |
| `a` / `Enter` / `Ctrl+Enter` (Tasks) | New task / Save task / Insert newline (also `Shift+Enter`, `Alt+Enter`, `Ctrl+J`) |
| `Tab` / `p` / `1`–`4` / `c` (Tasks) | Cycle priority in prompt / Cycle or set priority (`Baja`–`Urgente`) / Attach Git commit |
| `Ctrl+Scroll` / `Ctrl+=`/`-`/`0` | Independent Editor & Terminal Zoom (live Alacritty & Kitty IPC) |
| `Ctrl+\`` / `Ctrl+J` | Toggle Integrated Multi-Session Terminal (`Esc` clears selection / returns to editor) |
| `Alt+N` / `F2` / `Alt+↑↓` | New Terminal / Rename Alias Inline / Switch Session (in Terminal) |
| `Drag` / `Double-Click` / `Ctrl+C` | Select text or wrapped hashes in Terminal & copy (`Right-click` copies/pastes) |
| `Shift+PgUp` / `PgDn` / `End` | Browse 500-Line Terminal Scrollback / Snap to Live |
| `Space` / `←` `→` / `+/-` / `0` / `G` | Media Viewer: Play/Pause GIF & Video, Step Frame, Zoom/Fit, Alpha Grid |
| `E` / `Alt+V` (on `.svg`) | Toggle SVG Visual Preview ↔ XML Source Editor (auto-reloads on save) |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / Save All |
| `Ctrl+N` / `Ctrl+W` | New File / Close Tab (or click tab `×`) |
| `Alt+Left` / `Alt+Right` | Previous / Next Tab |
| `Ctrl+F` / `Ctrl+H` / `Ctrl+G` | Find / Replace / Go to Line |
| `Ctrl+/` | Toggle Line/Block Comment |
| `Alt+Up` / `Alt+Down` / `Shift+Alt+Down` | Move Line Up/Down / Duplicate Line Down |
| `Alt+T` / `F2` | Open Color Theme Picker (live preview) / Shortcuts Help |
| `Ctrl+Q` / `Alt+F4` | Quit (or click `[× Quit]` / `⏻`) |

> **Terminal note (Konsole / KDE):** Konsole 25.04 reserves `Shift + Mouse` to bypass app mouse tracking and handles mouse side buttons (`Back`/`Forward`) at the window level. In Konsole, use **`Alt + Wheel`** (or scroll over the bottom scrollbar) for horizontal scrolling, and **`Alt+,` / `Alt+.` / `Alt+Backspace`** for Back/Forward navigation. In **Alacritty, Kitty, Ghostty, and WezTerm**, both `Shift + Wheel` and side mouse buttons are passed straight through.

---

## Architecture

`nimodo` follows **Screaming Architecture** (`src/core`, `src/features`, `src/shared`). See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Dual-licensed under either of [MIT License](LICENSE-MIT) or [Apache License 2.0](LICENSE-APACHE), at your option.
