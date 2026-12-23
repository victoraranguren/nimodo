# Contributing to vcode

Thank you for contributing to **vcode**!

## Architecture (Screaming Architecture + Scope Rule)

`src/` is organized by business capability rather than technical layers:

```text
src/
├── core/        # Cross-cutting infrastructure (config, themes, keymap, actions, clipboard, terminal guard)
├── shared/      # Utilities reused by 2+ features (fuzzy matcher, icons, layout hit-testing)
└── features/    # Independent workbench capabilities
    ├── blockchain/          # Web3 security analyzer (Solana/Anchor + Solidity), Rent & Storage Slot lenses
    ├── command_palette/     # Ctrl+Shift+P palette, Go to Line, Shortcuts Help, Quit confirmation
    ├── diagnostics/         # Async background linters (Bun/Oxlint/Biome/TSC, Cargo, Go, Forge, JSON) & Problems panel
    ├── editor/              # Rope buffer, coalesced undo/redo, syntect highlighter (with VS Code tokenColors), Error Lens
    ├── explorer/            # Activity Bar + collapsible File Tree with Git status badges
    ├── extensions/          # Open VSX Registry search, .vsix extractor, VS Code theme loader, Bun linter installer
    ├── git/                 # Branch info, file statuses, per-line gutter diff signs
    ├── integrated_terminal/ # Real interactive PTY shell (`portable-pty` + `vt100`)
    ├── quick_open/          # Telescope-style Ctrl+P fuzzy finder & Ctrl+Shift+F grep with live preview
    └── status_bar/          # Lualine + VS Code hybrid status bar with clickable pills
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
- Keep editing 100% modeless (VS Code muscle memory first — never require Vim modes).

## License

By contributing, you agree that your contributions will be dual-licensed under **MIT OR Apache-2.0**.
