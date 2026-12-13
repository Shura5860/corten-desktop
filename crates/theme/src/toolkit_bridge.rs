//! Automatic GTK3 / GTK4 / Qt5 / Qt6 theme and accent bridge for Corten Desktop.
//!
//! Synchronizes Corten's active `Palette` and `ThemeMode` into user GTK CSS/INI files,
//! Qt `qt5ct`/`qt6ct` color schemes, and `gsettings` while preserving custom user rules.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::color::{Color, Palette, ThemeMode};

const BRIDGE_START: &str = "/* CORTEN-THEME-BRIDGE:START */";
const BRIDGE_END: &str = "/* CORTEN-THEME-BRIDGE:END */";

/// Optional visual identity preferences synced into GTK3/GTK4 settings and `gsettings`.
#[derive(Debug, Clone, Default)]
pub struct ToolkitVisualOptions<'a> {
    pub icon_theme: Option<&'a str>,
    pub cursor_theme: Option<&'a str>,
    pub cursor_size: Option<u32>,
    pub font_family: Option<&'a str>,
    pub font_size: Option<u16>,
}

fn color_to_hex(c: Color) -> String {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn color_to_qt_argb(c: Color) -> String {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#ff{r:02x}{g:02x}{b:02x}")
}

/// Generates the marked Corten GTK `@define-color` block for GTK3 and GTK4 (`libadwaita`).
pub fn generate_gtk_accent_css(palette: &Palette, _mode: ThemeMode) -> String {
    let accent = color_to_hex(palette.primary);
    let accent_hover = color_to_hex(palette.primary_hover);
    let accent_fg = color_to_hex(palette.on_primary());
    let win_bg = color_to_hex(palette.background);
    let win_fg = color_to_hex(palette.text_primary);
    let view_bg = color_to_hex(palette.surface_container_lowest());
    let header_bg = color_to_hex(palette.surface_container_low());
    let card_bg = color_to_hex(palette.surface);
    let popover_bg = color_to_hex(palette.surface_container());

    format!(
        "{BRIDGE_START}\n\
@define-color accent_color {accent_hover};\n\
@define-color accent_bg_color {accent};\n\
@define-color accent_fg_color {accent_fg};\n\
@define-color window_bg_color {win_bg};\n\
@define-color window_fg_color {win_fg};\n\
@define-color view_bg_color {view_bg};\n\
@define-color view_fg_color {win_fg};\n\
@define-color headerbar_bg_color {header_bg};\n\
@define-color headerbar_fg_color {win_fg};\n\
@define-color card_bg_color {card_bg};\n\
@define-color card_fg_color {win_fg};\n\
@define-color popover_bg_color {popover_bg};\n\
@define-color popover_fg_color {win_fg};\n\
{BRIDGE_END}\n"
    )
}

/// Replaces an existing Corten bridge CSS block or appends it, preserving all custom user CSS.
pub fn merge_marked_block(existing: &str, block: &str) -> String {
    let normalized_block = block.trim_end();
    if let (Some(start), Some(rel_end)) = (existing.find(BRIDGE_START), existing.find(BRIDGE_END))
        && rel_end >= start
    {
        let end = rel_end + BRIDGE_END.len();
        let before = existing[..start].trim_end();
        let after = existing[end..].trim_start();
        let mut out = String::new();
        if !before.is_empty() {
            out.push_str(before);
            out.push_str("\n\n");
        }
        out.push_str(normalized_block);
        if !after.is_empty() {
            out.push_str("\n\n");
            out.push_str(after);
        }
        out.push('\n');
        return out;
    }

    let trimmed = existing.trim_end();
    if trimmed.is_empty() {
        format!("{normalized_block}\n")
    } else {
        format!("{trimmed}\n\n{normalized_block}\n")
    }
}

/// Upserts `key=value` pairs inside `[section]` of an INI/Qt conf string, preserving other sections/keys.
pub fn upsert_ini_section_keys(existing: &str, section: &str, updates: &[(&str, &str)]) -> String {
    let section_header = format!("[{section}]");
    let mut lines: Vec<String> = existing.lines().map(ToString::to_string).collect();

    let mut sec_start = None;
    let mut sec_end = lines.len();
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed == section_header {
            sec_start = Some(idx);
        } else if sec_start.is_some() && trimmed.starts_with('[') && trimmed.ends_with(']') {
            sec_end = idx;
            break;
        }
    }

    let Some(start_idx) = sec_start else {
        if !lines.is_empty() && !lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push(section_header);
        for &(k, v) in updates {
            lines.push(format!("{k}={v}"));
        }
        let mut out = lines.join("\n");
        out.push('\n');
        return out;
    };

    for &(key, value) in updates {
        let mut replaced = false;
        for line in &mut lines[start_idx + 1..sec_end] {
            let trimmed = line.trim();
            if trimmed.starts_with('#') || trimmed.starts_with(';') {
                continue;
            }
            if let Some((lhs, _)) = trimmed.split_once('=')
                && lhs.trim() == key
            {
                *line = format!("{key}={value}");
                replaced = true;
                break;
            }
        }
        if !replaced {
            lines.insert(sec_end, format!("{key}={value}"));
            sec_end += 1;
        }
    }

    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Generates a `qt5ct` / `qt6ct` compatible `[ColorScheme]` `.conf` file from `palette`.
pub fn generate_qt_color_scheme(palette: &Palette, _mode: ThemeMode) -> String {
    let win_fg = color_to_qt_argb(palette.text_primary);
    let button_bg = color_to_qt_argb(palette.surface);
    let light = color_to_qt_argb(palette.surface_hover);
    let mid = color_to_qt_argb(palette.border);
    let dark = color_to_qt_argb(palette.surface_container_lowest());
    let win_bg = color_to_qt_argb(palette.background);
    let base_bg = color_to_qt_argb(palette.surface_container_lowest());
    let alt_base = color_to_qt_argb(palette.surface_container_low());
    let highlight = color_to_qt_argb(palette.primary);
    let highlighted_text = color_to_qt_argb(palette.on_primary());
    let link = color_to_qt_argb(palette.primary_hover);
    let disabled_fg = color_to_qt_argb(palette.text_disabled);

    // Qt QPalette::ColorRole order (indices 0..=20)
    let active = format!(
        "{win_fg}, {button_bg}, {light}, {mid}, {dark}, {mid}, {win_fg}, {win_fg}, {win_fg}, \
         {base_bg}, {win_bg}, {dark}, {highlight}, {highlighted_text}, {link}, {highlight}, \
         {alt_base}, {win_fg}, {button_bg}, {win_fg}, {link}"
    );
    let disabled = format!(
        "{disabled_fg}, {button_bg}, {light}, {mid}, {dark}, {mid}, {disabled_fg}, {disabled_fg}, \
         {disabled_fg}, {base_bg}, {win_bg}, {dark}, {mid}, {disabled_fg}, {disabled_fg}, {mid}, \
         {alt_base}, {disabled_fg}, {button_bg}, {disabled_fg}, {disabled_fg}"
    );
    let inactive = active.clone();

    format!(
        "[ColorScheme]\nactive_colors={active}\ndisabled_colors={disabled}\ninactive_colors={inactive}\n"
    )
}

fn write_updated_file(path: &Path, content: String) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if let Ok(prev) = fs::read_to_string(path)
        && prev == content
    {
        return Ok(());
    }
    fs::write(path, content)
}

