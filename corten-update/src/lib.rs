use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tracing::info;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB_REPO: &str = "Shura5860/corten-desktop";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_notes: String,
    pub tarball_url: String,
    pub sha256_url: Option<String>,
    pub published_at: String,
    pub asset_size_bytes: Option<u64>,
}

#[derive(serde::Deserialize)]
struct GitHubReleaseResponse {
    tag_name: String,
    body: Option<String>,
    published_at: Option<String>,
    assets: Vec<GitHubAsset>,
}

#[derive(serde::Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    size: Option<u64>,
}

pub struct CortenUpdater;

impl CortenUpdater {
    /// Queries GitHub Releases API for the latest release metadata
    pub async fn check_for_updates() -> Result<UpdateInfo, String> {
        let url = format!(
            "https://api.github.com/repos/{}/releases/latest",
            GITHUB_REPO
        );

        let output = tokio::process::Command::new("curl")
            .args([
                "-s",
                "-H",
                "User-Agent: CortenDesktop-OTA-Updater",
                "-H",
                "Accept: application/vnd.github.v3+json",
                "--max-time",
                "6",
                &url,
            ])
            .output()
            .await
            .map_err(|e| format!("Failed to execute curl: {}", e))?;

        if !output.status.success() {
            return Err("Failed to connect to GitHub API server".into());
        }

        let body = String::from_utf8_lossy(&output.stdout);
        if body.contains("\"message\": \"Not Found\"") {
            return Err("No GitHub release has been published yet".into());
        }

        let release: GitHubReleaseResponse = serde_json::from_str(&body)
            .map_err(|e| format!("Failed to parse release JSON: {}", e))?;

        let latest_tag = release.tag_name.trim_start_matches('v').to_string();
        let current_ver = CURRENT_VERSION.trim_start_matches('v');

        let has_update = Self::is_newer_version(&latest_tag, current_ver);

        let mut tarball_url = String::new();
        let mut sha256_url = None;
        let mut asset_size = None;

        for asset in release.assets {
            if asset.name.ends_with(".tar.gz") {
                tarball_url = asset.browser_download_url;
                asset_size = asset.size;
            } else if asset.name.ends_with(".sha256") || asset.name.ends_with(".sha256sum") {
                sha256_url = Some(asset.browser_download_url);
            }
        }

        if tarball_url.is_empty() {
            return Err(
                "No precompiled release binary archive (.tar.gz) found for this release".into(),
            );
        }

        Ok(UpdateInfo {
            current_version: format!("v{}", current_ver),
            latest_version: format!("v{}", latest_tag),
            has_update,
            release_notes: release
                .body
                .unwrap_or_else(|| "Routine maintenance and performance improvements.".into()),
            tarball_url,
            sha256_url,
            published_at: release.published_at.unwrap_or_else(|| "Unknown".into()),
            asset_size_bytes: asset_size,
        })
    }

    /// Compares two semantic version strings (e.g. "0.2.0" vs "0.1.0")
    pub fn is_newer_version(latest: &str, current: &str) -> bool {
        let parse_parts = |s: &str| -> Vec<u32> {
            s.split('.')
                .filter_map(|p| p.split('-').next().and_then(|v| v.parse().ok()))
                .collect()
        };

        let l_parts = parse_parts(latest);
        let c_parts = parse_parts(current);

        for (l, c) in l_parts.iter().zip(c_parts.iter()) {
            if l > c {
                return true;
            } else if l < c {
                return false;
            }
        }

        l_parts.len() > c_parts.len()
    }

