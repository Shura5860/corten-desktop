# Corten Desktop

A Wayland compositor and desktop environment written in Rust using [Smithay](https://github.com/Smithay/smithay) and [Iced](https://github.com/iced-rs/iced).

![Corten Desktop running on Wayland](assets/screenshots/corten-desktop.jpg)

## Overview

Corten Desktop is a single-workspace Rust Wayland desktop environment. The compositor (`corten-compositor`) runs directly on Linux DRM/KMS/GBM/EGL as well as nested under `winit`, with XWayland support and floating, Master-Stack, BSP, Monocle, and Scrollable tiling layouts.

Shell components (dock, launcher, file manager, settings, widgets, notifications, lock screen, login greeter, portal, polkit agent, and optional local AI HUD) run as separate processes supervised by `corten-session`, rendered with Iced 0.13 (`tiny-skia`) so shell UI stays decoupled from GPU drivers and keeps idle VRAM near zero.

This is an independent personal project under active development.

## Current Status & Hardware Notes

- **Tested platforms:** Primarily daily-driven and tested on Arch Linux (DRM/KMS TTY sessions and VMs).
- **GPU support:** Uses standard Linux DRM/KMS, GBM, EGL (`GlowRenderer`), and `zwp_linux_dmabuf_v1` with no vendor-specific environment hacks. Tested mainly on NVIDIA so far; single-GPU AMD (`amdgpu`) and Intel (`i915`/`xe`) setups use the standard Mesa path. Multi-GPU hybrid laptop output routing (`GpuManager`) is not wired yet.
- **Localization:** Defaults to English with full English and Turkish (EN / TR) localization across the shell.
- **Stability:** Expect rough edges and breaking config changes between minor releases.

---

## For Users

### Installation

#### Prebuilt Release & Arch Packages

Download the latest `x86_64` tarball from [GitHub Releases](https://github.com/Shura5860/corten-desktop/releases), or build using [`packaging/arch/`](packaging/arch/):

```bash
# Arch Linux (from source)
cd packaging/arch && makepkg -si

# Arch Linux (prebuilt binary release)
cd packaging/arch && makepkg -p PKGBUILD-bin -si
```

#### Building from Source

**Arch Linux:**

```bash
sudo pacman -S base-devel rust clang wayland libxkbcommon libseat systemd mesa libinput pipewire wireplumber pam brightnessctl wl-clipboard greetd cage
```

**Debian / Ubuntu:**

```bash
sudo apt install build-essential pkg-config cargo clang libclang-dev llvm-dev libwayland-dev libxkbcommon-dev libseat-dev libudev-dev libgbm-dev libdrm-dev libegl1-mesa-dev libgles2-mesa-dev libinput-dev libpam0g-dev libpipewire-0.3-dev libspa-0.2-dev libdbus-1-dev wl-clipboard greetd cage
```

**Fedora:**

```bash
sudo dnf install @development-tools rust cargo clang clang-devel wayland-devel libxkbcommon-devel libseat-devel systemd-devel mesa-libEGL-devel mesa-libGLES-devel libinput-devel pam-devel pipewire-devel wl-clipboard greetd cage
```

Build and install:

```bash
git clone https://github.com/Shura5860/corten-desktop.git
cd corten-desktop

cargo build --release --workspace
sudo ./install.sh
```

Other packaging definitions in [`packaging/`](packaging/):
- Nix: `nix build github:Shura5860/corten-desktop`
- Debian: `./packaging/debian/build-deb.sh 0.7.5`
- Fedora: `rpmbuild -ba packaging/rpm/corten-desktop.spec`

### Starting a Session & Login Greeter

Test a local build from a TTY without installing system-wide:

```bash
PATH="$PWD/target/release:$PATH" ./target/release/corten-session
```

After installation, start from a TTY:

```bash
corten-session
```

Or enable **Corten Greeter** (`greetd` + `cage`) as the graphical login screen (preserves your system XKB keyboard layout from `localectl` / `/etc/vconsole.conf`):

```bash
sudo corten-enable-greeter
```

On fresh Arch installs with no other display manager enabled, the package post-install hook configures `greetd` automatically.

### Updating

Installed setups can check and apply GitHub release updates via CLI:

```bash
corten-update check
corten-update apply
```

### Default Keybindings

Configured in `~/.config/corten/compositor.toml`:

| Shortcut | Action |
| :--- | :--- |
| `Super + Return` | Open terminal (`corten-terminal`) |
| `Super + Space` | Open application launcher (`corten-launcher`) |
| `Super + E` | Open file manager (`corten-files`) |
| `Super + I` | Open settings (`corten-settings`) |
| `Super + W` | Window overview |
| `Super + D` | Show desktop |
| `Super + Shift + S` | Region screenshot (`corten-snipper`) |
| `Super + 1..9` | Switch workspace |
| `Super + Shift + 1..9` | Move focused window to workspace |
| `Super + G` | Toggle Game Mode (VRR, tearing, DND, performance profile) |
| `Ctrl + Alt + Backspace` | Exit session to TTY (disabled while locked) |

### Optional Local AI HUD (`corten-ai`)

`corten-ai` is an optional Wayland HUD client that connects to a local inference server over Unix domain sockets or TCP — it does not bundle model weights or occupy developer port `8000`.

Auto-detection order:
1. Session Unix socket: `$XDG_RUNTIME_DIR/corten/aura.sock` (zero TCP ports)
2. Configured `backend_url` in `~/.config/corten/ai.toml` (`unix://...` or `http://host:port`)
3. Verified AURA-CORE TCP (`127.0.0.1:11435`, then `127.0.0.1:8000` only if `/models/active` validates)
4. Ollama (`127.0.0.1:11434`) and OpenAI-compatible / `llama-server` (`127.0.0.1:8080`)

Any model exposed by the server (e.g., 1.5B, 3B, 14B, 30B+) is listed dynamically in the Model Picker. When Game Mode activates, `auto_gpu_release_on_game` releases AI VRAM automatically.

---

## For Engineers

### Architecture

- **Compositor (`corten-compositor`):** Built on Smithay 0.7 with a standalone DRM/KMS/GBM/EGL backend (`corten-compositor/src/udev.rs`) and a nested `winit` backend (`corten-compositor/src/main.rs`). Renders through `GlowRenderer` with custom GLES blur shaders (`DualKawaseBlurPipeline`).
- **Display & Gaming Pipeline:**
  - **Direct Scanout:** Non-interactive shell overlays (`corten-panel`, `corten-widgets`, and `corten-notify` during Game Mode) are suppressed behind fullscreen windows so DRM plane direct scanout can engage cleanly.
  - **Mixed-Hz Multi-Monitor VBlank:** Each CRTC tracks its own VBlank pacing independently (e.g., 144Hz primary + 60Hz secondary without locking the faster output to 60Hz).
  - **Dynamic VRR & Auto Game Mode:** Queries connector `vrr_capable` and toggles CRTC `VRR_ENABLED` dynamically; auto-activates Game Mode on `wp_content_type_v1::Type::Game` or matching game `app_id`s (`steam_app_*`, etc.), switching `power-profiles-daemon` to `performance` and restoring the previous profile on exit.
  - **Input & Scheduling:** Registers `zwp_xwayland_keyboard_grab_v1` (bypassing compositor hotkeys while grabbed), requests `RTKit` `SCHED_RR` priority for the DRM loop (`org.freedesktop.RealtimeKit1`), and implements `org.freedesktop.impl.portal.GlobalShortcuts` in `corten-portal`.
- **IPC & Diagnostics:** The compositor exposes a Unix domain socket controlled via `cortenctl`:
  - `cortenctl doctor` — checks `seatd`/logind, DRM nodes, Wayland, PipeWire, and runtime paths.
  - `cortenctl compositor gaming-status` — prints live `explicit_sync`, `direct_scanout`, `vrr_capable`, `vrr_enabled`, `tearing_allowed`, `content_type_game`, `xwayland_keyboard_grab_active`, and `game_mode` state.
- **Process Isolation & Shell Stack:** Each shell utility is a standalone binary using Iced 0.13 (`tiny-skia`), `iced_layershell`, or `iced_sessionlock`. System integration runs over `zbus` D-Bus (`crates/services`) and shared TOML configs in `~/.config/corten/` (`crates/config`).
- **Patched Dependencies (`patches/`):** Workspace `[patch.crates-io]` holds targeted fixes for `iced_layershell` and `iced_sessionlock` (pure `tiny-skia` without `wgpu`, boot font loading, keyboard routing before pointer enter, control-channel draining), `softbuffer` (`Argb8888` Wayland SHM transparency and resize age reset), and `iced_tiny_skia` (shadow damage expansion and transformed geometry clipping).

### Workspace Components

| Crate | Description |
| :--- | :--- |
| `corten-compositor` | Smithay 0.7 Wayland compositor (DRM/KMS + winit, XWayland, tiling/floating, VRR, Direct Scanout) |
| `corten-session` | Session supervisor, environment setup, and startup orchestrator |
| `corten-panel` | 3-island floating dock, app drawer, SNI system tray, calendar, and control center |
| `corten-widgets` | Desktop Bento widgets (clock, weather, CPU/RAM/GPU telemetry, native D-Bus MPRIS, network) |
| `corten-launcher` | Application launcher, calculator, clipboard history, and file search |
| `corten-files` | Minimal M3 file manager (list/grid views, context menu, contextual action bar, 2-tab inspector) |
| `corten-settings` | System and desktop settings with live theme/Patina synchronization |
| `corten-notify` | `org.freedesktop.Notifications` daemon |
| `corten-lock` | `ext-session-lock-v1` screen locker (PAM, virtual keyboard, MPRIS controls) |
| `corten-greeter` | `greetd` graphical login greeter (human-user discovery, session sorting, XKB layout) |
| `corten-wallpaper` | Multi-monitor wallpaper daemon |
| `corten-snipper` | Region screenshot tool |
| `corten-monitor` | System and process monitor |
| `corten-forge` | Flatpak and Arch package manager front-end |
| `corten-portal` | XDG Desktop Portal backend (`ScreenCast`, `Screenshot`, `FileChooser`, `Settings`, `GlobalShortcuts`, `RemoteDesktop`, `InputCapture`) |
| `corten-polkit` | Polkit authentication agent |
| `corten-ai` | Optional local AI HUD (UDS + TCP client for AURA-CORE, Ollama, OpenAI/`llama-server`) |
| `corten-welcome` | First-run onboarding wizard |
| `corten-update` | GitHub Releases OTA updater CLI |
| `crates/config` | Shared TOML schemas and file-watching `ConfigManager` |
| `crates/theme` | M3 tonal palette, Patina variants, WCAG contrast guards, embedded Lucide & Noto Sans fonts |
| `crates/ipc` | Compositor IPC protocol and `cortenctl` CLI |
| `crates/services` | Native D-Bus (`zbus`) integrations (MPRIS, Bluetooth, NetworkManager, PipeWire, power profiles, accessibility) |
| `crates/auth` | Zeroizing credential controller shared by `corten-lock` and `corten-greeter` |

### Development & Verification

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Iterate on a single crate
cargo test -p corten-compositor
```

## Development Note

I use AI coding assistants while working on this project, mostly for UI boilerplate and refactoring, while handling the architecture, compositor integration, and TTY/VM hardware testing myself. Bug reports, code reviews, and pull requests are welcome.

## License

Licensed under the GNU General Public License v3.0. See [LICENSE](LICENSE).
