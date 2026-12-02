use std::time::Duration;
use tracing::info;

use corten_update::{CURRENT_VERSION, CortenUpdater};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt::init();

    let args: Vec<String> = std::env::args().collect();
    let command = args.get(1).map(|s| s.as_str()).unwrap_or("check");

    match command {
        "check" | "--check" | "-c" => {
            println!("Corten Desktop OTA Update Check");
            println!("--------------------------------------------------");
            println!("Current Version : v{}", CURRENT_VERSION);

            match CortenUpdater::check_for_updates().await {
                Ok(info) => {
                    println!("Latest Version  : {}", info.latest_version);
                    println!("Published At    : {}", info.published_at);
                    if let Some(bytes) = info.asset_size_bytes {
                        println!(
                            "Package Size    : {:.1} MB",
                            bytes as f64 / (1024.0 * 1024.0)
                        );
                    }
                    println!("--------------------------------------------------");
                    if info.has_update {
                        println!("* NEW UPDATE AVAILABLE!");
                        println!("\nRelease Notes:\n{}", info.release_notes);
                        println!("\nTo apply the update, run: corten-update apply");
                    } else {
                        println!("Your system is up to date.");
                    }
                }
                Err(err) => {
                    eprintln!("Update check failed: {}", err);
                }
            }
        }
        "apply" | "--apply" | "-a" | "upgrade" => {
            println!("Applying Corten Desktop Update...");
            println!("--------------------------------------------------");

            match CortenUpdater::check_for_updates().await {
                Ok(info) => {
                    if !info.has_update && !args.iter().any(|a| a == "--force") {
                        println!(
                            "Your system is already on the latest version ({}).",
                            info.current_version
                        );
                        println!("To reinstall anyway, run: corten-update apply --force");
                        return Ok(());
                    }

                    println!("New Version : {}", info.latest_version);
                    let res = CortenUpdater::apply_update(&info, |msg| {
                        println!("==> {}", msg);
                    })
                    .await;

                    match res {
                        Ok(()) => println!("\nUpdate completed successfully!"),
                        Err(e) => eprintln!("\nUpdate failed: {}", e),
                    }
                }
                Err(err) => {
                    eprintln!("Failed to fetch update info: {}", err);
                }
            }
        }
        "daemon" | "--daemon" => {
            info!("Corten OTA Update Daemon started (interval: 4 hours)...");
            loop {
                if let Ok(info) = CortenUpdater::check_for_updates().await
                    && info.has_update
                {
                    info!("New update detected: {}", info.latest_version);
                    let lang = corten_config::ConfigManager::<corten_config::AppearanceConfig>::load_or_default(
                        "appearance",
                    )
                    .map(|c| corten_i18n::Language::from_code(&c.get().language))
                    .unwrap_or_else(|_| corten_i18n::Language::detect_system());
                    let body = if lang == corten_i18n::Language::Tr {
                        format!(
                            "Yeni sürüm ({}) yayınlandı. Güncellemek için Corten Forge'u açın.",
                            info.latest_version
                        )
                    } else {
                        format!(
                            "Version {} is available. Open Corten Forge to update.",
                            info.latest_version
                        )
                    };
                    let _ = std::process::Command::new("notify-send")
                        .args([
                            "-a",
                            "Corten OTA",
                            "-i",
                            "system-software-update",
                            lang.tr_en(
                                "Corten Desktop Update Available",
                                "Corten Desktop Güncellemesi Mevcut",
                            ),
                            &body,
                        ])
                        .spawn();
                }
                // Sleep for 4 hours
                tokio::time::sleep(Duration::from_secs(4 * 3600)).await;
            }
        }
        "version" | "--version" | "-v" => {
            println!("corten-update v{}", CURRENT_VERSION);
        }
        _ => {
            println!("Corten Desktop OTA Updater (corten-update)");
            println!("Usage: corten-update [COMMAND]\n");
            println!("Commands:");
            println!("  check     Check latest release version and release notes (default)");
            println!("  apply     Download and install the latest update");
            println!("  daemon    Periodically check for updates in the background");
            println!("  version   Show version information");
        }
    }

    Ok(())
}