    /// Downloads and applies the release tarball atomically
    pub async fn apply_update<F>(info: &UpdateInfo, progress: F) -> Result<(), String>
    where
        F: Fn(&str),
    {
        progress(&format!("Preparing update: {}", info.latest_version));

        // Use a user-private 0o700 staging directory (never world-writable /tmp) to prevent TOCTOU root escalation
        let base_cache = std::env::var("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .ok()
            .or_else(|| directories::BaseDirs::new().map(|b| b.cache_dir().to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let tmp_dir = base_cache.join(format!("corten_ota_update_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir)
            .map_err(|e| format!("Failed to create staging directory: {}", e))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp_dir, fs::Permissions::from_mode(0o700))
                .map_err(|e| format!("Failed to set staging directory permissions: {}", e))?;
        }

        let tarball_path = tmp_dir.join("update.tar.gz");

        // 1. Download Tarball
        progress(&format!("Downloading: {}", info.tarball_url));
        let dl_status = tokio::process::Command::new("curl")
            .args([
                "-L",
                "-f",
                "--proto",
                "=https",
                "--max-time",
                "120",
                &info.tarball_url,
                "-o",
                tarball_path.to_str().ok_or("Invalid temporary file path")?,
            ])
            .status()
            .await
            .map_err(|e| format!("Failed to start download: {}", e))?;

        if !dl_status.success() {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err("Failed to download update package (network error)".into());
        }

        // Verify downloaded archive is non-empty, matches expected size, and passes SHA256 if provided
        let dl_size = fs::metadata(&tarball_path).map(|m| m.len()).unwrap_or(0);
        if dl_size == 0
            || info
                .asset_size_bytes
                .is_some_and(|expected| expected > 0 && dl_size != expected)
        {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err(format!(
                "Downloaded archive size verification failed (received: {} bytes, expected: {:?}).",
                dl_size, info.asset_size_bytes
            ));
        }

        if let Some(ref sha_url) = info.sha256_url {
            progress("Downloading and verifying SHA256 checksum...");
            let sha_path = tmp_dir.join("update.tar.gz.sha256");
            let sha_status = tokio::process::Command::new("curl")
                .args([
                    "-fsSL",
                    "--proto",
                    "=https",
                    "--max-time",
                    "30",
                    sha_url,
                    "-o",
                    sha_path.to_str().ok_or("Invalid temporary checksum path")?,
                ])
                .status()
                .await
                .map_err(|e| format!("Failed to download SHA256 checksum: {}", e))?;

            if !sha_status.success() {
                let _ = fs::remove_dir_all(&tmp_dir);
                return Err("Failed to download SHA256 checksum file".into());
            }

            let expected_raw = fs::read_to_string(&sha_path)
                .map_err(|e| format!("Failed to read SHA256 checksum file: {}", e))?;
            let expected_hex = expected_raw
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if expected_hex.len() != 64 || !expected_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                let _ = fs::remove_dir_all(&tmp_dir);
                return Err("Invalid SHA256 checksum format in release asset".into());
            }

            let sum_out = tokio::process::Command::new("sha256sum")
                .arg(tarball_path.to_str().ok_or("Invalid archive path")?)
                .output()
                .await
                .map_err(|e| format!("Failed to run sha256sum: {}", e))?;
            if !sum_out.status.success() {
                let _ = fs::remove_dir_all(&tmp_dir);
                return Err("sha256sum failed on downloaded archive".into());
            }
            let actual_hex = String::from_utf8_lossy(&sum_out.stdout)
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if actual_hex != expected_hex {
                let _ = fs::remove_dir_all(&tmp_dir);
                return Err(format!(
                    "SHA256 checksum verification failed (expected {}, got {})",
                    expected_hex, actual_hex
                ));
            }
        }

        // 2. Extract Tarball
        progress("Extracting update package...");
        let extract_status = tokio::process::Command::new("tar")
            .args([
                "-xzf",
                tarball_path.to_str().ok_or("Invalid archive path")?,
                "--no-same-owner",
                "-C",
                tmp_dir.to_str().ok_or("Invalid staging directory path")?,
            ])
            .status()
            .await
            .map_err(|e| format!("Failed to run tar: {}", e))?;

        if !extract_status.success() {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err("Archive extraction failed".into());
        }

        // 3. Locate extracted binaries folder
        let mut bin_dir = None;
        if let Ok(entries) = fs::read_dir(&tmp_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let sub_bin = path.join("bin");
                    if sub_bin.exists() {
                        bin_dir = Some(sub_bin);
                        break;
                    }
                }
            }
        }

        let bin_src = bin_dir.unwrap_or_else(|| tmp_dir.clone());
        if !bin_src.join("corten-compositor").exists() && !bin_src.join("corten-session").exists() {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err("Extracted archive does not contain Corten release binaries".into());
        }

        // 4. Detect Install Location & perform an ACTUAL write probe (metadata.readonly() is always false for /usr/local/bin!)
        let target_prefix = Self::detect_install_prefix();
        progress(&format!("Installing binaries -> {:?}", target_prefix));

        let probe_path = target_prefix.join(format!(".corten_ota_probe_{}", std::process::id()));
        let is_writable = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe_path)
        {
            Ok(_) => {
                let _ = fs::remove_file(&probe_path);
                true
            }
            Err(_) => false,
        };

        let binaries = [
            "corten-compositor",
            "corten-session",
            "corten-welcome",
            "corten-panel",
            "corten-launcher",
            "corten-notify",
            "corten-settings",
            "corten-lock",
            "corten-greeter",
            "corten-widgets",
            "corten-files",
            "corten-monitor",
            "corten-snipper",
            "corten-wallpaper",
            "corten-polkit",
            "corten-portal",
            "cortenctl",
            "corten-ai",
            "corten-forge",
            "corten-update",
        ];

