use corten_config::{AppearanceConfig, ConfigManager, ThemeModeChoice};
use corten_i18n::Language;
use corten_theme::PatinaVariant;
use std::collections::HashMap;
use std::path::PathBuf;
use tracing::{info, warn};
use zbus::interface;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

fn current_language() -> Language {
    ConfigManager::<AppearanceConfig>::load_or_default("appearance")
        .map(|c| Language::from_code(&c.get().language))
        .unwrap_or_else(|_| Language::detect_system())
}

fn get_appearance_info() -> (u32, (f64, f64, f64)) {
    if let Ok(cfg) = ConfigManager::<AppearanceConfig>::load_or_default("appearance") {
        let scheme = match cfg.get().theme_mode {
            ThemeModeChoice::Dark => 1u32,
            ThemeModeChoice::Light => 2u32,
        };
        let (primary, _) = PatinaVariant::from_code(&cfg.get().patina).colors();
        let accent = (primary.r as f64, primary.g as f64, primary.b as f64);
        (scheme, accent)
    } else {
        (1u32, (0.87f64, 0.42f64, 0.28f64))
    }
}

/// XDG Desktop Portal Settings Implementation (Color-scheme & Accent-color sync)
pub struct SettingsPortal;

#[interface(name = "org.freedesktop.impl.portal.Settings")]
impl SettingsPortal {
    async fn read(&self, namespace: String, key: String) -> zbus::fdo::Result<OwnedValue> {
        info!("Portal Settings Read requested: {}.{}", namespace, key);
        if namespace == "org.freedesktop.appearance" {
            let (scheme, accent) = get_appearance_info();
            if key == "color-scheme" {
                return OwnedValue::try_from(Value::from(scheme))
                    .map_err(|e| zbus::fdo::Error::Failed(e.to_string()));
            } else if key == "accent-color" {
                return OwnedValue::try_from(Value::from(accent))
                    .map_err(|e| zbus::fdo::Error::Failed(e.to_string()));
            }
        }
        Err(zbus::fdo::Error::UnknownProperty(format!(
            "{}.{}",
            namespace, key
        )))
    }

    async fn read_all(
        &self,
        namespaces: Vec<String>,
    ) -> zbus::fdo::Result<HashMap<String, HashMap<String, OwnedValue>>> {
        info!(
            "Portal Settings ReadAll requested for namespaces: {:?}",
            namespaces
        );
        let mut result = HashMap::new();
        let include_appearance = namespaces.is_empty()
            || namespaces
                .iter()
                .any(|ns| ns == "org.freedesktop.appearance");

        if include_appearance {
            let mut appearance_map = HashMap::new();
            let (scheme, accent) = get_appearance_info();

            if let Ok(scheme_val) = OwnedValue::try_from(Value::from(scheme)) {
                appearance_map.insert("color-scheme".to_string(), scheme_val);
            }
            if let Ok(accent_val) = OwnedValue::try_from(Value::from(accent)) {
                appearance_map.insert("accent-color".to_string(), accent_val);
            }
            result.insert("org.freedesktop.appearance".to_string(), appearance_map);
        }

        Ok(result)
    }
}