/// Writes synchronized GTK3, GTK4, qt5ct, and qt6ct config files under `config_dir`.
pub fn sync_external_toolkits_in_dir(
    config_dir: &Path,
    palette: &Palette,
    mode: ThemeMode,
) -> std::io::Result<()> {
    sync_external_toolkits_in_dir_with_options(
        config_dir,
        palette,
        mode,
        &ToolkitVisualOptions::default(),
    )
}

/// Writes synchronized GTK3, GTK4, qt5ct, and qt6ct config files under `config_dir`,
/// including icon/cursor theme and font preferences when specified.
pub fn sync_external_toolkits_in_dir_with_options(
    config_dir: &Path,
    palette: &Palette,
    mode: ThemeMode,
    opts: &ToolkitVisualOptions<'_>,
) -> std::io::Result<()> {
    let is_dark = mode == ThemeMode::Dark;
    let prefer_dark = if is_dark { "1" } else { "0" };
    let gtk_theme = if is_dark { "Adwaita-dark" } else { "Adwaita" };
    let gtk_css_block = generate_gtk_accent_css(palette, mode);

    let mut ini_updates: Vec<(&str, String)> = vec![
        ("gtk-application-prefer-dark-theme", prefer_dark.to_string()),
        ("gtk-theme-name", gtk_theme.to_string()),
    ];
    if let Some(icon) = opts
        .icon_theme
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "auto")
    {
        ini_updates.push(("gtk-icon-theme-name", icon.to_string()));
    }
    if let Some(cur) = opts
        .cursor_theme
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "auto")
    {
        ini_updates.push(("gtk-cursor-theme-name", cur.to_string()));
    }
    if let Some(sz) = opts.cursor_size.filter(|&s| s > 0) {
        ini_updates.push(("gtk-cursor-theme-size", sz.clamp(16, 64).to_string()));
    }
    if let Some(font) = opts.font_family.map(str::trim).filter(|s| !s.is_empty()) {
        let size = opts.font_size.unwrap_or(11).clamp(8, 24);
        ini_updates.push(("gtk-font-name", format!("{font} {size}")));
    }
    let ini_refs: Vec<(&str, &str)> = ini_updates.iter().map(|(k, v)| (*k, v.as_str())).collect();

    for gtk_dir in ["gtk-3.0", "gtk-4.0"] {
        let dir = config_dir.join(gtk_dir);
        let ini_path = dir.join("settings.ini");
        let existing_ini = fs::read_to_string(&ini_path).unwrap_or_default();
        let updated_ini = upsert_ini_section_keys(&existing_ini, "Settings", &ini_refs);
        write_updated_file(&ini_path, updated_ini)?;

        let css_path = dir.join("gtk.css");
        let existing_css = fs::read_to_string(&css_path).unwrap_or_default();
        let merged_css = merge_marked_block(&existing_css, &gtk_css_block);
        write_updated_file(&css_path, merged_css)?;
    }

    let qt_scheme = generate_qt_color_scheme(palette, mode);
    for (qt_dir, conf_name) in [("qt5ct", "qt5ct.conf"), ("qt6ct", "qt6ct.conf")] {
        let base = config_dir.join(qt_dir);
        let scheme_path = base.join("colors").join("corten.conf");
        write_updated_file(&scheme_path, qt_scheme.clone())?;

        let conf_path = base.join(conf_name);
        let existing_conf = fs::read_to_string(&conf_path).unwrap_or_default();
        let scheme_str = scheme_path.to_string_lossy().into_owned();
        let mut qt_updates: Vec<(&str, &str)> = vec![
            ("custom_palette", "true"),
            ("color_scheme_path", &scheme_str),
        ];
        if let Some(icon) = opts
            .icon_theme
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "auto")
        {
            qt_updates.push(("icon_theme", icon));
        }
        let updated_conf = upsert_ini_section_keys(&existing_conf, "Appearance", &qt_updates);
        write_updated_file(&conf_path, updated_conf)?;
    }

    Ok(())
}

