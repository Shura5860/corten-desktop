use std::borrow::Cow;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tracing::{error, info};
use zbus::connection::Builder;
use zbus::interface;

use corten_config::{AppearanceConfig, ConfigManager, DisplaySettingsConfig, ThemeModeChoice};
use corten_i18n::Language;
use corten_theme::iced_styles::{acrylic_glass_style, input_style};
use corten_theme::{
    Icon, LUCIDE_FONT, LUCIDE_FONT_BYTES, Motion, NOTO_SANS, NOTO_SANS_BYTES, Palette,
    PatinaVariant, Radius, Spacing, ThemeMode, Transition, Typography,
};
use iced::keyboard::Key;
use iced::keyboard::key::Named;
use iced::widget::{
    Space, button, column, container, horizontal_space, image, mouse_area, row, scrollable, text,
    text_input,
};
use iced::{Alignment, Element, Event, Length, Subscription, event};
use iced_layershell::Application;
use iced_layershell::actions::LayershellCustomActions;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::{LayerShellSettings, Settings};
use iced_runtime::Task;

mod calc;
mod clipboard;
mod config;
mod entries;
mod files;
mod projects;

fn resolve_binary(name: &str) -> Option<std::path::PathBuf> {
    let p = std::path::Path::new(name);
    if p.is_file() {
        return Some(p.to_path_buf());
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Ok(cur) = std::env::current_dir() {
        let candidate = cur.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        let rel_cand = cur.join("target/release").join(name);
        if rel_cand.is_file() {
            return Some(rel_cand);
        }
        let target_cand = cur.join("target/debug").join(name);
        if target_cand.is_file() {
            return Some(target_cand);
        }
    }
    let ws_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or(std::path::Path::new("."));
    let ws_rel = ws_root.join("target/release").join(name);
    if ws_rel.is_file() {
        return Some(ws_rel);
    }
    let ws_deb = ws_root.join("target/debug").join(name);
    if ws_deb.is_file() {
        return Some(ws_deb);
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for path in std::env::split_paths(&paths) {
            let candidate = path.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn launch_fallback_chain(spec: &str) -> std::io::Result<()> {
    let mut last_error = None;
    for candidate in spec.split("||") {
        let trimmed = candidate.trim();
        let mut argv = trimmed.split_whitespace();
        let Some(program) = argv.next() else { continue };

        // If candidate contains shell operators, execute via sh -c if binary exists
        if (trimmed.contains('>')
            || trimmed.contains('|')
            || trimmed.contains('&')
            || trimmed.contains('~'))
            && resolve_binary(program).is_some()
        {
            match Command::new("sh").arg("-c").arg(trimmed).spawn() {
                Ok(_) => return Ok(()),
                Err(e) => {
                    last_error = Some(e);
                    continue;
                }
            }
        }

        if let Some(resolved) = resolve_binary(program) {
            match Command::new(resolved).args(argv).spawn() {
                Ok(_) => return Ok(()),
                Err(error) => last_error = Some(error),
            }
        }
    }
    Err(last_error.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no executable candidate found",
        )
    }))
}

fn app_icon_char(entry: &AppEntry) -> char {
    let lower_name = entry.name.to_lowercase();
    let lower_exec = entry.exec.to_lowercase();
    let lower_icon = entry.icon.as_deref().unwrap_or("").to_lowercase();
    let cat = entry.categories.join(" ").to_lowercase();
    let combined = format!("{} {} {} {}", lower_name, lower_exec, lower_icon, cat);

    if combined.contains("term")
        || combined.contains("alacritty")
        || combined.contains("kitty")
        || combined.contains("foot")
        || combined.contains("bash")
    {
        Icon::TERMINAL
    } else if combined.contains("firefox")
        || combined.contains("chrom")
        || combined.contains("brave")
        || combined.contains("zen")
        || combined.contains("browser")
        || combined.contains("web")
        || combined.contains("internet")
    {
        Icon::GLOBE
    } else if combined.contains("code")
        || combined.contains("rust")
        || combined.contains("nvim")
        || combined.contains("emacs")
        || combined.contains("vim")
        || combined.contains("ide")
        || combined.contains("develop")
    {
        Icon::CODE
    } else if combined.contains("file")
        || combined.contains("thunar")
        || combined.contains("nautilus")
        || combined.contains("dolphin")
        || combined.contains("corten-files")
        || combined.contains("manager")
    {
        Icon::FOLDER
    } else if combined.contains("setting")
        || combined.contains("corten-settings")
        || combined.contains("config")
        || combined.contains("control")
        || combined.contains("pref")
    {
        Icon::SETTINGS
    } else if combined.contains("music")
        || combined.contains("spotify")
        || combined.contains("vlc")
        || combined.contains("mpv")
        || combined.contains("audio")
        || combined.contains("sound")
    {
        Icon::MUSIC
    } else if combined.contains("image")
        || combined.contains("photo")
        || combined.contains("paint")
        || combined.contains("gimp")
        || combined.contains("inkscape")
        || combined.contains("draw")
    {
        Icon::APP_WINDOW
    } else if combined.contains("system")
        || combined.contains("monitor")
        || combined.contains("cpu")
        || combined.contains("task")
        || combined.contains("htop")
    {
        Icon::CPU
    } else if combined.contains("calc")
        || combined.contains("office")
        || combined.contains("writer")
        || combined.contains("document")
        || combined.contains("pdf")
        || combined.contains("note")
    {
        Icon::CLIPBOARD
    } else if combined.contains("lock")
        || combined.contains("key")
        || combined.contains("pass")
        || combined.contains("auth")
    {
        Icon::LOCK
    } else if combined.contains("mail")
        || combined.contains("thunderbird")
        || combined.contains("chat")
        || combined.contains("discord")
        || combined.contains("telegram")
    {
        Icon::BELL
    } else if combined.contains("ai")
        || combined.contains("corten-ai")
        || combined.contains("assistant")
    {
        Icon::CPU
    } else {
        Icon::APP_WINDOW
    }
}

fn render_app_icon<'a, M: 'a>(entry: &AppEntry, size: f32, primary: iced::Color) -> Element<'a, M> {
    if let Some(ref icon_path) = entry.icon_path {
        iced::widget::image(image::Handle::from_path(icon_path))
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .into()
    } else {
        let sym = app_icon_char(entry);
        container(text(sym).font(LUCIDE_FONT).size(size * 0.55).color(primary))
            .center_x(Length::Fixed(size))
            .center_y(Length::Fixed(size))
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(iced::Color::from_rgba(
                    primary.r, primary.g, primary.b, 0.14,
                ))),
                border: iced::Border {
                    color: iced::Color::from_rgba(primary.r, primary.g, primary.b, 0.30),
                    width: 1.0,
                    radius: iced::border::Radius::from(size * 0.25),
                },
                ..Default::default()
            })
            .into()
    }
}

fn render_smart_empty_state<'a>(
    query: &'a str,
    palette: Palette,
    lang: Language,
) -> Element<'a, Message> {
    let clean_query = query.trim();
    if clean_query.is_empty() {
        return container(
            column![
                text(lang.tr_en(
                    "No matching apps or files found",
                    "Eşleşen uygulama veya dosya bulunamadı",
                ))
                .size(Typography::BODY)
                .color(palette.text_muted.to_iced()),
                text(lang.tr_en(
                    "Try another search term or check installed applications",
                    "Başka bir arama terimi deneyin veya kurulu uygulamaları kontrol edin",
                ))
                .size(Typography::CAPTION)
                .color(palette.border.to_iced()),
            ]
            .spacing(Spacing::XXS)
            .align_x(Alignment::Center),
        )
        .padding(Spacing::LG)
        .center_x(Length::Fill)
        .into();
    }

    let q_term = clean_query.to_string();
    let q_web = clean_query.to_string();
    let q_files = clean_query.to_string();

    let term_btn = button(
        row![
            container(
                text(Icon::TERMINAL)
                    .font(LUCIDE_FONT)
                    .size(16.0)
                    .color(palette.primary.to_iced())
            )
            .width(Length::Fixed(24.0))
            .center_x(Length::Fill),
            column![
                row![
                    text(lang.tr_en("Run in Terminal: ", "Terminalde Çalıştır: "))
                        .size(12.0)
                        .color(palette.text_primary.to_iced()),
                    text(clean_query)
                        .size(12.0)
                        .font(iced::Font::MONOSPACE)
                        .color(palette.primary.to_iced()),
                ]
                .spacing(4),
                text(lang.tr_en(
                    "Executes the command inside a terminal console",
                    "Komutu terminal konsolunda yürütür",
                ))
                .size(10.0)
                .color(palette.text_muted.to_iced()),
            ]
            .spacing(2)
            .width(Length::Fill),
            container(text("[Enter]").size(10.0).color(palette.primary.to_iced()))
                .padding([2, 6])
                .style(move |_| container::Style {
                    background: Some(iced::Background::Color(iced::Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        0.15
                    ))),
                    border: iced::Border {
                        color: iced::Color::from_rgba(
                            palette.primary.r,
                            palette.primary.g,
                            palette.primary.b,
                            0.35
                        ),
                        width: 1.0,
                        radius: iced::border::Radius::from(4.0),
                    },
                    ..Default::default()
                }),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([8, 12])
    .style(move |_, status| {
        let bg = match status {
            button::Status::Hovered => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08),
            _ => {
                iced::Color::from_rgba(palette.surface.r, palette.surface.g, palette.surface.b, 0.8)
            }
        };
        button::Style {
            background: Some(iced::Background::Color(bg)),
            border: iced::Border {
                color: iced::Color::from_rgba(
                    palette.primary.r,
                    palette.primary.g,
                    palette.primary.b,
                    0.4,
                ),
                width: 1.0,
                radius: iced::border::Radius::from(Radius::SM),
            },
            ..Default::default()
        }
    })
    .on_press(Message::LaunchCommand(format!(
        "corten-terminal -e {} || alacritty -e {} || foot {} || kitty {} || xterm -e {}",
        q_term, q_term, q_term, q_term, q_term
    )));

    let web_btn = button(
        row![
            container(
                text(Icon::GLOBE)
                    .font(LUCIDE_FONT)
                    .size(16.0)
                    .color(palette.primary.to_iced())
            )
            .width(Length::Fixed(24.0))
            .center_x(Length::Fill),
            column![
                row![
                    text(lang.tr_en("Search the Web: ", "Web'de Ara: "))
                        .size(12.0)
                        .color(palette.text_primary.to_iced()),
                    text(clean_query)
                        .size(12.0)
                        .font(iced::Font::MONOSPACE)
                        .color(palette.primary.to_iced()),
                ]
                .spacing(4),
                text(lang.tr_en(
                    "Searches in the default web browser",
                    "Varsayılan tarayıcıda arama yapar",
                ))
                .size(10.0)
                .color(palette.text_muted.to_iced()),
            ]
            .spacing(2)
            .width(Length::Fill),
            container(
                text("[Ctrl+Enter]")
                    .size(10.0)
                    .color(palette.primary.to_iced())
            )
            .padding([2, 6])
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(iced::Color::from_rgba(
                    palette.primary.r,
                    palette.primary.g,
                    palette.primary.b,
                    0.15
                ))),
                border: iced::Border {
                    color: iced::Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        0.35
                    ),
                    width: 1.0,
                    radius: iced::border::Radius::from(4.0),
                },
                ..Default::default()
            }),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([8, 12])
    .style(move |_, status| {
        let bg = match status {
            button::Status::Hovered => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08),
            _ => {
                iced::Color::from_rgba(palette.surface.r, palette.surface.g, palette.surface.b, 0.8)
            }
        };
        button::Style {
            background: Some(iced::Background::Color(bg)),
            border: iced::Border {
                color: iced::Color::from_rgba(
                    palette.border.r,
                    palette.border.g,
                    palette.border.b,
                    0.6,
                ),
                width: 1.0,
                radius: iced::border::Radius::from(Radius::SM),
            },
            ..Default::default()
        }
    })
    .on_press(Message::LaunchCommand(format!(
        "xdg-open 'https://duckduckgo.com/?q={}'",
        q_web
    )));

    let files_btn = button(
        row![
            container(
                text(Icon::FOLDER)
                    .font(LUCIDE_FONT)
                    .size(16.0)
                    .color(palette.primary.to_iced())
            )
            .width(Length::Fixed(24.0))
            .center_x(Length::Fill),
            column![
                row![
                    text(lang.tr_en("Search Files: ", "Dosyalarda Ara: "))
                        .size(12.0)
                        .color(palette.text_primary.to_iced()),
                    text(clean_query)
                        .size(12.0)
                        .font(iced::Font::MONOSPACE)
                        .color(palette.primary.to_iced()),
                ]
                .spacing(4),
                text(lang.tr_en(
                    "Searches in Corten Files manager",
                    "Corten Files dosya yöneticisinde aratır",
                ))
                .size(10.0)
                .color(palette.text_muted.to_iced()),
            ]
            .spacing(2)
            .width(Length::Fill),
            container(
                text("[Alt+Enter]")
                    .size(10.0)
                    .color(palette.primary.to_iced())
            )
            .padding([2, 6])
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(iced::Color::from_rgba(
                    palette.primary.r,
                    palette.primary.g,
                    palette.primary.b,
                    0.15
                ))),
                border: iced::Border {
                    color: iced::Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        0.35
                    ),
                    width: 1.0,
                    radius: iced::border::Radius::from(4.0),
                },
                ..Default::default()
            }),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([8, 12])
    .style(move |_, status| {
        let bg = match status {
            button::Status::Hovered => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08),
            _ => {
                iced::Color::from_rgba(palette.surface.r, palette.surface.g, palette.surface.b, 0.8)
            }
        };
        button::Style {
            background: Some(iced::Background::Color(bg)),
            border: iced::Border {
                color: iced::Color::from_rgba(
                    palette.border.r,
                    palette.border.g,
                    palette.border.b,
                    0.6,
                ),
                width: 1.0,
                radius: iced::border::Radius::from(Radius::SM),
            },
            ..Default::default()
        }
    })
    .on_press(Message::LaunchCommand(format!(
        "corten-files --search '{}'",
        q_files
    )));

    container(
        column![
            row![
                container(
                    text(Icon::SEARCH)
                        .font(LUCIDE_FONT)
                        .size(14.0)
                        .color(palette.primary.to_iced())
                )
                .padding([2, 6])
                .style(move |_| container::Style {
                    background: Some(iced::Background::Color(iced::Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        0.18
                    ))),
                    border: iced::Border {
                        radius: iced::border::Radius::from(4.0),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                text(lang.tr_en(
                    "No matching applications found",
                    "Eşleşen uygulama bulunamadı",
                ))
                .size(13.0)
                .color(palette.text_primary.to_iced()),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            term_btn,
            web_btn,
            files_btn,
        ]
        .spacing(8)
        .width(Length::Fill),
    )
    .padding(Spacing::MD)
    .width(Length::Fill)
    .into()
}

fn render_command_list<'a>(
    commands: &'a [QuickCommand],
    selected_index: usize,
    palette: Palette,
    lang: Language,
) -> Element<'a, Message> {
    if commands.is_empty() {
        return container(
            column![
                text(Icon::TERMINAL)
                    .font(LUCIDE_FONT)
                    .size(28.0)
                    .color(palette.text_muted.to_iced()),
                text(lang.tr_en("No matching system command", "Eşleşen sistem komutu yok"))
                    .size(13.0)
                    .font(corten_theme::NOTO_SANS_SEMIBOLD)
                    .color(palette.text_primary.to_iced()),
                text(lang.tr_en(
                    "Try: >mute, >layout, >power, >theme, >scale, >night",
                    "Dene: >mute, >layout, >power, >theme, >scale, >night",
                ))
                .size(11.0)
                .color(palette.text_muted.to_iced()),
            ]
            .spacing(6.0)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([24, 16])
        .center_x(Length::Fill)
        .into();
    }

    let mut list = column![].spacing(4).width(Length::Fill);
    for (idx, cmd) in commands.iter().enumerate() {
        let is_sel = idx == selected_index;
        let cmd_exec = cmd.command.to_string();

        let active_strip = container(text(""))
            .width(Length::Fixed(3.0))
            .height(Length::Fixed(22.0))
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(if is_sel {
                    palette.primary.to_iced()
                } else {
                    iced::Color::TRANSPARENT
                })),
                border: iced::Border {
                    radius: iced::border::Radius::from(2.0),
                    ..Default::default()
                },
                ..Default::default()
            });

        let (bg, border_color) = if is_sel {
            (palette.surface_hover.to_iced(), palette.primary.to_iced())
        } else {
            (palette.surface.to_iced(), iced::Color::TRANSPARENT)
        };

        let icon_bg = if is_sel {
            iced::Color::from_rgba(
                palette.primary.r,
                palette.primary.g,
                palette.primary.b,
                0.16,
            )
        } else {
            iced::Color::from_rgba(1.0, 1.0, 1.0, 0.05)
        };

        let icon_box = container(
            text(cmd.icon_char)
                .font(LUCIDE_FONT)
                .size(15.0)
                .color(palette.primary.to_iced()),
        )
        .width(Length::Fixed(30.0))
        .height(Length::Fixed(30.0))
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(icon_bg)),
            border: iced::Border {
                color: if is_sel {
                    iced::Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        0.35,
                    )
                } else {
                    iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08)
                },
                width: 1.0,
                radius: iced::border::Radius::from(Radius::SM),
            },
            ..Default::default()
        });

        let category_pill = container(
            text(cmd.category_for(lang))
                .size(10.0)
                .font(corten_theme::NOTO_SANS_SEMIBOLD)
                .color(if is_sel {
                    palette.primary.to_iced()
                } else {
                    palette.text_muted.to_iced()
                }),
        )
        .padding([3, 9])
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(if is_sel {
                iced::Color::from_rgba(
                    palette.primary.r,
                    palette.primary.g,
                    palette.primary.b,
                    0.14,
                )
            } else {
                iced::Color::from_rgba(1.0, 1.0, 1.0, 0.04)
            })),
            border: iced::Border {
                color: if is_sel {
                    iced::Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        0.32,
                    )
                } else {
                    iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08)
                },
                width: 1.0,
                radius: iced::border::Radius::from(Radius::FULL),
            },
            ..Default::default()
        });

        let item = button(
            row![
                active_strip,
                icon_box,
                column![
                    text(format!("> {}", cmd.name))
                        .size(13.0)
                        .font(corten_theme::NOTO_SANS_SEMIBOLD)
                        .color(palette.text_primary.to_iced()),
                    text(cmd.description_for(lang))
                        .size(11.0)
                        .color(palette.text_muted.to_iced()),
                ]
                .spacing(2.0)
                .width(Length::Fill),
                category_pill,
            ]
            .spacing(Spacing::SM)
            .align_y(Alignment::Center)
            .width(Length::Fill),
        )
        .padding([7.0, 10.0])
        .width(Length::Fill)
        .style(move |_, _| button::Style {
            background: Some(iced::Background::Color(bg)),
            text_color: palette.text_primary.to_iced(),
            border: iced::Border {
                color: border_color,
                width: if is_sel { 1.0 } else { 0.0 },
                radius: iced::border::Radius::from(Radius::SM),
            },
            shadow: iced::Shadow::default(),
        })
        .on_press(Message::LaunchCommand(cmd_exec));

        list = list.push(item);
    }
    list.into()
}

use calc::{eval_math_expression, format_calc_result_localized, parse_color_query_localized};
use clipboard::{
    ClipboardEntry, ClipboardItemKind, ClipboardManager, classify_clipboard_text,
    copy_plain_text_to_clipboard, pretty_format_json,
};
use config::{LauncherConfig, LauncherStyle};
use entries::{AppEntry, scan_desktop_entries_for};
use files::{LauncherFileEntry, find_matching_files};
use projects::{DevProject, scan_dev_projects};

const SCROLLABLE_ID: &str = "launcher-results-scrollable";

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt::init();
    info!("Starting Corten Application Launcher...");

    let config_manager = ConfigManager::<LauncherConfig>::load_or_default("launcher")?;
    let initial_config = config_manager.get().clone();

    let (ipc_tx, ipc_rx) = unbounded_channel();

    // Spawn D-Bus org.corten.Launcher service for CLI / shortcut toggling
    let dbus_tx = ipc_tx.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        rt.block_on(async move {
            let server = LauncherServer { tx: dbus_tx };
            if let Ok(b) = Builder::session()
                && let Ok(b_named) = b.name("org.corten.Launcher")
                && let Ok(b_served) = b_named.serve_at("/org/corten/Launcher", server)
                && let Ok(_conn) = b_served.build().await
            {
                std::future::pending::<()>().await;
            }
        });
    });

    let args: Vec<String> = std::env::args().collect();
    let stay_open = args
        .iter()
        .any(|arg| arg == "--no-exit" || arg == "--test" || arg == "-t");
    let is_dashboard_arg = args.iter().any(|arg| arg == "--dashboard" || arg == "-d");
    let is_start_menu_arg = args.iter().any(|arg| arg == "--start-menu" || arg == "-m");
    let is_emoji_arg = args.iter().any(|arg| arg == "--emoji" || arg == "-e");
    let is_notes_arg = args.iter().any(|arg| arg == "--notes" || arg == "-n");
    let is_cheat_sheet_arg = args
        .iter()
        .any(|arg| arg == "--cheat-sheet" || arg == "-c" || arg == "--shortcuts");
    let is_desktop_menu_arg = args
        .iter()
        .any(|arg| arg == "--desktop-menu" || arg == "--context-menu");
    let cursor_x: Option<i32> = args
        .windows(2)
        .find(|w| w[0] == "--x" || w[0] == "-x")
        .and_then(|w| w[1].parse().ok());
    let cursor_y: Option<i32> = args
        .windows(2)
        .find(|w| w[0] == "--y" || w[0] == "-y")
        .and_then(|w| w[1].parse().ok());

    let initial_style = if is_start_menu_arg {
        LauncherStyle::StartMenu
    } else if is_dashboard_arg {
        LauncherStyle::Dashboard
    } else {
        initial_config.style
    };

    let initial_mode = if is_desktop_menu_arg {
        LauncherMode::DesktopMenu
    } else if is_cheat_sheet_arg {
        LauncherMode::CheatSheet
    } else if is_emoji_arg {
        LauncherMode::Emoji
    } else if is_notes_arg {
        LauncherMode::Notes
    } else {
        LauncherMode::Applications
    };

    let flags = LauncherAppFlags {
        config_manager,
        ipc_rx: Some(ipc_rx),
        stay_open,
        initial_style,
        initial_mode,
        cursor_pos: (cursor_x, cursor_y),
    };

    let (initial_margin, anchor, layer_size) = (
        (0, 0, 0, 0),
        Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
        Some((0, 0)),
    );

    CortenLauncherApp::run(Settings {
        id: Some("corten-launcher".into()),
        flags,
        fonts: vec![
            Cow::Borrowed(LUCIDE_FONT_BYTES),
            Cow::Borrowed(NOTO_SANS_BYTES),
        ],
        layer_settings: LayerShellSettings {
            anchor,
            layer: Layer::Overlay,
            margin: initial_margin,
            exclusive_zone: -1,
            size: layer_size,
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            binded_output_name: None,
        },
        default_font: NOTO_SANS,
        default_text_size: iced::Pixels(16.0),
        antialiasing: false,
        virtual_keyboard_support: None,
    })?;

    Ok(())
}

pub struct LauncherServer {
    tx: tokio::sync::mpsc::UnboundedSender<LauncherIpcCommand>,
}

#[derive(Debug, Clone)]
pub enum LauncherIpcCommand {
    Toggle,
    Open,
    Close,
    ReloadConfig,
}

#[interface(name = "org.corten.Launcher")]
impl LauncherServer {
    async fn toggle(&self) {
        let _ = self.tx.send(LauncherIpcCommand::Toggle);
    }
    async fn open(&self) {
        let _ = self.tx.send(LauncherIpcCommand::Open);
    }
    async fn close(&self) {
        let _ = self.tx.send(LauncherIpcCommand::Close);
    }
    async fn reload_config(&self) {
        let _ = self.tx.send(LauncherIpcCommand::ReloadConfig);
    }
}

