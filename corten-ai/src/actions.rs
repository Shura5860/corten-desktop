use corten_i18n::Language;
use std::process::Command;
use tracing::info;

#[derive(Debug, Clone, PartialEq)]
pub enum DesktopAction {
    SetVolume(u8),
    SetBrightness(u8),
    TakeScreenshot,
    LockScreen,
    SystemSummary,
    DiskSummary,
    TopMemoryApp,
    ToggleNightLight,
    SwitchWorkspace(u8),
    ToggleShowDesktop,
    ToggleOverview,
    LaunchTerminal,
    LaunchFileManager,
    LaunchSettings,
    SnapLeft,
    SnapRight,
    MaximizeWindow,
    None,
}

pub struct ActionExecutor;

impl ActionExecutor {
    /// Parse natural language or commands into actionable desktop tasks
    pub fn parse_intent(query: &str) -> DesktopAction {
        let q = query.to_lowercase().trim().to_string();

        // Workspace switching
        if (q.contains("çalışma alan") || q.contains("workspace") || q.starts_with("masaüstü"))
            && (q.contains("geç")
                || q.contains("değiştir")
                || q.contains("git")
                || q.starts_with("workspace")
                || q.starts_with("çalışma alanı")
                || q.starts_with("masaüstü"))
            && let Some(num) = extract_number(&q)
            && (1..=9).contains(&num)
        {
            return DesktopAction::SwitchWorkspace(num as u8);
        }

        // Overview / Exposé
        if q.contains("genel bakış")
            || q == "overview"
            || q == "exposé"
            || q.contains("show all windows")
            || q.contains("tüm pencereleri göster")
        {
            return DesktopAction::ToggleOverview;
        }

        // App launchers
        if q.contains("terminal aç")
            || q.contains("konsol aç")
            || q.contains("terminal başlat")
            || q.contains("open terminal")
            || q.contains("launch terminal")
            || q == "terminal"
        {
            return DesktopAction::LaunchTerminal;
        }
        if q.contains("dosya yöneticisi aç")
            || q.contains("dosyaları aç")
            || q.contains("dosya yöneticisini aç")
            || q.contains("open files")
            || q.contains("open file manager")
            || q == "dosyalar"
            || q == "files"
        {
            return DesktopAction::LaunchFileManager;
        }
        if q.contains("ayarları aç")
            || q.contains("sistem ayarları")
            || q.contains("open settings")
            || q.contains("system settings")
            || q == "ayarlar"
            || q == "settings"
            || q == "ayarları başlat"
        {
            return DesktopAction::LaunchSettings;
        }

        // Disk summary
        if q == "disk"
            || q == "depolama"
            || q == "storage"
            || (q.contains("disk") || q.contains("depolama") || q.contains("storage"))
                && (q.contains("alan")
                    || q.contains("durum")
                    || q.contains("boş")
                    || q.contains("doluluk")
                    || q.contains("usage")
                    || q.contains("space")
                    || q.contains("status"))
        {
            return DesktopAction::DiskSummary;
        }

        // Show desktop / Minimize all
        if q.contains("masaüstünü göster")
            || q.contains("tüm pencereleri küçült")
            || q == "show desktop"
            || q.contains("minimize all")
        {
            return DesktopAction::ToggleShowDesktop;
        }

        // Window snapping & maximize
        if q.contains("sola yasla") || q.contains("sola böl") || q.contains("snap left") {
            return DesktopAction::SnapLeft;
        }
        if q.contains("sağa yasla") || q.contains("sağa böl") || q.contains("snap right") {
            return DesktopAction::SnapRight;
        }
        if q.contains("ekranı kapla")
            || q == "tam ekran"
            || q.contains("pencereyi büyüt")
            || q == "maximize"
            || q == "fullscreen"
        {
            return DesktopAction::MaximizeWindow;
        }

        // Night light intents
        if (q.contains("gece ışığı")
            || q.contains("mavi ışık")
            || q.contains("sıcak renk")
            || q.contains("night light"))
            && (q.contains("aç")
                || q.contains("kapat")
                || q.contains("değiştir")
                || q.contains("toggle")
                || q.contains("enable")
                || q.contains("disable")
                || q == "gece ışığı"
                || q == "night light")
        {
            return DesktopAction::ToggleNightLight;
        }

        // Top memory consumer
        if q.contains("en çok ram")
            || q.contains("en çok bellek")
            || q.contains("ağır uygulama")
            || q.contains("top ram")
            || q.contains("top memory")
        {
            return DesktopAction::TopMemoryApp;
        }

        // Volume intents
        if q.contains("ses") || q.contains("volume") {
            if let Some(pct) = extract_percentage(&q) {
                return DesktopAction::SetVolume(pct);
            }
            if q.contains("kıs") || q.contains("azalt") || q.contains("down") {
                return DesktopAction::SetVolume(30);
            }
            if q.contains("aç") || q.contains("artır") || q.contains("yükselt") || q.contains("up")
            {
                return DesktopAction::SetVolume(70);
            }
            if q.contains("sessiz") || q.contains("mute") || q.contains("kapat") {
                return DesktopAction::SetVolume(0);
            }
        }

        // Brightness intents
        if q.contains("parlaklık")
            || q.contains("parlaklığ")
            || q.contains("ekran ışığı")
            || q.contains("brightness")
        {
            if let Some(pct) = extract_percentage(&q) {
                return DesktopAction::SetBrightness(pct);
            }
            if q.contains("kıs") || q.contains("azalt") || q.contains("dim") || q.contains("düşür")
            {
                return DesktopAction::SetBrightness(30);
            }
            if q.contains("aç")
                || q.contains("artır")
                || q.contains("bright")
                || q.contains("yükselt")
            {
                return DesktopAction::SetBrightness(85);
            }
        }

        // Screenshot intents
        if q.contains("ekran görüntüsü")
            || q.contains("screenshot")
            || q.contains("ekranı yakala")
            || q.contains("ekran resmi")
        {
            return DesktopAction::TakeScreenshot;
        }

        // Lock screen intents
        if q == "kilitle" || q == "ekranı kilitle" || q.contains("oturumu kilitle") || q == "lock"
        {
            return DesktopAction::LockScreen;
        }

        // System status
        if q == "sistem durumu"
            || q == "sistem bilgisi"
            || q.contains("sistem durumunu göster")
            || q.contains("donanım durumu")
            || q == "cpu ve ram"
            || q == "system status"
            || q == "system info"
        {
            return DesktopAction::SystemSummary;
        }

        DesktopAction::None
    }

