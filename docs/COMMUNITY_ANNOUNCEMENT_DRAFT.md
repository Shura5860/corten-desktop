# Corten Desktop — Technical Launch & Community Announcement Drafts

These drafts are written for systems engineers and developers on `r/rust`, `r/linux`, and **Hacker News (`Show HN`)**. They focus on verifiable code structure, protocol implementations, and explicit architectural trade-offs.

---

## 1. Reddit (`r/rust` / `r/linux`) Technical Post

**Title:** *Corten Desktop: A modular Wayland desktop environment, compositor, and local AI/vector subsystem in pure Rust (Smithay + Iced)*

**Body:**

Hi everyone,

Over the past several months I’ve been engineering **Corten Desktop**, a standalone Wayland desktop environment written in Rust across `29` workspace crates (`~104k` lines of Rust and `240+` workspace tests).

Instead of wrapping `wlroots` or shipping a bare window manager that requires stitching together 15 external utilities, Corten compiles a DRM/KMS compositor, a multi-binary `wlr-layer-shell` / XDG desktop suite, an in-process vector index, and a local AI agent/HUD client from a single `Cargo.lock`.

### 1. Compositor Architecture (`corten-compositor`)
Built on `Smithay`, supporting both direct DRM/KMS (`udev.rs` + `libseat`) and nested Winit development:
* **Layout Engine (`layout.rs`):** Supports Master-Stack, recursive Binary Space Partitioning (`BspNode::Split` with interactive drag-to-split when dropping a window into the inner 25% edge of another tile), floating windows with 14px edge/window magnetism (`snap_window_to_edges`), and a live Spatial Overview.
* **GLSL ES 3.0 Shader Pipeline (`glow_shader.rs`):** Implements multi-pass Dual-Kawase downsample/upsample background blur clipped via a signed-distance-field (`rounded_box`) corner mask (`GlassRegion`), preventing rectangular blur bleed behind rounded terminal/panel corners, plus optional CAS sharpening for low-resolution fullscreen surfaces.
* **KMS Scanout & Sync (`udev.rs`, `handlers.rs`):**
  * **Explicit Sync (`linux-drm-syncobj-v1`):** Registers DRM timeline semaphores when `supports_syncobj_eventfd` is detected; attaches a pre-commit acquire blocker (`acquire_point.generate_blocker()`) and signals release points on scanout.
  * **Direct Scanout & Overlay Planes:** Uses `FrameFlags::ALLOW_PRIMARY_PLANE_SCANOUT_ANY | FrameFlags::ALLOW_OVERLAY_PLANE_SCANOUT` to bypass GL composition for fullscreen games and hardware video surfaces.
  * **Async Tearing (`wp_tearing_control_v1`) & VRR:** Bypasses VBlank wait loops when the focused fullscreen client requests `PresentationHint::Async`.
  * **DRM HDR10 Metadata (`crates/services/src/color_management.rs`):** Constructs 32-byte Linux kernel `hdr_output_metadata` blobs (`CEA-861-G` Type 1, SMPTE ST.2084 PQ EOTF, `0.00002` fixed-point CIE 1931 primaries) and binds them to connector `HDR_OUTPUT_METADATA` properties.
  * **Input (`tablet.rs`):** Full `zwp_tablet_manager_v2` stylus support (pressure, tilt X/Y, distance, eraser/pen tool descriptors) and touchpad kinetic momentum (`calculate_gesture_velocity` over a 150ms sliding window + damped spring physics).

### 2. Process-Isolated Shell (`corten-*` — Iced + `tiny-skia`)
All desktop UI surfaces run as isolated OS processes communicating via `zbus` D-Bus interfaces and a Unix domain socket JSON-RPC bus (`corten-ipc` / `cortenctl`):
* **`corten-panel`:** Hosts `org.kde.StatusNotifierWatcher` (SNI system tray), a Waybar/Polybar-compatible JSON script applet runner (`{"text", "tooltip", "class", "percentage"}`), PipeWire audio controls, and a mini process killer.
* **`corten-settings`:** Interactive multi-monitor topology canvas (`offset_x`/`offset_y`), ICC profile header parser (`'acsp'` / `'mntr'`), GTK/Qt toolkit theme bridge (`corten_theme`), and layout presets.
* **`corten-files`, `corten-launcher`, `corten-portal`, `corten-lock`, `corten-greeter`, `corten-notify`, `corten-monitor`, `corten-snipper`, `corten-widgets`, `corten-wallpaper`, `corten-welcome`, `corten-forge`, `corten-update`, `corten-polkit`.**