pub struct LauncherAppFlags {
    pub config_manager: ConfigManager<LauncherConfig>,
    pub ipc_rx: Option<UnboundedReceiver<LauncherIpcCommand>>,
    pub stay_open: bool,
    pub initial_style: LauncherStyle,
    pub initial_mode: LauncherMode,
    pub cursor_pos: (Option<i32>, Option<i32>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCategory {
    All,
    Internet,
    Office,
    Media,
    Development,
    System,
}

#[derive(Debug, Clone)]
pub enum Message {
    SearchInputChanged(String),
    SelectPrevious,
    SelectNext,
    ExecuteSelected,
    LaunchSpecificApp(AppEntry),
    LaunchSpecificProject(DevProject),
    OpenProjectTerminal(std::path::PathBuf),
    OpenProjectFiles(std::path::PathBuf),
    LaunchSpecificFile(LauncherFileEntry),
    CopyCalcResult(String),
    CopySpecificClipboard(ClipboardEntry),
    CopyPlainText(String),
    CopyFormattedClipboardJson(ClipboardEntry),
    OpenClipboardUrl(ClipboardEntry),
    AskAiClipboardEntry(ClipboardEntry),
    OpenUrl(String),
    AskAiWithPrompt(String),
    SelectEmoji(String),
    SelectDesktopAction(DesktopAction),
    SelectCategory(AppCategory),
    SwitchMode(LauncherMode),
    ToggleMode,
    ToggleLauncherStyle,
    SwitchLauncherStyle(LauncherStyle),
    OpenSettings,
    LockScreen,
    PowerOff,
    CloseRequested,
    NoOp,
    LaunchCommand(String),
    IpcCommand(LauncherIpcCommand),
    IcedEvent(Event),
    AnimationTick,
    LayerAction(LayershellCustomActions),
}

impl TryInto<LayershellCustomActions> for Message {
    type Error = Self;

    fn try_into(self) -> Result<LayershellCustomActions, Self::Error> {
        match self {
            Message::LayerAction(action) => Ok(action),
            _ => Err(self),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherMode {
    Applications,
    Projects,
    Clipboard,
    Emoji,
    Notes,
    CheatSheet,
    DesktopMenu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopAction {
    NewFolder,
    Terminal,
    FileManager,
    NextWallpaper,
    ToggleWidgets,
    WallpaperAppearance,
    CheatSheet,
    Settings,
    PowerHub,
}

#[derive(Debug, Clone)]
pub struct DesktopMenuItem {
    pub icon_char: char,
    pub title: &'static str,
    pub shortcut: &'static str,
    pub action: DesktopAction,
}

#[derive(Debug, Clone)]
pub struct ShortcutEntry {
    pub category: &'static str,
    pub chords: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
    pub tip: &'static str,
    pub icon_char: char,
}

#[derive(Debug, Clone)]
pub struct QuickCommand {
    pub name: &'static str,
    pub description: &'static str,
    pub description_tr: &'static str,
    pub category: &'static str,
    pub category_tr: &'static str,
    pub keywords: &'static str,
    pub icon_char: char,
    pub command: &'static str,
}

impl QuickCommand {
    pub fn description_for(&self, lang: Language) -> &'static str {
        lang.tr_en(self.description, self.description_tr)
    }

    pub fn category_for(&self, lang: Language) -> &'static str {
        lang.tr_en(self.category, self.category_tr)
    }
}

fn sync_appearance_toolkits(cfg: &AppearanceConfig) {
    let mode = match cfg.theme_mode {
        ThemeModeChoice::Light => ThemeMode::Light,
        ThemeModeChoice::Dark => ThemeMode::Dark,
    };
    let patina = PatinaVariant::from_code(&cfg.patina);
    let palette = Palette::for_mode(mode).with_patina(patina);
    let opts = corten_theme::toolkit_bridge::ToolkitVisualOptions {
        icon_theme: (cfg.icon_theme != "auto").then_some(cfg.icon_theme.as_str()),
        cursor_theme: (cfg.cursor_theme != "auto").then_some(cfg.cursor_theme.as_str()),
        cursor_size: Some(cfg.cursor_size),
        font_family: Some(cfg.font_family.as_str()),
        font_size: Some(cfg.font_size),
    };
    let _ =
        corten_theme::toolkit_bridge::sync_external_toolkits_with_options(&palette, mode, &opts);
}

fn execute_quick_command(cmd_str: &str) -> Result<(), String> {
    if let Some(builtin) = cmd_str.strip_prefix("corten-builtin:") {
        match builtin {
            "theme-dark" | "theme-light" => {
                let mut mgr = ConfigManager::<AppearanceConfig>::load_or_default("appearance")
                    .map_err(|e| e.to_string())?;
                let mut cfg = mgr.get().clone();
                cfg.theme_mode = if builtin == "theme-light" {
                    ThemeModeChoice::Light
                } else {
                    ThemeModeChoice::Dark
                };
                sync_appearance_toolkits(&cfg);
                mgr.update(cfg).map_err(|e| e.to_string())?;
                return Ok(());
            }
            "night-light-toggle" => {
                let mut mgr = ConfigManager::<DisplaySettingsConfig>::load_or_default("displays")
                    .map_err(|e| e.to_string())?;
                let mut cfg = mgr.get().clone();
                cfg.auto_night_light = false;
                cfg.night_light = !cfg.night_light;
                mgr.update(cfg).map_err(|e| e.to_string())?;
                return Ok(());
            }
            "scale-100" | "scale-125" | "scale-150" => {
                let target_pct = match builtin {
                    "scale-125" => 125,
                    "scale-150" => 150,
                    _ => 100,
                };
                let mut mgr = ConfigManager::<DisplaySettingsConfig>::load_or_default("displays")
                    .map_err(|e| e.to_string())?;
                let mut cfg = mgr.get().clone();
                cfg.scale_pct = target_pct;
                mgr.update(cfg).map_err(|e| e.to_string())?;
                return Ok(());
            }
            _ => {}
        }
    }

    launch_fallback_chain(cmd_str)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn filter_quick_commands(query: &str) -> Vec<QuickCommand> {
    let cmd_query = query.trim_start_matches('>').trim().to_lowercase();
    QUICK_COMMANDS
        .iter()
        .filter(|c| {
            cmd_query.is_empty()
                || c.name.to_lowercase().contains(&cmd_query)
                || c.description.to_lowercase().contains(&cmd_query)
                || c.description_tr.to_lowercase().contains(&cmd_query)
                || c.category.to_lowercase().contains(&cmd_query)
                || c.category_tr.to_lowercase().contains(&cmd_query)
                || c.keywords.to_lowercase().contains(&cmd_query)
        })
        .cloned()
        .collect()
}

pub static QUICK_COMMANDS: &[QuickCommand] = &[
    QuickCommand {
        name: "lock",
        description: "Lock screen (Corten Lock)",
        description_tr: "Ekranı kilitle (Corten Lock)",
        category: "Session",
        category_tr: "Oturum",
        keywords: "kilit ekran oturum security",
        icon_char: Icon::LOCK,
        command: "corten-lock",
    },
    QuickCommand {
        name: "sleep",
        description: "Suspend system",
        description_tr: "Sistemi askıya al (Suspend)",
        category: "Power",
        category_tr: "Güç",
        keywords: "uyku askı suspend",
        icon_char: Icon::MOON,
        command: "systemctl suspend",
    },
    QuickCommand {
        name: "screenshot",
        description: "Screenshot tool (Corten Snipper)",
        description_tr: "Ekran alıntısı aracı (Corten Snipper)",
        category: "Tools",
        category_tr: "Araçlar",
        keywords: "ekran görüntüsü alıntı snipper capture",
        icon_char: Icon::CAMERA,
        command: "corten-snipper",
    },
    QuickCommand {
        name: "settings",
        description: "System Settings (Corten Settings)",
        description_tr: "Sistem Ayarları (Corten Settings)",
        category: "Apps",
        category_tr: "Uygulamalar",
        keywords: "ayarlar tercihler preferences",
        icon_char: Icon::SETTINGS,
        command: "corten-settings",
    },
    QuickCommand {
        name: "files",
        description: "File Manager (Corten Files)",
        description_tr: "Dosya Yöneticisi (Corten Files)",
        category: "Apps",
        category_tr: "Uygulamalar",
        keywords: "dosya klasör manager",
        icon_char: Icon::FOLDER,
        command: "corten-files",
    },
    QuickCommand {
        name: "terminal",
        description: "Terminal Emulator",
        description_tr: "Terminal Öykünücüsü",
        category: "Apps",
        category_tr: "Uygulamalar",
        keywords: "uçbirim konsol shell bash",
        icon_char: Icon::TERMINAL,
        command: "corten-terminal || alacritty || foot || kitty || xterm",
    },
    QuickCommand {
        name: "cheatsheet",
        description: "Keyboard Shortcuts Guide",
        description_tr: "Klavye Kısayolları Rehberi",
        category: "Tools",
        category_tr: "Araçlar",
        keywords: "kısayol rehber help keybindings",
        icon_char: Icon::KEYBOARD,
        command: "corten-launcher --cheat-sheet",
    },
    QuickCommand {
        name: "color-picker",
        description: "Screen Color Picker / Eyedropper (Super+Shift+C)",
        description_tr: "Ekrandan Renk Seçici / Damlalık (Super+Shift+C)",
        category: "Tools",
        category_tr: "Araçlar",
        keywords: "renk hex picker eyedropper",
        icon_char: Icon::DROPLET,
        command: "cortenctl action color-picker",
    },
    QuickCommand {
        name: "game-mode",
        description: "Toggle Game Mode (VRR + Tearing + DND)",
        description_tr: "Oyun Modunu Aç / Kapat (VRR + Tearing + DND)",
        category: "Gaming",
        category_tr: "Oyun",
        keywords: "oyun vrr fps tearing performance",
        icon_char: Icon::GAMEPAD,
        command: "cortenctl action toggle-game-mode",
    },
    QuickCommand {
        name: "emoji",
        description: "Emoji & Unicode Symbol Picker (Super+.)",
        description_tr: "Emoji ve Unicode Sembol Seçici (Super+.)",
        category: "Tools",
        category_tr: "Araçlar",
        keywords: "emoji sembol unicode",
        icon_char: Icon::SMILE,
        command: "corten-launcher --emoji",
    },
    QuickCommand {
        name: "layout",
        description: "Cycle Window Layout Mode (Floating / Master / BSP / Scrollable)",
        description_tr: "Pencere Yerleşim Modunu Değiştir",
        category: "Window",
        category_tr: "Pencere",
        keywords: "yerleşim döşeme tiling bsp monocle window",
        icon_char: Icon::LAYERS,
        command: "cortenctl action cycle-layout",
    },
    QuickCommand {
        name: "scrollable",
        description: "Switch to Horizontal Scrollable Strip Layout",
        description_tr: "Yatay Kaydırılabilir Şerit Yerleşimine Geç",
        category: "Window",
        category_tr: "Pencere",
        keywords: "şerit niri horizontal layout",
        icon_char: Icon::LAYOUT_GRID,
        command: "cortenctl action set-layout-scrollable",
    },
    QuickCommand {
        name: "column-width",
        description: "Cycle Scrollable Column Width (50% / 66% / 85% / 100%)",
        description_tr: "Şerit Sütun Genişliğini Değiştir",
        category: "Window",
        category_tr: "Pencere",
        keywords: "sütun genişlik width resize",
        icon_char: Icon::SLIDERS,
        command: "cortenctl action cycle-column-width",
    },
    QuickCommand {
        name: "zoom-in",
        description: "Desktop Accessibility Zoom In",
        description_tr: "Masaüstü Yakınlaştırmayı Artır",
        category: "Display",
        category_tr: "Ekran",
        keywords: "büyüt yakınlaştır magnifier",
        icon_char: Icon::ZOOM_IN,
        command: "cortenctl action zoom-in",
    },
    QuickCommand {
        name: "zoom-out",
        description: "Desktop Accessibility Zoom Out",
        description_tr: "Masaüstü Yakınlaştırmayı Azalt",
        category: "Display",
        category_tr: "Ekran",
        keywords: "küçült uzaklaştır magnifier",
        icon_char: Icon::ZOOM_OUT,
        command: "cortenctl action zoom-out",
    },
    QuickCommand {
        name: "zoom-reset",
        description: "Reset Desktop Zoom to 1.0x",
        description_tr: "Masaüstü Yakınlaştırmasını Sıfırla (1.0x)",
        category: "Display",
        category_tr: "Ekran",
        keywords: "sıfırla reset zoom",
        icon_char: Icon::MONITOR,
        command: "cortenctl action zoom-reset",
    },
    QuickCommand {
        name: "mute",
        description: "Mute / Unmute Default Audio Output",
        description_tr: "Varsayılan Ses Çıkışını Kapat / Aç",
        category: "Audio",
        category_tr: "Ses",
        keywords: "ses sustur hoparlör audio speaker",
        icon_char: Icon::VOLUME_X,
        command: "wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle",
    },
    QuickCommand {
        name: "mic-mute",
        description: "Mute / Unmute Default Microphone",
        description_tr: "Mikrofonu Kapat / Aç",
        category: "Audio",
        category_tr: "Ses",
        keywords: "mikrofon sustur ses audio",
        icon_char: Icon::MIC,
        command: "wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle",
    },
    QuickCommand {
        name: "volume-up",
        description: "Increase Volume by 5%",
        description_tr: "Ses Seviyesini %5 Artır",
        category: "Audio",
        category_tr: "Ses",
        keywords: "ses artır yüksek volume",
        icon_char: Icon::VOLUME,
        command: "wpctl set-volume -l 1.5 @DEFAULT_AUDIO_SINK@ 5%+",
    },
    QuickCommand {
        name: "volume-down",
        description: "Decrease Volume by 5%",
        description_tr: "Ses Seviyesini %5 Azalt",
        category: "Audio",
        category_tr: "Ses",
        keywords: "ses azalt kıs volume",
        icon_char: Icon::VOLUME,
        command: "wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-",
    },
    QuickCommand {
        name: "power-performance",
        description: "Set Power Profile: Performance",
        description_tr: "Güç Profilini Ayarla: Yüksek Performans",
        category: "Power",
        category_tr: "Güç",
        keywords: "performans turbo güç profili",
        icon_char: Icon::GAUGE,
        command: "powerprofilesctl set performance",
    },
    QuickCommand {
        name: "power-balanced",
        description: "Set Power Profile: Balanced",
        description_tr: "Güç Profilini Ayarla: Dengeli",
        category: "Power",
        category_tr: "Güç",
        keywords: "dengeli güç profili normal",
        icon_char: Icon::BATTERY,
        command: "powerprofilesctl set balanced",
    },
    QuickCommand {
        name: "power-saver",
        description: "Set Power Profile: Power Saver",
        description_tr: "Güç Profilini Ayarla: Güç Tasarrufu",
        category: "Power",
        category_tr: "Güç",
        keywords: "tasarruf pil batarya eco",
        icon_char: Icon::BATTERY,
        command: "powerprofilesctl set power-saver",
    },
    QuickCommand {
        name: "night-light",
        description: "Toggle Warm Night Light Display Filter",
        description_tr: "Gece Işığı Mavi Işık Filtresini Aç / Kapat",
        category: "Display",
        category_tr: "Ekran",
        keywords: "gece ışığı mavi filtre sıcaklık",
        icon_char: Icon::SUN,
        command: "corten-builtin:night-light-toggle",
    },
    QuickCommand {
        name: "theme-dark",
        description: "Switch Desktop Theme to Dark Mode",
        description_tr: "Masaüstü Temasını Koyu Moda Geçir",
        category: "Appearance",
        category_tr: "Görünüm",
        keywords: "koyu karanlık tema dark theme",
        icon_char: Icon::MOON,
        command: "corten-builtin:theme-dark",
    },
    QuickCommand {
        name: "theme-light",
        description: "Switch Desktop Theme to Light Mode",
        description_tr: "Masaüstü Temasını Açık Moda Geçir",
        category: "Appearance",
        category_tr: "Görünüm",
        keywords: "açık aydınlık tema light theme",
        icon_char: Icon::SUN,
        command: "corten-builtin:theme-light",
    },
    QuickCommand {
        name: "scale-100",
        description: "Set Primary Display Scale to 100%",
        description_tr: "Ana Ekran Ölçeğini %100 Yap",
        category: "Display",
        category_tr: "Ekran",
        keywords: "ölçek dpi scale 100",
        icon_char: Icon::MONITOR,
        command: "corten-builtin:scale-100",
    },
    QuickCommand {
        name: "scale-125",
        description: "Set Primary Display Scale to 125%",
        description_tr: "Ana Ekran Ölçeğini %125 Yap",
        category: "Display",
        category_tr: "Ekran",
        keywords: "ölçek dpi scale 125 hidpi",
        icon_char: Icon::MONITOR,
        command: "corten-builtin:scale-125",
    },
    QuickCommand {
        name: "scale-150",
        description: "Set Primary Display Scale to 150%",
        description_tr: "Ana Ekran Ölçeğini %150 Yap",
        category: "Display",
        category_tr: "Ekran",
        keywords: "ölçek dpi scale 150 hidpi",
        icon_char: Icon::MONITOR,
        command: "corten-builtin:scale-150",
    },
    QuickCommand {
        name: "reboot",
        description: "Restart System",
        description_tr: "Sistemi Yeniden Başlat",
        category: "Power",
        category_tr: "Güç",
        keywords: "yeniden başlat restart",
        icon_char: Icon::REFRESH,
        command: "systemctl reboot",
    },
    QuickCommand {
        name: "shutdown",
        description: "Shut Down Computer",
        description_tr: "Bilgisayarı Kapat",
        category: "Power",
        category_tr: "Güç",
        keywords: "kapat poweroff",
        icon_char: Icon::POWER,
        command: "systemctl poweroff",
    },
];

#[derive(Debug, Clone)]
pub struct EmojiEntry {
    pub emoji: &'static str,
    pub name: &'static str,
    pub name_tr: &'static str,
    pub category: &'static str,
    pub category_tr: &'static str,
    pub keywords: &'static str,
}

impl EmojiEntry {
    pub fn name_for(&self, lang: Language) -> &'static str {
        lang.tr_en(self.name, self.name_tr)
    }

    pub fn category_for(&self, lang: Language) -> &'static str {
        lang.tr_en(self.category, self.category_tr)
    }
}

pub static EMOJI_DATABASE: &[EmojiEntry] = &[
    EmojiEntry {
        emoji: "😀",
        name: "Grinning Face",
        name_tr: "Sırıtan Yüz",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "smile grinning happy sırıt mutlu",
    },
    EmojiEntry {
        emoji: "😃",
        name: "Smiling Eyes",
        name_tr: "Gülen Gözler",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "smiley happy neşeli sevinç",
    },
    EmojiEntry {
        emoji: "😄",
        name: "Happy Face",
        name_tr: "Mutlu Yüz",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "smile laugh kahkaha",
    },
    EmojiEntry {
        emoji: "😂",
        name: "Face with Tears of Joy",
        name_tr: "Gözünden Yaş Gelen Gülen Yüz",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "joy tears laugh komik ağlama gülmek rofl lol",
    },
    EmojiEntry {
        emoji: "🤣",
        name: "Rolling on the Floor Laughing",
        name_tr: "Gülmekten Kırılan Yüz",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "rofl rolling on the floor laughing komik",
    },
    EmojiEntry {
        emoji: "😊",
        name: "Smiling Face",
        name_tr: "Tebessüm",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "blush warm tebessüm tatlı sevimli",
    },
    EmojiEntry {
        emoji: "😍",
        name: "Heart Eyes",
        name_tr: "Kalp Gözlü Yüz",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "heart eyes love aşk sevgi aşık",
    },
    EmojiEntry {
        emoji: "🥰",
        name: "Smiling Face with Hearts",
        name_tr: "Kalpli Yüz",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "smiling hearts love romantik şefkat",
    },
    EmojiEntry {
        emoji: "😎",
        name: "Sunglasses Face",
        name_tr: "Güneş Gözlüklü Yüz",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "cool sunglasses havalı tarz karizma",
    },
    EmojiEntry {
        emoji: "🤔",
        name: "Thinking Face",
        name_tr: "Düşünen Yüz",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "thinking ponder düşünce soru merak",
    },
    EmojiEntry {
        emoji: "🫡",
        name: "Saluting Face",
        name_tr: "Asker Selamı",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "salute saygı emret tamamdır",
    },
    EmojiEntry {
        emoji: "🤫",
        name: "Shushing Face",
        name_tr: "Sessiz Ol",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "shush quiet secret sır sessiz",
    },
    EmojiEntry {
        emoji: "🥳",
        name: "Partying Face",
        name_tr: "Parti Yüzü",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "party celebrate kutlama tebrik doğumgünü",
    },
    EmojiEntry {
        emoji: "😴",
        name: "Sleeping Face",
        name_tr: "Uyuyan Yüz",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "sleeping zzz uyku yorgun",
    },
    EmojiEntry {
        emoji: "😭",
        name: "Loudly Crying Face",
        name_tr: "Hüngür Ağlayan Yüz",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "crying tears üzgün hüzün cry",
    },
    EmojiEntry {
        emoji: "😱",
        name: "Screaming in Fear",
        name_tr: "Çığlık / Şaşkın Yüz",
        category: "Faces",
        category_tr: "İfadeler",
        keywords: "screaming fear korku şaşkınlık panik shock",
    },
    EmojiEntry {
        emoji: "👍",
        name: "Thumbs Up",
        name_tr: "Başparmak Yukarı",
        category: "Gestures",
        category_tr: "Hareketler",
        keywords: "thumbs up like onay peki süper evet good",
    },
    EmojiEntry {
        emoji: "👎",
        name: "Thumbs Down",
        name_tr: "Başparmak Aşağı",
        category: "Gestures",
        category_tr: "Hareketler",
        keywords: "thumbs down dislike hayır kötü red",
    },
    EmojiEntry {
        emoji: "👏",
        name: "Clapping Hands",
        name_tr: "Alkış",
        category: "Gestures",
        category_tr: "Hareketler",
        keywords: "applause clap alkış tebrik bravo",
    },
    EmojiEntry {
        emoji: "🙌",
        name: "Raising Hands",
        name_tr: "Eller Havaya",
        category: "Gestures",
        category_tr: "Hareketler",
        keywords: "raising hands celebration yaşasın şükür",
    },
    EmojiEntry {
        emoji: "🤝",
        name: "Handshake",
        name_tr: "El Sıkışma",
        category: "Gestures",
        category_tr: "Hareketler",
        keywords: "handshake agreement anlaşma tanışma ortaklık",
    },
    EmojiEntry {
        emoji: "✌️",
        name: "Victory Hand",
        name_tr: "Barış / Zafer İşareti",
        category: "Gestures",
        category_tr: "Hareketler",
        keywords: "peace victory zafer barış",
    },
    EmojiEntry {
        emoji: "🤞",
        name: "Crossed Fingers",
        name_tr: "Şans Dileği",
        category: "Gestures",
        category_tr: "Hareketler",
        keywords: "fingers crossed luck şans inşallah",
    },
    EmojiEntry {
        emoji: "👊",
        name: "Fist Bump",
        name_tr: "Yumruk Çakma",
        category: "Gestures",
        category_tr: "Hareketler",
        keywords: "fist bump güç bro selam",
    },
    EmojiEntry {
        emoji: "🙏",
        name: "Folded Hands",
        name_tr: "Dua / Rica",
        category: "Gestures",
        category_tr: "Hareketler",
        keywords: "please pray folded hands rica dua lütfen teşekkür",
    },
    EmojiEntry {
        emoji: "👋",
        name: "Waving Hand",
        name_tr: "El Sallama",
        category: "Gestures",
        category_tr: "Hareketler",
        keywords: "wave waving hello bye merhaba hoşçakal selam",
    },
    EmojiEntry {
        emoji: "❤️",
        name: "Red Heart",
        name_tr: "Kırmızı Kalp",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "red heart love aşk sevgi kalp",
    },
    EmojiEntry {
        emoji: "💖",
        name: "Sparkling Heart",
        name_tr: "Işıldayan Kalp",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "sparkling heart aşk parıltı",
    },
    EmojiEntry {
        emoji: "💔",
        name: "Broken Heart",
        name_tr: "Kırık Kalp",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "broken heart üzüntü ayrılık heartbreak",
    },
    EmojiEntry {
        emoji: "🔥",
        name: "Fire",
        name_tr: "Ateş",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "fire flame lit alev sıcak yakıcı popüler",
    },
    EmojiEntry {
        emoji: "✨",
        name: "Sparkles",
        name_tr: "Parıltılar",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "sparkles shiny sihir parıltı parlak",
    },
    EmojiEntry {
        emoji: "⭐",
        name: "Star",
        name_tr: "Yıldız",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "star favorite yıldız favori",
    },
    EmojiEntry {
        emoji: "💯",
        name: "Hundred Points",
        name_tr: "Yüz Puan",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "hundred points mükemmel tam puan perfect 100",
    },
    EmojiEntry {
        emoji: "🎉",
        name: "Party Popper",
        name_tr: "Parti Konfetisi",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "tada party celebration tebrikler kutlama",
    },
    EmojiEntry {
        emoji: "🚀",
        name: "Rocket",
        name_tr: "Roket",
        category: "Tech",
        category_tr: "Teknoloji",
        keywords: "rocket fast hız yükseliş uzay deploy fırlatma",
    },
    EmojiEntry {
        emoji: "🦀",
        name: "Rust Crab (Ferris)",
        name_tr: "Rust Yengeci (Ferris)",
        category: "Tech",
        category_tr: "Teknoloji",
        keywords: "rust crab ferris yengeç cargo",
    },
    EmojiEntry {
        emoji: "💻",
        name: "Laptop",
        name_tr: "Dizüstü Bilgisayar",
        category: "Tech",
        category_tr: "Teknoloji",
        keywords: "laptop computer pc kod yazılım laptop bilgisayar",
    },
    EmojiEntry {
        emoji: "🖥️",
        name: "Desktop Computer",
        name_tr: "Masaüstü Ekran",
        category: "Tech",
        category_tr: "Teknoloji",
        keywords: "desktop monitor ekran display",
    },
    EmojiEntry {
        emoji: "⚙️",
        name: "Gear / Settings",
        name_tr: "Dişli / Ayarlar",
        category: "Tech",
        category_tr: "Teknoloji",
        keywords: "gear settings config ayarlar yapılandırma",
    },
    EmojiEntry {
        emoji: "🛠️",
        name: "Tools",
        name_tr: "Alet Çantası",
        category: "Tech",
        category_tr: "Teknoloji",
        keywords: "tools hammer wrench tamir araç geliştirme",
    },
    EmojiEntry {
        emoji: "📦",
        name: "Package",
        name_tr: "Paket",
        category: "Tech",
        category_tr: "Teknoloji",
        keywords: "package box crate kargo modül",
    },
    EmojiEntry {
        emoji: "🐛",
        name: "Bug",
        name_tr: "Böcek (Bug)",
        category: "Tech",
        category_tr: "Teknoloji",
        keywords: "bug error hata hata ayıklama debug",
    },
    EmojiEntry {
        emoji: "🔒",
        name: "Lock / Security",
        name_tr: "Kilit / Güvenlik",
        category: "Tech",
        category_tr: "Teknoloji",
        keywords: "lock secure security kilit gizli",
    },
    EmojiEntry {
        emoji: "🔑",
        name: "Key",
        name_tr: "Anahtar",
        category: "Tech",
        category_tr: "Teknoloji",
        keywords: "key password access anahtar token",
    },
    EmojiEntry {
        emoji: "☕",
        name: "Coffee",
        name_tr: "Kahve",
        category: "Objects",
        category_tr: "Nesneler",
        keywords: "coffee tea cafe mola dinlenme",
    },
    EmojiEntry {
        emoji: "💡",
        name: "Light Bulb / Idea",
        name_tr: "Ampul / Fikir",
        category: "Objects",
        category_tr: "Nesneler",
        keywords: "idea bulb light ampul fikir ilham",
    },
    EmojiEntry {
        emoji: "🎯",
        name: "Direct Hit",
        name_tr: "Hedef",
        category: "Objects",
        category_tr: "Nesneler",
        keywords: "target goal hit isabet amaç",
    },
    EmojiEntry {
        emoji: "📌",
        name: "Pushpin",
        name_tr: "Raptiye",
        category: "Objects",
        category_tr: "Nesneler",
        keywords: "pin pushpin sabitle iliştir not",
    },
    EmojiEntry {
        emoji: "📝",
        name: "Memo / Note",
        name_tr: "Not / Belge",
        category: "Objects",
        category_tr: "Nesneler",
        keywords: "memo note document yazı metin not",
    },
    EmojiEntry {
        emoji: "🌐",
        name: "Globe / Network",
        name_tr: "Dünya / Ağ",
        category: "Tech",
        category_tr: "Teknoloji",
        keywords: "globe internet network web dünya ağ",
    },
    EmojiEntry {
        emoji: "⚡",
        name: "High Voltage",
        name_tr: "Şimşek / Yıldırım",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "zap lightning bolt şimşek elektrik hızlı",
    },
    EmojiEntry {
        emoji: "✔️",
        name: "Check Mark",
        name_tr: "Onay İşareti",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "check checkmark done tamam yapıldı onay",
    },
    EmojiEntry {
        emoji: "❌",
        name: "Cross Mark",
        name_tr: "Çarpı İşareti",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "cross cancel iptal hayır hata",
    },
    EmojiEntry {
        emoji: "⚠️",
        name: "Warning Sign",
        name_tr: "Uyarı İşareti",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "warning caution dikkat ikaz tehlike",
    },
    EmojiEntry {
        emoji: "🟢",
        name: "Green Circle",
        name_tr: "Yeşil Daire",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "green circle online aktif çevrimiçi",
    },
    EmojiEntry {
        emoji: "🔴",
        name: "Red Circle",
        name_tr: "Kırmızı Daire",
        category: "Symbols",
        category_tr: "Semboller",
        keywords: "red circle offline kapalı dur",
    },
    EmojiEntry {
        emoji: "→",
        name: "Right Arrow (Unicode)",
        name_tr: "Sağ Ok (Unicode)",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "arrow right sağ ok lambda return",
    },
    EmojiEntry {
        emoji: "←",
        name: "Left Arrow (Unicode)",
        name_tr: "Sol Ok (Unicode)",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "arrow left sol ok geri",
    },
    EmojiEntry {
        emoji: "↔",
        name: "Left-Right Arrow",
        name_tr: "Çift Yönlü Ok",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "arrow left right çift yönlü",
    },
    EmojiEntry {
        emoji: "⇒",
        name: "Double Right Arrow (Implies)",
        name_tr: "Çift Sağ Ok (İse)",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "implies fat arrow double right",
    },
    EmojiEntry {
        emoji: "≠",
        name: "Not Equal To",
        name_tr: "Eşit Değildir",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "not equal eşit değil neq",
    },
    EmojiEntry {
        emoji: "≈",
        name: "Almost Equal To",
        name_tr: "Yaklaşık Eşittir",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "approx almost equal yaklaşık",
    },
    EmojiEntry {
        emoji: "≤",
        name: "Less-Than or Equal To",
        name_tr: "Küçük Eşittir",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "less than or equal küçük eşit leq",
    },
    EmojiEntry {
        emoji: "≥",
        name: "Greater-Than or Equal To",
        name_tr: "Büyük Eşittir",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "greater than or equal büyük eşit geq",
    },
    EmojiEntry {
        emoji: "±",
        name: "Plus-Minus",
        name_tr: "Artı Eksi",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "plus minus artı eksi",
    },
    EmojiEntry {
        emoji: "∞",
        name: "Infinity",
        name_tr: "Sonsuzluk",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "infinity бесконечность sonsuz",
    },
    EmojiEntry {
        emoji: "λ",
        name: "Lambda",
        name_tr: "Lambda",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "lambda fonksiyonel functional greek",
    },
    EmojiEntry {
        emoji: "π",
        name: "Pi",
        name_tr: "Pi Sayısı",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "pi math matematik daire",
    },
    EmojiEntry {
        emoji: "Δ",
        name: "Delta (Diff)",
        name_tr: "Delta (Fark)",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "delta diff değişim fark",
    },
    EmojiEntry {
        emoji: "∑",
        name: "Sigma (Sum)",
        name_tr: "Sigma (Toplam)",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "sigma sum toplam",
    },
    EmojiEntry {
        emoji: "√",
        name: "Square Root",
        name_tr: "Karekök",
        category: "Math & Unicode",
        category_tr: "Matematik & Unicode",
        keywords: "sqrt square root karekök",
    },
    EmojiEntry {
        emoji: "₺",
        name: "Turkish Lira",
        name_tr: "Türk Lirası",
        category: "Currency & Typography",
        category_tr: "Para & Tipografi",
        keywords: "tl try turkish lira türk lirası para",
    },
    EmojiEntry {
        emoji: "€",
        name: "Euro",
        name_tr: "Euro",
        category: "Currency & Typography",
        category_tr: "Para & Tipografi",
        keywords: "eur euro avro para",
    },
    EmojiEntry {
        emoji: "£",
        name: "Pound Sterling",
        name_tr: "Sterlin",
        category: "Currency & Typography",
        category_tr: "Para & Tipografi",
        keywords: "gbp pound sterlin",
    },
    EmojiEntry {
        emoji: "¥",
        name: "Yen / Yuan",
        name_tr: "Yen / Yuan",
        category: "Currency & Typography",
        category_tr: "Para & Tipografi",
        keywords: "jpy cny yen yuan",
    },
    EmojiEntry {
        emoji: "©",
        name: "Copyright",
        name_tr: "Telif Hakkı (Copyright)",
        category: "Currency & Typography",
        category_tr: "Para & Tipografi",
        keywords: "copyright telif",
    },
    EmojiEntry {
        emoji: "®",
        name: "Registered Trademark",
        name_tr: "Tescilli Marka",
        category: "Currency & Typography",
        category_tr: "Para & Tipografi",
        keywords: "registered trademark tescilli",
    },
    EmojiEntry {
        emoji: "™",
        name: "Trademark (TM)",
        name_tr: "Ticari Marka (TM)",
        category: "Currency & Typography",
        category_tr: "Para & Tipografi",
        keywords: "trademark tm marka",
    },
    EmojiEntry {
        emoji: "—",
        name: "Em Dash",
        name_tr: "Uzun Tire (Em Dash)",
        category: "Currency & Typography",
        category_tr: "Para & Tipografi",
        keywords: "em dash uzun tire",
    },
    EmojiEntry {
        emoji: "…",
        name: "Ellipsis",
        name_tr: "Üç Nokta (Ellipsis)",
        category: "Currency & Typography",
        category_tr: "Para & Tipografi",
        keywords: "ellipsis üç nokta",
    },
];

pub struct CortenLauncherApp {
    config: LauncherConfig,
    _config_watcher: Option<notify::RecommendedWatcher>,
    mode: LauncherMode,
    cursor_pos: (Option<i32>, Option<i32>),
    selected_category: AppCategory,
    all_entries: Vec<AppEntry>,
    all_projects: Vec<DevProject>,
    clipboard_entries: Vec<ClipboardEntry>,
    search_query: String,
    filtered_entries: Vec<AppEntry>,
    filtered_projects: Vec<DevProject>,
    filtered_clipboard: Vec<ClipboardEntry>,
    filtered_emojis: Vec<EmojiEntry>,
    notes_entries: Vec<String>,
    filtered_notes: Vec<String>,
    filtered_files: Vec<LauncherFileEntry>,
    filtered_commands: Vec<QuickCommand>,
    calc_result: Option<(String, String)>,
    selected_index: usize,
    matcher: nucleo::Matcher,
    ipc_rx: Option<Arc<tokio::sync::Mutex<UnboundedReceiver<LauncherIpcCommand>>>>,
    theme_mode: ThemeMode,
    active_patina: PatinaVariant,
    language: Language,
    is_visible: bool,
    stay_open: bool,
    should_exit: bool,
    status_message: Option<String>,
    entrance: Transition,
    closing_transition: Option<Transition>,
    mode_transition: Transition,
}

impl Application for CortenLauncherApp {
    type Message = Message;
    type Flags = LauncherAppFlags;
    type Theme = iced::Theme;
    type Executor = iced::executor::Default;

    fn new(mut flags: Self::Flags) -> (Self, Task<Self::Message>) {
        let mut config = flags.config_manager.get().clone();
        config.style = flags.initial_style;
        let watcher = flags.config_manager.spawn_watcher().ok().map(|(w, _)| w);
        let ipc_rx = flags
            .ipc_rx
            .take()
            .map(|rx| Arc::new(tokio::sync::Mutex::new(rx)));

        let stay_open = flags.stay_open;
        let (language, active_patina, theme_mode) =
            ConfigManager::<AppearanceConfig>::load_or_default("appearance")
                .map(|c| {
                    let pat = PatinaVariant::from_code(&c.get().patina);
                    let lang = Language::from_code(&c.get().language);
                    let mode = match c.get().theme_mode {
                        corten_config::ThemeModeChoice::Light => ThemeMode::Light,
                        _ => ThemeMode::Dark,
                    };
                    (lang, pat, mode)
                })
                .unwrap_or_else(|_| {
                    (
                        Language::detect_system(),
                        PatinaVariant::Rust,
                        ThemeMode::Dark,
                    )
                });

        let all_entries = scan_desktop_entries_for(language);
        let initial_limit = if config.style == LauncherStyle::Dashboard {
            200
        } else if config.style == LauncherStyle::StartMenu {
            120
        } else {
            config.max_results
        };
        let filtered_entries = all_entries.iter().take(initial_limit).cloned().collect();

        let all_projects = scan_dev_projects();
        let filtered_projects = all_projects
            .iter()
            .take(config.max_results)
            .cloned()
            .collect();
        let matcher = nucleo::Matcher::default();
        files::warm_vector_index_async();

        let load_font_task =
            iced::font::load(LUCIDE_FONT_BYTES).map(|_| Message::SearchInputChanged(String::new()));

        (
            Self {
                config,
                _config_watcher: watcher,
                mode: flags.initial_mode,
                cursor_pos: flags.cursor_pos,
                selected_category: AppCategory::All,
                all_entries,
                all_projects,
                clipboard_entries: Vec::new(),
                search_query: String::new(),
                filtered_entries,
                filtered_projects,
                filtered_clipboard: Vec::new(),
                filtered_emojis: EMOJI_DATABASE.to_vec(),
                notes_entries: Vec::new(),
                filtered_notes: Vec::new(),
                filtered_files: Vec::new(),
                filtered_commands: Vec::new(),
                calc_result: None,
                selected_index: 0,
                matcher,
                ipc_rx,
                theme_mode,
                active_patina,
                language,
                is_visible: true,
                stay_open,
                should_exit: false,
                status_message: None,
                entrance: Transition::new(Motion::DURATION_EMPHASIZED_DECELERATE),
                closing_transition: None,
                mode_transition: Transition::new(120),
            },
            load_font_task,
        )
    }

    fn namespace(&self) -> String {
        "corten-launcher".to_string()
    }

    fn style(&self, _theme: &Self::Theme) -> iced_layershell::Appearance {
        iced_layershell::Appearance {
            background_color: iced::Color::TRANSPARENT,
            text_color: iced::Color::WHITE,
        }
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        let events = event::listen_with(|event, _status, _window_id| {
            if let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                ..
            }) = event
            {
                return Some(Message::CloseRequested);
            }
            Some(Message::IcedEvent(event))
        });
        let animation = if !self.entrance.is_complete()
            || !self.mode_transition.is_complete()
            || self.closing_transition.is_some()
        {
            iced::time::every(Duration::from_millis(16)).map(|_| Message::AnimationTick)
        } else {
            Subscription::none()
        };

        if let Some(rx_arc) = &self.ipc_rx {
            let rx_clone = Arc::clone(rx_arc);
            let stream = futures::stream::unfold(rx_clone, |rx| async move {
                let mut lock = rx.lock().await;
                let cmd = lock.recv().await?;
                drop(lock);
                Some((Message::IpcCommand(cmd), rx))
            });
            let ipc_sub = Subscription::run_with_id("corten-launcher-ipc", stream);
            Subscription::batch(vec![events, animation, ipc_sub])
        } else {
            Subscription::batch(vec![events, animation])
        }
    }

    fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
        match message {
            Message::AnimationTick => {
                self.entrance.tick(16);
                self.mode_transition.tick(16);
                if let Some(closing) = &mut self.closing_transition {
                    closing.tick(16);
                    if closing.is_complete() {
                        self.should_exit = true;
                    }
                }
            }
            Message::SearchInputChanged(query) => {
                if query.starts_with(":clip") && self.mode != LauncherMode::Clipboard {
                    self.mode = LauncherMode::Clipboard;
                    self.search_query = query.trim_start_matches(":clip").trim().to_string();
                    self.load_clipboard();
                } else if query.starts_with(":p") && self.mode != LauncherMode::Projects {
                    self.mode = LauncherMode::Projects;
                    self.search_query = query.trim_start_matches(":p").trim().to_string();
                    self.filter_projects();
                } else if query.starts_with(":app") && self.mode != LauncherMode::Applications {
                    self.mode = LauncherMode::Applications;
                    self.search_query = query.trim_start_matches(":app").trim().to_string();
                    self.filter_entries();
                } else if (query.starts_with(":emoji")
                    || query.starts_with(":e ")
                    || query.starts_with(". "))
                    && self.mode != LauncherMode::Emoji
                {
                    self.mode = LauncherMode::Emoji;
                    self.search_query = query
                        .trim_start_matches(":emoji")
                        .trim_start_matches(":e ")
                        .trim_start_matches(". ")
                        .trim()
                        .to_string();
                    self.filter_emojis();
                } else if (query.starts_with(":notes")
                    || query.starts_with(":note")
                    || query.starts_with(":n "))
                    && self.mode != LauncherMode::Notes
                {
                    self.mode = LauncherMode::Notes;
                    self.search_query = query
                        .trim_start_matches(":notes")
                        .trim_start_matches(":note")
                        .trim_start_matches(":n ")
                        .trim()
                        .to_string();
                    self.load_notes_entries();
                } else if (query.starts_with(":keys")
                    || query.starts_with(":cheat")
                    || query.starts_with(":help")
                    || query.starts_with(":k "))
                    && self.mode != LauncherMode::CheatSheet
                {
                    self.mode = LauncherMode::CheatSheet;
                    self.search_query = query
                        .trim_start_matches(":keys")
                        .trim_start_matches(":cheat")
                        .trim_start_matches(":help")
                        .trim_start_matches(":k ")
                        .trim()
                        .to_string();
                    self.selected_index = 0;
                } else {
                    self.search_query = query;
                    self.selected_index = 0;
                    self.filter_current();
                }
            }
            Message::SwitchMode(new_mode) => {
                self.mode_transition.restart();
                self.mode = new_mode;
                self.selected_index = 0;
                self.search_query.clear();
                self.calc_result = None;
                self.filtered_files.clear();
                match self.mode {
                    LauncherMode::Applications => self.filter_entries(),
                    LauncherMode::Projects => self.filter_projects(),
                    LauncherMode::Clipboard => self.load_clipboard(),
                    LauncherMode::Emoji => self.filter_emojis(),
                    LauncherMode::Notes => self.load_notes_entries(),
                    LauncherMode::CheatSheet | LauncherMode::DesktopMenu => {}
                }
            }
            Message::ToggleMode => {
                let next_mode = match self.mode {
                    LauncherMode::Applications => LauncherMode::Projects,
                    LauncherMode::Projects => LauncherMode::Clipboard,
                    LauncherMode::Clipboard => LauncherMode::Emoji,
                    LauncherMode::Emoji => LauncherMode::Notes,
                    LauncherMode::Notes => LauncherMode::CheatSheet,
                    LauncherMode::CheatSheet => LauncherMode::Applications,
                    LauncherMode::DesktopMenu => LauncherMode::DesktopMenu,
                };
                return Task::done(Message::SwitchMode(next_mode));
            }
            Message::SelectDesktopAction(action) => {
                return self.execute_desktop_action(action);
            }
            Message::SelectCategory(cat) => {
                self.selected_category = cat;
                self.selected_index = 0;
                self.filter_entries();
            }
            Message::SelectEmoji(emoji) => {
                let _ = Command::new("wl-copy").arg(&emoji).spawn();
                info!("Emoji copied to clipboard: {}", emoji);
                self.status_message = Some(format!(
                    "{}: {}",
                    self.language.tr_en("Copied", "Kopyalandı"),
                    emoji
                ));
                if !self.stay_open {
                    self.should_exit = true;
                }
            }
            Message::LaunchSpecificApp(entry) => {
                let launched = if let Err(e) = entry.launch() {
                    error!("Failed to launch app: {}", e);
                    self.status_message =
                        Some(format!("{}: {}", self.language.tr_en("Error", "Hata"), e));
                    false
                } else {
                    self.status_message = Some(format!(
                        "{}: {}",
                        self.language.tr_en("Launched", "Başlatıldı"),
                        entry.name
                    ));
                    true
                };
                if launched && !self.stay_open {
                    self.should_exit = true;
                }
            }
            Message::CopyCalcResult(val) => {
                let _ = copy_plain_text_to_clipboard(&val);
                self.status_message = Some(format!(
                    "{}: {}",
                    self.language.tr_en(
                        "Calculation result copied to clipboard",
                        "Hesaplama sonucu panoya kopyalandı",
                    ),
                    val
                ));
                if !self.stay_open {
                    self.should_exit = true;
                }
            }
            Message::CopyPlainText(val) => match copy_plain_text_to_clipboard(&val) {
                Ok(()) => {
                    self.status_message = Some(
                        self.language
                            .tr_en("Copied to clipboard!", "Panoya kopyalandı!")
                            .to_string(),
                    );
                    if !self.stay_open {
                        self.should_exit = true;
                    }
                }
                Err(e) => {
                    self.status_message =
                        Some(format!("{}: {}", self.language.tr_en("Error", "Hata"), e));
                }
            },
            Message::OpenUrl(url) => match Command::new("xdg-open").arg(&url).spawn() {
                Ok(_) => {
                    if !self.stay_open {
                        self.should_exit = true;
                    }
                }
                Err(e) => {
                    self.status_message =
                        Some(format!("{}: {}", self.language.tr_en("Error", "Hata"), e));
                }
            },
            Message::AskAiWithPrompt(prompt) => {
                let ai_bin = resolve_binary("corten-ai")
                    .unwrap_or_else(|| std::path::PathBuf::from("corten-ai"));
                match Command::new(&ai_bin).args(["--prompt", &prompt]).spawn() {
                    Ok(_) => {
                        if !self.stay_open {
                            self.should_exit = true;
                        }
                    }
                    Err(e) => {
                        self.status_message = Some(format!(
                            "{}: {}",
                            self.language
                                .tr_en("Failed to start AURA AI", "AURA AI başlatılamadı"),
                            e
                        ));
                    }
                }
            }
            Message::CopyFormattedClipboardJson(entry) => {
                let full_text = ClipboardManager::decode_entry_text(&entry)
                    .unwrap_or_else(|| entry.preview.clone());
                let payload = pretty_format_json(&full_text).unwrap_or(full_text);
                match copy_plain_text_to_clipboard(&payload) {
                    Ok(()) => {
                        self.status_message = Some(
                            self.language
                                .tr_en("Copied to clipboard!", "Panoya kopyalandı!")
                                .to_string(),
                        );
                        if !self.stay_open {
                            self.should_exit = true;
                        }
                    }
                    Err(e) => {
                        self.status_message =
                            Some(format!("{}: {}", self.language.tr_en("Error", "Hata"), e));
                    }
                }
            }
            Message::OpenClipboardUrl(entry) => {
                let full_url = ClipboardManager::decode_entry_text(&entry)
                    .unwrap_or_else(|| entry.preview.clone());
                let trimmed = full_url.trim().to_string();
                match Command::new("xdg-open").arg(&trimmed).spawn() {
                    Ok(_) => {
                        if !self.stay_open {
                            self.should_exit = true;
                        }
                    }
                    Err(e) => {
                        self.status_message =
                            Some(format!("{}: {}", self.language.tr_en("Error", "Hata"), e));
                    }
                }
            }
            Message::AskAiClipboardEntry(entry) => {
                let full_text = ClipboardManager::decode_entry_text(&entry)
                    .unwrap_or_else(|| entry.preview.clone());
                let capped: String = full_text.trim().chars().take(8000).collect();
                let prompt = format!("Explain or fix this log/snippet:\n{capped}");
                let ai_bin = resolve_binary("corten-ai")
                    .unwrap_or_else(|| std::path::PathBuf::from("corten-ai"));
                match Command::new(&ai_bin).args(["--prompt", &prompt]).spawn() {
                    Ok(_) => {
                        if !self.stay_open {
                            self.should_exit = true;
                        }
                    }
                    Err(e) => {
                        self.status_message = Some(format!(
                            "{}: {}",
                            self.language
                                .tr_en("Failed to start AURA AI", "AURA AI başlatılamadı"),
                            e
                        ));
                    }
                }
            }
            Message::LaunchSpecificFile(entry) => {
                let opened = match Command::new("xdg-open").arg(&entry.path).spawn() {
                    Ok(_) => {
                        self.status_message = Some(format!(
                            "{}: {}",
                            self.language.tr_en("File opened", "Dosya açıldı"),
                            entry.name
                        ));
                        true
                    }
                    Err(e) => {
                        error!("Failed to open file {}: {}", entry.path.display(), e);
                        self.status_message =
                            Some(format!("{}: {}", self.language.tr_en("Error", "Hata"), e));
                        false
                    }
                };
                if opened && !self.stay_open {
                    self.should_exit = true;
                }
            }
            Message::LaunchSpecificProject(project) => {
                let opened = if let Err(e) = project.open_in_editor() {
                    error!("Failed to open project: {}", e);
                    self.status_message =
                        Some(format!("{}: {}", self.language.tr_en("Error", "Hata"), e));
                    false
                } else {
                    self.status_message = Some(format!(
                        "{}: {}",
                        self.language.tr_en("Project opened", "Proje açıldı"),
                        project.name
                    ));
                    true
                };

                if opened && !self.stay_open {
                    self.should_exit = true;
                }
            }
            Message::OpenProjectTerminal(path) => {
                for terminal in [
                    "corten-terminal",
                    "/usr/local/bin/corten-terminal",
                    "target/release/corten-terminal",
                    "target/debug/corten-terminal",
                    "foot",
                    "alacritty",
                    "kitty",
                    "konsole",
                    "xterm",
                    "pterm",
                ] {
                    if Command::new(terminal).current_dir(&path).spawn().is_ok() {
                        break;
                    }
                }
                if !self.stay_open {
                    self.should_exit = true;
                }
            }
            Message::OpenProjectFiles(path) => {
                let path_str = path.to_string_lossy();
                let bin = resolve_binary("corten-files")
                    .unwrap_or_else(|| std::path::PathBuf::from("corten-files"));
                if Command::new(&bin).arg(&*path_str).spawn().is_err() {
                    let _ = Command::new("xdg-open").arg(&*path_str).spawn();
                }
                if !self.stay_open {
                    self.should_exit = true;
                }
            }
            Message::CopySpecificClipboard(entry) => {
                let copied = if let Err(e) = ClipboardManager::copy_to_clipboard(&entry) {
                    error!("Failed to copy to clipboard: {}", e);
                    self.status_message =
                        Some(format!("{}: {}", self.language.tr_en("Error", "Hata"), e));
                    false
                } else {
                    self.status_message = Some(
                        self.language
                            .tr_en("Copied to clipboard", "Panoya kopyalandı!")
                            .to_string(),
                    );
                    true
                };

                if copied && !self.stay_open {
                    self.should_exit = true;
                }
            }
            Message::SelectPrevious => {
                let total = self.current_count();
                if total > 0 {
                    if self.selected_index == 0 {
                        self.selected_index = total - 1;
                    } else {
                        self.selected_index -= 1;
                    }
                }
            }
            Message::SelectNext => {
                let total = self.current_count();
                if total > 0 {
                    if self.selected_index + 1 >= total {
                        self.selected_index = 0;
                    } else {
                        self.selected_index += 1;
                    }
                }
            }
            Message::ExecuteSelected => match self.mode {
                LauncherMode::Applications => {
                    if self.search_query.starts_with('>') {
                        if let Some(cmd) = self.filtered_commands.get(self.selected_index) {
                            match execute_quick_command(cmd.command) {
                                Ok(_) => {
                                    if !self.stay_open {
                                        self.should_exit = true;
                                    }
                                }
                                Err(e) => {
                                    error!("Failed to execute command '{}': {}", cmd.command, e);
                                    self.status_message = Some(format!(
                                        "{}: {}",
                                        self.language.tr_en("Launch failed", "Başlatma başarısız"),
                                        e
                                    ));
                                }
                            }
                        }
                        return Task::none();
                    }

                    if self.search_query.starts_with('?') || self.search_query.starts_with("ai:") {
                        let prompt = self
                            .search_query
                            .trim_start_matches('?')
                            .trim_start_matches("ai:")
                            .trim();
                        let ai_bin = resolve_binary("corten-ai")
                            .unwrap_or_else(|| std::path::PathBuf::from("corten-ai"));
                        if Command::new(&ai_bin)
                            .args(["--prompt", prompt])
                            .spawn()
                            .is_ok()
                            && !self.stay_open
                        {
                            self.should_exit = true;
                        }
                        return Task::none();
                    }

                    if self.filtered_entries.is_empty()
                        && self.calc_result.is_none()
                        && self.filtered_files.is_empty()
                        && !self.search_query.trim().is_empty()
                    {
                        let q = self.search_query.trim();
                        let term_cmd = format!(
                            "corten-terminal -e {} || alacritty -e {} || foot {} || kitty {} || xterm -e {}",
                            q, q, q, q, q
                        );
                        let _ = launch_fallback_chain(&term_cmd);
                        if !self.stay_open {
                            self.should_exit = true;
                        }
                        return Task::none();
                    }

                    let app_offset = if self.calc_result.is_some() { 1 } else { 0 };
                    if let Some((_, ref res)) = self.calc_result
                        && self.selected_index == 0
                    {
                        return Task::done(Message::CopyCalcResult(res.clone()));
                    }

                    let app_idx = self.selected_index.saturating_sub(app_offset);
                    if let Some(entry) = self.filtered_entries.get(app_idx) {
                        let launched = if let Err(e) = entry.launch() {
                            error!("Failed to launch app: {}", e);
                            self.status_message =
                                Some(format!("{}: {}", self.language.tr_en("Error", "Hata"), e));
                            false
                        } else {
                            self.status_message = Some(format!(
                                "{}: {}",
                                self.language.tr_en("Launched", "Başlatıldı"),
                                entry.name
                            ));
                            true
                        };

                        if launched && !self.stay_open {
                            self.should_exit = true;
                        }
                    } else {
                        let file_idx = app_idx.saturating_sub(self.filtered_entries.len());
                        if let Some(file_entry) = self.filtered_files.get(file_idx).cloned() {
                            return Task::done(Message::LaunchSpecificFile(file_entry));
                        }
                    }
                }
                LauncherMode::Projects => {
                    if let Some(proj) = self.filtered_projects.get(self.selected_index) {
                        let opened = if let Err(e) = proj.open_in_editor() {
                            error!("Failed to open project: {}", e);
                            self.status_message =
                                Some(format!("{}: {}", self.language.tr_en("Error", "Hata"), e));
                            false
                        } else {
                            self.status_message = Some(format!(
                                "{}: {}",
                                self.language.tr_en("Project opened", "Proje açıldı"),
                                proj.name
                            ));
                            true
                        };

                        if opened && !self.stay_open {
                            self.should_exit = true;
                        }
                    }
                }
                LauncherMode::Clipboard => {
                    if let Some(entry) = self.filtered_clipboard.get(self.selected_index) {
                        let copied = if let Err(e) = ClipboardManager::copy_to_clipboard(entry) {
                            error!("Failed to copy to clipboard: {}", e);
                            self.status_message =
                                Some(format!("{}: {}", self.language.tr_en("Error", "Hata"), e));
                            false
                        } else {
                            self.status_message = Some(
                                self.language
                                    .tr_en("Copied to clipboard", "Panoya kopyalandı!")
                                    .to_string(),
                            );
                            true
                        };

                        if copied && !self.stay_open {
                            self.should_exit = true;
                        }
                    }
                }
                LauncherMode::Emoji => {
                    if let Some(entry) = self.filtered_emojis.get(self.selected_index) {
                        let emoji = entry.emoji.to_string();
                        return Task::done(Message::SelectEmoji(emoji));
                    }
                }
                LauncherMode::Notes => {
                    let trimmed = self.search_query.trim();
                    let has_new_item = !trimmed.is_empty();
                    if has_new_item && self.selected_index == 0 {
                        append_note_file(trimmed);
                        self.search_query.clear();
                        self.load_notes_entries();
                        self.selected_index = 0;
                        self.status_message =
                            Some(self.language.tr_en("Note saved", "Not kaydedildi").into());
                        return Task::none();
                    }

                    let note_idx = if has_new_item {
                        self.selected_index.saturating_sub(1)
                    } else {
                        self.selected_index
                    };

                    if let Some(note) = self.filtered_notes.get(note_idx) {
                        let clean = note.trim_start_matches("- ").to_string();
                        let mut child = Command::new("wl-copy")
                            .stdin(std::process::Stdio::piped())
                            .spawn()
                            .ok();
                        if let Some(ref mut c) = child
                            && let Some(ref mut stdin) = c.stdin
                        {
                            use std::io::Write;
                            let _ = stdin.write_all(clean.as_bytes());
                        }
                        self.status_message = Some(
                            self.language
                                .tr_en("Note copied to clipboard", "Not panoya kopyalandı")
                                .into(),
                        );
                        if !self.stay_open {
                            self.should_exit = true;
                        }
                    }
                }
                LauncherMode::CheatSheet => {
                    if !self.stay_open {
                        self.should_exit = true;
                    }
                }
                LauncherMode::DesktopMenu => {
                    let items = self.desktop_menu_items();
                    if let Some(item) = items.get(self.selected_index) {
                        let action = item.action;
                        return self.execute_desktop_action(action);
                    }
                }
            },
            Message::ToggleLauncherStyle => {
                let next_style = match self.config.style {
                    LauncherStyle::Spotlight => LauncherStyle::Dashboard,
                    LauncherStyle::Dashboard => LauncherStyle::Spotlight,
                    LauncherStyle::StartMenu => LauncherStyle::Spotlight,
                };
                self.config.style = next_style;
                if next_style == LauncherStyle::Dashboard && self.search_query.trim().is_empty() {
                    self.filter_entries();
                }
                return Task::none();
            }
            Message::SwitchLauncherStyle(style) => {
                self.config.style = style;
                if style == LauncherStyle::Dashboard && self.search_query.trim().is_empty() {
                    self.filter_entries();
                }
                return Task::none();
            }
            Message::OpenSettings => {
                let bin = resolve_binary("corten-settings")
                    .unwrap_or_else(|| std::path::PathBuf::from("corten-settings"));
                if std::process::Command::new(&bin).spawn().is_err() {
                    let _ = std::process::Command::new("gnome-control-center").spawn();
                }
                if !self.stay_open {
                    self.should_exit = true;
                }
            }
            Message::LockScreen => {
                if std::process::Command::new("corten-lock").spawn().is_err() {
                    let _ = std::process::Command::new("loginctl")
                        .arg("lock-session")
                        .spawn();
                }
                if !self.stay_open {
                    self.should_exit = true;
                }
            }
            Message::PowerOff => {
                let _ = std::process::Command::new("systemctl")
                    .arg("poweroff")
                    .spawn();
                if !self.stay_open {
                    self.should_exit = true;
                }
            }
            Message::CloseRequested => {
                if self.closing_transition.is_none() {
                    self.closing_transition = Some(Transition::new(110));
                }
            }
            Message::NoOp => {}
            Message::LaunchCommand(cmd) => match execute_quick_command(&cmd) {
                Ok(_) => {
                    if !self.stay_open {
                        self.should_exit = true;
                    }
                }
                Err(e) => {
                    error!("Failed to launch command '{}': {}", cmd, e);
                    self.status_message = Some(format!(
                        "{}: {}",
                        self.language.tr_en("Launch failed", "Başlatma başarısız"),
                        e
                    ));
                }
            },
            Message::IpcCommand(cmd) => match cmd {
                LauncherIpcCommand::Toggle => {
                    self.is_visible = !self.is_visible;
                    if !self.is_visible {
                        self.should_exit = true;
                    }
                }
                LauncherIpcCommand::Open => {
                    self.is_visible = true;
                }
                LauncherIpcCommand::Close => {
                    self.should_exit = true;
                }
                LauncherIpcCommand::ReloadConfig => {
                    info!(
                        "Launcher: ReloadConfig received, reading from ~/.config/corten/launcher.toml"
                    );
                    if let Ok(new_cfg) =
                        ConfigManager::<LauncherConfig>::load_or_default("launcher")
                    {
                        self.config = new_cfg.get().clone();
                        info!("Launcher config reloaded: {:?}", self.config);
                    }
                }
            },
            Message::IcedEvent(Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key,
                modified_key: _,
                physical_key: _,
                location: _,
                modifiers,
                text: _,
            })) => match key {
                Key::Named(Named::Escape) => {
                    self.should_exit = true;
                }
                Key::Named(Named::Tab) => {
                    let next_mode = match self.mode {
                        LauncherMode::Applications => LauncherMode::Projects,
                        LauncherMode::Projects => LauncherMode::Clipboard,
                        LauncherMode::Clipboard => LauncherMode::Emoji,
                        LauncherMode::Emoji => LauncherMode::Notes,
                        LauncherMode::Notes => LauncherMode::CheatSheet,
                        LauncherMode::CheatSheet => LauncherMode::Applications,
                        LauncherMode::DesktopMenu => LauncherMode::DesktopMenu,
                    };
                    self.mode = next_mode;
                    self.selected_index = 0;
                    self.search_query.clear();
                    match self.mode {
                        LauncherMode::Applications => self.filter_entries(),
                        LauncherMode::Projects => self.filter_projects(),
                        LauncherMode::Clipboard => self.load_clipboard(),
                        LauncherMode::Emoji => self.filter_emojis(),
                        LauncherMode::Notes => self.load_notes_entries(),
                        LauncherMode::CheatSheet | LauncherMode::DesktopMenu => {}
                    }
                    return scrollable::snap_to(
                        scrollable::Id::new(SCROLLABLE_ID),
                        scrollable::RelativeOffset::START,
                    );
                }
                ref k
                    if matches!(k, Key::Named(Named::ArrowDown))
                        || matches!(k, Key::Character(c) if (c == "j" || c == "J" || c == "n" || c == "N") && modifiers.control()) =>
                {
                    let total = self.current_count();
                    if total > 0 {
                        if self.selected_index + 1 >= total {
                            self.selected_index = 0;
                        } else {
                            self.selected_index += 1;
                        }

                        let offset =
                            self.selected_index as f32 / total.saturating_sub(1).max(1) as f32;
                        return scrollable::snap_to(
                            scrollable::Id::new(SCROLLABLE_ID),
                            scrollable::RelativeOffset { x: 0.0, y: offset },
                        );
                    }
                }
                ref k
                    if matches!(k, Key::Named(Named::ArrowUp))
                        || matches!(k, Key::Character(c) if (c == "k" || c == "K" || c == "p" || c == "P") && modifiers.control()) =>
                {
                    let total = self.current_count();
                    if total > 0 {
                        if self.selected_index == 0 {
                            self.selected_index = total - 1;
                        } else {
                            self.selected_index -= 1;
                        }

                        let offset =
                            self.selected_index as f32 / total.saturating_sub(1).max(1) as f32;
                        return scrollable::snap_to(
                            scrollable::Id::new(SCROLLABLE_ID),
                            scrollable::RelativeOffset { x: 0.0, y: offset },
                        );
                    }
                }
                Key::Named(Named::Enter) => {
                    if self.mode == LauncherMode::Applications
                        && self.filtered_entries.is_empty()
                        && self.calc_result.is_none()
                        && self.filtered_files.is_empty()
                        && !self.search_query.trim().is_empty()
                        && !self.search_query.starts_with('>')
                    {
                        let q = self.search_query.trim();
                        if modifiers.control() {
                            let web_cmd = format!("xdg-open 'https://duckduckgo.com/?q={}'", q);
                            let _ = launch_fallback_chain(&web_cmd);
                            if !self.stay_open {
                                self.should_exit = true;
                            }
                            return Task::none();
                        } else if modifiers.alt() {
                            let files_cmd = format!("corten-files --search '{}'", q);
                            let _ = launch_fallback_chain(&files_cmd);
                            if !self.stay_open {
                                self.should_exit = true;
                            }
                            return Task::none();
                        }
                    }
                    return self.update(Message::ExecuteSelected);
                }
                _ => {}
            },
            Message::IcedEvent(Event::Window(iced::window::Event::Unfocused)) => {
                if !self.stay_open {
                    self.should_exit = true;
                }
            }
            Message::IcedEvent(_) | Message::LayerAction(_) => {}
        }
        if self.should_exit {
            std::process::exit(0);
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Self::Message> {
        let palette = Palette::for_mode(self.theme_mode).with_patina(self.active_patina);
        let entrance_eased = self.entrance.emphasized_decelerate().clamp(0.0, 1.0);
        let closing_eased = self
            .closing_transition
            .map(|c| c.eased().clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let entrance_alpha =
            ((0.20 + 0.80 * entrance_eased) * (1.0 - closing_eased)).clamp(0.0, 1.0);
        let content_alpha = (0.82 + 0.18 * self.mode_transition.eased()).clamp(0.0, 1.0);
        let slide_offset_y = (1.0 - entrance_eased) * 12.0 + closing_eased * 10.0;

        if self.mode == LauncherMode::DesktopMenu {
            return self.view_desktop_context_menu(palette, entrance_alpha, content_alpha);
        }

        if self.config.style == LauncherStyle::StartMenu {
            // Start menu view
            let close_btn = button(
                text(Icon::X)
                    .font(LUCIDE_FONT)
                    .size(13.0)
                    .color(palette.text_muted.to_iced()),
            )
            .padding([4, 8])
            .style(|_, status| {
                let bg = match status {
                    button::Status::Hovered => iced::Color::from_rgba(1.0, 0.2, 0.2, 0.25),
                    _ => iced::Color::TRANSPARENT,
                };
                button::Style {
                    background: Some(bg.into()),
                    border: iced::Border {
                        radius: iced::border::Radius::from(6.0),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            })
            .on_press(Message::CloseRequested);

            let search_box = container(
                row![
                    text(Icon::SEARCH)
                        .font(LUCIDE_FONT)
                        .size(15.0)
                        .color(palette.primary.to_iced()),
                    text_input(
                        self.language
                            .tr_en("Search apps and files...", "Uygulama ve dosya ara..."),
                        &self.search_query,
                    )
                    .size(13.0)
                    .on_input(Message::SearchInputChanged)
                    .on_submit(Message::ExecuteSelected)
                    .width(Length::Fill)
                    .padding([4, 6])
                    .style(move |_, _| text_input::Style {
                        background: iced::Background::Color(iced::Color::TRANSPARENT),
                        border: iced::Border::default(),
                        icon: palette.primary.to_iced(),
                        placeholder: palette.text_muted.to_iced(),
                        value: palette.text_primary.to_iced(),
                        selection: iced::Color::from_rgba(
                            palette.primary.r,
                            palette.primary.g,
                            palette.primary.b,
                            0.4,
                        ),
                    }),
                    close_btn,
                ]
                .spacing(8)
                .padding([6, 10])
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(
                    palette.surface_container_high().to_iced(),
                )),
                border: iced::Border {
                    color: iced::Color::TRANSPARENT,
                    width: 0.0,
                    radius: iced::border::Radius::from(Radius::FULL),
                },
                ..Default::default()
            });

            // Quick Access Favorites Row
            let fav_tile = |label: &'static str, icon_char: char, cmd: &'static str| {
                button(
                    iced::widget::column![
                        text(icon_char)
                            .font(LUCIDE_FONT)
                            .size(18.0)
                            .color(palette.primary.to_iced()),
                        text(label).size(11.0).color(palette.text_primary.to_iced()),
                    ]
                    .spacing(5)
                    .align_x(Alignment::Center),
                )
                .width(Length::FillPortion(1))
                .height(Length::Fixed(56.0))
                .padding([6, 4])
                .style(|_, status| {
                    let bg = match status {
                        button::Status::Hovered => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.12),
                        _ => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.04),
                    };
                    button::Style {
                        background: Some(iced::Background::Color(bg)),
                        border: iced::Border {
                            color: iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                            width: 1.0,
                            radius: iced::border::Radius::from(10.0),
                        },
                        ..Default::default()
                    }
                })
                .on_press(Message::LaunchCommand(cmd.into()))
            };

            let favorites_row = row![
                fav_tile("Terminal", Icon::TERMINAL, "corten-terminal || foot || alacritty || kitty || pterm || konsole || xterm"),
                fav_tile(self.language.tr_en("Files", "Dosyalar"), Icon::FOLDER, "corten-files || nautilus || thunar || pcmanfm || dolphin || ark || xdg-open ~"),
                fav_tile(self.language.tr_en("Browser", "Tarayıcı"), Icon::GLOBE, "brave || zen-browser || firefox || chromium || google-chrome-stable || xdg-open https://"),
                fav_tile(self.language.tr_en("Code", "Kod"), Icon::CODE, "code || zeditor || antigravity-ide || codium || gedit || kate || vim"),
            ]
            .spacing(8)
            .width(Length::Fill)
            .align_y(Alignment::Center);

            // Categories pill filters
            let cat_pill = |label: &'static str, cat: AppCategory, is_active: bool| {
                button(text(label).size(11.0).color(if is_active {
                    palette.primary.to_iced()
                } else {
                    palette.text_muted.to_iced()
                }))
                .padding([4, 10])
                .style(move |_, status| {
                    let bg = if is_active {
                        iced::Color::from_rgba(
                            palette.primary.r,
                            palette.primary.g,
                            palette.primary.b,
                            0.18,
                        )
                    } else {
                        match status {
                            button::Status::Hovered => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.10),
                            _ => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.05),
                        }
                    };
                    button::Style {
                        background: Some(iced::Background::Color(bg)),
                        border: iced::Border {
                            color: if is_active {
                                iced::Color::from_rgba(
                                    palette.primary.r,
                                    palette.primary.g,
                                    palette.primary.b,
                                    0.4,
                                )
                            } else {
                                iced::Color::TRANSPARENT
                            },
                            width: 1.0,
                            radius: iced::border::Radius::from(10.0),
                        },
                        ..Default::default()
                    }
                })
                .on_press(Message::SelectCategory(cat))
            };

            let mode_pill = |label: &'static str, prefix: &'static str| {
                let is_on = !prefix.is_empty() && self.search_query.starts_with(prefix);
                button(text(label).size(10.5).color(if is_on {
                    palette.on_primary().to_iced()
                } else {
                    palette.text_muted.to_iced()
                }))
                .padding([3, 8])
                .style(move |_, _| button::Style {
                    background: Some(iced::Background::Color(if is_on {
                        palette.primary.to_iced()
                    } else {
                        palette.surface_hover.to_iced()
                    })),
                    border: iced::Border {
                        radius: iced::border::Radius::from(8.0),
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .on_press(Message::SearchInputChanged(prefix.to_string()))
            };

            let categories_row = row![
                cat_pill(
                    self.language.tr_en("All", "Tümü"),
                    AppCategory::All,
                    self.selected_category == AppCategory::All
                ),
                cat_pill(
                    self.language.tr_en("Dev", "Geliştirme"),
                    AppCategory::Development,
                    self.selected_category == AppCategory::Development
                ),
                cat_pill(
                    self.language.tr_en("Media", "Grafik"),
                    AppCategory::Media,
                    self.selected_category == AppCategory::Media
                ),
                cat_pill(
                    self.language.tr_en("Internet", "İnternet"),
                    AppCategory::Internet,
                    self.selected_category == AppCategory::Internet
                ),
                cat_pill(
                    self.language.tr_en("Office", "Ofis"),
                    AppCategory::Office,
                    self.selected_category == AppCategory::Office
                ),
                cat_pill(
                    self.language.tr_en("System", "Sistem"),
                    AppCategory::System,
                    self.selected_category == AppCategory::System
                ),
                mode_pill("Emoji (.)", ". "),
                mode_pill(self.language.tr_en("Cmd (>)", "Komut (>)"), "> "),
                mode_pill("AI (?)", "? "),
            ]
            .spacing(5)
            .align_y(Alignment::Center);

            // Applications List Section Header
            let section_title = if !self.search_query.trim().is_empty() {
                if self.language == Language::Tr {
                    format!("Arama Sonuçları: \"{}\"", self.search_query)
                } else {
                    format!("Search Results: \"{}\"", self.search_query)
                }
            } else {
                match self.selected_category {
                    AppCategory::All => self
                        .language
                        .tr_en("All Applications", "Tüm Uygulamalar")
                        .to_string(),
                    AppCategory::Development => self
                        .language
                        .tr_en("Development Applications", "Geliştirme Uygulamaları")
                        .to_string(),
                    AppCategory::Media => self
                        .language
                        .tr_en(
                            "Graphics & Media Applications",
                            "Grafik ve Medya Uygulamaları",
                        )
                        .to_string(),
                    AppCategory::Internet => self
                        .language
                        .tr_en("Internet Applications", "İnternet Uygulamaları")
                        .to_string(),
                    AppCategory::Office => self
                        .language
                        .tr_en("Office Applications", "Ofis Uygulamaları")
                        .to_string(),
                    AppCategory::System => self
                        .language
                        .tr_en("System Applications", "Sistem Uygulamaları")
                        .to_string(),
                }
            };

            // Applications Scrollable List
            let mut apps_list = iced::widget::column![].spacing(4).width(Length::Fill);

            if let Some((ref expr, ref calc_res)) = self.calc_result {
                let res_clone = calc_res.clone();
                let calc_card = button(
                    row![
                        text(Icon::ACTIVITY)
                            .font(LUCIDE_FONT)
                            .size(18.0)
                            .color(palette.primary.to_iced()),
                        iced::widget::column![
                            text(format!("= {}", calc_res))
                                .size(15.0)
                                .font(corten_theme::NOTO_SANS_BOLD)
                                .color(palette.primary.to_iced()),
                            text(if self.language == Language::Tr {
                                format!("Hesaplama: {} (Kopyalamak için tıklayın)", expr)
                            } else {
                                format!("Calculation: {} (Click to copy)", expr)
                            })
                            .size(11.0)
                            .color(palette.text_muted.to_iced()),
                        ]
                        .spacing(2)
                        .width(Length::Fill),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([8, 10])
                .style(move |_, _| button::Style {
                    background: Some(iced::Background::Color(iced::Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        0.16,
                    ))),
                    border: iced::Border {
                        color: palette.primary.to_iced(),
                        width: 1.0,
                        radius: iced::border::Radius::from(8.0),
                    },
                    ..Default::default()
                })
                .on_press(Message::CopyCalcResult(res_clone));
                apps_list = apps_list.push(calc_card);
            }

            if self.search_query.starts_with('>') {
                apps_list = apps_list.push(render_command_list(
                    &self.filtered_commands,
                    self.selected_index,
                    palette,
                    self.language,
                ));
            } else if self.filtered_entries.is_empty() && self.calc_result.is_none() {
                apps_list = apps_list.push(render_smart_empty_state(
                    &self.search_query,
                    palette,
                    self.language,
                ));
            } else {
                for (idx, entry) in self.filtered_entries.iter().take(120).enumerate() {
                    let is_sel = idx == self.selected_index;
                    let entry_clone = entry.clone();
                    let icon_view = render_app_icon(entry, 28.0, palette.primary.to_iced());

                    let active_strip = container(text(""))
                        .width(Length::Fixed(3.0))
                        .height(Length::Fixed(20.0))
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(if is_sel {
                                palette.primary.to_iced()
                            } else {
                                iced::Color::TRANSPARENT
                            })),
                            border: iced::Border {
                                radius: iced::border::Radius::from(2.0),
                                ..Default::default()
                            },
                            ..Default::default()
                        });

                    let app_icon_box = container(icon_view)
                        .center_x(Length::Fixed(32.0))
                        .center_y(Length::Fixed(32.0));

                    let item_btn = button(
                        row![
                            active_strip,
                            app_icon_box,
                            iced::widget::column![
                                text(&entry.name)
                                    .size(13.0)
                                    .font(corten_theme::NOTO_SANS_SEMIBOLD)
                                    .color(if is_sel {
                                        palette.primary.to_iced()
                                    } else {
                                        palette.text_primary.to_iced()
                                    }),
                                text(entry.comment.as_deref().unwrap_or(&entry.exec))
                                    .size(11.0)
                                    .color(palette.text_muted.to_iced()),
                            ]
                            .spacing(2)
                            .width(Length::Fill),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding([5, 8])
                    .style(move |_, status| {
                        let bg = match status {
                            button::Status::Hovered => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.10),
                            _ if is_sel => iced::Color::from_rgba(
                                palette.primary.r,
                                palette.primary.g,
                                palette.primary.b,
                                0.18,
                            ),
                            _ => iced::Color::TRANSPARENT,
                        };
                        button::Style {
                            background: Some(iced::Background::Color(bg)),
                            border: iced::Border {
                                color: if is_sel {
                                    palette.primary.to_iced()
                                } else {
                                    iced::Color::TRANSPARENT
                                },
                                width: 1.0,
                                radius: iced::border::Radius::from(8.0),
                            },
                            ..Default::default()
                        }
                    })
                    .on_press(Message::LaunchSpecificApp(entry_clone));

                    apps_list = apps_list.push(item_btn);
                }
            }

            // Bottom Footer with Settings and Power Off
            let footer_row = row![
                button(
                    row![
                        text(Icon::SETTINGS)
                            .font(LUCIDE_FONT)
                            .size(14.0)
                            .color(palette.text_muted.to_iced()),
                        text(self.language.tr_en("Settings", "Ayarlar"))
                            .size(12.0)
                            .color(palette.text_muted.to_iced()),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([4, 10])
                .on_press(Message::OpenSettings)
                .style(|_, status| {
                    let bg = match status {
                        button::Status::Hovered => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        _ => iced::Color::TRANSPARENT,
                    };
                    button::Style {
                        background: Some(bg.into()),
                        border: iced::Border {
                            radius: iced::border::Radius::from(6.0),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }),
                button(
                    row![
                        text(Icon::APP_WINDOW)
                            .font(LUCIDE_FONT)
                            .size(14.0)
                            .color(palette.primary.to_iced()),
                        text(self.language.tr_en("Grid", "Izgara"))
                            .size(12.0)
                            .color(palette.text_primary.to_iced()),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([4, 10])
                .on_press(Message::SwitchLauncherStyle(LauncherStyle::Dashboard))
                .style(move |_, status| {
                    let bg = match status {
                        button::Status::Hovered => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.12),
                        _ => iced::Color::from_rgba(
                            palette.primary.r,
                            palette.primary.g,
                            palette.primary.b,
                            0.10,
                        ),
                    };
                    button::Style {
                        background: Some(bg.into()),
                        border: iced::Border {
                            color: iced::Color::from_rgba(
                                palette.primary.r,
                                palette.primary.g,
                                palette.primary.b,
                                0.25,
                            ),
                            width: 1.0,
                            radius: iced::border::Radius::from(6.0),
                        },
                        ..Default::default()
                    }
                }),
                button(
                    row![
                        text(Icon::SEARCH)
                            .font(LUCIDE_FONT)
                            .size(13.0)
                            .color(palette.primary.to_iced()),
                        text("Spotlight")
                            .size(12.0)
                            .color(palette.text_primary.to_iced()),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([4, 10])
                .on_press(Message::SwitchLauncherStyle(LauncherStyle::Spotlight))
                .style(move |_, status| {
                    let bg = match status {
                        button::Status::Hovered => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.12),
                        _ => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.05),
                    };
                    button::Style {
                        background: Some(bg.into()),
                        border: iced::Border {
                            color: iced::Color::from_rgba(1.0, 1.0, 1.0, 0.15),
                            width: 1.0,
                            radius: iced::border::Radius::from(6.0),
                        },
                        ..Default::default()
                    }
                }),
                horizontal_space(),
                button(
                    row![
                        text(Icon::POWER)
                            .font(LUCIDE_FONT)
                            .size(14.0)
                            .color(palette.danger.to_iced()),
                        text(self.language.tr_en("Shut Down", "Kapat"))
                            .size(12.0)
                            .color(palette.danger.to_iced()),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([4, 10])
                .on_press(Message::PowerOff)
                .style(|_, status| {
                    let bg = match status {
                        button::Status::Hovered => iced::Color::from_rgba(1.0, 0.2, 0.2, 0.2),
                        _ => iced::Color::TRANSPARENT,
                    };
                    button::Style {
                        background: Some(bg.into()),
                        border: iced::Border {
                            radius: iced::border::Radius::from(6.0),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }),
            ]
            .width(Length::Fill)
            .align_y(Alignment::Center)
            .padding([4, 4]);

            let start_preview_pane: Element<'_, Self::Message> = if let Some(sel_app) =
                self.filtered_entries.get(self.selected_index)
            {
                let sel_clone = sel_app.clone();
                let hero_icon = render_app_icon(sel_app, 44.0, palette.primary.to_iced());
                let desc_txt = sel_app
                    .comment
                    .as_deref()
                    .or(sel_app.generic_name.as_deref())
                    .unwrap_or_else(|| {
                        self.language
                            .tr_en("Desktop Application", "Masaüstü Uygulaması")
                    });

                container(
                    iced::widget::column![
                        container(hero_icon)
                            .width(Length::Fixed(64.0))
                            .height(Length::Fixed(64.0))
                            .center_x(Length::Fill)
                            .center_y(Length::Fill)
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(iced::Color::from_rgba(
                                    palette.primary.r,
                                    palette.primary.g,
                                    palette.primary.b,
                                    0.14,
                                ))),
                                border: iced::Border {
                                    color: iced::Color::from_rgba(
                                        palette.primary.r,
                                        palette.primary.g,
                                        palette.primary.b,
                                        0.35,
                                    ),
                                    width: 1.0,
                                    radius: iced::border::Radius::from(14.0),
                                },
                                ..Default::default()
                            }),
                        text(&sel_app.name)
                            .size(14.0)
                            .font(corten_theme::NOTO_SANS_BOLD)
                            .color(palette.text_primary.to_iced()),
                        text(desc_txt)
                            .size(11.0)
                            .color(palette.text_muted.to_iced()),
                        container(
                            text(&sel_app.exec)
                                .size(10.0)
                                .font(iced::Font::MONOSPACE)
                                .color(palette.primary.to_iced()),
                        )
                        .padding([5, 8])
                        .width(Length::Fill)
                        .style(|_| container::Style {
                            background: Some(iced::Background::Color(iced::Color::from_rgba(
                                0.03, 0.04, 0.06, 0.85,
                            ))),
                            border: iced::Border {
                                color: iced::Color::from_rgba(1.0, 1.0, 1.0, 0.07),
                                width: 1.0,
                                radius: iced::border::Radius::from(6.0),
                            },
                            ..Default::default()
                        }),
                        Space::new(Length::Fill, Length::Fill),
                        row![
                            text(Icon::ARROW_UP)
                                .font(LUCIDE_FONT)
                                .size(10.0)
                                .color(palette.text_muted.to_iced()),
                            text(Icon::ARROW_DOWN)
                                .font(LUCIDE_FONT)
                                .size(10.0)
                                .color(palette.text_muted.to_iced()),
                            text(self.language.tr_en("Select • Enter Open", "Seç • Enter Aç"))
                                .size(10.0)
                                .color(palette.text_muted.to_iced()),
                        ]
                        .spacing(3)
                        .align_y(Alignment::Center),
                        button(
                            row![
                                text(Icon::CHEVRON_RIGHT).font(LUCIDE_FONT).size(12.0),
                                text(
                                    self.language
                                        .tr_en("Launch Application", "Uygulamayı Başlat")
                                )
                                .size(11.5),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center),
                        )
                        .width(Length::Fill)
                        .padding([7, 12])
                        .style(move |_, _| button::Style {
                            background: Some(iced::Background::Color(palette.primary.to_iced())),
                            text_color: palette.on_primary().to_iced(),
                            border: iced::Border {
                                radius: iced::border::Radius::from(8.0),
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                        .on_press(Message::LaunchSpecificApp(sel_clone)),
                    ]
                    .spacing(8)
                    .align_x(Alignment::Center)
                    .height(Length::Fill),
                )
                .width(Length::FillPortion(2))
                .height(Length::Fixed(320.0))
                .padding(12)
                .style(|_| container::Style {
                    background: Some(iced::Background::Color(iced::Color::from_rgba(
                        1.0, 1.0, 1.0, 0.03,
                    ))),
                    border: iced::Border {
                        color: iced::Color::from_rgba(1.0, 1.0, 1.0, 0.07),
                        width: 1.0,
                        radius: iced::border::Radius::from(10.0),
                    },
                    ..Default::default()
                })
                .into()
            } else {
                Space::new(Length::Shrink, Length::Shrink).into()
            };

            let split_apps_area = row![
                scrollable(apps_list)
                    .direction(scrollable::Direction::Vertical(
                        scrollable::Scrollbar::new()
                            .width(4.0)
                            .scroller_width(4.0)
                            .margin(2.0),
                    ))
                    .style(move |_, _| scrollable::Style {
                        container: container::Style::default(),
                        vertical_rail: scrollable::Rail {
                            background: None,
                            border: iced::Border::default(),
                            scroller: scrollable::Scroller {
                                color: palette.border.to_iced(),
                                border: iced::Border {
                                    radius: iced::border::Radius::from(Radius::FULL),
                                    ..Default::default()
                                },
                            },
                        },
                        horizontal_rail: scrollable::Rail {
                            background: None,
                            border: iced::Border::default(),
                            scroller: scrollable::Scroller {
                                color: iced::Color::TRANSPARENT,
                                border: iced::Border::default(),
                            },
                        },
                        gap: None,
                    })
                    .height(Length::Fixed(320.0))
                    .width(Length::FillPortion(3)),
                start_preview_pane,
            ]
            .spacing(10)
            .width(Length::Fill);

            let menu_card = container(
                iced::widget::column![
                    search_box,
                    favorites_row,
                    categories_row,
                    text(section_title)
                        .size(12.0)
                        .font(corten_theme::NOTO_SANS_SEMIBOLD)
                        .color(palette.primary.to_iced()),
                    split_apps_area,
                    footer_row,
                ]
                .spacing(10)
                .width(Length::Fill)
                .height(Length::Fill),
            )
            .padding([14, 16])
            .width(Length::Fixed(680.0))
            // Material 3 emphasized-decelerate upward reveal matching the dock popovers.
            .height(Length::Fixed(
                (48.0 + 542.0 * (entrance_eased * (1.0 - 0.18 * closing_eased)).clamp(0.0, 1.0))
                    .round(),
            ))
            .clip(true)
            .style(move |_| {
                let mut style = acrylic_glass_style(palette, Radius::LG);
                if let Some(iced::Background::Color(c)) = style.background {
                    style.background = Some(iced::Background::Color(iced::Color::from_rgba(
                        c.r,
                        c.g,
                        c.b,
                        c.a * entrance_alpha,
                    )));
                }
                style.border.color.a *= entrance_alpha;
                style.shadow.color.a *= entrance_alpha;
                style
            });

            let inner_card = mouse_area(menu_card).on_press(Message::NoOp);

            return mouse_area(
                container(inner_card)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Center)
                    .align_y(iced::alignment::Vertical::Bottom)
                    .padding(iced::Padding {
                        top: 0.0,
                        right: 0.0,
                        bottom: (84.0 - slide_offset_y).max(0.0),
                        left: 0.0,
                    }),
            )
            .on_press(Message::CloseRequested)
            .into();
        }

        // Header Mode Tabs
        let mode_tabs = row![
            button(text("Uygulamalar").size(Typography::CAPTION).color(
                if self.mode == LauncherMode::Applications {
                    palette.primary.to_iced()
                } else {
                    palette.text_muted.to_iced()
                }
            ))
            .padding([4, 12])
            .style(move |_, _| button::Style {
                background: Some(iced::Background::Color(
                    if self.mode == LauncherMode::Applications {
                        palette.surface_hover.to_iced()
                    } else {
                        iced::Color::TRANSPARENT
                    }
                )),
                text_color: palette.text_primary.to_iced(),
                border: iced::Border {
                    color: if self.mode == LauncherMode::Applications {
                        palette.primary.to_iced()
                    } else {
                        iced::Color::TRANSPARENT
                    },
                    width: 1.0,
                    radius: iced::border::Radius::from(Radius::SM),
                },
                shadow: iced::Shadow::default(),
            })
            .on_press(Message::SwitchMode(LauncherMode::Applications)),
            button(
                text(
                    self.language
                        .tr_en("Projects (Dev)", "Projeler (Geliştirme)")
                )
                .size(Typography::CAPTION)
                .color(if self.mode == LauncherMode::Projects {
                    palette.primary.to_iced()
                } else {
                    palette.text_muted.to_iced()
                })
            )
            .padding([4, 12])
            .style(move |_, _| button::Style {
                background: Some(iced::Background::Color(
                    if self.mode == LauncherMode::Projects {
                        palette.surface_hover.to_iced()
                    } else {
                        iced::Color::TRANSPARENT
                    }
                )),
                text_color: palette.text_primary.to_iced(),
                border: iced::Border {
                    color: if self.mode == LauncherMode::Projects {
                        palette.primary.to_iced()
                    } else {
                        iced::Color::TRANSPARENT
                    },
                    width: 1.0,
                    radius: iced::border::Radius::from(Radius::SM),
                },
                shadow: iced::Shadow::default(),
            })
            .on_press(Message::SwitchMode(LauncherMode::Projects)),
            button(
                text(
                    self.language
                        .tr_en("Clipboard (cliphist)", "Pano (cliphist)")
                )
                .size(Typography::CAPTION)
                .color(if self.mode == LauncherMode::Clipboard {
                    palette.primary.to_iced()
                } else {
                    palette.text_muted.to_iced()
                }),
            )
            .padding([4, 12])
            .style(move |_, _| button::Style {
                background: Some(iced::Background::Color(
                    if self.mode == LauncherMode::Clipboard {
                        palette.surface_hover.to_iced()
                    } else {
                        iced::Color::TRANSPARENT
                    }
                )),
                text_color: palette.text_primary.to_iced(),
                border: iced::Border {
                    color: if self.mode == LauncherMode::Clipboard {
                        palette.primary.to_iced()
                    } else {
                        iced::Color::TRANSPARENT
                    },
                    width: 1.0,
                    radius: iced::border::Radius::from(Radius::SM),
                },
                shadow: iced::Shadow::default(),
            })
            .on_press(Message::SwitchMode(LauncherMode::Clipboard)),
            button(text("Emoji (:e)").size(Typography::CAPTION).color(
                if self.mode == LauncherMode::Emoji {
                    palette.primary.to_iced()
                } else {
                    palette.text_muted.to_iced()
                }
            ))
            .padding([4, 12])
            .style(move |_, _| button::Style {
                background: Some(iced::Background::Color(
                    if self.mode == LauncherMode::Emoji {
                        palette.surface_hover.to_iced()
                    } else {
                        iced::Color::TRANSPARENT
                    }
                )),
                text_color: palette.text_primary.to_iced(),
                border: iced::Border {
                    color: if self.mode == LauncherMode::Emoji {
                        palette.primary.to_iced()
                    } else {
                        iced::Color::TRANSPARENT
                    },
                    width: 1.0,
                    radius: iced::border::Radius::from(Radius::SM),
                },
                shadow: iced::Shadow::default(),
            })
            .on_press(Message::SwitchMode(LauncherMode::Emoji)),
            button(
                row![
                    text(Icon::CLIPBOARD).font(LUCIDE_FONT).size(13.0).color(
                        if self.mode == LauncherMode::Notes {
                            palette.primary.to_iced()
                        } else {
                            palette.text_muted.to_iced()
                        }
                    ),
                    text(self.language.tr_en("Notes", "Notlar")).size(Typography::BODY_SM)
                ]
                .spacing(Spacing::XXS)
                .align_y(Alignment::Center),
            )
            .padding([4, 10])
            .style(move |_, _| button::Style {
                background: Some(iced::Background::Color(
                    if self.mode == LauncherMode::Notes {
                        palette.surface_hover.to_iced()
                    } else {
                        iced::Color::TRANSPARENT
                    }
                )),
                text_color: palette.text_primary.to_iced(),
                border: iced::Border {
                    color: if self.mode == LauncherMode::Notes {
                        palette.primary.to_iced()
                    } else {
                        iced::Color::TRANSPARENT
                    },
                    width: 1.0,
                    radius: iced::border::Radius::from(Radius::SM),
                },
                shadow: iced::Shadow::default(),
            })
            .on_press(Message::SwitchMode(LauncherMode::Notes)),
            Space::new(Length::Fill, Length::Shrink),
            button(
                text(self.language.tr_en("☰ Start", "☰ Başlat"))
                    .size(Typography::CAPTION)
                    .color(palette.text_primary.to_iced()),
            )
            .padding([4, 10])
            .style(move |_, status| {
                let bg = match status {
                    button::Status::Hovered => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.12),
                    _ => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.06),
                };
                button::Style {
                    background: Some(iced::Background::Color(bg)),
                    border: iced::Border {
                        color: iced::Color::from_rgba(1.0, 1.0, 1.0, 0.18),
                        width: 1.0,
                        radius: iced::border::Radius::from(Radius::SM),
                    },
                    shadow: iced::Shadow::default(),
                    ..Default::default()
                }
            })
            .on_press(Message::SwitchLauncherStyle(LauncherStyle::StartMenu)),
            button(
                text(match self.config.style {
                    LauncherStyle::Spotlight => self.language.tr_en("Grid View", "Izgara Görünümü"),
                    LauncherStyle::Dashboard => {
                        self.language.tr_en("Spotlight View", "Spotlight Görünümü")
                    }
                    LauncherStyle::StartMenu => self.language.tr_en("Grid View", "Izgara Görünümü"),
                })
                .size(Typography::CAPTION)
                .color(palette.primary.to_iced())
            )
            .padding([4, 10])
            .style(move |_, _| button::Style {
                background: Some(iced::Background::Color(iced::Color::from_rgba(
                    0.85, 0.42, 0.26, 0.15
                ))),
                border: iced::Border {
                    color: palette.primary.to_iced(),
                    width: 1.0,
                    radius: iced::border::Radius::from(Radius::SM),
                },
                shadow: iced::Shadow::default(),
                ..Default::default()
            })
            .on_press(Message::ToggleLauncherStyle),
        ]
        .spacing(Spacing::XS)
        .align_y(Alignment::Center)
        .width(Length::Fill);

        // Search bar with Lucide icon
        let t = self.language.t();
        let placeholder = match self.mode {
            LauncherMode::Applications => {
                if self.config.placeholder == "Uygulama, komut veya panoda ara..."
                    || self.config.placeholder == "Search apps, commands, or clipboard..."
                {
                    self.language.tr_en(
                        "Search apps, commands, or clipboard...",
                        "Uygulama, komut veya panoda ara...",
                    )
                } else {
                    &self.config.placeholder
                }
            }
            LauncherMode::Projects => self.language.tr_en(
                "Search git repositories & dev projects (:p)...",
                "Git depoları ve geliştirici projelerinde ara (:p)...",
            ),
            LauncherMode::Clipboard => self.language.tr_en(
                "Search clipboard history (:clip)...",
                "Pano geçmişinde ara (:clip)...",
            ),
            LauncherMode::Emoji => self.language.tr_en(
                "Search emoji or Unicode symbols (:e)...",
                "Emoji veya özel simge ara (:e)...",
            ),
            LauncherMode::Notes => self.language.tr_en(
                "Type a note and press Enter, or search notes (:n)...",
                "Not yaz ve Enter'a bas, veya notlarda ara (:n)...",
            ),
            LauncherMode::CheatSheet => t.cheat_sheet_subtitle,
            LauncherMode::DesktopMenu => self
                .language
                .tr_en("Desktop actions...", "Masaüstü eylemleri..."),
        };

        let search_icon = match self.mode {
            LauncherMode::Applications => Icon::TERMINAL,
            LauncherMode::Projects => Icon::CODE,
            LauncherMode::Clipboard => Icon::SEARCH,
            LauncherMode::Emoji => Icon::SMILE,
            LauncherMode::Notes => Icon::CLIPBOARD,
            LauncherMode::CheatSheet => Icon::KEYBOARD,
            LauncherMode::DesktopMenu => Icon::APP_WINDOW,
        };

        let search_bar = container(
            row![
                text(search_icon)
                    .font(LUCIDE_FONT)
                    .size(Typography::TITLE_SM)
                    .color(palette.primary.to_iced()),
                text_input(placeholder, &self.search_query)
                    .size(Typography::TITLE_SM)
                    .on_input(Message::SearchInputChanged)
                    .width(Length::Fill)
                    .style(move |_, _| text_input::Style {
                        background: iced::Background::Color(iced::Color::TRANSPARENT),
                        border: iced::Border::default(),
                        icon: palette.text_muted.to_iced(),
                        placeholder: palette.text_muted.to_iced(),
                        value: palette.text_primary.to_iced(),
                        selection: palette.primary.to_iced(),
                    }),
            ]
            .spacing(Spacing::SM)
            .align_y(Alignment::Center),
        )
        .padding(Spacing::MD)
        .style(move |_| input_style(palette));

        // Category pills row when in Applications mode
        let category_pills: Element<'_, Self::Message> = if self.mode == LauncherMode::Applications
        {
            let cat_pill = |cat: AppCategory, label: &'static str| {
                let is_active = self.selected_category == cat;
                button(text(label).size(11.0).color(if is_active {
                    palette.primary.to_iced()
                } else {
                    palette.text_muted.to_iced()
                }))
                .padding([2.0, 8.0])
                .style(move |_, _| button::Style {
                    background: Some(iced::Background::Color(if is_active {
                        iced::Color::from_rgba(0.85, 0.42, 0.26, 0.18)
                    } else {
                        iced::Color::TRANSPARENT
                    })),
                    border: iced::Border {
                        color: if is_active {
                            palette.primary.to_iced()
                        } else {
                            iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08)
                        },
                        width: 1.0,
                        radius: iced::border::Radius::from(Radius::FULL),
                    },
                    ..Default::default()
                })
                .on_press(Message::SelectCategory(cat))
            };

            let quick_chip = |icon: char, label: &'static str, msg: Message| {
                button(
                    row![
                        text(icon)
                            .font(LUCIDE_FONT)
                            .size(11.0)
                            .color(palette.primary.to_iced()),
                        text(label).size(10.5).color(palette.text_primary.to_iced()),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding([2.0, 7.0])
                .style(move |_, status| {
                    let bg = match status {
                        button::Status::Hovered => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.12),
                        _ => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.04),
                    };
                    button::Style {
                        background: Some(iced::Background::Color(bg)),
                        border: iced::Border {
                            color: iced::Color::from_rgba(1.0, 1.0, 1.0, 0.10),
                            width: 1.0,
                            radius: iced::border::Radius::from(Radius::FULL),
                        },
                        ..Default::default()
                    }
                })
                .on_press(msg)
            };

            let quick_chips_row = row![
                quick_chip(
                    Icon::ZAP,
                    self.language.tr_en("Ask AI (?)", "AI Sor (?)"),
                    Message::SearchInputChanged("?".into())
                ),
                quick_chip(
                    Icon::CLIPBOARD,
                    self.language.tr_en("Clipboard", "Pano"),
                    Message::SwitchMode(LauncherMode::Clipboard)
                ),
                quick_chip(
                    Icon::CODE,
                    self.language.tr_en("Projects", "Projeler"),
                    Message::SwitchMode(LauncherMode::Projects)
                ),
                quick_chip(
                    Icon::SMILE,
                    self.language.tr_en("Emojis", "Emojiler"),
                    Message::SwitchMode(LauncherMode::Emoji)
                ),
            ]
            .spacing(6)
            .align_y(Alignment::Center);

            row![
                cat_pill(AppCategory::All, self.language.tr_en("All", "Tümü")),
                cat_pill(
                    AppCategory::Internet,
                    self.language.tr_en("Internet", "İnternet")
                ),
                cat_pill(AppCategory::Office, self.language.tr_en("Office", "Ofis")),
                cat_pill(AppCategory::Media, self.language.tr_en("Media", "Medya")),
                cat_pill(
                    AppCategory::Development,
                    self.language.tr_en("Dev", "Geliştirme")
                ),
                cat_pill(AppCategory::System, self.language.tr_en("System", "Sistem")),
                Space::new(Length::Fill, Length::Shrink),
                quick_chips_row,
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .into()
        } else {
            Space::new(Length::Shrink, Length::Shrink).into()
        };

        // Search results list
        let mut results_column = column![].spacing(Spacing::XXS).width(Length::Fill);

        match self.mode {
            LauncherMode::Applications => {
                let app_offset = if self.calc_result.is_some() { 1 } else { 0 };

                // 1. Math Evaluator result row if active
                if let Some((expr, calc_res)) = &self.calc_result {
                    let is_selected = self.selected_index == 0;
                    let (bg, border_color) = if is_selected {
                        (palette.surface_hover.to_iced(), palette.primary.to_iced())
                    } else {
                        (palette.surface.to_iced(), iced::Color::TRANSPARENT)
                    };

                    let calc_row = button(
                        row![
                            text(Icon::ACTIVITY)
                                .font(LUCIDE_FONT)
                                .size(18.0)
                                .color(palette.primary.to_iced()),
                            column![
                                text(format!("= {}", calc_res))
                                    .size(Typography::TITLE_SM)
                                    .color(palette.primary.to_iced()),
                                text(if self.language == Language::Tr {
                                    format!("Hesaplama: {}", expr)
                                } else {
                                    format!("Result: {}", expr)
                                })
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                            ]
                            .spacing(2.0)
                            .width(Length::Fill),
                            text(self.language.tr_en("Copy ↵", "Panoya Kopyala ↵"))
                                .size(Typography::CAPTION)
                                .color(if is_selected {
                                    palette.primary.to_iced()
                                } else {
                                    palette.text_muted.to_iced()
                                }),
                        ]
                        .spacing(Spacing::SM)
                        .align_y(Alignment::Center)
                        .width(Length::Fill),
                    )
                    .padding(Spacing::SM)
                    .width(Length::Fill)
                    .style(move |_, _| button::Style {
                        background: Some(iced::Background::Color(bg)),
                        text_color: palette.text_primary.to_iced(),
                        border: iced::Border {
                            color: border_color,
                            width: if is_selected { 1.0 } else { 0.0 },
                            radius: iced::border::Radius::from(Radius::SM),
                        },
                        shadow: iced::Shadow::default(),
                    })
                    .on_press(Message::CopyCalcResult(calc_res.clone()));

                    results_column = results_column.push(calc_row);
                }

                // 2. Applications
                if self.search_query.is_empty() && !self.filtered_entries.is_empty() {
                    let fav_label = row![
                        text(Icon::SPARKLES)
                            .font(LUCIDE_FONT)
                            .size(11.0)
                            .color(palette.primary.to_iced()),
                        text(self.language.tr_en("Favorites", "Sık Kullanılanlar"))
                            .size(11.0)
                            .color(palette.primary.to_iced())
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center);

                    let mut fav_row = row![].spacing(6).align_y(Alignment::Center);

                    for fav in self.filtered_entries.iter().take(3) {
                        let fav_clone = fav.clone();
                        let fav_icon: Element<'_, Self::Message> =
                            if let Some(ref ip) = fav.icon_path {
                                iced::widget::image(image::Handle::from_path(ip))
                                    .width(Length::Fixed(16.0))
                                    .height(Length::Fixed(16.0))
                                    .into()
                            } else {
                                text(app_icon_char(fav))
                                    .font(LUCIDE_FONT)
                                    .size(12.0)
                                    .color(palette.primary.to_iced())
                                    .into()
                            };
                        let fav_btn = button(
                            row![
                                fav_icon,
                                text(&fav.name)
                                    .size(11.0)
                                    .color(palette.text_primary.to_iced()),
                            ]
                            .spacing(5)
                            .align_y(Alignment::Center),
                        )
                        .padding([3, 8])
                        .style(move |_, _| button::Style {
                            background: Some(iced::Background::Color(iced::Color::from_rgba(
                                1.0, 1.0, 1.0, 0.06,
                            ))),
                            border: iced::Border {
                                radius: iced::border::Radius::from(6.0),
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                        .on_press(Message::LaunchSpecificApp(fav_clone));
                        fav_row = fav_row.push(fav_btn);
                    }
                    results_column = results_column
                        .push(container(column![fav_label, fav_row].spacing(5)).padding([4, 6]));
                }

                if self.search_query.starts_with('>') {
                    results_column = results_column.push(render_command_list(
                        &self.filtered_commands,
                        self.selected_index,
                        palette,
                        self.language,
                    ));
                } else if self.filtered_entries.is_empty()
                    && self.calc_result.is_none()
                    && self.filtered_files.is_empty()
                {
                    results_column = results_column.push(render_smart_empty_state(
                        &self.search_query,
                        palette,
                        self.language,
                    ));
                } else {
                    for (idx, entry) in self.filtered_entries.iter().enumerate() {
                        let is_selected = (idx + app_offset) == self.selected_index;
                        let entry_to_launch = entry.clone();

                        let (bg, border_color) = if is_selected {
                            (palette.surface_hover.to_iced(), palette.primary.to_iced())
                        } else {
                            (palette.surface.to_iced(), iced::Color::TRANSPARENT)
                        };

                        let active_strip = container(text(""))
                            .width(Length::Fixed(3.0))
                            .height(Length::Fixed(20.0))
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(if is_selected {
                                    palette.primary.to_iced()
                                } else {
                                    iced::Color::TRANSPARENT
                                })),
                                border: iced::Border {
                                    radius: iced::border::Radius::from(2.0),
                                    ..Default::default()
                                },
                                ..Default::default()
                            });

                        let item_icon = render_app_icon(entry, 22.0, palette.primary.to_iced());

                        let row_item = button(
                            row![
                                active_strip,
                                item_icon,
                                column![
                                    text(&entry.name)
                                        .size(Typography::BODY)
                                        .color(palette.text_primary.to_iced()),
                                    text(entry.generic_name.as_deref().unwrap_or(&entry.exec))
                                        .size(Typography::CAPTION)
                                        .color(palette.text_muted.to_iced()),
                                ]
                                .spacing(2.0),
                            ]
                            .spacing(Spacing::SM)
                            .align_y(Alignment::Center)
                            .width(Length::Fill),
                        )
                        .padding([6.0, 10.0])
                        .width(Length::Fill)
                        .style(move |_, _| button::Style {
                            background: Some(iced::Background::Color(bg)),
                            text_color: palette.text_primary.to_iced(),
                            border: iced::Border {
                                color: border_color,
                                width: if is_selected { 1.0 } else { 0.0 },
                                radius: iced::border::Radius::from(Radius::SM),
                            },
                            shadow: iced::Shadow::default(),
                        })
                        .on_press(Message::LaunchSpecificApp(entry_to_launch));

                        results_column = results_column.push(row_item);
                    }

                    // 3. Files & Folders section
                    if !self.filtered_files.is_empty() {
                        results_column = results_column.push(
                            container(
                                row![
                                    text(Icon::FOLDER)
                                        .font(LUCIDE_FONT)
                                        .size(12.0)
                                        .color(palette.primary.to_iced()),
                                    text(
                                        self.language
                                            .tr_en("Files & Folders", "Dosyalar ve Klasörler")
                                    )
                                    .size(Typography::CAPTION)
                                    .color(palette.primary.to_iced()),
                                ]
                                .spacing(6)
                                .align_y(Alignment::Center),
                            )
                            .padding([8, 6]),
                        );

                        let file_offset = app_offset + self.filtered_entries.len();
                        for (f_idx, file) in self.filtered_files.iter().enumerate() {
                            let is_selected = (file_offset + f_idx) == self.selected_index;
                            let file_to_open = file.clone();

                            let (bg, border_color) = if is_selected {
                                (palette.surface_hover.to_iced(), palette.primary.to_iced())
                            } else {
                                (palette.surface.to_iced(), iced::Color::TRANSPARENT)
                            };

                            let file_icon = if file.is_dir {
                                Icon::FOLDER
                            } else {
                                Icon::APP_WINDOW
                            };

                            let file_row = button(
                                row![
                                    text(file_icon)
                                        .font(LUCIDE_FONT)
                                        .size(Typography::BODY)
                                        .color(if is_selected {
                                            palette.primary.to_iced()
                                        } else {
                                            palette.text_muted.to_iced()
                                        }),
                                    column![
                                        text(&file.name)
                                            .size(Typography::BODY)
                                            .color(palette.text_primary.to_iced()),
                                        text(file.path.to_string_lossy().to_string())
                                            .size(Typography::CAPTION)
                                            .color(palette.text_muted.to_iced()),
                                    ]
                                    .spacing(2.0)
                                    .width(Length::Fill),
                                    text(self.language.tr_en("Open ↵", "Aç ↵"))
                                        .size(Typography::CAPTION)
                                        .color(if is_selected {
                                            palette.primary.to_iced()
                                        } else {
                                            palette.text_muted.to_iced()
                                        }),
                                ]
                                .spacing(Spacing::SM)
                                .align_y(Alignment::Center)
                                .width(Length::Fill),
                            )
                            .padding(Spacing::SM)
                            .width(Length::Fill)
                            .style(move |_, _| button::Style {
                                background: Some(iced::Background::Color(bg)),
                                text_color: palette.text_primary.to_iced(),
                                border: iced::Border {
                                    color: border_color,
                                    width: if is_selected { 1.0 } else { 0.0 },
                                    radius: iced::border::Radius::from(Radius::SM),
                                },
                                shadow: iced::Shadow::default(),
                            })
                            .on_press(Message::LaunchSpecificFile(file_to_open));

                            results_column = results_column.push(file_row);
                        }
                    }
                }
            }
            LauncherMode::Projects => {
                if self.filtered_projects.is_empty() {
                    results_column = results_column.push(
                        container(
                            column![
                                text(self.language.tr_en(
                                    "No developer projects found",
                                    "Geliştirici projesi bulunamadı",
                                ))
                                .size(Typography::BODY)
                                .color(palette.text_muted.to_iced()),
                                text(self.language.tr_en(
                                    "Create a project folder in ~/Projects, ~/code, or ~/src",
                                    "~/Projects, ~/code veya ~/src içinde klasör oluşturun",
                                ))
                                .size(Typography::CAPTION)
                                .color(palette.border.to_iced()),
                            ]
                            .spacing(Spacing::XXS)
                            .align_x(Alignment::Center),
                        )
                        .padding(Spacing::LG)
                        .center_x(Length::Fill),
                    );
                } else {
                    for (idx, proj) in self.filtered_projects.iter().enumerate() {
                        let is_selected = idx == self.selected_index;
                        let project_to_launch = proj.clone();

                        let (bg, border_color) = if is_selected {
                            (palette.surface_hover.to_iced(), palette.primary.to_iced())
                        } else {
                            (palette.surface.to_iced(), iced::Color::TRANSPARENT)
                        };

                        let proj_badge = container(
                            text(proj.project_type)
                                .size(10.0)
                                .color(palette.primary.to_iced()),
                        )
                        .padding([2, 6])
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(iced::Color::from_rgba(
                                palette.primary.r,
                                palette.primary.g,
                                palette.primary.b,
                                0.15,
                            ))),
                            border: iced::Border {
                                color: palette.primary.to_iced(),
                                width: 1.0,
                                radius: iced::border::Radius::from(Radius::SM),
                            },
                            ..Default::default()
                        });

                        let row_item = button(
                            row![
                                text(Icon::CODE)
                                    .font(LUCIDE_FONT)
                                    .size(Typography::BODY)
                                    .color(if is_selected {
                                        palette.primary.to_iced()
                                    } else {
                                        palette.text_muted.to_iced()
                                    }),
                                column![
                                    text(&proj.name)
                                        .size(Typography::BODY)
                                        .color(palette.text_primary.to_iced()),
                                    text(proj.path.to_string_lossy())
                                        .size(Typography::CAPTION)
                                        .color(palette.text_muted.to_iced()),
                                ]
                                .spacing(2.0)
                                .width(Length::Fill),
                                proj_badge,
                            ]
                            .spacing(Spacing::SM)
                            .align_y(Alignment::Center)
                            .width(Length::Fill),
                        )
                        .padding(Spacing::SM)
                        .width(Length::Fill)
                        .style(move |_, _| button::Style {
                            background: Some(iced::Background::Color(bg)),
                            text_color: palette.text_primary.to_iced(),
                            border: iced::Border {
                                color: border_color,
                                width: if is_selected { 1.0 } else { 0.0 },
                                radius: iced::border::Radius::from(Radius::SM),
                            },
                            shadow: iced::Shadow::default(),
                        })
                        .on_press(Message::LaunchSpecificProject(project_to_launch));

                        results_column = results_column.push(row_item);
                    }
                }
            }
            LauncherMode::Clipboard => {
                if !ClipboardManager::is_available() {
                    results_column = results_column.push(
                        container(
                            text(self.language.tr_en(
                                "cliphist or wl-clipboard not found in PATH.\nInstall these packages for clipboard history.",
                                "cliphist veya wl-clipboard PATH içinde bulunamadı.\nPano geçmişi için bu paketleri kurun.",
                            ))
                            .size(Typography::BODY)
                            .color(palette.warning.to_iced()),
                        )
                        .padding(Spacing::MD),
                    );
                } else if self.filtered_clipboard.is_empty() {
                    results_column = results_column.push(
                        container(
                            text(
                                self.language
                                    .tr_en("Clipboard history is empty", "Pano geçmişi boş"),
                            )
                            .size(Typography::BODY)
                            .color(palette.text_muted.to_iced()),
                        )
                        .padding(Spacing::MD),
                    );
                } else {
                    for (idx, entry) in self.filtered_clipboard.iter().enumerate() {
                        let is_selected = idx == self.selected_index;
                        let entry_to_copy = entry.clone();

                        let (bg, border_color) = if is_selected {
                            (palette.surface_hover.to_iced(), palette.primary.to_iced())
                        } else {
                            (palette.surface.to_iced(), iced::Color::TRANSPARENT)
                        };

                        let kind = classify_clipboard_text(&entry.preview, entry.is_image);
                        let (badge_label, badge_accent) = match kind {
                            ClipboardItemKind::Image => ("IMG", palette.primary.to_iced()),
                            ClipboardItemKind::ColorHex(_) => ("COLOR", palette.warning.to_iced()),
                            ClipboardItemKind::Json => ("JSON", palette.primary.to_iced()),
                            ClipboardItemKind::Url => ("URL", palette.primary.to_iced()),
                            ClipboardItemKind::CodeOrError => ("LOG", palette.warning.to_iced()),
                            ClipboardItemKind::Text => ("TEXT", palette.text_muted.to_iced()),
                        };

                        let pill_content: Element<'_, Self::Message> = match kind {
                            ClipboardItemKind::ColorHex([r, g, b]) => row![
                                container(text(""))
                                    .width(Length::Fixed(10.0))
                                    .height(Length::Fixed(10.0))
                                    .style(move |_| container::Style {
                                        background: Some(iced::Background::Color(
                                            iced::Color::from_rgb8(r, g, b)
                                        )),
                                        border: iced::Border {
                                            color: iced::Color::from_rgba(1.0, 1.0, 1.0, 0.45),
                                            width: 1.0,
                                            radius: iced::border::Radius::from(Radius::FULL),
                                        },
                                        ..Default::default()
                                    }),
                                text(badge_label)
                                    .size(10.0)
                                    .font(corten_theme::NOTO_SANS_SEMIBOLD)
                                    .color(badge_accent),
                            ]
                            .spacing(4)
                            .align_y(Alignment::Center)
                            .into(),
                            _ => text(badge_label)
                                .size(10.0)
                                .font(corten_theme::NOTO_SANS_SEMIBOLD)
                                .color(badge_accent)
                                .into(),
                        };

                        let type_badge: Element<'_, Self::Message> = container(pill_content)
                            .padding([3, 8])
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(iced::Color::from_rgba(
                                    badge_accent.r,
                                    badge_accent.g,
                                    badge_accent.b,
                                    if matches!(kind, ClipboardItemKind::Text) {
                                        0.08
                                    } else {
                                        0.14
                                    },
                                ))),
                                border: iced::Border {
                                    color: iced::Color::from_rgba(
                                        badge_accent.r,
                                        badge_accent.g,
                                        badge_accent.b,
                                        if matches!(kind, ClipboardItemKind::Text) {
                                            0.20
                                        } else {
                                            0.35
                                        },
                                    ),
                                    width: 1.0,
                                    radius: iced::border::Radius::from(Radius::FULL),
                                },
                                ..Default::default()
                            })
                            .into();

                        let row_item = button(
                            row![
                                text(Icon::CLIPBOARD)
                                    .font(LUCIDE_FONT)
                                    .size(Typography::BODY)
                                    .color(if is_selected {
                                        palette.primary.to_iced()
                                    } else {
                                        palette.text_muted.to_iced()
                                    }),
                                text(&entry.preview)
                                    .size(Typography::BODY)
                                    .color(palette.text_primary.to_iced())
                                    .width(Length::Fill),
                                type_badge,
                            ]
                            .spacing(Spacing::SM)
                            .align_y(Alignment::Center)
                            .width(Length::Fill),
                        )
                        .padding(Spacing::SM)
                        .width(Length::Fill)
                        .style(move |_, _| button::Style {
                            background: Some(iced::Background::Color(bg)),
                            text_color: palette.text_primary.to_iced(),
                            border: iced::Border {
                                color: border_color,
                                width: if is_selected { 1.0 } else { 0.0 },
                                radius: iced::border::Radius::from(Radius::SM),
                            },
                            shadow: iced::Shadow::default(),
                        })
                        .on_press(Message::CopySpecificClipboard(entry_to_copy));

                        results_column = results_column.push(row_item);
                    }
                }
            }
            LauncherMode::Emoji => {
                if self.filtered_emojis.is_empty() {
                    results_column = results_column.push(
                        container(
                            text(
                                self.language
                                    .tr_en("No matching emojis found", "Eşleşen emoji bulunamadı"),
                            )
                            .size(Typography::BODY)
                            .color(palette.text_muted.to_iced()),
                        )
                        .padding(Spacing::MD),
                    );
                } else {
                    for (idx, item) in self.filtered_emojis.iter().enumerate() {
                        let is_selected = idx == self.selected_index;
                        let emoji_str = item.emoji.to_string();

                        let (bg, border_color) = if is_selected {
                            (palette.surface_hover.to_iced(), palette.primary.to_iced())
                        } else {
                            (palette.surface.to_iced(), iced::Color::TRANSPARENT)
                        };

                        let row_item = button(
                            row![
                                text(item.emoji).size(26.0),
                                column![
                                    text(item.name_for(self.language))
                                        .size(Typography::BODY)
                                        .color(palette.text_primary.to_iced()),
                                    text(format!(
                                        "{} • {}",
                                        item.category_for(self.language),
                                        item.keywords
                                    ))
                                    .size(Typography::CAPTION)
                                    .color(palette.text_muted.to_iced()),
                                ]
                                .spacing(2)
                                .width(Length::Fill),
                                text(self.language.tr_en("Copy ↵", "Kopyala ↵"))
                                    .size(Typography::CAPTION)
                                    .color(if is_selected {
                                        palette.primary.to_iced()
                                    } else {
                                        palette.text_muted.to_iced()
                                    }),
                            ]
                            .spacing(Spacing::MD)
                            .align_y(Alignment::Center),
                        )
                        .padding([8, 12])
                        .width(Length::Fill)
                        .style(move |_, _| button::Style {
                            background: Some(iced::Background::Color(bg)),
                            text_color: palette.text_primary.to_iced(),
                            border: iced::Border {
                                color: border_color,
                                width: 1.0,
                                radius: iced::border::Radius::from(Radius::SM),
                            },
                            shadow: iced::Shadow::default(),
                        })
                        .on_press(Message::SelectEmoji(emoji_str));

                        results_column = results_column.push(row_item);
                    }
                }
            }
            LauncherMode::Notes => {
                let trimmed = self.search_query.trim();
                let has_new_item = !trimmed.is_empty();

                if has_new_item {
                    let is_selected = self.selected_index == 0;
                    let (bg, border_color) = if is_selected {
                        (palette.surface_hover.to_iced(), palette.primary.to_iced())
                    } else {
                        (palette.surface.to_iced(), iced::Color::TRANSPARENT)
                    };
                    let add_item = button(
                        row![
                            text(Icon::CHECK)
                                .font(LUCIDE_FONT)
                                .size(18.0)
                                .color(palette.primary.to_iced()),
                            column![
                                text(if self.language == Language::Tr {
                                    format!("Yeni Not Kaydet: \"{}\"", trimmed)
                                } else {
                                    format!("Save New Note: \"{}\"", trimmed)
                                })
                                .size(Typography::BODY)
                                .color(palette.primary.to_iced()),
                                text(self.language.tr_en(
                                    "Press Enter to add this note to your list",
                                    "Enter'a basarak notu listeye ekleyin",
                                ))
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                            ]
                            .spacing(2)
                            .width(Length::Fill),
                            text(self.language.tr_en("Save ↵", "Kaydet ↵"))
                                .size(Typography::CAPTION)
                                .color(palette.primary.to_iced()),
                        ]
                        .spacing(Spacing::MD)
                        .align_y(Alignment::Center),
                    )
                    .padding([8, 12])
                    .width(Length::Fill)
                    .style(move |_, _| button::Style {
                        background: Some(iced::Background::Color(bg)),
                        text_color: palette.text_primary.to_iced(),
                        border: iced::Border {
                            color: border_color,
                            width: 1.0,
                            radius: iced::border::Radius::from(Radius::SM),
                        },
                        shadow: iced::Shadow::default(),
                    })
                    .on_press(Message::ExecuteSelected);
                    results_column = results_column.push(add_item);
                }

                if self.filtered_notes.is_empty() && !has_new_item {
                    results_column = results_column.push(
                        container(
                            text(self.language.tr_en(
                                "No saved notes yet. Type something and press Enter!",
                                "Henüz kayıtlı notunuz yok. Bir şeyler yazıp Enter'a basın!",
                            ))
                            .size(Typography::BODY)
                            .color(palette.text_muted.to_iced()),
                        )
                        .padding(Spacing::MD),
                    );
                } else {
                    for (idx, note_line) in self.filtered_notes.iter().enumerate() {
                        let actual_idx = if has_new_item { idx + 1 } else { idx };
                        let is_selected = actual_idx == self.selected_index;
                        let (bg, border_color) = if is_selected {
                            (palette.surface_hover.to_iced(), palette.primary.to_iced())
                        } else {
                            (palette.surface.to_iced(), iced::Color::TRANSPARENT)
                        };

                        let clean_line = note_line.trim_start_matches("- ");

                        let row_item = button(
                            row![
                                text(Icon::CLIPBOARD).font(LUCIDE_FONT).size(16.0).color(
                                    if is_selected {
                                        palette.primary.to_iced()
                                    } else {
                                        palette.text_muted.to_iced()
                                    }
                                ),
                                column![
                                    text(clean_line)
                                        .size(Typography::BODY)
                                        .color(palette.text_primary.to_iced()),
                                ]
                                .spacing(2)
                                .width(Length::Fill),
                                text(self.language.tr_en("Copy ↵", "Kopyala ↵"))
                                    .size(Typography::CAPTION)
                                    .color(if is_selected {
                                        palette.primary.to_iced()
                                    } else {
                                        palette.text_muted.to_iced()
                                    }),
                            ]
                            .spacing(Spacing::MD)
                            .align_y(Alignment::Center),
                        )
                        .padding([8, 12])
                        .width(Length::Fill)
                        .style(move |_, _| button::Style {
                            background: Some(iced::Background::Color(bg)),
                            text_color: palette.text_primary.to_iced(),
                            border: iced::Border {
                                color: border_color,
                                width: 1.0,
                                radius: iced::border::Radius::from(Radius::SM),
                            },
                            shadow: iced::Shadow::default(),
                        })
                        .on_press(Message::ExecuteSelected);

                        results_column = results_column.push(row_item);
                    }
                }
            }
            LauncherMode::CheatSheet => {
                let shortcuts = self.filtered_shortcuts();
                if shortcuts.is_empty() {
                    results_column = results_column.push(
                        container(
                            text(self.language.tr_en(
                                "No matching keyboard shortcuts found",
                                "Eşleşen klavye kısayolu bulunamadı",
                            ))
                            .size(Typography::BODY)
                            .color(palette.text_muted.to_iced()),
                        )
                        .padding(Spacing::LG)
                        .center_x(Length::Fill),
                    );
                } else {
                    for (idx, sc) in shortcuts.iter().enumerate() {
                        let is_selected = idx == self.selected_index;
                        let (bg, border_color) = if is_selected {
                            (palette.surface_hover.to_iced(), palette.primary.to_iced())
                        } else {
                            (palette.surface.to_iced(), iced::Color::TRANSPARENT)
                        };

                        // Key cap badges
                        let chords_row = row(sc.chords.split('+').map(|part| {
                            container(
                                text(part.trim())
                                    .size(11.0)
                                    .color(palette.primary.to_iced()),
                            )
                            .padding([2, 6])
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(iced::Color::from_rgba(
                                    1.0, 1.0, 1.0, 0.08,
                                ))),
                                border: iced::Border {
                                    color: iced::Color::from_rgba(
                                        palette.primary.r,
                                        palette.primary.g,
                                        palette.primary.b,
                                        0.3,
                                    ),
                                    width: 1.0,
                                    radius: iced::border::Radius::from(4.0),
                                },
                                ..Default::default()
                            })
                            .into()
                        }))
                        .spacing(3)
                        .align_y(Alignment::Center);

                        let row_item = button(
                            row![
                                container(text(sc.icon_char).font(LUCIDE_FONT).size(16.0).color(
                                    if is_selected {
                                        palette.primary.to_iced()
                                    } else {
                                        palette.text_muted.to_iced()
                                    }
                                ))
                                .padding([4, 6]),
                                chords_row,
                                column![
                                    text(sc.title)
                                        .size(Typography::BODY)
                                        .color(palette.text_primary.to_iced()),
                                    text(sc.desc)
                                        .size(Typography::CAPTION)
                                        .color(palette.text_muted.to_iced()),
                                ]
                                .spacing(2)
                                .width(Length::Fill),
                                container(
                                    text(sc.category)
                                        .size(10.0)
                                        .color(palette.text_disabled.to_iced())
                                )
                                .padding([2, 6])
                                .style(|_| container::Style {
                                    background: Some(iced::Background::Color(
                                        iced::Color::from_rgba(1.0, 1.0, 1.0, 0.04)
                                    )),
                                    border: iced::Border {
                                        radius: iced::border::Radius::from(4.0),
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                }),
                            ]
                            .spacing(Spacing::SM)
                            .align_y(Alignment::Center),
                        )
                        .padding([6, 10])
                        .width(Length::Fill)
                        .style(move |_, _| button::Style {
                            background: Some(iced::Background::Color(bg)),
                            text_color: palette.text_primary.to_iced(),
                            border: iced::Border {
                                color: border_color,
                                width: 1.0,
                                radius: iced::border::Radius::from(Radius::SM),
                            },
                            shadow: iced::Shadow::default(),
                        })
                        .on_press(Message::ExecuteSelected);

                        results_column = results_column.push(row_item);
                    }
                }
            }
            LauncherMode::DesktopMenu => {
                let items = self.desktop_menu_items();
                for (i, item) in items.into_iter().enumerate() {
                    let is_selected = self.selected_index == i;
                    let (bg, border_color) = if is_selected {
                        (palette.surface_hover.to_iced(), palette.primary.to_iced())
                    } else {
                        (palette.surface.to_iced(), iced::Color::TRANSPARENT)
                    };

                    let keycap = container(
                        text(item.shortcut)
                            .size(11.0)
                            .font(iced::Font::MONOSPACE)
                            .color(palette.text_muted.to_iced()),
                    )
                    .padding([2, 6])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(palette.background.to_iced())),
                        border: iced::Border {
                            color: palette.border.to_iced(),
                            width: 1.0,
                            radius: iced::border::Radius::from(Radius::SM),
                        },
                        ..Default::default()
                    });

                    let row_item = button(
                        row![
                            text(item.icon_char).font(LUCIDE_FONT).size(16.0).color(
                                if is_selected {
                                    palette.primary.to_iced()
                                } else {
                                    palette.text_muted.to_iced()
                                }
                            ),
                            Space::new(Length::Fixed(6.0), Length::Shrink),
                            text(item.title)
                                .size(Typography::BODY)
                                .color(palette.text_primary.to_iced())
                                .width(Length::Fill),
                            keycap,
                        ]
                        .spacing(Spacing::XS)
                        .align_y(Alignment::Center)
                        .padding([8, 12]),
                    )
                    .width(Length::Fill)
                    .style(move |_, _| button::Style {
                        background: Some(iced::Background::Color(bg)),
                        text_color: palette.text_primary.to_iced(),
                        border: iced::Border {
                            color: border_color,
                            width: 1.0,
                            radius: iced::border::Radius::from(Radius::SM),
                        },
                        shadow: iced::Shadow::default(),
                    })
                    .on_press(Message::SelectDesktopAction(item.action));

                    results_column = results_column.push(row_item);
                }
            }
        }

        // Status or helper footer with user profile and quick actions
        let username = std::env::var("USER").unwrap_or_else(|_| "corten".to_string());
        let user_pill = row![
            text(Icon::USER)
                .font(LUCIDE_FONT)
                .size(Typography::CAPTION)
                .color(palette.primary.to_iced()),
            text(username)
                .size(Typography::CAPTION)
                .color(palette.text_primary.to_iced()),
        ]
        .spacing(Spacing::XXS)
        .align_y(Alignment::Center);

        let quick_btn = |icon: char, label: &'static str, msg: Message| {
            button(
                row![
                    text(icon)
                        .font(LUCIDE_FONT)
                        .size(11.0)
                        .color(palette.primary.to_iced()),
                    text(label)
                        .size(Typography::CAPTION)
                        .color(palette.text_muted.to_iced()),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .padding([2.0, 6.0])
            .style(move |_, _| button::Style {
                background: Some(iced::Background::Color(palette.surface_hover.to_iced())),
                border: iced::Border {
                    color: palette.border.to_iced(),
                    width: 1.0,
                    radius: iced::border::Radius::from(Radius::SM),
                },
                shadow: iced::Shadow::default(),
                ..Default::default()
            })
            .on_press(msg)
        };

        let quick_actions = row![
            quick_btn(
                Icon::SETTINGS,
                self.language.tr_en("Settings", "Ayarlar"),
                Message::OpenSettings
            ),
            quick_btn(
                Icon::LOCK,
                self.language.tr_en("Lock", "Kilitle"),
                Message::LockScreen
            ),
            quick_btn(
                Icon::POWER,
                self.language.tr_en("Power", "Güç"),
                Message::PowerOff
            ),
        ]
        .spacing(Spacing::XS)
        .align_y(Alignment::Center);

        let key_badge = |key: &'static str, desc: &'static str| {
            row![
                container(text(key).size(10.0).color(palette.primary.to_iced()),)
                    .padding([2, 5])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(
                            1.0, 1.0, 1.0, 0.08
                        ))),
                        border: iced::Border {
                            color: iced::Color::from_rgba(
                                palette.primary.r,
                                palette.primary.g,
                                palette.primary.b,
                                0.4
                            ),
                            width: 1.0,
                            radius: iced::border::Radius::from(4.0),
                        },
                        ..Default::default()
                    }),
                text(desc).size(10.0).color(palette.text_muted.to_iced()),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
        };

        let footer_shortcuts = if let Some(msg) = &self.status_message {
            row![
                text(msg)
                    .size(Typography::CAPTION)
                    .color(palette.primary.to_iced())
            ]
            .align_y(Alignment::Center)
        } else {
            row![
                key_badge("Tab", self.language.tr_en("Mode", "Mod")),
                key_badge("?", "AI"),
                key_badge(":clip", self.language.tr_en("Clip", "Pano")),
                key_badge(":e", "Emoji"),
                key_badge("Esc", self.language.tr_en("Close", "Kapat")),
            ]
            .spacing(Spacing::XS)
            .align_y(Alignment::Center)
        };

        let footer = row![
            user_pill,
            footer_shortcuts,
            Space::new(Length::Fill, Length::Shrink),
            quick_actions,
        ]
        .spacing(Spacing::MD)
        .align_y(Alignment::Center)
        .width(Length::Fill);

        // Wrap results in an ultra-minimalist scrollable container with custom thin scrollbar
        let results_scrollable = scrollable(results_column)
            .id(scrollable::Id::new(SCROLLABLE_ID))
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new()
                    .width(4.0)
                    .scroller_width(4.0)
                    .margin(2.0),
            ))
            .style(move |_, _| scrollable::Style {
                container: container::Style::default(),
                vertical_rail: scrollable::Rail {
                    background: None,
                    border: iced::Border::default(),
                    scroller: scrollable::Scroller {
                        color: palette.border.to_iced(),
                        border: iced::Border {
                            radius: iced::border::Radius::from(Radius::FULL),
                            ..Default::default()
                        },
                    },
                },
                horizontal_rail: scrollable::Rail {
                    background: None,
                    border: iced::Border::default(),
                    scroller: scrollable::Scroller {
                        color: iced::Color::TRANSPARENT,
                        border: iced::Border::default(),
                    },
                },
                gap: None,
            })
            .height(if self.mode == LauncherMode::DesktopMenu {
                Length::Shrink
            } else {
                Length::Fixed(320.0)
            })
            .width(if self.mode == LauncherMode::DesktopMenu {
                Length::Fill
            } else {
                Length::FillPortion(12)
            });

        // Right-hand Preview Pane (Raycast / macOS Spotlight style)
        let preview_pane: Element<'_, Self::Message> = match self.mode {
            LauncherMode::Applications => {
                if self.search_query.starts_with('>')
                    && let Some(cmd) = self.filtered_commands.get(self.selected_index)
                {
                    let cmd_exec = cmd.command.to_string();
                    let cmd_display =
                        if let Some(action) = cmd.command.strip_prefix("corten-builtin:") {
                            format!("corten-config :: {}", action)
                        } else {
                            cmd.command.to_string()
                        };
                    return container(
                        column![
                            Space::new(Length::Fill, Length::Fixed(12.0)),
                            container(
                                text(cmd.icon_char)
                                    .font(LUCIDE_FONT)
                                    .size(34.0)
                                    .color(palette.primary.to_iced()),
                            )
                            .width(Length::Fixed(64.0))
                            .height(Length::Fixed(64.0))
                            .center_x(Length::Fill)
                            .center_y(Length::Fill)
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(
                                    palette.surface_hover.to_iced()
                                )),
                                border: iced::Border {
                                    color: palette.border.to_iced(),
                                    width: 1.0,
                                    radius: iced::border::Radius::from(Radius::MD),
                                },
                                ..Default::default()
                            }),
                            Space::new(Length::Fill, Length::Fixed(8.0)),
                            container(
                                text(cmd.category_for(self.language))
                                    .size(10.0)
                                    .font(corten_theme::NOTO_SANS_SEMIBOLD)
                                    .color(palette.primary.to_iced()),
                            )
                            .padding([3, 10])
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(iced::Color::from_rgba(
                                    palette.primary.r,
                                    palette.primary.g,
                                    palette.primary.b,
                                    0.14,
                                ))),
                                border: iced::Border {
                                    color: iced::Color::from_rgba(
                                        palette.primary.r,
                                        palette.primary.g,
                                        palette.primary.b,
                                        0.32,
                                    ),
                                    width: 1.0,
                                    radius: iced::border::Radius::from(Radius::FULL),
                                },
                                ..Default::default()
                            }),
                            text(format!("> {}", cmd.name))
                                .size(Typography::TITLE_SM)
                                .font(corten_theme::NOTO_SANS_BOLD)
                                .color(palette.text_primary.to_iced()),
                            text(cmd.description_for(self.language))
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                            Space::new(Length::Fill, Length::Fixed(10.0)),
                            container(
                                text(cmd_display)
                                    .size(11.0)
                                    .font(iced::Font::MONOSPACE)
                                    .color(palette.primary.to_iced()),
                            )
                            .padding([8, 10])
                            .width(Length::Fill)
                            .center_x(Length::Fill)
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(
                                    palette.stage().to_iced()
                                )),
                                border: iced::Border {
                                    color: palette.border.to_iced(),
                                    width: 1.0,
                                    radius: iced::border::Radius::from(Radius::SM),
                                },
                                ..Default::default()
                            }),
                            Space::new(Length::Fill, Length::Fill),
                            button(
                                row![
                                    text(Icon::TERMINAL).font(LUCIDE_FONT).size(12.0),
                                    text(self.language.tr_en("Run Command ↵", "Komutu Çalıştır ↵"))
                                        .size(12.0)
                                        .font(corten_theme::NOTO_SANS_SEMIBOLD),
                                ]
                                .spacing(6)
                                .align_y(Alignment::Center),
                            )
                            .width(Length::Fill)
                            .padding([8, 14])
                            .style(move |_, _| button::Style {
                                background: Some(iced::Background::Color(
                                    palette.primary.to_iced()
                                )),
                                text_color: palette.on_primary().to_iced(),
                                border: iced::Border {
                                    radius: iced::border::Radius::from(Radius::SM),
                                    ..Default::default()
                                },
                                ..Default::default()
                            })
                            .on_press(Message::LaunchCommand(cmd_exec)),
                        ]
                        .spacing(Spacing::XS)
                        .align_x(Alignment::Center)
                        .width(Length::Fill),
                    )
                    .padding(Spacing::MD)
                    .width(Length::FillPortion(9))
                    .height(Length::Fixed(320.0))
                    .into();
                }

                let app_offset = if self.calc_result.is_some() { 1 } else { 0 };

                if let Some((expr, res)) = &self.calc_result
                    && self.selected_index == 0
                {
                    return container(
                        column![
                            Space::new(Length::Fill, Length::Fixed(16.0)),
                            text(Icon::ACTIVITY)
                                .font(LUCIDE_FONT)
                                .size(48.0)
                                .color(palette.primary.to_iced()),
                            Space::new(Length::Fill, Length::Fixed(8.0)),
                            text(format!("= {}", res))
                                .size(Typography::TITLE)
                                .color(palette.primary.to_iced()),
                            text(if self.language == Language::Tr {
                                format!("İfade: {}", expr)
                            } else {
                                format!("Expression: {}", expr)
                            })
                            .size(Typography::BODY)
                            .color(palette.text_muted.to_iced()),
                            Space::new(Length::Fill, Length::Fixed(16.0)),
                            text(self.language.tr_en(
                                "↵ Enter: Copy result to clipboard",
                                "↵ Enter: Sonucu panoya kopyala",
                            ))
                            .size(Typography::CAPTION)
                            .color(palette.primary.to_iced()),
                        ]
                        .spacing(Spacing::XS)
                        .align_x(Alignment::Center)
                        .width(Length::Fill),
                    )
                    .padding(Spacing::MD)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .width(Length::FillPortion(9))
                    .height(Length::Fixed(320.0))
                    .into();
                }

                let app_idx = self.selected_index.saturating_sub(app_offset);
                if let Some(entry) = self.filtered_entries.get(app_idx) {
                    let icon_view: Element<'_, Self::Message> =
                        if let Some(ref icon_path) = entry.icon_path {
                            iced::widget::image(image::Handle::from_path(icon_path))
                                .width(Length::Fixed(56.0))
                                .height(Length::Fixed(56.0))
                                .into()
                        } else {
                            let icon_glyph = app_icon_char(entry);
                            text(icon_glyph)
                                .font(LUCIDE_FONT)
                                .size(36.0)
                                .color(palette.primary.to_iced())
                                .into()
                        };

                    let icon_box = container(icon_view)
                        .width(Length::Fixed(72.0))
                        .height(Length::Fixed(72.0))
                        .center_x(Length::Fill)
                        .center_y(Length::Fill)
                        .padding(Spacing::SM)
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(palette.surface.to_iced())),
                            border: iced::Border {
                                color: palette.border.to_iced(),
                                width: 1.0,
                                radius: iced::border::Radius::from(Radius::MD),
                            },
                            shadow: iced::Shadow::default(),
                            ..Default::default()
                        });

                    let mut details = column![
                        icon_box,
                        text(&entry.name)
                            .size(Typography::TITLE)
                            .color(palette.text_primary.to_iced()),
                    ]
                    .spacing(Spacing::XS)
                    .align_x(Alignment::Center);

                    if let Some(generic) = &entry.generic_name {
                        details = details.push(
                            text(generic)
                                .size(Typography::BODY)
                                .color(palette.text_muted.to_iced()),
                        );
                    }

                    if let Some(comment) = &entry.comment {
                        details = details.push(
                            text(comment)
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                        );
                    }

                    // Metadata block
                    let metadata_col = column![
                        row![
                            text(self.language.tr_en("Exec:", "Çalıştır:"))
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                            text(&entry.exec)
                                .size(Typography::CAPTION)
                                .color(palette.text_primary.to_iced()),
                        ]
                        .spacing(Spacing::XS),
                        row![
                            text(self.language.tr_en("ID:", "Kimlik:"))
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                            text(&entry.id)
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                        ]
                        .spacing(Spacing::XS),
                        row![
                            text("Terminal:")
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                            text(if entry.terminal { "Yes" } else { "No" })
                                .size(Typography::CAPTION)
                                .color(if entry.terminal {
                                    palette.warning.to_iced()
                                } else {
                                    palette.text_muted.to_iced()
                                }),
                        ]
                        .spacing(Spacing::XS),
                    ]
                    .spacing(Spacing::XXS);

                    let meta_container = container(metadata_col)
                        .padding(Spacing::SM)
                        .width(Length::Fill)
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(
                                palette.surface_hover.to_iced(),
                            )),
                            border: iced::Border {
                                color: palette.border.to_iced(),
                                width: 1.0,
                                radius: iced::border::Radius::from(Radius::SM),
                            },
                            shadow: iced::Shadow::default(),
                            ..Default::default()
                        });

                    let entry_for_btn = entry.clone();
                    let launch_btn = button(
                        row![
                            text(Icon::APP_WINDOW).font(LUCIDE_FONT).size(12.0),
                            text(
                                self.language
                                    .tr_en("Launch Application", "Uygulamayı Başlat")
                            )
                            .size(12.0),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding([6, 14])
                    .style(move |_, _| button::Style {
                        background: Some(iced::Background::Color(palette.primary.to_iced())),
                        text_color: palette.on_primary().to_iced(),
                        border: iced::Border {
                            radius: iced::border::Radius::from(Radius::SM),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .on_press(Message::LaunchSpecificApp(entry_for_btn));

                    container(
                        column![details, meta_container, launch_btn]
                            .spacing(Spacing::SM)
                            .align_x(Alignment::Center)
                            .width(Length::Fill),
                    )
                    .padding(Spacing::SM)
                    .width(Length::FillPortion(9))
                    .height(Length::Fixed(320.0))
                    .into()
                } else {
                    let file_idx = app_idx.saturating_sub(self.filtered_entries.len());
                    if let Some(file) = self.filtered_files.get(file_idx) {
                        let ext = file
                            .path
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("")
                            .to_lowercase();
                        let is_img = matches!(
                            ext.as_str(),
                            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif"
                        );
                        let is_text = matches!(
                            ext.as_str(),
                            "rs" | "toml"
                                | "md"
                                | "json"
                                | "py"
                                | "sh"
                                | "txt"
                                | "yaml"
                                | "yml"
                                | "css"
                                | "html"
                                | "js"
                                | "ts"
                                | "conf"
                        );
                        let file_size_bytes =
                            std::fs::metadata(&file.path).map(|m| m.len()).unwrap_or(0);
                        let size_str = if file.is_dir {
                            self.language.tr_en("Folder", "Klasör").to_string()
                        } else if file_size_bytes >= 1024 * 1024 {
                            format!("{:.1} MB", file_size_bytes as f64 / (1024.0 * 1024.0))
                        } else if file_size_bytes >= 1024 {
                            format!("{:.1} KB", file_size_bytes as f64 / 1024.0)
                        } else {
                            format!("{} B", file_size_bytes)
                        };

                        let quick_look_stage: Element<'_, Message> = if is_img
                            && file_size_bytes > 0
                            && file_size_bytes < 12 * 1024 * 1024
                        {
                            container(
                                iced::widget::image(iced::widget::image::Handle::from_path(
                                    &file.path,
                                ))
                                .width(Length::Fixed(180.0))
                                .height(Length::Fixed(110.0))
                                .content_fit(iced::ContentFit::Contain),
                            )
                            .padding(6)
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(iced::Color::from_rgba(
                                    0.04, 0.05, 0.07, 0.90,
                                ))),
                                border: iced::Border {
                                    color: palette.border.to_iced(),
                                    width: 1.0,
                                    radius: iced::border::Radius::from(Radius::MD),
                                },
                                ..Default::default()
                            })
                            .into()
                        } else if is_text && file_size_bytes > 0 && file_size_bytes < 512 * 1024 {
                            let snippet = std::fs::read_to_string(&file.path)
                                .unwrap_or_default()
                                .lines()
                                .take(8)
                                .enumerate()
                                .map(|(i, l)| {
                                    let trimmed: String = l.chars().take(36).collect();
                                    format!("{:>2} │ {}", i + 1, trimmed)
                                })
                                .collect::<Vec<_>>()
                                .join("\n");
                            container(
                                text(snippet)
                                    .font(iced::Font::MONOSPACE)
                                    .size(10.5)
                                    .color(palette.text_primary.to_iced()),
                            )
                            .width(Length::Fill)
                            .height(Length::Fixed(115.0))
                            .padding(8)
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(iced::Color::from_rgba(
                                    0.05, 0.06, 0.08, 0.94,
                                ))),
                                border: iced::Border {
                                    color: palette.border.to_iced(),
                                    width: 1.0,
                                    radius: iced::border::Radius::from(Radius::SM),
                                },
                                ..Default::default()
                            })
                            .into()
                        } else {
                            let icon_glyph = if file.is_dir {
                                Icon::FOLDER
                            } else {
                                Icon::APP_WINDOW
                            };
                            container(
                                text(icon_glyph)
                                    .font(LUCIDE_FONT)
                                    .size(34.0)
                                    .color(palette.primary.to_iced()),
                            )
                            .padding(Spacing::MD)
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(
                                    palette.surface.to_iced(),
                                )),
                                border: iced::Border {
                                    color: palette.border.to_iced(),
                                    width: 1.0,
                                    radius: iced::border::Radius::from(Radius::MD),
                                },
                                ..Default::default()
                            })
                            .into()
                        };

                        let details = column![
                            quick_look_stage,
                            text(&file.name)
                                .size(Typography::BODY)
                                .color(palette.text_primary.to_iced()),
                            text(format!(
                                "{} • {}",
                                if file.is_dir {
                                    self.language.tr_en("Folder", "Klasör")
                                } else {
                                    self.language.tr_en("File", "Dosya")
                                },
                                size_str
                            ))
                            .size(Typography::CAPTION)
                            .color(palette.text_muted.to_iced()),
                        ]
                        .spacing(Spacing::XS)
                        .align_x(Alignment::Center);

                        let metadata_col = column![
                            row![
                                text(self.language.tr_en("Path:", "Yol:"))
                                    .size(Typography::CAPTION)
                                    .color(palette.text_muted.to_iced()),
                                text(file.path.to_string_lossy().to_string())
                                    .size(Typography::CAPTION)
                                    .color(palette.text_primary.to_iced()),
                            ]
                            .spacing(Spacing::XS),
                        ]
                        .spacing(Spacing::XXS);

                        let meta_container = container(metadata_col)
                            .padding(Spacing::XS)
                            .width(Length::Fill)
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(
                                    palette.surface_hover.to_iced(),
                                )),
                                border: iced::Border {
                                    color: palette.border.to_iced(),
                                    width: 1.0,
                                    radius: iced::border::Radius::from(Radius::SM),
                                },
                                ..Default::default()
                            });

                        let open_file_btn = button(
                            row![
                                text(Icon::FOLDER).font(LUCIDE_FONT).size(12.0),
                                text(self.language.tr_en("Quick Open ↵", "Hızlı Aç ↵")).size(12.0),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center),
                        )
                        .padding([6, 14])
                        .style(move |_, _| button::Style {
                            background: Some(iced::Background::Color(palette.primary.to_iced())),
                            text_color: palette.on_primary().to_iced(),
                            border: iced::Border {
                                radius: iced::border::Radius::from(Radius::SM),
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                        .on_press(Message::LaunchSpecificFile(file.clone()));

                        container(
                            column![details, meta_container, open_file_btn]
                                .spacing(Spacing::SM)
                                .align_x(Alignment::Center)
                                .width(Length::Fill),
                        )
                        .padding(Spacing::SM)
                        .width(Length::FillPortion(9))
                        .height(Length::Fixed(320.0))
                        .into()
                    } else {
                        container(
                            text(self.language.tr_en("No item selected", "Öğe seçilmedi"))
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                        )
                        .center_x(Length::Fill)
                        .center_y(Length::Fill)
                        .width(Length::FillPortion(9))
                        .height(Length::Fixed(320.0))
                        .into()
                    }
                }
            }
            LauncherMode::Projects => {
                if let Some(proj) = self.filtered_projects.get(self.selected_index) {
                    let icon_box = container(
                        text(Icon::CODE)
                            .font(LUCIDE_FONT)
                            .size(36.0)
                            .color(palette.primary.to_iced()),
                    )
                    .padding(Spacing::MD)
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(palette.surface.to_iced())),
                        border: iced::Border {
                            color: palette.border.to_iced(),
                            width: 1.0,
                            radius: iced::border::Radius::from(Radius::MD),
                        },
                        shadow: iced::Shadow::default(),
                        ..Default::default()
                    });

                    let details = column![
                        icon_box,
                        text(&proj.name)
                            .size(Typography::TITLE)
                            .color(palette.text_primary.to_iced()),
                        text(format!("{} Project", proj.project_type))
                            .size(Typography::BODY)
                            .color(palette.primary.to_iced()),
                    ]
                    .spacing(Spacing::XS)
                    .align_x(Alignment::Center);

                    let git_badge_row = if let Some(ref branch) = proj.git_branch {
                        let dirty_str = match proj.git_dirty_count {
                            Some(0) | None => self.language.tr_en("Clean", "Temiz").to_string(),
                            Some(count) => {
                                if self.language == Language::Tr {
                                    format!("• {} değişiklik", count)
                                } else {
                                    format!("• {} changes", count)
                                }
                            }
                        };
                        let dirty_color = match proj.git_dirty_count {
                            Some(0) | None => palette.success.to_iced(),
                            Some(_) => palette.warning.to_iced(),
                        };
                        row![
                            container(
                                row![
                                    text(Icon::CODE)
                                        .font(LUCIDE_FONT)
                                        .size(10.0)
                                        .color(palette.success.to_iced()),
                                    text(branch.clone())
                                        .size(Typography::CAPTION)
                                        .color(palette.text_primary.to_iced()),
                                ]
                                .spacing(4)
                                .align_y(Alignment::Center)
                            )
                            .padding([2, 6])
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(iced::Color::from_rgba(
                                    0.2, 0.7, 0.4, 0.15
                                ))),
                                border: iced::Border {
                                    color: iced::Color::from_rgba(0.2, 0.7, 0.4, 0.35),
                                    width: 1.0,
                                    radius: iced::border::Radius::from(Radius::SM),
                                },
                                ..Default::default()
                            }),
                            container(text(dirty_str).size(Typography::CAPTION).color(dirty_color))
                                .padding([2, 6])
                                .style(move |_| container::Style {
                                    background: Some(iced::Background::Color(
                                        iced::Color::from_rgba(1.0, 1.0, 1.0, 0.04)
                                    )),
                                    border: iced::Border {
                                        color: palette.border.to_iced(),
                                        width: 1.0,
                                        radius: iced::border::Radius::from(Radius::SM),
                                    },
                                    ..Default::default()
                                }),
                        ]
                        .spacing(Spacing::XS)
                    } else {
                        row![]
                    };

                    let meta_col = column![
                        git_badge_row,
                        row![
                            text("Yol:")
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                            text(proj.path.to_string_lossy())
                                .size(Typography::CAPTION)
                                .color(palette.text_primary.to_iced()),
                        ]
                        .spacing(Spacing::XS),
                        row![
                            text("Git:")
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                            text(if proj.has_git {
                                "Initialized (.git)"
                            } else {
                                "Yok"
                            })
                            .size(Typography::CAPTION)
                            .color(if proj.has_git {
                                palette.success.to_iced()
                            } else {
                                palette.text_muted.to_iced()
                            }),
                        ]
                        .spacing(Spacing::XS),
                    ]
                    .spacing(Spacing::XS);

                    let meta_container = container(meta_col)
                        .padding(Spacing::SM)
                        .width(Length::Fill)
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(
                                palette.surface_hover.to_iced(),
                            )),
                            border: iced::Border {
                                color: palette.border.to_iced(),
                                width: 1.0,
                                radius: iced::border::Radius::from(Radius::SM),
                            },
                            shadow: iced::Shadow::default(),
                            ..Default::default()
                        });

                    let action_buttons = row![
                        button(
                            row![
                                text(Icon::CODE).font(LUCIDE_FONT).size(11.0),
                                text("IDE").size(Typography::CAPTION)
                            ]
                            .spacing(4)
                            .align_y(Alignment::Center)
                        )
                        .padding([4, 8])
                        .style(move |_, _| button::Style {
                            background: Some(iced::Background::Color(palette.primary.to_iced())),
                            text_color: palette.on_primary().to_iced(),
                            border: iced::Border {
                                radius: iced::border::Radius::from(Radius::SM),
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                        .on_press(Message::LaunchSpecificProject(proj.clone())),
                        button(
                            row![
                                text(Icon::TERMINAL).font(LUCIDE_FONT).size(11.0),
                                text("Terminal").size(Typography::CAPTION)
                            ]
                            .spacing(4)
                            .align_y(Alignment::Center)
                        )
                        .padding([4, 8])
                        .style(move |_, _| button::Style {
                            background: Some(iced::Background::Color(palette.surface.to_iced())),
                            text_color: palette.text_primary.to_iced(),
                            border: iced::Border {
                                color: palette.border.to_iced(),
                                width: 1.0,
                                radius: iced::border::Radius::from(Radius::SM),
                            },
                            ..Default::default()
                        })
                        .on_press(Message::OpenProjectTerminal(proj.path.clone())),
                        button(
                            row![
                                text(Icon::FOLDER).font(LUCIDE_FONT).size(11.0),
                                text(self.language.tr_en("Files", "Dosyalar"))
                                    .size(Typography::CAPTION)
                            ]
                            .spacing(4)
                            .align_y(Alignment::Center)
                        )
                        .padding([4, 8])
                        .style(move |_, _| button::Style {
                            background: Some(iced::Background::Color(palette.surface.to_iced())),
                            text_color: palette.text_primary.to_iced(),
                            border: iced::Border {
                                color: palette.border.to_iced(),
                                width: 1.0,
                                radius: iced::border::Radius::from(Radius::SM),
                            },
                            ..Default::default()
                        })
                        .on_press(Message::OpenProjectFiles(proj.path.clone())),
                    ]
                    .spacing(Spacing::XS);

                    container(
                        column![details, meta_container, action_buttons]
                            .spacing(Spacing::MD)
                            .align_x(Alignment::Center)
                            .width(Length::Fill),
                    )
                    .padding(Spacing::SM)
                    .width(Length::FillPortion(9))
                    .height(Length::Fixed(320.0))
                    .into()
                } else {
                    container(
                        text(
                            self.language
                                .tr_en("No project selected", "Geliştirici projesi seçilmedi"),
                        )
                        .size(Typography::CAPTION)
                        .color(palette.text_muted.to_iced()),
                    )
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .width(Length::FillPortion(9))
                    .height(Length::Fixed(320.0))
                    .into()
                }
            }
            LauncherMode::Clipboard => {
                if let Some(entry) = self.filtered_clipboard.get(self.selected_index) {
                    let kind = classify_clipboard_text(&entry.preview, entry.is_image);
                    let formatted_json = pretty_format_json(&entry.preview);

                    let header_label = match kind {
                        ClipboardItemKind::ColorHex(_) => {
                            self.language.tr_en("Color Swatch", "Renk Örneği")
                        }
                        ClipboardItemKind::Json => self
                            .language
                            .tr_en("Formatted JSON", "Biçimlendirilmiş JSON"),
                        ClipboardItemKind::Url => self.language.tr_en("Web Link", "Web Bağlantısı"),
                        ClipboardItemKind::CodeOrError => self
                            .language
                            .tr_en("Log / Code Snippet", "Hata / Kod Parçası"),
                        ClipboardItemKind::Image => {
                            self.language.tr_en("Image Binary", "Görsel Öğe")
                        }
                        ClipboardItemKind::Text => {
                            self.language.tr_en("Clipboard Content", "Pano İçeriği")
                        }
                    };

                    let preview_body: Element<'_, Self::Message> = match kind {
                        ClipboardItemKind::ColorHex([r, g, b]) => {
                            let hex_text = entry.preview.trim().to_uppercase();
                            let rgb_text = format!("rgb({}, {}, {})", r, g, b);
                            column![
                                container(text(""))
                                    .width(Length::Fill)
                                    .height(Length::Fixed(64.0))
                                    .style(move |_| container::Style {
                                        background: Some(iced::Background::Color(
                                            iced::Color::from_rgb8(r, g, b)
                                        )),
                                        border: iced::Border {
                                            color: iced::Color::from_rgba(1.0, 1.0, 1.0, 0.25),
                                            width: 1.0,
                                            radius: iced::border::Radius::from(Radius::MD),
                                        },
                                        ..Default::default()
                                    }),
                                container(
                                    column![
                                        text(hex_text)
                                            .size(16.0)
                                            .font(corten_theme::NOTO_SANS_BOLD)
                                            .color(palette.text_primary.to_iced()),
                                        text(rgb_text)
                                            .size(12.0)
                                            .font(iced::Font::MONOSPACE)
                                            .color(palette.text_muted.to_iced()),
                                    ]
                                    .spacing(4)
                                    .align_x(Alignment::Center),
                                )
                                .width(Length::Fill)
                                .padding([12, 10])
                                .center_x(Length::Fill)
                                .style(move |_| container::Style {
                                    background: Some(iced::Background::Color(
                                        palette.surface_hover.to_iced(),
                                    )),
                                    border: iced::Border {
                                        color: palette.border.to_iced(),
                                        width: 1.0,
                                        radius: iced::border::Radius::from(Radius::SM),
                                    },
                                    ..Default::default()
                                }),
                            ]
                            .spacing(Spacing::SM)
                            .width(Length::Fill)
                            .into()
                        }
                        _ => {
                            let body_text = formatted_json
                                .as_deref()
                                .unwrap_or(&entry.preview)
                                .to_string();
                            let use_mono = matches!(
                                kind,
                                ClipboardItemKind::Json
                                    | ClipboardItemKind::CodeOrError
                                    | ClipboardItemKind::Url
                            );
                            container(
                                scrollable(
                                    text(body_text)
                                        .size(if use_mono { 12.0 } else { Typography::BODY })
                                        .font(if use_mono {
                                            iced::Font::MONOSPACE
                                        } else {
                                            NOTO_SANS
                                        })
                                        .color(palette.text_primary.to_iced()),
                                )
                                .height(Length::Fixed(185.0))
                                .width(Length::Fill),
                            )
                            .padding(Spacing::SM)
                            .width(Length::Fill)
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(
                                    palette.surface_hover.to_iced(),
                                )),
                                border: iced::Border {
                                    color: palette.border.to_iced(),
                                    width: 1.0,
                                    radius: iced::border::Radius::from(Radius::SM),
                                },
                                shadow: iced::Shadow::default(),
                                ..Default::default()
                            })
                            .into()
                        }
                    };

                    let secondary_btn_style =
                        move |_: &iced::Theme, status: button::Status| button::Style {
                            background: Some(iced::Background::Color(
                                if matches!(status, button::Status::Hovered) {
                                    palette.surface_hover.to_iced()
                                } else {
                                    palette.stage().to_iced()
                                },
                            )),
                            text_color: palette.text_primary.to_iced(),
                            border: iced::Border {
                                color: palette.border.to_iced(),
                                width: 1.0,
                                radius: iced::border::Radius::from(Radius::SM),
                            },
                            ..Default::default()
                        };

                    let primary_btn_style =
                        move |_: &iced::Theme, status: button::Status| button::Style {
                            background: Some(iced::Background::Color(
                                if matches!(status, button::Status::Hovered) {
                                    palette.primary_hover.to_iced()
                                } else {
                                    palette.primary.to_iced()
                                },
                            )),
                            text_color: palette.on_primary().to_iced(),
                            border: iced::Border {
                                radius: iced::border::Radius::from(Radius::SM),
                                ..Default::default()
                            },
                            ..Default::default()
                        };

                    let actions_row: Element<'_, Self::Message> = match kind {
                        ClipboardItemKind::ColorHex([r, g, b]) => {
                            let hex_val = entry.preview.trim().to_uppercase();
                            let rgb_val = format!("rgb({}, {}, {})", r, g, b);
                            row![
                                button(
                                    container(
                                        text(self.language.tr_en("Copy HEX", "HEX Kopyala"))
                                            .size(12.0)
                                    )
                                    .width(Length::Fill)
                                    .center_x(Length::Fill)
                                )
                                .width(Length::FillPortion(1))
                                .padding([7, 10])
                                .style(primary_btn_style)
                                .on_press(Message::CopyPlainText(hex_val)),
                                button(
                                    container(
                                        text(self.language.tr_en("Copy RGB", "RGB Kopyala"))
                                            .size(12.0)
                                    )
                                    .width(Length::Fill)
                                    .center_x(Length::Fill)
                                )
                                .width(Length::FillPortion(1))
                                .padding([7, 10])
                                .style(secondary_btn_style)
                                .on_press(Message::CopyPlainText(rgb_val)),
                            ]
                            .spacing(Spacing::SM)
                            .width(Length::Fill)
                            .into()
                        }
                        ClipboardItemKind::Json => {
                            let entry_format = entry.clone();
                            let entry_raw = entry.clone();
                            row![
                                button(
                                    container(
                                        text(
                                            self.language
                                                .tr_en("Format & Copy", "Biçimle & Kopyala")
                                        )
                                        .size(12.0)
                                    )
                                    .width(Length::Fill)
                                    .center_x(Length::Fill)
                                )
                                .width(Length::FillPortion(1))
                                .padding([7, 10])
                                .style(primary_btn_style)
                                .on_press(Message::CopyFormattedClipboardJson(entry_format)),
                                button(
                                    container(
                                        text(self.language.tr_en("Copy Raw", "Ham Kopyala"))
                                            .size(12.0)
                                    )
                                    .width(Length::Fill)
                                    .center_x(Length::Fill)
                                )
                                .width(Length::FillPortion(1))
                                .padding([7, 10])
                                .style(secondary_btn_style)
                                .on_press(Message::CopySpecificClipboard(entry_raw)),
                            ]
                            .spacing(Spacing::SM)
                            .width(Length::Fill)
                            .into()
                        }
                        ClipboardItemKind::Url => {
                            let entry_open = entry.clone();
                            let entry_copy = entry.clone();
                            row![
                                button(
                                    container(
                                        text(self.language.tr_en("Open Link", "Bağlantıyı Aç"))
                                            .size(12.0)
                                    )
                                    .width(Length::Fill)
                                    .center_x(Length::Fill)
                                )
                                .width(Length::FillPortion(1))
                                .padding([7, 10])
                                .style(primary_btn_style)
                                .on_press(Message::OpenClipboardUrl(entry_open)),
                                button(
                                    container(
                                        text(self.language.tr_en("Copy URL", "URL Kopyala"))
                                            .size(12.0)
                                    )
                                    .width(Length::Fill)
                                    .center_x(Length::Fill)
                                )
                                .width(Length::FillPortion(1))
                                .padding([7, 10])
                                .style(secondary_btn_style)
                                .on_press(Message::CopySpecificClipboard(entry_copy)),
                            ]
                            .spacing(Spacing::SM)
                            .width(Length::Fill)
                            .into()
                        }
                        ClipboardItemKind::CodeOrError => {
                            let entry_ai = entry.clone();
                            let entry_copy = entry.clone();
                            row![
                                button(
                                    container(
                                        text(self.language.tr_en("Ask AURA AI", "AURA AI'a Sor"))
                                            .size(12.0)
                                    )
                                    .width(Length::Fill)
                                    .center_x(Length::Fill)
                                )
                                .width(Length::FillPortion(1))
                                .padding([7, 10])
                                .style(primary_btn_style)
                                .on_press(Message::AskAiClipboardEntry(entry_ai)),
                                button(
                                    container(
                                        text(self.language.tr_en("Copy Snippet", "Kopyala"))
                                            .size(12.0)
                                    )
                                    .width(Length::Fill)
                                    .center_x(Length::Fill)
                                )
                                .width(Length::FillPortion(1))
                                .padding([7, 10])
                                .style(secondary_btn_style)
                                .on_press(Message::CopySpecificClipboard(entry_copy)),
                            ]
                            .spacing(Spacing::SM)
                            .width(Length::Fill)
                            .into()
                        }
                        ClipboardItemKind::Image | ClipboardItemKind::Text => {
                            let entry_clone = entry.clone();
                            button(
                                container(
                                    text(
                                        self.language
                                            .tr_en("Copy to Clipboard ↵", "Panoya Kopyala ↵"),
                                    )
                                    .size(12.0),
                                )
                                .width(Length::Fill)
                                .center_x(Length::Fill),
                            )
                            .width(Length::Fill)
                            .padding([7, 10])
                            .style(primary_btn_style)
                            .on_press(Message::CopySpecificClipboard(entry_clone))
                            .into()
                        }
                    };

                    let char_count = entry.preview.chars().count();
                    let info_row = row![
                        text(format!(
                            "{} {}",
                            char_count,
                            self.language.tr_en("chars", "karakter")
                        ))
                        .size(Typography::CAPTION)
                        .color(palette.text_muted.to_iced()),
                        horizontal_space(),
                        text(self.language.tr_en("↵ Quick copy", "↵ Hızlı kopyala"))
                            .size(Typography::CAPTION)
                            .color(palette.primary.to_iced()),
                    ]
                    .align_y(Alignment::Center)
                    .width(Length::Fill);

                    container(
                        column![
                            row![
                                text(Icon::CLIPBOARD)
                                    .font(LUCIDE_FONT)
                                    .size(Typography::BODY)
                                    .color(palette.primary.to_iced()),
                                text(header_label)
                                    .size(Typography::CAPTION)
                                    .font(corten_theme::NOTO_SANS_SEMIBOLD)
                                    .color(palette.primary.to_iced()),
                            ]
                            .spacing(Spacing::XS)
                            .align_y(Alignment::Center),
                            preview_body,
                            info_row,
                            Space::new(Length::Fill, Length::Fill),
                            actions_row,
                        ]
                        .spacing(Spacing::XS)
                        .width(Length::Fill),
                    )
                    .padding(Spacing::SM)
                    .width(Length::FillPortion(9))
                    .height(Length::Fixed(320.0))
                    .into()
                } else {
                    container(
                        text(
                            self.language
                                .tr_en("No clipboard item selected", "Pano öğesi seçilmedi"),
                        )
                        .size(Typography::CAPTION)
                        .color(palette.text_muted.to_iced()),
                    )
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .width(Length::FillPortion(9))
                    .height(Length::Fixed(320.0))
                    .into()
                }
            }
            LauncherMode::Emoji => {
                if let Some(emoji_item) = self.filtered_emojis.get(self.selected_index) {
                    let code_points = emoji_item
                        .emoji
                        .chars()
                        .map(|c| format!("U+{:04X}", c as u32))
                        .collect::<Vec<_>>()
                        .join(" ");

                    container(
                        column![
                            Space::new(Length::Fill, Length::Fixed(16.0)),
                            text(emoji_item.emoji).size(64.0),
                            Space::new(Length::Fill, Length::Fixed(12.0)),
                            text(emoji_item.name_for(self.language))
                                .size(Typography::TITLE_SM)
                                .color(palette.text_primary.to_iced()),
                            text(emoji_item.category_for(self.language))
                                .size(Typography::CAPTION)
                                .color(palette.primary.to_iced()),
                            Space::new(Length::Fill, Length::Fixed(8.0)),
                            container(
                                column![
                                    text(format!("Unicode: {}", code_points))
                                        .size(Typography::CAPTION)
                                        .color(palette.text_muted.to_iced()),
                                    text(if self.language == Language::Tr {
                                        format!("Etiketler: {}", emoji_item.keywords)
                                    } else {
                                        format!("Tags: {}", emoji_item.keywords)
                                    })
                                    .size(Typography::CAPTION)
                                    .color(palette.text_muted.to_iced()),
                                ]
                                .spacing(4)
                            )
                            .padding([8, 12])
                            .width(Length::Fill)
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(iced::Color::from_rgba(
                                    1.0, 1.0, 1.0, 0.04
                                ))),
                                border: iced::Border {
                                    radius: iced::border::Radius::from(Radius::SM),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                            Space::new(Length::Fill, Length::Fill),
                            text(self.language.tr_en(
                                "Press ↵ Enter to copy to clipboard",
                                "Panoya Kopyalamak İçin ↵ Enter",
                            ))
                            .size(Typography::CAPTION)
                            .color(palette.primary.to_iced()),
                        ]
                        .spacing(Spacing::XS)
                        .align_x(Alignment::Center)
                        .width(Length::Fill),
                    )
                    .padding(Spacing::MD)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .width(Length::FillPortion(9))
                    .height(Length::Fixed(320.0))
                    .into()
                } else {
                    container(
                        text(self.language.tr_en("No emoji selected", "Emoji seçilmedi"))
                            .size(Typography::CAPTION)
                            .color(palette.text_muted.to_iced()),
                    )
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .width(Length::FillPortion(9))
                    .height(Length::Fixed(320.0))
                    .into()
                }
            }
            LauncherMode::Notes => {
                let trimmed = self.search_query.trim();
                let has_new_item = !trimmed.is_empty();

                if has_new_item && self.selected_index == 0 {
                    container(
                        column![
                            Space::new(Length::Fill, Length::Fixed(16.0)),
                            text(Icon::CHECK)
                                .font(LUCIDE_FONT)
                                .size(40.0)
                                .color(palette.primary.to_iced()),
                            Space::new(Length::Fill, Length::Fixed(8.0)),
                            text(self.language.tr_en("Create New Note", "Yeni Not Oluştur"))
                                .size(Typography::TITLE_SM)
                                .color(palette.primary.to_iced()),
                            text(
                                self.language.tr_en(
                                    "Corten Quick Scratchpad",
                                    "Corten Hızlı Karalama Defteri"
                                )
                            )
                            .size(Typography::CAPTION)
                            .color(palette.text_muted.to_iced()),
                            Space::new(Length::Fill, Length::Fixed(12.0)),
                            container(
                                text(trimmed)
                                    .size(Typography::BODY)
                                    .color(palette.text_primary.to_iced())
                            )
                            .padding(12)
                            .width(Length::Fill)
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(iced::Color::from_rgba(
                                    1.0, 1.0, 1.0, 0.04
                                ))),
                                border: iced::Border {
                                    radius: iced::border::Radius::from(Radius::SM),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                            Space::new(Length::Fill, Length::Fill),
                            text(
                                self.language
                                    .tr_en("Enter: Save Note", "Enter: Notu Kaydet")
                            )
                            .size(Typography::CAPTION)
                            .color(palette.primary.to_iced()),
                        ]
                        .spacing(Spacing::XS)
                        .align_x(Alignment::Center)
                        .width(Length::Fill),
                    )
                    .padding(Spacing::MD)
                    .width(Length::FillPortion(9))
                    .height(Length::Fixed(320.0))
                    .into()
                } else {
                    let note_idx = if has_new_item {
                        self.selected_index.saturating_sub(1)
                    } else {
                        self.selected_index
                    };

                    if let Some(note) = self.filtered_notes.get(note_idx) {
                        let clean = note.trim_start_matches("- ");
                        container(
                            column![
                                Space::new(Length::Fill, Length::Fixed(12.0)),
                                row![
                                    text(Icon::CLIPBOARD)
                                        .font(LUCIDE_FONT)
                                        .size(15.0)
                                        .color(palette.primary.to_iced()),
                                    text(self.language.tr_en("Note Content", "Not İçeriği"))
                                        .size(Typography::TITLE_SM)
                                        .color(palette.primary.to_iced()),
                                ]
                                .spacing(6)
                                .align_y(Alignment::Center),
                                Space::new(Length::Fill, Length::Fixed(8.0)),
                                container(
                                    text(clean)
                                        .size(Typography::BODY)
                                        .color(palette.text_primary.to_iced())
                                )
                                .padding(12)
                                .width(Length::Fill)
                                .style(move |_| container::Style {
                                    background: Some(iced::Background::Color(
                                        iced::Color::from_rgba(1.0, 1.0, 1.0, 0.04)
                                    )),
                                    border: iced::Border {
                                        radius: iced::border::Radius::from(Radius::SM),
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                }),
                                Space::new(Length::Fill, Length::Fill),
                                row![
                                    text(if self.language == Language::Tr {
                                        format!("Uzunluk: {} karakter", clean.len())
                                    } else {
                                        format!("Length: {} chars", clean.len())
                                    })
                                    .size(Typography::CAPTION)
                                    .color(palette.text_muted.to_iced()),
                                    Space::new(Length::Fill, Length::Shrink),
                                    text(
                                        self.language
                                            .tr_en("↵ Copy to Clipboard", "↵ Panoya Kopyala")
                                    )
                                    .size(Typography::CAPTION)
                                    .color(palette.primary.to_iced()),
                                ]
                                .width(Length::Fill)
                                .align_y(Alignment::Center),
                            ]
                            .spacing(Spacing::XS)
                            .align_x(Alignment::Center)
                            .width(Length::Fill),
                        )
                        .padding(Spacing::MD)
                        .width(Length::FillPortion(9))
                        .height(Length::Fixed(320.0))
                        .into()
                    } else {
                        container(
                            text(self.language.tr_en(
                                "Select a note or type a new one",
                                "Bir not seçin veya yeni yazın",
                            ))
                            .size(Typography::CAPTION)
                            .color(palette.text_muted.to_iced()),
                        )
                        .center_x(Length::Fill)
                        .center_y(Length::Fill)
                        .width(Length::FillPortion(9))
                        .height(Length::Fixed(320.0))
                        .into()
                    }
                }
            }
            LauncherMode::CheatSheet => {
                let shortcuts = self.filtered_shortcuts();
                if let Some(sc) = shortcuts.get(self.selected_index) {
                    let chords_row = row(sc.chords.split('+').map(|part| {
                        container(
                            text(part.trim())
                                .size(13.0)
                                .color(palette.primary.to_iced()),
                        )
                        .padding([4, 10])
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(iced::Color::from_rgba(
                                1.0, 1.0, 1.0, 0.08,
                            ))),
                            border: iced::Border {
                                color: iced::Color::from_rgba(
                                    palette.primary.r,
                                    palette.primary.g,
                                    palette.primary.b,
                                    0.4,
                                ),
                                width: 1.5,
                                radius: iced::border::Radius::from(6.0),
                            },
                            ..Default::default()
                        })
                        .into()
                    }))
                    .spacing(6)
                    .align_y(Alignment::Center);

                    container(
                        column![
                            Space::new(Length::Fill, Length::Fixed(16.0)),
                            chords_row,
                            Space::new(Length::Fill, Length::Fixed(8.0)),
                            text(sc.title)
                                .size(Typography::TITLE_SM)
                                .color(palette.text_primary.to_iced()),
                            container(
                                text(sc.category)
                                    .size(11.0)
                                    .color(palette.primary.to_iced())
                            )
                            .padding([2, 8])
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(iced::Color::from_rgba(
                                    palette.primary.r,
                                    palette.primary.g,
                                    palette.primary.b,
                                    0.15
                                ))),
                                border: iced::Border {
                                    radius: iced::border::Radius::from(4.0),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                            Space::new(Length::Fill, Length::Fixed(12.0)),
                            text(sc.desc)
                                .size(Typography::BODY)
                                .color(palette.text_muted.to_iced()),
                            Space::new(Length::Fill, Length::Fixed(12.0)),
                            container(
                                row![
                                    text(Icon::ZAP)
                                        .font(LUCIDE_FONT)
                                        .size(12.0)
                                        .color(palette.primary.to_iced()),
                                    text(if self.language == Language::Tr {
                                        format!("İpucu: {}", sc.tip)
                                    } else {
                                        format!("Tip: {}", sc.tip)
                                    })
                                    .size(Typography::CAPTION)
                                    .color(palette.text_primary.to_iced()),
                                ]
                                .spacing(6)
                                .align_y(Alignment::Center)
                            )
                            .padding(10)
                            .width(Length::Fill)
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(iced::Color::from_rgba(
                                    1.0, 1.0, 1.0, 0.04
                                ))),
                                border: iced::Border {
                                    radius: iced::border::Radius::from(6.0),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                            Space::new(Length::Fill, Length::Fill),
                            text(self.language.tr_en(
                                "↵ Press Enter or Esc to close",
                                "↵ Kapatmak için Enter veya Esc'ye basın",
                            ))
                            .size(Typography::CAPTION)
                            .color(palette.text_disabled.to_iced()),
                        ]
                        .spacing(Spacing::XS)
                        .align_x(Alignment::Center)
                        .width(Length::Fill),
                    )
                    .padding(Spacing::MD)
                    .width(Length::FillPortion(9))
                    .height(Length::Fixed(320.0))
                    .into()
                } else {
                    container(
                        text(
                            self.language
                                .tr_en("Select a shortcut", "Bir kısayol seçin"),
                        )
                        .size(Typography::CAPTION)
                        .color(palette.text_muted.to_iced()),
                    )
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .width(Length::FillPortion(9))
                    .height(Length::Fixed(320.0))
                    .into()
                }
            }
            LauncherMode::DesktopMenu => Space::new(Length::Shrink, Length::Shrink).into(),
        };

        // Vertical divider between list and preview pane
        let vertical_divider = container(row![])
            .width(Length::Fixed(1.0))
            .height(Length::Fixed(320.0))
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(palette.border.to_iced())),
                ..Default::default()
            });

        // Main view content: Spotlight split view vs KDE Application Dashboard Grid
        let (content_view, modal_width): (Element<'_, Self::Message>, f32) = match self.config.style
        {
            LauncherStyle::Spotlight => {
                let split: Element<'_, Self::Message> = if self.mode == LauncherMode::DesktopMenu {
                    row![results_scrollable].width(Length::Fill).into()
                } else {
                    row![results_scrollable, vertical_divider, preview_pane]
                        .spacing(Spacing::SM)
                        .align_y(Alignment::Center)
                        .width(Length::Fill)
                        .into()
                };
                (
                    split,
                    if self.mode == LauncherMode::DesktopMenu {
                        300.0
                    } else {
                        (self.config.width as f32).max(560.0)
                    },
                )
            }
            LauncherStyle::Dashboard => {
                if self.mode != LauncherMode::Applications {
                    let split: Element<'_, Self::Message> =
                        row![results_scrollable, vertical_divider, preview_pane]
                            .spacing(Spacing::SM)
                            .align_y(Alignment::Center)
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .into();
                    (split, 980.0)
                } else {
                    // macOS Launchpad / GNOME App Grid clean 6-column expansive view
                    let mut grid_col = column![].spacing(Spacing::SM).width(Length::Fill);
                    let chunk_size = 6;
                    let chunks: Vec<_> = self.filtered_entries.chunks(chunk_size).collect();

                    for chunk in chunks {
                        let mut grid_row = row![].spacing(Spacing::SM).width(Length::Fill);
                        for entry in chunk {
                            let is_sel = self
                                .filtered_entries
                                .get(self.selected_index)
                                .map(|e| e.id == entry.id)
                                .unwrap_or(false);
                            let entry_clone = entry.clone();

                            let app_icon_view: Element<'_, Self::Message> =
                                render_app_icon(entry, 44.0, palette.primary.to_iced());

                            let display_name = if entry.name.chars().count() > 18 {
                                format!("{}…", entry.name.chars().take(16).collect::<String>())
                            } else {
                                entry.name.clone()
                            };

                            let app_card = button(
                                column![
                                    container(app_icon_view)
                                        .width(Length::Fixed(52.0))
                                        .height(Length::Fixed(52.0))
                                        .center_x(Length::Fill)
                                        .center_y(Length::Fill)
                                        .style(move |_| container::Style {
                                            background: Some(iced::Background::Color(if is_sel {
                                                iced::Color::from_rgba(
                                                    palette.primary.r,
                                                    palette.primary.g,
                                                    palette.primary.b,
                                                    0.20,
                                                )
                                            } else {
                                                iced::Color::from_rgba(1.0, 1.0, 1.0, 0.05)
                                            })),
                                            border: iced::Border {
                                                radius: iced::border::Radius::from(Radius::MD),
                                                color: if is_sel {
                                                    palette.primary.to_iced()
                                                } else {
                                                    iced::Color::TRANSPARENT
                                                },
                                                width: if is_sel { 1.0 } else { 0.0 },
                                            },
                                            ..Default::default()
                                        }),
                                    text(display_name)
                                        .size(Typography::CAPTION)
                                        .color(palette.text_primary.to_iced()),
                                ]
                                .spacing(Spacing::XXS)
                                .align_x(Alignment::Center)
                                .width(Length::Fill),
                            )
                            .padding([10.0, 4.0])
                            .width(Length::FillPortion(1))
                            .height(Length::Fixed(96.0))
                            .style(move |_, status| {
                                let bg = match status {
                                    button::Status::Hovered => {
                                        iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08)
                                    }
                                    _ if is_sel => iced::Color::from_rgba(
                                        palette.primary.r,
                                        palette.primary.g,
                                        palette.primary.b,
                                        0.15,
                                    ),
                                    _ => iced::Color::TRANSPARENT,
                                };
                                button::Style {
                                    background: Some(iced::Background::Color(bg)),
                                    border: iced::Border {
                                        color: if is_sel {
                                            palette.primary.to_iced()
                                        } else {
                                            iced::Color::TRANSPARENT
                                        },
                                        width: 1.0,
                                        radius: iced::border::Radius::from(Radius::MD),
                                    },
                                    shadow: iced::Shadow::default(),
                                    ..Default::default()
                                }
                            })
                            .on_press(Message::LaunchSpecificApp(entry_clone));

                            grid_row = grid_row.push(app_card);
                        }
                        // Pad empty spots in last row
                        for _ in chunk.len()..chunk_size {
                            grid_row =
                                grid_row.push(Space::new(Length::FillPortion(1), Length::Shrink));
                        }
                        grid_col = grid_col.push(grid_row);
                    }

                    let dashboard_scroll = scrollable(grid_col)
                        .height(Length::Fixed(380.0))
                        .width(Length::Fill);

                    (dashboard_scroll.into(), 980.0)
                }
            }
            LauncherStyle::StartMenu => {
                let view = row![results_scrollable].width(Length::Fill);
                (view.into(), 480.0)
            }
        };

        // Modal container with rich Corten aesthetic, ambient shadow & border
        let col = column![mode_tabs, search_bar, category_pills, content_view, footer]
            .spacing(Spacing::SM)
            .width(Length::Fill);

        let modal = container(col)
            .padding(Spacing::MD)
            .width(Length::Fill)
            .max_width(modal_width)
            .style(move |_| {
                let mut style = acrylic_glass_style(palette, Radius::LG);
                if let Some(iced::Background::Color(c)) = style.background {
                    style.background = Some(iced::Background::Color(iced::Color::from_rgba(
                        c.r,
                        c.g,
                        c.b,
                        c.a * entrance_alpha * content_alpha,
                    )));
                }
                style
            });

        let inner_modal = mouse_area(modal).on_press(Message::NoOp);
        let (align_y, padding) = (
            iced::alignment::Vertical::Center,
            iced::Padding {
                top: 0.0,
                right: 0.0,
                bottom: (48.0 - slide_offset_y).max(0.0),
                left: 0.0,
            },
        );

        mouse_area(
            container(inner_modal)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(iced::alignment::Horizontal::Center)
                .align_y(align_y)
                .padding(padding),
        )
        .on_press(Message::CloseRequested)
        .into()
    }
}

