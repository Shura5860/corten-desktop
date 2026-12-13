use crate::config::{self, PanelPosition};
use iced_layershell::reexport::Anchor;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PanelCliOverrides {
    pub position: Option<PanelPosition>,
    pub style: Option<config::PanelStyle>,
    pub secondary: bool,
}

pub fn parse_panel_cli_overrides(args: &[String]) -> PanelCliOverrides {
    let mut overrides = PanelCliOverrides::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--secondary" => {
                overrides.secondary = true;
            }
            "--position" => {
                if let Some(val) = args.get(i + 1) {
                    overrides.position = match val.trim().to_ascii_lowercase().as_str() {
                        "top" => Some(PanelPosition::Top),
                        "bottom" => Some(PanelPosition::Bottom),
                        "left" => Some(PanelPosition::Left),
                        "right" => Some(PanelPosition::Right),
                        _ => None,
                    };
                    i += 1;
                }
            }
            "--style" => {
                if let Some(val) = args.get(i + 1) {
                    overrides.style = match val.trim().to_ascii_lowercase().as_str() {
                        "islands" => Some(config::PanelStyle::Islands),
                        "floating" => Some(config::PanelStyle::Floating),
                        "flush" => Some(config::PanelStyle::Flush),
                        _ => None,
                    };
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    overrides
}

pub fn is_hex_color_entry(s: &str) -> bool {
    parse_hex_swatch_color(s).is_some()
}

pub fn parse_hex_swatch_color(s: &str) -> Option<iced::Color> {
    let trimmed = s.trim();
    if trimmed.starts_with('#') && trimmed.len() == 7 {
        let (r, g, b) = corten_theme::parse_hex_rgb(trimmed)?;
        return Some(iced::Color::from_rgb8(r, g, b));
    }
    None
}

pub fn compute_panel_layer_anchor(position: PanelPosition, style: config::PanelStyle) -> Anchor {
    match (position, style) {
        (PanelPosition::Top, config::PanelStyle::Flush) => {
            Anchor::Top | Anchor::Left | Anchor::Right
        }
        (PanelPosition::Bottom, config::PanelStyle::Flush) => {
            Anchor::Bottom | Anchor::Left | Anchor::Right
        }
        (PanelPosition::Left, config::PanelStyle::Flush) => {
            Anchor::Left | Anchor::Top | Anchor::Bottom
        }
        (PanelPosition::Right, config::PanelStyle::Flush) => {
            Anchor::Right | Anchor::Top | Anchor::Bottom
        }
        (PanelPosition::Top, _) => Anchor::Top,
        (PanelPosition::Bottom, _) => Anchor::Bottom,
        (PanelPosition::Left, _) => Anchor::Left,
        (PanelPosition::Right, _) => Anchor::Right,
    }
}

pub fn compute_panel_layer_margin(
    position: PanelPosition,
    style: config::PanelStyle,
) -> (i32, i32, i32, i32) {
    if style == config::PanelStyle::Flush {
        return (0, 0, 0, 0);
    }
    match position {
        PanelPosition::Top => (10, 0, 0, 0),
        PanelPosition::Bottom => (0, 0, 10, 0),
        PanelPosition::Left => (0, 0, 0, 10),
        PanelPosition::Right => (0, 10, 0, 0),
    }
}

pub fn compute_privacy_dnd_transition(
    was_sharing: bool,
    is_sharing: bool,
    current_dnd: bool,
    saved_dnd: Option<bool>,
) -> (bool, Option<bool>, bool) {
    if !was_sharing && is_sharing {
        (true, Some(current_dnd), !current_dnd)
    } else if was_sharing && !is_sharing {
        let restored = saved_dnd.unwrap_or(false);
        (restored, None, restored != current_dnd)
    } else {
        (current_dnd, saved_dnd, false)
    }
}