### 3. In-Process Vector Index & Hybrid AI Client (`corten-vector` + `corten-ai`)
To avoid heavy Python/FastAPI background servers for basic local context retrieval, Corten keeps file indexing and tool orchestration in Rust while delegating LLM inference to a local daemon:
* **`crates/vector` (`corten-vector`):** In-process `Arc<RwLock<InnerState>>` vector store with parallel Rayon cosine/L2 search, inverted metadata index (`==`, `!=`, `>`, `<`, `>=`, `<=`), tombstone deletion + `vacuum()`, and JSON-lines Write-Ahead Logging (`wal.rs`). Linked into `corten-launcher` and `corten-ai` for fast local file search.
* **`corten-ai/src/aura.rs` & `engine.rs`:** Implements persistent user profile & vector memory (`~/.local/share/corten/aura/user_profile.json` + `memory_vector.wal`), a local tool registry (`/proc` telemetry, Git/file inspection, `cortenctl` Wayland automation, `--diagnose` system doctor), a multi-step ReAct loop, and a Human-In-The-Loop (`HITL`) confirmation gate that intercepts privileged shell operations and records `hitl_audit.log`.

### 4. Engineering Trade-Offs & Current Limitations
* **Local Daemon & Vision Offload:** `corten-ai` does not bundle an in-process GGUF runner; it connects to an external local `AURA-CORE` (UDS), `Ollama` (`11434`), or `llama-server` (`8080`) over loopback for GPU/CPU inference and Vision screen analysis.
* **Shell Rasterization (`tiny-skia`):** While `corten-compositor` renders via OpenGL ES/DRM, the layer-shell apps use Iced's `tiny-skia` software backend so background daemons don't allocate separate EGL/VRAM contexts.
* **Hardware Status:** Primary bare-metal testing so far has been on NVIDIA; multi-GPU DRM (`GpuManager<GbmGlesBackend>`) and real AMD/Intel Mesa verification remain open.

### Building & Running Tests
```bash
git clone https://github.com/Shura5860/corten-desktop.git
cd corten-desktop
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release --workspace
```

Feedback, code audits, and AMD/Intel/multi-GPU DRM hardware reports are very welcome!

---

## 2. Hacker News (`Show HN`) Submission

**Submit Page:** `https://news.ycombinator.com/submit`

**`title` (Max 80 chars):**
```text
Show HN: Corten – A modular Wayland desktop environment in Rust (Smithay + Iced)
```

**`url`:**
```text
https://github.com/Shura5860/corten-desktop
```

**`text` (or first comment — plain text formatted for Hacker News):**
```text
Hi HN,

Corten is an independent Wayland desktop environment written in Rust (29 workspace crates, ~104k LOC, 240+ tests). It combines a Smithay-based DRM/KMS compositor with an Iced shell suite and an embedded local vector store / LLM client.

A few concrete implementation details for those interested in graphics, Wayland, or desktop architecture:

1. Compositor & DRM (corten-compositor):
- Implements both Master-Stack and recursive BSP tree (BspNode) tiling with drag-to-split edge detection (layout.rs).
- Uses custom GLSL ES shaders (glow_shader.rs) for Dual-Kawase blur with an SDF rounded-rectangle mask (GlassRegion) so background blur never bleeds past rounded window corners.
- Supports linux-drm-syncobj-v1 (explicit sync timeline semaphores), wp_tearing_control_v1, zwp_tablet_manager_v2 (stylus pressure/tilt), and serializes 32-byte Linux hdr_output_metadata blobs directly to DRM connectors (color_management.rs).

2. In-Process Vector Store & Local AI Client (crates/vector, corten-ai):
- Embeds a lightweight Rust vector store (corten-vector) with Rayon cosine/L2 search, JSON-lines Write-Ahead Logging (wal.rs), tombstone compaction, and metadata filtering (==, !=, >, <, >=, <=).
- corten-ai layers a ReAct tool loop (aura.rs), persistent vector memory (user_profile.json + memory_vector.wal), and a Human-In-The-Loop (HITL) confirmation gate (hitl_audit.log) on top, connecting to an external local AURA-CORE, Ollama, or llama.cpp server.

3. Trade-Offs:
- Shell panels/applets (corten-panel, corten-settings, corten-files) use Iced's tiny-skia software rasterizer rather than per-process GL contexts to keep background memory overhead low, while the compositor handles GPU scanout.
- Built-in launcher file indexing uses deterministic 128-dim character/word n-gram feature hashing (zero model weights on disk) so Super+Space has no cold-start latency.

Everything builds offline from a single workspace (cargo test --workspace). Happy to answer technical questions!
```