impl CortenLauncherApp {
    fn current_count(&self) -> usize {
        match self.mode {
            LauncherMode::Applications => {
                if self.search_query.starts_with('>') {
                    return self.filtered_commands.len();
                }
                let calc_count = if self.calc_result.is_some() { 1 } else { 0 };
                calc_count + self.filtered_entries.len() + self.filtered_files.len()
            }
            LauncherMode::Projects => self.filtered_projects.len(),
            LauncherMode::Clipboard => self.filtered_clipboard.len(),
            LauncherMode::Emoji => self.filtered_emojis.len(),
            LauncherMode::Notes => {
                let add_new = if !self.search_query.trim().is_empty() {
                    1
                } else {
                    0
                };
                add_new + self.filtered_notes.len()
            }
            LauncherMode::CheatSheet => self.filtered_shortcuts().len(),
            LauncherMode::DesktopMenu => self.desktop_menu_items().len(),
        }
    }

    fn filter_current(&mut self) {
        match self.mode {
            LauncherMode::Applications => self.filter_entries(),
            LauncherMode::Projects => self.filter_projects(),
            LauncherMode::Clipboard => self.filter_clipboard(),
            LauncherMode::Emoji => self.filter_emojis(),
            LauncherMode::Notes => self.filter_notes(),
            LauncherMode::CheatSheet | LauncherMode::DesktopMenu => {}
        }
    }

