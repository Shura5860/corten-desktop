# Contributing to Corten Desktop

Thank you for your interest in contributing to **Corten Desktop**. Bug reports, Wayland protocol fixes, hardware testing logs, and pull requests are welcome.

---

## Development Workflow

### 1. Workspace Layout
The Corten repository is organized as a Cargo workspace:

| Crate | Responsibilities |
| :--- | :--- |
| `corten-compositor` | Core Smithay Wayland compositor, DRM/KMS backends, Glow OpenGL ES shaders, window layouts, tablet engine, input handling. |
| `corten-panel` | Status dock/bar, StatusNotifierItem (SNI) tray, Polybar/Waybar-compatible JSON applet runner, audio/network controls. |
| `corten-settings` | Iced-based configuration UI: multi-monitor topology canvas, input devices, night light, theme and layout presets. |
| `corten-portal` | `xdg-desktop-portal-corten`: Screencast, screenshot, and file chooser portal backend. |
| `corten-launcher` | Fuzzy desktop application launcher, clipboard viewer, command palette, and calculator. |
| `corten-files` | Graphical file manager with QuickLook preview and Git status badges. |
| `corten-lock` & `corten-greeter` | PAM-authenticated session locker and `greetd` display manager greeter. |
| `corten-polkit` | PolicyKit authentication agent. |
| `corten-ai` | Local AI HUD, ReAct tool runner (`aura.rs`), HITL confirmation gate (`hitl_audit.log`), and local server client. |
| `crates/vector` (`corten-vector`) | In-process vector store with JSONL Write-Ahead Log (`wal.rs`), metadata filtering, and feature-hash text embedder. |
| `crates/services` (`corten-services`) | DRM HDR10 metadata serializer, color management helpers, ICC parser, and AT-SPI2 D-Bus tree. |
| `crates/ipc` (`cortenctl`) | Unix Domain Socket JSON-RPC protocol and command-line management utility. |
| `crates/config` | TOML deserialization and disk file watcher for hot-reloading configurations. |
| `crates/theme` | Design tokens, color palettes, WCAG contrast helpers, and GTK/Qt theme bridge. |

---

## Testing & Code Quality

Before opening a pull request, ensure your code passes formatting, linter, and unit tests:

```bash
# 1. Format code
cargo fmt --all --check

# 2. Run Clippy (warnings treated as errors)
cargo clippy --workspace --all-targets -- -D warnings

# 3. Run all tests
cargo test --workspace
```

All workspace unit and integration tests must pass cleanly.

---

## Reporting Bugs

When filing an issue, please provide:
1. **GPU & Driver:** e.g., AMD Radeon RX 6700 XT (Mesa 24.1), NVIDIA RTX 3080 (Driver 555.58.02), Intel Iris Xe.
2. **Display Setup:** e.g., Dual monitor: 1440p@165Hz via DisplayPort + 1080p@60Hz via HDMI.
3. **Execution Mode:** Running nested under another compositor (GNOME/KDE/Sway) or running directly on bare-metal TTY (`corten-session`).
4. **Logs:** Run the compositor with debug output:
   ```bash
   RUST_LOG=corten_compositor=debug,smithay=info corten-compositor > corten.log 2>&1
   ```

---

## Submitting Pull Requests

1. Fork the repository and create a new feature branch:
   ```bash
   git checkout -b feature/my-feature
   ```
2. Write clean, idiomatic Rust. Avoid unnecessary allocations in rendering loops.
3. Add unit tests for newly introduced logic (layout calculations, IPC commands, state mutations).
4. Follow Conventional Commits (see `docs/commits.md`):
   - `feat(compositor): add support for ext-workspace-v1 protocol`
   - `fix(panel): fix tray icon pixmap alignment in statusnotifieritem`
   - `feat(settings): add slider for touchpad acceleration speed`
5. Submit your PR against the `main` branch.
