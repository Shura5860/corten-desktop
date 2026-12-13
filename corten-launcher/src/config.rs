use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LauncherStyle {
    Spotlight,
    Dashboard,
    #[default]
    StartMenu,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    /// Style of launcher: compact Spotlight or expanded application dashboard
    pub style: LauncherStyle,
    /// Width of the modal in pixels
    pub width: u32,
    /// Maximum number of search results to display
    pub max_results: usize,
    /// Placeholder text for the search box
    pub placeholder: String,
    /// Whether to enable clipboard history integration mode (cliphist)
    pub enable_clipboard_history: bool,
    /// Maximum number of clipboard entries loaded from cliphist
    #[serde(default = "default_clipboard_history_limit")]
    pub clipboard_history_limit: usize,
}

fn default_clipboard_history_limit() -> usize {
    50
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            style: LauncherStyle::StartMenu,
            width: 740,
            max_results: 16,
            placeholder: "Search apps, commands, or clipboard...".into(),
            enable_clipboard_history: true,
            clipboard_history_limit: 50,
        }
    }
}