    fn load_notes_entries(&mut self) {
        self.notes_entries = read_notes_file();
        self.notes_entries.reverse();
        self.filter_notes();
    }

    fn filter_notes(&mut self) {
        let query = self.search_query.trim().to_lowercase();
        if query.is_empty() {
            self.filtered_notes = self.notes_entries.clone();
        } else {
            self.filtered_notes = self
                .notes_entries
                .iter()
                .filter(|n| n.to_lowercase().contains(&query))
                .cloned()
                .collect();
        }
    }

    fn filter_emojis(&mut self) {
        let query = self.search_query.trim().to_lowercase();
        if query.is_empty() {
            self.filtered_emojis = EMOJI_DATABASE.to_vec();
            return;
        }

        self.filtered_emojis = EMOJI_DATABASE
            .iter()
            .filter(|e| {
                e.name.to_lowercase().contains(&query)
                    || e.name_tr.to_lowercase().contains(&query)
                    || e.keywords.to_lowercase().contains(&query)
                    || e.category.to_lowercase().contains(&query)
                    || e.category_tr.to_lowercase().contains(&query)
                    || e.emoji.contains(&query)
            })
            .cloned()
            .collect();
    }

    fn filter_projects(&mut self) {
        if self.search_query.trim().is_empty() {
            self.filtered_projects = self
                .all_projects
                .iter()
                .take(self.config.max_results)
                .cloned()
                .collect();
            return;
        }

        let mut scored: Vec<(u32, DevProject)> = Vec::new();
        let mut utf32_buf = Vec::new();
        for proj in &self.all_projects {
            let haystack = format!(
                "{} {} {}",
                proj.name,
                proj.project_type,
                proj.path.display()
            );
            if let Some(score) = nucleo::pattern::Pattern::parse(
                &self.search_query,
                nucleo::pattern::CaseMatching::Ignore,
                nucleo::pattern::Normalization::Smart,
            )
            .score(
                nucleo::Utf32Str::new(&haystack, &mut utf32_buf),
                &mut self.matcher,
            ) {
                scored.push((score, proj.clone()));
            }
        }

        scored.sort_by_key(|a| std::cmp::Reverse(a.0));
        self.filtered_projects = scored
            .into_iter()
            .take(self.config.max_results)
            .map(|(_, proj)| proj)
            .collect();
    }

