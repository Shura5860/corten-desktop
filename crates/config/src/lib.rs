//! # Corten Config (`corten-config`)
//!
//! Standardized configuration loader, serializer, and live file watcher
//! for Corten Desktop components.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tracing::{debug, error, info, warn};

#[derive(Error, Debug)]
pub enum ConfigError {
    #[error("XDG config directory could not be determined")]
    NoConfigDir,
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("TOML serialization error: {0}")]
    Serialize(#[from] toml::ser::Error),
    #[error("TOML deserialization error: {0}")]
    Deserialize(#[from] toml::de::Error),
    #[error("File watcher error: {0}")]
    Watch(#[from] notify::Error),
}

/// Helper function to resolve the standard config path for a component:
/// `~/.config/corten/<component_name>.toml`
pub fn get_config_path(component_name: &str) -> Result<PathBuf, ConfigError> {
    let base_dirs = directories::BaseDirs::new().ok_or(ConfigError::NoConfigDir)?;
    let mut path = base_dirs.config_dir().to_path_buf();
    path.push("corten");
    path.push(format!("{}.toml", component_name));
    Ok(path)
}

/// Validates that a configuration file is securely protected against unauthorized modification
/// by checking that it is not group- or world-writable (`0o022`).
pub fn is_secure_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            let mode = meta.permissions().mode();
            if mode & 0o022 != 0 {
                return false;
            }
        }
    }
    true
}

static ATOMIC_TMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn atomic_write_file(path: &Path, contents: &str) -> Result<(), ConfigError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.toml");
    let seq = ATOMIC_TMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp_path = parent.join(format!(".{file_name}.tmp.{}.{seq}", std::process::id()));
    fs::write(&tmp_path, contents)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    Ok(())
}

/// Generic configuration manager supporting typed load, save, and live watch
pub struct ConfigManager<T: Serialize + DeserializeOwned + Default + Clone + Send + 'static> {
    path: PathBuf,
    current: T,
}

impl<T: Serialize + DeserializeOwned + Default + Clone + Send + 'static> ConfigManager<T> {
    /// Loads configuration from file; if file does not exist, writes default config and returns it.
    pub fn load_or_default(component_name: &str) -> Result<Self, ConfigError> {
        let path = get_config_path(component_name)?;
        Self::load_or_default_from_path(&path)
    }

    /// Loads configuration from a specific path
    pub fn load_or_default_from_path(path: &Path) -> Result<Self, ConfigError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
            }
        }

        let current = if path.exists() {
            debug!("Loading configuration from {:?}", path);
            let contents = fs::read_to_string(path)?;
            match toml::from_str(&contents) {
                Ok(cfg) => cfg,
                Err(err) => {
                    warn!(
                        "Failed to parse config file {:?}: {}. Returning in-memory defaults without overwriting file.",
                        path, err
                    );
                    T::default()
                }
            }
        } else {
            info!(
                "Config file {:?} not found. Creating default configuration.",
                path
            );
            let default_cfg = T::default();
            let serialized = toml::to_string_pretty(&default_cfg)?;
            atomic_write_file(path, &serialized)?;
            default_cfg
        };

        Ok(Self {
            path: path.to_path_buf(),
            current,
        })
    }

    /// Returns a reference to the currently loaded configuration
    pub fn get(&self) -> &T {
        &self.current
    }

    /// Saves the current configuration to disk atomically
    pub fn save(&self) -> Result<(), ConfigError> {
        let serialized = toml::to_string_pretty(&self.current)?;
        atomic_write_file(&self.path, &serialized)?;
        info!("Saved configuration to {:?}", self.path);
        Ok(())
    }

    /// Updates the configuration in memory and writes it to disk
    pub fn update(&mut self, new_config: T) -> Result<(), ConfigError> {
        self.current = new_config;
        self.save()
    }

    /// Spawns a background file watcher and returns a receiver channel that emits updated config instances
    pub fn spawn_watcher(&self) -> Result<(RecommendedWatcher, Receiver<T>), ConfigError> {
        let (tx, rx) = channel();
        let path = self.path.clone();

        let mut watcher = RecommendedWatcher::new(
            move |res: Result<Event, notify::Error>| match res {
                Ok(event) => {
                    let touches_target =
                        event.paths.is_empty() || event.paths.iter().any(|p| p == &path);
                    if touches_target
                        && matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_))
                    {
                        debug!("Config file modified: {:?}", path);
                        // Brief pause to prevent reading while writer is flushing
                        std::thread::sleep(Duration::from_millis(50));
                        if let Ok(contents) = fs::read_to_string(&path) {
                            match toml::from_str::<T>(&contents) {
                                Ok(new_cfg) => {
                                    let _ = tx.send(new_cfg);
                                }
                                Err(err) => {
                                    error!("Failed to reload config on change: {}", err);
                                }
                            }
                        }
                    }
                }
                Err(e) => error!("File watch error: {}", e),
            },
            Config::default().with_poll_interval(Duration::from_secs(1)),
        )?;

        if let Some(parent) = self.path.parent() {
            watcher.watch(parent, RecursiveMode::NonRecursive)?;
        } else {
            watcher.watch(&self.path, RecursiveMode::NonRecursive)?;
        }
        info!(
            "Watching configuration file {:?} for live changes",
            self.path
        );
        Ok((watcher, rx))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeModeChoice {
    #[default]
    Dark,
    Light,
}