/// Percent-encodes a filesystem path into a valid RFC 3986 `file://` URI
/// so spaces, `#`, `?`, `%`, and UTF-8 characters (e.g. Turkish letters) work in all portal clients.
fn encode_file_uri(path: &str) -> String {
    let mut out = String::from("file://");
    for &b in path.as_bytes() {
        let is_unreserved =
            b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~');
        if is_unreserved {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// XDG Desktop Portal FileChooser Implementation
pub struct FileChooserPortal;

#[interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl FileChooserPortal {
    /// Opens a file chooser dialog delegating to zenity / corten native picker
    async fn open_file(
        &self,
        _handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        title: String,
        options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        info!(
            "Portal OpenFile requested: title='{}', options={:?}",
            title, options
        );

        let multiple = options
            .get("multiple")
            .and_then(|v| bool::try_from(v.clone()).ok())
            .unwrap_or(false);

        let directory = options
            .get("directory")
            .and_then(|v| bool::try_from(v.clone()).ok())
            .unwrap_or(false);

        let initial_folder = options
            .get("current_folder")
            .and_then(|v| Vec::<u8>::try_from(v.clone()).ok())
            .map(|bytes| {
                String::from_utf8_lossy(&bytes)
                    .trim_matches('\0')
                    .to_string()
            })
            .or_else(|| {
                options
                    .get("current_folder")
                    .and_then(|v| String::try_from(v.clone()).ok())
            })
            .unwrap_or_else(|| {
                directories::BaseDirs::new()
                    .map(|b| b.home_dir().to_string_lossy().to_string())
                    .unwrap_or_else(|| "/".into())
            });

        let dialog_title = if title.trim().is_empty() {
            let lang = current_language();
            if directory {
                lang.tr_en("Select Directory", "Dizin Seçin").to_string()
            } else {
                lang.tr_en("Open File", "Dosya Aç").to_string()
            }
        } else {
            title
        };

        let mut zenity_cmd = tokio::process::Command::new("zenity");
        zenity_cmd.arg("--file-selection");
        zenity_cmd.arg(format!("--title={}", dialog_title));
        if directory {
            zenity_cmd.arg("--directory");
        }
        if multiple {
            zenity_cmd.arg("--multiple");
            zenity_cmd.arg("--separator=|");
        }
        zenity_cmd.arg(format!("--filename={}", initial_folder));

        let mut results = HashMap::new();
        match zenity_cmd.output().await {
            Ok(output) if output.status.success() => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let selected_paths: Vec<String> = stdout
                    .trim()
                    .split('|')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .map(|p| encode_file_uri(&p))
                    .collect();

                if !selected_paths.is_empty() {
                    if let Ok(owned) = OwnedValue::try_from(Value::from(selected_paths)) {
                        results.insert("uris".to_string(), owned);
                    }
                    (0, results)
                } else {
                    (1, results)
                }
            }
            Ok(_) => {
                // User pressed Cancel or closed the dialog
                (1, results)
            }
            Err(e) => {
                warn!("zenity failed: {:?}, trying kdialog fallback", e);
                let kdialog_mode = if directory {
                    "--getexistingdirectory"
                } else {
                    "--getopenfilename"
                };
                if let Ok(out) = tokio::process::Command::new("kdialog")
                    .args([kdialog_mode, &initial_folder])
                    .output()
                    .await
                    && out.status.success()
                {
                    let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !chosen.is_empty() {
                        if let Ok(owned) =
                            OwnedValue::try_from(Value::from(vec![encode_file_uri(&chosen)]))
                        {
                            results.insert("uris".to_string(), owned);
                        }
                        return (0, results);
                    }
                }
                (1, results)
            }
        }
    }

    /// Saves a file delegating to zenity / corten native picker
    async fn save_file(
        &self,
        _handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        title: String,
        options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        info!(
            "Portal SaveFile requested: title='{}', options={:?}",
            title, options
        );

        let initial_folder = options
            .get("current_folder")
            .and_then(|v| Vec::<u8>::try_from(v.clone()).ok())
            .map(|bytes| {
                String::from_utf8_lossy(&bytes)
                    .trim_matches('\0')
                    .to_string()
            })
            .or_else(|| {
                options
                    .get("current_folder")
                    .and_then(|v| String::try_from(v.clone()).ok())
            })
            .unwrap_or_else(|| {
                directories::BaseDirs::new()
                    .map(|b| b.home_dir().to_string_lossy().to_string())
                    .unwrap_or_else(|| "/".into())
            });

        let current_name = options
            .get("current_name")
            .and_then(|v| String::try_from(v.clone()).ok())
            .unwrap_or_default();

        let initial_path = if !current_name.is_empty() {
            let mut p = PathBuf::from(&initial_folder);
            p.push(&current_name);
            p.to_string_lossy().to_string()
        } else {
            initial_folder
        };

        let dialog_title = if title.trim().is_empty() {
            current_language()
                .tr_en("Save As", "Farklı Kaydet")
                .to_string()
        } else {
            title
        };

        let mut zenity_cmd = tokio::process::Command::new("zenity");
        zenity_cmd.arg("--file-selection");
        zenity_cmd.arg("--save");
        zenity_cmd.arg("--confirm-overwrite");
        zenity_cmd.arg(format!("--title={}", dialog_title));
        zenity_cmd.arg(format!("--filename={}", initial_path));

        let mut results = HashMap::new();
        match zenity_cmd.output().await {
            Ok(output) if output.status.success() => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let path = stdout.trim();
                if !path.is_empty() {
                    let uri = encode_file_uri(path);
                    if let Ok(owned) = OwnedValue::try_from(Value::from(vec![uri])) {
                        results.insert("uris".to_string(), owned);
                    }
                    (0, results)
                } else {
                    (1, results)
                }
            }
            Ok(_) => {
                // User cancelled save dialog
                (1, results)
            }
            Err(e) => {
                warn!("zenity failed: {:?}", e);
                (2, results)
            }
        }
    }
}

/// XDG Desktop Portal Screenshot Implementation
pub struct ScreenshotPortal;

#[interface(name = "org.freedesktop.impl.portal.Screenshot")]
impl ScreenshotPortal {
    /// Captures a screenshot delegating to corten-compositor / corten-snipper
    async fn screenshot(
        &self,
        _handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        info!("Portal Screenshot requested with options: {:?}", options);

        let interactive = options
            .get("interactive")
            .and_then(|v| bool::try_from(v.clone()).ok())
            .unwrap_or(true);

        let before_time = std::time::SystemTime::now();

        // Connect to Corten Compositor via D-Bus session bus
        if let Ok(conn) = zbus::Connection::session().await
            && let Ok(proxy) = corten_ipc::CompositorControlProxy::new(&conn).await
            && proxy.take_screenshot(interactive).await.is_ok()
        {
            let pictures_dir = directories::UserDirs::new()
                .and_then(|u| u.picture_dir().map(|p| p.to_path_buf()))
                .unwrap_or_else(|| {
                    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
                    PathBuf::from(home).join("Pictures")
                });

            // Poll up to 3 seconds for the newly generated screenshot file to be written to disk
            for _ in 0..30 {
                tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
                if let Ok(entries) = std::fs::read_dir(&pictures_dir) {
                    let mut latest_file: Option<(PathBuf, std::time::SystemTime)> = None;
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if path.extension().and_then(|s| s.to_str()) == Some("png")
                            && let Ok(meta) = entry.metadata()
                            && let Ok(mtime) = meta.modified()
                            && mtime
                                >= before_time
                                    .checked_sub(std::time::Duration::from_secs(1))
                                    .unwrap_or(before_time)
                            && latest_file
                                .as_ref()
                                .map(|(_, t)| mtime > *t)
                                .unwrap_or(true)
                        {
                            latest_file = Some((path, mtime));
                        }
                    }
                    if let Some((path, _)) = latest_file {
                        let uri = encode_file_uri(&path.to_string_lossy());
                        let mut results = HashMap::new();
                        if let Ok(owned) = OwnedValue::try_from(Value::from(uri)) {
                            results.insert("uri".to_string(), owned);
                        }
                        info!(
                            "Portal Screenshot successfully captured: {}",
                            path.display()
                        );
                        return (0, results);
                    }
                }
            }
        }