    fn load_clipboard(&mut self) {
        if !self.config.enable_clipboard_history {
            self.clipboard_entries.clear();
            self.filtered_clipboard.clear();
            return;
        }
        if let Ok(mut entries) = ClipboardManager::list_entries_localized(self.language) {
            entries.truncate(self.config.clipboard_history_limit.max(1));
            self.clipboard_entries = entries;
        } else {
            self.clipboard_entries.clear();
        }
        self.filter_clipboard();
    }

    fn filter_clipboard(&mut self) {
        if self.search_query.trim().is_empty() {
            self.filtered_clipboard = self
                .clipboard_entries
                .iter()
                .take(self.config.max_results)
                .cloned()
                .collect();
            return;
        }

        let mut scored: Vec<(u32, ClipboardEntry)> = Vec::new();
        let mut utf32_buf = Vec::new();
        for entry in &self.clipboard_entries {
            if let Some(score) = nucleo::pattern::Pattern::parse(
                &self.search_query,
                nucleo::pattern::CaseMatching::Ignore,
                nucleo::pattern::Normalization::Smart,
            )
            .score(
                nucleo::Utf32Str::new(&entry.preview, &mut utf32_buf),
                &mut self.matcher,
            ) {
                scored.push((score, entry.clone()));
            }
        }

        scored.sort_by_key(|a| std::cmp::Reverse(a.0));
        self.filtered_clipboard = scored
            .into_iter()
            .take(self.config.max_results)
            .map(|(_, entry)| entry)
            .collect();
    }

