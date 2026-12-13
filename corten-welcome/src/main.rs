mod hardware;

use std::borrow::Cow;
use std::fs;
use std::time::Duration;

use corten_config::{
    AppearanceConfig, ConfigManager, DisplaySettingsConfig, InputSettingsConfig, ThemeModeChoice,
    get_config_path,
};
use corten_i18n::Language;
use corten_theme::{
    Icon, LUCIDE_FONT, LUCIDE_FONT_BYTES, NOTO_SANS, NOTO_SANS_BYTES, Palette, PatinaVariant,
    Radius, Spacing, ThemeMode, Typography,
};
use iced::widget::{button, column, container, horizontal_space, image, row, text, vertical_space};
use iced::{
    Alignment, Border, Color, Element, Event, Length, Subscription, border, event, keyboard,
};
use iced_layershell::Application;
use iced_layershell::actions::LayershellCustomActions;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::{LayerShellSettings, Settings};
use iced_runtime::Task;

const LOGO_PNG: &[u8] = include_bytes!("../../assets/logo.png");

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt::init();
    tracing::info!("Starting Corten Welcome Presentation...");

    CortenWelcomeApp::run(Settings {
        id: Some("corten-welcome".into()),
        flags: (),
        fonts: vec![
            Cow::Borrowed(LUCIDE_FONT_BYTES),
            Cow::Borrowed(NOTO_SANS_BYTES),
        ],
        layer_settings: LayerShellSettings {
            anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
            layer: Layer::Overlay,
            margin: (0, 0, 0, 0),
            exclusive_zone: -1,
            size: None,
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            binded_output_name: None,
        },
        default_font: NOTO_SANS,
        default_text_size: iced::Pixels(14.0),
        antialiasing: true,
        virtual_keyboard_support: None,
    })?;

    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slide {
    Welcome = 0,
    Aesthetics = 1,
    DockAndNavigation = 2,
    Shortcuts = 3,
    AuraAi = 4,
    Ready = 5,
}

impl Slide {
    pub const ALL: [Slide; 6] = [
        Slide::Welcome,
        Slide::Aesthetics,
        Slide::DockAndNavigation,
        Slide::Shortcuts,
        Slide::AuraAi,
        Slide::Ready,
    ];

    pub fn next(&self) -> Option<Slide> {
        match self {
            Slide::Welcome => Some(Slide::Aesthetics),
            Slide::Aesthetics => Some(Slide::DockAndNavigation),
            Slide::DockAndNavigation => Some(Slide::Shortcuts),
            Slide::Shortcuts => Some(Slide::AuraAi),
            Slide::AuraAi => Some(Slide::Ready),
            Slide::Ready => None,
        }
    }