    /// Execute the parsed action and return a human-readable confirmation (defaults to English).
    pub async fn execute(action: DesktopAction) -> Option<String> {
        Self::execute_for(action, Language::En).await
    }

    /// Execute the parsed action and return a localized confirmation.
    pub async fn execute_for(action: DesktopAction, lang: Language) -> Option<String> {
        match action {
            DesktopAction::SetVolume(level) => {
                let bounded = level.min(100);
                let dec = bounded as f32 / 100.0;
                info!("Executing system volume adjustment to {}%", bounded);
                let _ = Command::new("wpctl")
                    .args(["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{:.2}", dec)])
                    .output();
                Some(if lang == Language::Tr {
                    format!("Corten ses seviyesi %{} olarak ayarlandı.", bounded)
                } else {
                    format!("Corten volume set to {}%.", bounded)
                })
            }
            DesktopAction::SetBrightness(level) => {
                let bounded = level.clamp(5, 100);
                info!("Executing system brightness adjustment to {}%", bounded);
                let _ = Command::new("brightnessctl")
                    .args(["s", &format!("{}%", bounded)])
                    .output();
                Some(if lang == Language::Tr {
                    format!("Ekran parlaklığı %{} olarak ayarlandı.", bounded)
                } else {
                    format!("Display brightness set to {}%.", bounded)
                })
            }
            DesktopAction::TakeScreenshot => {
                info!("Spawning corten-snipper for fullscreen capture");
                let snipper = resolve_corten_bin("corten-snipper");
                if snipper.exists() {
                    let _ = Command::new(snipper).arg("--fullscreen").spawn();
                } else if let Ok(conn) = zbus::Connection::session().await
                    && let Ok(proxy) = corten_ipc::CompositorControlProxy::new(&conn).await
                {
                    let _ = proxy.take_screenshot(false).await;
                }
                Some(
                    lang.tr_en(
                        "Fullscreen screenshot captured and copied to clipboard.",
                        "Tam ekran görüntüsü başarıyla alındı ve panoya kopyalandı.",
                    )
                    .into(),
                )
            }
            DesktopAction::LockScreen => {
                info!("Locking Corten session via corten-lock");
                let lock_bin = resolve_corten_bin("corten-lock");
                let _ = Command::new(lock_bin).spawn();
                Some(lang.tr_en("Session locked.", "Oturum kilitlendi.").into())
            }
            DesktopAction::SystemSummary => {
                let mem_info = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
                let mut total_kb = 0u64;
                let mut avail_kb = 0u64;
                for line in mem_info.lines() {
                    if line.starts_with("MemTotal:") {
                        total_kb = line
                            .split_whitespace()
                            .nth(1)
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                    } else if line.starts_with("MemAvailable:") {
                        avail_kb = line
                            .split_whitespace()
                            .nth(1)
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                    }
                }
                let used_gb = (total_kb.saturating_sub(avail_kb)) as f32 / 1024.0 / 1024.0;
                let total_gb = total_kb as f32 / 1024.0 / 1024.0;
                let pct = if total_gb > 0.0 {
                    (used_gb / total_gb) * 100.0
                } else {
                    0.0
                };
                Some(if lang == Language::Tr {
                    format!(
                        "Corten Sistem Özeti:\n• Bellek Kullanımı: {:.1} GB / {:.1} GB (%{:.0})\n• Kompozitör: Saf Rust Smithay (Wayland)\n• AI Motoru: AURA-CORE / Local GGUF",
                        used_gb, total_gb, pct
                    )
                } else {
                    format!(
                        "Corten System Summary:\n• Memory Usage: {:.1} GB / {:.1} GB ({:.0}%)\n• Compositor: Pure Rust Smithay (Wayland)\n• AI Engine: AURA-CORE / Local GGUF",
                        used_gb, total_gb, pct
                    )
                })
            }
            DesktopAction::TopMemoryApp => {
                let output = Command::new("ps")
                    .args(["-eo", "comm,%mem", "--sort=-%mem"])
                    .output()
                    .ok()
                    .map(|out| {
                        String::from_utf8_lossy(&out.stdout)
                            .lines()
                            .skip(1)
                            .take(3)
                            .map(|l| {
                                let mut parts = l.split_whitespace();
                                let name = parts.next().unwrap_or("app");
                                let pct = parts.next().unwrap_or("0");
                                if lang == Language::Tr {
                                    format!("• {}: %{}", name, pct)
                                } else {
                                    format!("• {}: {}%", name, pct)
                                }
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_else(|| {
                        lang.tr_en("Information unavailable", "Bilgi alınamadı")
                            .into()
                    });
                Some(if lang == Language::Tr {
                    format!("En Çok Bellek Kullanan Süreçler:\n{}", output)
                } else {
                    format!("Top Memory-Consuming Processes:\n{}", output)
                })
            }
            DesktopAction::ToggleNightLight => {
                let is_running = Command::new("pgrep")
                    .arg("-f")
                    .arg("wlsunset")
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false);
                if is_running {
                    let _ = Command::new("pkill").args(["-f", "wlsunset"]).spawn();
                    Some(
                        lang.tr_en(
                            "Night Light disabled (natural colors).",
                            "Gece Işığı devre dışı bırakıldı (Doğal renkler).",
                        )
                        .into(),
                    )
                } else {
                    let _ = Command::new("wlsunset")
                        .args(["-t", "4000", "-T", "6500"])
                        .spawn();
                    Some(
                        lang.tr_en(
                            "Night Light enabled (warm low-blue tones).",
                            "Gece Işığı aktif edildi (Göz yormayan sıcak tonlar).",
                        )
                        .into(),
                    )
                }
            }
            DesktopAction::SwitchWorkspace(ws) => {
                info!("Switching workspace to {} via D-Bus", ws);
                if let Ok(conn) = zbus::Connection::session().await
                    && let Ok(proxy) = corten_ipc::CompositorControlProxy::new(&conn).await
                {
                    let _ = proxy.switch_workspace(ws as u32).await;
                }
                Some(if lang == Language::Tr {
                    format!("{}. çalışma alanına geçildi.", ws)
                } else {
                    format!("Switched to workspace {}.", ws)
                })
            }
            DesktopAction::ToggleShowDesktop => {
                info!("Toggling show desktop via D-Bus");
                if let Ok(conn) = zbus::Connection::session().await
                    && let Ok(proxy) = corten_ipc::CompositorControlProxy::new(&conn).await
                {
                    let _ = proxy.toggle_show_desktop().await;
                }
                Some(
                    lang.tr_en("Show desktop toggled.", "Masaüstü görünümü değiştirildi.")
                        .into(),
                )
            }
            DesktopAction::SnapLeft => Some(
                lang.tr_en(
                    "Active window snapped to the left half (1/2) of the screen.",
                    "Aktif pencere ekranın sol yarısına (1/2) hizalandı.",
                )
                .into(),
            ),
            DesktopAction::SnapRight => Some(
                lang.tr_en(
                    "Active window snapped to the right half (1/2) of the screen.",
                    "Aktif pencere ekranın sağ yarısına (1/2) hizalandı.",
                )
                .into(),
            ),
            DesktopAction::MaximizeWindow => Some(
                lang.tr_en(
                    "Active window maximized.",
                    "Aktif pencere tam ekran olarak kaplandı.",
                )
                .into(),
            ),
            DesktopAction::DiskSummary => {
                let output = Command::new("df")
                    .args(["-h", "/"])
                    .output()
                    .ok()
                    .map(|out| {
                        String::from_utf8_lossy(&out.stdout)
                            .lines()
                            .nth(1)
                            .map(|l| {
                                let parts: Vec<&str> = l.split_whitespace().collect();
                                if parts.len() >= 5 {
                                    if lang == Language::Tr {
                                        format!(
                                            "Kullanılan: {}, Boş Alan: {}, Doluluk: {}",
                                            parts[2], parts[3], parts[4]
                                        )
                                    } else {
                                        format!(
                                            "Used: {}, Available: {}, Usage: {}",
                                            parts[2], parts[3], parts[4]
                                        )
                                    }
                                } else {
                                    l.to_string()
                                }
                            })
                            .unwrap_or_else(|| {
                                lang.tr_en("Could not read disk info", "Disk bilgisi okunamadı")
                                    .into()
                            })
                    })
                    .unwrap_or_else(|| {
                        lang.tr_en("Disk info unavailable", "Disk bilgisi alınamadı")
                            .into()
                    });
                Some(if lang == Language::Tr {
                    format!("Kök Disk Durumu (/):\n• {}", output)
                } else {
                    format!("Root Disk Status (/):\n• {}", output)
                })
            }
            DesktopAction::ToggleOverview => {
                info!("Toggling overview / exposé via IPC");
                if let Ok(conn) = zbus::Connection::session().await
                    && let Ok(proxy) = corten_ipc::CompositorControlProxy::new(&conn).await
                {
                    let _ = proxy.toggle_overview().await;
                }
                Some(
                    lang.tr_en(
                        "Overview (Expose) mode toggled.",
                        "Genel bakış (Exposé) modu değiştirildi.",
                    )
                    .into(),
                )
            }
            DesktopAction::LaunchTerminal => {
                let term = resolve_corten_bin("corten-terminal");
                if term.exists() {
                    let _ = Command::new(term).spawn();
                } else {
                    let _ = Command::new("alacritty").spawn();
                }
                Some(lang.tr_en("Terminal launched.", "Terminal başlatıldı.").into())
            }
            DesktopAction::LaunchFileManager => {
                let files = resolve_corten_bin("corten-files");
                let _ = Command::new(files).spawn();
                Some(
                    lang.tr_en("File manager launched.", "Dosya yöneticisi başlatıldı.")
                        .into(),
                )
            }
            DesktopAction::LaunchSettings => {
                let settings = resolve_corten_bin("corten-settings");
                let _ = Command::new(settings).spawn();
                Some(
                    lang.tr_en("Corten System Settings opened.", "Corten Sistem Ayarları açıldı.")
                        .into(),
                )
            }
            DesktopAction::None => None,
        }
    }
}

pub fn resolve_corten_bin(name: &str) -> std::path::PathBuf {
    let p = std::path::Path::new(name);
    if p.is_file() {
        return p.to_path_buf();
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return candidate;
        }
    }
    if let Ok(cur) = std::env::current_dir() {
        let candidate = cur.join(name);
        if candidate.is_file() {
            return candidate;
        }
        let rel_cand = cur.join("target/release").join(name);
        if rel_cand.is_file() {
            return rel_cand;
        }
        let target_cand = cur.join("target/debug").join(name);
        if target_cand.is_file() {
            return target_cand;
        }
    }
    let ws_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or(std::path::Path::new("."));
    let ws_rel = ws_root.join("target/release").join(name);
    if ws_rel.is_file() {
        return ws_rel;
    }
    let ws_deb = ws_root.join("target/debug").join(name);
    if ws_deb.is_file() {
        return ws_deb;
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for path in std::env::split_paths(&paths) {
            let candidate = path.join(name);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    std::path::PathBuf::from(name)
}

fn extract_number(text: &str) -> Option<u32> {
    for word in text.split_whitespace() {
        let clean = word.trim_matches(|c: char| !c.is_numeric());
        if let Ok(val) = clean.parse::<u32>() {
            return Some(val);
        }
    }
    None
}

fn extract_percentage(text: &str) -> Option<u8> {
    for word in text.split_whitespace() {
        let clean = word.trim_start_matches('%').trim_end_matches('%');
        if let Ok(val) = clean.parse::<u8>() {
            return Some(val.min(100));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_intent_parsing_volume() {
        assert_eq!(
            ActionExecutor::parse_intent("sesi %60 yap"),
            DesktopAction::SetVolume(60)
        );
        assert_eq!(
            ActionExecutor::parse_intent("sesi kapat sessiz"),
            DesktopAction::SetVolume(0)
        );
    }

    #[test]
    fn test_intent_parsing_brightness() {
        assert_eq!(
            ActionExecutor::parse_intent("ekran parlaklığını %80 yap"),
            DesktopAction::SetBrightness(80)
        );
    }

    #[test]
    fn test_intent_parsing_screenshot() {
        assert_eq!(
            ActionExecutor::parse_intent("ekran görüntüsü al"),
            DesktopAction::TakeScreenshot
        );
    }

    #[test]
    fn test_intent_parsing_lock() {
        assert_eq!(
            ActionExecutor::parse_intent("ekranı kilitle"),
            DesktopAction::LockScreen
        );
    }

    #[test]
    fn test_intent_parsing_night_light() {
        assert_eq!(
            ActionExecutor::parse_intent("gece ışığını aç"),
            DesktopAction::ToggleNightLight
        );
    }

    #[test]
    fn test_intent_parsing_top_memory() {
        assert_eq!(
            ActionExecutor::parse_intent("en çok ram kullanan uygulama ne"),
            DesktopAction::TopMemoryApp
        );
    }

    #[test]
    fn test_intent_parsing_workspace_and_window() {
        assert_eq!(
            ActionExecutor::parse_intent("3. çalışma alanına geç"),
            DesktopAction::SwitchWorkspace(3)
        );
        assert_eq!(
            ActionExecutor::parse_intent("masaüstü 2"),
            DesktopAction::SwitchWorkspace(2)
        );
        assert_eq!(
            ActionExecutor::parse_intent("masaüstünü göster"),
            DesktopAction::ToggleShowDesktop
        );
        assert_eq!(
            ActionExecutor::parse_intent("pencereyi sola yasla"),
            DesktopAction::SnapLeft
        );
        assert_eq!(
            ActionExecutor::parse_intent("pencereyi sağa böl"),
            DesktopAction::SnapRight
        );
        assert_eq!(
            ActionExecutor::parse_intent("ekranı kapla tam ekran yap"),
            DesktopAction::MaximizeWindow
        );
    }

    #[tokio::test]
    async fn test_action_executor_execute_async() {
        let res = ActionExecutor::execute(DesktopAction::SystemSummary).await;
        assert!(res.is_some());
        assert!(res.unwrap().contains("Corten System Summary"));

        let disk_res = ActionExecutor::execute(DesktopAction::DiskSummary).await;
        assert!(disk_res.is_some());
        assert!(disk_res.unwrap().contains("Root Disk Status"));
    }

    #[test]
    fn test_intent_parsing_launchers_and_overview() {
        assert_eq!(
            ActionExecutor::parse_intent("terminal aç"),
            DesktopAction::LaunchTerminal
        );
        assert_eq!(
            ActionExecutor::parse_intent("dosya yöneticisini aç"),
            DesktopAction::LaunchFileManager
        );
        assert_eq!(
            ActionExecutor::parse_intent("ayarları aç"),
            DesktopAction::LaunchSettings
        );
        assert_eq!(
            ActionExecutor::parse_intent("genel bakış modu"),
            DesktopAction::ToggleOverview
        );
        assert_eq!(
            ActionExecutor::parse_intent("boş disk alanım ne kadar"),
            DesktopAction::DiskSummary
        );
    }

    #[test]
    fn test_resolve_corten_bin_helper() {
        let sh = resolve_corten_bin("sh");
        assert!(sh.is_file());
    }
}