    fn filter_entries(&mut self) {
        if self.search_query.starts_with('>') {
            self.filtered_commands = filter_quick_commands(&self.search_query);
            self.filtered_entries.clear();
            self.filtered_files.clear();
            self.calc_result = None;
            return;
        } else {
            self.filtered_commands.clear();
        }

        self.calc_result =
            parse_color_query_localized(&self.search_query, self.language).or_else(|| {
                eval_math_expression(&self.search_query).map(|val| {
                    (
                        self.search_query.clone(),
                        format_calc_result_localized(val, self.language),
                    )
                })
            });

        if self.search_query.trim().len() >= 2 {
            self.filtered_files = find_matching_files(&self.search_query, 6);
        } else {
            self.filtered_files.clear();
        }

        let category_filtered: Vec<AppEntry> = self
            .all_entries
            .iter()
            .filter(|entry| match self.selected_category {
                AppCategory::All => true,
                AppCategory::Internet => {
                    let cat = entry.categories.join(" ").to_lowercase();
                    let name = entry.name.to_lowercase();
                    cat.contains("network")
                        || cat.contains("web")
                        || name.contains("browser")
                        || name.contains("firefox")
                        || name.contains("chrome")
                }
                AppCategory::Office => {
                    let cat = entry.categories.join(" ").to_lowercase();
                    let name = entry.name.to_lowercase();
                    cat.contains("office")
                        || cat.contains("text")
                        || cat.contains("document")
                        || name.contains("calc")
                        || name.contains("pdf")
                }
                AppCategory::Media => {
                    let cat = entry.categories.join(" ").to_lowercase();
                    let name = entry.name.to_lowercase();
                    cat.contains("audio")
                        || cat.contains("video")
                        || cat.contains("media")
                        || cat.contains("music")
                        || name.contains("vlc")
                        || name.contains("player")
                }
                AppCategory::Development => {
                    let cat = entry.categories.join(" ").to_lowercase();
                    let name = entry.name.to_lowercase();
                    cat.contains("development")
                        || cat.contains("ide")
                        || name.contains("code")
                        || name.contains("editor")
                        || name.contains("git")
                }
                AppCategory::System => {
                    let cat = entry.categories.join(" ").to_lowercase();
                    let name = entry.name.to_lowercase();
                    cat.contains("system")
                        || cat.contains("settings")
                        || cat.contains("utility")
                        || name.contains("terminal")
                        || name.contains("config")
                }
            })
            .cloned()
            .collect();

        if self.search_query.trim().is_empty() {
            let limit = if self.config.style == LauncherStyle::Dashboard {
                200
            } else if self.config.style == LauncherStyle::StartMenu {
                120
            } else {
                self.config.max_results
            };
            self.filtered_entries = category_filtered.into_iter().take(limit).collect();
            return;
        }

        let mut scored: Vec<(u32, AppEntry)> = Vec::new();
        let mut utf32_buf = Vec::new();

        for entry in category_filtered {
            let haystack = format!("{} {}", entry.name, entry.exec);
            if let Some(score) = nucleo::pattern::Pattern::parse(
                &self.search_query,
                nucleo::pattern::CaseMatching::Ignore,
                nucleo::pattern::Normalization::Smart,
            )
            .score(
                nucleo::Utf32Str::new(&haystack, &mut utf32_buf),
                &mut self.matcher,
            ) {
                scored.push((score, entry));
            }
        }

        scored.sort_by_key(|a| std::cmp::Reverse(a.0));
        self.filtered_entries = scored
            .into_iter()
            .take(self.config.max_results)
            .map(|(_, entry)| entry)
            .collect();
    }