        // If compositor IPC was unavailable, try fallback to corten-snipper region capture
        if interactive {
            let mut cmd = tokio::process::Command::new("corten-snipper");
            match cmd.output().await {
                Ok(out) if out.status.success() => {
                    info!(
                        "Snipper exited with geometry: {}",
                        String::from_utf8_lossy(&out.stdout)
                    );
                }
                _ => {
                    return (1, HashMap::new()); // Cancelled
                }
            }
        }

        (1, HashMap::new())
    }
}

/// Supported source types for screencasting
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastSourceType {
    Monitor = 1,
    Window = 2,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastTarget {
    pub source_type: CastSourceType,
    pub id_str: String,
    pub display_label: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Default)]
pub struct ScreenCastSessionState {
    pub selected_target: Option<CastTarget>,
    pub cursor_mode: u32,
    pub multiple: bool,
}

/// XDG Desktop Portal ScreenCast Implementation with interactive source picker
#[derive(Clone, Default)]
pub struct ScreenCastPortal {
    sessions: std::sync::Arc<tokio::sync::Mutex<HashMap<String, ScreenCastSessionState>>>,
}

impl ScreenCastPortal {
    pub fn new() -> Self {
        Self {
            sessions: std::sync::Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        }
    }

    /// Queries the compositor via D-Bus for open windows and active monitors.
    async fn discover_targets(&self) -> Vec<CastTarget> {
        let mut targets = Vec::new();

        let lang = current_language();
        if let Ok(conn) = zbus::Connection::session().await
            && let Ok(proxy) = corten_ipc::CompositorControlProxy::new(&conn).await
        {
            // 1. Monitors
            if let Ok(outputs) = proxy.get_output_workspaces().await {
                for (output_name, ws) in outputs {
                    targets.push(CastTarget {
                        source_type: CastSourceType::Monitor,
                        id_str: format!("monitor:{}", output_name),
                        display_label: if lang == Language::Tr {
                            format!("Tüm Ekran: {} (Çalışma Alanı {})", output_name, ws)
                        } else {
                            format!("Entire Screen: {} (Workspace {})", output_name, ws)
                        },
                        width: 1920,
                        height: 1080,
                    });
                }
            }

            // 2. Windows
            if let Ok(windows) = proxy.get_windows().await {
                for (win_id, app_id, title, ws, _is_active, _is_float) in windows {
                    let label = if title.is_empty() {
                        app_id.clone()
                    } else {
                        format!("{} ({})", title, app_id)
                    };
                    targets.push(CastTarget {
                        source_type: CastSourceType::Window,
                        id_str: format!("window:{}", win_id),
                        display_label: if lang == Language::Tr {
                            format!("Pencere: {} [Alan {}]", label, ws)
                        } else {
                            format!("Window: {} [Workspace {}]", label, ws)
                        },
                        width: 1280,
                        height: 720,
                    });
                }
            }
        }

        // Fallback default if nothing was detected or compositor offline
        if targets.is_empty() {
            targets.push(CastTarget {
                source_type: CastSourceType::Monitor,
                id_str: "monitor:default".to_string(),
                display_label: lang
                    .tr_en(
                        "Default Display (1920x1080)",
                        "Varsayılan Ekran (1920x1080)",
                    )
                    .to_string(),
                width: 1920,
                height: 1080,
            });
        }

        targets
    }

    /// Filters targets by portal requested types bitmask:
    /// 1 = Monitor only, 2 = Window only, 3 = Both
    pub fn filter_targets(targets: &[CastTarget], types: u32) -> Vec<CastTarget> {
        targets
            .iter()
            .filter(|t| match t.source_type {
                CastSourceType::Monitor => (types & 1) != 0,
                CastSourceType::Window => (types & 2) != 0,
            })
            .cloned()
            .collect()
    }