fn default_language() -> String {
    "en".to_string()
}

fn default_patina() -> String {
    "rust".to_string()
}

fn default_density() -> String {
    "comfortable".to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme_mode: ThemeModeChoice,
    pub accent_color: String,
    pub font_family: String,
    pub font_size: u16,
    pub wallpaper_path: String,
    pub blur_radius: u32,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_patina")]
    pub patina: String,
    #[serde(default = "default_density")]
    pub density: String,
    #[serde(default)]
    pub secondary_wallpaper_path: String,
    #[serde(default)]
    pub live_wallpaper_shader: bool,
    #[serde(default)]
    pub desktop_icons_enabled: bool,
    #[serde(default = "default_window_corner_radius")]
    pub window_corner_radius: u16,
    #[serde(default = "default_window_gap")]
    pub window_gap: i32,
    #[serde(default = "default_window_border_style")]
    pub window_border_style: String,
    #[serde(default = "default_auto")]
    pub icon_theme: String,
    #[serde(default = "default_auto")]
    pub cursor_theme: String,
    #[serde(default = "default_cursor_size")]
    pub cursor_size: u32,
    #[serde(default = "default_titlebar_buttons_layout")]
    pub titlebar_buttons_layout: String,
}

fn default_window_corner_radius() -> u16 {
    10
}

fn default_window_gap() -> i32 {
    12
}

fn default_window_border_style() -> String {
    "subtle".to_string()
}

fn default_auto() -> String {
    "auto".to_string()
}

fn default_cursor_size() -> u32 {
    24
}

