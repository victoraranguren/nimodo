# Contributing to nimodo

Thank you for contributing to **nimodo**!

## Architecture (Screaming Architecture + Scope Rule)

`src/` is organized by business capability rather than technical layers:

```text
src/
├── core/        # Cross-cutting infrastructure (config, themes, zoom, keymap, actions, clipboard, terminal guard)
├── shared/      # Utilities reused by 2+ features (fuzzy matcher, icons, VS Code icon themes, pure-Rust $PATH, hit-testing)
└── features/    # Independent workbench capabilities
    ├── blockchain/          # Comment & test-aware Web3 security analyzer (Solana/Anchor + Solidity), Rent & Storage Slot lenses
    ├── command_palette/     # Ctrl+Shift+P palette, Theme & Icon Theme pickers, Go to Line, Shortcuts Help, Quit confirmation
    ├── diagnostics/         # Async background linters (Bun/Oxlint/Biome/TSC, Cargo, Go, Forge, JSON) & Problems panel
    ├── editor/              # Rope buffer, atomic grouped undo/redo, multi-cursor, split panes, word wrap, native JSX/TSX + Solidity + syntect highlighting, Error Lens
    ├── explorer/            # Activity Bar + resizable collapsible File Tree with Git status & VS Code icon theme colors
    ├── extensions/          # Open VSX Registry search, .vsix extractor, VS Code color/icon theme loader, Bun linter installer
    ├── git/                 # Branch info, file statuses, GitLens inline blame, per-line gutter signs, Source Control & Unified Diff modal
    ├── integrated_terminal/ # Multi-session PTY terminal (`portable-pty` + `vt100`), aliases, 500-line scrollback, mouse selection & copy/paste
    ├── lsp/                 # Native JSON-RPC LSP client with incremental didChange, 80 ms debounce, UTF-16 mapping, completion, hover, definition
    ├── media_viewer/        # Built-in TrueColor half-block viewer for Images, SVG (+ XML toggle), Animated GIFs, and Video (ffmpeg/ffprobe)
    ├── quick_open/          # Telescope-style Ctrl+P fuzzy finder & async cancelable Ctrl+Shift+F grep with Alt+R regex mode
    └── status_bar/          # Lualine + VS Code hybrid status bar with clickable mode, git, diagnostics, zoom, and theme pills
```

**Scope Rule:**
- Used by **1 feature** → lives inside `src/features/<feature>/`.
- Used by **2+ features** → promoted to `src/shared/`.
- App-wide infrastructure → lives in `src/core/`.

## Development Checklist

Before opening a pull request, make sure every check passes with zero warnings:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Coding Guidelines

- Avoid `.unwrap()` and `.expect()` outside `#[cfg(test)]`.
- Use `thiserror` for domain errors in `core/error.rs` and `anyhow` only at binary boundaries.
- Use Conventional Commits (`feat:`, `fix:`, `refactor:`, `docs:`, `test:`).
- Keep editing 100% modeless (VS Code muscle memory first, never require Vim modes).

## License

By contributing, you agree that your contributions will be dual-licensed under **MIT OR Apache-2.0**.