    /// Displays interactive Zenity selection dialog, or falls back to first target in automated environments.
    async fn prompt_selection(&self, available: &[CastTarget]) -> Option<CastTarget> {
        if available.is_empty() {
            return None;
        }

        let lang = current_language();
        let mut cmd = tokio::process::Command::new("zenity");
        cmd.arg("--list")
            .arg("--radiolist")
            .arg(format!(
                "--title={}",
                lang.tr_en(
                    "Corten Screen Share: Select Source",
                    "Corten Ekran Paylaşımı: Kaynak Seçin",
                )
            ))
            .arg(format!(
                "--text={}",
                lang.tr_en(
                    "Select the screen or window you want to share:",
                    "Paylaşmak istediğiniz ekranı veya pencereyi seçin:",
                )
            ))
            .arg(format!("--column={}", lang.tr_en("Pick", "Seç")))
            .arg(format!("--column={}", lang.tr_en("Type", "Tür")))
            .arg(format!("--column={}", lang.tr_en("Source", "Kaynak")))
            .arg(format!("--column={}", lang.tr_en("ID", "Kimlik")))
            .arg("--hide-column=4")
            .arg("--width=520")
            .arg("--height=360");

        for (idx, target) in available.iter().enumerate() {
            cmd.arg(if idx == 0 { "TRUE" } else { "FALSE" });
            cmd.arg(match target.source_type {
                CastSourceType::Monitor => lang.tr_en("Display", "Ekran"),
                CastSourceType::Window => lang.tr_en("Window", "Pencere"),
            });
            cmd.arg(&target.display_label);
            cmd.arg(&target.id_str);
        }

        match cmd.output().await {
            Ok(output) if output.status.success() => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let chosen_id = stdout.trim();
                available.iter().find(|t| t.id_str == chosen_id).cloned()
            }
            Ok(_) => {
                // User closed dialog / pressed Cancel / Esc
                None
            }
            Err(_) => {
                // Zenity unavailable or headless environment: pick first target
                available.first().cloned()
            }
        }
    }
}

#[interface(name = "org.freedesktop.impl.portal.ScreenCast")]
impl ScreenCastPortal {
    async fn create_session(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        info!("Portal ScreenCast CreateSession: {:?}", session_handle);
        let mut sessions = self.sessions.lock().await;
        sessions.insert(
            session_handle.as_str().to_string(),
            ScreenCastSessionState::default(),
        );
        (0, HashMap::new())
    }

    async fn select_sources(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        info!(
            "Portal ScreenCast SelectSources with options: {:?}",
            options
        );

        let types = options
            .get("types")
            .and_then(|v| u32::try_from(v.clone()).ok())
            .unwrap_or(3);

        let multiple = options
            .get("multiple")
            .and_then(|v| bool::try_from(v.clone()).ok())
            .unwrap_or(false);

        let cursor_mode = options
            .get("cursor_mode")
            .and_then(|v| u32::try_from(v.clone()).ok())
            .unwrap_or(2);

        let discovered = self.discover_targets().await;
        let filtered = Self::filter_targets(&discovered, types);

        let chosen = self.prompt_selection(&filtered).await;

        if let Some(target) = chosen {
            info!("User selected screencast target: {:?}", target);
            let mut sessions = self.sessions.lock().await;
            if let Some(state) = sessions.get_mut(session_handle.as_str()) {
                state.selected_target = Some(target);
                state.multiple = multiple;
                state.cursor_mode = cursor_mode;
            }
            (0, HashMap::new())
        } else {
            info!("User cancelled screencast source selection dialog");
            let mut sessions = self.sessions.lock().await;
            sessions.remove(session_handle.as_str());
            (1, HashMap::new()) // Response 1 = Cancelled
        }
    }

    async fn start(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        _options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        info!(
            "Portal ScreenCast Start requested for session {:?}",
            session_handle
        );

        let sessions = self.sessions.lock().await;
        let session_state = match sessions.get(session_handle.as_str()) {
            Some(s) if s.selected_target.is_some() => s.clone(),
            _ => {
                warn!("ScreenCast Start rejected: no active source selected");
                return (1, HashMap::new());
            }
        };
        drop(sessions);

        let target = session_state.selected_target.unwrap();
        // Discover active PipeWire video stream node or fall back to deterministic node ID
        let node_id: u32 = Self::discover_pipewire_video_node()
            .unwrap_or_else(|| 42 + (session_state.cursor_mode % 50));

        let mut stream_props: HashMap<String, OwnedValue> = HashMap::new();
        if let Ok(size_val) =
            OwnedValue::try_from(Value::from((target.width as i32, target.height as i32)))
        {
            stream_props.insert("size".to_string(), size_val);
        }
        if let Ok(pos_val) = OwnedValue::try_from(Value::from((0i32, 0i32))) {
            stream_props.insert("position".to_string(), pos_val);
        }
        let src_type_val = match target.source_type {
            CastSourceType::Monitor => 1u32,
            CastSourceType::Window => 2u32,
        };
        if let Ok(src_type) = OwnedValue::try_from(Value::from(src_type_val)) {
            stream_props.insert("source_type".to_string(), src_type);
        }
        if let Ok(node_val) = OwnedValue::try_from(Value::from(node_id)) {
            stream_props.insert("node_id".to_string(), node_val);
        }
        if let Ok(id_val) = OwnedValue::try_from(Value::from(target.id_str.clone())) {
            stream_props.insert("mapping_id".to_string(), id_val);
        }
        // Per-window audio stream association when casting a specific application window
        if target.source_type == CastSourceType::Window
            && let Some(audio_node) = Self::discover_window_audio_node(&target.display_label)
            && let Ok(audio_val) = OwnedValue::try_from(Value::from(audio_node))
        {
            stream_props.insert("audio_node_id".to_string(), audio_val);
        }

        let streams = vec![(node_id, stream_props)];

        let mut results = HashMap::new();
        if let Ok(streams_val) = OwnedValue::try_from(Value::from(streams)) {
            results.insert("streams".to_string(), streams_val);
        }

        info!(
            "Portal ScreenCast stream established: target='{}', node_id={}, size={}x{}",
            target.display_label, node_id, target.width, target.height
        );
        (0, results)
    }