    pub fn build_shortcuts(&self) -> Vec<ShortcutEntry> {
        let t = self.language.t();
        let l = self.language;
        vec![
            // Windows
            ShortcutEntry {
                category: t.cat_windows,
                chords: "Super + Return",
                title: t.shortcut_terminal,
                desc: l.tr_en(
                    "Opens a fast GPU-accelerated terminal window",
                    "Hızlı GPU-hızlandırmalı terminal penceresi açar",
                ),
                tip: l.tr_en(
                    "Use Super+Shift+Return to make the active window the master.",
                    "Super+Shift+Return ile aktif pencereyi ana (master) pencere yapabilirsiniz.",
                ),
                icon_char: Icon::TERMINAL,
            },
            ShortcutEntry {
                category: t.cat_windows,
                chords: "Super + Q",
                title: t.shortcut_close,
                desc: l.tr_en(
                    "Closes the focused window",
                    "Odaklanmış aktif pencereyi kapatır",
                ),
                tip: l.tr_en(
                    "Use Super+Shift+Escape for emergency session exit.",
                    "Acil TTY çıkışı için Super+Shift+Escape kullanabilirsiniz.",
                ),
                icon_char: Icon::X,
            },
            ShortcutEntry {
                category: t.cat_windows,
                chords: "Super + F",
                title: t.shortcut_fullscreen,
                desc: l.tr_en(
                    "Toggles fullscreen for the active window",
                    "Aktif pencereyi tam ekran yapar veya önceki boyutuna döner",
                ),
                tip: l.tr_en(
                    "Use Super+Shift+Right / Left to move to another monitor.",
                    "Diğer ekrana taşımak için Super+Shift+Right / Left kullanın.",
                ),
                icon_char: Icon::MONITOR,
            },
            ShortcutEntry {
                category: t.cat_windows,
                chords: "Super + W",
                title: t.shortcut_overview,
                desc: l.tr_en(
                    "Shows all windows in an Expose overview grid",
                    "Tüm pencereleri Exposé genel bakış grid ızgarasında gösterir",
                ),
                tip: l.tr_en(
                    "You can also swipe up with 3 fingers on a touchpad.",
                    "Touchpad üzerinde 3 parmağınızı yukarı kaydırarak da açabilirsiniz.",
                ),
                icon_char: Icon::APP_WINDOW,
            },
            ShortcutEntry {
                category: t.cat_windows,
                chords: "Super + Shift + Space",
                title: l.tr_en("Floating Mode", "Yüzen (Floating) Mod"),
                desc: l.tr_en(
                    "Switches the window to free floating placement",
                    "Pencereyi serbest kayan / yüzen konuma geçirir",
                ),
                tip: l.tr_en(
                    "Hold Super and drag with the left mouse button to move.",
                    "Pencereyi taşımak için Super tuşuna basılı tutup sol fareyle sürükleyin.",
                ),
                icon_char: Icon::APP_WINDOW,
            },
            ShortcutEntry {
                category: t.cat_windows,
                chords: "Super + Tab",
                title: l.tr_en(
                    "Cycle Window Layout Mode",
                    "Pencere Yerleşim Algoritması Döngüsü",
                ),
                desc: l.tr_en(
                    "Cycles between Master-Stack, Spiral, and Grid layouts",
                    "Master-Stack, Spiral ve Grid algoritmaları arasında geçiş yapar",
                ),
                tip: l.tr_en(
                    "Alt+Tab switches focus between open windows.",
                    "Alt+Tab pencereler arası odak değiştirir.",
                ),
                icon_char: Icon::APP_WINDOW,
            },
            ShortcutEntry {
                category: t.cat_windows,
                chords: "Super + J / K",
                title: l.tr_en(
                    "Focus Next / Previous Window",
                    "Sonraki / Önceki Pencereye Odaklan",
                ),
                desc: l.tr_en(
                    "Moves focus across windows without using the mouse",
                    "Fareye dokunmadan pencereler arasında geçiş yapar",
                ),
                tip: l.tr_en(
                    "Super+Shift+J/K swaps window positions in the layout.",
                    "Super+Shift+J/K pencerelerin yerini fiziksel olarak değiştirir (swap).",
                ),
                icon_char: Icon::CHEVRON_RIGHT,
            },
            ShortcutEntry {
                category: t.cat_windows,
                chords: "Super + H / L",
                title: l.tr_en("Adjust Master Ratio", "Master Pencere Oranını Ayarla"),
                desc: l.tr_en(
                    "Increases or decreases the master pane width by 5%",
                    "Ana pencere genişliğini %5 oranında artırır veya azaltır",
                ),
                tip: l.tr_en(
                    "Gives extra space to your code editor in side-by-side splits.",
                    "İki pencere yan yanayken kod editörüne daha çok alan kazandırır.",
                ),
                icon_char: Icon::CODE,
            },
            // Workspaces
            ShortcutEntry {
                category: l.tr_en("Workspaces", "Çalışma Alanları"),
                chords: "Super + 1..9",
                title: l.tr_en("Switch Workspace", "Çalışma Alanına Geç"),
                desc: l.tr_en(
                    "Jumps to virtual workspaces (1: Code, 2: Web, 3: Chat, 4: Media)",
                    "1: Kod, 2: Web, 3: Sohbet, 4: Medya sanal alanlarına atlar",
                ),
                tip: l.tr_en(
                    "Use Super+Shift+1..9 to move the active window to a workspace.",
                    "Aktif pencereyi çalışma alanına taşımak için Super+Shift+1..9 kullanın.",
                ),
                icon_char: Icon::FOLDER,
            },
            ShortcutEntry {
                category: l.tr_en("Workspaces", "Çalışma Alanları"),
                chords: l.tr_en("3-Finger Horizontal Swipe", "3 Parmak Yatay Kaydırma"),
                title: l.tr_en(
                    "Touchpad: Switch Workspace",
                    "Touchpad: Çalışma Alanı Değiştir",
                ),
                desc: l.tr_en(
                    "Swipe left/right with 3 fingers on the touchpad to switch workspaces",
                    "Dokunmatik yüzeyde 3 parmakla sola/sağa kaydırarak geçiş yapın",
                ),
                tip: l.tr_en(
                    "Natural scrolling direction is read directly from Smithay libinput.",
                    "Doğal kaydırma fiziksel olarak Smithay Wayland motorundan okunur.",
                ),
                icon_char: Icon::MONITOR,
            },
            ShortcutEntry {
                category: l.tr_en("Workspaces", "Çalışma Alanları"),
                chords: l.tr_en("3-Finger Swipe Up", "3 Parmak Yukarı Kaydırma"),
                title: l.tr_en(
                    "Touchpad: Window Overview (Expose)",
                    "Touchpad: Pencere Genel Bakışı (Exposé)",
                ),
                desc: l.tr_en(
                    "Swipe up with 3 fingers on the touchpad to view all windows",
                    "Dokunmatik yüzeyde 3 parmakla yukarı kaydırarak tüm pencereleri görün",
                ),
                tip: l.tr_en(
                    "Click any window thumbnail to focus it directly.",
                    "Pencereye tıklayarak doğrudan o pencereye odaklanabilirsiniz.",
                ),
                icon_char: Icon::APP_WINDOW,
            },
            ShortcutEntry {
                category: l.tr_en("Workspaces", "Çalışma Alanları"),
                chords: l.tr_en("4-Finger Swipe Down", "4 Parmak Aşağı Kaydırma"),
                title: l.tr_en("Touchpad: Show Desktop", "Touchpad: Masaüstünü Göster"),
                desc: l.tr_en(
                    "Hides windows temporarily to reveal the desktop wallpaper",
                    "Pencereleri gizleyip masaüstü duvar kâğıdını gösterir",
                ),
                tip: l.tr_en(
                    "Swipe again to restore your windows.",
                    "Tekrar kaydırarak pencerelerinizi geri getirebilirsiniz.",
                ),
                icon_char: Icon::MONITOR,
            },
            // System
            ShortcutEntry {
                category: t.cat_system,
                chords: "Super + Space",
                title: t.shortcut_launcher,
                desc: l.tr_en(
                    "Spotlight launcher, calculator, file search, and AI queries",
                    "Spotlight başlatıcı, hesap makinesi, dosya arama ve AI sorguları",
                ),
                tip: l.tr_en(
                    "Prefix with ? to issue natural-language commands to Corten AI.",
                    "? yazarak doğrudan Corten AI'a doğal dille komut verebilirsiniz.",
                ),
                icon_char: Icon::SEARCH,
            },
            ShortcutEntry {
                category: t.cat_system,
                chords: "Super + X",
                title: t.shortcut_power,
                desc: l.tr_en(
                    "Power & Session Hub (Shut Down, Restart, Suspend, Lock)",
                    "Güç & Oturum Merkezi (Kapat, Yeniden Başlat, Askıya Al, Kilitle)",
                ),
                tip: l.tr_en(
                    "Includes confirmation guard to prevent accidental shutdowns.",
                    "Onay koruması sayesinde kazara kapanmaları önler.",
                ),
                icon_char: Icon::POWER,
            },
            ShortcutEntry {
                category: t.cat_system,
                chords: "Super + ?",
                title: t.cheat_sheet_title,
                desc: l.tr_en(
                    "Opens this acrylic keyboard shortcuts and gestures guide",
                    "Bu akrilik klavye kısayolları ve jestler rehberini açar",
                ),
                tip: l.tr_en(
                    "Also opens with Super+F1 or 'corten-launcher --cheat-sheet'.",
                    "Super+F1 veya 'corten-launcher --cheat-sheet' ile de açılabilir.",
                ),
                icon_char: Icon::KEYBOARD,
            },
            ShortcutEntry {
                category: t.cat_system,
                chords: "Super + E",
                title: t.shortcut_files,
                desc: l.tr_en(
                    "Opens Corten File Manager",
                    "Corten Dosya Yöneticisi'ni açar",
                ),
                tip: l.tr_en(
                    "Type :p in Spotlight to jump straight to developer projects.",
                    "Geliştirici projelerine hızlı atlamak için Spotlight'ta :p yazın.",
                ),
                icon_char: Icon::FOLDER,
            },
            ShortcutEntry {
                category: t.cat_system,
                chords: "Super + I",
                title: t.shortcut_settings,
                desc: l.tr_en(
                    "Opens Corten System & Hardware Settings",
                    "Corten Sistem & Donanım Ayarları merkezini açar",
                ),
                tip: l.tr_en(
                    "Manage display resolution, Night Light, and language preferences here.",
                    "Ekran çözünürlüğü, gece ışığı ve dil tercihleri buradan yönetilir.",
                ),
                icon_char: Icon::CODE,
            },
            ShortcutEntry {
                category: t.cat_system,
                chords: "Super + Escape",
                title: l.tr_en("Task & Hardware Monitor", "Görev & Donanım Yöneticisi"),
                desc: l.tr_en(
                    "Corten Monitor displays CPU, RAM, GPU, and process usage",
                    "Corten Monitor CPU, RAM, GPU ve süreç kullanımını gösterir",
                ),
                tip: l.tr_en(
                    "Terminate background processes with a single click.",
                    "Arka plan süreçlerini tek tıkla sonlandırabilirsiniz.",
                ),
                icon_char: Icon::CPU,
            },
            ShortcutEntry {
                category: t.cat_system,
                chords: "PrintScreen / Super+Shift+S",
                title: l.tr_en("Take Screenshot", "Ekran Görüntüsü Al"),
                desc: l.tr_en(
                    "PrintScreen captures full screen; Super+Shift+S captures a selection",
                    "PrintScreen tüm ekranı, Super+Shift+S seçili bölgeyi yakalar",
                ),
                tip: l.tr_en(
                    "Screenshots are saved to ~/Pictures and copied to clipboard.",
                    "Görüntü doğrudan ~/Pictures klasörüne kaydedilir ve panoya kopyalanır.",
                ),
                icon_char: Icon::CLIPBOARD,
            },
            ShortcutEntry {
                category: t.cat_system,
                chords: "Super + Ctrl + L",
                title: l.tr_en("Lock Screen", "Ekranı Kilitle"),
                desc: l.tr_en(
                    "Locks the session with PAM & fprintd-protected Corten Lock",
                    "PAM ve fprintd parmak izi korumalı Corten Lock ekranını açar",
                ),
                tip: l.tr_en(
                    "Always lock your screen when stepping away from your workstation.",
                    "Güvenlik için bilgisayarın başından ayrılırken kilitlemeyi unutmayın.",
                ),
                icon_char: Icon::LOCK,
            },
            // AI
            ShortcutEntry {
                category: l.tr_en("AI & Sentinel", "Yapay Zekâ & Sentinel"),
                chords: "Super + Alt + Space",
                title: l.tr_en(
                    "Corten AI Assistant & Watch HUD",
                    "Corten AI Asistanı & Gözetim HUD",
                ),
                desc: l.tr_en(
                    "Local or cloud AI assistant that analyzes on-screen content",
                    "Ekrandaki içeriği analiz eden yerel veya bulut yapay zekâ asistanı",
                ),
                tip: l.tr_en(
                    "Runs completely locally on Ollama or AURA-CORE with zero data leaks.",
                    "Sıfır veri sızıntısıyla Ollama üzerinde tamamen yerel çalışır.",
                ),
                icon_char: Icon::SHIELD,
            },
        ]
    }