fn default_titlebar_buttons_layout() -> String {
    "right".to_string()
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme_mode: ThemeModeChoice::Dark,
            accent_color: "#DE6B48".to_string(), // Corten Rust
            font_family: "Inter".to_string(),
            font_size: 14,
            wallpaper_path: "".to_string(),
            blur_radius: 24,
            language: default_language(),
            patina: default_patina(),
            density: default_density(),
            secondary_wallpaper_path: String::new(),
            live_wallpaper_shader: false,
            desktop_icons_enabled: false,
            window_corner_radius: default_window_corner_radius(),
            window_gap: default_window_gap(),
            window_border_style: default_window_border_style(),
            icon_theme: default_auto(),
            cursor_theme: default_auto(),
            cursor_size: default_cursor_size(),
            titlebar_buttons_layout: default_titlebar_buttons_layout(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputSettingsConfig {
    pub keyboard_layout: String,
    pub natural_scrolling: bool,
    pub tap_to_click: bool,
    pub pointer_speed: i32,
    pub remap_caps_to_ctrl: bool,
    pub virtual_keyboard_enabled: bool,
    pub swipe_3_fingers: String,
    pub swipe_4_fingers: String,
    pub tablet_pressure_curve: String,
    pub tablet_left_handed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum LayoutMode {
    #[default]
    Floating,
    MasterStack,
    Dwindle,
    Bsp,
    Scrollable,
    Monocle,
}

impl LayoutMode {
    pub fn next(self) -> Self {
        match self {
            Self::Floating => Self::MasterStack,
            Self::MasterStack => Self::Dwindle,
            Self::Dwindle => Self::Bsp,
            Self::Bsp => Self::Scrollable,
            Self::Scrollable => Self::Monocle,
            Self::Monocle => Self::Floating,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Floating => "Floating",
            Self::MasterStack => "Master-Stack",
            Self::Dwindle => "Dwindle (Spiral)",
            Self::Bsp => "BSP (Binary Split)",
            Self::Scrollable => "Scrollable (Horizontal Strip)",
            Self::Monocle => "Monocle (Single)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WindowRuleConfig {
    pub app_id: Option<String>,
    pub title: Option<String>,
    pub floating: Option<bool>,
    pub workspace: Option<usize>,
    pub fullscreen: Option<bool>,
    pub sticky: Option<bool>,
    pub scratchpad: Option<bool>,
    pub decoration_mode: Option<String>,
    pub opacity_percent: Option<u8>,
    pub blur: Option<bool>,
}

impl WindowRuleConfig {
    pub fn opacity_float(&self) -> Option<f32> {
        self.opacity_percent
            .map(|p| (p.clamp(10, 100) as f32) / 100.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CustomKeybindingConfig {
    pub name: String,
    pub chord: String,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeybindingsConfig {
    pub terminal: String,
    pub file_manager: String,
    pub task_manager: String,
    pub launcher: String,
    pub dashboard: String,
    pub settings: String,
    pub close_window: String,
    pub focus_next: String,
    pub focus_previous: String,
    pub decrease_master: String,
    pub increase_master: String,
    pub toggle_floating: String,
    pub cycle_layout: String,
    pub screenshot: String,
    pub move_next_output: String,
    pub move_previous_output: String,
    pub toggle_fullscreen: String,
    pub minimize: String,
    pub lock_screen: String,
    pub workspace_1: String,
    pub workspace_2: String,
    pub workspace_3: String,
    pub workspace_4: String,
    pub workspace_5: String,
    pub workspace_6: String,
    pub workspace_7: String,
    pub workspace_8: String,
    pub workspace_9: String,
    pub move_to_workspace_1: String,
    pub move_to_workspace_2: String,
    pub move_to_workspace_3: String,
    pub move_to_workspace_4: String,
    pub move_to_workspace_5: String,
    pub move_to_workspace_6: String,
    pub move_to_workspace_7: String,
    pub move_to_workspace_8: String,
    pub move_to_workspace_9: String,
    pub swap_next: String,
    pub swap_previous: String,
    pub swap_master: String,
    pub ai_assistant: String,
    pub power_menu: String,
    pub window_overview: String,
    pub cheat_sheet: String,
    pub snap_left: String,
    pub snap_right: String,
    pub snap_up: String,
    pub snap_down: String,
    pub split_horizontal: String,
    pub split_vertical: String,
    #[serde(default)]
    pub custom: Vec<CustomKeybindingConfig>,
}

impl Default for KeybindingsConfig {
    fn default() -> Self {
        Self {
            terminal: "Super+Return".into(),
            file_manager: "Super+E".into(),
            task_manager: "Super+Escape".into(),
            launcher: "Super+Space".into(),
            dashboard: "Super+A".into(),
            ai_assistant: "Super+Alt+Space".into(),
            power_menu: "Super+X".into(),
            window_overview: "Super+W".into(),
            cheat_sheet: "Super+slash".into(),
            snap_left: "Super+Left".into(),
            snap_right: "Super+Right".into(),
            snap_up: "Super+Up".into(),
            snap_down: "Super+Down".into(),
            split_horizontal: "Super+B".into(),
            split_vertical: "Super+V".into(),
            settings: "Super+I".into(),
            close_window: "Super+Q".into(),
            focus_next: "Super+J".into(),
            focus_previous: "Super+K".into(),
            decrease_master: "Super+H".into(),
            increase_master: "Super+L".into(),
            toggle_floating: "Super+Shift+Space".into(),
            cycle_layout: "Super+Tab".into(),
            screenshot: "Super+Shift+S".into(),
            move_next_output: "Super+Shift+Right".into(),
            move_previous_output: "Super+Shift+Left".into(),
            toggle_fullscreen: "Super+F".into(),
            minimize: "Super+M".into(),
            lock_screen: "Super+Ctrl+L".into(),
            workspace_1: "Super+1".into(),
            workspace_2: "Super+2".into(),
            workspace_3: "Super+3".into(),
            workspace_4: "Super+4".into(),
            workspace_5: "Super+5".into(),
            workspace_6: "Super+6".into(),
            workspace_7: "Super+7".into(),
            workspace_8: "Super+8".into(),
            workspace_9: "Super+9".into(),
            move_to_workspace_1: "Super+Shift+1".into(),
            move_to_workspace_2: "Super+Shift+2".into(),
            move_to_workspace_3: "Super+Shift+3".into(),
            move_to_workspace_4: "Super+Shift+4".into(),
            move_to_workspace_5: "Super+Shift+5".into(),
            move_to_workspace_6: "Super+Shift+6".into(),
            move_to_workspace_7: "Super+Shift+7".into(),
            move_to_workspace_8: "Super+Shift+8".into(),
            move_to_workspace_9: "Super+Shift+9".into(),
            swap_next: "Super+Shift+J".into(),
            swap_previous: "Super+Shift+K".into(),
            swap_master: "Super+Shift+Return".into(),
            custom: Vec::new(),
        }
    }
}

impl KeybindingsConfig {
    /// Parses a chord string like `"Super+Shift+S"` and checks if it matches the key event.
    pub fn matches_chord(
        chord: &str,
        key: &str,
        logo: bool,
        ctrl: bool,
        alt: bool,
        shift: bool,
    ) -> bool {
        let mut expected_logo = false;
        let mut expected_ctrl = false;
        let mut expected_alt = false;
        let mut expected_shift = false;
        let mut expected_key: Option<String> = None;
        for part in chord.split('+') {
            let normalized = part.trim().to_ascii_lowercase();
            match normalized.as_str() {
                "super" | "logo" | "meta" => expected_logo = true,
                "ctrl" | "control" => expected_ctrl = true,
                "alt" | "mod1" => expected_alt = true,
                "shift" => expected_shift = true,
                value if !value.is_empty() => expected_key = Some(value.to_string()),
                _ => {}
            }
        }
        expected_key == Some(key.to_ascii_lowercase())
            && expected_logo == logo
            && expected_ctrl == ctrl
            && expected_alt == alt
            && expected_shift == shift
    }

    /// Match a compositor key event against a named configured action.
    /// Chords use the stable human-readable form `Super+Shift+S`.
    pub fn matches(
        &self,
        action: &str,
        key: &str,
        logo: bool,
        ctrl: bool,
        alt: bool,
        shift: bool,
    ) -> bool {
        let Some(binding) = self.binding(action) else {
            return false;
        };
        Self::matches_chord(binding, key, logo, ctrl, alt, shift)
    }

    /// Returns the shell command of the first matching user-defined custom keybinding.
    pub fn match_custom_command(
        &self,
        key: &str,
        logo: bool,
        ctrl: bool,
        alt: bool,
        shift: bool,
    ) -> Option<&str> {
        self.custom.iter().find_map(|entry| {
            let cmd = entry.command.trim();
            if !cmd.is_empty() && Self::matches_chord(&entry.chord, key, logo, ctrl, alt, shift) {
                Some(cmd)
            } else {
                None
            }
        })
    }

    fn binding(&self, action: &str) -> Option<&str> {
        Some(match action {
            "terminal" => &self.terminal,
            "file_manager" => &self.file_manager,
            "task_manager" => &self.task_manager,
            "launcher" => &self.launcher,
            "dashboard" => &self.dashboard,
            "ai_assistant" => &self.ai_assistant,
            "settings" => &self.settings,
            "close_window" => &self.close_window,
            "focus_next" => &self.focus_next,
            "focus_previous" => &self.focus_previous,
            "decrease_master" => &self.decrease_master,
            "increase_master" => &self.increase_master,
            "toggle_floating" => &self.toggle_floating,
            "cycle_layout" => &self.cycle_layout,
            "screenshot" => &self.screenshot,
            "move_next_output" => &self.move_next_output,
            "move_previous_output" => &self.move_previous_output,
            "toggle_fullscreen" => &self.toggle_fullscreen,
            "minimize" => &self.minimize,
            "lock_screen" => &self.lock_screen,
            "workspace_1" => &self.workspace_1,
            "workspace_2" => &self.workspace_2,
            "workspace_3" => &self.workspace_3,
            "workspace_4" => &self.workspace_4,
            "workspace_5" => &self.workspace_5,
            "workspace_6" => &self.workspace_6,
            "workspace_7" => &self.workspace_7,
            "workspace_8" => &self.workspace_8,
            "workspace_9" => &self.workspace_9,
            "move_to_workspace_1" => &self.move_to_workspace_1,
            "move_to_workspace_2" => &self.move_to_workspace_2,
            "move_to_workspace_3" => &self.move_to_workspace_3,
            "move_to_workspace_4" => &self.move_to_workspace_4,
            "move_to_workspace_5" => &self.move_to_workspace_5,
            "move_to_workspace_6" => &self.move_to_workspace_6,
            "move_to_workspace_7" => &self.move_to_workspace_7,
            "move_to_workspace_8" => &self.move_to_workspace_8,
            "move_to_workspace_9" => &self.move_to_workspace_9,
            "swap_next" => &self.swap_next,
            "swap_previous" => &self.swap_previous,
            "swap_master" => &self.swap_master,
            "power_menu" => &self.power_menu,
            "window_overview" => &self.window_overview,
            "cheat_sheet" => &self.cheat_sheet,
            "snap_left" => &self.snap_left,
            "snap_right" => &self.snap_right,
            "snap_up" => &self.snap_up,
            "snap_down" => &self.snap_down,
            "split_horizontal" => &self.split_horizontal,
            "split_vertical" => &self.split_vertical,
            _ => return None,
        })
    }

    pub fn set_binding(&mut self, action: &str, chord: String) -> bool {
        let target = match action {
            "terminal" => &mut self.terminal,
            "file_manager" => &mut self.file_manager,
            "task_manager" => &mut self.task_manager,
            "launcher" => &mut self.launcher,
            "dashboard" => &mut self.dashboard,
            "ai_assistant" => &mut self.ai_assistant,
            "power_menu" => &mut self.power_menu,
            "window_overview" => &mut self.window_overview,
            "cheat_sheet" => &mut self.cheat_sheet,
            "settings" => &mut self.settings,
            "close_window" => &mut self.close_window,
            "focus_next" => &mut self.focus_next,
            "focus_previous" => &mut self.focus_previous,
            "decrease_master" => &mut self.decrease_master,
            "increase_master" => &mut self.increase_master,
            "toggle_floating" => &mut self.toggle_floating,
            "cycle_layout" => &mut self.cycle_layout,
            "screenshot" => &mut self.screenshot,
            "move_next_output" => &mut self.move_next_output,
            "move_previous_output" => &mut self.move_previous_output,
            "toggle_fullscreen" => &mut self.toggle_fullscreen,
            "minimize" => &mut self.minimize,
            "lock_screen" => &mut self.lock_screen,
            "workspace_1" => &mut self.workspace_1,
            "workspace_2" => &mut self.workspace_2,
            "workspace_3" => &mut self.workspace_3,
            "workspace_4" => &mut self.workspace_4,
            "workspace_5" => &mut self.workspace_5,
            "workspace_6" => &mut self.workspace_6,
            "workspace_7" => &mut self.workspace_7,
            "workspace_8" => &mut self.workspace_8,
            "workspace_9" => &mut self.workspace_9,
            "move_to_workspace_1" => &mut self.move_to_workspace_1,
            "move_to_workspace_2" => &mut self.move_to_workspace_2,
            "move_to_workspace_3" => &mut self.move_to_workspace_3,
            "move_to_workspace_4" => &mut self.move_to_workspace_4,
            "move_to_workspace_5" => &mut self.move_to_workspace_5,
            "move_to_workspace_6" => &mut self.move_to_workspace_6,
            "move_to_workspace_7" => &mut self.move_to_workspace_7,
            "move_to_workspace_8" => &mut self.move_to_workspace_8,
            "move_to_workspace_9" => &mut self.move_to_workspace_9,
            "swap_next" => &mut self.swap_next,
            "swap_previous" => &mut self.swap_previous,
            "swap_master" => &mut self.swap_master,
            "snap_left" => &mut self.snap_left,
            "snap_right" => &mut self.snap_right,
            "snap_up" => &mut self.snap_up,
            "snap_down" => &mut self.snap_down,
            "split_horizontal" => &mut self.split_horizontal,
            "split_vertical" => &mut self.split_vertical,
            _ => return false,
        };
        *target = chord;
        true
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettingsConfig {
    pub resolution: String,
    pub scale_pct: u32,
    pub night_light: bool,
    pub auto_night_light: bool,
    #[serde(default = "default_night_light_start_hour")]
    pub night_light_start_hour: u8,
    #[serde(default = "default_night_light_end_hour")]
    pub night_light_end_hour: u8,
    pub brightness_pct: u8,
    pub secondary_output: String,
    pub secondary_scale_pct: u32,
    pub arrangement: String,
    #[serde(default)]
    pub offset_x: i32,
    #[serde(default)]
    pub offset_y: i32,
    pub vrr: bool,
    pub allow_tearing: bool,
    pub icc_profile: Option<String>,
    pub hdr_enabled: bool,
    pub color_space: String,
    pub max_luminance_nits: Option<u32>,
    #[serde(default = "default_true_bool")]
    pub xwayland_force_zero_scaling: bool,
    #[serde(default = "default_true_bool")]
    pub auto_fullscreen_game_mode: bool,
    #[serde(default)]
    pub cas_sharpening: bool,
    #[serde(default = "default_cas_sharpness")]
    pub cas_sharpness: f32,
}

fn default_true_bool() -> bool {
    true
}

fn default_cas_sharpness() -> f32 {
    0.65
}

fn default_night_light_start_hour() -> u8 {
    19
}

fn default_night_light_end_hour() -> u8 {
    7
}

impl Default for DisplaySettingsConfig {
    fn default() -> Self {
        Self {
            resolution: "auto".into(),
            scale_pct: 100,
            night_light: false,
            auto_night_light: false,
            night_light_start_hour: default_night_light_start_hour(),
            night_light_end_hour: default_night_light_end_hour(),
            brightness_pct: 100,
            secondary_output: "None".into(),
            secondary_scale_pct: 100,
            arrangement: "extend-right".into(),
            offset_x: 0,
            offset_y: 0,
            vrr: false,
            allow_tearing: false,
            icc_profile: None,
            hdr_enabled: false,
            color_space: "srgb".into(),
            max_luminance_nits: Some(400),
            xwayland_force_zero_scaling: true,
            auto_fullscreen_game_mode: true,
            cas_sharpening: false,
            cas_sharpness: 0.65,
        }
    }
}

impl DisplaySettingsConfig {
    /// Returns whether night light should be active at local `hour` (0..=23).
    pub fn is_night_light_active_at_hour(&self, hour: u32) -> bool {
        if !self.auto_night_light {
            return self.night_light;
        }
        let h = (hour % 24) as u8;
        let start = self.night_light_start_hour.min(23);
        let end = self.night_light_end_hour.min(23);
        if start == end {
            self.night_light
        } else if start > end {
            h >= start || h < end
        } else {
            h >= start && h < end
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PowerSettingsConfig {
    pub screen_sleep_mins: u32,
    pub suspend_mins: u32,
    pub power_profile: String,
    #[serde(default = "default_true_bool")]
    pub auto_power_ac_battery: bool,
    #[serde(default = "default_ac_power_profile")]
    pub ac_power_profile: String,
    #[serde(default = "default_battery_power_profile")]
    pub battery_power_profile: String,
    #[serde(default = "default_battery_refresh_hz")]
    pub battery_refresh_hz: u32,
}

fn default_ac_power_profile() -> String {
    "performance".into()
}

fn default_battery_power_profile() -> String {
    "power-saver".into()
}

fn default_battery_refresh_hz() -> u32 {
    60
}

impl Default for PowerSettingsConfig {
    fn default() -> Self {
        Self {
            screen_sleep_mins: 15,
            suspend_mins: 30,
            power_profile: "balanced".into(),
            auto_power_ac_battery: true,
            ac_power_profile: default_ac_power_profile(),
            battery_power_profile: default_battery_power_profile(),
            battery_refresh_hz: default_battery_refresh_hz(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettingsConfig {
    pub enabled: bool,
    pub model_tier: String, // legacy field kept for config backwards-compatibility
    #[serde(default)]
    pub selected_model: String,
    pub backend_url: String,
    pub custom_model_path: String,
    pub auto_gpu_release_on_game: bool,
}

impl Default for AiSettingsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            model_tier: "custom".into(),
            selected_model: String::new(),
            backend_url: "http://127.0.0.1:11435".into(),
            custom_model_path: String::new(),
            auto_gpu_release_on_game: true,
        }
    }
}

/// Loads the configured language code from `appearance.toml`, if readable.
pub fn load_appearance_language_code() -> Option<String> {
    ConfigManager::<AppearanceConfig>::load_or_default("appearance")
        .ok()
        .map(|mgr| mgr.get().language.clone())
}

/// Formats a byte count using compact binary-prefix labels (`B`, `KB`, `MB`, `GB`, `TB`).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PanelPosition {
    Top,
    #[default]
    Bottom,
    Left,
    Right,
}

impl PanelPosition {
    pub fn is_vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PanelStyle {
    #[default]
    Floating,
    Islands,
    Flush,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomScriptConfig {
    pub name: String,
    pub command: String,
    #[serde(default = "default_script_interval")]
    pub interval_secs: u64,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub on_click: Option<String>,
    #[serde(default)]
    pub on_right_click: Option<String>,
}

fn default_script_interval() -> u64 {
    30
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelConfig {
    pub height: u32,
    pub position: PanelPosition,
    pub style: PanelStyle,
    #[serde(default = "default_panel_time_format")]
    pub time_format: String,
    #[serde(default = "default_panel_date_format")]
    pub date_format: String,
    pub show_launcher_button: bool,
    pub show_audio: bool,
    pub show_network: bool,
    pub show_battery: bool,
    pub autohide: bool,
    #[serde(default = "default_autohide_mode")]
    pub autohide_mode: String,
    #[serde(default = "default_pinned_apps")]
    pub pinned_apps: Vec<String>,
    #[serde(default)]
    pub dual_panel: bool,
    #[serde(default)]
    pub custom_scripts: Vec<CustomScriptConfig>,
}

fn default_panel_time_format() -> String {
    "%H:%M".into()
}

fn default_panel_date_format() -> String {
    "%a, %d %b".into()
}

fn default_autohide_mode() -> String {
    "none".into()
}

fn default_pinned_apps() -> Vec<String> {
    vec!["files".into(), "settings".into(), "corten-forge".into()]
}

impl Default for PanelConfig {
    fn default() -> Self {
        Self {
            height: 56,
            position: PanelPosition::Bottom,
            style: PanelStyle::Islands,
            time_format: default_panel_time_format(),
            date_format: default_panel_date_format(),
            show_launcher_button: true,
            show_audio: true,
            show_network: true,
            show_battery: false,
            autohide: false,
            autohide_mode: default_autohide_mode(),
            pinned_apps: default_pinned_apps(),
            dual_panel: false,
            custom_scripts: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WidgetPosition {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

pub const CANONICAL_WIDGET_SLOTS: &[&str] = &[
    "clock_weather",
    "sysinfo",
    "music",
    "pomodoro",
    "weather_forecast",
    "network",
    "disk",
    "quick_actions",
    "scratchpad",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetsConfig {
    #[serde(default)]
    pub music_enabled: bool,
    #[serde(default = "default_widget_true")]
    pub sysinfo_enabled: bool,
    #[serde(default = "default_widget_true")]
    pub weather_enabled: bool,
    #[serde(default)]
    pub scratchpad_enabled: bool,
    #[serde(default)]
    pub network_enabled: bool,
    #[serde(default = "default_widget_true")]
    pub clock_enabled: bool,
    #[serde(default)]
    pub gpu_enabled: bool,
    #[serde(default)]
    pub weather_forecast_enabled: bool,
    #[serde(default = "default_widget_true")]
    pub quick_actions_enabled: bool,
    #[serde(default)]
    pub disk_enabled: bool,
    #[serde(default)]
    pub pomodoro_enabled: bool,
    #[serde(default)]
    pub position: WidgetPosition,
    #[serde(default = "default_widget_margin")]
    pub margin: (i32, i32, i32, i32),
    #[serde(default = "default_widget_card_width")]
    pub card_width: u32,
    #[serde(default = "default_widget_card_opacity")]
    pub card_opacity: f32,
    #[serde(default = "default_widget_order")]
    pub widget_order: Vec<String>,
}

fn default_widget_true() -> bool {
    true
}

fn default_widget_margin() -> (i32, i32, i32, i32) {
    (30, 24, 76, 24)
}

fn default_widget_card_width() -> u32 {
    336
}

fn default_widget_card_opacity() -> f32 {
    0.96
}

fn default_widget_order() -> Vec<String> {
    CANONICAL_WIDGET_SLOTS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

impl Default for WidgetsConfig {
    fn default() -> Self {
        Self {
            music_enabled: false,
            sysinfo_enabled: true,
            weather_enabled: true,
            scratchpad_enabled: false,
            network_enabled: false,
            clock_enabled: true,
            gpu_enabled: false,
            weather_forecast_enabled: false,
            quick_actions_enabled: true,
            disk_enabled: false,
            pomodoro_enabled: false,
            position: WidgetPosition::TopRight,
            margin: default_widget_margin(),
            card_width: default_widget_card_width(),
            card_opacity: default_widget_card_opacity(),
            widget_order: default_widget_order(),
        }
    }
}

impl WidgetsConfig {
    pub fn effective_card_width(&self) -> u32 {
        self.card_width.clamp(280, 440)
    }

    pub fn effective_surface_width(&self) -> u32 {
        self.effective_card_width() + 40
    }

    pub fn effective_opacity(&self) -> f32 {
        if self.card_opacity.is_finite() {
            self.card_opacity.clamp(0.35, 1.0)
        } else {
            0.96
        }
    }

    pub fn normalized_order(&self) -> Vec<String> {
        let mut out = Vec::new();
        for item in &self.widget_order {
            let trimmed = item.trim();
            if CANONICAL_WIDGET_SLOTS.contains(&trimmed) && !out.iter().any(|x| x == trimmed) {
                out.push(trimmed.to_string());
            }
        }
        for slot in CANONICAL_WIDGET_SLOTS {
            if !out.iter().any(|x| x == slot) {
                out.push((*slot).to_string());
            }
        }
        out
    }
}

/// Default Unix Domain Socket path for AURA-CORE (`$XDG_RUNTIME_DIR/corten/aura.sock`)
/// so the local AI daemon never occupies developer TCP ports such as `:8000`.
pub fn default_aura_socket_path() -> std::path::PathBuf {
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR")
        && !runtime_dir.trim().is_empty()
    {
        return std::path::PathBuf::from(runtime_dir)
            .join("corten")
            .join("aura.sock");
    }
    std::path::PathBuf::from("/tmp/corten-aura.sock")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ColorFilterChoice {
    #[default]
    None,
    Protanopia,
    Deuteranopia,
    Tritanopia,
    Monochrome,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessibilityConfig {
    pub high_contrast: bool,
    pub color_filter: ColorFilterChoice,
    pub font_scale: f32,
    pub large_cursor: bool,
    pub high_vis_focus_ring: bool,
    pub sound_feedback: bool,
    pub screen_reader: bool,
}

impl Default for AccessibilityConfig {
    fn default() -> Self {
        Self {
            high_contrast: false,
            color_filter: ColorFilterChoice::None,
            font_scale: 1.0,
            large_cursor: false,
            high_vis_focus_ring: false,
            sound_feedback: false,
            screen_reader: false,
        }
    }
}

impl Default for InputSettingsConfig {
    fn default() -> Self {
        Self {
            keyboard_layout: "us".to_string(),
            natural_scrolling: true,
            tap_to_click: true,
            pointer_speed: 0,
            remap_caps_to_ctrl: true,
            virtual_keyboard_enabled: true,
            swipe_3_fingers: "workspace".to_string(),
            swipe_4_fingers: "overview".to_string(),
            tablet_pressure_curve: "linear".to_string(),
            tablet_left_handed: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
    struct SampleConfig {
        name: String,
        count: u32,
    }

    #[test]
    fn test_load_and_save() {
        let tmp_dir = std::env::temp_dir().join("corten_test_config");
        let path = tmp_dir.join("sample.toml");

        let manager = ConfigManager::<SampleConfig>::load_or_default_from_path(&path).unwrap();
        assert_eq!(manager.get().name, "");
        assert_eq!(manager.get().count, 0);

        let updated = SampleConfig {
            name: "corten".into(),
            count: 42,
        };
        let mut manager = manager;
        manager.update(updated).unwrap();

        let reloaded = ConfigManager::<SampleConfig>::load_or_default_from_path(&path).unwrap();
        assert_eq!(reloaded.get().name, "corten");
        assert_eq!(reloaded.get().count, 42);

        let _ = fs::remove_dir_all(tmp_dir);
    }

    #[test]
    fn keybindings_match_configured_chords() {
        let bindings = KeybindingsConfig::default();
        assert!(bindings.matches("launcher", "space", true, false, false, false));
        assert!(bindings.matches("screenshot", "s", true, false, false, true));
        assert!(!bindings.matches("launcher", "space", false, false, false, false));
        assert!(!bindings.matches("launcher", "a", true, false, false, false));
    }

    #[test]
    fn keybindings_support_non_logo_modifiers() {
        let bindings = KeybindingsConfig {
            terminal: "Ctrl+Alt+Return".into(),
            ..Default::default()
        };
        assert!(bindings.matches("terminal", "return", false, true, true, false));
        assert!(!bindings.matches("terminal", "return", true, true, true, false));
    }

    #[test]
    fn test_accessibility_config_defaults_and_serde() {
        let a11y = AccessibilityConfig::default();
        assert!(!a11y.high_contrast);
        assert_eq!(a11y.font_scale, 1.0);
        assert_eq!(a11y.color_filter, ColorFilterChoice::None);

        let serialized = toml::to_string(&a11y).unwrap();
        let deserialized: AccessibilityConfig = toml::from_str(&serialized).unwrap();
        assert_eq!(a11y, deserialized);
    }

    #[test]
    fn test_custom_keybindings_chord_matching_and_serde() {
        let legacy: KeybindingsConfig = toml::from_str("terminal = \"Super+Return\"\n").unwrap();
        assert!(legacy.custom.is_empty());

        let mut bindings = KeybindingsConfig::default();
        bindings.custom.push(CustomKeybindingConfig {
            name: "Browser".into(),
            chord: "Super+Shift+B".into(),
            command: "firefox".into(),
        });
        assert_eq!(
            bindings.match_custom_command("b", true, false, false, true),
            Some("firefox")
        );
        assert_eq!(
            bindings.match_custom_command("b", true, false, false, false),
            None
        );

        let serialized = toml::to_string(&bindings).unwrap();
        let roundtrip: KeybindingsConfig = toml::from_str(&serialized).unwrap();
        assert_eq!(roundtrip.custom.len(), 1);
        assert_eq!(roundtrip.custom[0].command, "firefox");
    }

    #[test]
    fn test_appearance_visual_identity_defaults_and_legacy_toml() {
        let legacy: AppearanceConfig = toml::from_str(
            "accent_color = \"#DE6B48\"\nfont_family = \"Inter\"\nfont_size = 14\nblur_radius = 24\nwallpaper_path = \"\"\ntheme_mode = \"dark\"\n",
        )
        .unwrap();
        assert_eq!(legacy.icon_theme, "auto");
        assert_eq!(legacy.cursor_theme, "auto");
        assert_eq!(legacy.cursor_size, 24);
        assert_eq!(legacy.titlebar_buttons_layout, "right");
    }

    #[test]
    fn test_power_settings_ac_battery_defaults_and_legacy_toml() {
        let legacy: PowerSettingsConfig = toml::from_str(
            "screen_sleep_mins = 10\nsuspend_mins = 25\npower_profile = \"balanced\"\n",
        )
        .unwrap();
        assert!(legacy.auto_power_ac_battery);
        assert_eq!(legacy.ac_power_profile, "performance");
        assert_eq!(legacy.battery_power_profile, "power-saver");
        assert_eq!(legacy.battery_refresh_hz, 60);
    }

    #[test]
    fn test_default_widgets_clean_preset() {
        let cfg = WidgetsConfig::default();
        assert!(cfg.clock_enabled);
        assert!(cfg.sysinfo_enabled);
        assert!(cfg.weather_enabled);
        assert!(cfg.quick_actions_enabled);
        assert!(!cfg.pomodoro_enabled);
        assert!(!cfg.disk_enabled);
        assert!(!cfg.gpu_enabled);
    }

    #[test]
    fn test_widget_freedom_width_opacity_and_order_defaults() {
        let mut cfg = WidgetsConfig::default();
        assert_eq!(cfg.effective_card_width(), 336);
        assert_eq!(cfg.effective_surface_width(), 376);
        assert!((cfg.effective_opacity() - 0.96).abs() < 1e-4);

        cfg.card_width = 999;
        cfg.card_opacity = 0.05;
        cfg.widget_order = vec!["music".into(), "invalid_slot".into(), "sysinfo".into()];
        assert_eq!(cfg.effective_card_width(), 440);
        assert!((cfg.effective_opacity() - 0.35).abs() < 1e-4);
        let order = cfg.normalized_order();
        assert_eq!(order[0], "music");
        assert_eq!(order[1], "sysinfo");
        assert!(order.contains(&"clock_weather".to_string()));
        assert!(!order.contains(&"invalid_slot".to_string()));
    }

    #[test]
    fn test_format_bytes_scales() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024 * 512), "512 KB");
        assert_eq!(format_bytes(1024 * 1024 * 128), "128.0 MB");
        assert_eq!(format_bytes(1024 * 1024 * 1024 * 4), "4.00 GB");
    }

    #[test]
    fn test_display_auto_night_light_schedule() {
        let mut cfg = DisplaySettingsConfig {
            auto_night_light: true,
            night_light_start_hour: 19,
            night_light_end_hour: 7,
            ..Default::default()
        };
        assert!(cfg.is_night_light_active_at_hour(19));
        assert!(cfg.is_night_light_active_at_hour(2));
        assert!(!cfg.is_night_light_active_at_hour(7));
        assert!(!cfg.is_night_light_active_at_hour(14));

        cfg.night_light_start_hour = 21;
        cfg.night_light_end_hour = 23;
        assert!(!cfg.is_night_light_active_at_hour(20));
        assert!(cfg.is_night_light_active_at_hour(21));
        assert!(!cfg.is_night_light_active_at_hour(23));
    }

    #[test]
    fn test_concurrent_atomic_load_or_default_does_not_race() {
        let tmp_dir =
            std::env::temp_dir().join(format!("corten_test_atomic_race_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();
        let path = tmp_dir.join("panel.toml");

        let mut handles = Vec::new();
        for _ in 0..8 {
            let p = path.clone();
            handles.push(std::thread::spawn(move || {
                ConfigManager::<SampleConfig>::load_or_default_from_path(&p).unwrap();
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
        assert!(path.exists());
        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