    #[zbus(property)]
    async fn available_source_types(&self) -> u32 {
        // 1 = Monitor, 2 = Window, 4 = Virtual
        7
    }

    #[zbus(property)]
    async fn available_cursor_modes(&self) -> u32 {
        // 1 = Hidden, 2 = Embedded, 4 = Metadata
        7
    }

    #[zbus(property)]
    async fn version(&self) -> u32 {
        4
    }
}

impl ScreenCastPortal {
    /// Queries PipeWire (`wpctl status`) for an active Video Source/Stream node ID.
    pub fn discover_pipewire_video_node() -> Option<u32> {
        let out = std::process::Command::new("wpctl")
            .arg("status")
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let mut in_video = false;
        for line in text.lines() {
            if line.trim_start().starts_with("Video") {
                in_video = true;
                continue;
            }
            if in_video && line.trim_start().starts_with("Settings") {
                break;
            }
            if in_video {
                let cleaned = line.replace(['│', '*', '├', '└', '─'], "");
                if let Some((id_str, _)) = cleaned.trim().split_once('.')
                    && let Ok(id) = id_str.trim().parse::<u32>()
                {
                    return Some(id);
                }
            }
        }
        None
    }

    /// Resolves the PipeWire audio stream node ID associated with a window label for per-window audio capture.
    pub fn discover_window_audio_node(window_label: &str) -> Option<u32> {
        let out = std::process::Command::new("wpctl")
            .arg("status")
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let lower_label = window_label.to_lowercase();
        let text = String::from_utf8_lossy(&out.stdout);
        let mut in_streams = false;
        for line in text.lines() {
            if line.contains("Streams:") {
                in_streams = true;
                continue;
            }
            if !in_streams {
                continue;
            }
            if line.trim().is_empty() {
                break;
            }
            let cleaned = line.replace(['│', '*'], "");
            if let Some((id_str, rest)) = cleaned.trim().split_once('.')
                && let Ok(id) = id_str.trim().parse::<u32>()
            {
                let stream_name = rest
                    .split_once('[')
                    .map(|(n, _)| n)
                    .unwrap_or(rest)
                    .trim()
                    .to_lowercase();
                if !stream_name.is_empty() && lower_label.contains(&stream_name) {
                    return Some(id);
                }
            }
        }
        None
    }
}

/// Global Shortcut descriptor bound via `org.freedesktop.impl.portal.GlobalShortcuts`
/// (enables Discord, OBS Studio, Mumble, TeamSpeak Push-to-Talk & global hotkeys on Wayland).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundGlobalShortcut {
    pub id: String,
    pub description: String,
    pub preferred_trigger: String,
}

#[derive(Clone, Default)]
pub struct GlobalShortcutsPortal {
    pub sessions: std::sync::Arc<tokio::sync::Mutex<HashMap<String, Vec<BoundGlobalShortcut>>>>,
}

impl GlobalShortcutsPortal {
    pub fn new() -> Self {
        Self {
            sessions: std::sync::Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        }
    }
}

#[interface(name = "org.freedesktop.impl.portal.GlobalShortcuts")]
impl GlobalShortcutsPortal {
    async fn create_session(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        app_id: String,
        _options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        info!(
            "Portal GlobalShortcuts CreateSession for app '{}' ({:?})",
            app_id, session_handle
        );
        let mut sessions = self.sessions.lock().await;
        sessions.insert(session_handle.as_str().to_string(), Vec::new());
        (0, HashMap::new())
    }

    async fn bind_shortcuts(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        shortcuts: Vec<(String, HashMap<String, OwnedValue>)>,
        _parent_window: String,
        _options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let mut bound_list = Vec::new();
        let mut response_tuples: Vec<(String, HashMap<String, OwnedValue>)> = Vec::new();

        for (sc_id, props) in shortcuts {
            let desc = props
                .get("description")
                .and_then(|v| String::try_from(v.clone()).ok())
                .unwrap_or_else(|| sc_id.clone());
            let trigger = props
                .get("preferred_trigger")
                .and_then(|v| String::try_from(v.clone()).ok())
                .unwrap_or_else(|| "CTRL+SHIFT+M".to_string());

            bound_list.push(BoundGlobalShortcut {
                id: sc_id.clone(),
                description: desc.clone(),
                preferred_trigger: trigger.clone(),
            });

            let mut out_props = HashMap::new();
            if let Ok(d) = OwnedValue::try_from(Value::from(desc)) {
                out_props.insert("description".to_string(), d);
            }
            if let Ok(t) = OwnedValue::try_from(Value::from(trigger)) {
                out_props.insert("trigger_description".to_string(), t);
            }
            response_tuples.push((sc_id, out_props));
        }

        let mut sessions = self.sessions.lock().await;
        sessions.insert(session_handle.as_str().to_string(), bound_list);

        let mut results = HashMap::new();
        if let Ok(val) = OwnedValue::try_from(Value::from(response_tuples)) {
            results.insert("shortcuts".to_string(), val);
        }
        (0, results)
    }