    pub fn prev(&self) -> Option<Slide> {
        match self {
            Slide::Welcome => None,
            Slide::Aesthetics => Some(Slide::Welcome),
            Slide::DockAndNavigation => Some(Slide::Aesthetics),
            Slide::Shortcuts => Some(Slide::DockAndNavigation),
            Slide::AuraAi => Some(Slide::Shortcuts),
            Slide::Ready => Some(Slide::AuraAi),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WelcomeLayoutPreset {
    CortenSignature,
    ClassicTaskbar,
    StudioMinimal,
    TilingPro,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutPresetSpec {
    pub panel_position: &'static str,
    pub panel_style: &'static str,
    pub panel_height: u32,
    pub show_launcher_button: bool,
    pub launcher_style: &'static str,
    pub layout_mode: &'static str,
    pub compositor_gap: i64,
    pub window_corner_radius: u16,
    pub window_border_style: &'static str,
}

impl WelcomeLayoutPreset {
    pub const ALL: [WelcomeLayoutPreset; 4] = [
        WelcomeLayoutPreset::CortenSignature,
        WelcomeLayoutPreset::ClassicTaskbar,
        WelcomeLayoutPreset::StudioMinimal,
        WelcomeLayoutPreset::TilingPro,
    ];

    pub fn spec(self) -> LayoutPresetSpec {
        match self {
            Self::CortenSignature => LayoutPresetSpec {
                panel_position: "bottom",
                panel_style: "islands",
                panel_height: 56,
                show_launcher_button: true,
                launcher_style: "startmenu",
                layout_mode: "floating",
                compositor_gap: 12,
                window_corner_radius: 10,
                window_border_style: "subtle",
            },
            Self::ClassicTaskbar => LayoutPresetSpec {
                panel_position: "bottom",
                panel_style: "flush",
                panel_height: 48,
                show_launcher_button: true,
                launcher_style: "startmenu",
                layout_mode: "floating",
                compositor_gap: 8,
                window_corner_radius: 6,
                window_border_style: "subtle",
            },
            Self::StudioMinimal => LayoutPresetSpec {
                panel_position: "top",
                panel_style: "floating",
                panel_height: 48,
                show_launcher_button: false,
                launcher_style: "spotlight",
                layout_mode: "floating",
                compositor_gap: 14,
                window_corner_radius: 12,
                window_border_style: "subtle",
            },
            Self::TilingPro => LayoutPresetSpec {
                panel_position: "top",
                panel_style: "flush",
                panel_height: 48,
                show_launcher_button: false,
                launcher_style: "spotlight",
                layout_mode: "bsp",
                compositor_gap: 6,
                window_corner_radius: 6,
                window_border_style: "copper",
            },
        }
    }

    pub fn title(self, lang: Language) -> &'static str {
        match self {
            Self::CortenSignature => lang.tr_en("Corten Signature", "Corten İmza"),
            Self::ClassicTaskbar => lang.tr_en("Classic Taskbar", "Klasik Görev Çubuğu"),
            Self::StudioMinimal => lang.tr_en("Studio Minimal", "Stüdyo Minimal"),
            Self::TilingPro => lang.tr_en("Tiling Pro", "Döşeme Pro"),
        }
    }

    pub fn description(self, lang: Language) -> &'static str {
        match self {
            Self::CortenSignature => lang.tr_en(
                "Bottom floating capsule islands, start orb & balanced window gaps.",
                "Altta yüzen kapsül adalar, başlatıcı küresi ve dengeli boşluklar.",
            ),
            Self::ClassicTaskbar => lang.tr_en(
                "Full-width bottom taskbar with familiar compact 48px layout.",
                "Alışılmış 48px tam genişlikli klasik alt görev çubuğu.",
            ),
            Self::StudioMinimal => lang.tr_en(
                "Top floating bar, Spotlight launcher & generous studio spacing.",
                "Üstte yüzen çubuk, Spotlight başlatıcı ve ferah çalışma alanı.",
            ),
            Self::TilingPro => lang.tr_en(
                "Keyboard-driven BSP auto-tiling, crisp edges & copper active rim.",
                "Klavye odaklı BSP otomatik döşeme ve bakır aktif çerçeve.",
            ),
        }
    }

    pub fn spec_badge(self) -> &'static str {
        match self {
            Self::CortenSignature => "Islands • 56px • Floating",
            Self::ClassicTaskbar => "Flush • 48px • Floating",
            Self::StudioMinimal => "Floating • Top • Spotlight",
            Self::TilingPro => "Flush • Top • BSP Tiling",
        }
    }

    pub fn icon(self) -> char {
        match self {
            Self::CortenSignature => Icon::SPARKLES,
            Self::ClassicTaskbar => Icon::LAYOUT_GRID,
            Self::StudioMinimal => Icon::LAYERS,
            Self::TilingPro => Icon::SLIDERS,
        }
    }
}

fn patch_toml_keys(component: &str, updates: Vec<(&str, toml::Value)>) {
    let Ok(path) = get_config_path(component) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut table = fs::read_to_string(&path)
        .ok()
        .and_then(|s| toml::from_str::<toml::Table>(&s).ok())
        .unwrap_or_default();
    for (k, v) in updates {
        table.insert(k.to_string(), v);
    }
    if let Ok(serialized) = toml::to_string_pretty(&table) {
        let _ = fs::write(path, serialized);
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    GoToSlide(Slide),
    NextSlide,
    PrevSlide,
    SelectPatina(PatinaVariant),
    SelectThemeMode(ThemeMode),
    SelectLanguage(Language),
    SelectLayoutPreset(WelcomeLayoutPreset),
    ToggleNaturalScrolling(bool),
    ToggleTapToClick(bool),
    ToggleNightLight(bool),
    ToggleDontShowAgain(bool),
    CompleteWelcome,
    Tick,
    KeyPressed(keyboard::Key),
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

pub struct CortenWelcomeApp {
    slide: Slide,
    theme_mode: ThemeMode,
    active_patina: PatinaVariant,
    language: Language,
    selected_preset: WelcomeLayoutPreset,
    pub natural_scrolling: bool,
    pub tap_to_click: bool,
    pub night_light: bool,
    pub dont_show_again: bool,
    anim_tick: f32,
    appearance_mgr: Option<ConfigManager<AppearanceConfig>>,
    display_mgr: Option<ConfigManager<DisplaySettingsConfig>>,
    input_mgr: Option<ConfigManager<InputSettingsConfig>>,
    appearance_dirty: bool,
    patina_dirty: bool,
    pub system_info: hardware::SystemInfo,
}

impl Default for CortenWelcomeApp {
    fn default() -> Self {
        let appearance_mgr = ConfigManager::<AppearanceConfig>::load_or_default("appearance").ok();
        let display_mgr = ConfigManager::<DisplaySettingsConfig>::load_or_default("displays").ok();
        let input_mgr = ConfigManager::<InputSettingsConfig>::load_or_default("input").ok();
        let theme_mode = appearance_mgr
            .as_ref()
            .map(|c| match c.get().theme_mode {
                ThemeModeChoice::Light => ThemeMode::Light,
                ThemeModeChoice::Dark => ThemeMode::Dark,
            })
            .unwrap_or(ThemeMode::Dark);

        let active_patina = appearance_mgr
            .as_ref()
            .map(|c| PatinaVariant::from_code(&c.get().patina))
            .unwrap_or(PatinaVariant::Rust);

        let language = appearance_mgr
            .as_ref()
            .map(|c| Language::from_code(&c.get().language))
            .unwrap_or_else(Language::detect_system);

        let night_light = display_mgr
            .as_ref()
            .map(|d| d.get().night_light)
            .unwrap_or(false);

        let natural_scrolling = input_mgr
            .as_ref()
            .map(|i| i.get().natural_scrolling)
            .unwrap_or(true);

        let tap_to_click = input_mgr
            .as_ref()
            .map(|i| i.get().tap_to_click)
            .unwrap_or(true);

        let system_info = hardware::SystemInfo::detect();

        Self {
            slide: Slide::Welcome,
            theme_mode,
            active_patina,
            language,
            selected_preset: WelcomeLayoutPreset::CortenSignature,
            natural_scrolling,
            tap_to_click,
            night_light,
            dont_show_again: true,
            anim_tick: 0.0,
            appearance_mgr,
            display_mgr,
            input_mgr,
            appearance_dirty: false,
            patina_dirty: false,
            system_info,
        }
    }
}

impl CortenWelcomeApp {
    fn save_appearance(&mut self) {
        if let Some(ref mut mgr) = self.appearance_mgr {
            let mut cfg = mgr.get().clone();
            cfg.patina = self.active_patina.code().to_string();
            if self.patina_dirty {
                let (prim, _) = self.active_patina.colors();
                cfg.accent_color = format!(
                    "#{:02X}{:02X}{:02X}",
                    (prim.r * 255.0).round() as u8,
                    (prim.g * 255.0).round() as u8,
                    (prim.b * 255.0).round() as u8
                );
            }
            cfg.language = self.language.code().to_string();
            cfg.theme_mode = match self.theme_mode {
                ThemeMode::Light => ThemeModeChoice::Light,
                ThemeMode::Dark => ThemeModeChoice::Dark,
            };
            let palette = Palette::for_mode(self.theme_mode).with_patina(self.active_patina);
            let opts = corten_theme::toolkit_bridge::ToolkitVisualOptions {
                icon_theme: (cfg.icon_theme != "auto").then_some(cfg.icon_theme.as_str()),
                cursor_theme: (cfg.cursor_theme != "auto").then_some(cfg.cursor_theme.as_str()),
                cursor_size: Some(cfg.cursor_size),
                font_family: Some(cfg.font_family.as_str()),
                font_size: Some(cfg.font_size),
            };
            let _ = corten_theme::toolkit_bridge::sync_external_toolkits_with_options(
                &palette,
                self.theme_mode,
                &opts,
            );
            let _ = mgr.update(cfg);
        }

        if let Some(ref mut mgr) = self.display_mgr {
            let mut cfg = mgr.get().clone();
            cfg.night_light = self.night_light;
            let _ = mgr.update(cfg);
        }
    }

    fn save_input(&mut self) {
        if let Some(ref mut mgr) = self.input_mgr {
            let mut cfg = mgr.get().clone();
            cfg.natural_scrolling = self.natural_scrolling;
            cfg.tap_to_click = self.tap_to_click;
            let _ = mgr.update(cfg);
        }
    }

    fn apply_layout_preset(&mut self, preset: WelcomeLayoutPreset) {
        self.selected_preset = preset;
        let spec = preset.spec();
        patch_toml_keys(
            "panel",
            vec![
                (
                    "position",
                    toml::Value::String(spec.panel_position.to_string()),
                ),
                ("style", toml::Value::String(spec.panel_style.to_string())),
                ("height", toml::Value::Integer(spec.panel_height as i64)),
                (
                    "show_launcher_button",
                    toml::Value::Boolean(spec.show_launcher_button),
                ),
            ],
        );
        patch_toml_keys(
            "launcher",
            vec![(
                "style",
                toml::Value::String(spec.launcher_style.to_string()),
            )],
        );
        patch_toml_keys(
            "compositor",
            vec![
                (
                    "layout_mode",
                    toml::Value::String(spec.layout_mode.to_string()),
                ),
                ("gap", toml::Value::Integer(spec.compositor_gap)),
            ],
        );
        if let Some(ref mut mgr) = self.appearance_mgr {
            let mut cfg = mgr.get().clone();
            cfg.window_corner_radius = spec.window_corner_radius;
            cfg.window_border_style = spec.window_border_style.to_string();
            let _ = mgr.update(cfg);
        }
    }
}

impl Application for CortenWelcomeApp {
    type Message = Message;
    type Flags = ();
    type Theme = iced::Theme;
    type Executor = iced::executor::Default;

    fn new(_flags: Self::Flags) -> (Self, Task<Self::Message>) {
        (Self::default(), Task::none())
    }

    fn namespace(&self) -> String {
        "corten-welcome".to_string()
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch(vec![
            event::listen_with(|event, _, _| match event {
                Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) => {
                    Some(Message::KeyPressed(key))
                }
                _ => None,
            }),
            iced::time::every(Duration::from_millis(100)).map(|_| Message::Tick),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {
                self.anim_tick = (self.anim_tick + 0.10) % (std::f32::consts::PI * 2.0);
            }
            Message::GoToSlide(slide) => {
                self.slide = slide;
            }
            Message::NextSlide => {
                if let Some(next) = self.slide.next() {
                    self.slide = next;
                }
            }
            Message::PrevSlide => {
                if let Some(prev) = self.slide.prev() {
                    self.slide = prev;
                }
            }
            Message::SelectPatina(patina) => {
                self.active_patina = patina;
                self.appearance_dirty = true;
                self.patina_dirty = true;
                self.save_appearance();
            }
            Message::SelectThemeMode(mode) => {
                self.theme_mode = mode;
                self.appearance_dirty = true;
                self.save_appearance();
            }
            Message::SelectLanguage(lang) => {
                self.language = lang;
                self.appearance_dirty = true;
                self.save_appearance();
            }
            Message::SelectLayoutPreset(preset) => {
                self.apply_layout_preset(preset);
            }
            Message::ToggleNaturalScrolling(val) => {
                self.natural_scrolling = val;
                self.save_input();
            }
            Message::ToggleTapToClick(val) => {
                self.tap_to_click = val;
                self.save_input();
            }
            Message::ToggleNightLight(val) => {
                self.night_light = val;
                self.appearance_dirty = true;
                self.save_appearance();
            }
            Message::ToggleDontShowAgain(val) => {
                self.dont_show_again = val;
            }
            Message::CompleteWelcome => {
                if let Some(dirs) = directories::BaseDirs::new() {
                    let flag_path = dirs.config_dir().join("corten").join(".welcome_completed");
                    if self.dont_show_again {
                        if let Some(parent) = flag_path.parent() {
                            let _ = fs::create_dir_all(parent);
                        }
                        let _ = fs::write(flag_path, b"completed\n");
                    } else {
                        let _ = fs::remove_file(flag_path);
                    }
                }
                if self.appearance_dirty {
                    self.save_appearance();
                }
                // Direct exit immediately unblocks corten-session into Stage 2!
                std::process::exit(0);
            }
            Message::KeyPressed(key) => {
                // Only use Left/Right arrow keys for slide stepping; never auto-exit on ArrowRight
                // and never bind Space/Enter globally so focused Iced buttons don't double-fire.
                match key.as_ref() {
                    keyboard::Key::Named(keyboard::key::Named::ArrowRight) => {
                        if let Some(next) = self.slide.next() {
                            self.slide = next;
                        }
                    }
                    keyboard::Key::Named(keyboard::key::Named::ArrowLeft) => {
                        if let Some(prev) = self.slide.prev() {
                            self.slide = prev;
                        }
                    }
                    _ => {}
                }
            }
            Message::LayerAction(_) => {}
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let lang = self.language;
        let palette = Palette::for_mode(self.theme_mode).with_patina(self.active_patina);
        let pulse = (self.anim_tick.sin() * 0.5 + 0.5).clamp(0.0, 1.0);

        // Header with Brand, Slide Indicator Dots, and Skip/Start button
        let logo_image = image(image::Handle::from_bytes(LOGO_PNG.to_vec()))
            .width(Length::Fixed(24.0))
            .height(Length::Fixed(24.0));

        let brand = row![
            logo_image,
            text("CORTEN")
                .size(15.0)
                .font(corten_theme::NOTO_SANS_BOLD)
                .color(palette.primary.to_iced()),
            text(lang.tr_en("• Welcome Tour", "• Hoş Geldiniz Sunumu"))
                .size(13.0)
                .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::SM)
        .align_y(Alignment::Center);

        // Interactive Slide Dots: ● ○ ○ ○ ○
        let mut dots_row = row![].spacing(Spacing::SM).align_y(Alignment::Center);
        for s in Slide::ALL {
            let is_current = self.slide == s;
            let dot = button(
                container(row![])
                    .width(Length::Fixed(if is_current { 26.0 } else { 8.0 }))
                    .height(Length::Fixed(8.0))
                    .style(move |_| {
                        let bg = if is_current {
                            palette.primary.to_iced()
                        } else {
                            contrast_tint(palette, 0.22)
                        };
                        container::Style {
                            background: Some(bg.into()),
                            border: Border {
                                radius: border::Radius::from(Radius::FULL),
                                ..Default::default()
                            },
                            ..Default::default()
                        }
                    }),
            )
            .padding(0)
            .style(|_, _| button::Style::default())
            .on_press(Message::GoToSlide(s));
            dots_row = dots_row.push(dot);
        }

        // Persistent Skip / Desktop Launch Button in Header
        let skip_button = button(
            row![
                text(lang.tr_en("Skip to Desktop", "Masaüstüne Geç"))
                    .size(12)
                    .color(palette.text_muted.to_iced()),
                text(Icon::CHEVRON_RIGHT)
                    .font(LUCIDE_FONT)
                    .size(14)
                    .color(palette.primary.to_iced()),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding([4, 12])
        .on_press(Message::CompleteWelcome)
        .style(move |_, status| {
            let bg = match status {
                button::Status::Hovered => palette.surface_hover.to_iced(),
                _ => contrast_tint(palette, 0.06),
            };
            button::Style {
                background: Some(bg.into()),
                border: Border {
                    color: Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        0.35,
                    ),
                    width: 1.0,
                    radius: border::Radius::from(Radius::MD),
                },
                ..Default::default()
            }
        });

        let presentation_header = row![
            brand,
            horizontal_space(),
            dots_row,
            horizontal_space().width(Length::Fixed(20.0)),
            skip_button,
        ]
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .padding([0.0, Spacing::SM]);

        // Main Slide Canvas
        let slide_content: Element<'_, Message> = match self.slide {
            Slide::Welcome => self.render_slide_welcome(palette, pulse),
            Slide::Aesthetics => self.render_slide_aesthetics(palette, pulse),
            Slide::DockAndNavigation => self.render_slide_dock(palette),
            Slide::Shortcuts => self.render_slide_shortcuts(palette),
            Slide::AuraAi => self.render_slide_aura_ai(palette),
            Slide::Ready => self.render_slide_ready(palette, pulse),
        };

        // Bottom Action Bar
        let prev_btn: Element<'_, Message> = if self.slide != Slide::Welcome {
            button(
                row![
                    text("←")
                        .size(14)
                        .font(corten_theme::NOTO_SANS_BOLD)
                        .color(palette.text_muted.to_iced()),
                    text(lang.tr_en("Previous Slide", "Önceki Slayt"))
                        .size(13)
                        .color(palette.text_primary.to_iced()),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([Spacing::SM, Spacing::MD])
            .on_press(Message::PrevSlide)
            .style(move |_, status| {
                let bg = match status {
                    button::Status::Hovered => palette.surface_hover.to_iced(),
                    _ => contrast_tint(palette, 0.05),
                };
                button::Style {
                    background: Some(bg.into()),
                    border: Border {
                        color: contrast_tint(palette, 0.12),
                        width: 1.0,
                        radius: border::Radius::from(Radius::MD),
                    },
                    ..Default::default()
                }
            })
            .into()
        } else {
            horizontal_space().width(Length::Fixed(100.0)).into()
        };

        let dont_show_box = button(
            row![
                container(
                    container(row![])
                        .width(Length::Fixed(10.0))
                        .height(Length::Fixed(10.0))
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(if self.dont_show_again {
                                Color::WHITE
                            } else {
                                contrast_tint(palette, 0.4)
                            })),
                            border: iced::Border {
                                radius: iced::border::Radius::from(Radius::FULL),
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                )
                .width(Length::Fixed(28.0))
                .height(Length::Fixed(16.0))
                .padding(3)
                .align_x(if self.dont_show_again {
                    iced::alignment::Horizontal::Right
                } else {
                    iced::alignment::Horizontal::Left
                })
                .align_y(iced::alignment::Vertical::Center)
                .style(move |_| container::Style {
                    background: Some(iced::Background::Color(if self.dont_show_again {
                        palette.primary.to_iced()
                    } else {
                        contrast_tint(palette, 0.12)
                    })),
                    border: iced::Border {
                        radius: iced::border::Radius::from(Radius::FULL),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                text(lang.tr_en(
                    "Don't show this welcome tour again",
                    "Bu sunumu bir daha gösterme",
                ))
                .size(12)
                .color(if self.dont_show_again {
                    palette.text_primary.to_iced()
                } else {
                    palette.text_muted.to_iced()
                }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(0)
        .style(|_, _| button::Style::default())
        .on_press(Message::ToggleDontShowAgain(!self.dont_show_again));

        // On the final slide (Slide::Ready), keep the bottom-right slot as a passive indicator
        // so rapid clicks on Next never accidentally close the wizard before the user
        // reads the final screen and clicks the central Start Desktop button.
        let next_btn: Element<'_, Message> = if self.slide == Slide::Ready {
            container(
                row![
                    text(Icon::CHECK)
                        .font(LUCIDE_FONT)
                        .size(14)
                        .color(palette.primary.to_iced()),
                    text(lang.tr_en("Final Step", "Son Adım"))
                        .size(13)
                        .color(palette.text_muted.to_iced()),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([Spacing::SM + 2.0, Spacing::LG])
            .style(move |_| container::Style {
                background: Some(contrast_tint(palette, 0.04).into()),
                border: Border {
                    color: contrast_tint(palette, 0.10),
                    width: 1.0,
                    radius: border::Radius::from(Radius::MD),
                },
                ..Default::default()
            })
            .into()
        } else {
            button(
                row![
                    text(lang.tr_en("Next Slide", "Sonraki Slayt"))
                        .size(14)
                        .font(corten_theme::NOTO_SANS_SEMIBOLD)
                        .color(palette.on_primary().to_iced()),
                    text(Icon::CHEVRON_RIGHT)
                        .font(LUCIDE_FONT)
                        .size(15)
                        .color(palette.on_primary().to_iced()),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([Spacing::SM + 2.0, Spacing::LG])
            .on_press(Message::NextSlide)
            .style(move |_, status| {
                let bg = match status {
                    button::Status::Hovered => palette.primary_hover.to_iced(),
                    _ => palette.primary.to_iced(),
                };
                button::Style {
                    background: Some(bg.into()),
                    border: Border {
                        radius: border::Radius::from(Radius::MD),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            })
            .into()
        };

        let action_bar = row![
            prev_btn,
            horizontal_space(),
            dont_show_box,
            horizontal_space(),
            next_btn
        ]
        .width(Length::Fill)
        .align_y(Alignment::Center);

        // Keynote Presentation Theater Stage
        let is_dark_mode = self.theme_mode == ThemeMode::Dark;
        let stage_card = container(
            column![
                presentation_header,
                vertical_space().height(Spacing::MD),
                container(slide_content)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
                vertical_space().height(Spacing::MD),
                action_bar,
            ]
            .spacing(Spacing::XS)
            .width(Length::Fixed(960.0))
            .height(Length::Fixed(600.0)),
        )
        .padding(Spacing::LG)
        .style(move |_| {
            let border_glow = 0.35 + 0.20 * pulse;
            container::Style {
                background: Some(
                    if is_dark_mode {
                        Color::from_rgba(0.08, 0.09, 0.12, 0.96)
                    } else {
                        Color::from_rgba(0.96, 0.97, 0.98, 0.97)
                    }
                    .into(),
                ),
                border: Border {
                    color: Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        border_glow,
                    ),
                    width: 1.5,
                    radius: border::Radius::from(Radius::LG),
                },
                ..Default::default()
            }
        });

        // Full Screen Dark Backdrop
        container(stage_card)
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Color::from_rgba(0.03, 0.04, 0.05, 0.98).into()),
                ..Default::default()
            })
            .into()
    }
}

impl CortenWelcomeApp {
    // --- Slide 1: Welcome ---
    fn render_slide_welcome(&self, palette: Palette, pulse: f32) -> Element<'_, Message> {
        let lang = self.language;
        let emblem_glow_alpha = 0.10 + 0.15 * pulse;
        let emblem_border_alpha = 0.45 + 0.45 * pulse;

        let emblem = container(
            image(image::Handle::from_bytes(LOGO_PNG.to_vec()))
                .width(Length::Fixed(72.0))
                .height(Length::Fixed(72.0)),
        )
        .padding(Spacing::MD)
        .style(move |_| container::Style {
            background: Some(
                Color::from_rgba(
                    palette.primary.r,
                    palette.primary.g,
                    palette.primary.b,
                    emblem_glow_alpha,
                )
                .into(),
            ),
            border: Border {
                color: Color::from_rgba(
                    palette.primary.r,
                    palette.primary.g,
                    palette.primary.b,
                    emblem_border_alpha,
                ),
                width: 1.5 + 1.0 * pulse,
                radius: border::Radius::from(24.0),
            },
            ..Default::default()
        });

        let feature_pill = |icon_char: char, title: &'static str, desc: &'static str| {
            container(
                column![
                    row![
                        text(icon_char)
                            .font(LUCIDE_FONT)
                            .size(18)
                            .color(palette.primary.to_iced()),
                        text(title)
                            .size(Typography::TITLE_SM)
                            .font(corten_theme::NOTO_SANS_SEMIBOLD)
                            .color(palette.text_primary.to_iced()),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    text(desc).size(11).color(palette.text_muted.to_iced()),
                ]
                .spacing(4),
            )
            .width(Length::FillPortion(1))
            .padding(Spacing::MD)
            .style(move |_| container::Style {
                background: Some(contrast_tint(palette, 0.04).into()),
                border: Border {
                    color: contrast_tint(palette, 0.08),
                    width: 1.0,
                    radius: border::Radius::from(Radius::MD),
                },
                ..Default::default()
            })
        };

        let hw_badge = |label: &'static str, val: &str| {
            row![
                text(label).size(11).color(palette.text_muted.to_iced()),
                text(val.to_string())
                    .size(11)
                    .font(corten_theme::NOTO_SANS_SEMIBOLD)
                    .color(palette.primary.to_iced()),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
        };

        let hardware_bar = container(
            row![
                text(Icon::MONITOR)
                    .font(LUCIDE_FONT)
                    .size(13)
                    .color(palette.primary.to_iced()),
                hw_badge(lang.tr_en("CPU:", "İşlemci:"), &self.system_info.cpu),
                text("•").size(10).color(palette.text_muted.to_iced()),
                hw_badge(lang.tr_en("Memory:", "Bellek:"), &self.system_info.ram),
                text("•").size(10).color(palette.text_muted.to_iced()),
                hw_badge(lang.tr_en("GPU:", "Grafik:"), &self.system_info.gpu),
                text("•").size(10).color(palette.text_muted.to_iced()),
                hw_badge(lang.tr_en("Kernel:", "Çekirdek:"), &self.system_info.kernel),
            ]
            .spacing(Spacing::SM)
            .align_y(Alignment::Center),
        )
        .padding([Spacing::XS, Spacing::MD])
        .style(move |_| container::Style {
            background: Some(contrast_tint(palette, 0.03).into()),
            border: Border {
                color: contrast_tint(palette, 0.06),
                width: 1.0,
                radius: border::Radius::from(Radius::FULL),
            },
            ..Default::default()
        });

        column![
            emblem,
            vertical_space().height(Spacing::SM),
            text(lang.tr_en("Welcome to Corten Desktop", "Corten Masaüstüne Hoş Geldiniz"))
                .size(28)
                .font(corten_theme::NOTO_SANS_BOLD)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Built from scratch with Pure Rust and Wayland for minimalist industrial elegance and uncompromised performance.",
                "Saf Rust ve Wayland mimarisiyle sıfırdan inşa edilmiş, minimalist endüstriyel zarafet ve ödün vermeyen performans.",
            ))
            .size(Typography::BODY)
            .color(palette.text_muted.to_iced()),
            vertical_space().height(Spacing::MD),
            row![
                feature_pill(
                    Icon::CPU,
                    lang.tr_en("Pure Rust & DRM/KMS", "Saf Rust & DRM/KMS"),
                    lang.tr_en(
                        "Ultra-low latency directly on GPU hardware with zero bloat.",
                        "Doğrudan GPU donanımı üzerinde ultra düşük gecikme ve sıfır hantallık.",
                    ),
                ),
                feature_pill(
                    Icon::SUN,
                    "Corten Patina",
                    lang.tr_en(
                        "Forged steel, warm copper accents, and deep smoked acrylic glass layers.",
                        "Dövme çelik, sıcak bakır ve derin füme akrilik cam katmanları.",
                    ),
                ),
                feature_pill(
                    Icon::SHIELD,
                    lang.tr_en("Local Security", "Yerel Güvenlik"),
                    lang.tr_en(
                        "Zero telemetry and a local-first AI protection layer running on-device.",
                        "Sıfır telemetri ve arka planda çalışan yapay zeka koruma kalkanı.",
                    ),
                ),
            ]
            .spacing(Spacing::MD)
            .width(Length::Fill),
            vertical_space().height(Spacing::SM),
            hardware_bar,
        ]
        .spacing(Spacing::XS)
        .align_x(Alignment::Center)
        .into()
    }

    // --- Slide 2: Aesthetics & Live Configuration ---
    fn render_slide_aesthetics(&self, palette: Palette, pulse: f32) -> Element<'_, Message> {
        let lang = self.language;
        // 4 Patina Variants: Rust, Verdigris, Titanium, Molten
        let mut patina_cards_row = row![].spacing(Spacing::SM).width(Length::Fill);

        for p in PatinaVariant::ALL {
            let is_selected = self.active_patina == p;
            let (prim_c, _) = p.colors();

            let title_text = match p {
                PatinaVariant::Rust => "Corten Rust",
                PatinaVariant::Verdigris => "Patina Verdigris",
                PatinaVariant::Titanium => "Forged Titanium",
                PatinaVariant::Molten => "Molten Gold",
            };

            let subtitle_text = match p {
                PatinaVariant::Rust => lang.tr_en("Rust & Glowing Amber", "Pas & Akkor Kehribar"),
                PatinaVariant::Verdigris => {
                    lang.tr_en("Emerald & Oxide Green", "Zümrüt & Oksit Yeşil")
                }
                PatinaVariant::Titanium => {
                    lang.tr_en("Titanium & Silver Steel", "Titanyum & Gümüş Çelik")
                }
                PatinaVariant::Molten => lang.tr_en("Molten & Warm Gold", "Erimiş & Sıcak Altın"),
            };

            let card_border_color = if is_selected {
                Color::from_rgba(prim_c.r, prim_c.g, prim_c.b, 0.8 + 0.2 * pulse)
            } else {
                contrast_tint(palette, 0.08)
            };

            let card_bg = if is_selected {
                Color::from_rgba(prim_c.r, prim_c.g, prim_c.b, 0.16)
            } else {
                contrast_tint(palette, 0.03)
            };

            let status_badge = if is_selected {
                text(lang.tr_en("✓ Active", "✓ Aktif"))
                    .size(11)
                    .font(corten_theme::NOTO_SANS_BOLD)
                    .color(prim_c.to_iced())
            } else {
                text(lang.tr_en("Select", "Seç"))
                    .size(11)
                    .color(palette.text_muted.to_iced())
            };

            let swatch = container(row![])
                .width(Length::Fixed(18.0))
                .height(Length::Fixed(18.0))
                .style(move |_| container::Style {
                    background: Some(prim_c.to_iced().into()),
                    border: Border {
                        radius: border::Radius::from(9.0),
                        color: Color::WHITE,
                        width: if is_selected { 1.5 } else { 0.0 },
                    },
                    ..Default::default()
                });

            let card = button(
                container(
                    column![
                        row![swatch, horizontal_space(), status_badge].align_y(Alignment::Center),
                        vertical_space().height(Spacing::XS),
                        text(title_text)
                            .size(13)
                            .font(corten_theme::NOTO_SANS_BOLD)
                            .color(palette.text_primary.to_iced()),
                        text(subtitle_text)
                            .size(11)
                            .color(palette.text_muted.to_iced()),
                    ]
                    .spacing(2),
                )
                .padding(Spacing::SM + 2.0)
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(card_bg.into()),
                    border: Border {
                        color: card_border_color,
                        width: if is_selected { 1.5 } else { 1.0 },
                        radius: border::Radius::from(Radius::MD),
                    },
                    ..Default::default()
                }),
            )
            .padding(0)
            .width(Length::FillPortion(1))
            .style(|_, _| button::Style::default())
            .on_press(Message::SelectPatina(p));

            patina_cards_row = patina_cards_row.push(card);
        }

        // Symmetrical 3-column Quick Controls Row: Theme Mode | Language | Night Light
        let seg_btn = |is_sel: bool, label: &'static str, icon_opt: Option<char>, msg: Message| {
            let mut content = row![].spacing(6).align_y(Alignment::Center);
            if let Some(ic) = icon_opt {
                content = content.push(text(ic).font(LUCIDE_FONT).size(14).color(if is_sel {
                    palette.primary.to_iced()
                } else {
                    palette.text_muted.to_iced()
                }));
            }
            content = content.push(
                text(label)
                    .size(12)
                    .font(if is_sel {
                        corten_theme::NOTO_SANS_BOLD
                    } else {
                        corten_theme::NOTO_SANS_MEDIUM
                    })
                    .color(if is_sel {
                        palette.primary.to_iced()
                    } else {
                        palette.text_primary.to_iced()
                    }),
            );

            button(
                container(content)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
            )
            .width(Length::FillPortion(1))
            .height(Length::Fixed(36.0))
            .padding([0, 8])
            .on_press(msg)
            .style(move |_, status| {
                let bg = if is_sel {
                    Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        0.16,
                    )
                } else {
                    match status {
                        button::Status::Hovered => palette.surface_hover.to_iced(),
                        _ => contrast_tint(palette, 0.04),
                    }
                };
                button::Style {
                    background: Some(bg.into()),
                    border: Border {
                        color: if is_sel {
                            palette.primary.to_iced()
                        } else {
                            contrast_tint(palette, 0.10)
                        },
                        width: 1.0,
                        radius: border::Radius::from(Radius::SM),
                    },
                    ..Default::default()
                }
            })
        };

        let mode_row = row![
            make_oobe_setup_card(
                lang.tr_en("Theme Mode", "Tema Modu"),
                row![
                    seg_btn(
                        self.theme_mode == ThemeMode::Dark,
                        lang.tr_en("Dark", "Koyu"),
                        Some(Icon::MOON),
                        Message::SelectThemeMode(ThemeMode::Dark),
                    ),
                    seg_btn(
                        self.theme_mode == ThemeMode::Light,
                        lang.tr_en("Light", "Açık"),
                        Some(Icon::SUN),
                        Message::SelectThemeMode(ThemeMode::Light),
                    ),
                ]
                .spacing(Spacing::XS)
                .width(Length::Fill)
                .into(),
                palette,
            ),
            make_oobe_setup_card(
                lang.tr_en("System Language", "Sistem Dili"),
                row![
                    seg_btn(
                        self.language == Language::En,
                        "English",
                        Some(Icon::GLOBE),
                        Message::SelectLanguage(Language::En),
                    ),
                    seg_btn(
                        self.language == Language::Tr,
                        "Türkçe",
                        Some(Icon::GLOBE),
                        Message::SelectLanguage(Language::Tr),
                    ),
                ]
                .spacing(Spacing::XS)
                .width(Length::Fill)
                .into(),
                palette,
            ),
            make_oobe_setup_card(
                lang.tr_en("Night Light Filter", "Gece Işığı Filtresi"),
                row![
                    seg_btn(
                        !self.night_light,
                        lang.tr_en("Off", "Kapalı"),
                        None,
                        Message::ToggleNightLight(false),
                    ),
                    seg_btn(
                        self.night_light,
                        lang.tr_en("Warm", "Sıcak"),
                        Some(Icon::SUN),
                        Message::ToggleNightLight(true),
                    ),
                ]
                .spacing(Spacing::XS)
                .width(Length::Fill)
                .into(),
                palette,
            ),
        ]
        .spacing(Spacing::MD)
        .align_y(Alignment::Center)
        .width(Length::Fill);

        // Feature preview notes
        let preview_note = container(
            row![
                text(Icon::CHECK)
                    .font(LUCIDE_FONT)
                    .size(16)
                    .color(palette.primary.to_iced()),
                text(lang.tr_en(
                    "Your selected patina palette and theme mode apply immediately and save across all desktop components.",
                    "Seçtiğiniz renk paleti ve tema modu anında uygulanır ve tüm masaüstü bileşenlerine kaydedilir.",
                ))
                .size(12)
                .color(palette.text_muted.to_iced()),
            ]
            .spacing(Spacing::SM)
            .align_y(Alignment::Center),
        )
        .padding(Spacing::SM)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Color::from_rgba(palette.primary.r, palette.primary.g, palette.primary.b, 0.08).into()),
            border: Border {
                color: Color::from_rgba(palette.primary.r, palette.primary.g, palette.primary.b, 0.25),
                width: 1.0,
                radius: border::Radius::from(Radius::SM),
            },
            ..Default::default()
        });

        column![
            text(lang.tr_en(
                "Personalization & Theme Design",
                "Kişiselleştirme ve Tasarım Seçimi",
            ))
            .size(26)
            .font(corten_theme::NOTO_SANS_BOLD)
            .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Define your desktop's visual identity; window borders, dock highlights, and menus update live:",
                "Masaüstünüzün görsel kimliğini belirleyin; pencere kenarları, dock vurguları ve menüler anında güncellenir:",
            ))
            .size(Typography::BODY)
            .color(palette.text_muted.to_iced()),
            vertical_space().height(Spacing::SM),
            text(lang.tr_en("1. Patina Metallic Accent", "1. Patina Metalik Vurgu Rengi"))
                .size(13)
                .font(corten_theme::NOTO_SANS_SEMIBOLD)
                .color(palette.primary.to_iced()),
            patina_cards_row,
            vertical_space().height(Spacing::SM),
            text(lang.tr_en(
                "2. Appearance Mode & Display Comfort",
                "2. Arayüz Modu & Ekran Konforu",
            ))
            .size(13)
            .font(corten_theme::NOTO_SANS_SEMIBOLD)
            .color(palette.primary.to_iced()),
            mode_row,
            vertical_space().height(Spacing::SM),
            preview_note,
        ]
        .spacing(Spacing::XS)
        .align_x(Alignment::Start)
        .width(Length::Fill)
        .into()
    }

