use corten_i18n::Language;
use std::io::Write;
use std::process::{Command, Stdio};
use tracing::debug;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardEntry {
    pub raw: String,
    pub preview: String,
    pub is_image: bool,
}

pub struct ClipboardManager;

impl ClipboardManager {
    /// Checks if cliphist and wl-copy are available on the system.
    pub fn is_available() -> bool {
        Command::new("cliphist")
            .arg("-v")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            && Command::new("wl-copy")
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
    }

    /// Fetches the list of clipboard items from `cliphist list` with localized labels.
    pub fn list_entries_localized(lang: Language) -> Result<Vec<ClipboardEntry>, String> {
        let output = Command::new("cliphist")
            .arg("list")
            .output()
            .map_err(|e| format!("cliphist list failed: {e}"))?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(format!("cliphist exited with error: {err}"));
        }

        let text = String::from_utf8_lossy(&output.stdout);
        let entries: Vec<ClipboardEntry> = text
            .lines()
            .map(|line| {
                // cliphist list outputs: "<id>\t<preview>"
                let preview = line.split('\t').nth(1).unwrap_or(line).trim().to_string();
                let is_image = preview.starts_with("[[ binary data")
                    && (preview.contains("png")
                        || preview.contains("jpg")
                        || preview.contains("jpeg")
                        || preview.contains("image"));
                let display_preview = if is_image {
                    format!(
                        "{} {}",
                        lang.tr_en("[Image]", "[Görsel]"),
                        preview
                            .trim_start_matches("[[")
                            .trim_end_matches("]]")
                            .trim()
                    )
                } else {
                    preview
                };

                ClipboardEntry {
                    raw: line.to_string(),
                    preview: display_preview,
                    is_image,
                }
            })
            .collect();

        debug!("Loaded {} clipboard entries from cliphist", entries.len());
        Ok(entries)
    }

    /// Decodes the full text payload of a clipboard entry via `cliphist decode`.
    pub fn decode_entry_text(entry: &ClipboardEntry) -> Option<String> {
        let mut decode = Command::new("cliphist")
            .arg("decode")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        if let Some(mut stdin) = decode.stdin.take() {
            stdin.write_all(entry.raw.as_bytes()).ok()?;
        }
        let out = decode.wait_with_output().ok()?;
        if out.status.success() {
            Some(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            None
        }
    }

    /// Decodes and copies the selected entry back into Wayland clipboard via `cliphist decode | wl-copy`.
    pub fn copy_to_clipboard(entry: &ClipboardEntry) -> Result<(), String> {
        let mut decode = Command::new("cliphist")
            .arg("decode")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn cliphist decode: {e}"))?;

        if let Some(mut stdin) = decode.stdin.take() {
            stdin
                .write_all(entry.raw.as_bytes())
                .map_err(|e| format!("Failed to pipe entry to cliphist decode: {e}"))?;
        }

        let decode_output = decode
            .wait_with_output()
            .map_err(|e| format!("cliphist decode failed: {e}"))?;

        let mut wl_cmd = Command::new("wl-copy");
        if entry.is_image {
            wl_cmd.args(["--type", "image/png"]);
        }

        let mut wl_copy = wl_cmd
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn wl-copy: {e}"))?;

        if let Some(mut stdin) = wl_copy.stdin.take() {
            stdin
                .write_all(&decode_output.stdout)
                .map_err(|e| format!("Failed to write to wl-copy: {e}"))?;
        }

        let status = wl_copy
            .wait()
            .map_err(|e| format!("wl-copy execution failed: {e}"))?;

        if !status.success() {
            return Err("wl-copy returned non-zero exit status".to_string());
        }

        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardItemKind {
    Image,
    ColorHex([u8; 3]),
    Json,
    Url,
    CodeOrError,
    Text,
}

pub fn parse_hex_color(input: &str) -> Option<[u8; 3]> {
    let trimmed = input.trim();
    if !trimmed.starts_with('#') {
        return None;
    }
    let (r, g, b) = corten_theme::parse_hex_rgb(trimmed)?;
    Some([r, g, b])
}

pub fn pretty_format_json(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if !(trimmed.starts_with('{') && trimmed.ends_with('}'))
        && !(trimmed.starts_with('[') && trimmed.ends_with(']'))
    {
        return None;
    }
    let parsed: serde_json::Value = serde_json::from_str(trimmed).ok()?;
    serde_json::to_string_pretty(&parsed).ok()
}

pub fn classify_clipboard_text(preview: &str, is_image: bool) -> ClipboardItemKind {
    if is_image {
        return ClipboardItemKind::Image;
    }
    let trimmed = preview.trim();
    if let Some(rgb) = parse_hex_color(trimmed) {
        return ClipboardItemKind::ColorHex(rgb);
    }
    if (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        && !trimmed.contains(char::is_whitespace)
    {
        return ClipboardItemKind::Url;
    }
    if pretty_format_json(trimmed).is_some() {
        return ClipboardItemKind::Json;
    }
    let lower = trimmed.to_lowercase();
    if lower.contains("error:")
        || lower.contains("error[e")
        || lower.contains("panicked at")
        || lower.contains("traceback")
        || lower.contains("exception")
        || lower.contains("cargo ")
        || lower.starts_with("fn ")
    {
        return ClipboardItemKind::CodeOrError;
    }
    ClipboardItemKind::Text
}

pub fn copy_plain_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut wl_copy = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to spawn wl-copy: {e}"))?;

    if let Some(mut stdin) = wl_copy.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| format!("Failed to write to wl-copy: {e}"))?;
        // stdin drops here, sending EOF to wl-copy immediately before process exit.
    }
    std::thread::spawn(move || {
        let _ = wl_copy.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_clipboard_text_variants() {
        assert_eq!(
            classify_clipboard_text("[Image] png", true),
            ClipboardItemKind::Image
        );
        assert_eq!(
            classify_clipboard_text("#CD7F32", false),
            ClipboardItemKind::ColorHex([205, 127, 50])
        );
        assert_eq!(
            classify_clipboard_text("#f0a", false),
            ClipboardItemKind::ColorHex([255, 0, 170])
        );
        assert_eq!(
            classify_clipboard_text("https://wayl.land/docs", false),
            ClipboardItemKind::Url
        );
        assert_eq!(
            classify_clipboard_text(r#"{"name":"corten","fps":144}"#, false),
            ClipboardItemKind::Json
        );
        assert_eq!(
            classify_clipboard_text("error[E0599]: no method named foo", false),
            ClipboardItemKind::CodeOrError
        );
        assert_eq!(
            classify_clipboard_text("Merhaba dünya", false),
            ClipboardItemKind::Text
        );
    }

    #[test]
    fn test_pretty_format_json_valid_and_invalid() {
        let formatted = pretty_format_json(r#"{"a":1,"b":[true,false]}"#).expect("valid json");
        assert!(formatted.contains("  \"a\": 1,\n"));
        assert!(formatted.contains("  \"b\": [\n"));
        assert_eq!(pretty_format_json("{unclosed"), None);
        assert_eq!(pretty_format_json("not json"), None);
        assert_eq!(pretty_format_json("{ return foo; }"), None);
        assert_eq!(pretty_format_json("[hello world]"), None);
    }
}