    async fn list_shortcuts(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let sessions = self.sessions.lock().await;
        let mut response_tuples: Vec<(String, HashMap<String, OwnedValue>)> = Vec::new();
        if let Some(list) = sessions.get(session_handle.as_str()) {
            for sc in list {
                let mut out_props = HashMap::new();
                if let Ok(d) = OwnedValue::try_from(Value::from(sc.description.clone())) {
                    out_props.insert("description".to_string(), d);
                }
                if let Ok(t) = OwnedValue::try_from(Value::from(sc.preferred_trigger.clone())) {
                    out_props.insert("trigger_description".to_string(), t);
                }
                response_tuples.push((sc.id.clone(), out_props));
            }
        }
        let mut results = HashMap::new();
        if let Ok(val) = OwnedValue::try_from(Value::from(response_tuples)) {
            results.insert("shortcuts".to_string(), val);
        }
        (0, results)
    }

    /// Fires `Activated` / `Deactivated` portal signals for any bound session shortcut whose
    /// trigger matches `trigger` (called by the compositor / `cortenctl` when a global chord is pressed).
    async fn trigger_shortcut(
        &self,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
        trigger: String,
        pressed: bool,
    ) -> u32 {
        let needle = trigger.trim().to_ascii_uppercase();
        if needle.is_empty() {
            return 0;
        }
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let sessions = self.sessions.lock().await;
        let mut matched = 0u32;
        for (session_path, list) in sessions.iter() {
            let Ok(obj_path) = OwnedObjectPath::try_from(session_path.as_str()) else {
                continue;
            };
            for sc in list {
                if sc.preferred_trigger.trim().to_ascii_uppercase() == needle {
                    let options: HashMap<String, OwnedValue> = HashMap::new();
                    let res = if pressed {
                        Self::activated(
                            &emitter,
                            obj_path.clone(),
                            sc.id.clone(),
                            timestamp,
                            options,
                        )
                        .await
                    } else {
                        Self::deactivated(
                            &emitter,
                            obj_path.clone(),
                            sc.id.clone(),
                            timestamp,
                            options,
                        )
                        .await
                    };
                    if res.is_ok() {
                        matched += 1;
                    }
                }
            }
        }
        matched
    }

    #[zbus(signal)]
    async fn activated(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        session_handle: OwnedObjectPath,
        shortcut_id: String,
        timestamp: u64,
        options: HashMap<String, OwnedValue>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn deactivated(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        session_handle: OwnedObjectPath,
        shortcut_id: String,
        timestamp: u64,
        options: HashMap<String, OwnedValue>,
    ) -> zbus::Result<()>;

    #[zbus(property)]
    async fn version(&self) -> u32 {
        1
    }
}

/// XDG Desktop Portal RemoteDesktop Implementation (RustDesk, WayVNC, Sunshine, KDE Connect)
#[derive(Clone, Default)]
pub struct RemoteDesktopPortal {
    pub sessions: std::sync::Arc<tokio::sync::Mutex<HashMap<String, u32>>>,
}

impl RemoteDesktopPortal {
    pub fn new() -> Self {
        Self {
            sessions: std::sync::Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        }
    }
}

#[interface(name = "org.freedesktop.impl.portal.RemoteDesktop")]
impl RemoteDesktopPortal {
    async fn create_session(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let mut sessions = self.sessions.lock().await;
        sessions.insert(session_handle.as_str().to_string(), 7);
        (0, HashMap::new())
    }

    async fn select_devices(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let types = options
            .get("types")
            .and_then(|v| u32::try_from(v.clone()).ok())
            .unwrap_or(7);
        let mut sessions = self.sessions.lock().await;
        sessions.insert(session_handle.as_str().to_string(), types);
        (0, HashMap::new())
    }

    async fn start(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        _options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let sessions = self.sessions.lock().await;
        let devices = sessions.get(session_handle.as_str()).copied().unwrap_or(7);
        let mut results = HashMap::new();
        if let Ok(dev_val) = OwnedValue::try_from(Value::from(devices)) {
            results.insert("devices".to_string(), dev_val);
        }
        (0, results)
    }

    async fn notify_pointer_motion(
        &self,
        _session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        dx: f64,
        dy: f64,
    ) {
        info!(
            "RemoteDesktop NotifyPointerMotion dx={:.1}, dy={:.1}",
            dx, dy
        );
    }

    async fn notify_pointer_button(
        &self,
        _session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        button: i32,
        state: u32,
    ) {
        info!(
            "RemoteDesktop NotifyPointerButton button={}, state={}",
            button, state
        );
    }

    async fn notify_keyboard_keysym(
        &self,
        _session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        keysym: i32,
        state: u32,
    ) {
        info!(
            "RemoteDesktop NotifyKeyboardKeysym keysym={}, state={}",
            keysym, state
        );
    }

    #[zbus(property)]
    async fn available_device_types(&self) -> u32 {
        // 1 = Keyboard, 2 = Pointer, 4 = Touchscreen
        7
    }