    // --- Slide 3: 30s Quick Layout & Ergonomics Setup ---
    fn render_slide_dock(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.language;

        let preset_card = |preset: WelcomeLayoutPreset| {
            let is_sel = self.selected_preset == preset;
            let icon_box = container(
                text(preset.icon())
                    .font(LUCIDE_FONT)
                    .size(16)
                    .color(palette.primary.to_iced()),
            )
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(move |_| container::Style {
                background: Some(
                    Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        0.14,
                    )
                    .into(),
                ),
                border: Border {
                    color: Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        if is_sel { 0.45 } else { 0.25 },
                    ),
                    width: 1.0,
                    radius: border::Radius::from(Radius::SM),
                },
                ..Default::default()
            });

            let status_pill = container(
                text(if is_sel {
                    lang.tr_en("✓ Active", "✓ Aktif")
                } else {
                    lang.tr_en("Select", "Seç")
                })
                .size(10)
                .font(corten_theme::NOTO_SANS_BOLD)
                .color(if is_sel {
                    palette.primary.to_iced()
                } else {
                    palette.text_muted.to_iced()
                }),
            )
            .padding([2, 8])
            .style(move |_| container::Style {
                background: Some(
                    if is_sel {
                        Color::from_rgba(
                            palette.primary.r,
                            palette.primary.g,
                            palette.primary.b,
                            0.16,
                        )
                    } else {
                        contrast_tint(palette, 0.05)
                    }
                    .into(),
                ),
                border: Border {
                    radius: border::Radius::from(Radius::FULL),
                    ..Default::default()
                },
                ..Default::default()
            });

