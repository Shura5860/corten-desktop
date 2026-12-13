pub use corten_config::{
    AccessibilityConfig, AiSettingsConfig, AppearanceConfig, ColorFilterChoice,
    DisplaySettingsConfig, InputSettingsConfig, PanelConfig as PanelSettingsConfig,
    PanelPosition as PanelPositionChoice, PanelStyle as PanelStyleChoice, PowerSettingsConfig,
    ThemeModeChoice, WidgetPosition as WidgetsPositionChoice,
    WidgetsConfig as WidgetsSettingsConfig,
};
use corten_config::{KeybindingsConfig, LayoutMode, WindowRuleConfig};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherSettingsConfig {
    #[serde(default = "default_launcher_style", alias = "default_style")]
    pub style: String, // "spotlight", "dashboard", or "startmenu"
    pub width: u32,
    pub max_results: usize,
    #[serde(default = "default_placeholder")]
    pub placeholder: String,
    pub enable_clipboard_history: bool,
    #[serde(default = "default_clipboard_limit")]
    pub clipboard_history_limit: usize,
}

fn default_launcher_style() -> String {
    "startmenu".to_string()
}

fn default_placeholder() -> String {
    "Search apps, commands, or clipboard...".to_string()
}

fn default_clipboard_limit() -> usize {
    50
}

impl Default for LauncherSettingsConfig {
    fn default() -> Self {
        Self {
            style: "startmenu".to_string(),
            width: 740,
            max_results: 16,
            placeholder: default_placeholder(),
            enable_clipboard_history: true,
            clipboard_history_limit: 50,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum NotifyPositionChoice {
    TopRight,
    TopLeft,
    #[default]
    BottomRight,
    BottomLeft,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotifySettingsConfig {
    #[serde(default)]
    pub position: NotifyPositionChoice,
    pub default_timeout_ms: u64,
    pub max_visible: usize,
    pub card_width: u32,
    #[serde(default = "default_notify_margin")]
    pub margin: u32,
    #[serde(default)]
    pub dnd: bool,
    #[serde(default)]
    pub muted_apps: Vec<String>,
}

fn default_notify_margin() -> u32 {
    16
}

impl Default for NotifySettingsConfig {
    fn default() -> Self {
        Self {
            position: NotifyPositionChoice::BottomRight,
            default_timeout_ms: 5000,
            max_visible: 5,
            card_width: 360,
            margin: default_notify_margin(),
            dnd: false,
            muted_apps: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompositorSettingsConfig {
    pub gap: i32,
    pub master_ratio: f32,
    #[serde(default)]
    pub layout_mode: LayoutMode,
    #[serde(default)]
    pub window_rules: Vec<WindowRuleConfig>,
    #[serde(default)]
    pub keybindings: KeybindingsConfig,
}

impl Default for CompositorSettingsConfig {
    fn default() -> Self {
        Self {
            gap: 12,
            master_ratio: 0.55,
            layout_mode: LayoutMode::Floating,
            window_rules: Vec::new(),
            keybindings: KeybindingsConfig::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundSettingsConfig {
    pub output_volume: u8,
    pub input_volume: u8,
    pub output_device: String,
    pub mute_output: bool,
}

impl Default for SoundSettingsConfig {
    fn default() -> Self {
        Self {
            output_volume: 75,
            input_volume: 80,
            output_device: "Default Audio Device".to_string(),
            mute_output: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopLayoutPreset {
    CortenSignature,
    ClassicTaskbar,
    StudioMinimal,
    TilingPro,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DesktopProfileBundle {
    pub appearance: AppearanceConfig,
    pub panel: PanelSettingsConfig,
    pub launcher: LauncherSettingsConfig,
    pub compositor: CompositorSettingsConfig,
    pub widgets: WidgetsSettingsConfig,
}