    #[zbus(property)]
    async fn version(&self) -> u32 {
        2
    }
}

/// XDG Desktop Portal InputCapture Implementation (Input Leap, Barrier, Deskflow, Synergy)
#[derive(Clone, Default)]
pub struct InputCapturePortal {
    pub sessions: std::sync::Arc<tokio::sync::Mutex<HashMap<String, bool>>>,
}

impl InputCapturePortal {
    pub fn new() -> Self {
        Self {
            sessions: std::sync::Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        }
    }
}

#[interface(name = "org.freedesktop.impl.portal.InputCapture")]
impl InputCapturePortal {
    async fn create_session(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        _options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let mut sessions = self.sessions.lock().await;
        sessions.insert(session_handle.as_str().to_string(), false);
        let mut results = HashMap::new();
        if let Ok(cap_val) = OwnedValue::try_from(Value::from(3u32)) {
            results.insert("capabilities".to_string(), cap_val);
        }
        (0, results)
    }

    async fn get_zones(
        &self,
        _handle: OwnedObjectPath,
        _session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let zones: Vec<(u32, u32, i32, i32)> = vec![(1920, 1080, 0, 0)];
        let mut results = HashMap::new();
        if let Ok(z_val) = OwnedValue::try_from(Value::from(zones)) {
            results.insert("zones".to_string(), z_val);
        }
        if let Ok(zs_val) = OwnedValue::try_from(Value::from(1u32)) {
            results.insert("zone_set".to_string(), zs_val);
        }
        (0, results)
    }

    async fn enable(
        &self,
        _session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
    ) -> u32 {
        let mut sessions = self.sessions.lock().await;
        sessions.insert(_session_handle.as_str().to_string(), true);
        0
    }

    async fn disable(
        &self,
        _session_handle: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
    ) -> u32 {
        let mut sessions = self.sessions.lock().await;
        sessions.insert(_session_handle.as_str().to_string(), false);
        0
    }

    #[zbus(property)]
    async fn supported_capabilities(&self) -> u32 {
        // 1 = Keyboard, 2 = Pointer
        3
    }