        if is_writable {
            // Unprivileged user-writable location (e.g. ~/.local/bin)
            for bin_name in &binaries {
                let src = bin_src.join(bin_name);
                if src.exists() {
                    let dest = target_prefix.join(bin_name);
                    let _ = fs::remove_file(&dest);
                    fs::copy(&src, &dest)
                        .map_err(|e| format!("Failed to copy {}: {}", bin_name, e))?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = fs::set_permissions(&dest, fs::Permissions::from_mode(0o755));
                    }
                }
            }
        } else {
            // System-wide install requires privilege escalation inside our 0o700 private staging dir
            progress("Authenticating privileges to write to system directory...");
            let install_script = tmp_dir.join("apply_sys.sh");
            let mut script_content = String::from("#!/bin/sh\nset -e\n");
            for bin_name in &binaries {
                let src = bin_src.join(bin_name);
                if src.exists() {
                    let dest = target_prefix.join(bin_name);
                    script_content.push_str(&format!(
                        "install -m 755 '{}' '{}'\n",
                        src.display(),
                        dest.display()
                    ));
                }
            }

            fs::write(&install_script, script_content)
                .map_err(|e| format!("Failed to write install script: {}", e))?;

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&install_script, fs::Permissions::from_mode(0o700))
                    .map_err(|e| format!("Failed to set script permissions: {}", e))?;
            }

            let pkexec_status = tokio::process::Command::new("pkexec")
                .arg(install_script.to_str().ok_or("Invalid script path")?)
                .status()
                .await
                .map_err(|e| format!("Failed to execute pkexec: {}", e))?;

            if !pkexec_status.success() {
                let _ = fs::remove_dir_all(&tmp_dir);
                return Err("Administrator authorization denied, update cancelled".into());
            }
        }

        // 5. Live Reloading / Notifications
        progress("Live-reloading desktop services...");
        Self::hot_reload_services();

        progress(&format!(
            "Corten Desktop successfully updated to {}!",
            info.latest_version
        ));

        let lang = corten_config::load_appearance_language_code()
            .as_deref()
            .map(corten_i18n::Language::from_code)
            .unwrap_or_else(corten_i18n::Language::detect_system);

        // Desktop Notification
        let body = if lang == corten_i18n::Language::Tr {
            format!(
                "Sisteminiz başarıyla {} sürümüne güncellendi.",
                info.latest_version
            )
        } else {
            format!("Your system has been updated to {}.", info.latest_version)
        };
        let _ = Command::new("notify-send")
            .args([
                "-a",
                "Corten OTA",
                "-i",
                "system-software-update",
                lang.tr_en("Corten Desktop Updated", "Corten Desktop Güncellendi"),
                &body,
            ])
            .spawn();

        let _ = fs::remove_dir_all(&tmp_dir);
        Ok(())
    }

    fn detect_install_prefix() -> PathBuf {
        if let Ok(output) = Command::new("which").arg("corten-compositor").output()
            && output.status.success()
        {
            let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if let Some(parent) = Path::new(&path_str).parent() {
                return parent.to_path_buf();
            }
        }

        // Fallbacks
        if let Some(home) = directories::BaseDirs::new() {
            let user_bin = home.home_dir().join(".local/bin");
            if user_bin.exists() {
                return user_bin;
            }
        }

        PathBuf::from("/usr/local/bin")
    }

    fn hot_reload_services() {
        info!("Hot-reloading Corten Desktop UI components...");
        // Signal components that actually handle SIGUSR1 (never send unhandled SIGHUP to corten-panel!)
        let _ = Command::new("pkill")
            .args(["-USR1", "-x", "corten-widgets"])
            .spawn();
        let _ = Command::new("pkill")
            .args(["-USR1", "-x", "corten-wallpaper"])
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_newer_version_semver() {
        assert!(CortenUpdater::is_newer_version("0.2.0", "0.1.0"));
        assert!(CortenUpdater::is_newer_version("0.1.1", "0.1.0"));
        assert!(CortenUpdater::is_newer_version("1.0.0", "0.9.9"));
        assert!(CortenUpdater::is_newer_version("0.1.0.1", "0.1.0"));

        assert!(!CortenUpdater::is_newer_version("0.1.0", "0.1.0"));
        assert!(!CortenUpdater::is_newer_version("0.0.9", "0.1.0"));
        assert!(!CortenUpdater::is_newer_version("0.1.0", "0.2.0"));
    }
}