    pub fn filtered_shortcuts(&self) -> Vec<ShortcutEntry> {
        let query = self.search_query.trim().to_lowercase();
        let all = self.build_shortcuts();
        if query.is_empty() {
            all
        } else {
            all.into_iter()
                .filter(|s| {
                    s.chords.to_lowercase().contains(&query)
                        || s.title.to_lowercase().contains(&query)
                        || s.desc.to_lowercase().contains(&query)
                        || s.category.to_lowercase().contains(&query)
                })
                .collect()
        }
    }

    pub fn view_desktop_context_menu(
        &self,
        palette: Palette,
        entrance_alpha: f32,
        content_alpha: f32,
    ) -> Element<'_, Message> {
        let ribbon_pill =
            |icon_ch: char, label: &'static str, action: DesktopAction| -> Element<'_, Message> {
                button(
                    column![
                        text(icon_ch)
                            .font(LUCIDE_FONT)
                            .size(14.5)
                            .color(palette.primary.to_iced()),
                        text(label).size(9.5).color(palette.text_primary.to_iced()),
                    ]
                    .spacing(2)
                    .align_x(Alignment::Center),
                )
                .width(Length::FillPortion(1))
                .padding([6, 4])
                .style(move |_, status| {
                    let bg = match status {
                        button::Status::Hovered => iced::Color::from_rgba(
                            palette.primary.r,
                            palette.primary.g,
                            palette.primary.b,
                            0.20,
                        ),
                        _ => iced::Color::from_rgba(1.0, 1.0, 1.0, 0.04),
                    };
                    button::Style {
                        background: Some(iced::Background::Color(bg)),
                        text_color: palette.text_primary.to_iced(),
                        border: iced::Border {
                            color: iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                            width: 1.0,
                            radius: iced::border::Radius::from(Radius::SM),
                        },
                        shadow: iced::Shadow::default(),
                    }
                })
                .on_press(Message::SelectDesktopAction(action))
                .into()
            };

        let quick_ribbon = row![
            ribbon_pill(
                Icon::FOLDER,
                self.language.tr_en("+ Folder", "+ Klasör"),
                DesktopAction::NewFolder
            ),
            ribbon_pill(Icon::TERMINAL, "Terminal", DesktopAction::Terminal),
            ribbon_pill(
                Icon::FOLDER,
                self.language.tr_en("Files", "Dosyalar"),
                DesktopAction::FileManager
            ),
            ribbon_pill(
                Icon::MONITOR,
                self.language.tr_en("Wallpaper", "Duvar"),
                DesktopAction::NextWallpaper
            ),
        ]
        .spacing(4)
        .width(Length::Fill);

        let top_divider = container(Space::new(Length::Fill, Length::Fixed(1.0)))
            .padding([2, 4])
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(iced::Color::from_rgba(
                    1.0, 1.0, 1.0, 0.09,
                ))),
                ..Default::default()
            });

        let mut menu_col = column![quick_ribbon, top_divider]
            .spacing(3)
            .width(Length::Fill);

        let items = self.desktop_menu_items();
        let total_len = items.len();

        for (i, item) in items.into_iter().enumerate() {
            // Skip the first 4 items since they are featured in the top Quick Action Ribbon
            if i < 4 {
                continue;
            }
            let is_selected = self.selected_index == i;
            let is_power = matches!(item.action, DesktopAction::PowerHub);
            let accent_color = if is_power {
                palette.danger.to_iced()
            } else {
                palette.primary.to_iced()
            };
            let (bg, border_color) = if is_selected {
                (palette.surface_hover.to_iced(), accent_color)
            } else {
                (iced::Color::TRANSPARENT, iced::Color::TRANSPARENT)
            };

            let keycap: Element<'_, Message> = if !item.shortcut.is_empty() {
                container(
                    text(item.shortcut)
                        .size(10.0)
                        .font(iced::Font::MONOSPACE)
                        .color(palette.text_muted.to_iced()),
                )
                .padding([2, 5])
                .style(move |_| container::Style {
                    background: Some(iced::Background::Color(iced::Color::from_rgba(
                        1.0, 1.0, 1.0, 0.05,
                    ))),
                    border: iced::Border {
                        color: iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        width: 1.0,
                        radius: iced::border::Radius::from(Radius::SM),
                    },
                    ..Default::default()
                })
                .into()
            } else {
                Space::new(Length::Shrink, Length::Shrink).into()
            };

            let row_item = button(
                row![
                    text(item.icon_char)
                        .font(LUCIDE_FONT)
                        .size(14.5)
                        .color(accent_color),
                    Space::new(Length::Fixed(8.0), Length::Shrink),
                    text(item.title)
                        .size(12.5)
                        .color(if is_power {
                            accent_color
                        } else {
                            palette.text_primary.to_iced()
                        })
                        .width(Length::Fill),
                    keycap,
                ]
                .spacing(4)
                .align_y(Alignment::Center)
                .padding([5, 8]),
            )
            .width(Length::Fill)
            .style(move |_, status| {
                let item_bg = match status {
                    button::Status::Hovered => {
                        if is_power {
                            iced::Color::from_rgba(
                                palette.danger.r,
                                palette.danger.g,
                                palette.danger.b,
                                0.16,
                            )
                        } else {
                            palette.surface_hover.to_iced()
                        }
                    }
                    _ if is_selected => palette.surface_hover.to_iced(),
                    _ => bg,
                };
                button::Style {
                    background: Some(iced::Background::Color(item_bg)),
                    text_color: palette.text_primary.to_iced(),
                    border: iced::Border {
                        color: border_color,
                        width: if is_selected { 1.0 } else { 0.0 },
                        radius: iced::border::Radius::from(Radius::SM),
                    },
                    shadow: iced::Shadow::default(),
                }
            })
            .on_press(Message::SelectDesktopAction(item.action));

            menu_col = menu_col.push(row_item);

            // Subtle divider before power hub
            if i == total_len.saturating_sub(2) {
                let divider = container(Space::new(Length::Fill, Length::Fixed(1.0)))
                    .padding([2, 4])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(
                            1.0, 1.0, 1.0, 0.08,
                        ))),
                        ..Default::default()
                    });
                menu_col = menu_col.push(divider);
            }
        }

        let menu_card = container(menu_col)
            .padding(8)
            .width(Length::Fixed(266.0))
            .style(move |_| {
                let mut style = acrylic_glass_style(palette, Radius::MD);
                if let Some(iced::Background::Color(c)) = style.background {
                    style.background = Some(iced::Background::Color(iced::Color::from_rgba(
                        c.r,
                        c.g,
                        c.b,
                        c.a * entrance_alpha * content_alpha,
                    )));
                }
                style
            });

        let inner_modal = mouse_area(menu_card)
            .on_press(Message::NoOp)
            .on_right_press(Message::NoOp);

        let (pad_left, pad_top) = if let (Some(x), Some(y)) = (self.cursor_pos.0, self.cursor_pos.1)
        {
            (
                (x as f32).clamp(12.0, 1680.0),
                (y as f32).clamp(12.0, 720.0),
            )
        } else {
            (200.0, 150.0)
        };

        mouse_area(
            container(inner_modal)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(iced::alignment::Horizontal::Left)
                .align_y(iced::alignment::Vertical::Top)
                .padding(iced::Padding {
                    top: pad_top,
                    right: 0.0,
                    bottom: 0.0,
                    left: pad_left,
                }),
        )
        .on_press(Message::CloseRequested)
        .on_right_press(Message::CloseRequested)
        .into()
    }

    pub fn desktop_menu_items(&self) -> Vec<DesktopMenuItem> {
        let t = self.language.t();
        let l = self.language;
        vec![
            DesktopMenuItem {
                icon_char: Icon::FOLDER,
                title: l.tr_en("Create New Folder", "Yeni Klasör Oluştur"),
                shortcut: "Ctrl+Shift+N",
                action: DesktopAction::NewFolder,
            },
            DesktopMenuItem {
                icon_char: Icon::TERMINAL,
                title: t.shortcut_terminal,
                shortcut: "Super+Return",
                action: DesktopAction::Terminal,
            },
            DesktopMenuItem {
                icon_char: Icon::FOLDER,
                title: l.tr_en("File Manager", "Dosya Yöneticisi"),
                shortcut: "Super+E",
                action: DesktopAction::FileManager,
            },
            DesktopMenuItem {
                icon_char: Icon::MONITOR,
                title: l.tr_en("Next Wallpaper", "Sonraki Duvar Kâğıdı"),
                shortcut: "Super+Alt+W",
                action: DesktopAction::NextWallpaper,
            },
            DesktopMenuItem {
                icon_char: Icon::CPU,
                title: l.tr_en("Desktop Widgets", "Masaüstü Araçları"),
                shortcut: "Super+D",
                action: DesktopAction::ToggleWidgets,
            },
            DesktopMenuItem {
                icon_char: Icon::MONITOR,
                title: l.tr_en("Appearance & Theme", "Görünüm & Tema"),
                shortcut: "Super+W",
                action: DesktopAction::WallpaperAppearance,
            },
            DesktopMenuItem {
                icon_char: Icon::KEYBOARD,
                title: t.cheat_sheet_title,
                shortcut: "Super+?",
                action: DesktopAction::CheatSheet,
            },
            DesktopMenuItem {
                icon_char: Icon::APP_WINDOW,
                title: t.shortcut_settings,
                shortcut: "Super+,",
                action: DesktopAction::Settings,
            },
            DesktopMenuItem {
                icon_char: Icon::POWER,
                title: t.power_hub_title,
                shortcut: "Super+X",
                action: DesktopAction::PowerHub,
            },
        ]
    }

    fn execute_desktop_action(&mut self, action: DesktopAction) -> Task<Message> {
        match action {
            DesktopAction::NewFolder => {
                if let Ok(home) = std::env::var("HOME") {
                    let desktop = std::path::PathBuf::from(&home).join("Desktop");
                    let dir = if desktop.exists() {
                        desktop
                    } else {
                        std::path::PathBuf::from(&home)
                    };
                    let base_name = self.language.tr_en("New Folder", "Yeni Klasör");
                    let mut i = 1;
                    let mut p = dir.join(base_name);
                    while p.exists() {
                        i += 1;
                        p = dir.join(format!("{} {}", base_name, i));
                    }
                    let _ = std::fs::create_dir_all(&p);
                    self.status_message = Some(
                        self.language
                            .tr_en("New folder created", "Yeni klasör oluşturuldu")
                            .into(),
                    );
                }
            }
            DesktopAction::Terminal => {
                let _ = launch_fallback_chain(
                    "corten-terminal || alacritty || foot || kitty || pterm || xterm || bash",
                );
            }
            DesktopAction::FileManager => {
                let home = std::env::var("HOME").unwrap_or_else(|_| "/home".into());
                let _ = launch_fallback_chain(&format!(
                    "corten-files || nautilus || thunar || pcmanfm || dolphin || xdg-open {}",
                    home
                ));
            }
            DesktopAction::NextWallpaper => {
                let _ = Command::new("pkill")
                    .args(["-USR1", "-x", "corten-wallpaper"])
                    .spawn();
            }
            DesktopAction::ToggleWidgets => {
                let _ = Command::new("pkill")
                    .args(["-USR1", "corten-widgets"])
                    .spawn();
            }
            DesktopAction::WallpaperAppearance => {
                let _ = launch_fallback_chain("corten-settings --tab appearance || corten-welcome");
            }
            DesktopAction::CheatSheet => {
                self.mode = LauncherMode::CheatSheet;
                self.selected_index = 0;
                self.search_query.clear();
                return Task::none();
            }
            DesktopAction::Settings => {
                let _ = launch_fallback_chain("corten-settings || gnome-control-center");
            }
            DesktopAction::PowerHub => {
                let _ = Command::new("corten-panel").arg("--power-hub").spawn();
            }
        }
        if !self.stay_open {
            self.should_exit = true;
        }
        Task::none()
    }
}

fn notes_file_path() -> std::path::PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let dir = std::path::PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("corten");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("notes.md")
}

fn read_notes_file() -> Vec<String> {
    let path = notes_file_path();
    if let Ok(content) = std::fs::read_to_string(&path) {
        content
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect()
    } else {
        Vec::new()
    }
}

fn append_note_file(text: &str) {
    let path = notes_file_path();
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let hours = (secs / 3600) % 24;
    let mins = (secs / 60) % 60;
    let timestamp = format!("{:02}:{:02}", hours, mins);
    let line = format!("- [{}] {}\n", timestamp, text.trim());
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = f.write_all(line.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_binary_system_and_paths() {
        assert!(resolve_binary("sh").is_some());
        assert!(resolve_binary("non_existent_binary_12345_xyz").is_none());
    }

    #[test]
    fn test_utf8_multibyte_fuzzy_matcher() {
        let mut matcher = nucleo::Matcher::default();
        let mut utf32_buf = Vec::new();

        let pattern = nucleo::pattern::Pattern::parse(
            "şifre",
            nucleo::pattern::CaseMatching::Ignore,
            nucleo::pattern::Normalization::Smart,
        );

        let haystack = "Kullanıcı Şifre Yöneticisi 🔐";
        let score = pattern.score(
            nucleo::Utf32Str::new(haystack, &mut utf32_buf),
            &mut matcher,
        );
        assert!(
            score.is_some(),
            "Multi-byte Turkish UTF-8 and emoji should score successfully"
        );
    }

    #[test]
    fn test_quick_commands_catalog_completeness() {
        assert!(QUICK_COMMANDS.len() >= 25);
        for cmd in QUICK_COMMANDS {
            assert!(!cmd.name.is_empty());
            assert!(!cmd.description.is_empty());
            assert!(!cmd.description_tr.is_empty());
            assert!(!cmd.category.is_empty());
            assert!(!cmd.category_tr.is_empty());
            assert!(!cmd.command.is_empty());
        }
    }

    #[test]
    fn test_filter_quick_commands_matches_tr_en_and_keywords() {
        let audio = filter_quick_commands(">ses");
        assert!(audio.iter().any(|c| c.name == "mute"));
        assert!(audio.iter().any(|c| c.name == "mic-mute"));

        let power = filter_quick_commands(">power");
        assert!(power.iter().any(|c| c.name == "power-performance"));
        assert!(power.iter().any(|c| c.name == "power-saver"));

        let scale = filter_quick_commands(">hidpi");
        assert!(scale.iter().any(|c| c.name == "scale-125"));

        let layout = filter_quick_commands(">yerleşim");
        assert!(layout.iter().any(|c| c.name == "layout"));
    }
}