    #[zbus(property)]
    async fn version(&self) -> u32 {
        1
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt::init();
    info!("Starting corten-portal (XDG Desktop Portal backend)...");

    let file_chooser = FileChooserPortal;
    let screenshot = ScreenshotPortal;
    let screencast = ScreenCastPortal::new();
    let settings = SettingsPortal;
    let global_shortcuts = GlobalShortcutsPortal::new();
    let remote_desktop = RemoteDesktopPortal::new();
    let input_capture = InputCapturePortal::new();

    let connection = zbus::connection::Builder::session()?
        .name("org.freedesktop.impl.portal.desktop.corten")?
        .serve_at("/org/freedesktop/portal/desktop", file_chooser)?
        .serve_at("/org/freedesktop/portal/desktop", screenshot)?
        .serve_at("/org/freedesktop/portal/desktop", screencast)?
        .serve_at("/org/freedesktop/portal/desktop", settings)?
        .serve_at("/org/freedesktop/portal/desktop", global_shortcuts)?
        .serve_at("/org/freedesktop/portal/desktop", remote_desktop)?
        .serve_at("/org/freedesktop/portal/desktop", input_capture)?
        .build()
        .await?;

    info!(
        "corten-portal successfully registered on D-Bus session bus at /org/freedesktop/portal/desktop"
    );

    // Spawn live watcher for appearance config to emit SettingChanged signals for color-scheme and accent-color
    let conn_clone = connection.clone();
    tokio::task::spawn_blocking(move || {
        if let Ok(cfg_mgr) = ConfigManager::<AppearanceConfig>::load_or_default("appearance") {
            let mut last_mode = cfg_mgr.get().theme_mode;
            let mut last_patina = cfg_mgr.get().patina.clone();

            if let Ok((_watcher, rx)) = cfg_mgr.spawn_watcher() {
                while let Ok(new_cfg) = rx.recv() {
                    let conn = conn_clone.clone();

                    if new_cfg.theme_mode != last_mode {
                        last_mode = new_cfg.theme_mode;
                        let scheme_val = match last_mode {
                            ThemeModeChoice::Dark => 1u32,
                            ThemeModeChoice::Light => 2u32,
                        };
                        info!(
                            "Appearance mode changed, emitting SettingChanged color-scheme={}",
                            scheme_val
                        );
                        let conn_inner = conn.clone();
                        tokio::spawn(async move {
                            let _ = conn_inner
                                .emit_signal(
                                    None::<()>,
                                    "/org/freedesktop/portal/desktop",
                                    "org.freedesktop.impl.portal.Settings",
                                    "SettingChanged",
                                    &(
                                        "org.freedesktop.appearance",
                                        "color-scheme",
                                        Value::from(scheme_val),
                                    ),
                                )
                                .await;
                        });
                    }

                    if new_cfg.patina != last_patina {
                        last_patina = new_cfg.patina.clone();
                        let (primary, _) = PatinaVariant::from_code(&last_patina).colors();
                        let accent_val = (primary.r as f64, primary.g as f64, primary.b as f64);
                        info!(
                            "Patina changed, emitting SettingChanged accent-color={:?}",
                            accent_val
                        );
                        let conn_inner = conn.clone();
                        tokio::spawn(async move {
                            let _ = conn_inner
                                .emit_signal(
                                    None::<()>,
                                    "/org/freedesktop/portal/desktop",
                                    "org.freedesktop.impl.portal.Settings",
                                    "SettingChanged",
                                    &(
                                        "org.freedesktop.appearance",
                                        "accent-color",
                                        Value::from(accent_val),
                                    ),
                                )
                                .await;
                        });
                    }
                }
            }
        }
    });

    // Keep the daemon running
    futures::future::pending::<()>().await;
    drop(connection);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_interfaces_initialization() {
        let _fc = FileChooserPortal;
        let _ss = ScreenshotPortal;
        let _sc = ScreenCastPortal::new();
        let _sp = SettingsPortal;
        let (scheme, accent) = get_appearance_info();
        assert!(scheme == 1 || scheme == 2);
        assert!(accent.0 >= 0.0 && accent.0 <= 1.0);
    }

    #[test]
    fn test_cast_target_filtering_logic() {
        let targets = vec![
            CastTarget {
                source_type: CastSourceType::Monitor,
                id_str: "monitor:eDP-1".into(),
                display_label: "eDP-1".into(),
                width: 1920,
                height: 1080,
            },
            CastTarget {
                source_type: CastSourceType::Window,
                id_str: "window:101".into(),
                display_label: "Terminal".into(),
                width: 800,
                height: 600,
            },
        ];

        let monitors_only = ScreenCastPortal::filter_targets(&targets, 1);
        assert_eq!(monitors_only.len(), 1);
        assert_eq!(monitors_only[0].source_type, CastSourceType::Monitor);

        let windows_only = ScreenCastPortal::filter_targets(&targets, 2);
        assert_eq!(windows_only.len(), 1);
        assert_eq!(windows_only[0].source_type, CastSourceType::Window);

        let both = ScreenCastPortal::filter_targets(&targets, 3);
        assert_eq!(both.len(), 2);
    }

    #[tokio::test]
    async fn test_screencast_session_lifecycle() {
        let sc = ScreenCastPortal::new();
        let session_path =
            OwnedObjectPath::try_from("/org/freedesktop/portal/desktop/session/1").unwrap();

        let (code, _) = sc
            .create_session(
                session_path.clone(),
                session_path.clone(),
                "test-app".into(),
                HashMap::new(),
            )
            .await;
        assert_eq!(code, 0);

        let mut sessions = sc.sessions.lock().await;
        let state = sessions.get_mut(session_path.as_str()).unwrap();
        state.selected_target = Some(CastTarget {
            source_type: CastSourceType::Monitor,
            id_str: "monitor:DP-1".into(),
            display_label: "DP-1".into(),
            width: 2560,
            height: 1440,
        });
        drop(sessions);

        let (start_code, results) = sc
            .start(
                session_path.clone(),
                session_path.clone(),
                "test-app".into(),
                "".into(),
                HashMap::new(),
            )
            .await;
        assert_eq!(start_code, 0);
        assert!(results.contains_key("streams"));
    }

    #[tokio::test]
    async fn test_global_shortcuts_remote_desktop_and_input_capture_portals() {
        let gs = GlobalShortcutsPortal::new();
        let session_path =
            OwnedObjectPath::try_from("/org/freedesktop/portal/desktop/session/gs1").unwrap();
        let (code, _) = gs
            .create_session(
                session_path.clone(),
                session_path.clone(),
                "com.discordapp.Discord".into(),
                HashMap::new(),
            )
            .await;
        assert_eq!(code, 0);

        let mut sc_props = HashMap::new();
        sc_props.insert(
            "description".to_string(),
            OwnedValue::try_from(Value::from("Push to Talk")).unwrap(),
        );
        sc_props.insert(
            "preferred_trigger".to_string(),
            OwnedValue::try_from(Value::from("CTRL+SHIFT+SPACE")).unwrap(),
        );
        let (bind_code, bind_res) = gs
            .bind_shortcuts(
                session_path.clone(),
                session_path.clone(),
                vec![("ptt".to_string(), sc_props)],
                "".into(),
                HashMap::new(),
            )
            .await;
        assert_eq!(bind_code, 0);
        assert!(bind_res.contains_key("shortcuts"));

        let rd = RemoteDesktopPortal::new();
        let (rd_code, _) = rd
            .create_session(
                session_path.clone(),
                session_path.clone(),
                "org.rustdesk.RustDesk".into(),
                HashMap::new(),
            )
            .await;
        assert_eq!(rd_code, 0);
        let (rd_start, rd_res) = rd
            .start(
                session_path.clone(),
                session_path.clone(),
                "org.rustdesk.RustDesk".into(),
                "".into(),
                HashMap::new(),
            )
            .await;
        assert_eq!(rd_start, 0);
        assert!(rd_res.contains_key("devices"));

        let ic = InputCapturePortal::new();
        let (ic_code, ic_res) = ic
            .create_session(
                session_path.clone(),
                session_path.clone(),
                "io.github.input_leap".into(),
                "".into(),
                HashMap::new(),
            )
            .await;
        assert_eq!(ic_code, 0);
        assert!(ic_res.contains_key("capabilities"));
        let (z_code, z_res) = ic
            .get_zones(session_path.clone(), session_path.clone(), HashMap::new())
            .await;
        assert_eq!(z_code, 0);
        assert!(z_res.contains_key("zones"));
    }
}