            let spec_pill = container(
                text(preset.spec_badge())
                    .size(10)
                    .color(palette.text_muted.to_iced()),
            )
            .padding([2, 8])
            .style(move |_| container::Style {
                background: Some(contrast_tint(palette, 0.04).into()),
                border: Border {
                    color: contrast_tint(palette, 0.08),
                    width: 1.0,
                    radius: border::Radius::from(Radius::FULL),
                },
                ..Default::default()
            });

            button(
                container(
                    column![
                        row![
                            icon_box,
                            text(preset.title(lang))
                                .size(14)
                                .font(corten_theme::NOTO_SANS_BOLD)
                                .color(palette.text_primary.to_iced()),
                            horizontal_space(),
                            status_pill,
                        ]
                        .spacing(Spacing::SM)
                        .align_y(Alignment::Center),
                        text(preset.description(lang))
                            .size(11)
                            .color(palette.text_muted.to_iced()),
                        spec_pill,
                    ]
                    .spacing(Spacing::XS),
                )
                .width(Length::Fill)
                .height(Length::Fixed(104.0))
                .padding(Spacing::MD)
                .style(move |_| container::Style {
                    background: Some(
                        if is_sel {
                            Color::from_rgba(
                                palette.primary.r,
                                palette.primary.g,
                                palette.primary.b,
                                0.12,
                            )
                        } else {
                            contrast_tint(palette, 0.03)
                        }
                        .into(),
                    ),
                    border: Border {
                        color: if is_sel {
                            palette.primary.to_iced()
                        } else {
                            contrast_tint(palette, 0.09)
                        },
                        width: if is_sel { 1.5 } else { 1.0 },
                        radius: border::Radius::from(Radius::MD),
                    },
                    ..Default::default()
                }),
            )
            .padding(0)
            .width(Length::FillPortion(1))
            .style(|_, _| button::Style::default())
            .on_press(Message::SelectLayoutPreset(preset))
        };

        let ergo_toggle = |icon_char: char,
                           title: &'static str,
                           subtitle: &'static str,
                           enabled: bool,
                           msg: Message| {
            let icon_box = container(
                text(icon_char)
                    .font(LUCIDE_FONT)
                    .size(14)
                    .color(palette.primary.to_iced()),
            )
            .width(Length::Fixed(28.0))
            .height(Length::Fixed(28.0))
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(move |_| container::Style {
                background: Some(contrast_tint(palette, 0.05).into()),
                border: Border {
                    radius: border::Radius::from(Radius::SM),
                    ..Default::default()
                },
                ..Default::default()
            });

            let state_badge = container(
                text(if enabled {
                    lang.tr_en("ON", "AÇIK")
                } else {
                    lang.tr_en("OFF", "KAPALI")
                })
                .size(10)
                .font(corten_theme::NOTO_SANS_BOLD)
                .color(if enabled {
                    palette.on_primary().to_iced()
                } else {
                    palette.text_muted.to_iced()
                }),
            )
            .padding([3, 10])
            .style(move |_| container::Style {
                background: Some(
                    if enabled {
                        palette.primary.to_iced()
                    } else {
                        contrast_tint(palette, 0.08)
                    }
                    .into(),
                ),
                border: Border {
                    radius: border::Radius::from(Radius::FULL),
                    ..Default::default()
                },
                ..Default::default()
            });

            button(
                container(
                    row![
                        icon_box,
                        column![
                            text(title)
                                .size(13)
                                .font(corten_theme::NOTO_SANS_SEMIBOLD)
                                .color(palette.text_primary.to_iced()),
                            text(subtitle).size(11).color(palette.text_muted.to_iced()),
                        ]
                        .spacing(2)
                        .width(Length::Fill),
                        state_badge,
                    ]
                    .spacing(Spacing::SM)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([Spacing::SM, Spacing::MD])
                .style(move |_| container::Style {
                    background: Some(contrast_tint(palette, 0.03).into()),
                    border: Border {
                        color: if enabled {
                            Color::from_rgba(
                                palette.primary.r,
                                palette.primary.g,
                                palette.primary.b,
                                0.35,
                            )
                        } else {
                            contrast_tint(palette, 0.08)
                        },
                        width: 1.0,
                        radius: border::Radius::from(Radius::MD),
                    },
                    ..Default::default()
                }),
            )
            .padding(0)
            .width(Length::FillPortion(1))
            .style(|_, _| button::Style::default())
            .on_press(msg)
        };

        column![
            text(lang.tr_en(
                "30-Second Workspace & Input Setup",
                "30 Saniyelik Masaüstü & Giriş Kurulumu",
            ))
            .size(24)
            .font(corten_theme::NOTO_SANS_BOLD)
            .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Pick your starting desktop workflow preset and touchpad ergonomics (all live-synced to Settings):",
                "Başlangıç masaüstü düzeninizi ve dokunmatik yüzey tercihlerinizi seçin (Ayarlar'a anında işlenir):",
            ))
            .size(13)
            .color(palette.text_muted.to_iced()),
            vertical_space().height(Spacing::XS),
            row![
                preset_card(WelcomeLayoutPreset::CortenSignature),
                preset_card(WelcomeLayoutPreset::ClassicTaskbar),
            ]
            .spacing(Spacing::MD)
            .width(Length::Fill),
            row![
                preset_card(WelcomeLayoutPreset::StudioMinimal),
                preset_card(WelcomeLayoutPreset::TilingPro),
            ]
            .spacing(Spacing::MD)
            .width(Length::Fill),
            vertical_space().height(Spacing::XS),
            row![
                ergo_toggle(
                    Icon::ARROW_UP,
                    lang.tr_en("Natural Scrolling", "Doğal Kaydırma"),
                    lang.tr_en(
                        "Content moves in finger direction",
                        "İçerik parmak yönünde kayar",
                    ),
                    self.natural_scrolling,
                    Message::ToggleNaturalScrolling(!self.natural_scrolling),
                ),
                ergo_toggle(
                    Icon::SLIDERS,
                    lang.tr_en("Tap-to-Click", "Dokunarak Tıklama"),
                    lang.tr_en(
                        "Light touchpad tap triggers left click",
                        "Hafif dokunuşla sol tıklama",
                    ),
                    self.tap_to_click,
                    Message::ToggleTapToClick(!self.tap_to_click),
                ),
            ]
            .spacing(Spacing::MD)
            .width(Length::Fill),
        ]
        .spacing(Spacing::SM)
        .align_x(Alignment::Start)
        .width(Length::Fill)
        .into()
    }

    // --- Slide 4: Shortcuts ---
    fn render_slide_shortcuts(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.language;
        let shortcut_tile = |key: &'static str, desc: &'static str| {
            container(
                row![
                    container(
                        text(key)
                            .size(12)
                            .font(corten_theme::NOTO_SANS_BOLD)
                            .color(palette.primary.to_iced())
                    )
                    .padding([4, 10])
                    .style(move |_| container::Style {
                        background: Some(
                            Color::from_rgba(
                                palette.primary.r,
                                palette.primary.g,
                                palette.primary.b,
                                0.14
                            )
                            .into()
                        ),
                        border: Border {
                            color: palette.primary.to_iced(),
                            width: 1.0,
                            radius: border::Radius::from(Radius::SM),
                        },
                        ..Default::default()
                    }),
                    text(desc).size(13).color(palette.text_primary.to_iced()),
                ]
                .spacing(Spacing::MD)
                .align_y(Alignment::Center),
            )
            .width(Length::FillPortion(1))
            .padding(Spacing::MD)
            .style(move |_| container::Style {
                background: Some(contrast_tint(palette, 0.04).into()),
                border: Border {
                    color: contrast_tint(palette, 0.08),
                    width: 1.0,
                    radius: border::Radius::from(Radius::MD),
                },
                ..Default::default()
            })
        };

        column![
            text(lang.tr_en(
                "Lightning-Fast Keyboard Workflow",
                "Işık Hızında Klavye İş Akışı",
            ))
            .size(26)
            .font(corten_theme::NOTO_SANS_BOLD)
            .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Essential shortcuts to control the entire desktop without leaving your keyboard:",
                "Elinizi klavyeden kaldırmadan tüm sistemi yönetmenizi sağlayan temel kısayollar:",
            ))
            .size(Typography::BODY)
            .color(palette.text_muted.to_iced()),
            vertical_space().height(Spacing::SM),
            row![
                shortcut_tile(
                    "Super + Space",
                    lang.tr_en("Spotlight Launcher & Search", "Spotlight Başlatıcı & Arama"),
                ),
                shortcut_tile(
                    "Super + Return",
                    lang.tr_en("Fast GPU Terminal", "Hızlı GPU Terminal (Alacritty)"),
                ),
            ]
            .spacing(Spacing::MD),
            row![
                shortcut_tile(
                    "Super + E",
                    lang.tr_en("Corten File Manager", "Corten Dosya Gezgini"),
                ),
                shortcut_tile(
                    "Alt + Tab",
                    lang.tr_en("Acrylic Window Switcher", "Akrilik Pencere Değiştirici"),
                ),
            ]
            .spacing(Spacing::MD),
            row![
                shortcut_tile("Super + N", lang.tr_en("Quick Notes", "Hızlı Not Defteri"),),
                shortcut_tile(
                    "Super + Q",
                    lang.tr_en("Close Active Window", "Aktif Pencereyi Kapat"),
                ),
            ]
            .spacing(Spacing::MD),
        ]
        .spacing(Spacing::SM)
        .align_x(Alignment::Start)
        .width(Length::Fill)
        .into()
    }

    // --- Slide 5: AURA-CORE Local AI & Security ---
    fn render_slide_aura_ai(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.language;
        let card = |icon_char: char, title: &'static str, desc: &'static str| {
            container(
                row![
                    container(
                        text(icon_char)
                            .font(LUCIDE_FONT)
                            .size(22)
                            .color(palette.primary.to_iced())
                    )
                    .padding(Spacing::MD)
                    .style(move |_| container::Style {
                        background: Some(
                            Color::from_rgba(
                                palette.primary.r,
                                palette.primary.g,
                                palette.primary.b,
                                0.12,
                            )
                            .into(),
                        ),
                        border: Border {
                            color: Color::from_rgba(
                                palette.primary.r,
                                palette.primary.g,
                                palette.primary.b,
                                0.35,
                            ),
                            width: 1.0,
                            radius: border::Radius::from(Radius::MD),
                        },
                        ..Default::default()
                    }),
                    column![
                        text(title)
                            .size(Typography::TITLE_SM)
                            .font(corten_theme::NOTO_SANS_SEMIBOLD)
                            .color(palette.text_primary.to_iced()),
                        text(desc).size(12).color(palette.text_muted.to_iced()),
                    ]
                    .spacing(3),
                ]
                .spacing(Spacing::MD)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Spacing::MD)
            .style(move |_| container::Style {
                background: Some(contrast_tint(palette, 0.04).into()),
                border: Border {
                    color: contrast_tint(palette, 0.08),
                    width: 1.0,
                    radius: border::Radius::from(Radius::MD),
                },
                ..Default::default()
            })
        };

        column![
            text(lang.tr_en("Local Assistant & Security", "Yerel Asistan ve Güvenlik"))
                .size(26)
                .font(corten_theme::NOTO_SANS_BOLD)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Pure Rust AI engine running directly on your hardware with zero external cloud or Python dependencies:",
                "Harici bulut veya Python bağımlılığı olmadan tamamen cihazınızda çalışan Saf Rust yapay zekâ motoru:",
            ))
            .size(Typography::BODY)
            .color(palette.text_muted.to_iced()),
            vertical_space().height(Spacing::SM),
            card(
                Icon::CPU,
                lang.tr_en(
                    "Pure Rust Agentic AI & Local Vector Search (Super + Alt + Space)",
                    "Saf Rust Ajanik Yapay Zeka & Yerel Vektör Arama (Super + Alt + Space)",
                ),
                lang.tr_en(
                    "Local agentic inference via AURA-CORE and long-term WAL-backed vector memory with codebase RAG via corten-vector.",
                    "AURA-CORE ile yerel ajanik çıkarım, corten-vector ile WAL kalıcılıklı uzun süreli hafıza ve kod tabanı RAG araması.",
                ),
            ),
            card(
                Icon::TERMINAL,
                lang.tr_en(
                    "20 Built-in Desktop & DevOps Tools (ReAct Agent)",
                    "20 Yerleşik Masaüstü & DevOps Aracı (ReAct Ajanı)",
                ),
                lang.tr_en(
                    "Multi-step Thought -> Action -> Observation loop for windows, workspaces, audio, brightness, Git, and process management.",
                    "Çok adımlı Thought -> Action -> Observation döngüsüyle pencere, çalışma alanı, ses, parlaklık, Git ve süreç yönetimi.",
                ),
            ),
            card(
                Icon::SHIELD,
                lang.tr_en(
                    "HITL Approval Gate & Audit Log",
                    "HITL (İnsan Onaylı) Güvenlik Kapısı & Denetim İzi",
                ),
                lang.tr_en(
                    "Destructive or privileged commands never run automatically; they require explicit approval and are logged to hitl_audit.log.",
                    "Yıkıcı veya kritik işlemler asla otomatik çalıştırılmaz; onayınıza sunulur ve hitl_audit.log dosyasına kaydedilir.",
                ),
            ),
        ]
        .spacing(Spacing::SM)
        .align_x(Alignment::Start)
        .width(Length::Fill)
        .into()
    }

    // --- Slide 6: Ready ---
    fn render_slide_ready(&self, palette: Palette, pulse: f32) -> Element<'_, Message> {
        let lang = self.language;
        let emblem_glow_alpha = 0.12 + 0.18 * pulse;
        let emblem_border_alpha = 0.50 + 0.50 * pulse;

        let emblem = container(
            image(image::Handle::from_bytes(LOGO_PNG.to_vec()))
                .width(Length::Fixed(84.0))
                .height(Length::Fixed(84.0)),
        )
        .padding(Spacing::LG)
        .style(move |_| container::Style {
            background: Some(
                Color::from_rgba(
                    palette.primary.r,
                    palette.primary.g,
                    palette.primary.b,
                    emblem_glow_alpha,
                )
                .into(),
            ),
            border: Border {
                color: Color::from_rgba(
                    palette.primary.r,
                    palette.primary.g,
                    palette.primary.b,
                    emblem_border_alpha,
                ),
                width: 2.0 + 1.0 * pulse,
                radius: border::Radius::from(32.0),
            },
            ..Default::default()
        });

        column![
            emblem,
            vertical_space().height(Spacing::SM),
            text(lang.tr_en("You Are All Set!", "Artık Hazırsınız!"))
                .size(30)
                .font(corten_theme::NOTO_SANS_BOLD)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Your Corten Desktop environment is configured and ready across all components.",
                "Corten Masaüstü ortamınız tüm bileşenleriyle kullanıma hazır.",
            ))
            .size(15)
            .color(palette.text_muted.to_iced()),
            text(lang.tr_en(
                "Click the button below to launch directly into your desktop.",
                "Aşağıdaki butona tıklayarak doğrudan masaüstünüze geçiş yapabilirsiniz.",
            ))
            .size(13)
            .color(palette.primary.to_iced()),
            vertical_space().height(Spacing::MD),
            button(
                row![
                    text(lang.tr_en("Launch Desktop", "Masaüstünü Başlat"))
                        .size(16)
                        .font(corten_theme::NOTO_SANS_BOLD)
                        .color(palette.on_primary().to_iced()),
                    text("→").size(18).color(palette.on_primary().to_iced()),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([Spacing::MD, Spacing::XL])
            .on_press(Message::CompleteWelcome)
            .style(move |_, status| {
                let bg = match status {
                    button::Status::Hovered => palette.primary_hover.to_iced(),
                    _ => palette.primary.to_iced(),
                };
                button::Style {
                    background: Some(bg.into()),
                    border: Border {
                        radius: border::Radius::from(Radius::LG),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            }),
        ]
        .spacing(Spacing::XS)
        .align_x(Alignment::Center)
        .into()
    }
}

fn contrast_tint(palette: Palette, alpha: f32) -> Color {
    if palette.background.r < 0.5 {
        Color::from_rgba(1.0, 1.0, 1.0, alpha)
    } else {
        Color::from_rgba(0.05, 0.07, 0.11, (alpha * 1.4).min(0.45))
    }
}

fn make_oobe_setup_card<'a>(
    title: &'static str,
    body: Element<'a, Message>,
    palette: Palette,
) -> Element<'a, Message> {
    container(
        column![
            text(title)
                .size(12)
                .font(corten_theme::NOTO_SANS_SEMIBOLD)
                .color(palette.text_muted.to_iced()),
            body,
        ]
        .spacing(Spacing::SM),
    )
    .width(Length::FillPortion(1))
    .padding(Spacing::MD)
    .style(move |_| container::Style {
        background: Some(contrast_tint(palette, 0.03).into()),
        border: Border {
            color: contrast_tint(palette, 0.08),
            width: 1.0,
            radius: border::Radius::from(Radius::MD),
        },
        ..Default::default()
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slide_progression_and_reversal() {
        let mut slide = Slide::Welcome;
        assert_eq!(slide.prev(), None);
        assert_eq!(slide.next(), Some(Slide::Aesthetics));

        slide = slide.next().unwrap();
        assert_eq!(slide, Slide::Aesthetics);
        assert_eq!(slide.next(), Some(Slide::DockAndNavigation));

        slide = slide.next().unwrap();
        assert_eq!(slide, Slide::DockAndNavigation);
        assert_eq!(slide.next(), Some(Slide::Shortcuts));

        slide = slide.next().unwrap();
        assert_eq!(slide, Slide::Shortcuts);
        assert_eq!(slide.next(), Some(Slide::AuraAi));

        slide = slide.next().unwrap();
        assert_eq!(slide, Slide::AuraAi);
        assert_eq!(slide.next(), Some(Slide::Ready));

        slide = slide.next().unwrap();
        assert_eq!(slide, Slide::Ready);
        assert_eq!(slide.next(), None);
        assert_eq!(slide.prev(), Some(Slide::AuraAi));
    }

    #[test]
    fn test_default_app_state() {
        let app = CortenWelcomeApp::default();
        assert_eq!(app.slide, Slide::Welcome);
        assert!(app.dont_show_again);
        assert!(!app.system_info.cpu.is_empty());
        assert!(!app.system_info.kernel.is_empty());
    }

    #[test]
    fn test_toggle_night_light_message() {
        let mut app = CortenWelcomeApp {
            appearance_mgr: None,
            display_mgr: None,
            input_mgr: None,
            ..Default::default()
        };
        let initial = app.night_light;
        let _ = app.update(Message::ToggleNightLight(!initial));
        assert_eq!(app.night_light, !initial);
        let _ = app.update(Message::ToggleNightLight(initial));
        assert_eq!(app.night_light, initial);
    }

    #[test]
    fn test_slide_navigation_messages() {
        let mut app = CortenWelcomeApp::default();
        assert_eq!(app.slide, Slide::Welcome);

        let _ = app.update(Message::NextSlide);
        assert_eq!(app.slide, Slide::Aesthetics);

        let _ = app.update(Message::NextSlide);
        assert_eq!(app.slide, Slide::DockAndNavigation);

        let _ = app.update(Message::PrevSlide);
        assert_eq!(app.slide, Slide::Aesthetics);

        let _ = app.update(Message::GoToSlide(Slide::Ready));
        assert_eq!(app.slide, Slide::Ready);
    }

    #[test]
    fn test_welcome_layout_preset_specs_distinct_and_valid() {
        assert_eq!(WelcomeLayoutPreset::ALL.len(), 4);
        let sig = WelcomeLayoutPreset::CortenSignature.spec();
        assert_eq!(sig.panel_style, "islands");
        assert_eq!(sig.panel_height, 56);
        assert_eq!(sig.layout_mode, "floating");

        let tiling = WelcomeLayoutPreset::TilingPro.spec();
        assert_eq!(tiling.panel_position, "top");
        assert_eq!(tiling.layout_mode, "bsp");
        assert_eq!(tiling.window_border_style, "copper");
    }
}