fn resolve_xdg_config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))
}

/// Synchronizes GTK3, GTK4, qt5ct, qt6ct, and GNOME `gsettings` with Corten's active palette/mode.
pub fn sync_external_toolkits(palette: &Palette, mode: ThemeMode) -> std::io::Result<()> {
    sync_external_toolkits_with_options(palette, mode, &ToolkitVisualOptions::default())
}

/// Synchronizes external toolkits with optional visual identity overrides (`icon_theme`, `cursor_theme`, `cursor_size`, `font`).
pub fn sync_external_toolkits_with_options(
    palette: &Palette,
    mode: ThemeMode,
    opts: &ToolkitVisualOptions<'_>,
) -> std::io::Result<()> {
    let Some(config_dir) = resolve_xdg_config_dir() else {
        return Ok(());
    };
    sync_external_toolkits_in_dir_with_options(&config_dir, palette, mode, opts)?;

    let (color_scheme, gtk_theme) = match mode {
        ThemeMode::Dark => ("prefer-dark", "Adwaita-dark"),
        ThemeMode::Light => ("prefer-light", "Adwaita"),
    };
    let mut gsettings_updates: Vec<(&'static str, String)> = vec![
        ("color-scheme", color_scheme.to_string()),
        ("gtk-theme", gtk_theme.to_string()),
    ];
    if let Some(icon) = opts
        .icon_theme
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "auto")
    {
        gsettings_updates.push(("icon-theme", icon.to_string()));
    }
    if let Some(cur) = opts
        .cursor_theme
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "auto")
    {
        gsettings_updates.push(("cursor-theme", cur.to_string()));
    }
    if let Some(sz) = opts.cursor_size.filter(|&s| s > 0) {
        gsettings_updates.push(("cursor-size", sz.clamp(16, 64).to_string()));
    }
    if let Some(font) = opts
        .font_family
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "auto")
    {
        let size = opts.font_size.unwrap_or(11).clamp(8, 24);
        gsettings_updates.push(("font-name", format!("{font} {size}")));
    }

    // Apply gsettings in a single background worker thread and reap each child via `.status()`.
    std::thread::spawn(move || {
        for (key, value) in gsettings_updates {
            let _ = Command::new("gsettings")
                .args(["set", "org.gnome.desktop.interface", key, &value])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::PatinaVariant;

    #[test]
    fn test_gtk_css_preserves_user_rules_and_updates_corten_block() {
        let dark = Palette::for_mode(ThemeMode::Dark).with_patina(PatinaVariant::Rust);
        let light = Palette::for_mode(ThemeMode::Light).with_patina(PatinaVariant::Verdigris);

        let initial_user_css = ".my-custom-button { border-radius: 12px; }\n";
        let first_merge = merge_marked_block(
            initial_user_css,
            &generate_gtk_accent_css(&dark, ThemeMode::Dark),
        );
        assert!(first_merge.contains(".my-custom-button { border-radius: 12px; }"));
        assert!(first_merge.contains("@define-color accent_bg_color #D96B43;"));

        let second_merge = merge_marked_block(
            &first_merge,
            &generate_gtk_accent_css(&light, ThemeMode::Light),
        );
        assert!(second_merge.contains(".my-custom-button { border-radius: 12px; }"));
        assert!(second_merge.contains("@define-color accent_bg_color #3EA892;"));
        assert_eq!(second_merge.matches(BRIDGE_START).count(), 1);
    }

    #[test]
    fn test_sync_external_toolkits_writes_gtk3_gtk4_qt5ct_qt6ct_files() {
        let tmp =
            std::env::temp_dir().join(format!("corten_toolkit_bridge_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("gtk-3.0")).unwrap();
        fs::write(
            tmp.join("gtk-3.0/settings.ini"),
            "[Settings]\ngtk-font-name=Inter 11\n",
        )
        .unwrap();

        let palette = Palette::for_mode(ThemeMode::Dark).with_patina(PatinaVariant::Molten);
        sync_external_toolkits_in_dir(&tmp, &palette, ThemeMode::Dark).unwrap();

        let gtk3_ini = fs::read_to_string(tmp.join("gtk-3.0/settings.ini")).unwrap();
        assert!(gtk3_ini.contains("gtk-font-name=Inter 11"));
        assert!(gtk3_ini.contains("gtk-application-prefer-dark-theme=1"));

        let gtk4_css = fs::read_to_string(tmp.join("gtk-4.0/gtk.css")).unwrap();
        assert!(gtk4_css.contains("@define-color accent_bg_color #F5A938;"));

        let qt5_conf = fs::read_to_string(tmp.join("qt5ct/qt5ct.conf")).unwrap();
        assert!(qt5_conf.contains("custom_palette=true"));
        assert!(qt5_conf.contains("corten.conf"));

        let qt6_scheme = fs::read_to_string(tmp.join("qt6ct/colors/corten.conf")).unwrap();
        assert!(qt6_scheme.contains("[ColorScheme]"));
        assert!(qt6_scheme.contains("#fff5a938"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_sync_external_toolkits_with_visual_identity_options() {
        let tmp =
            std::env::temp_dir().join(format!("corten_toolkit_opts_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        let palette = Palette::for_mode(ThemeMode::Dark).with_patina(PatinaVariant::Titanium);
        let opts = ToolkitVisualOptions {
            icon_theme: Some("Papirus-Dark"),
            cursor_theme: Some("Bibata-Modern-Classic"),
            cursor_size: Some(32),
            font_family: Some("Inter"),
            font_size: Some(13),
        };
        sync_external_toolkits_in_dir_with_options(&tmp, &palette, ThemeMode::Dark, &opts).unwrap();

        let gtk4_ini = fs::read_to_string(tmp.join("gtk-4.0/settings.ini")).unwrap();
        assert!(gtk4_ini.contains("gtk-icon-theme-name=Papirus-Dark"));
        assert!(gtk4_ini.contains("gtk-cursor-theme-name=Bibata-Modern-Classic"));
        assert!(gtk4_ini.contains("gtk-cursor-theme-size=32"));
        assert!(gtk4_ini.contains("gtk-font-name=Inter 13"));

        let qt6_conf = fs::read_to_string(tmp.join("qt6ct/qt6ct.conf")).unwrap();
        assert!(qt6_conf.contains("icon_theme=Papirus-Dark"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
