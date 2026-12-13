mod config;
mod system;

use std::process::Command;

use config::{
    AccessibilityConfig, AiSettingsConfig, AppearanceConfig, ColorFilterChoice,
    CompositorSettingsConfig, DesktopLayoutPreset, DesktopProfileBundle, DisplaySettingsConfig,
    InputSettingsConfig, LauncherSettingsConfig, NotifyPositionChoice, NotifySettingsConfig,
    PanelPositionChoice, PanelSettingsConfig, PanelStyleChoice, PowerSettingsConfig,
    SoundSettingsConfig, ThemeModeChoice, WidgetsPositionChoice, WidgetsSettingsConfig,
};
use corten_config::ConfigManager;
use corten_i18n::Language;
use corten_theme::iced_styles::{card_style, primary_button_style, secondary_button_style};
use corten_theme::{
    Icon, LUCIDE_FONT, LUCIDE_FONT_BYTES, NOTO_SANS, NOTO_SANS_BOLD, NOTO_SANS_BYTES,
    NOTO_SANS_MEDIUM, NOTO_SANS_SEMIBOLD, Palette, PatinaVariant, Radius, Spacing, ThemeMode,
    Transition, Typography,
};
use iced::widget::{
    button, column, container, horizontal_space, row, scrollable, slider, text, text_input,
    vertical_space,
};
use iced::{
    Alignment, Border, Color, Element, Event, Length, Shadow, Subscription, border, event, keyboard,
};

pub fn main() -> iced::Result {
    tracing_subscriber::fmt::init();

    iced::application(
        "Corten Settings",
        CortenSettingsApp::update,
        CortenSettingsApp::view,
    )
    .window(iced::window::Settings {
        size: iced::Size::new(1040.0, 720.0),
        min_size: Some(iced::Size::new(880.0, 580.0)),
        resizable: true,
        #[cfg(target_os = "linux")]
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: "corten-settings".into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .subscription(CortenSettingsApp::subscription)
    .font(LUCIDE_FONT_BYTES)
    .font(NOTO_SANS_BYTES)
    .default_font(NOTO_SANS)
    .run()
}

fn is_daemon_absent_error(err: &impl std::fmt::Display) -> bool {
    let s = err.to_string();
    s.contains("ServiceUnknown")
        || s.contains("NameHasNoOwner")
        || s.contains("was not provided by any .service files")
}

async fn reload_running_services(notify_wallpaper: bool) -> Vec<String> {
    let mut errors = Vec::new();
    let connection = match corten_ipc::get_session_connection().await {
        Ok(connection) => connection,
        Err(error) => return vec![format!("D-Bus connection: {error}")],
    };

    // corten-panel is an optional daemon: reload its config if running
    if let Ok(proxy) = corten_ipc::PanelControlProxy::new(&connection).await
        && let Err(error) = proxy.reload_config().await
        && !is_daemon_absent_error(&error)
    {
        errors.push(format!("panel reload: {error}"));
    }
    // corten-launcher is on-demand, notify if active
    if let Ok(proxy) = corten_ipc::LauncherControlProxy::new(&connection).await
        && let Err(error) = proxy.reload_config().await
        && !is_daemon_absent_error(&error)
    {
        errors.push(format!("launcher reload: {error}"));
    }
    // corten-notify is an optional daemon: reload its config if running
    if let Ok(proxy) = corten_ipc::NotificationControlProxy::new(&connection).await
        && let Err(error) = proxy.reload_config().await
        && !is_daemon_absent_error(&error)
    {
        errors.push(format!("notification reload: {error}"));
    }
    // corten-compositor is the core compositor daemon
    match corten_ipc::CompositorControlProxy::new(&connection).await {
        Ok(proxy) => {
            if let Err(error) = proxy.reload_config().await {
                errors.push(format!("compositor reload: {error}"));
            }
        }
        Err(error) => errors.push(format!("compositor unavailable: {error}")),
    }
    if notify_wallpaper {
        let _ = Command::new("pkill")
            .args(["-USR1", "-f", "corten-wallpaper"])
            .spawn();
    }
    errors
}

async fn apply_and_reload_services(
    notify_wallpaper: bool,
    sound: Option<SoundSettingsConfig>,
    power: Option<PowerSettingsConfig>,
) -> Vec<String> {
    let mut errors = tokio::task::spawn_blocking(move || {
        let mut errs = Vec::new();
        if let Some(ref s) = sound
            && let Err(e) = system::apply_sound(s)
        {
            errs.push(format!("sound: {e}"));
        }
        if let Some(ref p) = power
            && let Err(e) = system::apply_power(p)
        {
            errs.push(format!("power: {e}"));
        }
        errs
    })
    .await
    .unwrap_or_default();

    errors.extend(reload_running_services(notify_wallpaper).await);
    errors
}

async fn probe_power_status() -> (Option<(u8, bool)>, bool) {
    let battery = tokio::task::spawn_blocking(corten_services::upower::battery_status)
        .await
        .ok()
        .flatten();
    let profiles_ready = if let Ok(connection) = zbus::Connection::system().await
        && let Ok(proxy) = zbus::Proxy::new(
            &connection,
            "org.freedesktop.UPower.PowerProfiles",
            "/org/freedesktop/UPower/PowerProfiles",
            "org.freedesktop.UPower.PowerProfiles",
        )
        .await
    {
        proxy.get_property::<String>("ActiveProfile").await.is_ok()
    } else {
        Command::new("powerprofilesctl")
            .arg("get")
            .output()
            .is_ok_and(|o| o.status.success())
    };
    (battery, profiles_ready)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsCategory {
    Appearance,
    Panel,
    Launcher,
    Widgets,
    Input,
    Displays,
    Sound,
    Bluetooth,
    Power,
    Notifications,
    Compositor,
    Shortcuts,
    Ai,
    Accessibility,
    About,
}

impl SettingsCategory {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Appearance => lang.tr_en("Appearance & Style", "Görünüm ve Stil"),
            Self::Panel => lang.tr_en("Panel & Dock", "Panel ve Dock"),
            Self::Launcher => lang.tr_en("Application Launcher", "Uygulama Başlatıcı"),
            Self::Widgets => lang.tr_en("Desktop Widgets", "Masaüstü Araçları"),
            Self::Input => lang.tr_en("Keyboard & Mouse", "Klavye ve Fare"),
            Self::Displays => lang.tr_en("Monitors & Displays", "Monitör ve Ekranlar"),
            Self::Sound => lang.tr_en("Sound & Inputs", "Ses ve Girişler"),
            Self::Bluetooth => lang.tr_en("Network & Bluetooth", "Ağ ve Bluetooth"),
            Self::Power => lang.tr_en("Power & Battery", "Güç ve Pil"),
            Self::Notifications => lang.tr_en(
                "Notifications & Do Not Disturb",
                "Bildirimler ve Rahatsız Etme",
            ),
            Self::Compositor => lang.tr_en(
                "Window Management & Effects",
                "Pencere Yönetimi ve Efektler",
            ),
            Self::Shortcuts => lang.tr_en("Keyboard Shortcuts", "Klavye Kısayolları"),
            Self::Ai => lang.tr_en("Corten AI Assistant", "Corten AI Asistanı"),
            Self::Accessibility => lang.tr_en(
                "Accessibility & Inclusion",
                "Erişilebilirlik ve Kapsayıcılık",
            ),
            Self::About => lang.tr_en("About System", "Sistem Hakkında"),
        }
    }

    pub fn search_keywords(self) -> &'static str {
        match self {
            Self::Appearance => {
                "appearance theme dark light anthracite patina rust verdigris titanium molten wallpaper language görünüm tema koyu açık antrasit patina bakır pas verdigris titanyum altın duvar kağıdı dil"
            }
            Self::Panel => {
                "panel dock top bottom floating island clock audio sound network battery system tray panel dock rıhtım üst alt yüzen adacık saat ses ağ pil sistem tepsisi"
            }
            Self::Launcher => {
                "launcher search spotlight menu dashboard clipboard history super+space clip başlatıcı arama spotlight menü dashboard pano clipboard geçmiş"
            }
            Self::Widgets => {
                "desktop widgets music visualizer equalizer system monitor cpu ram weather notes masaüstü bileşenleri araçlar widget müzik görselleştirici ekolayzer sistem izleyici cpu ram hava durumu not defteri"
            }
            Self::Input => {
                "keyboard mouse touchpad natural scrolling tap to click capslock ctrl esc tr-q us virtual keyboard klavye fare touchpad dokunmatik doğal kaydırma capslock ctrl esc sanal klavye"
            }
            Self::Displays => {
                "displays monitor resolution refresh rate hz scale hidpi retina brightness night light blue light vrr freesync tearing hdr icc color space srgb dci-p3 ekranlar monitör çözünürlük yenileme hızı ölçek parlaklık gece ışığı mavi ışık renk uzayı"
            }
            Self::Sound => {
                "sound audio speaker headphone microphone pipewire volume mute profile ses hoparlör kulaklık mikrofon pipewire ses seviyesi sessiz mute profil"
            }
            Self::Bluetooth => {
                "network wifi vpn hotspot bluetooth wireless headphones device pairing bluez ağ kablosuz kulaklık cihaz eşleşme bluez"
            }
            Self::Power => {
                "power battery energy saver balanced performance sleep screen dimming upower güç pil batarya enerji tasarrufu dengeli performans uyku ekran kararma"
            }
            Self::Notifications => {
                "notifications timeout auto dismiss do not disturb dnd bildirimler süre zaman aşımı otomatik kapatma rahatsız etme"
            }
            Self::Compositor => {
                "window manager tiling floating master-stack dwindle bsp monocle gaps borders effects pencere yöneticisi döşeme serbest sarmal boşluk kenar"
            }
            Self::Shortcuts => {
                "keyboard shortcuts keybindings super terminal file manager screenshot workspace lock klavye kısayolları tuş atamaları dosya yöneticisi ekran görüntüsü çalışma alanı kilitle"
            }
            Self::Ai => {
                "artificial intelligence corten ai assistant local model eco balanced pro gpu vram game mode ollama aura yapay zeka asistan yerel model oyun modu"
            }
            Self::Accessibility => {
                "accessibility high contrast wcag colorblind protanopia deuteranopia tritanopia monochrome text scale large cursor focus ring screen reader orca erişilebilirlik yüksek karşıtlık kontrast renk körlüğü protanopi döteranopi tritanopi monokrom metin ölçekleme büyük imleç odak çerçevesi ekran okuyucu"
            }
            Self::About => {
                "corten about version system architecture wayland smithay rust hakkında sürüm sistem mimari"
            }
        }
    }

    pub fn matches_query(self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        self.label(Language::En).to_lowercase().contains(&q)
            || self.label(Language::Tr).to_lowercase().contains(&q)
            || self.search_keywords().contains(&q)
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    AnimationTick,
    SelectCategory(SettingsCategory),
    SearchChanged(String),
    ToggleThemeMode(ThemeModeChoice),
    SetPatina(String),
    SetLanguage(String),
    SetDensity(String),
    SetWindowCornerRadius(u16),
    SetWindowGap(i32),
    SetWindowBorderStyle(String),
    SetIconTheme(String),
    SetCursorTheme(String),
    SetCursorSize(u32),
    SetFontSize(u16),
    SetBlurRadius(u32),
    SetTitlebarButtonsLayout(String),
    UpdateWallpaperPath(String),
    SelectPresetWallpaper(String),
    ChooseWallpaper,
    TestSoundOutput,
    WallpaperSelected(Result<Vec<String>, String>),
    SetPanelPosition(PanelPositionChoice),
    SetPanelStyle(PanelStyleChoice),
    SetPanelHeight(u32),
    SetPanelTimeFormat(String),
    TogglePanelLauncher(bool),
    TogglePanelAudio(bool),
    TogglePanelNetwork(bool),
    TogglePanelBattery(bool),
    TogglePanelAutohide(bool),
    ToggleDualPanel(bool),
    ToggleLauncherClipboard(bool),
    SetClipboardLimit(usize),
    SetLauncherWidth(u32),
    SetLauncherDefaultStyle(String),
    SetNotifyTimeout(u64),
    ToggleNotifyDnd(bool),
    SetNotifyPosition(NotifyPositionChoice),
    SetNotifyMaxVisible(usize),
    MutedAppInputChanged(String),
    AddMutedApp,
    RemoveMutedApp(usize),
    SendTestNotification,
    TestNotificationSent(Result<u32, String>),
    SetCompositorGap(i32),
    SetCompositorLayoutMode(corten_config::LayoutMode),
    // Widgets messages
    ToggleWidgetClock(bool),
    ToggleWidgetMusic(bool),
    ToggleWidgetSysinfo(bool),
    ToggleWidgetGpu(bool),
    ToggleWidgetNetwork(bool),
    ToggleWidgetScratchpad(bool),
    ToggleWidgetWeather(bool),
    ToggleWidgetWeatherForecast(bool),
    ToggleWidgetQuickActions(bool),
    ToggleWidgetDisk(bool),
    ToggleWidgetPomodoro(bool),
    SetWidgetPosition(WidgetsPositionChoice),
    // Input messages
    ToggleNaturalScrolling(bool),
    ToggleTapToClick(bool),
    ToggleCapsToCtrl(bool),
    ToggleVirtualKeyboard(bool),
    SetKeyboardLayout(String),
    SetPointerSpeed(i32),
    // Display messages
    ToggleNightLight(bool),
    ToggleAutoNightLight(bool),
    SetNightLightStartHour(u8),
    SetNightLightEndHour(u8),
    ToggleVrr(bool),
    ToggleAllowTearing(bool),
    ToggleAutoFullscreenGameMode(bool),
    ToggleCasSharpening(bool),
    SetCasSharpness(u32),
    SetDisplayScale(u32),
    SetDisplayResolution(String),
    SetSecondaryScale(u32),
    SetDisplayArrangement(String),
    SetDisplayOffsetY(i32),
    SelectDisplayCard(usize),
    RefreshDisplays,
    SetBrightness(u8),
    BrightnessApplied(Result<(), String>),
    ToggleDisplayHdr(bool),
    SetDisplayColorSpace(String),
    SetDisplayMaxLuminance(u32),
    ChooseIccProfile,
    IccProfileSelected(Result<Vec<String>, String>),
    ClearIccProfile,
    ToggleXwaylandZeroScaling(bool),
    // Sound messages
    SetOutputVolume(u8),
    SetInputVolume(u8),
    SetOutputDevice(String),
    ToggleMuteSound(bool),
    RefreshAudioSinks,
    AudioSinksRefreshed(Vec<corten_services::pipewire::AudioSink>),
    SelectAudioSink(u32),
    SoundTestFinished(Result<(), String>),
    LiveSoundApplied(Result<(), String>),
    // Bluetooth & Network messages
    ToggleBluetoothPower(bool),
    ToggleBluetoothDevice(String, bool),
    RefreshBluetooth,
    BluetoothRefreshed(bool, Vec<corten_services::bluetooth::BluetoothDevice>),
    BluetoothActionResult(
        Option<String>,
        bool,
        Vec<corten_services::bluetooth::BluetoothDevice>,
    ),
    VpnListRefreshed(Vec<corten_services::network::VpnProfile>),
    ScanWifi,
    WifiScanned(Vec<corten_services::network::WifiNetwork>),
    SelectWifiSsid(String),
    WifiPasswordChanged(String),
    ConnectWifi,
    WifiConnected(String, bool),
    CopyHotspotCredentials,
    HotspotCredentialsCopied(bool),
    // AI messages
    ToggleAiEnabled(bool),
    SetAiBackendUrl(String),
    SetAiSelectedModel(String),
    CheckAiEndpoint,
    ToggleAiGameGpuRelease(bool),
    // Power messages
    SetPowerProfile(String),
    SetScreenSleep(u32),
    SetSuspendMins(u32),
    ToggleAutoPowerAcBattery(bool),
    SetAcPowerProfile(String),
    SetBatteryPowerProfile(String),
    SetBatteryRefreshHz(u32),
    PowerStatusRefreshed(Option<(u8, bool)>, bool),
    // Accessibility messages
    ToggleHighContrast(bool),
    SelectColorFilter(ColorFilterChoice),
    ChangeFontScale(f32),
    ToggleLargeCursor(bool),
    ToggleHighVisFocusRing(bool),
    ToggleSoundFeedback(bool),
    ToggleScreenReader(bool),
    // Shortcut messages
    UpdateShortcut(String, String),
    ResetShortcutsToDefault,
    ToggleLiveWallpaperShader(bool),
    ToggleDesktopIcons(bool),
    UpdateSecondaryWallpaperPath(String),
    ExtractWallpaperPalette,
    WallpaperPaletteExtracted(Option<(u8, u8, u8, PatinaVariant)>),
    ExportThemePack,
    ImportThemePack,
    SetSwipe3Fingers(String),
    SetSwipe4Fingers(String),
    SetTabletPressureCurve(String),
    ToggleTabletLeftHanded(bool),
    RuleAppIdChanged(String),
    RuleWorkspaceChanged(String),
    ToggleRuleFloating(bool),
    ToggleRuleSticky(bool),
    AddWindowRule,
    RemoveWindowRule(usize),
    CustomShortcutNameChanged(String),
    CustomShortcutChordChanged(String),
    CustomShortcutCommandChanged(String),
    AddCustomShortcut,
    RemoveCustomShortcut(usize),
    ApplyLayoutPreset(DesktopLayoutPreset),
    ExportDesktopProfile,
    ImportDesktopProfile,
    ToggleVpnProfile(String, bool),
    VpnToggled(bool, Vec<corten_services::network::VpnProfile>),
    HotspotSsidChanged(String),
    HotspotPasswordChanged(String),
    ToggleWifiHotspot,
    HotspotToggled(bool, bool),
    DiscardChanges,
    SaveSettings,
    ReloadResult(Vec<String>),
    KeyboardEvent(Event),
    AiEndpointChecked(bool),
}

#[derive(Debug, Default, Clone)]
struct DirtySections {
    appearance: bool,
    panel: bool,
    launcher: bool,
    widgets: bool,
    input: bool,
    displays: bool,
    sound: bool,
    power: bool,
    notify: bool,
    compositor: bool,
    ai: bool,
    accessibility: bool,
}

impl DirtySections {
    fn any(&self) -> bool {
        self.appearance
            || self.panel
            || self.launcher
            || self.widgets
            || self.input
            || self.displays
            || self.sound
            || self.power
            || self.notify
            || self.compositor
            || self.ai
            || self.accessibility
    }
}

fn parse_icc_display_label(path: &str) -> String {
    if let Ok(info) = corten_services::color_management::load_icc_profile_file(path) {
        format!("{} ({})", info.description, info.color_space)
    } else {
        path.split('/')
            .next_back()
            .filter(|s| !s.is_empty())
            .unwrap_or("Custom Profile")
            .to_string()
    }
}

struct CortenSettingsApp {
    category: SettingsCategory,
    search_query: String,
    appearance: AppearanceConfig,
    panel: PanelSettingsConfig,
    launcher: LauncherSettingsConfig,
    widgets: WidgetsSettingsConfig,
    input: InputSettingsConfig,
    displays: DisplaySettingsConfig,
    sound: SoundSettingsConfig,
    power: PowerSettingsConfig,
    notify: NotifySettingsConfig,
    compositor: CompositorSettingsConfig,
    ai: AiSettingsConfig,
    accessibility: AccessibilityConfig,
    status_message: Option<String>,
    category_transition: Transition,
    selected_display: usize,
    bluetooth_devices: Vec<corten_services::bluetooth::BluetoothDevice>,
    bluetooth_powered: bool,
    /// `None` = not yet checked / checking, `Some(true)` = TCP reachable
    ai_endpoint_reachable: Option<bool>,
    new_rule_app_id: String,
    new_rule_workspace: String,
    new_rule_floating: bool,
    new_rule_sticky: bool,
    custom_shortcut_name: String,
    custom_shortcut_chord: String,
    custom_shortcut_command: String,
    available_icon_themes: Vec<String>,
    available_cursor_themes: Vec<String>,
    vpn_profiles: Vec<corten_services::network::VpnProfile>,
    hotspot_ssid: String,
    hotspot_password: String,
    hotspot_active: bool,
    detected_displays: Vec<system::ConnectedDisplayInfo>,
    cached_icc_desc: Option<(String, String)>,
    audio_sinks: Vec<corten_services::pipewire::AudioSink>,
    wifi_networks: Vec<corten_services::network::WifiNetwork>,
    selected_wifi_ssid: String,
    wifi_password: String,
    wifi_scanning: bool,
    upower_status: Option<(Option<(u8, bool)>, bool)>,
    new_muted_app: String,
    dirty: DirtySections,
    has_unsaved_changes: bool,
}

impl Default for CortenSettingsApp {
    fn default() -> Self {
        let appearance = ConfigManager::<AppearanceConfig>::load_or_default("appearance")
            .map(|c| c.get().clone())
            .unwrap_or_default();

        let panel = ConfigManager::<PanelSettingsConfig>::load_or_default("panel")
            .map(|c| c.get().clone())
            .unwrap_or_default();

        let launcher = ConfigManager::<LauncherSettingsConfig>::load_or_default("launcher")
            .map(|c| c.get().clone())
            .unwrap_or_default();

        let widgets = ConfigManager::<WidgetsSettingsConfig>::load_or_default("widgets")
            .map(|c| c.get().clone())
            .unwrap_or_default();

        let input = ConfigManager::<InputSettingsConfig>::load_or_default("input")
            .map(|c| c.get().clone())
            .unwrap_or_default();

        let displays = ConfigManager::<DisplaySettingsConfig>::load_or_default("displays")
            .map(|c| c.get().clone())
            .unwrap_or_default();

        let sound = ConfigManager::<SoundSettingsConfig>::load_or_default("sound")
            .map(|c| c.get().clone())
            .unwrap_or_default();

        let power = ConfigManager::<PowerSettingsConfig>::load_or_default("power")
            .map(|c| c.get().clone())
            .unwrap_or_default();

        let notify = ConfigManager::<NotifySettingsConfig>::load_or_default("notify")
            .map(|c| c.get().clone())
            .unwrap_or_default();

        let compositor = ConfigManager::<CompositorSettingsConfig>::load_or_default("compositor")
            .map(|c| c.get().clone())
            .unwrap_or_default();

        let ai = ConfigManager::<AiSettingsConfig>::load_or_default("ai")
            .map(|c| c.get().clone())
            .unwrap_or_default();

        let accessibility = ConfigManager::<AccessibilityConfig>::load_or_default("accessibility")
            .map(|c| c.get().clone())
            .unwrap_or_default();

        let cached_icc_desc = displays
            .icc_profile
            .as_deref()
            .map(|p| (p.to_string(), parse_icc_display_label(p)));

        let mut available_cursor_themes = discover_cursor_themes();
        if !appearance.cursor_theme.trim().is_empty()
            && !available_cursor_themes
                .iter()
                .any(|t| t == &appearance.cursor_theme)
        {
            available_cursor_themes.push(appearance.cursor_theme.clone());
        }

        Self {
            category: SettingsCategory::Appearance,
            search_query: String::new(),
            appearance,
            panel,
            launcher,
            widgets,
            input,
            displays,
            sound,
            power,
            notify,
            compositor,
            ai,
            accessibility,
            status_message: None,
            category_transition: Transition::new(120),
            selected_display: 0,
            bluetooth_devices: Vec::new(),
            bluetooth_powered: false,
            ai_endpoint_reachable: None,
            new_rule_app_id: String::new(),
            new_rule_workspace: "1".into(),
            new_rule_floating: true,
            new_rule_sticky: false,
            custom_shortcut_name: String::new(),
            custom_shortcut_chord: String::new(),
            custom_shortcut_command: String::new(),
            available_icon_themes: discover_icon_themes(),
            available_cursor_themes,
            vpn_profiles: corten_services::network::list_vpn_profiles(),
            hotspot_ssid: "Corten-Hotspot".into(),
            hotspot_password: "corten2026".into(),
            hotspot_active: false,
            detected_displays: system::detect_drm_outputs(),
            cached_icc_desc,
            audio_sinks: Vec::new(),
            wifi_networks: Vec::new(),
            selected_wifi_ssid: String::new(),
            wifi_password: String::new(),
            wifi_scanning: false,
            upower_status: None,
            new_muted_app: String::new(),
            dirty: DirtySections::default(),
            has_unsaved_changes: false,
        }
    }
}

impl CortenSettingsApp {
    fn subscription(&self) -> Subscription<Message> {
        let key_sub = event::listen().map(Message::KeyboardEvent);
        if !self.category_transition.is_complete() {
            Subscription::batch(vec![
                key_sub,
                iced::time::every(std::time::Duration::from_millis(16))
                    .map(|_| Message::AnimationTick),
            ])
        } else {
            key_sub
        }
    }

    fn categories() -> [SettingsCategory; 15] {
        [
            SettingsCategory::Appearance,
            SettingsCategory::Panel,
            SettingsCategory::Launcher,
            SettingsCategory::Widgets,
            SettingsCategory::Input,
            SettingsCategory::Displays,
            SettingsCategory::Sound,
            SettingsCategory::Bluetooth,
            SettingsCategory::Power,
            SettingsCategory::Notifications,
            SettingsCategory::Compositor,
            SettingsCategory::Shortcuts,
            SettingsCategory::Ai,
            SettingsCategory::Accessibility,
            SettingsCategory::About,
        ]
    }

    fn current_mode(&self) -> ThemeMode {
        match self.appearance.theme_mode {
            ThemeModeChoice::Dark => ThemeMode::Dark,
            ThemeModeChoice::Light => ThemeMode::Light,
        }
    }

    fn sync_current_toolkit_theme(&self) {
        let mode = self.current_mode();
        let palette = Palette::for_mode(mode)
            .with_patina(PatinaVariant::from_code(&self.appearance.patina))
            .with_custom_accent(&self.appearance.accent_color);
        let opts = corten_theme::ToolkitVisualOptions {
            icon_theme: Some(&self.appearance.icon_theme),
            cursor_theme: Some(&self.appearance.cursor_theme),
            cursor_size: Some(self.appearance.cursor_size),
            font_family: Some(&self.appearance.font_family),
            font_size: Some(self.appearance.font_size),
        };
        let _ = corten_theme::sync_external_toolkits_with_options(&palette, mode, &opts);
    }

    fn apply_preset_in_memory(&mut self, preset: DesktopLayoutPreset) -> &'static str {
        match preset {
            DesktopLayoutPreset::CortenSignature => {
                self.panel.position = PanelPositionChoice::Bottom;
                self.panel.style = PanelStyleChoice::Islands;
                self.panel.height = 56;
                self.panel.show_launcher_button = true;
                self.launcher.style = "startmenu".into();
                self.compositor.layout_mode = corten_config::LayoutMode::Floating;
                self.compositor.gap = 12;
                self.appearance.window_corner_radius = 10;
                self.appearance.window_border_style = "subtle".into();
                "Corten Signature"
            }
            DesktopLayoutPreset::ClassicTaskbar => {
                self.panel.position = PanelPositionChoice::Bottom;
                self.panel.style = PanelStyleChoice::Flush;
                self.panel.height = 48;
                self.panel.show_launcher_button = true;
                self.launcher.style = "startmenu".into();
                self.compositor.layout_mode = corten_config::LayoutMode::Floating;
                self.compositor.gap = 8;
                self.appearance.window_corner_radius = 6;
                self.appearance.window_border_style = "subtle".into();
                "Classic Taskbar"
            }
            DesktopLayoutPreset::StudioMinimal => {
                self.panel.position = PanelPositionChoice::Top;
                self.panel.style = PanelStyleChoice::Floating;
                self.panel.height = 48;
                self.panel.show_launcher_button = false;
                self.launcher.style = "spotlight".into();
                self.compositor.layout_mode = corten_config::LayoutMode::Floating;
                self.compositor.gap = 14;
                self.appearance.window_corner_radius = 12;
                self.appearance.window_border_style = "subtle".into();
                "Studio Minimal"
            }
            DesktopLayoutPreset::TilingPro => {
                self.panel.position = PanelPositionChoice::Top;
                self.panel.style = PanelStyleChoice::Flush;
                self.panel.height = 48;
                self.panel.show_launcher_button = false;
                self.launcher.style = "spotlight".into();
                self.compositor.layout_mode = corten_config::LayoutMode::Bsp;
                self.compositor.gap = 6;
                self.appearance.window_corner_radius = 6;
                self.appearance.window_border_style = "copper".into();
                "Tiling Pro"
            }
        }
    }

    fn lang(&self) -> Language {
        Language::from_code(&self.appearance.language)
    }

    fn mark_dirty_for(&mut self, msg: &Message) {
        match msg {
            Message::SetLanguage(_)
            | Message::SetDensity(_)
            | Message::SetWindowCornerRadius(_)
            | Message::SetWindowGap(_)
            | Message::SetWindowBorderStyle(_)
            | Message::SetIconTheme(_)
            | Message::SetCursorTheme(_)
            | Message::SetCursorSize(_)
            | Message::SetFontSize(_)
            | Message::SetBlurRadius(_)
            | Message::SetTitlebarButtonsLayout(_)
            | Message::UpdateWallpaperPath(_)
            | Message::ToggleLiveWallpaperShader(_)
            | Message::ToggleDesktopIcons(_)
            | Message::UpdateSecondaryWallpaperPath(_) => self.dirty.appearance = true,
            Message::WallpaperSelected(Ok(uris)) if !uris.is_empty() => {
                self.dirty.appearance = true;
            }
            Message::SetPanelPosition(_)
            | Message::SetPanelStyle(_)
            | Message::SetPanelHeight(_)
            | Message::SetPanelTimeFormat(_)
            | Message::TogglePanelLauncher(_)
            | Message::TogglePanelAudio(_)
            | Message::TogglePanelNetwork(_)
            | Message::TogglePanelBattery(_)
            | Message::TogglePanelAutohide(_)
            | Message::ToggleDualPanel(_) => self.dirty.panel = true,
            Message::ToggleLauncherClipboard(_)
            | Message::SetClipboardLimit(_)
            | Message::SetLauncherWidth(_)
            | Message::SetLauncherDefaultStyle(_) => self.dirty.launcher = true,
            Message::SetNotifyTimeout(_)
            | Message::ToggleNotifyDnd(_)
            | Message::SetNotifyPosition(_)
            | Message::SetNotifyMaxVisible(_) => self.dirty.notify = true,
            Message::AddMutedApp
                if !self.new_muted_app.trim().is_empty()
                    && !self
                        .notify
                        .muted_apps
                        .iter()
                        .any(|a| a.eq_ignore_ascii_case(self.new_muted_app.trim())) =>
            {
                self.dirty.notify = true;
            }
            Message::RemoveMutedApp(idx) if *idx < self.notify.muted_apps.len() => {
                self.dirty.notify = true;
            }
            Message::SetCompositorGap(_)
            | Message::SetCompositorLayoutMode(_)
            | Message::UpdateShortcut(_, _)
            | Message::ResetShortcutsToDefault => self.dirty.compositor = true,
            Message::AddWindowRule
                if !self.new_rule_app_id.trim().is_empty()
                    && (self.new_rule_workspace.trim().is_empty()
                        || self
                            .new_rule_workspace
                            .trim()
                            .parse::<usize>()
                            .is_ok_and(|w| (1..=9).contains(&w))) =>
            {
                self.dirty.compositor = true;
            }
            Message::RemoveWindowRule(idx) if *idx < self.compositor.window_rules.len() => {
                self.dirty.compositor = true;
            }
            Message::AddCustomShortcut
                if !self.custom_shortcut_chord.trim().is_empty()
                    && !self.custom_shortcut_command.trim().is_empty()
                    && self
                        .find_shortcut_conflict(self.custom_shortcut_chord.trim(), None)
                        .is_none() =>
            {
                self.dirty.compositor = true;
            }
            Message::RemoveCustomShortcut(idx)
                if *idx < self.compositor.keybindings.custom.len() =>
            {
                self.dirty.compositor = true;
            }
            Message::ToggleWidgetClock(_)
            | Message::ToggleWidgetMusic(_)
            | Message::ToggleWidgetSysinfo(_)
            | Message::ToggleWidgetGpu(_)
            | Message::ToggleWidgetNetwork(_)
            | Message::ToggleWidgetScratchpad(_)
            | Message::ToggleWidgetWeather(_)
            | Message::ToggleWidgetWeatherForecast(_)
            | Message::ToggleWidgetQuickActions(_)
            | Message::ToggleWidgetDisk(_)
            | Message::ToggleWidgetPomodoro(_)
            | Message::SetWidgetPosition(_) => self.dirty.widgets = true,
            Message::ToggleNaturalScrolling(_)
            | Message::ToggleTapToClick(_)
            | Message::ToggleCapsToCtrl(_)
            | Message::ToggleVirtualKeyboard(_)
            | Message::SetKeyboardLayout(_)
            | Message::SetPointerSpeed(_)
            | Message::SetSwipe3Fingers(_)
            | Message::SetSwipe4Fingers(_)
            | Message::SetTabletPressureCurve(_)
            | Message::ToggleTabletLeftHanded(_) => self.dirty.input = true,
            Message::ToggleNightLight(_)
            | Message::ToggleAutoNightLight(_)
            | Message::SetNightLightStartHour(_)
            | Message::SetNightLightEndHour(_)
            | Message::ToggleVrr(_)
            | Message::ToggleAllowTearing(_)
            | Message::ToggleAutoFullscreenGameMode(_)
            | Message::ToggleCasSharpening(_)
            | Message::SetCasSharpness(_)
            | Message::SetDisplayScale(_)
            | Message::SetDisplayResolution(_)
            | Message::SetSecondaryScale(_)
            | Message::SetDisplayArrangement(_)
            | Message::SetDisplayOffsetY(_)
            | Message::ToggleDisplayHdr(_)
            | Message::SetDisplayColorSpace(_)
            | Message::SetDisplayMaxLuminance(_)
            | Message::ClearIccProfile
            | Message::ToggleXwaylandZeroScaling(_) => self.dirty.displays = true,
            Message::IccProfileSelected(Ok(uris)) if !uris.is_empty() => {
                self.dirty.displays = true;
            }
            Message::SetOutputVolume(_)
            | Message::SetInputVolume(_)
            | Message::SetOutputDevice(_)
            | Message::ToggleMuteSound(_)
            | Message::SelectAudioSink(_) => self.dirty.sound = true,
            Message::ToggleAiEnabled(_)
            | Message::SetAiBackendUrl(_)
            | Message::SetAiSelectedModel(_)
            | Message::ToggleAiGameGpuRelease(_) => self.dirty.ai = true,
            Message::SetPowerProfile(_)
            | Message::SetScreenSleep(_)
            | Message::SetSuspendMins(_)
            | Message::ToggleAutoPowerAcBattery(_)
            | Message::SetAcPowerProfile(_)
            | Message::SetBatteryPowerProfile(_)
            | Message::SetBatteryRefreshHz(_) => self.dirty.power = true,
            Message::ToggleHighContrast(_)
            | Message::SelectColorFilter(_)
            | Message::ChangeFontScale(_)
            | Message::ToggleLargeCursor(_)
            | Message::ToggleHighVisFocusRing(_)
            | Message::ToggleSoundFeedback(_)
            | Message::ToggleScreenReader(_) => self.dirty.accessibility = true,
            _ => {}
        }
        self.has_unsaved_changes = self.dirty.any();
    }

    fn find_shortcut_conflict(&self, chord: &str, ignore_action: Option<&str>) -> Option<String> {
        let norm = chord.trim().to_ascii_lowercase();
        if norm.is_empty() {
            return None;
        }
        let kb = &self.compositor.keybindings;
        let builtins: [(&str, &str); 46] = [
            ("terminal", &kb.terminal),
            ("file_manager", &kb.file_manager),
            ("task_manager", &kb.task_manager),
            ("launcher", &kb.launcher),
            ("dashboard", &kb.dashboard),
            ("settings", &kb.settings),
            ("close_window", &kb.close_window),
            ("focus_next", &kb.focus_next),
            ("focus_previous", &kb.focus_previous),
            ("decrease_master", &kb.decrease_master),
            ("increase_master", &kb.increase_master),
            ("toggle_floating", &kb.toggle_floating),
            ("cycle_layout", &kb.cycle_layout),
            ("screenshot", &kb.screenshot),
            ("move_next_output", &kb.move_next_output),
            ("move_previous_output", &kb.move_previous_output),
            ("toggle_fullscreen", &kb.toggle_fullscreen),
            ("minimize", &kb.minimize),
            ("lock_screen", &kb.lock_screen),
            ("ai_assistant", &kb.ai_assistant),
            ("power_menu", &kb.power_menu),
            ("window_overview", &kb.window_overview),
            ("cheat_sheet", &kb.cheat_sheet),
            ("swap_next", &kb.swap_next),
            ("swap_previous", &kb.swap_previous),
            ("swap_master", &kb.swap_master),
            ("snap_left", &kb.snap_left),
            ("snap_right", &kb.snap_right),
            ("snap_up", &kb.snap_up),
            ("snap_down", &kb.snap_down),
            ("split_horizontal", &kb.split_horizontal),
            ("split_vertical", &kb.split_vertical),
            ("workspace_1", &kb.workspace_1),
            ("workspace_2", &kb.workspace_2),
            ("workspace_3", &kb.workspace_3),
            ("workspace_4", &kb.workspace_4),
            ("workspace_5", &kb.workspace_5),
            ("workspace_6", &kb.workspace_6),
            ("workspace_7", &kb.workspace_7),
            ("workspace_8", &kb.workspace_8),
            ("workspace_9", &kb.workspace_9),
            ("move_to_workspace_1", &kb.move_to_workspace_1),
            ("move_to_workspace_2", &kb.move_to_workspace_2),
            ("move_to_workspace_3", &kb.move_to_workspace_3),
            ("move_to_workspace_4", &kb.move_to_workspace_4),
            ("move_to_workspace_5", &kb.move_to_workspace_5),
        ];
        let extra_builtins: [(&str, &str); 4] = [
            ("move_to_workspace_6", &kb.move_to_workspace_6),
            ("move_to_workspace_7", &kb.move_to_workspace_7),
            ("move_to_workspace_8", &kb.move_to_workspace_8),
            ("move_to_workspace_9", &kb.move_to_workspace_9),
        ];
        for (action, existing) in builtins.into_iter().chain(extra_builtins) {
            if ignore_action == Some(action) {
                continue;
            }
            if existing.trim().to_ascii_lowercase() == norm {
                return Some(action.to_string());
            }
        }
        for custom in &kb.custom {
            if custom.chord.trim().to_ascii_lowercase() == norm {
                return Some(custom.name.clone());
            }
        }
        None
    }

    fn switch_category(&mut self, cat: SettingsCategory) -> iced::Task<Message> {
        self.category_transition.restart();
        self.category = cat;
        self.status_message = None;
        if self.accessibility.screen_reader {
            corten_services::a11y::announce_screen_reader(cat.label(self.lang()));
        }
        if cat == SettingsCategory::Displays {
            self.detected_displays = system::detect_drm_outputs();
            self.cached_icc_desc = self
                .displays
                .icc_profile
                .as_deref()
                .map(|p| (p.to_string(), parse_icc_display_label(p)));
        }
        if cat == SettingsCategory::Ai {
            self.ai_endpoint_reachable = None;
            let url = self.ai.backend_url.clone();
            return iced::Task::perform(check_endpoint_reachable(url), Message::AiEndpointChecked);
        }
        if cat == SettingsCategory::Sound {
            return iced::Task::perform(
                async move {
                    tokio::task::spawn_blocking(corten_services::pipewire::list_sinks)
                        .await
                        .unwrap_or_default()
                },
                Message::AudioSinksRefreshed,
            );
        }
        if cat == SettingsCategory::Bluetooth {
            let bt_task = iced::Task::perform(
                async move {
                    tokio::task::spawn_blocking(|| {
                        let (powered, _) = corten_services::bluetooth::status();
                        let devices = corten_services::bluetooth::list_devices();
                        (powered, devices)
                    })
                    .await
                    .unwrap_or_default()
                },
                |(powered, devices)| Message::BluetoothRefreshed(powered, devices),
            );
            let vpn_task = iced::Task::perform(
                async move {
                    tokio::task::spawn_blocking(corten_services::network::list_vpn_profiles)
                        .await
                        .unwrap_or_default()
                },
                Message::VpnListRefreshed,
            );
            return iced::Task::batch([bt_task, vpn_task]);
        }
        if cat == SettingsCategory::Power {
            return iced::Task::perform(probe_power_status(), |(bat, prof)| {
                Message::PowerStatusRefreshed(bat, prof)
            });
        }
        iced::Task::none()
    }

    fn update(&mut self, message: Message) -> iced::Task<Message> {
        self.mark_dirty_for(&message);
        match message {
            Message::SelectCategory(cat) => {
                return self.switch_category(cat);
            }
            Message::AnimationTick => {
                self.category_transition.tick(16);
            }
            Message::AiEndpointChecked(ok) => {
                self.ai_endpoint_reachable = Some(ok);
            }
            Message::SearchChanged(q) => {
                let mut switched_task = iced::Task::none();
                if !q.trim().is_empty()
                    && !self.category.matches_query(&q)
                    && let Some(&first_match) =
                        Self::categories().iter().find(|c| c.matches_query(&q))
                {
                    switched_task = self.switch_category(first_match);
                }
                self.search_query = q;
                return switched_task;
            }
            Message::ToggleThemeMode(mode) => {
                self.appearance.theme_mode = mode;
                if let Ok(mut cm) = ConfigManager::<AppearanceConfig>::load_or_default("appearance")
                {
                    let mut cfg = cm.get().clone();
                    cfg.theme_mode = mode;
                    if let Err(err) = cm.update(cfg) {
                        self.status_message = Some(format!(
                            "{}: {err}",
                            self.lang()
                                .tr_en("Failed to save theme", "Tema kaydedilemedi")
                        ));
                        return iced::Task::none();
                    }
                }
                self.sync_current_toolkit_theme();
                self.status_message = Some(
                    self.lang()
                        .tr_en("Theme applied immediately.", "Tema anında uygulandı.")
                        .into(),
                );
                return iced::Task::perform(reload_running_services(true), Message::ReloadResult);
            }
            Message::SetPatina(patina) => {
                let variant = PatinaVariant::from_code(&patina);
                let (prim, _) = variant.colors();
                let accent_hex = format!(
                    "#{:02X}{:02X}{:02X}",
                    (prim.r * 255.0).round() as u8,
                    (prim.g * 255.0).round() as u8,
                    (prim.b * 255.0).round() as u8
                );
                self.appearance.patina = patina.clone();
                self.appearance.accent_color = accent_hex.clone();
                if let Ok(mut cm) = ConfigManager::<AppearanceConfig>::load_or_default("appearance")
                {
                    let mut cfg = cm.get().clone();
                    cfg.patina = patina;
                    cfg.accent_color = accent_hex;
                    if let Err(err) = cm.update(cfg) {
                        self.status_message = Some(format!(
                            "{}: {err}",
                            self.lang()
                                .tr_en("Failed to save patina", "Patina kaydedilemedi")
                        ));
                        return iced::Task::none();
                    }
                }
                self.sync_current_toolkit_theme();
                let lang = self.lang();
                self.status_message = Some(if lang == Language::Tr {
                    format!(
                        "Patina rengi ({}) tüm masaüstüne uygulandı.",
                        variant.name()
                    )
                } else {
                    format!("Patina accent ({}) applied across desktop.", variant.name())
                });
                return iced::Task::perform(reload_running_services(true), Message::ReloadResult);
            }
            Message::SetLanguage(lang) => {
                self.appearance.language = lang;
                let l = self.lang();
                self.status_message = Some(
                    l.tr_en(
                        "System language updated. Press 'Save Changes' to apply across services.",
                        "Sistem dili güncellendi. Uygulanması için 'Değişiklikleri Kaydet'e basın.",
                    )
                    .into(),
                );
            }
            Message::SetDensity(density) => {
                self.appearance.density = density;
                self.status_message = Some(
                    self.lang()
                        .tr_en(
                            "Density updated. Press 'Save Changes' to apply.",
                            "Bilgi yoğunluğu güncellendi. Uygulanması için 'Değişiklikleri Kaydet'e basın.",
                        )
                        .into(),
                );
            }
            Message::SetWindowCornerRadius(r) => {
                self.appearance.window_corner_radius = r;
                let lang = self.lang();
                self.status_message = Some(if lang == Language::Tr {
                    format!(
                        "Pencere köşe yarıçapı {} px yapıldı. 'Değişiklikleri Kaydet' ile uygulayın.",
                        r
                    )
                } else {
                    format!(
                        "Window corner radius set to {} px. Press 'Save Changes' to apply.",
                        r
                    )
                });
            }
            Message::SetWindowGap(gap) => {
                self.appearance.window_gap = gap;
                let lang = self.lang();
                self.status_message = Some(if lang == Language::Tr {
                    format!(
                        "Tiling pencere boşluğu {} px yapıldı. 'Değişiklikleri Kaydet' ile uygulayın.",
                        gap
                    )
                } else {
                    format!(
                        "Tiling window gap set to {} px. Press 'Save Changes' to apply.",
                        gap
                    )
                });
            }
            Message::SetWindowBorderStyle(style) => {
                self.appearance.window_border_style = style;
                self.status_message = Some(
                    self.lang()
                        .tr_en(
                            "Window border style updated. Press 'Save Changes' to apply.",
                            "Pencere kenarlık stili güncellendi. 'Değişiklikleri Kaydet' ile uygulayın.",
                        )
                        .into(),
                );
            }
            Message::SetIconTheme(theme) => {
                self.appearance.icon_theme = theme;
                self.sync_current_toolkit_theme();
            }
            Message::SetCursorTheme(theme) => {
                self.appearance.cursor_theme = theme;
                self.sync_current_toolkit_theme();
            }
            Message::SetCursorSize(sz) => {
                self.appearance.cursor_size = sz.clamp(16, 64);
                self.sync_current_toolkit_theme();
            }
            Message::SetFontSize(sz) => {
                self.appearance.font_size = sz.clamp(10, 24);
                self.sync_current_toolkit_theme();
            }
            Message::SetBlurRadius(r) => {
                self.appearance.blur_radius = r.min(48);
            }
            Message::SetTitlebarButtonsLayout(layout) => {
                self.appearance.titlebar_buttons_layout = layout;
            }
            Message::UpdateWallpaperPath(path) => {
                self.appearance.wallpaper_path = path;
            }
            Message::SelectPresetWallpaper(path) => {
                self.appearance.wallpaper_path = path.clone();
                if let Ok(mut cm) =
                    corten_config::ConfigManager::<corten_config::AppearanceConfig>::load_or_default(
                        "appearance",
                    )
                {
                    let mut cfg = cm.get().clone();
                    cfg.wallpaper_path = path;
                    let _ = cm.update(cfg);
                }
                let _ = Command::new("pkill")
                    .args(["-USR1", "-f", "corten-wallpaper"])
                    .spawn();
                self.status_message = Some(
                    self.lang()
                        .tr_en(
                            "Wallpaper selected and applied immediately.",
                            "Duvar kâğıdı seçildi ve anında uygulandı.",
                        )
                        .into(),
                );
            }
            Message::TestSoundOutput => {
                self.status_message = Some(
                    self.lang()
                        .tr_en("Playing test sound...", "Test sesi çalınıyor...")
                        .into(),
                );
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(|| -> Result<(), String> {
                            let candidates = [
                                "/usr/share/sounds/freedesktop/stereo/complete.oga",
                                "/usr/share/sounds/freedesktop/stereo/bell.oga",
                            ];
                            if let Some(sound_file) =
                                candidates.iter().find(|p| std::path::Path::new(p).exists())
                            {
                                for player in ["pw-play", "paplay"] {
                                    if let Ok(status) = Command::new(player).arg(sound_file).status()
                                        && status.success()
                                    {
                                        return Ok(());
                                    }
                                }
                            }
                            match Command::new("canberra-gtk-play")
                                .args(["-i", "bell"])
                                .status()
                            {
                                Ok(status) if status.success() => Ok(()),
                                Ok(status) => {
                                    Err(format!("canberra-gtk-play exited with {status}"))
                                }
                                Err(_) => Err("No working audio test tool (pw-play / paplay / canberra-gtk-play) found".into()),
                            }
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Message::SoundTestFinished,
                );
            }
            Message::SoundTestFinished(res) => {
                let lang = self.lang();
                self.status_message = Some(match res {
                    Ok(()) => lang
                        .tr_en("Sound test played.", "Ses testi çalındı.")
                        .into(),
                    Err(err) => format!(
                        "{}: {err}",
                        lang.tr_en("Sound test failed", "Ses testi başarısız")
                    ),
                });
            }
            Message::LiveSoundApplied(res) => {
                if let Err(err) = res {
                    self.status_message = Some(format!(
                        "{}: {err}",
                        self.lang()
                            .tr_en("Audio update failed", "Ses güncellenemedi")
                    ));
                }
            }
            Message::ChooseWallpaper => {
                let title = self.lang().tr_en("Choose wallpaper", "Duvar kâğıdı seç");
                return iced::Task::perform(
                    corten_services::portal::open_file(title, false),
                    Message::WallpaperSelected,
                );
            }
            Message::WallpaperSelected(result) => match result {
                Ok(uris) => {
                    if let Some(uri) = uris.first() {
                        let path =
                            corten_services::portal::file_uri_to_path(uri).unwrap_or_else(|_| {
                                uri.strip_prefix("file://").unwrap_or(uri).to_string()
                            });
                        self.appearance.wallpaper_path = path;
                        self.status_message = Some(
                            self.lang()
                                .tr_en("Wallpaper selected.", "Duvar kâğıdı seçildi.")
                                .into(),
                        );
                    }
                }
                Err(error) => {
                    self.status_message = Some(format!(
                        "{}: {error}",
                        self.lang()
                            .tr_en("Failed to choose file", "Dosya seçilemedi")
                    ))
                }
            },
            Message::SetPanelPosition(pos) => {
                self.panel.position = pos;
            }
            Message::SetPanelStyle(style) => {
                self.panel.style = style;
            }
            Message::SetPanelHeight(h) => {
                self.panel.height = h.clamp(44, 72);
            }
            Message::SetPanelTimeFormat(fmt) => {
                self.panel.time_format = fmt;
            }
            Message::TogglePanelLauncher(v) => self.panel.show_launcher_button = v,
            Message::TogglePanelAudio(v) => self.panel.show_audio = v,
            Message::TogglePanelNetwork(v) => self.panel.show_network = v,
            Message::TogglePanelBattery(v) => self.panel.show_battery = v,
            Message::TogglePanelAutohide(v) => {
                self.panel.autohide = v;
                self.panel.autohide_mode = if v {
                    "dodge".to_string()
                } else {
                    "none".to_string()
                };
            }
            Message::ToggleDualPanel(v) => self.panel.dual_panel = v,
            Message::ToggleLauncherClipboard(v) => self.launcher.enable_clipboard_history = v,
            Message::SetClipboardLimit(limit) => self.launcher.clipboard_history_limit = limit,
            Message::SetLauncherWidth(w) => self.launcher.width = w,
            Message::SetLauncherDefaultStyle(s) => self.launcher.style = s,
            Message::SetNotifyTimeout(t) => self.notify.default_timeout_ms = t,
            Message::ToggleNotifyDnd(v) => self.notify.dnd = v,
            Message::SetNotifyPosition(pos) => self.notify.position = pos,
            Message::SetNotifyMaxVisible(n) => self.notify.max_visible = n.clamp(1, 20),
            Message::MutedAppInputChanged(s) => self.new_muted_app = s,
            Message::AddMutedApp => {
                let app = self.new_muted_app.trim().to_string();
                if app.is_empty() {
                    self.status_message = Some(
                        self.lang()
                            .tr_en("Enter an app name first.", "Önce bir uygulama adı girin.")
                            .into(),
                    );
                } else if !self
                    .notify
                    .muted_apps
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(&app))
                {
                    self.notify.muted_apps.push(app);
                    self.new_muted_app.clear();
                } else {
                    self.new_muted_app.clear();
                }
            }
            Message::RemoveMutedApp(idx) => {
                if idx < self.notify.muted_apps.len() {
                    self.notify.muted_apps.remove(idx);
                }
            }
            Message::SendTestNotification => {
                let lang = self.lang();
                let summary = lang
                    .tr_en("Corten Test Notification", "Corten Test Bildirimi")
                    .to_string();
                let body = lang
                    .tr_en(
                        "Desktop notification daemon is reachable and configured.",
                        "Masaüstü bildirim servisi çalışıyor ve yapılandırıldı.",
                    )
                    .to_string();
                let timeout_ms = self.notify.default_timeout_ms.min(i32::MAX as u64) as i32;
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            corten_services::notifications::send_notification(
                                "Corten Settings",
                                &summary,
                                &body,
                                "dialog-information",
                                timeout_ms,
                            )
                            .map_err(|e| e.to_string())
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Message::TestNotificationSent,
                );
            }
            Message::TestNotificationSent(res) => {
                let lang = self.lang();
                self.status_message = Some(match res {
                    Ok(_) => lang
                        .tr_en("Test notification sent.", "Test bildirimi gönderildi.")
                        .into(),
                    Err(err) => format!(
                        "{}: {err}",
                        lang.tr_en(
                            "Failed to send test notification",
                            "Test bildirimi gönderilemedi"
                        )
                    ),
                });
            }
            Message::SetCompositorGap(g) => self.compositor.gap = g,
            Message::SetCompositorLayoutMode(m) => self.compositor.layout_mode = m,
            // Widgets handlers
            Message::ToggleWidgetClock(v) => self.widgets.clock_enabled = v,
            Message::ToggleWidgetMusic(v) => self.widgets.music_enabled = v,
            Message::ToggleWidgetSysinfo(v) => self.widgets.sysinfo_enabled = v,
            Message::ToggleWidgetGpu(v) => self.widgets.gpu_enabled = v,
            Message::ToggleWidgetNetwork(v) => self.widgets.network_enabled = v,
            Message::ToggleWidgetScratchpad(v) => self.widgets.scratchpad_enabled = v,
            Message::ToggleWidgetWeather(v) => self.widgets.weather_enabled = v,
            Message::ToggleWidgetWeatherForecast(v) => self.widgets.weather_forecast_enabled = v,
            Message::ToggleWidgetQuickActions(v) => self.widgets.quick_actions_enabled = v,
            Message::ToggleWidgetDisk(v) => self.widgets.disk_enabled = v,
            Message::ToggleWidgetPomodoro(v) => self.widgets.pomodoro_enabled = v,
            Message::SetWidgetPosition(pos) => self.widgets.position = pos,
            // Input handlers
            Message::ToggleNaturalScrolling(v) => self.input.natural_scrolling = v,
            Message::ToggleTapToClick(v) => self.input.tap_to_click = v,
            Message::ToggleCapsToCtrl(v) => self.input.remap_caps_to_ctrl = v,
            Message::ToggleVirtualKeyboard(v) => self.input.virtual_keyboard_enabled = v,
            Message::SetKeyboardLayout(l) => self.input.keyboard_layout = l,
            Message::SetPointerSpeed(speed) => self.input.pointer_speed = speed.clamp(-100, 100),
            // Display handlers
            Message::ToggleNightLight(v) => self.displays.night_light = v,
            Message::ToggleAutoNightLight(v) => self.displays.auto_night_light = v,
            Message::SetNightLightStartHour(h) => {
                self.displays.night_light_start_hour = h % 24;
            }
            Message::SetNightLightEndHour(h) => {
                self.displays.night_light_end_hour = h % 24;
            }
            Message::ToggleVrr(v) => self.displays.vrr = v,
            Message::ToggleAllowTearing(v) => self.displays.allow_tearing = v,
            Message::ToggleAutoFullscreenGameMode(v) => self.displays.auto_fullscreen_game_mode = v,
            Message::ToggleCasSharpening(v) => self.displays.cas_sharpening = v,
            Message::SetCasSharpness(pct) => {
                self.displays.cas_sharpness = (pct.clamp(0, 100) as f32) / 100.0;
            }
            Message::SetDisplayScale(s) => self.displays.scale_pct = s,
            Message::SetDisplayResolution(resolution) => self.displays.resolution = resolution,
            Message::SetSecondaryScale(s) => self.displays.secondary_scale_pct = s,
            Message::SetDisplayArrangement(a) => self.displays.arrangement = a,
            Message::SetDisplayOffsetY(y) => self.displays.offset_y = y,
            Message::SelectDisplayCard(id) => self.selected_display = id,
            Message::RefreshDisplays => {
                self.detected_displays = system::detect_drm_outputs();
                self.status_message = Some(
                    self.lang()
                        .tr_en("Display outputs refreshed.", "Ekran çıkışları yenilendi.")
                        .into(),
                );
            }
            Message::SetBrightness(b) => {
                self.displays.brightness_pct = b;
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let bctl_ok = Command::new("brightnessctl")
                                .args(["set", &format!("{b}%")])
                                .stdout(std::process::Stdio::null())
                                .stderr(std::process::Stdio::null())
                                .status()
                                .is_ok_and(|s| s.success());
                            if bctl_ok {
                                return Ok(());
                            }
                            let ddc_ok = Command::new("ddcutil")
                                .args(["setvcp", "10", &b.to_string()])
                                .stdout(std::process::Stdio::null())
                                .stderr(std::process::Stdio::null())
                                .status()
                                .is_ok_and(|s| s.success());
                            if ddc_ok {
                                Ok(())
                            } else {
                                Err("unavailable".into())
                            }
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Message::BrightnessApplied,
                );
            }
            Message::BrightnessApplied(res) => {
                let lang = self.lang();
                self.status_message = Some(match res {
                    Ok(()) => lang
                        .tr_en("Brightness updated.", "Parlaklık güncellendi.")
                        .into(),
                    Err(_) => lang
                        .tr_en(
                            "Brightness control unavailable: install brightnessctl or ddcutil.",
                            "Parlaklık denetimi kullanılamıyor: brightnessctl veya ddcutil kurun.",
                        )
                        .into(),
                });
            }
            Message::ToggleDisplayHdr(v) => {
                self.displays.hdr_enabled = v;
                if self.accessibility.screen_reader {
                    let lang = self.lang();
                    corten_services::a11y::announce_screen_reader(if v {
                        lang.tr_en(
                            "HDR10 and wide dynamic range enabled",
                            "HDR10 ve geniş dinamik aralık etkinleştirildi",
                        )
                    } else {
                        lang.tr_en(
                            "HDR disabled, standard SDR mode",
                            "HDR devre dışı bırakıldı, standart SDR modu",
                        )
                    });
                }
            }
            Message::SetDisplayColorSpace(cs) => {
                self.displays.color_space = cs.clone();
                if self.accessibility.screen_reader {
                    let label =
                        corten_services::color_management::ColorSpace::parse_str(&cs).label();
                    corten_services::a11y::announce_screen_reader(&format!(
                        "{}: {}",
                        self.lang().tr_en("Color space", "Renk uzayı"),
                        label
                    ));
                }
            }
            Message::SetDisplayMaxLuminance(nits) => {
                self.displays.max_luminance_nits = Some(nits);
            }
            Message::ChooseIccProfile => {
                let title = self.lang().tr_en("Choose ICC Profile", "ICC Profili Seç");
                return iced::Task::perform(
                    corten_services::portal::open_file(title, false),
                    Message::IccProfileSelected,
                );
            }
            Message::IccProfileSelected(result) => match result {
                Ok(uris) => {
                    if let Some(uri) = uris.first() {
                        let path =
                            corten_services::portal::file_uri_to_path(uri).unwrap_or_else(|_| {
                                uri.strip_prefix("file://").unwrap_or(uri).to_string()
                            });
                        let label = parse_icc_display_label(&path);
                        self.cached_icc_desc = Some((path.clone(), label));
                        self.displays.icc_profile = Some(path);
                        self.status_message = Some(
                            self.lang()
                                .tr_en(
                                    "Monitor ICC color profile selected.",
                                    "Monitör ICC renk profili seçildi.",
                                )
                                .into(),
                        );
                        if self.accessibility.screen_reader {
                            corten_services::a11y::announce_screen_reader(self.lang().tr_en(
                                "Monitor ICC color profile loaded",
                                "Monitör ICC renk profili yüklendi",
                            ));
                        }
                    }
                }
                Err(error) => {
                    self.status_message = Some(format!(
                        "{}: {error}",
                        self.lang()
                            .tr_en("Failed to choose ICC profile", "ICC profili seçilemedi")
                    ));
                }
            },
            Message::ClearIccProfile => {
                self.displays.icc_profile = None;
                self.cached_icc_desc = None;
                if self.accessibility.screen_reader {
                    corten_services::a11y::announce_screen_reader(
                        self.lang()
                            .tr_en("ICC profile removed", "ICC profili kaldırıldı"),
                    );
                }
            }
            Message::ToggleXwaylandZeroScaling(v) => {
                self.displays.xwayland_force_zero_scaling = v;
            }
            // Sound handlers
            Message::SetOutputVolume(v) => {
                self.sound.output_volume = v;
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            corten_services::pipewire::set_volume("@DEFAULT_AUDIO_SINK@", v)
                                .map_err(|e| e.to_string())
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Message::LiveSoundApplied,
                );
            }
            Message::SetInputVolume(v) => {
                self.sound.input_volume = v;
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            corten_services::pipewire::set_volume("@DEFAULT_AUDIO_SOURCE@", v)
                                .map_err(|e| e.to_string())
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Message::LiveSoundApplied,
                );
            }
            Message::SetOutputDevice(device) => self.sound.output_device = device,
            Message::ToggleMuteSound(v) => {
                self.sound.mute_output = v;
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            corten_services::pipewire::set_mute("@DEFAULT_AUDIO_SINK@", v)
                                .map_err(|e| e.to_string())
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Message::LiveSoundApplied,
                );
            }
            Message::RefreshAudioSinks => {
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(corten_services::pipewire::list_sinks)
                            .await
                            .unwrap_or_default()
                    },
                    Message::AudioSinksRefreshed,
                );
            }
            Message::AudioSinksRefreshed(sinks) => {
                self.audio_sinks = sinks;
            }
            Message::SelectAudioSink(id) => {
                self.sound.output_device = id.to_string();
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            corten_services::pipewire::set_default_sink(id)
                                .map_err(|e| e.to_string())
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Message::LiveSoundApplied,
                );
            }
            // Bluetooth & Network handlers (always via spawn_blocking to avoid nested Tokio runtime panic)
            Message::ToggleBluetoothPower(p) => {
                self.bluetooth_powered = p;
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let ok = corten_services::bluetooth::set_powered(p);
                            let err = if ok {
                                None
                            } else {
                                Some("Failed to change Bluetooth adapter power".to_string())
                            };
                            let (powered, _) = corten_services::bluetooth::status();
                            let devices = corten_services::bluetooth::list_devices();
                            (err, powered, devices)
                        })
                        .await
                        .unwrap_or_else(|e| (Some(e.to_string()), p, Vec::new()))
                    },
                    |(err, powered, devices)| Message::BluetoothActionResult(err, powered, devices),
                );
            }
            Message::ToggleBluetoothDevice(path, currently_connected) => {
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let err = corten_services::bluetooth::toggle_device_connection(
                                &path,
                                currently_connected,
                            )
                            .err()
                            .map(|e| e.to_string());
                            let (powered, _) = corten_services::bluetooth::status();
                            let devices = corten_services::bluetooth::list_devices();
                            (err, powered, devices)
                        })
                        .await
                        .unwrap_or_else(|e| (Some(e.to_string()), false, Vec::new()))
                    },
                    |(err, powered, devices)| Message::BluetoothActionResult(err, powered, devices),
                );
            }
            Message::RefreshBluetooth => {
                let bt_task = iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(|| {
                            let (powered, _) = corten_services::bluetooth::status();
                            let devices = corten_services::bluetooth::list_devices();
                            (powered, devices)
                        })
                        .await
                        .unwrap_or_default()
                    },
                    |(powered, devices)| Message::BluetoothRefreshed(powered, devices),
                );
                let vpn_task = iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(corten_services::network::list_vpn_profiles)
                            .await
                            .unwrap_or_default()
                    },
                    Message::VpnListRefreshed,
                );
                return iced::Task::batch([bt_task, vpn_task]);
            }
            Message::BluetoothRefreshed(powered, devices) => {
                self.bluetooth_powered = powered;
                self.bluetooth_devices = devices;
            }
            Message::BluetoothActionResult(err, powered, devices) => {
                self.bluetooth_powered = powered;
                self.bluetooth_devices = devices;
                if let Some(err) = err {
                    self.status_message = Some(format!(
                        "{}: {err}",
                        self.lang().tr_en("Bluetooth error", "Bluetooth hatası")
                    ));
                }
            }
            Message::VpnListRefreshed(profiles) => {
                self.vpn_profiles = profiles;
            }
            Message::ScanWifi => {
                self.wifi_scanning = true;
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(corten_services::network::scan_wifi)
                            .await
                            .unwrap_or_default()
                    },
                    Message::WifiScanned,
                );
            }
            Message::WifiScanned(networks) => {
                self.wifi_scanning = false;
                self.wifi_networks = networks;
            }
            Message::SelectWifiSsid(ssid) => {
                self.selected_wifi_ssid = ssid;
            }
            Message::WifiPasswordChanged(pw) => {
                self.wifi_password = pw;
            }
            Message::ConnectWifi => {
                let ssid = self.selected_wifi_ssid.trim().to_string();
                if ssid.is_empty() {
                    self.status_message = Some(
                        self.lang()
                            .tr_en(
                                "Select or enter a Wi-Fi SSID first.",
                                "Önce bir Wi-Fi ağı (SSID) seçin veya girin.",
                            )
                            .into(),
                    );
                    return iced::Task::none();
                }
                let pw = self.wifi_password.clone();
                self.status_message = Some(format!(
                    "{}: {ssid}...",
                    self.lang()
                        .tr_en("Connecting to Wi-Fi", "Wi-Fi ağına bağlanılıyor")
                ));
                return iced::Task::perform(
                    async move {
                        let ssid_for_task = ssid.clone();
                        let ok = tokio::task::spawn_blocking(move || {
                            corten_services::network::connect_wifi(&ssid_for_task, &pw)
                        })
                        .await
                        .unwrap_or(false);
                        (ssid, ok)
                    },
                    |(ssid, ok)| Message::WifiConnected(ssid, ok),
                );
            }
            Message::WifiConnected(ssid, ok) => {
                let lang = self.lang();
                self.status_message = Some(if ok {
                    format!(
                        "{}: {ssid}",
                        lang.tr_en("Connected to Wi-Fi", "Wi-Fi bağlantısı kuruldu")
                    )
                } else {
                    format!(
                        "{}: {ssid}",
                        lang.tr_en("Failed to connect to Wi-Fi", "Wi-Fi bağlantısı başarısız")
                    )
                });
            }
            Message::CopyHotspotCredentials => {
                let payload = corten_services::network::generate_wifi_qr_payload(
                    &self.hotspot_ssid,
                    &self.hotspot_password,
                );
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            use std::io::Write;
                            let Ok(mut child) = Command::new("wl-copy")
                                .stdin(std::process::Stdio::piped())
                                .spawn()
                            else {
                                return false;
                            };
                            if let Some(stdin) = child.stdin.as_mut() {
                                let _ = stdin.write_all(payload.as_bytes());
                            }
                            child.wait().is_ok_and(|s| s.success())
                        })
                        .await
                        .unwrap_or(false)
                    },
                    Message::HotspotCredentialsCopied,
                );
            }
            Message::HotspotCredentialsCopied(ok) => {
                let lang = self.lang();
                self.status_message = Some(
                    if ok {
                        lang.tr_en(
                            "Wi-Fi credentials copied to clipboard.",
                            "Wi-Fi bilgileri panoya kopyalandı.",
                        )
                    } else {
                        lang.tr_en(
                            "Failed to copy (wl-copy not found).",
                            "Kopyalanamadı (wl-copy bulunamadı).",
                        )
                    }
                    .into(),
                );
            }
            // AI handlers
            Message::ToggleAiEnabled(v) => self.ai.enabled = v,
            Message::SetAiBackendUrl(url) => self.ai.backend_url = url,
            Message::SetAiSelectedModel(model) => self.ai.selected_model = model,
            Message::CheckAiEndpoint => {
                self.ai_endpoint_reachable = None;
                let url = self.ai.backend_url.clone();
                return iced::Task::perform(
                    check_endpoint_reachable(url),
                    Message::AiEndpointChecked,
                );
            }
            Message::ToggleAiGameGpuRelease(v) => self.ai.auto_gpu_release_on_game = v,
            // Power handlers
            Message::SetPowerProfile(p) => self.power.power_profile = p,
            Message::SetScreenSleep(m) => self.power.screen_sleep_mins = m,
            Message::SetSuspendMins(m) => self.power.suspend_mins = m,
            Message::ToggleAutoPowerAcBattery(v) => self.power.auto_power_ac_battery = v,
            Message::SetAcPowerProfile(p) => self.power.ac_power_profile = p,
            Message::SetBatteryPowerProfile(p) => self.power.battery_power_profile = p,
            Message::SetBatteryRefreshHz(hz) => self.power.battery_refresh_hz = hz,
            Message::PowerStatusRefreshed(bat, prof) => {
                self.upower_status = Some((bat, prof));
            }
            // Accessibility handlers
            Message::ToggleHighContrast(v) => {
                self.accessibility.high_contrast = v;
                if self.accessibility.screen_reader {
                    let lang = self.lang();
                    corten_services::a11y::announce_screen_reader(if v {
                        lang.tr_en("High Contrast On", "Yüksek Karşıtlık Açık")
                    } else {
                        lang.tr_en("High Contrast Off", "Yüksek Karşıtlık Kapalı")
                    });
                }
            }
            Message::SelectColorFilter(f) => {
                self.accessibility.color_filter = f;
                if self.accessibility.screen_reader {
                    corten_services::a11y::announce_screen_reader(&format!(
                        "{}: {:?}",
                        self.lang().tr_en("Color Filter", "Renk Filtresi"),
                        f
                    ));
                }
            }
            Message::ChangeFontScale(s) => {
                self.accessibility.font_scale = s;
                if self.accessibility.screen_reader {
                    corten_services::a11y::announce_screen_reader(&format!(
                        "{}: {:.2}x",
                        self.lang().tr_en("Text Scale", "Metin Ölçeği"),
                        s
                    ));
                }
            }
            Message::ToggleLargeCursor(v) => {
                self.accessibility.large_cursor = v;
                if self.accessibility.screen_reader {
                    let lang = self.lang();
                    corten_services::a11y::announce_screen_reader(if v {
                        lang.tr_en("Large Cursor On", "Büyük İmleç Açık")
                    } else {
                        lang.tr_en("Large Cursor Off", "Büyük İmleç Kapalı")
                    });
                }
            }
            Message::ToggleHighVisFocusRing(v) => {
                self.accessibility.high_vis_focus_ring = v;
                if self.accessibility.screen_reader {
                    let lang = self.lang();
                    corten_services::a11y::announce_screen_reader(if v {
                        lang.tr_en(
                            "High-Visibility Focus Ring On",
                            "Yüksek Görünürlüklü Odak Çerçevesi Açık",
                        )
                    } else {
                        lang.tr_en(
                            "High-Visibility Focus Ring Off",
                            "Yüksek Görünürlüklü Odak Çerçevesi Kapalı",
                        )
                    });
                }
            }
            Message::ToggleSoundFeedback(v) => {
                self.accessibility.sound_feedback = v;
                if self.accessibility.screen_reader {
                    let lang = self.lang();
                    corten_services::a11y::announce_screen_reader(if v {
                        lang.tr_en("Sound Feedback On", "Sesli Geri Bildirim Açık")
                    } else {
                        lang.tr_en("Sound Feedback Off", "Sesli Geri Bildirim Kapalı")
                    });
                }
            }
            Message::ToggleScreenReader(v) => {
                self.accessibility.screen_reader = v;
                let lang = self.lang();
                corten_services::a11y::announce_screen_reader(if v {
                    lang.tr_en("Screen Reader Enabled", "Ekran Okuyucu Aktifleştirildi")
                } else {
                    lang.tr_en("Screen Reader Disabled", "Ekran Okuyucu Devre Dışı")
                });
            }
            Message::UpdateShortcut(action, chord) => {
                let conflict = self.find_shortcut_conflict(&chord, Some(&action));
                self.compositor.keybindings.set_binding(&action, chord);
                if let Some(conflict_name) = conflict {
                    self.status_message = Some(format!(
                        "{}: {conflict_name}",
                        self.lang().tr_en(
                            "Warning: shortcut conflicts with",
                            "Uyarı: kısayol şununla çakışıyor",
                        )
                    ));
                } else {
                    self.status_message = None;
                }
            }
            Message::CustomShortcutNameChanged(v) => {
                self.custom_shortcut_name = v;
            }
            Message::CustomShortcutChordChanged(v) => {
                self.custom_shortcut_chord = v;
            }
            Message::CustomShortcutCommandChanged(v) => {
                self.custom_shortcut_command = v;
            }
            Message::AddCustomShortcut => {
                let chord = self.custom_shortcut_chord.trim().to_string();
                let command = self.custom_shortcut_command.trim().to_string();
                if chord.is_empty() || command.is_empty() {
                    self.status_message = Some(
                        self.lang()
                            .tr_en(
                                "Shortcut chord and command are required.",
                                "Kısayol tuş kombinasyonu ve komut alanları zorunludur.",
                            )
                            .into(),
                    );
                } else if let Some(conflict) = self.find_shortcut_conflict(&chord, None) {
                    self.status_message = Some(format!(
                        "{}: {conflict}",
                        self.lang().tr_en(
                            "Shortcut chord is already bound to",
                            "Bu tuş kombinasyonu zaten şuna atanmış",
                        )
                    ));
                } else {
                    let name = if self.custom_shortcut_name.trim().is_empty() {
                        command.clone()
                    } else {
                        self.custom_shortcut_name.trim().to_string()
                    };
                    self.compositor.keybindings.custom.push(
                        corten_config::CustomKeybindingConfig {
                            name,
                            chord,
                            command,
                        },
                    );
                    self.custom_shortcut_name.clear();
                    self.custom_shortcut_chord.clear();
                    self.custom_shortcut_command.clear();
                }
            }
            Message::RemoveCustomShortcut(idx) => {
                if idx < self.compositor.keybindings.custom.len() {
                    self.compositor.keybindings.custom.remove(idx);
                }
            }
            Message::ApplyLayoutPreset(preset) => {
                let preset_label = self.apply_preset_in_memory(preset);
                let _ = ConfigManager::<AppearanceConfig>::load_or_default("appearance")
                    .and_then(|mut cm| cm.update(self.appearance.clone()));
                let _ = ConfigManager::<PanelSettingsConfig>::load_or_default("panel")
                    .and_then(|mut cm| cm.update(self.panel.clone()));
                let _ = ConfigManager::<LauncherSettingsConfig>::load_or_default("launcher")
                    .and_then(|mut cm| cm.update(self.launcher.clone()));
                let _ = ConfigManager::<CompositorSettingsConfig>::load_or_default("compositor")
                    .and_then(|mut cm| cm.update(self.compositor.clone()));
                self.dirty.appearance = false;
                self.dirty.panel = false;
                self.dirty.launcher = false;
                self.dirty.compositor = false;
                self.has_unsaved_changes = self.dirty.any();
                self.sync_current_toolkit_theme();
                let lang = self.lang();
                self.status_message = Some(if lang == Language::Tr {
                    format!("{preset_label} düzeni uygulandı; servisler güncelleniyor...")
                } else {
                    format!("{preset_label} preset applied; reloading services...")
                });
                return iced::Task::perform(reload_running_services(true), Message::ReloadResult);
            }
            Message::ExportDesktopProfile => {
                let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
                let out_path = std::path::PathBuf::from(home).join("corten_desktop_profile.toml");
                let bundle = DesktopProfileBundle {
                    appearance: self.appearance.clone(),
                    panel: self.panel.clone(),
                    launcher: self.launcher.clone(),
                    compositor: self.compositor.clone(),
                    widgets: self.widgets.clone(),
                };
                match toml::to_string_pretty(&bundle) {
                    Ok(serialized) => match std::fs::write(&out_path, serialized) {
                        Ok(()) => {
                            self.status_message = Some(format!(
                                "{}: {}",
                                self.lang().tr_en(
                                    "Full desktop profile exported",
                                    "Tam masaüstü profili dışa aktarıldı",
                                ),
                                out_path.display()
                            ));
                        }
                        Err(err) => {
                            self.status_message = Some(format!(
                                "{}: {} ({})",
                                self.lang().tr_en(
                                    "Failed to export desktop profile",
                                    "Masaüstü profili dışa aktarılamadı",
                                ),
                                out_path.display(),
                                err
                            ));
                        }
                    },
                    Err(err) => {
                        self.status_message = Some(format!(
                            "{}: {}",
                            self.lang().tr_en(
                                "Profile serialization failed",
                                "Profil serileştirme başarısız",
                            ),
                            err
                        ));
                    }
                }
            }
            Message::ImportDesktopProfile => {
                let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
                let in_path = std::path::PathBuf::from(home).join("corten_desktop_profile.toml");
                if let Ok(content) = std::fs::read_to_string(&in_path) {
                    match toml::from_str::<DesktopProfileBundle>(&content) {
                        Ok(bundle) => {
                            self.appearance = bundle.appearance;
                            self.panel = bundle.panel;
                            self.launcher = bundle.launcher;
                            self.compositor = bundle.compositor;
                            self.widgets = bundle.widgets;
                            let _ =
                                ConfigManager::<AppearanceConfig>::load_or_default("appearance")
                                    .and_then(|mut cm| cm.update(self.appearance.clone()));
                            let _ = ConfigManager::<PanelSettingsConfig>::load_or_default("panel")
                                .and_then(|mut cm| cm.update(self.panel.clone()));
                            let _ = ConfigManager::<LauncherSettingsConfig>::load_or_default(
                                "launcher",
                            )
                            .and_then(|mut cm| cm.update(self.launcher.clone()));
                            let _ = ConfigManager::<CompositorSettingsConfig>::load_or_default(
                                "compositor",
                            )
                            .and_then(|mut cm| cm.update(self.compositor.clone()));
                            let _ =
                                ConfigManager::<WidgetsSettingsConfig>::load_or_default("widgets")
                                    .and_then(|mut cm| cm.update(self.widgets.clone()));
                            self.dirty.appearance = false;
                            self.dirty.panel = false;
                            self.dirty.launcher = false;
                            self.dirty.compositor = false;
                            self.dirty.widgets = false;
                            self.has_unsaved_changes = self.dirty.any();
                            self.sync_current_toolkit_theme();
                            self.status_message = Some(format!(
                                "{}: {}",
                                self.lang().tr_en(
                                    "Desktop profile imported & applied",
                                    "Masaüstü profili içe aktarıldı ve uygulandı",
                                ),
                                in_path.display()
                            ));
                            return iced::Task::perform(
                                reload_running_services(true),
                                Message::ReloadResult,
                            );
                        }
                        Err(err) => {
                            self.status_message = Some(format!(
                                "{}: {}",
                                self.lang().tr_en(
                                    "Invalid desktop profile TOML",
                                    "Geçersiz masaüstü profili TOML dosyası",
                                ),
                                err
                            ));
                        }
                    }
                } else {
                    self.status_message = Some(format!(
                        "{}: {}",
                        self.lang().tr_en(
                            "Profile file not found",
                            "İçe aktarılacak profil dosyası bulunamadı",
                        ),
                        in_path.display()
                    ));
                }
            }
            Message::ResetShortcutsToDefault => {
                self.compositor.keybindings = corten_config::KeybindingsConfig::default();
                self.status_message = Some(
                    self.lang()
                        .tr_en(
                            "Shortcuts reset to defaults. Press 'Save Changes' to apply.",
                            "Kısayollar varsayılanlara sıfırlandı. Uygulanması için 'Değişiklikleri Kaydet'e basın.",
                        )
                        .into(),
                );
            }
            Message::ToggleLiveWallpaperShader(v) => {
                self.appearance.live_wallpaper_shader = v;
            }
            Message::ToggleDesktopIcons(v) => {
                self.appearance.desktop_icons_enabled = v;
            }
            Message::UpdateSecondaryWallpaperPath(p) => {
                self.appearance.secondary_wallpaper_path = p;
            }
            Message::ExtractWallpaperPalette => {
                let wp_path_str = self.appearance.wallpaper_path.trim().to_string();
                self.status_message = Some(
                    self.lang()
                        .tr_en(
                            "Extracting color palette from wallpaper...",
                            "Duvar kâğıdından renk paleti çıkarılıyor...",
                        )
                        .into(),
                );
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let wp_path = std::path::Path::new(&wp_path_str);
                            let img = ::image::io::Reader::open(wp_path).ok()?.decode().ok()?;
                            let rgb = img.thumbnail(64, 64).to_rgb8();
                            let mut best: Option<(f32, u8, u8, u8)> = None;
                            for px in rgb.pixels() {
                                let [r, g, b] = px.0;
                                let max_c = r.max(g).max(b) as f32 / 255.0;
                                let min_c = r.min(g).min(b) as f32 / 255.0;
                                let sat = if max_c > 0.01 {
                                    (max_c - min_c) / max_c
                                } else {
                                    0.0
                                };
                                let lum = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32)
                                    / 255.0;
                                if (0.32..=0.82).contains(&lum) && sat >= 0.25 {
                                    let score = sat * 2.0 + (1.0 - (lum - 0.55).abs());
                                    if best.is_none_or(|(bs, _, _, _)| score > bs) {
                                        best = Some((score, r, g, b));
                                    }
                                }
                            }
                            let (_, ar, ag, ab) = best?;
                            Some((ar, ag, ab, PatinaVariant::match_from_rgb(ar, ag, ab)))
                        })
                        .await
                        .ok()
                        .flatten()
                    },
                    Message::WallpaperPaletteExtracted,
                );
            }
            Message::WallpaperPaletteExtracted(extracted) => {
                let (hex_color, patina) = if let Some((r, g, b, pat)) = extracted {
                    (format!("#{:02X}{:02X}{:02X}", r, g, b), pat)
                } else {
                    let lower = self.appearance.wallpaper_path.to_lowercase();
                    let pat = if lower.contains("emerald")
                        || lower.contains("forest")
                        || lower.contains("verdigris")
                    {
                        PatinaVariant::Verdigris
                    } else if lower.contains("titanium")
                        || lower.contains("steel")
                        || lower.contains("arctic")
                    {
                        PatinaVariant::Titanium
                    } else if lower.contains("molten")
                        || lower.contains("amber")
                        || lower.contains("solar")
                    {
                        PatinaVariant::Molten
                    } else {
                        PatinaVariant::Rust
                    };
                    let (prim, _) = pat.colors();
                    (
                        format!(
                            "#{:02X}{:02X}{:02X}",
                            (prim.r * 255.0) as u8,
                            (prim.g * 255.0) as u8,
                            (prim.b * 255.0) as u8
                        ),
                        pat,
                    )
                };
                self.appearance.patina = patina.code().to_string();
                self.appearance.accent_color = hex_color.clone();
                if let Ok(mut cm) = ConfigManager::<AppearanceConfig>::load_or_default("appearance")
                {
                    let mut cfg = cm.get().clone();
                    cfg.patina = patina.code().to_string();
                    cfg.accent_color = hex_color;
                    let _ = cm.update(cfg);
                }
                self.sync_current_toolkit_theme();
                self.status_message = Some(format!(
                    "{}: {} ({})",
                    self.lang().tr_en(
                        "Color palette extracted and applied from wallpaper",
                        "Duvar kâğıdından renk paleti çıkarıldı ve uygulandı",
                    ),
                    patina.name(),
                    self.appearance.accent_color
                ));
                return iced::Task::perform(reload_running_services(true), Message::ReloadResult);
            }
            Message::ExportThemePack => {
                let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
                let out_path = std::path::PathBuf::from(home).join("corten_theme_pack.toml");
                match toml::to_string_pretty(&self.appearance) {
                    Ok(serialized) => match std::fs::write(&out_path, serialized) {
                        Ok(()) => {
                            self.status_message = Some(format!(
                                "{}: {}",
                                self.lang()
                                    .tr_en("Theme pack exported", "Tema paketi dışa aktarıldı"),
                                out_path.display()
                            ));
                        }
                        Err(err) => {
                            self.status_message = Some(format!(
                                "{}: {}",
                                self.lang()
                                    .tr_en("Failed to write theme pack", "Tema paketi yazılamadı"),
                                err
                            ));
                        }
                    },
                    Err(err) => {
                        self.status_message = Some(format!(
                            "{}: {}",
                            self.lang().tr_en(
                                "Failed to serialize theme pack",
                                "Tema paketi serileştirilemedi"
                            ),
                            err
                        ));
                    }
                }
            }
            Message::ImportThemePack => {
                let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
                let in_path = std::path::PathBuf::from(home).join("corten_theme_pack.toml");
                match std::fs::read_to_string(&in_path) {
                    Ok(content) => match toml::from_str::<AppearanceConfig>(&content) {
                        Ok(imported) => {
                            self.appearance = imported;
                            match ConfigManager::<AppearanceConfig>::load_or_default("appearance")
                                .and_then(|mut cm| cm.update(self.appearance.clone()))
                            {
                                Ok(()) => {
                                    self.dirty.appearance = false;
                                    self.has_unsaved_changes = self.dirty.any();
                                    self.sync_current_toolkit_theme();
                                    self.status_message = Some(format!(
                                        "{}: {}",
                                        self.lang().tr_en(
                                            "Theme pack imported and applied",
                                            "Tema paketi içe aktarıldı ve uygulandı",
                                        ),
                                        in_path.display()
                                    ));
                                    return iced::Task::perform(
                                        reload_running_services(true),
                                        Message::ReloadResult,
                                    );
                                }
                                Err(err) => {
                                    self.dirty.appearance = true;
                                    self.has_unsaved_changes = self.dirty.any();
                                    self.status_message = Some(format!(
                                        "{}: {}",
                                        self.lang().tr_en(
                                            "Theme pack loaded, but failed to save",
                                            "Tema paketi yüklendi ancak kaydedilemedi",
                                        ),
                                        err
                                    ));
                                }
                            }
                        }
                        Err(err) => {
                            self.status_message = Some(format!(
                                "{}: {}",
                                self.lang().tr_en(
                                    "Invalid theme pack file",
                                    "Geçersiz tema paketi dosyası"
                                ),
                                err
                            ));
                        }
                    },
                    Err(_) => {
                        self.status_message = Some(format!(
                            "{}: {}",
                            self.lang().tr_en(
                                "Theme file to import not found",
                                "İçe aktarılacak tema dosyası bulunamadı",
                            ),
                            in_path.display()
                        ));
                    }
                }
            }
            Message::SetSwipe3Fingers(action) => {
                self.input.swipe_3_fingers = action;
            }
            Message::SetSwipe4Fingers(action) => {
                self.input.swipe_4_fingers = action;
            }
            Message::SetTabletPressureCurve(curve) => {
                self.input.tablet_pressure_curve = curve;
            }
            Message::ToggleTabletLeftHanded(v) => {
                self.input.tablet_left_handed = v;
            }
            Message::RuleAppIdChanged(v) => {
                self.new_rule_app_id = v;
            }
            Message::RuleWorkspaceChanged(v) => {
                self.new_rule_workspace = v;
            }
            Message::ToggleRuleFloating(v) => {
                self.new_rule_floating = v;
            }
            Message::ToggleRuleSticky(v) => {
                self.new_rule_sticky = v;
            }
            Message::AddWindowRule => {
                let app_id = self.new_rule_app_id.trim().to_string();
                if app_id.is_empty() {
                    self.status_message = Some(
                        self.lang()
                            .tr_en(
                                "App ID is required for a window rule.",
                                "Pencere kuralı için Uygulama Kimliği (App ID) zorunludur.",
                            )
                            .into(),
                    );
                } else {
                    let ws_trimmed = self.new_rule_workspace.trim();
                    let parsed_ws = if ws_trimmed.is_empty() {
                        Some(None)
                    } else if let Ok(w) = ws_trimmed.parse::<usize>()
                        && (1..=9).contains(&w)
                    {
                        Some(Some(w))
                    } else {
                        None
                    };
                    if let Some(ws) = parsed_ws {
                        self.compositor
                            .window_rules
                            .push(corten_config::WindowRuleConfig {
                                app_id: Some(app_id),
                                workspace: ws,
                                floating: Some(self.new_rule_floating),
                                sticky: Some(self.new_rule_sticky),
                                ..Default::default()
                            });
                        self.new_rule_app_id.clear();
                        self.status_message = Some(
                            self.lang()
                                .tr_en("New window rule added.", "Yeni pencere kuralı eklendi.")
                                .into(),
                        );
                    } else {
                        self.status_message = Some(
                            self.lang()
                                .tr_en(
                                    "Workspace must be between 1 and 9 (or empty).",
                                    "Çalışma alanı 1 ile 9 arasında olmalıdır (veya boş bırakın).",
                                )
                                .into(),
                        );
                    }
                }
            }
            Message::RemoveWindowRule(idx) => {
                if idx < self.compositor.window_rules.len() {
                    self.compositor.window_rules.remove(idx);
                }
            }
            Message::ToggleVpnProfile(name, currently_active) => {
                return iced::Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let ok =
                                corten_services::network::set_vpn_active(&name, !currently_active);
                            let list = corten_services::network::list_vpn_profiles();
                            (ok, list)
                        })
                        .await
                        .unwrap_or_default()
                    },
                    |(ok, list)| Message::VpnToggled(ok, list),
                );
            }
            Message::VpnToggled(ok, profiles) => {
                self.vpn_profiles = profiles;
                if !ok {
                    self.status_message = Some(
                        self.lang()
                            .tr_en(
                                "Failed to toggle VPN profile (check NetworkManager).",
                                "VPN profili değiştirilemedi (NetworkManager kontrol edin).",
                            )
                            .into(),
                    );
                }
            }
            Message::HotspotSsidChanged(v) => {
                self.hotspot_ssid = v;
            }
            Message::HotspotPasswordChanged(v) => {
                self.hotspot_password = v;
            }
            Message::ToggleWifiHotspot => {
                let target_active = !self.hotspot_active;
                let ssid = self.hotspot_ssid.clone();
                let password = self.hotspot_password.clone();
                if target_active {
                    let lang = self.lang();
                    if ssid.trim().is_empty() {
                        self.status_message = Some(
                            lang.tr_en(
                                "Hotspot SSID cannot be empty.",
                                "Hotspot ağ adı (SSID) boş olamaz.",
                            )
                            .into(),
                        );
                        return iced::Task::none();
                    }
                    if password.len() < 8 {
                        self.status_message = Some(
                            lang.tr_en(
                                "Hotspot password must be at least 8 characters.",
                                "Hotspot parolası en az 8 karakter olmalıdır.",
                            )
                            .into(),
                        );
                        return iced::Task::none();
                    }
                }
                return iced::Task::perform(
                    async move {
                        let ok = tokio::task::spawn_blocking(move || {
                            if target_active {
                                corten_services::network::start_wifi_hotspot(&ssid, &password)
                            } else {
                                corten_services::network::stop_wifi_hotspot()
                            }
                        })
                        .await
                        .unwrap_or(false);
                        (target_active, ok)
                    },
                    |(target_active, ok)| Message::HotspotToggled(target_active, ok),
                );
            }
            Message::HotspotToggled(target_active, ok) => {
                let lang = self.lang();
                if target_active {
                    self.hotspot_active = ok;
                    self.status_message = Some(if ok {
                        format!(
                            "{}: {}",
                            lang.tr_en("Wi-Fi Hotspot started", "Wi-Fi Hotspot başlatıldı"),
                            self.hotspot_ssid
                        )
                    } else {
                        lang.tr_en(
                            "Failed to start Wi-Fi Hotspot (check NetworkManager / Wi-Fi adapter).",
                            "Wi-Fi Hotspot başlatılamadı (NetworkManager / Wi-Fi kartı kontrol edin).",
                        )
                        .into()
                    });
                } else if ok {
                    self.hotspot_active = false;
                    self.status_message = Some(
                        lang.tr_en(
                            "Wi-Fi Hotspot access point stopped.",
                            "Wi-Fi Hotspot erişim noktası kapatıldı.",
                        )
                        .into(),
                    );
                } else {
                    self.status_message = Some(
                        lang.tr_en(
                            "Failed to stop Wi-Fi Hotspot.",
                            "Wi-Fi Hotspot durdurulamadı.",
                        )
                        .into(),
                    );
                }
            }
            Message::DiscardChanges => {
                let current_cat = self.category;
                *self = Self::default();
                self.category = current_cat;
                self.sync_current_toolkit_theme();
                self.status_message = Some(
                    self.lang()
                        .tr_en(
                            "Unsaved changes discarded.",
                            "Kaydedilmemiş değişiklikler geri alındı.",
                        )
                        .into(),
                );
            }
            Message::SaveSettings => {
                let mut save_errors = Vec::new();
                let mut runtime_warnings = Vec::new();
                let notify_wallpaper = self.dirty.appearance;
                let mut saved_any = false;

                macro_rules! save_if_dirty {
                    ($flag:expr_2021, $config_type:ty, $name:literal, $value:expr_2021) => {
                        if $flag {
                            match ConfigManager::<$config_type>::load_or_default($name)
                                .and_then(|mut manager| manager.update($value))
                            {
                                Ok(()) => {
                                    $flag = false;
                                    saved_any = true;
                                }
                                Err(error) => {
                                    save_errors.push(format!("{}: {}", $name, error));
                                }
                            }
                        }
                    };
                }

                if self.dirty.input {
                    match system::validate_input(&self.input) {
                        Ok(()) => {
                            save_if_dirty!(
                                self.dirty.input,
                                InputSettingsConfig,
                                "input",
                                self.input.clone()
                            );
                        }
                        Err(error) => {
                            save_errors.push(format!("input: {error}"));
                        }
                    }
                }

                let mut sound_to_apply = None;
                if self.dirty.sound {
                    save_if_dirty!(
                        self.dirty.sound,
                        SoundSettingsConfig,
                        "sound",
                        self.sound.clone()
                    );
                    sound_to_apply = Some(self.sound.clone());
                }

                let mut power_to_apply = None;
                if self.dirty.power {
                    save_if_dirty!(
                        self.dirty.power,
                        PowerSettingsConfig,
                        "power",
                        self.power.clone()
                    );
                    power_to_apply = Some(self.power.clone());
                }

                if self.dirty.displays {
                    if let Err(error) = system::apply_display(&self.displays) {
                        runtime_warnings.push(format!("display: {error}"));
                    }
                    save_if_dirty!(
                        self.dirty.displays,
                        DisplaySettingsConfig,
                        "displays",
                        self.displays.clone()
                    );
                }

                if self.dirty.appearance {
                    save_if_dirty!(
                        self.dirty.appearance,
                        AppearanceConfig,
                        "appearance",
                        self.appearance.clone()
                    );
                    if !self.dirty.appearance {
                        self.sync_current_toolkit_theme();
                    }
                }

                save_if_dirty!(
                    self.dirty.panel,
                    PanelSettingsConfig,
                    "panel",
                    self.panel.clone()
                );
                save_if_dirty!(
                    self.dirty.launcher,
                    LauncherSettingsConfig,
                    "launcher",
                    self.launcher.clone()
                );
                save_if_dirty!(
                    self.dirty.widgets,
                    WidgetsSettingsConfig,
                    "widgets",
                    self.widgets.clone()
                );
                save_if_dirty!(
                    self.dirty.notify,
                    NotifySettingsConfig,
                    "notify",
                    self.notify.clone()
                );
                save_if_dirty!(
                    self.dirty.compositor,
                    CompositorSettingsConfig,
                    "compositor",
                    self.compositor.clone()
                );
                save_if_dirty!(self.dirty.ai, AiSettingsConfig, "ai", self.ai.clone());
                save_if_dirty!(
                    self.dirty.accessibility,
                    AccessibilityConfig,
                    "accessibility",
                    self.accessibility.clone()
                );

                self.has_unsaved_changes = self.dirty.any();

                if !save_errors.is_empty() {
                    self.status_message = Some(format!(
                        "{}: {}",
                        self.lang().tr_en("Save failed", "Kaydetme başarısız"),
                        save_errors.join("; ")
                    ));
                    if saved_any || sound_to_apply.is_some() || power_to_apply.is_some() {
                        return iced::Task::perform(
                            apply_and_reload_services(
                                notify_wallpaper,
                                sound_to_apply,
                                power_to_apply,
                            ),
                            Message::ReloadResult,
                        );
                    }
                } else {
                    self.status_message = Some(if runtime_warnings.is_empty() {
                        self.lang()
                            .tr_en(
                                "Settings saved; applying and reloading running services...",
                                "Ayarlar kaydedildi; çalışan servisler uygulanıyor ve yenileniyor...",
                            )
                            .into()
                    } else {
                        format!(
                            "{} ({})",
                            self.lang().tr_en(
                                "Settings saved; reloading services",
                                "Ayarlar kaydedildi; servisler yükleniyor",
                            ),
                            runtime_warnings.join("; ")
                        )
                    });
                    return iced::Task::perform(
                        apply_and_reload_services(notify_wallpaper, sound_to_apply, power_to_apply),
                        Message::ReloadResult,
                    );
                }
            }
            Message::ReloadResult(errors) => {
                let lang = self.lang();
                self.status_message = if errors.is_empty() {
                    Some(
                        lang.tr_en(
                            "Settings saved and running services reloaded.",
                            "Ayarlar kaydedildi ve çalışan servisler yeniden yüklendi.",
                        )
                        .into(),
                    )
                } else {
                    Some(format!(
                        "{}: {}",
                        lang.tr_en(
                            "Settings saved, but some services failed to reload",
                            "Ayarlar kaydedildi ancak bazı servisler yeniden yüklenemedi",
                        ),
                        errors.join("; ")
                    ))
                };
            }
            Message::KeyboardEvent(Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(named),
                modifiers,
                ..
            })) if modifiers.alt() => {
                let categories = Self::categories();
                let current = categories
                    .iter()
                    .position(|category| *category == self.category)
                    .unwrap_or(0);
                let next = match named {
                    keyboard::key::Named::ArrowDown => {
                        Some(next_category_index(current, 1, categories.len()))
                    }
                    keyboard::key::Named::ArrowUp => {
                        Some(next_category_index(current, -1, categories.len()))
                    }
                    _ => None,
                };
                if let Some(next_idx) = next
                    && next_idx != current
                {
                    return self.switch_category(categories[next_idx]);
                }
            }
            Message::KeyboardEvent(_) => {}
        }
        iced::Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let patina = PatinaVariant::from_code(&self.appearance.patina);
        let mode = self.current_mode();
        let base_palette = if self.accessibility.high_contrast {
            match mode {
                ThemeMode::Dark => Palette::high_contrast_dark(),
                ThemeMode::Light => Palette::high_contrast_light(),
            }
        } else {
            Palette::for_mode(mode)
                .with_patina(patina)
                .with_custom_accent(&self.appearance.accent_color)
        };
        let palette = base_palette.with_color_filter(match self.accessibility.color_filter {
            ColorFilterChoice::None => corten_theme::ColorFilterMode::None,
            ColorFilterChoice::Protanopia => corten_theme::ColorFilterMode::Protanopia,
            ColorFilterChoice::Deuteranopia => corten_theme::ColorFilterMode::Deuteranopia,
            ColorFilterChoice::Tritanopia => corten_theme::ColorFilterMode::Tritanopia,
            ColorFilterChoice::Monochrome => corten_theme::ColorFilterMode::Monochrome,
        });
        let content_offset = (1.0 - self.category_transition.eased()) * 8.0;

        let sidebar = self.view_sidebar(palette);

        let content_view = match self.category {
            SettingsCategory::Appearance => self.view_appearance(palette),
            SettingsCategory::Panel => self.view_panel(palette),
            SettingsCategory::Launcher => self.view_launcher(palette),
            SettingsCategory::Widgets => self.view_widgets(palette),
            SettingsCategory::Input => self.view_input(palette),
            SettingsCategory::Displays => self.view_displays(palette),
            SettingsCategory::Sound => self.view_sound(palette),
            SettingsCategory::Bluetooth => self.view_bluetooth(palette),
            SettingsCategory::Power => self.view_power(palette),
            SettingsCategory::Notifications => self.view_notifications(palette),
            SettingsCategory::Compositor => self.view_compositor(palette),
            SettingsCategory::Shortcuts => self.view_shortcuts(palette),
            SettingsCategory::Ai => self.view_ai(palette),
            SettingsCategory::Accessibility => self.view_accessibility(palette),
            SettingsCategory::About => self.view_about(palette),
        };

        let footer = self.view_footer(palette);
        let lang = self.lang();

        let unsaved_banner: Element<'_, Message> = if self.has_unsaved_changes {
            container(
                row![
                    text(Icon::SPARKLES)
                        .font(LUCIDE_FONT)
                        .size(14.0)
                        .color(palette.primary.to_iced()),
                    text(lang.tr_en(
                        "You have unsaved changes",
                        "Kaydedilmemiş değişiklikler var"
                    ))
                    .size(Typography::BODY_SM)
                    .color(palette.text_primary.to_iced()),
                    horizontal_space(),
                    button(text(lang.tr_en("Discard", "Geri Al")).size(Typography::CAPTION))
                        .padding([5, 10])
                        .style(move |_, status| {
                            corten_theme::iced_styles::secondary_button_style(palette, status)
                        })
                        .on_press(Message::DiscardChanges),
                    button(
                        text(lang.tr_en("Save & Apply", "Kaydet ve Uygula"))
                            .size(Typography::CAPTION)
                    )
                    .padding([5, 12])
                    .style(move |_, status| {
                        corten_theme::iced_styles::primary_button_style(palette, status)
                    })
                    .on_press(Message::SaveSettings),
                ]
                .spacing(Spacing::SM)
                .align_y(Alignment::Center),
            )
            .padding([8, 14])
            .width(Length::Fill)
            .style(move |_| corten_theme::iced_styles::acrylic_glass_style(palette, Radius::MD))
            .into()
        } else {
            vertical_space().height(0).into()
        };

        // Perfectly centered card column with maximum width constraint
        let content_column = container(
            column![content_view]
                .width(Length::Fill)
                .max_width(720)
                .spacing(Spacing::MD),
        )
        .width(Length::Fill)
        .center_x(Length::Fill)
        .padding([Spacing::LG + content_offset, Spacing::MD]);

        let scrollable_content = scrollable(content_column)
            .width(Length::Fill)
            .height(Length::Fill);

        let sticky_bottom_bar = container(
            container(
                column![unsaved_banner, footer]
                    .width(Length::Fill)
                    .max_width(720)
                    .spacing(Spacing::XS),
            )
            .width(Length::Fill)
            .center_x(Length::Fill),
        )
        .width(Length::Fill)
        .padding([Spacing::SM, Spacing::MD])
        .style(move |_| container::Style {
            background: Some(palette.surface.to_iced().into()),
            border: Border {
                color: palette.border.to_iced(),
                width: 1.0,
                radius: border::Radius::from(0.0),
            },
            ..Default::default()
        });

        let main_pane = column![scrollable_content, sticky_bottom_bar]
            .width(Length::Fill)
            .height(Length::Fill);

        container(
            row![sidebar, main_pane]
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(palette.background.to_iced().into()),
            text_color: Some(palette.text_primary.to_iced()),
            ..Default::default()
        })
        .into()
    }

    fn view_sidebar(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let brand_badge = container(
            row![
                text(Icon::APP_WINDOW)
                    .font(LUCIDE_FONT)
                    .size(22)
                    .color(palette.primary.to_iced()),
                column![
                    text("CORTEN")
                        .size(Typography::TITLE_SM)
                        .color(palette.text_primary.to_iced()),
                    text(lang.tr_en("System Settings", "Sistem Ayarları"))
                        .size(Typography::CAPTION)
                        .color(palette.text_muted.to_iced()),
                ]
                .spacing(2),
            ]
            .spacing(Spacing::SM)
            .align_y(Alignment::Center),
        )
        .padding([Spacing::MD, Spacing::MD]);

        let nav_item = |cat: SettingsCategory, icon: char, label: &'static str| {
            let is_selected = self.category == cat;

            button(
                row![
                    text(icon).font(LUCIDE_FONT).size(17).color(if is_selected {
                        palette.primary.to_iced()
                    } else {
                        palette.text_muted.to_iced()
                    }),
                    text(label).size(Typography::BODY).color(if is_selected {
                        palette.text_primary.to_iced()
                    } else {
                        palette.text_muted.to_iced()
                    }),
                    horizontal_space(),
                    if is_selected {
                        text("•").size(16).color(palette.primary.to_iced())
                    } else {
                        text("").size(16)
                    },
                ]
                .spacing(Spacing::SM)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            )
            .width(Length::Fill)
            .padding([Spacing::SM + 2.0, Spacing::MD])
            .on_press(Message::SelectCategory(cat))
            .style(move |_, status| {
                let (bg, border_color) = if is_selected {
                    (palette.surface_hover.to_iced(), palette.primary.to_iced())
                } else {
                    match status {
                        button::Status::Hovered | button::Status::Pressed => {
                            (palette.surface.to_iced(), palette.border.to_iced())
                        }
                        _ => (Color::TRANSPARENT, Color::TRANSPARENT),
                    }
                };

                button::Style {
                    background: Some(bg.into()),
                    text_color: palette.text_primary.to_iced(),
                    border: Border {
                        color: border_color,
                        width: if is_selected { 1.0 } else { 0.0 },
                        radius: border::Radius::from(Radius::SM),
                    },
                    shadow: Shadow::default(),
                }
            })
        };

        let search_box = text_input(
            lang.tr_en("Search settings...", "Ayarlarda ara..."),
            &self.search_query,
        )
        .on_input(Message::SearchChanged)
        .padding([6, 10])
        .size(Typography::BODY_SM)
        .style(move |_, _| text_input::Style {
            background: iced::Background::Color(palette.background.to_iced()),
            border: Border {
                color: palette.border.to_iced(),
                width: 1.0,
                radius: border::Radius::from(Radius::SM),
            },
            icon: palette.text_muted.to_iced(),
            placeholder: palette.text_muted.to_iced(),
            value: palette.text_primary.to_iced(),
            selection: palette.primary.to_iced(),
        });

        let query = self.search_query.trim().to_lowercase();

        type NavItemSpec = (SettingsCategory, char, &'static str);
        let groups: &[(&'static str, &[NavItemSpec])] = &[
            (
                lang.tr_en("PERSONALIZATION", "KİŞİSELLEŞTİRME"),
                &[
                    (
                        SettingsCategory::Appearance,
                        Icon::SUN,
                        SettingsCategory::Appearance.label(lang),
                    ),
                    (
                        SettingsCategory::Panel,
                        Icon::APP_WINDOW,
                        SettingsCategory::Panel.label(lang),
                    ),
                    (
                        SettingsCategory::Launcher,
                        Icon::SEARCH,
                        SettingsCategory::Launcher.label(lang),
                    ),
                    (
                        SettingsCategory::Widgets,
                        Icon::MUSIC,
                        lang.tr_en("Desktop Widgets", "Masaüstü Bileşenleri"),
                    ),
                ],
            ),
            (
                lang.tr_en("HARDWARE", "DONANIM"),
                &[
                    (
                        SettingsCategory::Displays,
                        Icon::MONITOR,
                        lang.tr_en("Displays", "Ekranlar"),
                    ),
                    (
                        SettingsCategory::Sound,
                        Icon::VOLUME,
                        lang.tr_en("Sound", "Ses"),
                    ),
                    (
                        SettingsCategory::Bluetooth,
                        Icon::BLUETOOTH,
                        SettingsCategory::Bluetooth.label(lang),
                    ),
                    (
                        SettingsCategory::Input,
                        Icon::KEYBOARD,
                        SettingsCategory::Input.label(lang),
                    ),
                    (
                        SettingsCategory::Power,
                        Icon::BATTERY,
                        SettingsCategory::Power.label(lang),
                    ),
                ],
            ),
            (
                lang.tr_en("SYSTEM", "SİSTEM"),
                &[
                    (
                        SettingsCategory::Compositor,
                        Icon::TERMINAL,
                        lang.tr_en("Window Manager", "Pencere Yöneticisi"),
                    ),
                    (
                        SettingsCategory::Shortcuts,
                        Icon::CODE,
                        SettingsCategory::Shortcuts.label(lang),
                    ),
                    (
                        SettingsCategory::Notifications,
                        Icon::BELL,
                        lang.tr_en("Notifications", "Bildirimler"),
                    ),
                    (
                        SettingsCategory::Ai,
                        Icon::CPU,
                        lang.tr_en("Corten AI", "Yapay Zeka (Corten AI)"),
                    ),
                ],
            ),
            (
                lang.tr_en("GENERAL", "GENEL"),
                &[
                    (
                        SettingsCategory::Accessibility,
                        Icon::EYE,
                        lang.tr_en("Accessibility", "Erişilebilirlik"),
                    ),
                    (
                        SettingsCategory::About,
                        Icon::SHIELD,
                        lang.tr_en("About Corten", "Corten Hakkında"),
                    ),
                ],
            ),
        ];

        let mut nav_items_vec: Vec<Element<'_, Message>> = Vec::new();
        for (group_title, items) in groups {
            let matching: Vec<_> = items
                .iter()
                .filter(|(cat, _, label)| {
                    query.is_empty()
                        || label.to_lowercase().contains(&query)
                        || cat.matches_query(&query)
                })
                .collect();

            if !matching.is_empty() {
                if !nav_items_vec.is_empty() {
                    nav_items_vec.push(vertical_space().height(Spacing::XS).into());
                }
                nav_items_vec.push(
                    container(
                        text(*group_title)
                            .size(Typography::OVERLINE)
                            .font(NOTO_SANS_BOLD)
                            .color(palette.text_muted.to_iced()),
                    )
                    .padding([Spacing::XXS, Spacing::MD])
                    .into(),
                );
                for (cat, icon, label) in matching {
                    nav_items_vec.push(nav_item(*cat, *icon, label).into());
                }
            }
        }

        if nav_items_vec.is_empty() {
            nav_items_vec.push(
                container(
                    text(lang.tr_en("No matching settings found", "Eşleşen ayar bulunamadı"))
                        .size(Typography::BODY_SM)
                        .color(palette.text_muted.to_iced()),
                )
                .padding(Spacing::MD)
                .into(),
            );
        }

        let nav_scrollable = scrollable(column(nav_items_vec).spacing(4))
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
                    border: Border::default(),
                    scroller: scrollable::Scroller {
                        color: palette.border.to_iced(),
                        border: Border {
                            radius: border::Radius::from(Radius::FULL),
                            ..Default::default()
                        },
                    },
                },
                horizontal_rail: scrollable::Rail {
                    background: None,
                    border: Border::default(),
                    scroller: scrollable::Scroller {
                        color: iced::Color::TRANSPARENT,
                        border: Border::default(),
                    },
                },
                gap: None,
            })
            .width(Length::Fill)
            .height(Length::Fill);

        container(
            column![
                brand_badge,
                container(search_box).padding([0.0, Spacing::XS]),
                vertical_space().height(Spacing::XS),
                nav_scrollable,
            ]
            .width(260)
            .spacing(Spacing::SM)
            .padding([Spacing::LG, Spacing::SM]),
        )
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(palette.surface.to_iced().into()),
            border: Border {
                color: palette.border.to_iced(),
                width: 1.0,
                radius: border::Radius::default(),
            },
            ..Default::default()
        })
        .into()
    }

    /// High-impact widescreen visual staging banner
    fn hero_stage<'a>(
        content: impl Into<Element<'a, Message>>,
        palette: Palette,
    ) -> Element<'a, Message> {
        container(content.into())
            .width(Length::Fill)
            .padding(Spacing::LG)
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(
                    palette.surface_container_low().to_iced(),
                )),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: border::Radius::from(Radius::LG),
                },
                shadow: Shadow::default(),
                ..Default::default()
            })
            .into()
    }

    /// Grouped settings card container with header, icon, and optional tonal badge.
    fn bento_card<'a>(
        icon: char,
        title: &'static str,
        badge: Option<&'static str>,
        content: impl Into<Element<'a, Message>>,
        palette: Palette,
    ) -> Element<'a, Message> {
        let badge_widget: Element<'a, Message> = if let Some(b) = badge {
            container(
                text(b)
                    .size(10.0)
                    .color(palette.on_primary_container().to_iced()),
            )
            .padding([3, 10])
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(
                    palette.primary_container().to_iced(),
                )),
                border: Border {
                    color: iced::Color::TRANSPARENT,
                    width: 0.0,
                    radius: border::Radius::from(Radius::FULL),
                },
                ..Default::default()
            })
            .into()
        } else {
            horizontal_space().into()
        };

        let header = row![
            text(icon)
                .font(LUCIDE_FONT)
                .size(15.0)
                .color(palette.primary.to_iced()),
            text(title)
                .size(Typography::BODY)
                .font(NOTO_SANS_SEMIBOLD)
                .color(palette.text_primary.to_iced()),
            horizontal_space(),
            badge_widget,
        ]
        .spacing(Spacing::XS)
        .align_y(Alignment::Center)
        .width(Length::Fill);

        let divider = container(row![])
            .height(Length::Fixed(1.0))
            .width(Length::Fill)
            .style(|_| container::Style {
                background: Some(iced::Background::Color(Color::from_rgba(
                    1.0, 1.0, 1.0, 0.05,
                ))),
                ..Default::default()
            });

        container(column![header, divider, content.into(),].spacing(Spacing::SM))
            .padding(Spacing::MD)
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(
                    palette.surface_container().to_iced(),
                )),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: border::Radius::from(Radius::LG),
                },
                shadow: Shadow::default(),
                ..Default::default()
            })
            .into()
    }

    /// Uppercase, letter-spaced clean section header (Libadwaita / macOS standard)
    fn section_header<'a>(title: &'static str, palette: Palette) -> Element<'a, Message> {
        text(title)
            .size(11.0)
            .font(NOTO_SANS_BOLD)
            .color(palette.text_muted.to_iced())
            .into()
    }

    /// Single unified metal glass card grouping related preferences with inset hairline dividers
    fn settings_group<'a>(
        items: Vec<Element<'a, Message>>,
        palette: Palette,
    ) -> Element<'a, Message> {
        let mut col = column![].spacing(0).width(Length::Fill);
        let count = items.len();
        for (idx, item) in items.into_iter().enumerate() {
            col = col.push(item);
            if idx + 1 < count {
                let divider = container(row![])
                    .height(Length::Fixed(1.0))
                    .width(Length::Fill)
                    .padding([0, 16])
                    .style(|_| container::Style {
                        background: Some(iced::Background::Color(Color::from_rgba(
                            1.0, 1.0, 1.0, 0.05,
                        ))),
                        ..Default::default()
                    });
                col = col.push(divider);
            }
        }

        container(col)
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(iced::Color::from_rgba(
                    palette.surface.r,
                    palette.surface.g,
                    palette.surface.b,
                    0.80,
                ))),
                border: Border {
                    color: iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                    width: 1.0,
                    radius: border::Radius::from(14.0),
                },
                shadow: Shadow {
                    color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.22),
                    offset: iced::Vector::new(0.0, 3.0),
                    blur_radius: 12.0,
                },
                ..Default::default()
            })
            .into()
    }

    /// Modern unified preference row: [ (Icon Badge) + Title + Subtitle ] <---> [ Interactive Control ]
    fn settings_row<'a>(
        icon: Option<char>,
        title: &'static str,
        subtitle: Option<&'static str>,
        control: impl Into<Element<'a, Message>>,
        palette: Palette,
    ) -> Element<'a, Message> {
        let icon_elem: Element<'a, Message> = if let Some(ic) = icon {
            container(
                text(ic)
                    .font(LUCIDE_FONT)
                    .size(15.0)
                    .color(palette.primary.to_iced()),
            )
            .width(Length::Fixed(30.0))
            .height(Length::Fixed(30.0))
            .center_x(Length::Fixed(30.0))
            .center_y(Length::Fixed(30.0))
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(iced::Color::from_rgba(
                    palette.primary.r,
                    palette.primary.g,
                    palette.primary.b,
                    0.12,
                ))),
                border: Border {
                    color: iced::Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        0.28,
                    ),
                    width: 1.0,
                    radius: border::Radius::from(8.0),
                },
                ..Default::default()
            })
            .into()
        } else {
            horizontal_space().width(Length::Shrink).into()
        };

        let mut text_col = column![
            text(title)
                .size(Typography::BODY)
                .font(NOTO_SANS_MEDIUM)
                .color(palette.text_primary.to_iced()),
        ]
        .spacing(2);

        if let Some(sub) = subtitle {
            text_col = text_col.push(
                text(sub)
                    .size(Typography::CAPTION)
                    .color(palette.text_muted.to_iced()),
            );
        }

        let left_block = row![icon_elem, text_col.width(Length::Fill)]
            .spacing(Spacing::MD)
            .align_y(Alignment::Center)
            .width(Length::Fill);

        let right_block = container(control.into())
            .width(Length::Shrink)
            .align_x(Alignment::End)
            .align_y(Alignment::Center);

        container(
            row![left_block, right_block]
                .spacing(Spacing::MD)
                .align_y(Alignment::Center)
                .width(Length::Fill),
        )
        .padding([14, 16])
        .width(Length::Fill)
        .into()
    }

    /// Sleek segmented pill control (e.g. [ Option A | Option B ])
    fn segmented_pill<'a>(
        items: Vec<(&'static str, bool, Message)>,
        palette: Palette,
    ) -> Element<'a, Message> {
        let mut r = row![].spacing(2).align_y(Alignment::Center);
        for (label, selected, msg) in items {
            let btn = button(
                text(label)
                    .size(Typography::CAPTION)
                    .font(if selected {
                        NOTO_SANS_SEMIBOLD
                    } else {
                        NOTO_SANS
                    })
                    .color(if selected {
                        palette.on_primary().to_iced()
                    } else {
                        palette.text_muted.to_iced()
                    }),
            )
            .padding([5, 12])
            .on_press(msg)
            .style(move |_, status| {
                let bg = if selected {
                    palette.primary.to_iced()
                } else if matches!(status, button::Status::Hovered) {
                    iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08)
                } else {
                    iced::Color::TRANSPARENT
                };
                button::Style {
                    background: Some(iced::Background::Color(bg)),
                    border: Border {
                        radius: border::Radius::from(6.0),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            });
            r = r.push(btn);
        }

        container(r)
            .padding(3)
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(iced::Color::from_rgba(
                    0.0, 0.0, 0.0, 0.35,
                ))),
                border: Border {
                    color: iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                    width: 1.0,
                    radius: border::Radius::from(8.0),
                },
                ..Default::default()
            })
            .into()
    }

    /// Responsive setting item inside a settings group card
    fn setting_item<'a>(
        title: &'static str,
        subtitle: impl Into<String>,
        control: impl Into<Element<'a, Message>>,
        palette: Palette,
    ) -> Element<'a, Message> {
        let info = column![
            text(title)
                .size(Typography::BODY)
                .font(NOTO_SANS_MEDIUM)
                .color(palette.text_primary.to_iced()),
            text(subtitle.into())
                .size(Typography::CAPTION)
                .color(palette.text_muted.to_iced()),
        ]
        .spacing(3)
        .width(Length::Fill);

        let ctrl = container(control.into())
            .width(Length::Shrink)
            .align_x(Alignment::End)
            .align_y(Alignment::Center);

        container(
            row![info, ctrl]
                .spacing(Spacing::MD)
                .align_y(Alignment::Center)
                .width(Length::Fill),
        )
        .padding([Spacing::MD, Spacing::MD])
        .width(Length::Fill)
        .into()
    }

    /// Modern iOS / macOS / Fluent style interactive pill switch
    fn pill_switch<'a>(
        is_active: bool,
        on_toggle: Message,
        palette: Palette,
    ) -> Element<'a, Message> {
        let (track_color, border_color) = if is_active {
            (palette.primary.to_iced(), palette.primary.to_iced())
        } else {
            (palette.surface_hover.to_iced(), palette.border.to_iced())
        };

        let thumb = container(row![])
            .width(Length::Fixed(18.0))
            .height(Length::Fixed(18.0))
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(if is_active {
                    Color::WHITE
                } else {
                    Color::from_rgb(0.72, 0.76, 0.82)
                })),
                border: Border {
                    radius: border::Radius::from(9.0),
                    ..Default::default()
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
                    offset: iced::Vector::new(0.0, 1.5),
                    blur_radius: 3.0,
                },
                ..Default::default()
            });

        let switch_content = if is_active {
            row![horizontal_space().width(Length::Fill), thumb]
        } else {
            row![thumb, horizontal_space().width(Length::Fill)]
        }
        .align_y(Alignment::Center)
        .width(Length::Fill);

        button(
            container(switch_content)
                .width(Length::Fixed(46.0))
                .height(Length::Fixed(24.0))
                .padding(2.0)
                .style(move |_| container::Style {
                    background: Some(iced::Background::Color(track_color)),
                    border: Border {
                        color: border_color,
                        width: 1.0,
                        radius: border::Radius::from(12.0),
                    },
                    ..Default::default()
                }),
        )
        .padding(0)
        .on_press(on_toggle)
        .style(|_, _| button::Style {
            background: None,
            ..Default::default()
        })
        .into()
    }

    fn segment_button<'a>(
        label: impl Into<String>,
        selected: bool,
        msg: Message,
        palette: Palette,
    ) -> Element<'a, Message> {
        button(
            text(label.into())
                .size(Typography::BODY_SM)
                .color(if selected {
                    palette.on_primary().to_iced()
                } else {
                    palette.text_muted.to_iced()
                }),
        )
        .padding([Spacing::XS + 2.0, Spacing::MD])
        .on_press(msg)
        .style(move |_, status| {
            let bg = if selected {
                palette.primary.to_iced()
            } else {
                match status {
                    button::Status::Hovered => palette.surface.to_iced(),
                    _ => palette.background.to_iced(),
                }
            };
            button::Style {
                background: Some(bg.into()),
                text_color: if selected {
                    palette.on_primary().to_iced()
                } else {
                    palette.text_muted.to_iced()
                },
                border: Border {
                    color: if selected {
                        palette.primary.to_iced()
                    } else {
                        palette.border.to_iced()
                    },
                    width: 1.0,
                    radius: border::Radius::from(Radius::SM),
                },
                shadow: Shadow::default(),
            }
        })
        .into()
    }

    fn view_appearance(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en("Appearance & Theme", "Görünüm ve Tema"))
                .size(Typography::TITLE)
                .font(NOTO_SANS_BOLD)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Customize desktop style, light/dark mode, patina accent, and wallpaper",
                "Masaüstü stilini, açık/koyu temayı, patina vurgusunu ve duvar kâğıdını özelleştirin",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        let dark_selected = self.appearance.theme_mode == ThemeModeChoice::Dark;
        let current_patina = PatinaVariant::from_code(&self.appearance.patina);

        // 1. Theme Mode Row
        let theme_toggle = Self::segmented_pill(
            vec![
                (
                    lang.tr_en("Dark Anthracite", "Koyu Antrasit"),
                    dark_selected,
                    Message::ToggleThemeMode(ThemeModeChoice::Dark),
                ),
                (
                    lang.tr_en("Warm Cream", "Sıcak Krem"),
                    !dark_selected,
                    Message::ToggleThemeMode(ThemeModeChoice::Light),
                ),
            ],
            palette,
        );
        let theme_row = Self::settings_row(
            Some(if dark_selected { Icon::MOON } else { Icon::SUN }),
            lang.tr_en("Interface Theme", "Arayüz Teması"),
            Some(lang.tr_en(
                "Dark anthracite for low light or bright warm cream mode",
                "Düşük ışık için koyu antrasit veya aydınlık sıcak krem mod",
            )),
            theme_toggle,
            palette,
        );

        // 2. Patina Accent Selector Chips
        let patina_chip =
            |name: &'static str, color_val: iced::Color, is_active: bool, msg: Message| {
                button(
                    row![
                        container(row![])
                            .width(Length::Fixed(14.0))
                            .height(Length::Fixed(14.0))
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(color_val)),
                                border: Border {
                                    radius: border::Radius::from(7.0),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                        text(name)
                            .size(Typography::CAPTION)
                            .font(if is_active {
                                NOTO_SANS_SEMIBOLD
                            } else {
                                NOTO_SANS
                            })
                            .color(if is_active {
                                palette.primary.to_iced()
                            } else {
                                palette.text_primary.to_iced()
                            }),
                    ]
                    .spacing(Spacing::XS)
                    .align_y(Alignment::Center),
                )
                .padding([5, 10])
                .on_press(msg)
                .style(move |_, status| {
                    let bg = if is_active {
                        iced::Color::from_rgba(
                            palette.primary.r,
                            palette.primary.g,
                            palette.primary.b,
                            0.16,
                        )
                    } else if matches!(status, button::Status::Hovered) {
                        iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08)
                    } else {
                        iced::Color::TRANSPARENT
                    };
                    button::Style {
                        background: Some(iced::Background::Color(bg)),
                        border: Border {
                            color: if is_active {
                                palette.primary.to_iced()
                            } else {
                                iced::Color::from_rgba(1.0, 1.0, 1.0, 0.10)
                            },
                            width: 1.0,
                            radius: border::Radius::from(6.0),
                        },
                        ..Default::default()
                    }
                })
            };

        let patina_row_ctrl = row![
            patina_chip(
                lang.tr_en("Rust", "Rust (Pas)"),
                iced::Color::from_rgb(0.85, 0.42, 0.26),
                current_patina == PatinaVariant::Rust,
                Message::SetPatina("rust".into())
            ),
            patina_chip(
                lang.tr_en("Verdigris", "Verdigris (Zümrüt)"),
                iced::Color::from_rgb(0.18, 0.83, 0.75),
                current_patina == PatinaVariant::Verdigris,
                Message::SetPatina("verdigris".into())
            ),
            patina_chip(
                lang.tr_en("Titanium", "Titanium (Çelik)"),
                iced::Color::from_rgb(0.58, 0.64, 0.72),
                current_patina == PatinaVariant::Titanium,
                Message::SetPatina("titanium".into())
            ),
            patina_chip(
                lang.tr_en("Molten", "Molten (Akkor)"),
                iced::Color::from_rgb(0.96, 0.62, 0.04),
                current_patina == PatinaVariant::Molten,
                Message::SetPatina("molten".into())
            ),
        ]
        .spacing(Spacing::XS)
        .align_y(Alignment::Center);

        let patina_row = Self::settings_row(
            Some(Icon::ACTIVITY),
            lang.tr_en("Corten Patina Accent", "Corten Patina Vurgusu"),
            Some(lang.tr_en(
                "System-wide metallic accent and highlight color",
                "Sistem genelindeki metalik aksan ve ışık rengi",
            )),
            patina_row_ctrl,
            palette,
        );

        // 3. Window Corner Radius
        let cur_r = self.appearance.window_corner_radius;
        let corner_toggle = Self::segmented_pill(
            vec![
                (
                    lang.tr_en("Sharp", "Sivri"),
                    cur_r == 0,
                    Message::SetWindowCornerRadius(0),
                ),
                ("6 px", cur_r == 6, Message::SetWindowCornerRadius(6)),
                ("10 px", cur_r == 10, Message::SetWindowCornerRadius(10)),
                ("14 px", cur_r == 14, Message::SetWindowCornerRadius(14)),
            ],
            palette,
        );
        let corner_row = Self::settings_row(
            Some(Icon::SQUARE),
            lang.tr_en("Window Corners", "Pencere Köşeleri"),
            Some(lang.tr_en(
                "Window corner and shadow rounding",
                "Pencere başlık ve gölge köşe yuvarlaklığı",
            )),
            corner_toggle,
            palette,
        );

        // 4. Window Border Style
        let cur_border = self.appearance.window_border_style.as_str();
        let border_toggle = Self::segmented_pill(
            vec![
                (
                    lang.tr_en("Off", "Kapalı"),
                    cur_border == "none",
                    Message::SetWindowBorderStyle("none".into()),
                ),
                (
                    lang.tr_en("Subtle Glass", "İnce Cam"),
                    cur_border == "subtle",
                    Message::SetWindowBorderStyle("subtle".into()),
                ),
                (
                    lang.tr_en("Copper", "Bakır"),
                    cur_border == "copper",
                    Message::SetWindowBorderStyle("copper".into()),
                ),
            ],
            palette,
        );
        let border_row = Self::settings_row(
            Some(Icon::LAYERS),
            lang.tr_en("Window Border", "Pencere Kenarlığı"),
            Some(lang.tr_en(
                "Active window border highlight intensity",
                "Aktif pencere kenar çizgisi yoğunluğu",
            )),
            border_toggle,
            palette,
        );

        let titlebar_layout_toggle = Self::segmented_pill(
            vec![
                (
                    lang.tr_en("Right (Windows)", "Sağ (Klasik)"),
                    self.appearance.titlebar_buttons_layout == "right",
                    Message::SetTitlebarButtonsLayout("right".into()),
                ),
                (
                    lang.tr_en("Left (macOS)", "Sol (Trafik)"),
                    self.appearance.titlebar_buttons_layout == "left",
                    Message::SetTitlebarButtonsLayout("left".into()),
                ),
                (
                    lang.tr_en("Hidden", "Gizli"),
                    self.appearance.titlebar_buttons_layout == "hidden",
                    Message::SetTitlebarButtonsLayout("hidden".into()),
                ),
            ],
            palette,
        );
        let titlebar_layout_row = Self::settings_row(
            Some(Icon::APP_WINDOW),
            lang.tr_en("Window Buttons", "Pencere Düğmeleri"),
            Some(lang.tr_en(
                "Position of close, maximize, and minimize titlebar buttons",
                "Başlık çubuğundaki kapat/büyüt/küçült düğmelerinin konumu",
            )),
            titlebar_layout_toggle,
            palette,
        );

        let cur_sz = self.appearance.cursor_size;
        let cursor_size_toggle = Self::segmented_pill(
            vec![
                ("20 px", cur_sz <= 20, Message::SetCursorSize(20)),
                (
                    "24 px",
                    (21..=28).contains(&cur_sz),
                    Message::SetCursorSize(24),
                ),
                (
                    "32 px",
                    (29..=36).contains(&cur_sz),
                    Message::SetCursorSize(32),
                ),
                ("40 px", cur_sz > 36, Message::SetCursorSize(40)),
            ],
            palette,
        );
        let cursor_size_row = Self::settings_row(
            Some(Icon::SLIDERS),
            lang.tr_en("Cursor Size", "İmleç Boyutu"),
            Some(lang.tr_en(
                "Pointer size across compositor and GTK/Qt applications",
                "Compositor ve GTK/Qt uygulamalarında imleç boyutu",
            )),
            cursor_size_toggle,
            palette,
        );

        let cur_font = self.appearance.font_size;
        let font_size_toggle = Self::segmented_pill(
            vec![
                ("12 px", cur_font <= 12, Message::SetFontSize(12)),
                (
                    "14 px",
                    (13..=15).contains(&cur_font),
                    Message::SetFontSize(14),
                ),
                ("16 px", cur_font >= 16, Message::SetFontSize(16)),
            ],
            palette,
        );
        let font_size_row = Self::settings_row(
            Some(Icon::PEN),
            lang.tr_en("Interface Font Size", "Sistem Yazı Boyutu"),
            Some(lang.tr_en(
                "Base UI font size synced to Corten & GTK/Qt toolkits",
                "Corten ve GTK/Qt arayüzleri için temel yazı tipi boyutu",
            )),
            font_size_toggle,
            palette,
        );

        let mut cursor_theme_col: iced::widget::Column<'_, Message> =
            column![].spacing(Spacing::XS).align_x(Alignment::End);
        for chunk in self.available_cursor_themes.chunks(4) {
            let mut pills: iced::widget::Row<'_, Message> =
                row![].spacing(Spacing::XS).align_y(Alignment::Center);
            for theme_name in chunk {
                let selected = self.appearance.cursor_theme == *theme_name;
                let label = if theme_name == "auto" {
                    lang.tr_en("Auto", "Otomatik").to_string()
                } else {
                    theme_name.clone()
                };
                let msg_val = theme_name.clone();
                pills = pills.push(
                    button(text(label).size(Typography::CAPTION))
                        .padding([5, 10])
                        .style(move |_, status| {
                            if selected {
                                primary_button_style(palette, status)
                            } else {
                                secondary_button_style(palette, status)
                            }
                        })
                        .on_press(Message::SetCursorTheme(msg_val)),
                );
            }
            cursor_theme_col = cursor_theme_col.push(pills);
        }
        let cursor_theme_row = Self::settings_row(
            Some(Icon::EYE),
            lang.tr_en("Cursor Theme", "İmleç Teması"),
            Some(lang.tr_en(
                "Installed XCursor themes (system & user)",
                "Yüklü XCursor imleç temaları (sistem ve kullanıcı)",
            )),
            cursor_theme_col,
            palette,
        );

        let mut icon_theme_col: iced::widget::Column<'_, Message> =
            column![].spacing(Spacing::XS).align_x(Alignment::End);
        for chunk in self.available_icon_themes.chunks(4) {
            let mut pills: iced::widget::Row<'_, Message> =
                row![].spacing(Spacing::XS).align_y(Alignment::Center);
            for icon_name in chunk {
                let selected = self.appearance.icon_theme == *icon_name;
                let label = if icon_name == "auto" {
                    lang.tr_en("Auto", "Otomatik").to_string()
                } else {
                    icon_name.clone()
                };
                let msg_val = icon_name.clone();
                pills = pills.push(
                    button(text(label).size(Typography::CAPTION))
                        .padding([5, 10])
                        .style(move |_, status| {
                            if selected {
                                primary_button_style(palette, status)
                            } else {
                                secondary_button_style(palette, status)
                            }
                        })
                        .on_press(Message::SetIconTheme(msg_val)),
                );
            }
            icon_theme_col = icon_theme_col.push(pills);
        }
        let icon_theme_row = Self::settings_row(
            Some(Icon::FOLDER),
            lang.tr_en("Icon Pack", "İkon Paketi"),
            Some(lang.tr_en(
                "System icon theme for GTK/Qt applications",
                "GTK ve Qt uygulamaları için sistem ikon paketi",
            )),
            icon_theme_col,
            palette,
        );

        // Group 1: Theme & Visual Identity
        let theme_group = Self::settings_group(
            vec![
                theme_row,
                patina_row,
                corner_row,
                border_row,
                titlebar_layout_row,
                cursor_theme_row,
                cursor_size_row,
                icon_theme_row,
                font_size_row,
            ],
            palette,
        );

        // Group 2: Wallpaper
        let current_wp_filename = std::path::Path::new(self.appearance.wallpaper_path.trim())
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        let p1_path = resolve_preset_wallpaper("corten_dark_landscape.jpg");
        let p2_path = resolve_preset_wallpaper("corten_dark_portrait.jpg");

        let wp_pill = |label: &'static str, path: String, is_active: bool| {
            button(
                row![
                    text(if is_active { "✓ " } else { "" })
                        .size(12.0)
                        .color(palette.primary.to_iced()),
                    text(label).size(Typography::CAPTION).color(if is_active {
                        palette.primary.to_iced()
                    } else {
                        palette.text_primary.to_iced()
                    }),
                ]
                .align_y(Alignment::Center),
            )
            .padding([6, 12])
            .on_press(Message::SelectPresetWallpaper(path))
            .style(move |_, status| {
                let bg = if is_active {
                    iced::Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        0.16,
                    )
                } else if matches!(status, button::Status::Hovered) {
                    iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08)
                } else {
                    iced::Color::from_rgba(1.0, 1.0, 1.0, 0.03)
                };
                button::Style {
                    background: Some(iced::Background::Color(bg)),
                    border: Border {
                        color: if is_active {
                            palette.primary.to_iced()
                        } else {
                            palette.border.to_iced()
                        },
                        width: 1.0,
                        radius: border::Radius::from(6.0),
                    },
                    ..Default::default()
                }
            })
        };

        let wp_preset_row = Self::settings_row(
            Some(Icon::CAMERA),
            lang.tr_en("System Wallpapers", "Sistem Duvar Kâğıtları"),
            Some(lang.tr_en(
                "Metallic 4K backgrounds tailored for Corten",
                "Corten için özel tasarlanmış metalik 4K arka planlar",
            )),
            row![
                wp_pill(
                    "Dark Landscape (16:9)",
                    p1_path,
                    current_wp_filename == "corten_dark_landscape.jpg"
                ),
                wp_pill(
                    lang.tr_en("Forged Rust (Portrait)", "Forged Rust (Portre)"),
                    p2_path,
                    current_wp_filename == "corten_dark_portrait.jpg"
                ),
            ]
            .spacing(Spacing::XS)
            .align_y(Alignment::Center),
            palette,
        );

        let wp_input = text_input(
            lang.tr_en(
                "e.g. /home/user/Pictures/wallpaper.jpg",
                "Örn: /home/kullanici/Pictures/duvar_kagidi.jpg",
            ),
            &self.appearance.wallpaper_path,
        )
        .on_input(Message::UpdateWallpaperPath)
        .padding([7, 12])
        .width(Length::Fixed(240.0))
        .style(move |_, status| {
            corten_theme::iced_styles::corten_text_input_style(palette, status)
        });

        let browse_btn = button(
            row![
                text(Icon::FOLDER).font(LUCIDE_FONT).size(13.0),
                text(lang.tr_en("Browse...", "Gözat...")).size(Typography::CAPTION),
            ]
            .spacing(Spacing::XS)
            .align_y(Alignment::Center),
        )
        .padding([7, 12])
        .style(move |_, status| corten_theme::iced_styles::secondary_button_style(palette, status))
        .on_press(Message::ChooseWallpaper);

        let wp_custom_row = Self::settings_row(
            Some(Icon::FOLDER),
            lang.tr_en("Choose Custom Image", "Özel Görsel Seç"),
            Some(lang.tr_en(
                "Pick your own wallpaper from local storage",
                "Yerel depolamadan kendi duvar kâğıdınızı belirleyin",
            )),
            row![wp_input, browse_btn]
                .spacing(Spacing::XS)
                .align_y(Alignment::Center),
            palette,
        );

        let sec_wp_input = text_input(
            lang.tr_en(
                "Secondary monitor wallpaper path...",
                "İkincil Monitör Duvar Kâğıdı Yolu...",
            ),
            &self.appearance.secondary_wallpaper_path,
        )
        .on_input(Message::UpdateSecondaryWallpaperPath)
        .padding([7, 12])
        .width(Length::Fixed(240.0))
        .style(move |_, status| {
            corten_theme::iced_styles::corten_text_input_style(palette, status)
        });
        let wp_secondary_row = Self::settings_row(
            Some(Icon::MONITOR),
            lang.tr_en(
                "Secondary Monitor Wallpaper",
                "İkincil Monitör Duvar Kâğıdı",
            ),
            Some(lang.tr_en(
                "Use a different image on your 2nd screen in multi-monitor setups",
                "Çoklu monitör kurulumunda 2. ekranda farklı görsel kullanın",
            )),
            sec_wp_input,
            palette,
        );

        let live_shader_cb = Self::pill_switch(
            self.appearance.live_wallpaper_shader,
            Message::ToggleLiveWallpaperShader(!self.appearance.live_wallpaper_shader),
            palette,
        );
        let live_shader_row = Self::settings_row(
            Some(Icon::ACTIVITY),
            lang.tr_en("Live Shader Wallpaper", "Canlı Shader Duvar Kâğıdı"),
            Some(lang.tr_en(
                "Dynamic procedural Corten Aurora gradient background",
                "Dinamik prosedürel Corten Aurora renk geçişi arka planı",
            )),
            live_shader_cb,
            palette,
        );

        let desktop_icons_cb = Self::pill_switch(
            self.appearance.desktop_icons_enabled,
            Message::ToggleDesktopIcons(!self.appearance.desktop_icons_enabled),
            palette,
        );
        let desktop_icons_row = Self::settings_row(
            Some(Icon::APP_WINDOW),
            lang.tr_en(
                "Show Desktop Icons (~/Desktop)",
                "Masaüstü İkonlarını Göster (~/Desktop)",
            ),
            Some(lang.tr_en(
                "List files and shortcuts from ~/Desktop on the background layer",
                "Masaüstü klasöründeki dosya ve kısayolları arka plan katmanında listele",
            )),
            desktop_icons_cb,
            palette,
        );

        let swatch_dot = |c: iced::Color| {
            container(row![])
                .width(Length::Fixed(16.0))
                .height(Length::Fixed(16.0))
                .style(move |_| container::Style {
                    background: Some(iced::Background::Color(c)),
                    border: Border {
                        color: palette.border.to_iced(),
                        width: 1.0,
                        radius: border::Radius::from(8.0),
                    },
                    ..Default::default()
                })
        };
        let material_you_row = Self::settings_row(
            Some(Icon::PALETTE),
            lang.tr_en("Material You & Theme Pack", "Material You & Tema Paketi"),
            Some(lang.tr_en(
                "Auto-extract colors from wallpaper or share theme packs (.toml)",
                "Duvar kâğıdından otomatik renk çıkarın veya tema paketini (.toml) paylaşın",
            )),
            row![
                swatch_dot(palette.primary.to_iced()),
                swatch_dot(palette.primary_hover.to_iced()),
                swatch_dot(palette.success.to_iced()),
                swatch_dot(palette.warning.to_iced()),
                button(
                    text(lang.tr_en("Extract Palette", "Palet Çıkar")).size(Typography::CAPTION)
                )
                .padding([5, 10])
                .style(
                    move |_, status| corten_theme::iced_styles::secondary_button_style(
                        palette, status
                    )
                )
                .on_press(Message::ExtractWallpaperPalette),
                button(text(lang.tr_en("Export", "Dışa Aktar")).size(Typography::CAPTION))
                    .padding([5, 10])
                    .style(
                        move |_, status| corten_theme::iced_styles::secondary_button_style(
                            palette, status
                        )
                    )
                    .on_press(Message::ExportThemePack),
                button(text(lang.tr_en("Import", "İçe Aktar")).size(Typography::CAPTION))
                    .padding([5, 10])
                    .style(
                        move |_, status| corten_theme::iced_styles::secondary_button_style(
                            palette, status
                        )
                    )
                    .on_press(Message::ImportThemePack),
            ]
            .spacing(Spacing::XS)
            .align_y(Alignment::Center),
            palette,
        );

        let wp_group = Self::settings_group(
            vec![
                wp_preset_row,
                wp_custom_row,
                wp_secondary_row,
                live_shader_row,
                desktop_icons_row,
                material_you_row,
            ],
            palette,
        );

        let current_lang = self.appearance.language.to_lowercase();
        let lang_row1 = row![
            Self::segment_button(
                "English (EN)",
                current_lang.starts_with("en"),
                Message::SetLanguage("en".into()),
                palette
            ),
            Self::segment_button(
                "Türkçe (TR)",
                current_lang.starts_with("tr"),
                Message::SetLanguage("tr".into()),
                palette
            ),
            Self::segment_button(
                "Deutsch (DE · EN)",
                current_lang.starts_with("de"),
                Message::SetLanguage("de".into()),
                palette
            ),
            Self::segment_button(
                "Français (FR · EN)",
                current_lang.starts_with("fr"),
                Message::SetLanguage("fr".into()),
                palette
            ),
        ]
        .spacing(Spacing::XS);
        let lang_row2 = row![
            Self::segment_button(
                "Español (ES · EN)",
                current_lang.starts_with("es"),
                Message::SetLanguage("es".into()),
                palette
            ),
            Self::segment_button(
                "Русский (RU · EN)",
                current_lang.starts_with("ru"),
                Message::SetLanguage("ru".into()),
                palette
            ),
            Self::segment_button(
                "日本語 (JA · EN)",
                current_lang.starts_with("ja"),
                Message::SetLanguage("ja".into()),
                palette
            ),
        ]
        .spacing(Spacing::XS);
        let lang_card = Self::bento_card(
            Icon::GLOBE,
            lang.tr_en("Desktop Language", "Masaüstü Dili"),
            Some(lang.tr_en("EN / TR Full", "EN / TR Tam Destek")),
            column![
                text(lang.tr_en(
                    "EN and TR are fully localized; other language selections fall back to English",
                    "EN ve TR tam yerelleştirilmiştir; diğer dil seçenekleri İngilizceye düşer",
                ))
                .size(Typography::CAPTION)
                .color(palette.text_muted.to_iced()),
                lang_row1,
                lang_row2,
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let preset_card = Self::bento_card(
            Icon::LAYOUT_GRID,
            lang.tr_en("One-Click Desktop Layouts", "Tek Tıkla Düzen Şablonları"),
            None,
            column![
                row![
                    Self::segment_button(
                        "Corten Signature",
                        self.panel.position == PanelPositionChoice::Bottom
                            && self.panel.style == PanelStyleChoice::Islands,
                        Message::ApplyLayoutPreset(DesktopLayoutPreset::CortenSignature),
                        palette,
                    ),
                    Self::segment_button(
                        "Classic Taskbar",
                        self.panel.position == PanelPositionChoice::Bottom
                            && self.panel.style == PanelStyleChoice::Flush,
                        Message::ApplyLayoutPreset(DesktopLayoutPreset::ClassicTaskbar),
                        palette,
                    ),
                    Self::segment_button(
                        "Studio Minimal",
                        self.panel.position == PanelPositionChoice::Top
                            && self.panel.style == PanelStyleChoice::Floating,
                        Message::ApplyLayoutPreset(DesktopLayoutPreset::StudioMinimal),
                        palette,
                    ),
                    Self::segment_button(
                        "Tiling Pro",
                        self.panel.position == PanelPositionChoice::Top
                            && self.panel.style == PanelStyleChoice::Flush
                            && self.compositor.layout_mode == corten_config::LayoutMode::Bsp,
                        Message::ApplyLayoutPreset(DesktopLayoutPreset::TilingPro),
                        palette,
                    ),
                ]
                .spacing(Spacing::XS),
                row![
                    text(lang.tr_en(
                        "Export or restore all appearance, panel, launcher, compositor, and widget configs (~/corten_desktop_profile.toml)",
                        "Görünüm, panel, başlatıcı, compositor ve widget ayarlarını tek dosyada yedekle (~/corten_desktop_profile.toml)",
                    ))
                    .size(Typography::CAPTION)
                    .color(palette.text_muted.to_iced())
                    .width(Length::Fill),
                    button(
                        text(lang.tr_en("Export Profile", "Profili Dışa Aktar"))
                            .size(Typography::CAPTION)
                    )
                    .padding([5, 10])
                    .style(move |_, status| secondary_button_style(palette, status))
                    .on_press(Message::ExportDesktopProfile),
                    button(
                        text(lang.tr_en("Import Profile", "Profili İçe Aktar"))
                            .size(Typography::CAPTION)
                    )
                    .padding([5, 10])
                    .style(move |_, status| secondary_button_style(palette, status))
                    .on_press(Message::ImportDesktopProfile),
                ]
                .spacing(Spacing::XS)
                .align_y(Alignment::Center),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        column![
            heading,
            Self::section_header(
                lang.tr_en("DESKTOP PRESETS & PROFILE", "MASAÜSTÜ ŞABLONLARI & PROFİL"),
                palette,
            ),
            preset_card,
            Self::section_header(
                lang.tr_en(
                    "SYSTEM THEME & COLOR PALETTE",
                    "SİSTEM TEMASI & RENK PALETİ"
                ),
                palette,
            ),
            theme_group,
            Self::section_header(lang.tr_en("LANGUAGE & REGION", "DİL VE BÖLGE"), palette,),
            lang_card,
            Self::section_header(
                lang.tr_en("DESKTOP WALLPAPER", "MASAÜSTÜ DUVAR KÂĞIDI"),
                palette,
            ),
            wp_group,
        ]
        .spacing(Spacing::MD)
        .into()
    }

    fn view_panel(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en("Panel & Dock", "Panel ve Dock"))
                .size(Typography::TITLE)
                .font(NOTO_SANS_BOLD)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Configure desktop dock position, capsule geometry, and system tray modules",
                "Masaüstü dock konumunu, kapsül geometrisini ve sistem çekmecesi modüllerini yapılandırın",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        let is_top = self.panel.position == PanelPositionChoice::Top;
        let is_left = self.panel.position == PanelPositionChoice::Left;
        let is_right = self.panel.position == PanelPositionChoice::Right;

        // ==================== 1. HERO LIVE 3-ISLAND DOCK SIMULATOR ====================
        fn island_pill<'a>(inner: Element<'a, Message>, palette: Palette) -> Element<'a, Message> {
            container(inner)
                .padding([6, 12])
                .style(move |_| container::Style {
                    background: Some(iced::Background::Color(
                        palette.surface_container_high().to_iced(),
                    )),
                    border: Border {
                        color: Color::TRANSPARENT,
                        width: 0.0,
                        radius: border::Radius::from(Radius::LG),
                    },
                    ..Default::default()
                })
                .into()
        }

        let mut left_sim = row![].spacing(6).align_y(Alignment::Center);
        if self.panel.show_launcher_button {
            left_sim = left_sim.push(
                text(Icon::APP_WINDOW)
                    .font(LUCIDE_FONT)
                    .size(13.0)
                    .color(palette.primary.to_iced()),
            );
        }
        left_sim = left_sim
            .push(
                text(Icon::LAYOUT_GRID)
                    .font(LUCIDE_FONT)
                    .size(12.0)
                    .color(palette.text_muted.to_iced()),
            )
            .push(
                container(row![])
                    .width(Length::Fixed(18.0))
                    .height(Length::Fixed(6.0))
                    .style(move |_| container::Style {
                        background: Some(palette.primary.to_iced().into()),
                        border: Border {
                            radius: border::Radius::from(Radius::FULL),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            )
            .push(
                container(row![])
                    .width(Length::Fixed(6.0))
                    .height(Length::Fixed(6.0))
                    .style(move |_| container::Style {
                        background: Some(palette.text_muted.to_iced().into()),
                        border: Border {
                            radius: border::Radius::from(Radius::FULL),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            );

        let center_sim = row![
            text(Icon::FOLDER)
                .font(LUCIDE_FONT)
                .size(13.0)
                .color(palette.primary.to_iced()),
            text(Icon::SETTINGS)
                .font(LUCIDE_FONT)
                .size(13.0)
                .color(palette.text_primary.to_iced()),
            text(Icon::TERMINAL)
                .font(LUCIDE_FONT)
                .size(13.0)
                .color(palette.text_primary.to_iced()),
            text(Icon::GLOBE)
                .font(LUCIDE_FONT)
                .size(13.0)
                .color(palette.text_primary.to_iced()),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let mut right_sim = row![].spacing(8).align_y(Alignment::Center);
        if self.panel.show_audio {
            right_sim = right_sim.push(
                text(Icon::VOLUME)
                    .font(LUCIDE_FONT)
                    .size(11.5)
                    .color(palette.text_muted.to_iced()),
            );
        }
        if self.panel.show_network {
            right_sim = right_sim.push(
                text(Icon::WIFI)
                    .font(LUCIDE_FONT)
                    .size(11.5)
                    .color(palette.text_muted.to_iced()),
            );
        }
        if self.panel.show_battery {
            right_sim = right_sim.push(
                text(Icon::BATTERY)
                    .font(LUCIDE_FONT)
                    .size(11.5)
                    .color(palette.primary.to_iced()),
            );
        }
        right_sim = right_sim.push(
            text(if self.panel.time_format.contains("%I") {
                "12:00 PM"
            } else if self.panel.time_format.contains("%S") {
                "12:00:00"
            } else {
                "12:00"
            })
            .size(10.5)
            .font(NOTO_SANS_MEDIUM)
            .color(palette.text_primary.to_iced()),
        );

        let simulated_dock: Element<'_, Message> = match self.panel.style {
            PanelStyleChoice::Islands => row![
                island_pill(left_sim.into(), palette),
                island_pill(center_sim.into(), palette),
                island_pill(right_sim.into(), palette),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
            PanelStyleChoice::Floating => island_pill(
                row![left_sim, center_sim, right_sim]
                    .spacing(16)
                    .align_y(Alignment::Center)
                    .into(),
                palette,
            ),
            PanelStyleChoice::Flush => container(
                row![
                    left_sim,
                    horizontal_space(),
                    center_sim,
                    horizontal_space(),
                    right_sim,
                ]
                .width(Length::Fill)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([6, 12])
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(
                    palette.surface_container_high().to_iced(),
                )),
                border: Border {
                    color: palette.outline_variant().to_iced(),
                    width: 1.0,
                    radius: border::Radius::from(0.0),
                },
                ..Default::default()
            })
            .into(),
        };

        let preview_title = match self.panel.style {
            PanelStyleChoice::Islands => lang.tr_en(
                "3-Island Modular Dock Preview",
                "3 Modüler Adacık Dock Önizlemesi",
            ),
            PanelStyleChoice::Floating => lang.tr_en(
                "Unified Floating Capsule Preview",
                "Birleşik Yüzen Kapsül Önizlemesi",
            ),
            PanelStyleChoice::Flush => lang.tr_en(
                "Full-Width Taskbar Preview",
                "Tam Genişlik Görev Çubuğu Önizlemesi",
            ),
        };

        let sim_stage_body: Element<'_, Message> = if is_left || is_right {
            let v_sim_dock = container(
                column![
                    text(Icon::APP_WINDOW)
                        .font(LUCIDE_FONT)
                        .size(12.0)
                        .color(palette.primary.to_iced()),
                    container(row![])
                        .width(Length::Fixed(14.0))
                        .height(Length::Fixed(5.0))
                        .style(move |_| container::Style {
                            background: Some(palette.primary.to_iced().into()),
                            border: Border {
                                radius: border::Radius::from(Radius::FULL),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                    text(Icon::FOLDER)
                        .font(LUCIDE_FONT)
                        .size(12.0)
                        .color(palette.text_primary.to_iced()),
                    text(Icon::TERMINAL)
                        .font(LUCIDE_FONT)
                        .size(12.0)
                        .color(palette.text_primary.to_iced()),
                    text("14\n22")
                        .size(10.0)
                        .color(palette.text_primary.to_iced()),
                ]
                .spacing(6)
                .align_x(Alignment::Center),
            )
            .padding([8, 6])
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(
                    palette.surface_container_high().to_iced(),
                )),
                border: Border {
                    color: palette.outline_variant().to_iced(),
                    width: 1.0,
                    radius: border::Radius::from(if self.panel.style == PanelStyleChoice::Flush {
                        0.0
                    } else {
                        10.0
                    }),
                },
                ..Default::default()
            });
            let desktop_placeholder = container(row![])
                .width(Length::Fill)
                .height(Length::Fixed(110.0));
            if is_left {
                row![v_sim_dock, desktop_placeholder]
                    .spacing(12)
                    .align_y(Alignment::Center)
                    .into()
            } else {
                row![desktop_placeholder, v_sim_dock]
                    .spacing(12)
                    .align_y(Alignment::Center)
                    .into()
            }
        } else {
            column![
                vertical_space().height(if is_top { 8 } else { 24 }),
                container(simulated_dock)
                    .width(Length::Fill)
                    .center_x(Length::Fill),
                vertical_space().height(if is_top { 24 } else { 8 }),
            ]
            .into()
        };

        let sim_stage_content = column![
            row![
                text(preview_title)
                    .size(11.0)
                    .font(NOTO_SANS_MEDIUM)
                    .color(palette.text_muted.to_iced()),
                horizontal_space(),
                text(match self.panel.position {
                    PanelPositionChoice::Top => lang.tr_en("Top Edge", "Üst Kenar"),
                    PanelPositionChoice::Bottom => lang.tr_en("Bottom Edge", "Alt Kenar"),
                    PanelPositionChoice::Left => lang.tr_en("Left Vertical", "Sol Dikey"),
                    PanelPositionChoice::Right => lang.tr_en("Right Vertical", "Sağ Dikey"),
                })
                .size(10.5)
                .color(palette.primary.to_iced()),
            ]
            .width(Length::Fill)
            .align_y(Alignment::Center),
            sim_stage_body,
        ]
        .width(Length::Fill);

        let hero_canvas = Self::hero_stage(sim_stage_content, palette);

        // ==================== BENTO CARDS ====================
        let pos_control = row![
            Self::segment_button(
                lang.tr_en("Top", "Üst"),
                self.panel.position == PanelPositionChoice::Top,
                Message::SetPanelPosition(PanelPositionChoice::Top),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Bottom", "Alt"),
                self.panel.position == PanelPositionChoice::Bottom,
                Message::SetPanelPosition(PanelPositionChoice::Bottom),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Left", "Sol"),
                self.panel.position == PanelPositionChoice::Left,
                Message::SetPanelPosition(PanelPositionChoice::Left),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Right", "Sağ"),
                self.panel.position == PanelPositionChoice::Right,
                Message::SetPanelPosition(PanelPositionChoice::Right),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let style_control = row![
            Self::segment_button(
                lang.tr_en("Islands", "Adacıklar"),
                self.panel.style == PanelStyleChoice::Islands,
                Message::SetPanelStyle(PanelStyleChoice::Islands),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Floating Pill", "Yüzen Kapsül"),
                self.panel.style == PanelStyleChoice::Floating,
                Message::SetPanelStyle(PanelStyleChoice::Floating),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Full Taskbar", "Tam Çubuk"),
                self.panel.style == PanelStyleChoice::Flush,
                Message::SetPanelStyle(PanelStyleChoice::Flush),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let height_control = row![
            Self::segment_button(
                "48 px",
                self.panel.height <= 50,
                Message::SetPanelHeight(48),
                palette,
            ),
            Self::segment_button(
                "56 px",
                (51..=60).contains(&self.panel.height),
                Message::SetPanelHeight(56),
                palette,
            ),
            Self::segment_button(
                "64 px",
                self.panel.height > 60,
                Message::SetPanelHeight(64),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let time_format_control = row![
            Self::segment_button(
                "24h",
                self.panel.time_format == "%H:%M",
                Message::SetPanelTimeFormat("%H:%M".into()),
                palette,
            ),
            Self::segment_button(
                "24h:ss",
                self.panel.time_format == "%H:%M:%S",
                Message::SetPanelTimeFormat("%H:%M:%S".into()),
                palette,
            ),
            Self::segment_button(
                "12h",
                self.panel.time_format.contains("%I"),
                Message::SetPanelTimeFormat("%I:%M %p".into()),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let autohide_cb = Self::pill_switch(
            self.panel.autohide,
            Message::TogglePanelAutohide(!self.panel.autohide),
            palette,
        );
        let dual_panel_cb = Self::pill_switch(
            self.panel.dual_panel,
            Message::ToggleDualPanel(!self.panel.dual_panel),
            palette,
        );
        let launcher_cb = Self::pill_switch(
            self.panel.show_launcher_button,
            Message::TogglePanelLauncher(!self.panel.show_launcher_button),
            palette,
        );
        let audio_cb = Self::pill_switch(
            self.panel.show_audio,
            Message::TogglePanelAudio(!self.panel.show_audio),
            palette,
        );
        let network_cb = Self::pill_switch(
            self.panel.show_network,
            Message::TogglePanelNetwork(!self.panel.show_network),
            palette,
        );
        let battery_cb = Self::pill_switch(
            self.panel.show_battery,
            Message::TogglePanelBattery(!self.panel.show_battery),
            palette,
        );

        let layout_bento = Self::bento_card(
            Icon::MONITOR,
            lang.tr_en("Layout & Behavior", "Yerleşim ve Davranış"),
            None,
            column![
                Self::setting_item(
                    lang.tr_en("Panel Style", "Panel Stili"),
                    lang.tr_en(
                        "Switch between 3 modular islands, a unified capsule, or full-width taskbar",
                        "3 modüler adacık, birleşik kapsül veya tam genişlik görev çubuğu arasında seçin",
                    ),
                    style_control,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Panel Position", "Panel Konumu"),
                    lang.tr_en(
                        "Choose which screen edge the dock sits on (top, bottom, left, or right)",
                        "Dock'un ekranın hangi kenarında duracağını seçin (üst, alt, sol veya sağ)",
                    ),
                    pos_control,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Panel Height", "Panel Yüksekliği"),
                    lang.tr_en(
                        "Adjust bar vertical thickness in logical pixels",
                        "Panel dikey kalınlığını mantıksal piksel olarak ayarlayın",
                    ),
                    height_control,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Auto-Hide", "Otomatik Gizlenme (Autohide)"),
                    lang.tr_en(
                        "Hide the dock when windows approach to maximize screen space",
                        "Pencereler yaklaştığında ekran alanını artırmak için dock'u gizle",
                    ),
                    autohide_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Dual Panel Mode", "Çift Panel Modu"),
                    lang.tr_en(
                        "Enable complementary status bar alongside the primary dock (applies on next login)",
                        "Birincil dock yanında tamamlayıcı durum çubuğu modunu etkinleştir (sonraki oturum açılışında uygulanır)",
                    ),
                    dual_panel_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Launcher Button", "Başlatıcı Düğmesi"),
                    lang.tr_en(
                        "Show the Corten Launcher shortcut button on the left island",
                        "Sol adacıkta Corten Başlatıcı kısayol düğmesini göster",
                    ),
                    launcher_cb,
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
            palette,
        );

        let modules_bento = Self::bento_card(
            Icon::SLIDERS,
            lang.tr_en("Status & Tray Modules", "Durum ve Çekmece Modülleri"),
            None,
            column![
                Self::setting_item(
                    lang.tr_en("Clock Format", "Saat Formatı"),
                    lang.tr_en(
                        "Choose 24-hour, seconds, or 12-hour format",
                        "24 saat, saniyeli veya 12 saat biçimini seçin",
                    ),
                    time_format_control,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Audio Indicator", "Ses Göstergesi"),
                    lang.tr_en(
                        "Show volume & mute status in the status pill",
                        "Durum alanında ses ve sessiz simgesini göster",
                    ),
                    audio_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Network Indicator", "Ağ Göstergesi"),
                    lang.tr_en(
                        "Show Wi-Fi / wired connectivity icon",
                        "Wi-Fi / kablolu ağ bağlantı simgesini göster",
                    ),
                    network_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Battery Percentage", "Pil Yüzdesi"),
                    lang.tr_en(
                        "Show laptop battery badge inside the panel",
                        "Panel içinde laptop pil yüzdesi rozetini göster",
                    ),
                    battery_cb,
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
            palette,
        );

        column![heading, hero_canvas, layout_bento, modules_bento]
            .spacing(Spacing::MD)
            .into()
    }

    fn view_launcher(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en(
                "Application Launcher & Spotlight",
                "Uygulama Başlatıcı ve Spotlight",
            ))
            .size(Typography::TITLE)
            .font(NOTO_SANS_BOLD)
            .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Configure Spotlight dimensions, launcher style, and system clipboard manager",
                "Spotlight boyutlarını, başlatıcı stilini ve sistem pano yöneticisini yapılandırın",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        // ==================== 1. HERO LAUNCHER STAGE ====================
        let search_sim = container(
            row![
                text(Icon::SEARCH)
                    .font(LUCIDE_FONT)
                    .size(13.0)
                    .color(palette.primary.to_iced()),
                text("Terminal")
                    .size(12.0)
                    .color(palette.text_primary.to_iced()),
                horizontal_space(),
                container(
                    text(lang.tr_en("↵ Launch", "↵ Çalıştır"))
                        .size(10.0)
                        .color(palette.primary.to_iced())
                )
                .padding([2, 6])
                .style(move |_| container::Style {
                    background: Some(iced::Background::Color(iced::Color::from_rgba(
                        palette.primary.r,
                        palette.primary.g,
                        palette.primary.b,
                        0.16
                    ))),
                    border: Border {
                        radius: border::Radius::from(4.0),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            ]
            .spacing(Spacing::SM)
            .align_y(Alignment::Center),
        )
        .padding([8, 14])
        .width(Length::Fixed(320.0))
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(iced::Color {
                a: 0.96,
                ..palette.surface.to_iced()
            })),
            border: Border {
                color: palette.primary.to_iced(),
                width: 1.5,
                radius: border::Radius::from(Radius::SM),
            },
            shadow: Shadow {
                color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.35),
                offset: iced::Vector::new(0.0, 4.0),
                blur_radius: 12.0,
            },
            ..Default::default()
        });

        let hero_canvas = Self::hero_stage(
            column![
                row![
                    text(lang.tr_en(
                        "Live Launcher & Search Simulator",
                        "Canlı Başlatıcı & Arama Simülatörü",
                    ))
                    .size(11.0)
                    .font(NOTO_SANS_MEDIUM)
                    .color(palette.text_muted.to_iced()),
                    horizontal_space(),
                    container(
                        text(match self.launcher.style.as_str() {
                            "startmenu" => lang.tr_en("Style: Start Menu", "Stil: Başlat Menüsü"),
                            "dashboard" => {
                                lang.tr_en("Style: App Dashboard", "Stil: Uygulama Panosu")
                            }
                            _ => lang.tr_en("Style: Spotlight", "Stil: Spotlight"),
                        })
                        .size(10.0)
                        .color(palette.primary.to_iced())
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(
                            palette.primary.r,
                            palette.primary.g,
                            palette.primary.b,
                            0.14
                        ))),
                        border: Border {
                            color: iced::Color::from_rgba(
                                palette.primary.r,
                                palette.primary.g,
                                palette.primary.b,
                                0.35
                            ),
                            width: 1.0,
                            radius: border::Radius::from(6.0),
                        },
                        ..Default::default()
                    }),
                ]
                .width(Length::Fill)
                .align_y(Alignment::Center),
                vertical_space().height(10),
                container(search_sim)
                    .width(Length::Fill)
                    .center_x(Length::Fill),
                vertical_space().height(10),
            ]
            .width(Length::Fill),
            palette,
        );

        // ==================== BENTO CARDS ====================
        let width_control = row![
            Self::segment_button(
                lang.tr_en("600px (Compact)", "600px (Kompakt)"),
                self.launcher.width <= 660,
                Message::SetLauncherWidth(600),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("740px (Default)", "740px (Varsayılan)"),
                (661..=800).contains(&self.launcher.width),
                Message::SetLauncherWidth(740),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("860px (Wide)", "860px (Geniş)"),
                self.launcher.width > 800,
                Message::SetLauncherWidth(860),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let style_control = row![
            Self::segment_button(
                lang.tr_en("Start Menu", "Başlat Menüsü"),
                self.launcher.style == "startmenu",
                Message::SetLauncherDefaultStyle("startmenu".into()),
                palette,
            ),
            Self::segment_button(
                "Spotlight",
                self.launcher.style == "spotlight",
                Message::SetLauncherDefaultStyle("spotlight".into()),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("App Dashboard", "Uygulama Panosu"),
                self.launcher.style == "dashboard",
                Message::SetLauncherDefaultStyle("dashboard".into()),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let style_bento = Self::bento_card(
            Icon::SEARCH,
            lang.tr_en(
                "Launcher Style & Window Size",
                "Başlatıcı Stili & Pencere Boyutu",
            ),
            Some(lang.tr_en("Search", "Arama")),
            column![
                Self::setting_item(
                    lang.tr_en("Default Launcher Style", "Varsayılan Başlatıcı Stili"),
                    lang.tr_en(
                        "Choose between compact Start Menu, Spotlight, or full-screen App Dashboard",
                        "Kompakt Başlat Menüsü, Spotlight veya tam ekran Uygulama Panosu seçimi",
                    ),
                    style_control,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Spotlight Width", "Spotlight Genişliği"),
                    lang.tr_en(
                        "Pixel width of the centered Spotlight search window",
                        "Ortalanmış Spotlight arama penceresinin piksel genişliği",
                    ),
                    width_control,
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
            palette,
        );

        let clip_cb = Self::pill_switch(
            self.launcher.enable_clipboard_history,
            Message::ToggleLauncherClipboard(!self.launcher.enable_clipboard_history),
            palette,
        );

        let clip_limit_control = row![
            Self::segment_button(
                lang.tr_en("25 Items", "25 Öğe"),
                self.launcher.clipboard_history_limit == 25,
                Message::SetClipboardLimit(25),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("50 Items", "50 Öğe"),
                self.launcher.clipboard_history_limit == 50,
                Message::SetClipboardLimit(50),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("100 Items", "100 Öğe"),
                self.launcher.clipboard_history_limit == 100,
                Message::SetClipboardLimit(100),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let clip_bento = Self::bento_card(
            Icon::CLIPBOARD,
            lang.tr_en(
                "Clipboard Manager Integration (Super+Space → :clip)",
                "Pano Yöneticisi Entegrasyonu (Super+Space → :clip)",
            ),
            Some(lang.tr_en("Clipboard", "Pano")),
            column![
                Self::setting_item(
                    lang.tr_en("Enable Clipboard History", "Pano Geçmişini Etkinleştir"),
                    lang.tr_en(
                        "Saves copied text and images to your clipboard history",
                        "Kopyalanan metin ve görsellerin pano geçmişine kaydedilmesini sağlar",
                    ),
                    clip_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Clipboard History Depth", "Pano Geçmişi Derinliği"),
                    lang.tr_en(
                        "Maximum number of copied text and image entries to retain",
                        "Panoda saklanacak maksimum metin ve görsel kopyalama sayısı",
                    ),
                    clip_limit_control,
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
            palette,
        );

        column![heading, hero_canvas, style_bento, clip_bento,]
            .spacing(Spacing::MD)
            .into()
    }

    fn view_widgets(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en("Desktop Widgets", "Masaüstü Bileşenleri"))
                .size(Typography::TITLE)
                .font(NOTO_SANS_BOLD)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Configure Bento desktop widgets and screen edge placement",
                "Bento masaüstü bileşenlerini ve ekran kenarı yerleşimini yapılandırın",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        let clock_cb = Self::pill_switch(
            self.widgets.clock_enabled,
            Message::ToggleWidgetClock(!self.widgets.clock_enabled),
            palette,
        );
        let weather_cb = Self::pill_switch(
            self.widgets.weather_enabled,
            Message::ToggleWidgetWeather(!self.widgets.weather_enabled),
            palette,
        );
        let weather_forecast_cb = Self::pill_switch(
            self.widgets.weather_forecast_enabled,
            Message::ToggleWidgetWeatherForecast(!self.widgets.weather_forecast_enabled),
            palette,
        );
        let sysinfo_cb = Self::pill_switch(
            self.widgets.sysinfo_enabled,
            Message::ToggleWidgetSysinfo(!self.widgets.sysinfo_enabled),
            palette,
        );
        let gpu_cb = Self::pill_switch(
            self.widgets.gpu_enabled,
            Message::ToggleWidgetGpu(!self.widgets.gpu_enabled),
            palette,
        );
        let music_cb = Self::pill_switch(
            self.widgets.music_enabled,
            Message::ToggleWidgetMusic(!self.widgets.music_enabled),
            palette,
        );
        let net_cb = Self::pill_switch(
            self.widgets.network_enabled,
            Message::ToggleWidgetNetwork(!self.widgets.network_enabled),
            palette,
        );
        let scratchpad_cb = Self::pill_switch(
            self.widgets.scratchpad_enabled,
            Message::ToggleWidgetScratchpad(!self.widgets.scratchpad_enabled),
            palette,
        );
        let quick_actions_cb = Self::pill_switch(
            self.widgets.quick_actions_enabled,
            Message::ToggleWidgetQuickActions(!self.widgets.quick_actions_enabled),
            palette,
        );
        let disk_cb = Self::pill_switch(
            self.widgets.disk_enabled,
            Message::ToggleWidgetDisk(!self.widgets.disk_enabled),
            palette,
        );
        let pomodoro_cb = Self::pill_switch(
            self.widgets.pomodoro_enabled,
            Message::ToggleWidgetPomodoro(!self.widgets.pomodoro_enabled),
            palette,
        );

        let is_left = matches!(
            self.widgets.position,
            WidgetsPositionChoice::TopLeft | WidgetsPositionChoice::BottomLeft
        );

        let pos_control = column![
            row![
                Self::segment_button(
                    lang.tr_en("Top Right", "Sağ Üst"),
                    self.widgets.position == WidgetsPositionChoice::TopRight,
                    Message::SetWidgetPosition(WidgetsPositionChoice::TopRight),
                    palette,
                ),
                Self::segment_button(
                    lang.tr_en("Top Left", "Sol Üst"),
                    self.widgets.position == WidgetsPositionChoice::TopLeft,
                    Message::SetWidgetPosition(WidgetsPositionChoice::TopLeft),
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
            row![
                Self::segment_button(
                    lang.tr_en("Bottom Right", "Sağ Alt"),
                    self.widgets.position == WidgetsPositionChoice::BottomRight,
                    Message::SetWidgetPosition(WidgetsPositionChoice::BottomRight),
                    palette,
                ),
                Self::segment_button(
                    lang.tr_en("Bottom Left", "Sol Alt"),
                    self.widgets.position == WidgetsPositionChoice::BottomLeft,
                    Message::SetWidgetPosition(WidgetsPositionChoice::BottomLeft),
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
        ]
        .spacing(Spacing::XS)
        .align_x(Alignment::End);

        let active_count = [
            self.widgets.clock_enabled,
            self.widgets.weather_enabled,
            self.widgets.weather_forecast_enabled,
            self.widgets.sysinfo_enabled,
            self.widgets.gpu_enabled,
            self.widgets.music_enabled,
            self.widgets.network_enabled,
            self.widgets.scratchpad_enabled,
            self.widgets.quick_actions_enabled,
            self.widgets.disk_enabled,
            self.widgets.pomodoro_enabled,
        ]
        .iter()
        .filter(|&&x| x)
        .count();

        let mini_card = |label: &'static str, accent: bool| {
            container(text(label).size(10.0).color(if accent {
                palette.on_primary_container().to_iced()
            } else {
                palette.text_primary.to_iced()
            }))
            .padding([5, 8])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(
                    if accent {
                        palette.primary_container()
                    } else {
                        palette.surface_container_high()
                    }
                    .to_iced()
                    .into(),
                ),
                border: Border {
                    radius: border::Radius::from(Radius::SM),
                    ..Default::default()
                },
                ..Default::default()
            })
        };

        let mut bento_stack = column![].spacing(4).width(Length::Fixed(164.0));
        if self.widgets.clock_enabled || self.widgets.weather_enabled {
            let mut top_row = row![].spacing(4);
            if self.widgets.clock_enabled {
                top_row = top_row.push(mini_card("01:25", false));
            }
            if self.widgets.weather_enabled {
                top_row = top_row.push(mini_card("11°C", false));
            }
            bento_stack = bento_stack.push(top_row);
        }
        if self.widgets.sysinfo_enabled || self.widgets.gpu_enabled {
            let hw_label = match (self.widgets.sysinfo_enabled, self.widgets.gpu_enabled) {
                (true, true) => "CPU / RAM / GPU",
                (true, false) => "CPU / RAM",
                (false, true) => "GPU Telemetry",
                _ => "",
            };
            bento_stack = bento_stack.push(mini_card(hw_label, false));
        }
        if self.widgets.music_enabled {
            bento_stack = bento_stack.push(mini_card(
                lang.tr_en("Media Player", "Medya Oynatıcı"),
                true,
            ));
        }
        if self.widgets.weather_forecast_enabled {
            bento_stack = bento_stack.push(mini_card(
                lang.tr_en("Weather Forecast", "Hava Tahmini"),
                false,
            ));
        }
        if self.widgets.network_enabled {
            bento_stack = bento_stack.push(mini_card(
                lang.tr_en("Network Telemetry", "Ağ Telemetrisi"),
                false,
            ));
        }
        if self.widgets.disk_enabled {
            bento_stack =
                bento_stack.push(mini_card(lang.tr_en("Disk Storage", "Disk Alanı"), false));
        }
        if self.widgets.pomodoro_enabled {
            bento_stack = bento_stack.push(mini_card("Pomodoro 25:00", false));
        }
        if self.widgets.quick_actions_enabled {
            bento_stack = bento_stack.push(mini_card(
                lang.tr_en("Quick Actions", "Hızlı Eylemler"),
                false,
            ));
        }
        if self.widgets.scratchpad_enabled {
            bento_stack =
                bento_stack.push(mini_card(lang.tr_en("Quick Notes", "Hızlı Notlar"), false));
        }

        let desktop_sim = container(if is_left {
            row![bento_stack, horizontal_space()].width(Length::Fill)
        } else {
            row![horizontal_space(), bento_stack].width(Length::Fill)
        })
        .padding(Spacing::SM)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(palette.background.to_iced().into()),
            border: Border {
                radius: border::Radius::from(Radius::MD),
                ..Default::default()
            },
            ..Default::default()
        });

        let hero = Self::hero_stage(
            column![
                row![
                    text(lang.tr_en("Bento Sidebar Preview", "Bento Kenar Paneli Önizlemesi",))
                        .size(11.0)
                        .font(NOTO_SANS_MEDIUM)
                        .color(palette.text_muted.to_iced()),
                    horizontal_space(),
                    text(format!(
                        "{active_count} {}",
                        lang.tr_en("active widgets", "aktif bileşen")
                    ))
                    .size(10.5)
                    .color(palette.primary.to_iced()),
                ]
                .align_y(Alignment::Center)
                .width(Length::Fill),
                desktop_sim,
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let bento_layout = Self::bento_card(
            Icon::MONITOR,
            lang.tr_en("Position", "Konum"),
            None,
            column![Self::setting_item(
                lang.tr_en("Widget Corner", "Bileşen Köşesi"),
                lang.tr_en(
                    "Choose which corner of the screen hosts the Bento sidebar",
                    "Bento kenar çubuğunun ekranın hangi köşesinde duracağını seçin",
                ),
                pos_control,
                palette,
            )]
            .spacing(Spacing::XS),
            palette,
        );

        let bento_toggles = Self::bento_card(
            Icon::LAYOUT_GRID,
            lang.tr_en("Widgets", "Bileşenler"),
            None,
            column![
                Self::setting_item(
                    lang.tr_en("Digital Clock", "Dijital Saat"),
                    lang.tr_en(
                        "Compact clock and date card at the top",
                        "Üst sırada kompakt saat ve tarih kartı",
                    ),
                    clock_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Weather", "Hava Durumu"),
                    lang.tr_en(
                        "Real-time temperature and atmospheric conditions",
                        "Gerçek zamanlı sıcaklık ve atmosfer durumu",
                    ),
                    weather_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Weather Forecast", "Hava Tahmini"),
                    lang.tr_en(
                        "Multi-day outlook and precipitation forecast",
                        "Çok günlük görünüm ve yağış tahmini",
                    ),
                    weather_forecast_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("System Monitor (CPU / RAM)", "Sistem İzleyici (CPU / RAM)"),
                    lang.tr_en(
                        "Live CPU & RAM radial gauges (click to open System Monitor)",
                        "Canlı CPU ve RAM göstergeleri (tıklayınca Sistem Monitörünü açar)",
                    ),
                    sysinfo_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("GPU Telemetry", "GPU Telemetrisi"),
                    lang.tr_en(
                        "Real-time GPU utilization, VRAM, and temperature readout",
                        "Gerçek zamanlı GPU kullanımı, VRAM ve sıcaklık göstergesi",
                    ),
                    gpu_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Media Player (MPRIS)", "Medya Oynatıcı (MPRIS)"),
                    lang.tr_en(
                        "Live sync with Spotify, Brave, and other media players",
                        "Spotify, Brave ve diğer oynatıcılarla canlı senkronizasyon",
                    ),
                    music_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Network Telemetry", "Ağ Telemetrisi"),
                    lang.tr_en(
                        "Real-time download and upload throughput",
                        "Anlık indirme ve yükleme hızı",
                    ),
                    net_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Disk Storage", "Disk Depolama"),
                    lang.tr_en(
                        "Root filesystem capacity and free space meter",
                        "Kök dosya sistemi kapasitesi ve boş alan göstergesi",
                    ),
                    disk_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Pomodoro Timer", "Pomodoro Zamanlayıcı"),
                    lang.tr_en(
                        "25-minute focus and break timer widget",
                        "25 dakikalık odaklanma ve mola zamanlayıcı aracı",
                    ),
                    pomodoro_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Quick Actions", "Hızlı Eylemler"),
                    lang.tr_en(
                        "One-click shortcuts for Terminal, Files, Screenshot, and Monitor",
                        "Terminal, Dosyalar, Ekran Görüntüsü ve Monitör için tek tık kısayollar",
                    ),
                    quick_actions_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Quick Notes", "Hızlı Notlar"),
                    lang.tr_en(
                        "Persistent scratchpad notes on your desktop",
                        "Masaüstünde kalıcı kısa notlar",
                    ),
                    scratchpad_cb,
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
            palette,
        );

        column![heading, hero, bento_layout, bento_toggles]
            .spacing(Spacing::MD)
            .into()
    }

    fn view_input(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en("Keyboard & Mouse", "Klavye ve Fare"))
                .size(Typography::TITLE)
                .font(NOTO_SANS_BOLD)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Configure keyboard layout, touchpad gestures, key remapping, and touch input",
                "Klavye düzenini, touchpad hareketlerini, tuş dönüşümlerini ve dokunmatik girişleri yapılandırın",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        let is_tr = self.input.keyboard_layout == "tr";
        let is_us = self.input.keyboard_layout == "us";
        let layout_control = row![
            Self::segment_button(
                lang.tr_en("English (US)", "İngilizce (US)"),
                is_us,
                Message::SetKeyboardLayout("us".into()),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Turkish (TR-Q)", "Türkçe (TR-Q)"),
                is_tr,
                Message::SetKeyboardLayout("tr".into()),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let natural_cb = Self::pill_switch(
            self.input.natural_scrolling,
            Message::ToggleNaturalScrolling(!self.input.natural_scrolling),
            palette,
        );
        let tap_cb = Self::pill_switch(
            self.input.tap_to_click,
            Message::ToggleTapToClick(!self.input.tap_to_click),
            palette,
        );
        let caps_cb = Self::pill_switch(
            self.input.remap_caps_to_ctrl,
            Message::ToggleCapsToCtrl(!self.input.remap_caps_to_ctrl),
            palette,
        );

        let xkb_badge = if is_tr {
            lang.tr_en("XKB: TR-Q Turkish", "XKB: TR-Q Türkçe")
                .to_string()
        } else if is_us {
            "XKB: US English".to_string()
        } else {
            format!("XKB: {}", self.input.keyboard_layout.to_uppercase())
        };

        let pointer_speed_ctrl = row![
            slider(
                -100..=100,
                self.input.pointer_speed,
                Message::SetPointerSpeed
            )
            .width(Length::Fixed(200.0))
            .style(corten_theme::iced_styles::capsule_slider_style(palette)),
            container(
                text(format!("{:+}%", self.input.pointer_speed))
                    .size(Typography::BODY_SM)
                    .color(palette.text_primary.to_iced())
            )
            .padding([2, 8])
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(
                    palette.surface_container_high().to_iced()
                )),
                border: Border {
                    radius: border::Radius::from(4.0),
                    ..Default::default()
                },
                ..Default::default()
            }),
        ]
        .spacing(Spacing::SM)
        .align_y(Alignment::Center);

        let hero = Self::hero_stage(
            column![
                row![
                    row![
                        text(Icon::KEYBOARD).font(LUCIDE_FONT).size(16).color(palette.primary.to_iced()),
                        text(lang.tr_en(
                            "INPUT DEVICES & HARDWARE DRIVER",
                            "GİRİŞ AYGITLARI & DONANIM SÜRÜCÜSÜ",
                        ))
                            .size(Typography::CAPTION)
                            .font(NOTO_SANS_BOLD)
                            .color(palette.primary.to_iced()),
                    ].spacing(Spacing::XS).align_y(Alignment::Center),
                    horizontal_space(),
                    container(
                        text(xkb_badge)
                            .size(Typography::CAPTION)
                            .color(palette.primary.to_iced())
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(palette.primary.r, palette.primary.g, palette.primary.b, 0.15))),
                        border: Border { color: palette.primary.to_iced(), width: 1.0, radius: border::Radius::from(6.0) },
                        ..Default::default()
                    }),
                    container(
                        text(if self.input.natural_scrolling {
                            lang.tr_en("Natural Scrolling: On", "Doğal Kaydırma: Açık")
                        } else {
                            lang.tr_en("Standard Scrolling", "Standart Kaydırma")
                        })
                            .size(Typography::CAPTION)
                            .color(palette.text_primary.to_iced())
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(palette.surface.r, palette.surface.g, palette.surface.b, 0.7))),
                        border: Border { color: palette.border.to_iced(), width: 1.0, radius: border::Radius::from(6.0) },
                        ..Default::default()
                    }),
                ]
                .align_y(Alignment::Center)
                .width(Length::Fill),
                vertical_space().height(Spacing::XS),
                row![
                    text(lang.tr_en(
                        "Hardware-backed multi-finger gestures and low-latency Wayland keyboard input processed via libinput.",
                        "libinput üzerinden donanım tabanlı parmak jestleri ve düşük gecikmeli Wayland klavye girişleri işlenmektedir.",
                    ))
                        .size(Typography::BODY_SM)
                        .color(palette.text_muted.to_iced()),
                ],
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let bento_keyboard = Self::bento_card(
            Icon::KEYBOARD,
            lang.tr_en("Keyboard Configuration", "Klavye Yapılandırması"),
            Some("XKB"),
            column![
                Self::setting_item(
                    lang.tr_en("Keyboard Layout", "Klavye Düzeni"),
                    lang.tr_en(
                        "Active XKB layout used across terminals and apps",
                        "Terminal ve uygulamalarda yazım için geçerli XKB düzeni",
                    ),
                    layout_control,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Remap CapsLock to Control", "CapsLock tuşunu Control yap"),
                    lang.tr_en(
                        "Ergonomic key mapping for fast terminal and Vim workflows",
                        "Hızlı terminal ve Vim iş akışları için ergonomik tuş eşlemesi",
                    ),
                    caps_cb,
                    palette,
                ),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let bento_pointer = Self::bento_card(
            Icon::SLIDERS,
            lang.tr_en("Pointer & Touchpad", "İşaretçi & Dokunmatik Yüzey"),
            Some("libinput"),
            column![
                Self::setting_item(
                    lang.tr_en("Pointer Speed", "İşaretçi Hızı"),
                    lang.tr_en(
                        "Adjust mouse and touchpad acceleration curve (-100% to +100%)",
                        "Fare ve touchpad imleç ivmesini ayarlayın (-%100 ile +%100 arası)",
                    ),
                    pointer_speed_ctrl,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Natural Scrolling", "Doğal Kaydırma (Natural Scrolling)"),
                    lang.tr_en(
                        "Follow finger direction on touchpad and scroll wheel",
                        "Touchpad ve fare tekerinde parmak hareketini takip et",
                    ),
                    natural_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Tap to Click", "Dokunarak Tıklama (Tap to Click)"),
                    lang.tr_en(
                        "Lightly tap the touchpad surface for primary click",
                        "Touchpad yüzeyine hafifçe dokunarak birincil tıklama yap",
                    ),
                    tap_cb,
                    palette,
                ),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let swipe3_ctrl = row![
            Self::segment_button(
                lang.tr_en("Workspace", "Çalışma Alanı"),
                self.input.swipe_3_fingers == "workspace",
                Message::SetSwipe3Fingers("workspace".into()),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Overview", "Genel Bakış"),
                self.input.swipe_3_fingers == "overview",
                Message::SetSwipe3Fingers("overview".into()),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Fullscreen", "Tam Ekran"),
                self.input.swipe_3_fingers == "maximize",
                Message::SetSwipe3Fingers("maximize".into()),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let swipe4_ctrl = row![
            Self::segment_button(
                lang.tr_en("Overview", "Genel Bakış"),
                self.input.swipe_4_fingers == "overview",
                Message::SetSwipe4Fingers("overview".into()),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("App Dashboard", "Uygulama Panosu"),
                self.input.swipe_4_fingers == "dashboard",
                Message::SetSwipe4Fingers("dashboard".into()),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Game Mode", "Oyun Modu"),
                self.input.swipe_4_fingers == "game-mode",
                Message::SetSwipe4Fingers("game-mode".into()),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let tablet_curve_ctrl = row![
            Self::segment_button(
                lang.tr_en("Soft", "Yumuşak"),
                self.input.tablet_pressure_curve == "soft",
                Message::SetTabletPressureCurve("soft".into()),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Linear", "Doğrusal"),
                self.input.tablet_pressure_curve == "linear",
                Message::SetTabletPressureCurve("linear".into()),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Firm", "Sert"),
                self.input.tablet_pressure_curve == "firm",
                Message::SetTabletPressureCurve("firm".into()),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let tablet_lh_cb = Self::pill_switch(
            self.input.tablet_left_handed,
            Message::ToggleTabletLeftHanded(!self.input.tablet_left_handed),
            palette,
        );

        let bento_gestures_and_tablet = Self::bento_card(
            Icon::ACTIVITY,
            lang.tr_en(
                "Multi-Finger Gestures & Graphics Tablet (Wacom)",
                "Çoklu Parmak Jestleri & Grafik Tableti (Wacom)",
            ),
            Some(lang.tr_en("Gestures & Stylus", "Jest & Kalem")),
            column![
                Self::setting_item(
                    lang.tr_en("3-Finger Swipe Gesture", "3 Parmak Kaydırma Jesti"),
                    lang.tr_en(
                        "Action for horizontal/vertical 3-finger swipe on touchpad",
                        "Touchpad üzerinde 3 parmakla yatay/dikey kaydırma eylemi",
                    ),
                    swipe3_ctrl,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("4-Finger Swipe Gesture", "4 Parmak Kaydırma Jesti"),
                    lang.tr_en(
                        "Action for 4-finger swipe on touchpad",
                        "Touchpad üzerinde 4 parmakla kaydırma eylemi",
                    ),
                    swipe4_ctrl,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "Graphics Tablet Pen Pressure Curve",
                        "Grafik Tableti Kalem Basınç Eğrisi",
                    ),
                    lang.tr_en(
                        "zwp_tablet_v2 stylus tip pressure sensitivity curve",
                        "zwp_tablet_v2 kalem ucu basınç hassasiyeti kalibrasyonu",
                    ),
                    tablet_curve_ctrl,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "Left-Handed Tablet Mode (180° Rotation)",
                        "Sol El Tablet Modu (180° Döndürme)",
                    ),
                    lang.tr_en(
                        "Invert drawing tablet work area for left-handed use",
                        "Çizim tableti çalışma alanını sol el kullanımı için ters çevir",
                    ),
                    tablet_lh_cb,
                    palette,
                ),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        column![
            heading,
            vertical_space().height(Spacing::SM),
            hero,
            vertical_space().height(Spacing::SM),
            bento_keyboard,
            vertical_space().height(Spacing::SM),
            bento_pointer,
            vertical_space().height(Spacing::SM),
            bento_gestures_and_tablet,
        ]
        .spacing(Spacing::SM)
        .into()
    }

    fn view_displays(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en("Displays", "Ekranlar"))
                .size(Typography::TITLE)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Configure display scale, refresh rate, and visual layout arrangement",
                "Ekran ölçeğini, yenileme hızını ve görsel yerleşim düzenini yapılandırın",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        // Visual Interactive Multi-Monitor Arrangement Canvas (cached in self.detected_displays)
        let detected = &self.detected_displays;
        let has_secondary = detected.len() > 1;
        let disp1_name = detected
            .first()
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "DP-1".into());
        let disp2_name = detected
            .get(1)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "HDMI-1".into());

        let is_disp1_selected = self.selected_display == 0;
        let is_disp2_selected = self.selected_display == 1;

        let disp1_label = if detected.first().map(|d| d.is_connected).unwrap_or(true) {
            format!("{} ({})", disp1_name, lang.tr_en("Active", "Aktif"))
        } else {
            format!(
                "{} ({})",
                disp1_name,
                lang.tr_en("Disconnected", "Bağlı Değil")
            )
        };
        let disp2_label = if detected.get(1).map(|d| d.is_connected).unwrap_or(false) {
            format!("{} ({})", disp2_name, lang.tr_en("Connected", "Bağlı"))
        } else {
            format!(
                "{} ({})",
                disp2_name,
                lang.tr_en("Disconnected", "Bağlı Değil")
            )
        };

        let disp1_card = button(
            container(
                column![
                    row![
                        container(text("1").size(11.0).color(palette.on_primary().to_iced()),)
                            .padding([2, 6])
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(
                                    palette.primary.to_iced()
                                )),
                                border: Border {
                                    radius: border::Radius::from(4.0),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                        text(disp1_label)
                            .size(11.0)
                            .color(palette.text_primary.to_iced()),
                    ]
                    .spacing(Spacing::XS)
                    .align_y(Alignment::Center),
                    vertical_space().height(4),
                    text(&self.displays.resolution)
                        .size(10.0)
                        .color(palette.text_muted.to_iced()),
                    text(if lang == Language::Tr {
                        format!("Ölçek: %{}", self.displays.scale_pct)
                    } else {
                        format!("Scale: {}%", self.displays.scale_pct)
                    })
                    .size(10.0)
                    .color(palette.text_muted.to_iced()),
                ]
                .spacing(2)
                .align_x(Alignment::Center),
            )
            .padding(Spacing::SM)
            .center_x(Length::Fixed(150.0))
            .center_y(Length::Fixed(92.0)),
        )
        .style(move |_, status| {
            let border_color = if is_disp1_selected {
                palette.primary.to_iced()
            } else if status == button::Status::Hovered {
                palette.text_muted.to_iced()
            } else {
                palette.border.to_iced()
            };
            let bg = if is_disp1_selected {
                palette.surface_hover.to_iced()
            } else {
                palette.surface.to_iced()
            };
            button::Style {
                background: Some(iced::Background::Color(bg)),
                border: Border {
                    color: border_color,
                    width: if is_disp1_selected { 2.0 } else { 1.0 },
                    radius: border::Radius::from(Radius::SM),
                },
                shadow: Shadow {
                    color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.2),
                    offset: iced::Vector::new(0.0, 2.0),
                    blur_radius: 8.0,
                },
                ..Default::default()
            }
        })
        .on_press(Message::SelectDisplayCard(0));

        let disp2_card = button(
            container(
                column![
                    row![
                        container(text("2").size(11.0).color(palette.on_primary().to_iced()),)
                            .padding([2, 6])
                            .style(move |_| container::Style {
                                background: Some(iced::Background::Color(
                                    palette.primary.to_iced()
                                )),
                                border: Border {
                                    radius: border::Radius::from(4.0),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                        text(disp2_label)
                            .size(11.0)
                            .color(palette.text_primary.to_iced()),
                    ]
                    .spacing(Spacing::XS)
                    .align_y(Alignment::Center),
                    vertical_space().height(4),
                    text(lang.tr_en("External Display", "Harici Ekran"))
                        .size(10.0)
                        .color(palette.text_muted.to_iced()),
                    text(if lang == Language::Tr {
                        format!("Ölçek: %{}", self.displays.secondary_scale_pct)
                    } else {
                        format!("Scale: {}%", self.displays.secondary_scale_pct)
                    })
                    .size(10.0)
                    .color(palette.text_muted.to_iced()),
                ]
                .spacing(2)
                .align_x(Alignment::Center),
            )
            .padding(Spacing::SM)
            .center_x(Length::Fixed(150.0))
            .center_y(Length::Fixed(92.0)),
        )
        .style(move |_, status| {
            let border_color = if is_disp2_selected {
                palette.primary.to_iced()
            } else if status == button::Status::Hovered {
                palette.text_muted.to_iced()
            } else {
                palette.border.to_iced()
            };
            let bg = if is_disp2_selected {
                palette.surface_hover.to_iced()
            } else {
                palette.surface.to_iced()
            };
            button::Style {
                background: Some(iced::Background::Color(bg)),
                border: Border {
                    color: border_color,
                    width: if is_disp2_selected { 2.0 } else { 1.0 },
                    radius: border::Radius::from(Radius::SM),
                },
                shadow: Shadow {
                    color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.2),
                    offset: iced::Vector::new(0.0, 2.0),
                    blur_radius: 8.0,
                },
                ..Default::default()
            }
        })
        .on_press(Message::SelectDisplayCard(1));

        let visual_offset = (self.displays.offset_y as f32 / 25.0).clamp(-35.0, 35.0);
        let disp2_canvas_card = container(disp2_card).padding(iced::Padding {
            top: if visual_offset > 0.0 {
                visual_offset
            } else {
                0.0
            },
            right: 0.0,
            bottom: if visual_offset < 0.0 {
                -visual_offset
            } else {
                0.0
            },
            left: 0.0,
        });

        let visual_stage: Element<'_, Message> = if !has_secondary {
            column![
                disp1_card,
                text(lang.tr_en("Single-display mode detected", "Tek ekran modu algılandı",))
                    .size(10.0)
                    .color(palette.text_muted.to_iced()),
            ]
            .spacing(Spacing::XS)
            .align_x(Alignment::Center)
            .into()
        } else {
            match self.displays.arrangement.as_str() {
                "extend-left" => row![disp2_canvas_card, disp1_card]
                    .spacing(16)
                    .align_y(Alignment::Center)
                    .into(),
                "extend-above" => column![disp2_canvas_card, disp1_card]
                    .spacing(12)
                    .align_x(Alignment::Center)
                    .into(),
                "extend-below" => column![disp1_card, disp2_canvas_card]
                    .spacing(12)
                    .align_x(Alignment::Center)
                    .into(),
                "mirror" => row![
                    disp1_card,
                    text("⇄").size(18.0).color(palette.primary.to_iced()),
                    disp2_canvas_card
                ]
                .spacing(12)
                .align_y(Alignment::Center)
                .into(),
                _ => row![disp1_card, disp2_canvas_card]
                    .spacing(16)
                    .align_y(Alignment::Center)
                    .into(), // default extend-right
            }
        };

        let stage_height = if has_secondary
            && matches!(
                self.displays.arrangement.as_str(),
                "extend-above" | "extend-below"
            ) {
            215.0
        } else {
            150.0
        };

        let arranger_container = container(
            column![
                row![
                    text(lang.tr_en(
                        "Visual Display Arrangement & KScreen Canvas",
                        "Görsel Ekran Konumlandırma & KScreen Tuvali",
                    ))
                    .size(Typography::CAPTION)
                    .color(palette.text_muted.to_iced()),
                    horizontal_space(),
                    button(
                        text(lang.tr_en("Refresh", "Yenile"))
                            .size(11.0)
                            .color(palette.text_primary.to_iced()),
                    )
                    .padding([4, 8])
                    .style(move |_, status| secondary_button_style(palette, status))
                    .on_press(Message::RefreshDisplays),
                ]
                .align_y(Alignment::Center),
                container(visual_stage)
                    .center_x(Length::Fill)
                    .center_y(Length::Fixed(stage_height)),
                row![
                    Self::segment_button(
                        lang.tr_en("← Left", "← Sol"),
                        self.displays.arrangement == "extend-left",
                        Message::SetDisplayArrangement("extend-left".into()),
                        palette,
                    ),
                    Self::segment_button(
                        lang.tr_en("Right →", "Sağ →"),
                        self.displays.arrangement == "extend-right",
                        Message::SetDisplayArrangement("extend-right".into()),
                        palette,
                    ),
                    Self::segment_button(
                        lang.tr_en("↑ Above", "↑ Üst"),
                        self.displays.arrangement == "extend-above",
                        Message::SetDisplayArrangement("extend-above".into()),
                        palette,
                    ),
                    Self::segment_button(
                        lang.tr_en("↓ Below", "↓ Alt"),
                        self.displays.arrangement == "extend-below",
                        Message::SetDisplayArrangement("extend-below".into()),
                        palette,
                    ),
                    Self::segment_button(
                        lang.tr_en("⇄ Mirror", "⇄ Ayna"),
                        self.displays.arrangement == "mirror",
                        Message::SetDisplayArrangement("mirror".into()),
                        palette,
                    ),
                ]
                .spacing(Spacing::XS)
                .align_y(Alignment::Center),
                vertical_space().height(4),
                row![
                    text(format!(
                        "{}: {} px",
                        lang.tr_en("Vertical Position Offset", "Düşey Konum Ofseti"),
                        self.displays.offset_y
                    ))
                    .size(11.0)
                    .color(palette.text_muted.to_iced()),
                    horizontal_space(),
                    Self::segment_button(
                        lang.tr_en("Top (0 px)", "Üst (0 px)"),
                        self.displays.offset_y == 0,
                        Message::SetDisplayOffsetY(0),
                        palette,
                    ),
                    Self::segment_button(
                        lang.tr_en("Center (180 px)", "Ortala (180 px)"),
                        self.displays.offset_y == 180,
                        Message::SetDisplayOffsetY(180),
                        palette,
                    ),
                    Self::segment_button(
                        lang.tr_en("Bottom (360 px)", "Alt (360 px)"),
                        self.displays.offset_y == 360,
                        Message::SetDisplayOffsetY(360),
                        palette,
                    ),
                ]
                .spacing(Spacing::XS)
                .align_y(Alignment::Center),
                slider(
                    -1080..=1080,
                    self.displays.offset_y,
                    Message::SetDisplayOffsetY
                )
                .width(Length::Fill)
                .style(corten_theme::iced_styles::capsule_slider_style(palette)),
            ]
            .spacing(Spacing::SM)
            .width(Length::Fill),
        )
        .padding(Spacing::MD)
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(palette.background.to_iced())),
            border: Border {
                color: palette.border.to_iced(),
                width: 1.0,
                radius: border::Radius::from(Radius::MD),
            },
            ..Default::default()
        });

        let fmt_pct = |pct: u32| -> String {
            if lang == Language::Tr {
                format!("%{pct}")
            } else {
                format!("{pct}%")
            }
        };

        let scale_control = row![
            Self::segment_button(
                fmt_pct(100),
                self.displays.scale_pct == 100,
                Message::SetDisplayScale(100),
                palette,
            ),
            Self::segment_button(
                fmt_pct(125),
                self.displays.scale_pct == 125,
                Message::SetDisplayScale(125),
                palette,
            ),
            Self::segment_button(
                fmt_pct(150),
                self.displays.scale_pct == 150,
                Message::SetDisplayScale(150),
                palette,
            ),
            Self::segment_button(
                fmt_pct(175),
                self.displays.scale_pct == 175,
                Message::SetDisplayScale(175),
                palette,
            ),
            Self::segment_button(
                fmt_pct(200),
                self.displays.scale_pct == 200,
                Message::SetDisplayScale(200),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let resolution_input = text_input(
            lang.tr_en(
                "auto or e.g. 2560x1440@60Hz",
                "auto veya örn. 2560x1440@60Hz",
            ),
            &self.displays.resolution,
        )
        .on_input(Message::SetDisplayResolution)
        .width(Length::Fixed(220.0))
        .padding([Spacing::SM, Spacing::MD])
        .style(move |_, status| {
            corten_theme::iced_styles::corten_text_input_style(palette, status)
        });

        let mut mode_pills: Vec<Element<'_, Message>> = vec![Self::segment_button(
            lang.tr_en("Auto (Native)", "Otomatik (Yerel)"),
            self.displays.resolution.trim().is_empty()
                || self.displays.resolution.trim().eq_ignore_ascii_case("auto"),
            Message::SetDisplayResolution("auto".into()),
            palette,
        )];
        if let Some(primary_info) = detected.first() {
            for mode_str in primary_info.modes.iter().take(4) {
                let selected = self
                    .displays
                    .resolution
                    .trim()
                    .eq_ignore_ascii_case(mode_str)
                    || self
                        .displays
                        .resolution
                        .trim()
                        .starts_with(&format!("{mode_str}@"));
                mode_pills.push(Self::segment_button(
                    mode_str.clone(),
                    selected,
                    Message::SetDisplayResolution(mode_str.clone()),
                    palette,
                ));
            }
        }
        let resolution_control = column![
            row(mode_pills)
                .spacing(Spacing::XS)
                .align_y(Alignment::Center),
            resolution_input,
        ]
        .spacing(Spacing::XS)
        .align_x(Alignment::End);

        let night_light_cb = Self::pill_switch(
            self.displays.night_light,
            Message::ToggleNightLight(!self.displays.night_light),
            palette,
        );
        let auto_night_light_cb = Self::pill_switch(
            self.displays.auto_night_light,
            Message::ToggleAutoNightLight(!self.displays.auto_night_light),
            palette,
        );
        let vrr_cb = Self::pill_switch(
            self.displays.vrr,
            Message::ToggleVrr(!self.displays.vrr),
            palette,
        );
        let tearing_cb = Self::pill_switch(
            self.displays.allow_tearing,
            Message::ToggleAllowTearing(!self.displays.allow_tearing),
            palette,
        );

        let cur_cs =
            corten_services::color_management::ColorSpace::parse_str(&self.displays.color_space);
        let color_space_picker = row![
            Self::segment_button(
                lang.tr_en("sRGB (Standard)", "sRGB (Standart)"),
                cur_cs == corten_services::color_management::ColorSpace::Srgb,
                Message::SetDisplayColorSpace("srgb".into()),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("DCI-P3 (Wide Gamut)", "DCI-P3 (Geniş Gamut)"),
                cur_cs == corten_services::color_management::ColorSpace::DciP3,
                Message::SetDisplayColorSpace("dci-p3".into()),
                palette,
            ),
            Self::segment_button(
                "BT.2020 (HDR)",
                cur_cs == corten_services::color_management::ColorSpace::Bt2020,
                Message::SetDisplayColorSpace("bt2020".into()),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let hdr_cb = Self::pill_switch(
            self.displays.hdr_enabled,
            Message::ToggleDisplayHdr(!self.displays.hdr_enabled),
            palette,
        );

        let max_nits = self.displays.max_luminance_nits.unwrap_or(400);
        let max_luminance_slider = row![
            slider(300..=2000, max_nits, Message::SetDisplayMaxLuminance)
                .width(Length::Fixed(180.0))
                .style(corten_theme::iced_styles::capsule_slider_style(palette)),
            text(format!("{} nits", max_nits))
                .size(Typography::BODY_SM)
                .color(palette.text_primary.to_iced()),
        ]
        .spacing(Spacing::SM)
        .align_y(Alignment::Center);

        let icc_status = if let Some(ref path) = self.displays.icc_profile {
            let label = self
                .cached_icc_desc
                .as_ref()
                .filter(|(cached_path, _)| cached_path == path)
                .map(|(_, desc)| desc.clone())
                .unwrap_or_else(|| {
                    path.split('/')
                        .next_back()
                        .unwrap_or(lang.tr_en("Custom Profile", "Özel Profil"))
                        .to_string()
                });
            row![
                text(label)
                    .size(Typography::BODY_SM)
                    .color(palette.primary.to_iced()),
                button(
                    text(lang.tr_en("Remove", "Kaldır"))
                        .size(11.0)
                        .color(palette.text_primary.to_iced()),
                )
                .padding([4, 8])
                .style(move |_, status| secondary_button_style(palette, status))
                .on_press(Message::ClearIccProfile),
            ]
            .spacing(Spacing::SM)
            .align_y(Alignment::Center)
        } else {
            row![
                text(lang.tr_en(
                    "Default Hardware Profile (EDID)",
                    "Varsayılan Donanım Profili (EDID)",
                ))
                .size(Typography::BODY_SM)
                .color(palette.text_muted.to_iced()),
                button(
                    text(lang.tr_en("Load Profile (.icc)", "Profil Yükle (.icc)"))
                        .size(11.0)
                        .color(palette.text_primary.to_iced()),
                )
                .padding([4, 8])
                .style(move |_, status| secondary_button_style(palette, status))
                .on_press(Message::ChooseIccProfile),
            ]
            .spacing(Spacing::SM)
            .align_y(Alignment::Center)
        };

        let brightness_slider = row![
            slider(
                10..=100,
                self.displays.brightness_pct,
                Message::SetBrightness
            )
            .width(Length::Fixed(180.0))
            .style(corten_theme::iced_styles::capsule_slider_style(palette)),
            text(fmt_pct(u32::from(self.displays.brightness_pct)))
                .size(Typography::BODY_SM)
                .color(palette.text_primary.to_iced()),
        ]
        .spacing(Spacing::SM)
        .align_y(Alignment::Center);

        let secondary_scale_control = row![
            Self::segment_button(
                fmt_pct(100),
                self.displays.secondary_scale_pct == 100,
                Message::SetSecondaryScale(100),
                palette,
            ),
            Self::segment_button(
                fmt_pct(125),
                self.displays.secondary_scale_pct == 125,
                Message::SetSecondaryScale(125),
                palette,
            ),
            Self::segment_button(
                fmt_pct(150),
                self.displays.secondary_scale_pct == 150,
                Message::SetSecondaryScale(150),
                palette,
            ),
            Self::segment_button(
                fmt_pct(175),
                self.displays.secondary_scale_pct == 175,
                Message::SetSecondaryScale(175),
                palette,
            ),
            Self::segment_button(
                fmt_pct(200),
                self.displays.secondary_scale_pct == 200,
                Message::SetSecondaryScale(200),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let hero = Self::hero_stage(arranger_container, palette);

        let bento_scale = Self::bento_card(
            Icon::MONITOR,
            lang.tr_en("Display Scale & Resolution", "Ekran Ölçeği & Çözünürlük"),
            Some("DRM / KMS"),
            column![
                Self::setting_item(
                    lang.tr_en(
                        "Primary Display Scale (eDP-1 / Laptop)",
                        "Birincil Ekran Ölçeği (eDP-1 / Dizüstü)",
                    ),
                    lang.tr_en(
                        "Set fractional interface scaling for the built-in display",
                        "Dahili birincil ekranın kesirli arayüz ölçeğini ayarlayın",
                    ),
                    scale_control,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "Resolution & Refresh Rate",
                        "Çözünürlük ve Yenileme Hızı",
                    ),
                    lang.tr_en(
                        "Pick a detected DRM mode or enter width x height @ Hz",
                        "Algılanan bir DRM modu seçin veya genişlik x yükseklik @ Hz girin",
                    ),
                    resolution_control,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "Secondary Display Scale (External)",
                        "İkincil Ekran Ölçeği (Harici)",
                    ),
                    lang.tr_en(
                        "Per-output independent scale factor for dual-display setups",
                        "Çift ekran kurulumunda çıkışa özel bağımsız ölçek katsayısı",
                    ),
                    secondary_scale_control,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "Auto Fullscreen Game Mode",
                        "Otomatik Tam Ekran Oyun Modu",
                    ),
                    lang.tr_en(
                        "Automatically enables VRR, Tearing, Direct Scanout, and blur bypass for fullscreen games",
                        "Tam ekran oyunlarda VRR, Tearing, Direct Scanout ve blur kapatmayı otomatik etkinleştirir",
                    ),
                    Self::pill_switch(
                        self.displays.auto_fullscreen_game_mode,
                        Message::ToggleAutoFullscreenGameMode(
                            !self.displays.auto_fullscreen_game_mode,
                        ),
                        palette,
                    ),
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "XWayland Crisp Scaling (Force Zero Scaling)",
                        "XWayland Keskin Ölçekleme (Force Zero Scaling)",
                    ),
                    lang.tr_en(
                        "Prevents legacy X11 apps from looking blurry under fractional scaling (125%/150%)",
                        "Kesirli ölçeklemede (%125/%150) eski X11 uygulamalarının bulanıklaşmasını önler",
                    ),
                    Self::pill_switch(
                        self.displays.xwayland_force_zero_scaling,
                        Message::ToggleXwaylandZeroScaling(!self.displays.xwayland_force_zero_scaling),
                        palette,
                    ),
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Screen Brightness", "Ekran Parlaklığı"),
                    lang.tr_en(
                        "Hardware backlight brightness control",
                        "Donanım arka aydınlatma parlaklığı kontrolü",
                    ),
                    brightness_slider,
                    palette,
                ),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let bento_refresh = Self::bento_card(
            Icon::SUN,
            lang.tr_en(
                "Display & Refresh Technologies",
                "Görüntüleme & Yenileme Teknolojileri",
            ),
            Some(lang.tr_en("VRR & Night Light", "VRR & Gece Işığı")),
            column![
                Self::setting_item(
                    lang.tr_en(
                        "Night Light (Blue Light Filter)",
                        "Gece Işığı (Night Light - Mavi Işık Filtresi)",
                    ),
                    lang.tr_en(
                        "Shift display color temperature toward warm tones to reduce eye strain",
                        "Göz yorgunluğunu azaltmak için ekran renk sıcaklığını sıcak tonlara kaydır",
                    ),
                    night_light_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "Automatic Sunset / Night Light Schedule",
                        "Otomatik Gün Batımı / Gece Işığı Zamanlayıcısı",
                    ),
                    if lang == Language::Tr {
                        format!(
                            "Günün saatine göre ({:02}:00 - {:02}:00) mavi ışık filtresini otomatik açar",
                            self.displays.night_light_start_hour,
                            self.displays.night_light_end_hour
                        )
                    } else {
                        format!(
                            "Automatically toggles blue light filter by schedule ({:02}:00 - {:02}:00)",
                            self.displays.night_light_start_hour,
                            self.displays.night_light_end_hour
                        )
                    },
                    row![
                        button(
                            text(format!("{:02}:00", self.displays.night_light_start_hour))
                                .size(11.0)
                                .color(palette.text_primary.to_iced()),
                        )
                        .padding([4, 8])
                        .style(move |_, status| secondary_button_style(palette, status))
                        .on_press(Message::SetNightLightStartHour(
                            (self.displays.night_light_start_hour + 1) % 24,
                        )),
                        text("→")
                            .size(11.0)
                            .color(palette.text_muted.to_iced()),
                        button(
                            text(format!("{:02}:00", self.displays.night_light_end_hour))
                                .size(11.0)
                                .color(palette.text_primary.to_iced()),
                        )
                        .padding([4, 8])
                        .style(move |_, status| secondary_button_style(palette, status))
                        .on_press(Message::SetNightLightEndHour(
                            (self.displays.night_light_end_hour + 1) % 24,
                        )),
                        auto_night_light_cb,
                    ]
                    .spacing(Spacing::XS)
                    .align_y(Alignment::Center),
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "VRR (FreeSync / Variable Refresh Rate)",
                        "VRR (FreeSync / Değişken Tazeleme Hızı)",
                    ),
                    lang.tr_en(
                        "Synchronizes monitor refresh rate dynamically with game FPS on supported panels",
                        "Desteklenen monitörlerde ekran yenileme hızını dinamik FPS ile senkronize eder",
                    ),
                    vrr_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "Low-Latency Game Mode (Tearing / V-Sync Bypass)",
                        "Düşük Gecikmeli Oyun Modu (Tearing / V-Sync Bypass)",
                    ),
                    lang.tr_en(
                        "Eliminates V-Sync input lag completely in competitive games",
                        "Rekabetçi oyunlarda V-Sync giriş gecikmesini (input lag) tamamen ortadan kaldırır",
                    ),
                    tearing_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "CAS Upscale Sharpening",
                        "CAS Ölçek Keskinleştirme",
                    ),
                    lang.tr_en(
                        "Apply 5-tap Contrast Adaptive Sharpening to low-resolution fullscreen games",
                        "Düşük çözünürlüklü tam ekran oyunlara 5 noktalı CAS keskinleştirme uygular",
                    ),
                    Self::pill_switch(
                        self.displays.cas_sharpening,
                        Message::ToggleCasSharpening(!self.displays.cas_sharpening),
                        palette,
                    ),
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "CAS Sharpness Intensity",
                        "CAS Keskinlik Yoğunluğu",
                    ),
                    lang.tr_en(
                        "Tune Contrast Adaptive Sharpening filter strength (0% - 100%)",
                        "CAS keskinleştirme filtresi yoğunluğunu ayarlayın (%0 - %100)",
                    ),
                    row![
                        slider(
                            0..=100,
                            (self.displays.cas_sharpness.clamp(0.0, 1.0) * 100.0).round() as u32,
                            Message::SetCasSharpness,
                        )
                        .width(Length::Fixed(180.0))
                        .style(corten_theme::iced_styles::capsule_slider_style(palette)),
                        text(fmt_pct(
                            (self.displays.cas_sharpness.clamp(0.0, 1.0) * 100.0).round() as u32
                        ))
                        .size(Typography::BODY_SM)
                        .color(palette.text_primary.to_iced()),
                    ]
                    .spacing(Spacing::SM)
                    .align_y(Alignment::Center),
                    palette,
                ),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let bento_color = Self::bento_card(
            Icon::DROPLET,
            lang.tr_en(
                "Color Management & HDR",
                "Renk Yönetimi & HDR (Color Management)",
            ),
            Some("Wayland Color v1"),
            column![
                Self::setting_item(
                    lang.tr_en("Color Space & Gamut", "Renk Uzayı ve Gamut (Color Space)"),
                    lang.tr_en(
                        "Monitor panel color gamut (sRGB / DCI-P3 / BT.2020)",
                        "Monitör panelinin renk kapsamı (sRGB / DCI-P3 / BT.2020)",
                    ),
                    color_space_picker,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("HDR10 / ST.2084 PQ Output", "HDR10 / ST.2084 PQ Çıkışı"),
                    lang.tr_en(
                        "10-bit SMPTE ST 2084 high dynamic range and wide gamut DRM metadata signaling",
                        "10-bit SMPTE ST 2084 dinamik aralık ve geniş renk gamutu DRM metadata sinyali",
                    ),
                    hdr_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("HDR Peak Luminance", "HDR Tepe Parlaklığı (Peak Luminance)"),
                    lang.tr_en(
                        "Maximum peak brightness supported by the monitor hardware (cd/m²)",
                        "Monitör donanımının desteklediği maksimum tepe parlaklık düzeyi (cd/m²)",
                    ),
                    max_luminance_slider,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "Monitor ICC Calibration Profile",
                        "Monitör ICC Kalibrasyon Profili",
                    ),
                    lang.tr_en(
                        "Hardware color accuracy and ICC color management profile",
                        "Donanımsal renk doğruluğu ve ICC renk yönetim profili",
                    ),
                    icc_status,
                    palette,
                ),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        column![
            heading,
            vertical_space().height(Spacing::SM),
            hero,
            vertical_space().height(Spacing::SM),
            bento_scale,
            vertical_space().height(Spacing::SM),
            bento_refresh,
            vertical_space().height(Spacing::SM),
            bento_color,
        ]
        .spacing(Spacing::SM)
        .into()
    }

    fn view_sound(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en("Sound & Inputs", "Ses ve Girişler"))
                .size(Typography::TITLE)
                .font(NOTO_SANS_BOLD)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Configure master volume, stereo PipeWire routing, and microphone gain",
                "Ana ses düzeyini, stereo PipeWire yönlendirmesini ve mikrofon kayıt seviyesini yapılandırın",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        let test_btn = button(
            row![
                text(Icon::VOLUME).font(LUCIDE_FONT).size(13.0),
                text(lang.tr_en("Test Sound", "Sesi Test Et"))
                    .size(Typography::CAPTION)
                    .font(NOTO_SANS_SEMIBOLD),
            ]
            .spacing(Spacing::XS)
            .align_y(Alignment::Center),
        )
        .padding([6, 12])
        .style(move |_, status| {
            let bg = if matches!(status, button::Status::Hovered) {
                iced::Color::from_rgba(
                    palette.primary.r,
                    palette.primary.g,
                    palette.primary.b,
                    0.28,
                )
            } else {
                iced::Color::from_rgba(
                    palette.primary.r,
                    palette.primary.g,
                    palette.primary.b,
                    0.16,
                )
            };
            button::Style {
                background: Some(iced::Background::Color(bg)),
                text_color: palette.primary.to_iced(),
                border: Border {
                    color: palette.primary.to_iced(),
                    width: 1.0,
                    radius: border::Radius::from(6.0),
                },
                ..Default::default()
            }
        })
        .on_press(Message::TestSoundOutput);

        let out_vol_slider = row![
            slider(0..=100, self.sound.output_volume, Message::SetOutputVolume)
                .width(Length::Fixed(220.0))
                .style(corten_theme::iced_styles::capsule_slider_style(palette)),
            container(
                text(if lang == Language::Tr {
                    format!("%{}", self.sound.output_volume)
                } else {
                    format!("{}%", self.sound.output_volume)
                })
                .size(Typography::BODY_SM)
                .color(palette.text_primary.to_iced())
            )
            .padding([2, 8])
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(
                    palette.surface_container_high().to_iced()
                )),
                border: Border {
                    radius: border::Radius::from(4.0),
                    ..Default::default()
                },
                ..Default::default()
            }),
        ]
        .spacing(Spacing::SM)
        .align_y(Alignment::Center);

        let in_vol_slider = row![
            slider(0..=100, self.sound.input_volume, Message::SetInputVolume)
                .width(Length::Fixed(220.0))
                .style(corten_theme::iced_styles::capsule_slider_style(palette)),
            container(
                text(if lang == Language::Tr {
                    format!("%{}", self.sound.input_volume)
                } else {
                    format!("{}%", self.sound.input_volume)
                })
                .size(Typography::BODY_SM)
                .color(palette.text_primary.to_iced())
            )
            .padding([2, 8])
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(
                    palette.surface_container_high().to_iced()
                )),
                border: Border {
                    radius: border::Radius::from(4.0),
                    ..Default::default()
                },
                ..Default::default()
            }),
        ]
        .spacing(Spacing::SM)
        .align_y(Alignment::Center);

        let mute_cb = Self::pill_switch(
            self.sound.mute_output,
            Message::ToggleMuteSound(!self.sound.mute_output),
            palette,
        );

        let output_device = text_input(
            lang.tr_en(
                "Default device or PipeWire node name",
                "Varsayılan aygıt veya PipeWire node adı",
            ),
            &self.sound.output_device,
        )
        .on_input(Message::SetOutputDevice)
        .width(Length::Fixed(210.0))
        .padding([7, 12])
        .style(move |_, status| {
            corten_theme::iced_styles::corten_text_input_style(palette, status)
        });

        let refresh_sinks_btn = button(
            row![
                text(Icon::REFRESH).font(LUCIDE_FONT).size(12.0),
                text(lang.tr_en("Refresh", "Yenile")).size(Typography::CAPTION),
            ]
            .spacing(Spacing::XS)
            .align_y(Alignment::Center),
        )
        .padding([6, 10])
        .style(move |_, status| secondary_button_style(palette, status))
        .on_press(Message::RefreshAudioSinks);

        let mut dev_col = column![
            row![output_device, refresh_sinks_btn]
                .spacing(Spacing::XS)
                .align_y(Alignment::Center),
        ]
        .spacing(Spacing::XS)
        .align_x(Alignment::End);

        if !self.audio_sinks.is_empty() {
            for chunk in self.audio_sinks.chunks(2) {
                let mut sink_row = row![].spacing(Spacing::XS);
                for sink in chunk {
                    let is_active = self.sound.output_device == sink.id.to_string()
                        || (self.sound.output_device == "Default Audio Device" && sink.is_default);
                    let mut short_name: String = sink.name.chars().take(22).collect();
                    if sink.name.chars().count() > 22 {
                        short_name.push_str("...");
                    }
                    let label = format!("{} (#{} )", short_name, sink.id);
                    sink_row = sink_row.push(Self::segment_button(
                        label,
                        is_active,
                        Message::SelectAudioSink(sink.id),
                        palette,
                    ));
                }
                dev_col = dev_col.push(sink_row);
            }
        }

        // Output Group
        let out_vol_row = Self::settings_row(
            Some(Icon::VOLUME),
            lang.tr_en("Output Volume", "Çıkış Ses Düzeyi"),
            Some(lang.tr_en(
                "Master system playback level on default audio output",
                "Varsayılan ses çıkışındaki ana sistem oynatma düzeyi",
            )),
            out_vol_slider,
            palette,
        );
        let mute_row = Self::settings_row(
            Some(if self.sound.mute_output {
                Icon::VOLUME_X
            } else {
                Icon::VOLUME
            }),
            lang.tr_en("Mute All Audio", "Tüm Sesleri Sustur (Mute)"),
            Some(lang.tr_en(
                "Immediately mute all system audio output",
                "Tüm sistem ses çıkışını anında sessize al",
            )),
            mute_cb,
            palette,
        );
        let dev_row = Self::settings_row(
            Some(Icon::MUSIC),
            lang.tr_en("Audio Output Device", "Ses Çıkış Aygıtı"),
            Some(lang.tr_en(
                "Select a detected PipeWire sink or enter a node ID/name",
                "Algılanan PipeWire çıkışını seçin veya node kimliği/adı girin",
            )),
            dev_col,
            palette,
        );
        let test_row = Self::settings_row(
            Some(Icon::VOLUME),
            lang.tr_en("Speaker Test", "Hoparlör Testi"),
            Some(lang.tr_en(
                "Send a stereo test chime to the PipeWire audio output",
                "PipeWire ses çıkış kanalına stereo test sinyali gönder",
            )),
            test_btn,
            palette,
        );
        let output_group =
            Self::settings_group(vec![out_vol_row, mute_row, dev_row, test_row], palette);

        // Input Group
        let in_vol_row = Self::settings_row(
            Some(Icon::MIC),
            lang.tr_en("Microphone Input Level", "Mikrofon Giriş Düzeyi"),
            Some(lang.tr_en(
                "Default recording level and microphone input gain",
                "Varsayılan ses kayıt seviyesi ve mikrofon giriş hassasiyeti",
            )),
            in_vol_slider,
            palette,
        );
        let input_group = Self::settings_group(vec![in_vol_row], palette);

        column![
            heading,
            Self::section_header(
                lang.tr_en(
                    "AUDIO OUTPUT (SPEAKERS & HEADPHONES)",
                    "SES ÇIKIŞI (HOPARLÖR & KULAKLIK)",
                ),
                palette,
            ),
            output_group,
            Self::section_header(
                lang.tr_en(
                    "AUDIO INPUT (MICROPHONE & RECORDING)",
                    "SES GİRİŞİ (MİKROFON & KAYIT)",
                ),
                palette,
            ),
            input_group,
        ]
        .spacing(Spacing::MD)
        .into()
    }

    fn view_bluetooth(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en("Network & Bluetooth Devices", "Ağ ve Bluetooth Aygıtları"))
                .size(Typography::TITLE)
                .font(NOTO_SANS_BOLD)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Manage wireless networks, Bluetooth devices, VPN profiles, and Wi-Fi hotspot",
                "Kablosuz ağları, Bluetooth aygıtlarını, VPN profillerini ve Wi-Fi erişim noktasını yönetin",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        let power_cb = Self::pill_switch(
            self.bluetooth_powered,
            Message::ToggleBluetoothPower(!self.bluetooth_powered),
            palette,
        );

        let connected_count = self
            .bluetooth_devices
            .iter()
            .filter(|d| d.is_connected)
            .count();

        let hero = Self::hero_stage(
            column![
                row![
                    row![
                        text(Icon::BLUETOOTH).font(LUCIDE_FONT).size(16).color(palette.primary.to_iced()),
                        text(lang.tr_en(
                            "WIRELESS BLUEZ CONNECTION HUB",
                            "KABLOSUZ BLUEZ BAĞLANTI MERKEZİ",
                        ))
                            .size(Typography::CAPTION)
                            .font(NOTO_SANS_BOLD)
                            .color(palette.primary.to_iced()),
                    ].spacing(Spacing::XS).align_y(Alignment::Center),
                    horizontal_space(),
                    container(
                        text(if self.bluetooth_powered {
                            lang.tr_en("Adapter On", "Adaptör Açık")
                        } else {
                            lang.tr_en("Adapter Off", "Adaptör Kapalı")
                        })
                            .size(Typography::CAPTION)
                            .color(if self.bluetooth_powered { palette.primary.to_iced() } else { palette.text_muted.to_iced() })
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(palette.surface.r, palette.surface.g, palette.surface.b, 0.7))),
                        border: Border { color: palette.border.to_iced(), width: 1.0, radius: border::Radius::from(6.0) },
                        ..Default::default()
                    }),
                    container(
                        text(format!(
                            "{} {}",
                            connected_count,
                            lang.tr_en("Connected Devices", "Bağlı Cihaz")
                        ))
                            .size(Typography::CAPTION)
                            .color(palette.primary.to_iced())
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(palette.primary.r, palette.primary.g, palette.primary.b, 0.15))),
                        border: Border { color: palette.primary.to_iced(), width: 1.0, radius: border::Radius::from(6.0) },
                        ..Default::default()
                    }),
                ]
                .align_y(Alignment::Center)
                .width(Length::Fill),
                vertical_space().height(Spacing::XS),
                row![
                    text(lang.tr_en(
                        "Provides low-latency pairing and audio streaming with hardware adapters over D-Bus org.bluez.",
                        "D-Bus org.bluez üzerinden donanım adaptörleriyle düşük gecikmeli eşleşme ve ses iletimi sağlanır.",
                    ))
                        .size(Typography::BODY_SM)
                        .color(palette.text_muted.to_iced()),
                ],
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let refresh_bt_btn = button(
            row![
                text(Icon::REFRESH).font(LUCIDE_FONT).size(12.0),
                text(lang.tr_en("Refresh", "Yenile")).size(Typography::CAPTION),
            ]
            .spacing(Spacing::XS)
            .align_y(Alignment::Center),
        )
        .padding([6, 10])
        .style(move |_, status| secondary_button_style(palette, status))
        .on_press(Message::RefreshBluetooth);

        let mut devices_col = column![
            row![
                text(lang.tr_en("Paired & Nearby Devices", "Eşleşmiş ve Yakındaki Cihazlar"))
                    .size(Typography::BODY_SM)
                    .color(palette.text_muted.to_iced()),
                horizontal_space(),
                refresh_bt_btn,
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(Spacing::SM);
        if !self.bluetooth_powered {
            devices_col = devices_col.push(
                text(lang.tr_en(
                    "Bluetooth is off. Turn on Bluetooth to view and connect to devices.",
                    "Bluetooth kapalı. Aygıtları görmek ve bağlanmak için Bluetooth'u açın.",
                ))
                .size(Typography::BODY_SM)
                .color(palette.text_muted.to_iced()),
            );
        } else if self.bluetooth_devices.is_empty() {
            devices_col = devices_col.push(
                text(lang.tr_en(
                    "No paired or nearby Bluetooth devices found.",
                    "Eşleşmiş veya yakında herhangi bir Bluetooth aygıtı bulunamadı.",
                ))
                .size(Typography::BODY_SM)
                .color(palette.text_muted.to_iced()),
            );
        } else {
            for dev in &self.bluetooth_devices {
                let is_conn = dev.is_connected;
                let path = dev.path.clone();

                let action_btn = button(
                    text(if is_conn {
                        lang.tr_en("Disconnect", "Bağlantıyı Kes")
                    } else {
                        lang.tr_en("Connect", "Bağlan")
                    })
                    .size(Typography::BODY_SM)
                    .color(if is_conn {
                        palette.danger.to_iced()
                    } else {
                        palette.on_primary().to_iced()
                    }),
                )
                .padding([Spacing::XS, Spacing::MD])
                .style(move |_, status| {
                    if is_conn {
                        secondary_button_style(palette, status)
                    } else {
                        primary_button_style(palette, status)
                    }
                })
                .on_press(Message::ToggleBluetoothDevice(path, is_conn));

                let card = container(
                    row![
                        column![
                            text(dev.name.clone())
                                .size(Typography::BODY)
                                .color(palette.text_primary.to_iced()),
                            text(dev.address.clone())
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                        ]
                        .spacing(2)
                        .width(Length::Fill),
                        action_btn,
                    ]
                    .align_y(Alignment::Center),
                )
                .padding(Spacing::MD)
                .width(Length::Fill)
                .style(move |_| card_style(palette));

                devices_col = devices_col.push(card);
            }
        }

        let bento_power = Self::bento_card(
            Icon::BLUETOOTH,
            lang.tr_en("Bluetooth Power", "Bluetooth Gücü"),
            Some(lang.tr_en("BlueZ Adapter", "BlueZ Adaptör")),
            column![Self::setting_item(
                lang.tr_en("Wireless Adapter Power", "Kablosuz Adaptör Gücü"),
                lang.tr_en(
                    "Enable Bluetooth radio or turn off to conserve battery",
                    "Kablosuz Bluetooth radyosunu etkinleştirin veya pil tasarrufu için kapatın",
                ),
                power_cb,
                palette,
            ),]
            .spacing(Spacing::SM),
            palette,
        );

        let bento_devices = Self::bento_card(
            Icon::BLUETOOTH,
            lang.tr_en("Devices & Peripherals", "Aygıtlar ve Çevre Birimleri"),
            Some(lang.tr_en("Saved List", "Kayıtlı Liste")),
            devices_col,
            palette,
        );

        let scan_wifi_btn = button(
            row![
                text(Icon::REFRESH).font(LUCIDE_FONT).size(12.0),
                text(if self.wifi_scanning {
                    lang.tr_en("Scanning...", "Taranıyor...")
                } else {
                    lang.tr_en("Scan Wi-Fi", "Ağları Tara")
                })
                .size(Typography::CAPTION),
            ]
            .spacing(Spacing::XS)
            .align_y(Alignment::Center),
        )
        .padding([6, 12])
        .style(move |_, status| secondary_button_style(palette, status))
        .on_press(Message::ScanWifi);

        let wifi_connect_ctrl = row![
            text_input(
                lang.tr_en("Wi-Fi SSID", "Wi-Fi Adı (SSID)"),
                &self.selected_wifi_ssid
            )
            .on_input(Message::SelectWifiSsid)
            .padding([6, 10])
            .width(Length::Fixed(180.0))
            .style(move |_, status| {
                corten_theme::iced_styles::corten_text_input_style(palette, status)
            }),
            text_input(
                lang.tr_en("Password (optional)", "Parola (isteğe bağlı)"),
                &self.wifi_password
            )
            .secure(true)
            .on_input(Message::WifiPasswordChanged)
            .padding([6, 10])
            .width(Length::Fixed(180.0))
            .style(move |_, status| {
                corten_theme::iced_styles::corten_text_input_style(palette, status)
            }),
            button(text(lang.tr_en("Connect", "Bağlan")).size(Typography::CAPTION))
                .padding([6, 14])
                .style(move |_, status| primary_button_style(palette, status))
                .on_press(Message::ConnectWifi),
        ]
        .spacing(Spacing::XS)
        .align_y(Alignment::Center);

        let mut wifi_col = column![
            row![
                text(lang.tr_en(
                    "Scan and connect to nearby wireless access points",
                    "Yakındaki kablosuz erişim noktalarını tarayın ve bağlanın",
                ))
                .size(Typography::CAPTION)
                .color(palette.text_muted.to_iced())
                .width(Length::Fill),
                scan_wifi_btn,
            ]
            .align_y(Alignment::Center),
            wifi_connect_ctrl,
        ]
        .spacing(Spacing::SM);

        if self.wifi_networks.is_empty() {
            wifi_col = wifi_col.push(
                text(lang.tr_en(
                    "Press 'Scan Wi-Fi' to list available wireless networks.",
                    "Mevcut kablosuz ağları listelemek için 'Ağları Tara' düğmesine basın.",
                ))
                .size(Typography::CAPTION)
                .color(palette.text_muted.to_iced()),
            );
        } else {
            for net in self.wifi_networks.iter().take(6) {
                let is_sel = self.selected_wifi_ssid == net.ssid;
                let ssid = net.ssid.clone();
                let signal = net.signal;
                let secured = net.secured;
                wifi_col = wifi_col.push(
                    button(
                        row![
                            text(Icon::WIFI)
                                .font(LUCIDE_FONT)
                                .size(13.0)
                                .color(if is_sel {
                                    palette.primary.to_iced()
                                } else {
                                    palette.text_muted.to_iced()
                                }),
                            text(ssid.clone())
                                .size(Typography::BODY_SM)
                                .color(palette.text_primary.to_iced())
                                .width(Length::Fill),
                            if secured {
                                text(Icon::LOCK)
                                    .font(LUCIDE_FONT)
                                    .size(12.0)
                                    .color(palette.text_muted.to_iced())
                            } else {
                                text("").size(12.0)
                            },
                            text(format!("{signal}%"))
                                .size(Typography::CAPTION)
                                .color(palette.primary.to_iced()),
                        ]
                        .spacing(Spacing::XS)
                        .align_y(Alignment::Center),
                    )
                    .padding([6, 10])
                    .width(Length::Fill)
                    .style(move |_, status| {
                        if is_sel {
                            primary_button_style(palette, status)
                        } else {
                            secondary_button_style(palette, status)
                        }
                    })
                    .on_press(Message::SelectWifiSsid(ssid)),
                );
            }
        }

        let bento_wifi = Self::bento_card(
            Icon::WIFI,
            lang.tr_en("Wi-Fi Networks", "Wi-Fi Ağları"),
            Some("NetworkManager"),
            wifi_col,
            palette,
        );

        let qr_payload = corten_services::network::generate_wifi_qr_payload(
            &self.hotspot_ssid,
            &self.hotspot_password,
        );
        let hotspot_active = self.hotspot_active;
        let hotspot_ctrl = row![
            text_input("SSID", &self.hotspot_ssid)
                .on_input(Message::HotspotSsidChanged)
                .padding([6, 10])
                .width(Length::Fixed(130.0))
                .style(
                    move |_, status| corten_theme::iced_styles::corten_text_input_style(
                        palette, status
                    )
                ),
            text_input(lang.tr_en("Password", "Parola"), &self.hotspot_password)
                .secure(true)
                .on_input(Message::HotspotPasswordChanged)
                .padding([6, 10])
                .width(Length::Fixed(120.0))
                .style(
                    move |_, status| corten_theme::iced_styles::corten_text_input_style(
                        palette, status
                    )
                ),
            button(
                text(if hotspot_active {
                    lang.tr_en("Stop Hotspot", "Hotspot Kapat")
                } else {
                    lang.tr_en("Start Hotspot", "Hotspot Başlat")
                })
                .size(Typography::CAPTION),
            )
            .padding([6, 12])
            .style(move |_, status| {
                if hotspot_active {
                    secondary_button_style(palette, status)
                } else {
                    primary_button_style(palette, status)
                }
            })
            .on_press(Message::ToggleWifiHotspot),
        ]
        .spacing(Spacing::XS)
        .align_y(Alignment::Center);

        let credentials_box = container(
            row![
                column![
                    text(lang.tr_en("Wi-Fi Share Credentials", "Wi-Fi Paylaşım Bilgileri"))
                        .size(Typography::BODY_SM)
                        .color(palette.text_primary.to_iced()),
                    text(format!("SSID: {}  |  {}", self.hotspot_ssid, qr_payload))
                        .size(Typography::CAPTION)
                        .color(palette.text_muted.to_iced()),
                ]
                .spacing(2)
                .width(Length::Fill),
                button(
                    row![
                        text(Icon::COPY).font(LUCIDE_FONT).size(12.0),
                        text(lang.tr_en("Copy", "Kopyala")).size(Typography::CAPTION),
                    ]
                    .spacing(Spacing::XS)
                    .align_y(Alignment::Center),
                )
                .padding([6, 10])
                .style(move |_, status| secondary_button_style(palette, status))
                .on_press(Message::CopyHotspotCredentials),
            ]
            .spacing(Spacing::SM)
            .align_y(Alignment::Center),
        )
        .padding(Spacing::SM)
        .width(Length::Fill)
        .style(move |_| card_style(palette));

        let mut vpn_col = column![
            Self::setting_item(
                lang.tr_en(
                    "Wi-Fi Hotspot & Credentials",
                    "Wi-Fi Erişim Noktası (Hotspot) & Paylaşım",
                ),
                lang.tr_en(
                    "Share your wireless connection (password must be at least 8 characters)",
                    "Kablosuz internetinizi paylaşın (parola en az 8 karakter olmalıdır)",
                ),
                hotspot_ctrl,
                palette,
            ),
            credentials_box,
        ]
        .spacing(Spacing::SM);

        for vpn in &self.vpn_profiles {
            let v_name = vpn.name.clone();
            let v_active = vpn.is_active;
            vpn_col = vpn_col.push(
                row![
                    column![
                        text(format!("VPN: {} ({})", vpn.name, vpn.kind))
                            .size(Typography::BODY)
                            .color(palette.text_primary.to_iced()),
                        text(if v_active {
                            lang.tr_en("Connected (Active Tunnel)", "Bağlı (Aktif Tünel)")
                        } else {
                            lang.tr_en("Disconnected", "Bağlı Değil")
                        })
                        .size(Typography::CAPTION)
                        .color(palette.text_muted.to_iced()),
                    ]
                    .width(Length::Fill),
                    Self::pill_switch(
                        v_active,
                        Message::ToggleVpnProfile(v_name, v_active),
                        palette
                    ),
                ]
                .align_y(Alignment::Center),
            );
        }

        let bento_vpn_hotspot = Self::bento_card(
            Icon::GLOBE,
            "VPN (WireGuard / OpenVPN) & Wi-Fi Hotspot",
            Some("NetworkManager"),
            vpn_col,
            palette,
        );

        column![
            heading,
            vertical_space().height(Spacing::SM),
            hero,
            vertical_space().height(Spacing::SM),
            bento_wifi,
            vertical_space().height(Spacing::SM),
            bento_power,
            vertical_space().height(Spacing::SM),
            bento_devices,
            vertical_space().height(Spacing::SM),
            bento_vpn_hotspot,
        ]
        .spacing(Spacing::SM)
        .into()
    }

    fn view_power(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en("Power & Battery", "Güç ve Pil"))
                .size(Typography::TITLE)
                .font(NOTO_SANS_BOLD)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Configure energy profiles, UPower CPU scaling, and screen sleep timeout",
                "Enerji profillerini, UPower işlemci hızını ve ekran uyku zaman aşımını yapılandırın",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        // ==================== 1. HERO POWER CONSOLE ====================
        let profile_label = match self.power.power_profile.as_str() {
            "power-saver" => lang.tr_en(
                "Power Saver Mode (Low Thermals & Battery)",
                "Güç Tasarrufu Modu (Düşük Isı & Pil)",
            ),
            "performance" => lang.tr_en(
                "High Performance (Maximum Clock Speed)",
                "Yüksek Performans (Maksimum Saat Hızı)",
            ),
            _ => lang.tr_en(
                "Balanced Profile (Dynamic Frequency)",
                "Dengeli Profil (Otomatik Frekans)",
            ),
        };

        let upower_badge_label = match self.upower_status {
            None => lang
                .tr_en("Checking UPower...", "UPower Kontrol Ediliyor...")
                .to_string(),
            Some((Some((pct, charging)), _)) => {
                if charging {
                    format!("{pct}% · {}", lang.tr_en("Charging", "Şarj Oluyor"))
                } else {
                    format!("{pct}% · {}", lang.tr_en("On Battery", "Pilde"))
                }
            }
            Some((None, true)) => lang
                .tr_en("AC / UPower Ready", "AC / UPower Hazır")
                .to_string(),
            Some((None, false)) => lang
                .tr_en("UPower Unavailable", "UPower Kullanılamıyor")
                .to_string(),
        };

        let hero_canvas = Self::hero_stage(
            column![
                row![
                    text(lang.tr_en(
                        "UPower & Linux Power Management Console",
                        "UPower & Linux Güç Yönetimi Konsolu",
                    ))
                        .size(11.0)
                        .font(NOTO_SANS_MEDIUM)
                        .color(palette.text_muted.to_iced()),
                    horizontal_space(),
                    container(text(upower_badge_label).size(10.0).color(palette.primary.to_iced()))
                        .padding([2, 8])
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(iced::Color::from_rgba(palette.primary.r, palette.primary.g, palette.primary.b, 0.14))),
                            border: Border {
                                color: iced::Color::from_rgba(palette.primary.r, palette.primary.g, palette.primary.b, 0.35),
                                width: 1.0,
                                radius: border::Radius::from(6.0),
                            },
                            ..Default::default()
                        }),
                ]
                .width(Length::Fill)
                .align_y(Alignment::Center),
                vertical_space().height(6),
                row![
                    container(text(Icon::BATTERY).font(LUCIDE_FONT).size(26.0).color(palette.primary.to_iced()))
                        .padding(8)
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(iced::Color::from_rgba(palette.primary.r, palette.primary.g, palette.primary.b, 0.16))),
                            border: Border { radius: border::Radius::from(10.0), ..Default::default() },
                            ..Default::default()
                        }),
                    column![
                        text(profile_label)
                            .size(Typography::TITLE_SM)
                            .font(NOTO_SANS_BOLD)
                            .color(palette.text_primary.to_iced()),
                        text(lang.tr_en(
                            "Linux kernel power profile syncs in real time with D-Bus",
                            "Linux çekirdeği enerji profili D-Bus servisi ile gerçek zamanlı eşitlenir",
                        ))
                            .size(11.0)
                            .color(palette.text_muted.to_iced()),
                    ]
                    .spacing(2),
                    horizontal_space(),
                    container(text(if self.power.screen_sleep_mins == 0 {
                        format!(
                            "{}: {}",
                            lang.tr_en("Sleep", "Uyku"),
                            lang.tr_en("Never", "Asla")
                        )
                    } else {
                        format!(
                            "{}: {} {}",
                            lang.tr_en("Sleep", "Uyku"),
                            self.power.screen_sleep_mins,
                            lang.tr_en("min", "dk")
                        )
                    }).size(11.0).color(palette.primary.to_iced()))
                        .padding([4, 10])
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(iced::Color::from_rgba(palette.primary.r, palette.primary.g, palette.primary.b, 0.16))),
                            border: Border {
                                color: palette.primary.to_iced(),
                                width: 1.0,
                                radius: border::Radius::from(Radius::SM),
                            },
                            ..Default::default()
                        }),
                ]
                .width(Length::Fill)
                .align_y(Alignment::Center),
            ]
            .width(Length::Fill),
            palette,
        );

        // ==================== BENTO CARDS ====================
        let profile_control = row![
            Self::segment_button(
                lang.tr_en("Power Saver", "Güç Tasarrufu"),
                self.power.power_profile == "power-saver",
                Message::SetPowerProfile("power-saver".into()),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Balanced", "Dengeli"),
                self.power.power_profile == "balanced",
                Message::SetPowerProfile("balanced".into()),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Performance", "Performans"),
                self.power.power_profile == "performance",
                Message::SetPowerProfile("performance".into()),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let sleep_control = row![
            Self::segment_button(
                lang.tr_en("5 min", "5 dk"),
                self.power.screen_sleep_mins == 5,
                Message::SetScreenSleep(5),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("15 min", "15 dk"),
                self.power.screen_sleep_mins == 15,
                Message::SetScreenSleep(15),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("30 min", "30 dk"),
                self.power.screen_sleep_mins == 30,
                Message::SetScreenSleep(30),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Never", "Hiçbir zaman"),
                self.power.screen_sleep_mins == 0,
                Message::SetScreenSleep(0),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let profile_bento = Self::bento_card(
            Icon::BATTERY,
            lang.tr_en(
                "UPower Energy & Thermal Profile",
                "UPower Enerji ve Isıl Profil",
            ),
            Some(lang.tr_en("Hardware", "Donanım")),
            column![
                Self::setting_item(
                    lang.tr_en("System Power Profile", "Sistem Enerji Profili"),
                    lang.tr_en(
                        "Manage CPU governor frequency and thermal limits for battery life or peak performance",
                        "Pil ömrü veya maksimum performans için çekirdek işlemci hızını ve ısıl sınırları yönetin",
                    ),
                    profile_control,
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
            palette,
        );

        let suspend_control = row![
            Self::segment_button(
                lang.tr_en("15 min", "15 dk"),
                self.power.suspend_mins == 15,
                Message::SetSuspendMins(15),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("30 min", "30 dk"),
                self.power.suspend_mins == 30,
                Message::SetSuspendMins(30),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("60 min", "60 dk"),
                self.power.suspend_mins == 60,
                Message::SetSuspendMins(60),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Never", "Asla"),
                self.power.suspend_mins == 0,
                Message::SetSuspendMins(0),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let sleep_bento = Self::bento_card(
            Icon::CLOCK,
            lang.tr_en(
                "Display Sleep & Idle Timeout",
                "Ekran Uyku & Boşta Kalma Zaman Aşımı",
            ),
            Some(lang.tr_en("Power Saving", "Güç Tasarrufu")),
            column![
                Self::setting_item(
                    lang.tr_en("Turn Off Screen After", "Ekranı Kapatma Süresi"),
                    lang.tr_en(
                        "Automatically power off the display when no keyboard or mouse input is detected",
                        "Klavye veya fare etkinliği algılanmadığında ekranı otomatik olarak kapatın",
                    ),
                    sleep_control,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Auto Suspend After", "Otomatik Uyku Süresi"),
                    lang.tr_en(
                        "Put the system to sleep after prolonged inactivity",
                        "Uzun süreli hareketsizlikte sistemi otomatik uyku moduna al",
                    ),
                    suspend_control,
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
            palette,
        );

        let auto_ac_battery_sw = Self::pill_switch(
            self.power.auto_power_ac_battery,
            Message::ToggleAutoPowerAcBattery(!self.power.auto_power_ac_battery),
            palette,
        );
        let ac_profile_ctrl = row![
            Self::segment_button(
                lang.tr_en("Performance", "Performans"),
                self.power.ac_power_profile == "performance",
                Message::SetAcPowerProfile("performance".into()),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Balanced", "Dengeli"),
                self.power.ac_power_profile == "balanced",
                Message::SetAcPowerProfile("balanced".into()),
                palette,
            ),
        ]
        .spacing(Spacing::XS);
        let bat_profile_ctrl = row![
            Self::segment_button(
                lang.tr_en("Balanced", "Dengeli"),
                self.power.battery_power_profile == "balanced",
                Message::SetBatteryPowerProfile("balanced".into()),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Power Saver", "Güç Tasarrufu"),
                self.power.battery_power_profile == "power-saver",
                Message::SetBatteryPowerProfile("power-saver".into()),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let ac_battery_bento = Self::bento_card(
            Icon::ZAP,
            lang.tr_en(
                "Context-Aware AC / Battery Automation",
                "Bağlama Duyarlı Şarj / Pil Otomasyonu",
            ),
            Some(lang.tr_en("Smart Power", "Akıllı Güç")),
            column![
                Self::setting_item(
                    lang.tr_en("Auto-Switch on Plug / Unplug", "Şarjda/Pilde Otomatik Geçiş"),
                    lang.tr_en(
                        "Automatically switch energy profile when switching between AC power and battery",
                        "Adaptör takılıp çıkarıldığında enerji profilini otomatik değiştirin",
                    ),
                    auto_ac_battery_sw,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Profile on AC Power", "Şarjdayken Profil"),
                    lang.tr_en(
                        "Energy profile activated when plugged into wall power",
                        "Prize takılıyken kullanılacak enerji profili",
                    ),
                    ac_profile_ctrl,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Profile on Battery", "Pildeyken Profil"),
                    lang.tr_en(
                        "Energy profile activated when running on battery",
                        "Pil gücüne geçildiğinde kullanılacak enerji profili",
                    ),
                    bat_profile_ctrl,
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
            palette,
        );

        column![
            heading,
            hero_canvas,
            profile_bento,
            ac_battery_bento,
            sleep_bento,
        ]
        .spacing(Spacing::MD)
        .into()
    }

    fn view_notifications(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en("Notification Service", "Bildirim Servisi"))
                .size(Typography::TITLE)
                .font(NOTO_SANS_BOLD)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Configure notification timeouts, dismissal rules, and notification daemon behavior",
                "Bildirim sürelerini, kapatma kurallarını ve masaüstü bildirim sunucusu davranışını yapılandırın",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        let timeout_secs = self.notify.default_timeout_ms / 1000;

        // Notification Hero Stage: Live notification card simulation
        let hero = Self::hero_stage(
            column![
                row![
                    row![
                        text(Icon::BELL)
                            .font(LUCIDE_FONT)
                            .size(16)
                            .color(palette.primary.to_iced()),
                        text(lang.tr_en(
                            "NOTIFICATION CARD · PREVIEW",
                            "BİLDİRİM KARTI · ÖNİZLEME",
                        ))
                            .size(Typography::CAPTION)
                            .font(NOTO_SANS_BOLD)
                            .color(palette.primary.to_iced()),
                    ]
                    .spacing(Spacing::XS)
                    .align_y(Alignment::Center),
                    horizontal_space(),
                    container(
                        text(if lang == Language::Tr {
                            format!("{} Saniye Sonra Otomatik Kapanır", timeout_secs)
                        } else {
                            format!("Auto-dismisses after {} Seconds", timeout_secs)
                        })
                            .size(Typography::CAPTION)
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
                        border: Border {
                            color: palette.primary.to_iced(),
                            width: 1.0,
                            radius: border::Radius::from(6.0)
                        },
                        ..Default::default()
                    }),
                ]
                .align_y(Alignment::Center)
                .width(Length::Fill),
                vertical_space().height(Spacing::XS),
                // Simulated notification card
                container(
                    column![
                        row![
                            text(Icon::TERMINAL)
                                .font(LUCIDE_FONT)
                                .size(14)
                                .color(palette.primary.to_iced()),
                            text(lang.tr_en("Corten System", "Corten Sistem"))
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                            text("•")
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                            text(lang.tr_en("Now", "Şimdi"))
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                            horizontal_space(),
                            text(Icon::X)
                                .font(LUCIDE_FONT)
                                .size(12)
                                .color(palette.text_muted.to_iced()),
                        ]
                        .spacing(Spacing::XS)
                        .align_y(Alignment::Center)
                        .width(Length::Fill),
                        text(lang.tr_en("Settings Updated", "Ayarlar Güncellendi"))
                            .size(Typography::BODY)
                            .font(NOTO_SANS_SEMIBOLD)
                            .color(palette.text_primary.to_iced()),
                        text(lang.tr_en(
                            "Notification display and tiling rules have been synchronized successfully.",
                            "Bildirim görüntüleme ve döşeme kuralları başarıyla senkronize edildi.",
                        ))
                        .size(Typography::BODY_SM)
                        .color(palette.text_muted.to_iced()),
                        // Progress bar simulating timeout (75%)
                        container(
                            row![
                                container(horizontal_space())
                                    .width(Length::FillPortion(75))
                                    .height(Length::Fixed(3.0))
                                    .style(move |_| container::Style {
                                        background: Some(iced::Background::Color(
                                            palette.primary.to_iced()
                                        )),
                                        border: Border {
                                            radius: border::Radius::from(2.0),
                                            ..Default::default()
                                        },
                                        ..Default::default()
                                    }),
                                container(horizontal_space())
                                    .width(Length::FillPortion(25))
                                    .height(Length::Fixed(3.0)),
                            ]
                            .width(Length::Fill),
                        )
                        .width(Length::Fill)
                        .height(Length::Fixed(3.0))
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(iced::Color::from_rgba(
                                palette.surface.r,
                                palette.surface.g,
                                palette.surface.b,
                                0.6
                            ))),
                            border: Border {
                                radius: border::Radius::from(2.0),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                    ]
                    .spacing(Spacing::XS)
                )
                .padding(Spacing::MD)
                .width(Length::Fixed(360.0))
                .style(move |_| container::Style {
                    background: Some(iced::Background::Color(iced::Color {
                        a: 0.96,
                        ..palette.surface.to_iced()
                    })),
                    border: Border {
                        color: iced::Color::from_rgba(
                            palette.primary.r,
                            palette.primary.g,
                            palette.primary.b,
                            0.4
                        ),
                        width: 1.0,
                        radius: border::Radius::from(Radius::MD),
                    },
                    shadow: Shadow {
                        color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.4),
                        offset: iced::Vector::new(0.0, 4.0),
                        blur_radius: 12.0,
                    },
                    ..Default::default()
                }),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let dnd_cb = Self::pill_switch(
            self.notify.dnd,
            Message::ToggleNotifyDnd(!self.notify.dnd),
            palette,
        );

        let timeout_control = row![
            Self::segment_button(
                lang.tr_en("3s", "3 sn"),
                self.notify.default_timeout_ms == 3000,
                Message::SetNotifyTimeout(3000),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("5s (Default)", "5 sn (Varsayılan)"),
                self.notify.default_timeout_ms == 5000,
                Message::SetNotifyTimeout(5000),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("8s", "8 sn"),
                self.notify.default_timeout_ms == 8000,
                Message::SetNotifyTimeout(8000),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let position_control = column![
            row![
                Self::segment_button(
                    lang.tr_en("Top Left", "Sol Üst"),
                    self.notify.position == NotifyPositionChoice::TopLeft,
                    Message::SetNotifyPosition(NotifyPositionChoice::TopLeft),
                    palette,
                ),
                Self::segment_button(
                    lang.tr_en("Top Right", "Sağ Üst"),
                    self.notify.position == NotifyPositionChoice::TopRight,
                    Message::SetNotifyPosition(NotifyPositionChoice::TopRight),
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
            row![
                Self::segment_button(
                    lang.tr_en("Bottom Left", "Sol Alt"),
                    self.notify.position == NotifyPositionChoice::BottomLeft,
                    Message::SetNotifyPosition(NotifyPositionChoice::BottomLeft),
                    palette,
                ),
                Self::segment_button(
                    lang.tr_en("Bottom Right", "Sağ Alt"),
                    self.notify.position == NotifyPositionChoice::BottomRight,
                    Message::SetNotifyPosition(NotifyPositionChoice::BottomRight),
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
        ]
        .spacing(Spacing::XS)
        .align_x(Alignment::End);

        let max_vis_control = row![
            Self::segment_button(
                "3",
                self.notify.max_visible == 3,
                Message::SetNotifyMaxVisible(3),
                palette,
            ),
            Self::segment_button(
                "5",
                self.notify.max_visible == 5,
                Message::SetNotifyMaxVisible(5),
                palette,
            ),
            Self::segment_button(
                "8",
                self.notify.max_visible == 8,
                Message::SetNotifyMaxVisible(8),
                palette,
            ),
        ]
        .spacing(Spacing::XS);

        let test_notify_btn = button(
            row![
                text(Icon::BELL).font(LUCIDE_FONT).size(13.0),
                text(lang.tr_en("Send Test Notification", "Test Bildirimi Gönder"))
                    .size(Typography::CAPTION),
            ]
            .spacing(Spacing::XS)
            .align_y(Alignment::Center),
        )
        .padding([6, 12])
        .style(move |_, status| primary_button_style(palette, status))
        .on_press(Message::SendTestNotification);

        let bento_timeout = Self::bento_card(
            if self.notify.dnd {
                Icon::BELL_OFF
            } else {
                Icon::BELL
            },
            lang.tr_en("Behavior & Placement", "Davranış ve Yerleşim"),
            Some(lang.tr_en("Notifications", "Bildirimler")),
            column![
                Self::setting_item(
                    lang.tr_en("Do Not Disturb (DND)", "Rahatsız Etme Modu (DND)"),
                    lang.tr_en(
                        "Silence incoming desktop popups while preserving history",
                        "Bildirim geçmişini koruyarak gelen masaüstü açılır kartlarını sustur",
                    ),
                    dnd_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Notification Auto-Dismiss", "Bildirim Kapatma Süresi"),
                    lang.tr_en(
                        "How long standard notification cards stay on screen before auto-dismissing",
                        "Standart bildirim kartlarının ekranda kalacağı ve otomatik kaybolacağı süre",
                    ),
                    timeout_control,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Screen Corner", "Ekran Köşesi"),
                    lang.tr_en(
                        "Select which corner displays incoming notifications",
                        "Gelen bildirimlerin gösterileceği ekran köşesini seçin",
                    ),
                    position_control,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Max Visible Stack", "En Fazla Görünür Kart"),
                    lang.tr_en(
                        "Maximum simultaneous notification cards stacked on screen",
                        "Aynı anda ekranda gösterilecek maksimum bildirim sayısı",
                    ),
                    max_vis_control,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Live Daemon Test", "Canlı Bildirim Testi"),
                    lang.tr_en(
                        "Send a sample toast via org.freedesktop.Notifications",
                        "org.freedesktop.Notifications üzerinden örnek bildirim gönder",
                    ),
                    test_notify_btn,
                    palette,
                ),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let mut muted_col = column![
            row![
                text_input(
                    lang.tr_en("App name (e.g. discord, slack)", "Uygulama adı (ör. discord)"),
                    &self.new_muted_app,
                )
                .on_input(Message::MutedAppInputChanged)
                .padding([6, 10])
                .width(Length::Fixed(240.0))
                .style(
                    move |_, status| corten_theme::iced_styles::corten_text_input_style(
                        palette, status
                    )
                ),
                button(
                    text(lang.tr_en("Mute App", "Uygulamayı Sustur")).size(Typography::CAPTION),
                )
                .padding([6, 12])
                .style(move |_, status| secondary_button_style(palette, status))
                .on_press(Message::AddMutedApp),
            ]
            .spacing(Spacing::XS)
            .align_y(Alignment::Center),
        ]
        .spacing(Spacing::XS);

        if self.notify.muted_apps.is_empty() {
            muted_col = muted_col.push(
                text(lang.tr_en("No muted applications.", "Susturulmuş uygulama yok."))
                    .size(Typography::CAPTION)
                    .color(palette.text_muted.to_iced()),
            );
        } else {
            for (idx, app) in self.notify.muted_apps.iter().enumerate() {
                muted_col = muted_col.push(
                    row![
                        text(app.clone())
                            .size(Typography::BODY_SM)
                            .color(palette.text_primary.to_iced())
                            .width(Length::Fill),
                        button(text(lang.tr_en("Remove", "Kaldır")).size(Typography::CAPTION),)
                            .padding([4, 10])
                            .style(move |_, status| secondary_button_style(palette, status))
                            .on_press(Message::RemoveMutedApp(idx)),
                    ]
                    .align_y(Alignment::Center),
                );
            }
        }

        let bento_muted = Self::bento_card(
            Icon::BELL_OFF,
            lang.tr_en("Muted Applications", "Susturulan Uygulamalar"),
            None,
            muted_col,
            palette,
        );

        column![
            heading,
            vertical_space().height(Spacing::SM),
            hero,
            vertical_space().height(Spacing::SM),
            bento_timeout,
            vertical_space().height(Spacing::SM),
            bento_muted,
        ]
        .spacing(Spacing::SM)
        .into()
    }

    fn view_compositor(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en(
                "Window Management & Tiling",
                "Pencere Yöneticisi ve Döşeme",
            ))
            .size(Typography::TITLE)
            .font(NOTO_SANS_BOLD)
            .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Configure Wayland Master-Stack dynamic tiling, window gaps, and workspace rules",
                "Wayland Master-Stack dinamik döşeme algoritmasını, pencere boşluklarını ve çalışma alanı davranışını yapılandırın",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        // Compositor Stage: Interactive wireframe of current layout
        let current_layout_name = match self.compositor.layout_mode {
            corten_config::LayoutMode::Floating => {
                lang.tr_en("Free Floating · Floating", "Serbest Yüzen · Floating")
            }
            corten_config::LayoutMode::MasterStack => {
                lang.tr_en("Master-Stack · Tiling", "Ana-Yığın · Master-Stack")
            }
            corten_config::LayoutMode::Dwindle => {
                lang.tr_en("Golden Spiral · Dwindle", "Altın Oran Sarmal · Dwindle")
            }
            corten_config::LayoutMode::Bsp => lang.tr_en("Binary Tree · BSP", "İkili Ağaç · BSP"),
            corten_config::LayoutMode::Scrollable => lang.tr_en(
                "Horizontal Strip · Scrollable",
                "Yatay Şerit · Scrollable (Niri)",
            ),
            corten_config::LayoutMode::Monocle => {
                lang.tr_en("Single Focus · Monocle", "Tek Odak · Monocle")
            }
        };

        let gap_px = self.compositor.gap;
        let mini_win = |title: &'static str,
                        is_active: bool,
                        width_pct: f32,
                        height_pct: f32|
         -> Element<'_, Message> {
            let border_color = if is_active {
                palette.primary.to_iced()
            } else {
                palette.border.to_iced()
            };
            let bg_color = if is_active {
                iced::Color::from_rgba(
                    palette.primary.r,
                    palette.primary.g,
                    palette.primary.b,
                    0.15,
                )
            } else {
                iced::Color::from_rgba(
                    palette.surface.r,
                    palette.surface.g,
                    palette.surface.b,
                    0.40,
                )
            };

            let titlebar = row![
                text(title).size(Typography::CAPTION).color(if is_active {
                    palette.primary.to_iced()
                } else {
                    palette.text_muted.to_iced()
                }),
                horizontal_space(),
                row![
                    container(horizontal_space())
                        .width(Length::Fixed(5.0))
                        .height(Length::Fixed(5.0))
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(iced::Color::from_rgba(
                                0.9, 0.3, 0.3, 0.8
                            ))),
                            border: Border {
                                radius: border::Radius::from(2.5),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                    container(horizontal_space())
                        .width(Length::Fixed(5.0))
                        .height(Length::Fixed(5.0))
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(iced::Color::from_rgba(
                                0.9, 0.7, 0.2, 0.8
                            ))),
                            border: Border {
                                radius: border::Radius::from(2.5),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                ]
                .spacing(3.0)
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill);

            container(
                column![
                    titlebar,
                    vertical_space(),
                    text(if is_active {
                        lang.tr_en("Focused", "Odaklı")
                    } else {
                        lang.tr_en("Background", "Arka Plan")
                    })
                    .size(Typography::CAPTION)
                    .color(if is_active {
                        palette.primary.to_iced()
                    } else {
                        palette.text_muted.to_iced()
                    }),
                ]
                .padding(6.0)
                .width(Length::Fill)
                .height(Length::Fill),
            )
            .width(Length::FillPortion((width_pct * 100.0) as u16))
            .height(Length::FillPortion((height_pct * 100.0) as u16))
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(bg_color)),
                border: Border {
                    color: border_color,
                    width: if is_active { 1.5 } else { 1.0 },
                    radius: border::Radius::from(Radius::SM),
                },
                ..Default::default()
            })
            .into()
        };

        let layout_wireframe: Element<'_, Message> = match self.compositor.layout_mode {
            corten_config::LayoutMode::MasterStack => row![
                mini_win("Master: IDE", true, 0.60, 1.0),
                column![
                    mini_win("Stack 1: Terminal", false, 1.0, 0.50),
                    mini_win(
                        lang.tr_en("Stack 2: Browser", "Stack 2: Tarayıcı"),
                        false,
                        1.0,
                        0.50
                    ),
                ]
                .spacing(gap_px.max(4) as f32)
                .width(Length::FillPortion(40))
                .height(Length::Fill)
            ]
            .spacing(gap_px.max(4) as f32)
            .width(Length::Fill)
            .height(Length::Fixed(120.0))
            .into(),
            corten_config::LayoutMode::Floating => row![
                mini_win(lang.tr_en("Window A", "Pencere A"), false, 0.35, 0.8),
                mini_win(
                    lang.tr_en("Window B (Foreground)", "Pencere B (Ön Plan)"),
                    true,
                    0.40,
                    1.0
                ),
                mini_win(lang.tr_en("Window C", "Pencere C"), false, 0.35, 0.7),
            ]
            .spacing(12.0)
            .width(Length::Fill)
            .height(Length::Fixed(120.0))
            .into(),
            corten_config::LayoutMode::Dwindle | corten_config::LayoutMode::Bsp => row![
                mini_win(
                    lang.tr_en("Root Left (Master)", "Kök Sol (Master)"),
                    true,
                    0.50,
                    1.0
                ),
                column![
                    mini_win(lang.tr_en("Top Split", "Bölüm Üst"), false, 1.0, 0.55),
                    row![
                        mini_win(lang.tr_en("Bottom Left", "Bölüm Sol"), false, 0.50, 1.0),
                        mini_win(lang.tr_en("Bottom Right", "Bölüm Sağ"), false, 0.50, 1.0),
                    ]
                    .spacing(gap_px.max(4) as f32)
                    .height(Length::FillPortion(45))
                ]
                .spacing(gap_px.max(4) as f32)
                .width(Length::FillPortion(50))
                .height(Length::Fill)
            ]
            .spacing(gap_px.max(4) as f32)
            .width(Length::Fill)
            .height(Length::Fixed(120.0))
            .into(),
            corten_config::LayoutMode::Scrollable => row![
                mini_win(lang.tr_en("Col 1: IDE", "Sütun 1: IDE"), true, 0.45, 1.0),
                mini_win(
                    lang.tr_en("Col 2: Terminal", "Sütun 2: Terminal"),
                    false,
                    0.35,
                    1.0
                ),
                mini_win(lang.tr_en("Col 3 →", "Sütun 3 →"), false, 0.20, 1.0),
            ]
            .spacing(gap_px.max(4) as f32)
            .width(Length::Fill)
            .height(Length::Fixed(120.0))
            .into(),
            corten_config::LayoutMode::Monocle => column![mini_win(
                lang.tr_en(
                    "Monocle Mode (Full Focus: 1/4 Windows)",
                    "Monocle Modu (Tam Odak: 1/4 Pencere)",
                ),
                true,
                1.0,
                1.0
            ),]
            .width(Length::Fill)
            .height(Length::Fixed(120.0))
            .into(),
        };

        let hero = Self::hero_stage(
            column![
                row![
                    row![
                        text(Icon::APP_WINDOW).font(LUCIDE_FONT).size(16).color(palette.primary.to_iced()),
                        text(lang.tr_en(
                            "TILING LAYOUT · PREVIEW",
                            "DÖŞEME DÜZENİ · ÖNİZLEME",
                        ))
                            .size(Typography::CAPTION)
                            .font(NOTO_SANS_BOLD)
                            .color(palette.primary.to_iced()),
                    ].spacing(Spacing::XS).align_y(Alignment::Center),
                    horizontal_space(),
                    container(
                        text(format!(
                            "{}: {}px",
                            lang.tr_en("Outer Gap", "Kenar Boşluğu"),
                            gap_px
                        ))
                            .size(Typography::CAPTION)
                            .color(palette.text_primary.to_iced())
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(palette.surface.r, palette.surface.g, palette.surface.b, 0.7))),
                        border: Border { color: palette.border.to_iced(), width: 1.0, radius: border::Radius::from(6.0) },
                        ..Default::default()
                    }),
                    container(
                        text(current_layout_name)
                            .size(Typography::CAPTION)
                            .color(palette.primary.to_iced())
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(palette.primary.r, palette.primary.g, palette.primary.b, 0.15))),
                        border: Border { color: palette.primary.to_iced(), width: 1.0, radius: border::Radius::from(6.0) },
                        ..Default::default()
                    }),
                ]
                .align_y(Alignment::Center)
                .width(Length::Fill),
                vertical_space().height(Spacing::XS),
                layout_wireframe,
                vertical_space().height(Spacing::XS),
                row![
                    text(if lang == Language::Tr {
                        format!(
                            "İpucu: {} ile çalışma anında döşeme algoritmaları arasında anlık geçiş yapabilirsiniz",
                            self.compositor.keybindings.cycle_layout
                        )
                    } else {
                        format!(
                            "Tip: Press {} to switch between tiling layouts on the fly",
                            self.compositor.keybindings.cycle_layout
                        )
                    })
                        .size(Typography::CAPTION)
                        .color(palette.text_muted.to_iced()),
                ]
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let layout_control = column![
            row![
                Self::segment_button(
                    lang.tr_en("Floating", "Serbest"),
                    self.compositor.layout_mode == corten_config::LayoutMode::Floating,
                    Message::SetCompositorLayoutMode(corten_config::LayoutMode::Floating),
                    palette,
                ),
                Self::segment_button(
                    lang.tr_en("Master-Stack", "Ana-Yığın"),
                    self.compositor.layout_mode == corten_config::LayoutMode::MasterStack,
                    Message::SetCompositorLayoutMode(corten_config::LayoutMode::MasterStack),
                    palette,
                ),
                Self::segment_button(
                    lang.tr_en("Dwindle", "Sarmal"),
                    self.compositor.layout_mode == corten_config::LayoutMode::Dwindle,
                    Message::SetCompositorLayoutMode(corten_config::LayoutMode::Dwindle),
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
            row![
                Self::segment_button(
                    lang.tr_en("BSP Tree", "İkili Ağaç"),
                    self.compositor.layout_mode == corten_config::LayoutMode::Bsp,
                    Message::SetCompositorLayoutMode(corten_config::LayoutMode::Bsp),
                    palette,
                ),
                Self::segment_button(
                    lang.tr_en("Scrollable", "Yatay Şerit"),
                    self.compositor.layout_mode == corten_config::LayoutMode::Scrollable,
                    Message::SetCompositorLayoutMode(corten_config::LayoutMode::Scrollable),
                    palette,
                ),
                Self::segment_button(
                    lang.tr_en("Monocle", "Tek Odak"),
                    self.compositor.layout_mode == corten_config::LayoutMode::Monocle,
                    Message::SetCompositorLayoutMode(corten_config::LayoutMode::Monocle),
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
        ]
        .spacing(Spacing::XS);

        let gap_control = column![
            row![
                slider(
                    0..=32,
                    self.compositor.gap.clamp(0, 32),
                    Message::SetCompositorGap
                )
                .width(Length::Fixed(180.0))
                .style(corten_theme::iced_styles::capsule_slider_style(palette)),
                container(
                    text(format!("{}px", self.compositor.gap))
                        .size(Typography::BODY_SM)
                        .color(palette.text_primary.to_iced()),
                )
                .padding([2, 8])
                .style(move |_| container::Style {
                    background: Some(iced::Background::Color(
                        palette.surface_container_high().to_iced()
                    )),
                    border: Border {
                        radius: border::Radius::from(4.0),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            ]
            .spacing(Spacing::SM)
            .align_y(Alignment::Center),
            row![
                Self::segment_button(
                    "0px",
                    self.compositor.gap == 0,
                    Message::SetCompositorGap(0),
                    palette,
                ),
                Self::segment_button(
                    "6px",
                    self.compositor.gap == 6,
                    Message::SetCompositorGap(6),
                    palette,
                ),
                Self::segment_button(
                    "12px",
                    self.compositor.gap == 12,
                    Message::SetCompositorGap(12),
                    palette,
                ),
                Self::segment_button(
                    "20px",
                    self.compositor.gap == 20,
                    Message::SetCompositorGap(20),
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
        ]
        .spacing(Spacing::XS)
        .align_x(Alignment::End);

        let bento_layout = Self::bento_card(
            Icon::APP_WINDOW,
            lang.tr_en("Default Tiling Layout", "Varsayılan Döşeme Düzeni"),
            Some(lang.tr_en("Layout Engine", "Yerleşim Algoritması")),
            column![
                column![
                    text(lang.tr_en("Algorithm Selection", "Algoritma Seçimi"))
                        .size(Typography::BODY)
                        .font(NOTO_SANS_BOLD)
                        .color(palette.text_primary.to_iced()),
                    text(lang.tr_en(
                        "Automatic placement layout for newly opened windows",
                        "Açılan yeni pencerelerin ekrana otomatik dağıtım düzeni",
                    ))
                    .size(Typography::CAPTION)
                    .color(palette.text_muted.to_iced()),
                ]
                .spacing(2),
                layout_control,
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let bento_gap = Self::bento_card(
            Icon::GAUGE,
            lang.tr_en("Window Gaps", "Pencere Boşlukları (Gaps)"),
            Some(lang.tr_en("Edges & Spacing", "Kenar & Ayrım")),
            column![Self::setting_item(
                lang.tr_en("Inner & Outer Gap", "İç ve Dış Kenar Boşluğu"),
                lang.tr_en(
                    "Spacing between windows and screen edges",
                    "Pencereler ve ekran sınırları arasındaki mesafe",
                ),
                gap_control,
                palette,
            ),]
            .spacing(Spacing::SM),
            palette,
        );

        let rule_creator = row![
            text_input(
                lang.tr_en(
                    "App ID (e.g. firefox, mpv)",
                    "Uygulama Kimliği (örn: firefox, mpv)",
                ),
                &self.new_rule_app_id
            )
            .on_input(Message::RuleAppIdChanged)
            .padding([6, 10])
            .width(Length::Fixed(180.0))
            .style(move |_, status| {
                corten_theme::iced_styles::corten_text_input_style(palette, status)
            }),
            text_input(
                lang.tr_en("WS (1-9)", "Alan (1-9)"),
                &self.new_rule_workspace
            )
            .on_input(Message::RuleWorkspaceChanged)
            .padding([6, 10])
            .width(Length::Fixed(70.0))
            .style(move |_, status| {
                corten_theme::iced_styles::corten_text_input_style(palette, status)
            }),
            Self::segment_button(
                if self.new_rule_floating {
                    lang.tr_en("Floating", "Yüzen")
                } else {
                    lang.tr_en("Tiled", "Döşeli")
                },
                self.new_rule_floating,
                Message::ToggleRuleFloating(!self.new_rule_floating),
                palette,
            ),
            Self::segment_button(
                lang.tr_en("Sticky (PiP)", "Sabit (PiP)"),
                self.new_rule_sticky,
                Message::ToggleRuleSticky(!self.new_rule_sticky),
                palette,
            ),
            button(text(lang.tr_en("+ Add Rule", "+ Kural Ekle")).size(Typography::CAPTION))
                .padding([6, 12])
                .style(move |_, status| primary_button_style(palette, status))
                .on_press(Message::AddWindowRule),
        ]
        .spacing(Spacing::XS)
        .align_y(Alignment::Center);

        let mut rules_col = column![rule_creator].spacing(Spacing::XS);
        for (idx, rule) in self.compositor.window_rules.iter().enumerate() {
            let app_label = rule.app_id.as_deref().unwrap_or("*");
            let ws_label = rule
                .workspace
                .map(|w| format!("{} {}", lang.tr_en("Workspace", "Alan"), w))
                .unwrap_or_else(|| lang.tr_en("Current Workspace", "Mevcut Alan").into());
            let float_label = if rule.floating.unwrap_or(false) {
                lang.tr_en("Floating", "Yüzen")
            } else {
                lang.tr_en("Tiled", "Döşeli")
            };
            let sticky_label = if rule.sticky.unwrap_or(false) {
                lang.tr_en(" · Sticky (PiP)", " · Sabit (PiP)")
            } else {
                ""
            };
            rules_col = rules_col.push(
                row![
                    text(format!(
                        "{} → {} ({}{})",
                        app_label, ws_label, float_label, sticky_label
                    ))
                    .size(Typography::BODY_SM)
                    .color(palette.text_primary.to_iced())
                    .width(Length::Fill),
                    button(
                        text(lang.tr_en("Delete", "Sil"))
                            .size(Typography::CAPTION)
                            .color(palette.danger.to_iced())
                    )
                    .padding([4, 10])
                    .style(move |_, status| secondary_button_style(palette, status))
                    .on_press(Message::RemoveWindowRule(idx)),
                ]
                .align_y(Alignment::Center),
            );
        }

        let bento_rules = Self::bento_card(
            Icon::SETTINGS,
            lang.tr_en(
                "Window Rules Visual Editor",
                "Pencere Kuralları Görsel Editörü (Window Rules)",
            ),
            Some(lang.tr_en("Automation", "Otomasyon")),
            rules_col,
            palette,
        );

        column![
            heading,
            vertical_space().height(Spacing::SM),
            hero,
            vertical_space().height(Spacing::SM),
            bento_layout,
            vertical_space().height(Spacing::SM),
            bento_gap,
            vertical_space().height(Spacing::SM),
            bento_rules,
        ]
        .spacing(Spacing::SM)
        .into()
    }

    fn view_shortcuts(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = row![
            column![
                text(lang.tr_en("Keyboard Shortcuts", "Klavye Kısayolları"))
                    .size(Typography::TITLE)
                    .color(palette.text_primary.to_iced()),
                text(lang.tr_en(
                    "Edit keybinding combinations (e.g. Super+Return, Super+E) and save",
                    "Kısayol kombinasyonlarını düzenleyin (ör. Super+Return, Super+E) ve kaydedin",
                ))
                .size(Typography::CAPTION)
                .color(palette.text_muted.to_iced()),
            ]
            .spacing(Spacing::XXS),
            horizontal_space(),
            button(
                text(lang.tr_en("Reset to Defaults", "Varsayılanlara Sıfırla"))
                    .size(Typography::CAPTION)
                    .color(palette.text_primary.to_iced()),
            )
            .padding([6, 12])
            .on_press(Message::ResetShortcutsToDefault)
            .style(move |_, status| {
                corten_theme::iced_styles::secondary_button_style(palette, status)
            }),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill);

        let shortcut_item = |label: &str, action_key: &str, chord: &str| -> Element<'_, Message> {
            let key_owned = action_key.to_string();
            let editor = text_input("Super+...", chord)
                .on_input(move |val| Message::UpdateShortcut(key_owned.clone(), val))
                .padding([6, 10])
                .size(Typography::BODY_SM)
                .width(Length::Fixed(140.0))
                .style(move |_, status| {
                    corten_theme::iced_styles::corten_text_input_style(palette, status)
                });

            container(
                row![
                    text(label.to_string())
                        .size(Typography::BODY)
                        .color(palette.text_primary.to_iced())
                        .width(Length::Fill),
                    editor,
                ]
                .spacing(Spacing::MD)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            )
            .padding([Spacing::SM, Spacing::MD])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(palette.surface.to_iced().into()),
                border: Border {
                    color: palette.border.to_iced(),
                    width: 1.0,
                    radius: border::Radius::from(Radius::SM),
                },
                ..Default::default()
            })
            .into()
        };

        let shortcuts_list = column![
            shortcut_item(
                lang.tr_en("Spotlight / Clipboard", "Spotlight / Pano"),
                "launcher",
                &self.compositor.keybindings.launcher
            ),
            shortcut_item(
                lang.tr_en("App Dashboard", "Uygulama Paneli"),
                "dashboard",
                &self.compositor.keybindings.dashboard
            ),
            shortcut_item(
                lang.tr_en("Corten AI Assistant", "Corten AI Asistanı"),
                "ai_assistant",
                &self.compositor.keybindings.ai_assistant
            ),
            shortcut_item(
                lang.tr_en("Power Menu", "Güç Menüsü"),
                "power_menu",
                &self.compositor.keybindings.power_menu
            ),
            shortcut_item(
                lang.tr_en("Window Overview", "Pencere Genel Bakışı"),
                "window_overview",
                &self.compositor.keybindings.window_overview
            ),
            shortcut_item(
                lang.tr_en("Shortcut Cheat Sheet", "Kısayol Kılavuzu"),
                "cheat_sheet",
                &self.compositor.keybindings.cheat_sheet
            ),
            shortcut_item(
                lang.tr_en("Open Terminal", "Terminali Aç"),
                "terminal",
                &self.compositor.keybindings.terminal
            ),
            shortcut_item(
                lang.tr_en("Open File Manager", "Dosya Yöneticisini Aç"),
                "file_manager",
                &self.compositor.keybindings.file_manager
            ),
            shortcut_item(
                lang.tr_en("Open Task Manager", "Görev Yöneticisini Aç"),
                "task_manager",
                &self.compositor.keybindings.task_manager
            ),
            shortcut_item(
                lang.tr_en("Open Settings", "Ayarları Aç"),
                "settings",
                &self.compositor.keybindings.settings
            ),
            shortcut_item(
                lang.tr_en("Close Active Window", "Aktif Pencereyi Kapat"),
                "close_window",
                &self.compositor.keybindings.close_window
            ),
            shortcut_item(
                lang.tr_en("Focus Next Window", "Sonraki Pencereye Odaklan"),
                "focus_next",
                &self.compositor.keybindings.focus_next
            ),
            shortcut_item(
                lang.tr_en("Focus Previous Window", "Önceki Pencereye Odaklan"),
                "focus_previous",
                &self.compositor.keybindings.focus_previous
            ),
            shortcut_item(
                lang.tr_en("Shrink Master Area", "Master Alanını Küçült"),
                "decrease_master",
                &self.compositor.keybindings.decrease_master
            ),
            shortcut_item(
                lang.tr_en("Expand Master Area", "Master Alanını Büyüt"),
                "increase_master",
                &self.compositor.keybindings.increase_master
            ),
            shortcut_item(
                lang.tr_en(
                    "Move Window to Next Monitor",
                    "Pencereyi Sonraki Ekrana Taşı"
                ),
                "move_next_output",
                &self.compositor.keybindings.move_next_output
            ),
            shortcut_item(
                lang.tr_en(
                    "Move Window to Previous Monitor",
                    "Pencereyi Önceki Ekrana Taşı"
                ),
                "move_previous_output",
                &self.compositor.keybindings.move_previous_output
            ),
            shortcut_item(
                lang.tr_en("Screenshot", "Ekran Görüntüsü"),
                "screenshot",
                &self.compositor.keybindings.screenshot
            ),
            shortcut_item(
                lang.tr_en("Fullscreen", "Tam Ekran"),
                "toggle_fullscreen",
                &self.compositor.keybindings.toggle_fullscreen
            ),
            shortcut_item(
                lang.tr_en("Cycle Tiling Layout", "Döşeme Düzenini Değiştir"),
                "cycle_layout",
                &self.compositor.keybindings.cycle_layout
            ),
            shortcut_item(
                lang.tr_en("Toggle Floating Mode", "Yüzen Pencere Modu"),
                "toggle_floating",
                &self.compositor.keybindings.toggle_floating
            ),
            shortcut_item(
                lang.tr_en("Snap Window Left", "Pencereyi Sola Yasla"),
                "snap_left",
                &self.compositor.keybindings.snap_left
            ),
            shortcut_item(
                lang.tr_en("Snap Window Right", "Pencereyi Sağa Yasla"),
                "snap_right",
                &self.compositor.keybindings.snap_right
            ),
            shortcut_item(
                lang.tr_en("Snap Window Up", "Pencereyi Yukarı Yasla"),
                "snap_up",
                &self.compositor.keybindings.snap_up
            ),
            shortcut_item(
                lang.tr_en("Snap Window Down", "Pencereyi Aşağı Yasla"),
                "snap_down",
                &self.compositor.keybindings.snap_down
            ),
            shortcut_item(
                lang.tr_en("Split Horizontally", "Yatay Böl"),
                "split_horizontal",
                &self.compositor.keybindings.split_horizontal
            ),
            shortcut_item(
                lang.tr_en("Split Vertically", "Dikey Böl"),
                "split_vertical",
                &self.compositor.keybindings.split_vertical
            ),
            shortcut_item(
                lang.tr_en("Swap with Master Window", "Ana Pencereyle Yer Değiştir"),
                "swap_master",
                &self.compositor.keybindings.swap_master
            ),
            shortcut_item(
                lang.tr_en("Swap with Next Window", "Sonraki Pencereyle Yer Değiştir"),
                "swap_next",
                &self.compositor.keybindings.swap_next
            ),
            shortcut_item(
                lang.tr_en(
                    "Swap with Previous Window",
                    "Önceki Pencereyle Yer Değiştir"
                ),
                "swap_previous",
                &self.compositor.keybindings.swap_previous
            ),
            shortcut_item(
                lang.tr_en("Minimize Window", "Pencereyi Küçült"),
                "minimize",
                &self.compositor.keybindings.minimize
            ),
            shortcut_item(
                lang.tr_en("Lock Screen", "Ekranı Kilitle"),
                "lock_screen",
                &self.compositor.keybindings.lock_screen
            ),
            shortcut_item(
                lang.tr_en("Workspace 1", "Çalışma Alanı 1"),
                "workspace_1",
                &self.compositor.keybindings.workspace_1
            ),
            shortcut_item(
                lang.tr_en("Workspace 2", "Çalışma Alanı 2"),
                "workspace_2",
                &self.compositor.keybindings.workspace_2
            ),
            shortcut_item(
                lang.tr_en("Workspace 3", "Çalışma Alanı 3"),
                "workspace_3",
                &self.compositor.keybindings.workspace_3
            ),
            shortcut_item(
                lang.tr_en("Workspace 4", "Çalışma Alanı 4"),
                "workspace_4",
                &self.compositor.keybindings.workspace_4
            ),
            shortcut_item(
                lang.tr_en("Workspace 5", "Çalışma Alanı 5"),
                "workspace_5",
                &self.compositor.keybindings.workspace_5
            ),
            shortcut_item(
                lang.tr_en("Workspace 6", "Çalışma Alanı 6"),
                "workspace_6",
                &self.compositor.keybindings.workspace_6
            ),
            shortcut_item(
                lang.tr_en("Workspace 7", "Çalışma Alanı 7"),
                "workspace_7",
                &self.compositor.keybindings.workspace_7
            ),
            shortcut_item(
                lang.tr_en("Workspace 8", "Çalışma Alanı 8"),
                "workspace_8",
                &self.compositor.keybindings.workspace_8
            ),
            shortcut_item(
                lang.tr_en("Workspace 9", "Çalışma Alanı 9"),
                "workspace_9",
                &self.compositor.keybindings.workspace_9
            ),
            shortcut_item(
                lang.tr_en(
                    "Move Window to Workspace 1",
                    "Pencereyi Çalışma Alanı 1'e Taşı"
                ),
                "move_to_workspace_1",
                &self.compositor.keybindings.move_to_workspace_1
            ),
            shortcut_item(
                lang.tr_en(
                    "Move Window to Workspace 2",
                    "Pencereyi Çalışma Alanı 2'ye Taşı"
                ),
                "move_to_workspace_2",
                &self.compositor.keybindings.move_to_workspace_2
            ),
            shortcut_item(
                lang.tr_en(
                    "Move Window to Workspace 3",
                    "Pencereyi Çalışma Alanı 3'e Taşı"
                ),
                "move_to_workspace_3",
                &self.compositor.keybindings.move_to_workspace_3
            ),
            shortcut_item(
                lang.tr_en(
                    "Move Window to Workspace 4",
                    "Pencereyi Çalışma Alanı 4'e Taşı"
                ),
                "move_to_workspace_4",
                &self.compositor.keybindings.move_to_workspace_4
            ),
            shortcut_item(
                lang.tr_en(
                    "Move Window to Workspace 5",
                    "Pencereyi Çalışma Alanı 5'e Taşı"
                ),
                "move_to_workspace_5",
                &self.compositor.keybindings.move_to_workspace_5
            ),
            shortcut_item(
                lang.tr_en(
                    "Move Window to Workspace 6",
                    "Pencereyi Çalışma Alanı 6'ya Taşı"
                ),
                "move_to_workspace_6",
                &self.compositor.keybindings.move_to_workspace_6
            ),
            shortcut_item(
                lang.tr_en(
                    "Move Window to Workspace 7",
                    "Pencereyi Çalışma Alanı 7'ye Taşı"
                ),
                "move_to_workspace_7",
                &self.compositor.keybindings.move_to_workspace_7
            ),
            shortcut_item(
                lang.tr_en(
                    "Move Window to Workspace 8",
                    "Pencereyi Çalışma Alanı 8'e Taşı"
                ),
                "move_to_workspace_8",
                &self.compositor.keybindings.move_to_workspace_8
            ),
            shortcut_item(
                lang.tr_en(
                    "Move Window to Workspace 9",
                    "Pencereyi Çalışma Alanı 9'a Taşı"
                ),
                "move_to_workspace_9",
                &self.compositor.keybindings.move_to_workspace_9
            ),
        ]
        .spacing(Spacing::XS);

        let mut custom_rows = column![].spacing(Spacing::XS);
        if self.compositor.keybindings.custom.is_empty() {
            custom_rows = custom_rows.push(
                text(lang.tr_en(
                    "No custom shortcuts configured yet.",
                    "Henüz özel kısayol eklenmedi.",
                ))
                .size(Typography::CAPTION)
                .color(palette.text_muted.to_iced()),
            );
        } else {
            for (idx, item) in self.compositor.keybindings.custom.iter().enumerate() {
                custom_rows = custom_rows.push(
                    container(
                        row![
                            column![
                                text(&item.name)
                                    .size(Typography::BODY)
                                    .color(palette.text_primary.to_iced()),
                                text(&item.command)
                                    .size(Typography::CAPTION)
                                    .color(palette.text_muted.to_iced()),
                            ]
                            .spacing(2)
                            .width(Length::Fill),
                            text(&item.chord)
                                .size(Typography::CAPTION)
                                .color(palette.primary.to_iced()),
                            button(text(Icon::X).font(LUCIDE_FONT).size(12.0))
                                .padding([4, 8])
                                .style(move |_, status| secondary_button_style(palette, status))
                                .on_press(Message::RemoveCustomShortcut(idx)),
                        ]
                        .spacing(Spacing::SM)
                        .align_y(Alignment::Center),
                    )
                    .padding([Spacing::XS, Spacing::SM])
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(palette.surface.to_iced().into()),
                        border: Border {
                            color: palette.border.to_iced(),
                            width: 1.0,
                            radius: border::Radius::from(Radius::SM),
                        },
                        ..Default::default()
                    }),
                );
            }
        }

        let custom_form =
            row![
                text_input(
                    lang.tr_en("Name (e.g. Browser)", "Ad (ör. Tarayıcı)"),
                    &self.custom_shortcut_name,
                )
                .on_input(Message::CustomShortcutNameChanged)
                .padding([6, 10])
                .size(13.0)
                .width(Length::FillPortion(2))
                .style(move |_, status| {
                    corten_theme::iced_styles::corten_text_input_style(palette, status)
                }),
                text_input("Super+Shift+B", &self.custom_shortcut_chord)
                    .on_input(Message::CustomShortcutChordChanged)
                    .padding([6, 10])
                    .size(13.0)
                    .width(Length::FillPortion(2))
                    .style(
                        move |_, status| corten_theme::iced_styles::corten_text_input_style(
                            palette, status
                        )
                    ),
                text_input(
                    lang.tr_en("Command (e.g. firefox)", "Komut (ör. firefox)"),
                    &self.custom_shortcut_command,
                )
                .on_input(Message::CustomShortcutCommandChanged)
                .padding([6, 10])
                .size(13.0)
                .width(Length::FillPortion(3))
                .style(move |_, status| {
                    corten_theme::iced_styles::corten_text_input_style(palette, status)
                }),
                button(text(lang.tr_en("Add", "Ekle")).size(Typography::CAPTION))
                    .padding([7, 14])
                    .style(move |_, status| primary_button_style(palette, status))
                    .on_press(Message::AddCustomShortcut),
            ]
            .spacing(Spacing::XS)
            .align_y(Alignment::Center);

        let custom_shortcuts_card = Self::bento_card(
            Icon::TERMINAL,
            lang.tr_en("Custom Command Shortcuts", "Özel Komut Kısayolları"),
            None,
            column![
                text(lang.tr_en(
                    "Bind any key chord (e.g. Super+Shift+B, Ctrl+Alt+T, Super+F2) to any app or shell script",
                    "Herhangi bir tuş kombinasyonunu (ör. Super+Shift+B, Ctrl+Alt+T, Super+F2) istediğiniz uygulama veya komuta bağlayın",
                ))
                .size(Typography::CAPTION)
                .color(palette.text_muted.to_iced()),
                custom_form,
                custom_rows,
            ]
            .spacing(Spacing::SM),
            palette,
        );

        column![
            heading,
            vertical_space().height(Spacing::XS),
            custom_shortcuts_card,
            vertical_space().height(Spacing::SM),
            shortcuts_list,
        ]
        .spacing(Spacing::MD)
        .into()
    }

    fn view_accessibility(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en(
                "Accessibility & Inclusive Design",
                "Erişilebilirlik ve Kapsayıcı Tasarım",
            ))
            .size(Typography::TITLE)
            .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "High contrast, colorblind filters, cursor visibility, and spoken feedback integration",
                "Yüksek karşıtlık, renk körlüğü filtreleri, imleç görünürlüğü ve sesli geri bildirim entegrasyonu",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        let hc_toggle = Self::pill_switch(
            self.accessibility.high_contrast,
            Message::ToggleHighContrast(!self.accessibility.high_contrast),
            palette,
        );

        let color_filters = column![
            row![
                Self::segment_button(
                    lang.tr_en("None", "Yok"),
                    self.accessibility.color_filter == ColorFilterChoice::None,
                    Message::SelectColorFilter(ColorFilterChoice::None),
                    palette,
                ),
                Self::segment_button(
                    lang.tr_en("Protanopia", "Protanopi"),
                    self.accessibility.color_filter == ColorFilterChoice::Protanopia,
                    Message::SelectColorFilter(ColorFilterChoice::Protanopia),
                    palette,
                ),
                Self::segment_button(
                    lang.tr_en("Deuteranopia", "Döteranopi"),
                    self.accessibility.color_filter == ColorFilterChoice::Deuteranopia,
                    Message::SelectColorFilter(ColorFilterChoice::Deuteranopia),
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
            row![
                Self::segment_button(
                    lang.tr_en("Tritanopia", "Tritanopi"),
                    self.accessibility.color_filter == ColorFilterChoice::Tritanopia,
                    Message::SelectColorFilter(ColorFilterChoice::Tritanopia),
                    palette,
                ),
                Self::segment_button(
                    lang.tr_en("Monochrome", "Monokrom"),
                    self.accessibility.color_filter == ColorFilterChoice::Monochrome,
                    Message::SelectColorFilter(ColorFilterChoice::Monochrome),
                    palette,
                ),
            ]
            .spacing(Spacing::XS),
        ]
        .spacing(Spacing::XS)
        .align_x(Alignment::End);

        let cursor_toggle = Self::pill_switch(
            self.accessibility.large_cursor,
            Message::ToggleLargeCursor(!self.accessibility.large_cursor),
            palette,
        );

        let focus_ring_toggle = Self::pill_switch(
            self.accessibility.high_vis_focus_ring,
            Message::ToggleHighVisFocusRing(!self.accessibility.high_vis_focus_ring),
            palette,
        );

        let sound_feedback_toggle = Self::pill_switch(
            self.accessibility.sound_feedback,
            Message::ToggleSoundFeedback(!self.accessibility.sound_feedback),
            palette,
        );

        let screen_reader_toggle = Self::pill_switch(
            self.accessibility.screen_reader,
            Message::ToggleScreenReader(!self.accessibility.screen_reader),
            palette,
        );

        let hero = Self::hero_stage(
            column![
                row![
                    row![
                        text(Icon::EYE).font(LUCIDE_FONT).size(16).color(palette.primary.to_iced()),
                        text(lang.tr_en(
                            "INCLUSIVE DESIGN & WCAG 2.1 AAA",
                            "KAPSAYICI TASARIM & WCAG 2.1 AAA",
                        ))
                            .size(Typography::CAPTION)
                            .font(NOTO_SANS_BOLD)
                            .color(palette.primary.to_iced()),
                    ].spacing(Spacing::XS).align_y(Alignment::Center),
                    horizontal_space(),
                    container(
                        text(if self.accessibility.high_contrast {
                            lang.tr_en(
                                "High Contrast: On (>18:1)",
                                "Yüksek Karşıtlık: Açık (>18:1)",
                            )
                        } else {
                            lang.tr_en("Standard Contrast", "Standart Karşıtlık")
                        })
                            .size(Typography::CAPTION)
                            .color(if self.accessibility.high_contrast { palette.success.to_iced() } else { palette.text_muted.to_iced() })
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(palette.surface.r, palette.surface.g, palette.surface.b, 0.7))),
                        border: Border { color: palette.border.to_iced(), width: 1.0, radius: border::Radius::from(6.0) },
                        ..Default::default()
                    }),
                    container(
                        text(if self.accessibility.large_cursor {
                            lang.tr_en("Large Cursor: 40px", "Büyük İmleç: 40px")
                        } else {
                            lang.tr_en("Standard Cursor", "Standart İmleç")
                        })
                            .size(Typography::CAPTION)
                            .color(palette.primary.to_iced())
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(palette.primary.r, palette.primary.g, palette.primary.b, 0.15))),
                        border: Border { color: palette.primary.to_iced(), width: 1.0, radius: border::Radius::from(6.0) },
                        ..Default::default()
                    }),
                ]
                .align_y(Alignment::Center)
                .width(Length::Fill),
                vertical_space().height(Spacing::XS),
                row![
                    text(lang.tr_en(
                        "Corten provides high-contrast themes, colorblind palette transforms, large cursors, and spoken status announcements.",
                        "Corten yüksek karşıtlık temaları, renk körlüğü palet dönüşümleri, büyük imleç ve sesli durum duyuruları sunar.",
                    ))
                        .size(Typography::BODY_SM)
                        .color(palette.text_muted.to_iced()),
                ],
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let bento_visual = Self::bento_card(
            Icon::EYE,
            lang.tr_en("Visual Accessibility", "Görsel Erişilebilirlik"),
            Some(lang.tr_en("WCAG & Vision", "WCAG & Görüş")),
            column![
                Self::setting_item(
                    lang.tr_en(
                        "High Contrast Mode (WCAG AAA)",
                        "Yüksek Karşıtlık Modu (WCAG AAA)",
                    ),
                    lang.tr_en(
                        "Applies pure black/white and high-contrast colors (>18:1) across UI elements",
                        "Arayüz öğelerinde saf siyah/beyaz ve yüksek kontrastlı renkler (>18:1) uygular",
                    ),
                    hc_toggle,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "Colorblind & Vision Filter",
                        "Renk Körlüğü ve Görüş Filtresi",
                    ),
                    lang.tr_en(
                        "Applies Bretell/Machado color matrix transform for color vision deficiency",
                        "Renk algısı bozuklukları için Bretell/Machado renk matrisi dönüşümü uygular",
                    ),
                    color_filters,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Large Cursor (40px)", "Büyük İmleç (40px)"),
                    lang.tr_en(
                        "Increases minimum pointer size to high-visibility 40px",
                        "Minimum imleç boyutunu yüksek görünürlüklü 40px seviyesine çıkarır",
                    ),
                    cursor_toggle,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "High-Visibility Focus Ring (3px)",
                        "Yüksek Görünürlüklü Odak Çerçevesi (3px)",
                    ),
                    lang.tr_en(
                        "Draws a crisp 3px high-contrast frame around the currently focused window",
                        "Aktif odaklı pencere etrafında belirgin 3px kalın neon çerçeve çizer",
                    ),
                    focus_ring_toggle,
                    palette,
                ),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let bento_assistive = Self::bento_card(
            Icon::VOLUME,
            lang.tr_en(
                "Auditory & Assistive Technologies",
                "İşitsel & Yardımcı Teknolojiler",
            ),
            Some("AT-SPI2 & Speech"),
            column![
                Self::setting_item(
                    lang.tr_en(
                        "Accessibility Sound Feedback",
                        "Erişilebilirlik Sesli Geri Bildirimi",
                    ),
                    lang.tr_en(
                        "Plays audio feedback on workspace changes, window focus, and screenshots",
                        "Masaüstü değişimi, pencere odağı ve ekran görüntüsü alımında sesli geri bildirim çalar",
                    ),
                    sound_feedback_toggle,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en(
                        "Spoken Announcements (Speech Dispatcher)",
                        "Sesli Duyurular (Speech Dispatcher)",
                    ),
                    lang.tr_en(
                        "Speaks category and accessibility changes via spd-say when toggled (run Orca separately for full window reading)",
                        "Açıldığında kategori ve erişilebilirlik değişikliklerini spd-say ile seslendirir (tam pencere okuma için Orca ayrıca başlatılabilir)",
                    ),
                    screen_reader_toggle,
                    palette,
                ),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        column![
            heading,
            vertical_space().height(Spacing::SM),
            hero,
            vertical_space().height(Spacing::SM),
            bento_visual,
            vertical_space().height(Spacing::SM),
            bento_assistive,
        ]
        .spacing(Spacing::SM)
        .into()
    }

    fn view_about(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en("About Corten", "Corten Hakkında"))
                .size(Typography::TITLE)
                .font(NOTO_SANS_BOLD)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Modern, integrated, memory-safe Wayland desktop environment",
                "Modern, bütünleşik ve bellek güvenli Wayland masaüstü ortamı",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        let hero = Self::hero_stage(
            row![
                text(Icon::SHIELD)
                    .font(LUCIDE_FONT)
                    .size(44.0)
                    .color(palette.primary.to_iced()),
                column![
                    row![
                        text("Corten OS Suite")
                            .size(Typography::TITLE)
                            .font(NOTO_SANS_BOLD)
                            .color(palette.text_primary.to_iced()),
                        container(
                            text(format!(
                                "v{} · {}",
                                env!("CARGO_PKG_VERSION"),
                                if cfg!(debug_assertions) {
                                    lang.tr_en("Debug Build", "Hata Ayıklama Sürümü")
                                } else {
                                    lang.tr_en("Release Build", "Kararlı Sürüm")
                                }
                            ))
                                .size(Typography::CAPTION)
                                .color(palette.success.to_iced())
                        )
                        .padding([2, 8])
                        .style(move |_| container::Style {
                            background: Some(iced::Background::Color(iced::Color { a: 0.15, ..palette.success.to_iced() })),
                            border: Border { color: palette.success.to_iced(), width: 1.0, radius: border::Radius::from(6.0) },
                            ..Default::default()
                        }),
                    ]
                    .spacing(Spacing::SM)
                    .align_y(Alignment::Center),
                    text(lang.tr_en(
                        "Tiling and acrylic Wayland compositor built on a pure Rust architecture following Unix philosophy.",
                        "Katı Unix felsefesi ilkelerini izleyen saf Rust mimarisi üzerine inşa edilmiş, döşemeli ve akrilik kompozitör.",
                    ))
                        .size(Typography::BODY)
                        .color(palette.text_muted.to_iced()),
                ]
                .spacing(Spacing::XS)
                .width(Length::Fill),
            ]
            .spacing(Spacing::MD)
            .align_y(Alignment::Center)
            .width(Length::Fill),
            palette,
        );

        let session_type = std::env::var("XDG_SESSION_TYPE")
            .unwrap_or_else(|_| lang.tr_en("unknown", "bilinmiyor").into());
        let wayland_display = std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "—".into());
        let active_desktop = std::env::var("XDG_CURRENT_DESKTOP")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "corten-compositor".to_string());

        let bento_stack = Self::bento_card(
            Icon::CPU,
            lang.tr_en(
                "System & Protocol Architecture",
                "Sistem & Protokol Mimarisi",
            ),
            Some("Smithay"),
            column![
                Self::setting_item(
                    lang.tr_en("Display Compositor", "Grafik Kompozitörü"),
                    lang.tr_en(
                        "Smithay-based Wayland server written in Rust (DRM/KMS)",
                        "Smithay tabanlı, Rust ile yazılmış Wayland sunucusu (DRM/KMS)",
                    ),
                    text(active_desktop)
                        .size(Typography::BODY_SM)
                        .color(palette.text_primary.to_iced()),
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Session Type", "Oturum Türü"),
                    lang.tr_en(
                        "Session and Wayland socket running this application",
                        "Bu uygulamanın çalıştığı oturum ve Wayland soketi",
                    ),
                    text(format!("{} · {}", session_type, wayland_display))
                        .size(Typography::BODY_SM)
                        .color(palette.text_primary.to_iced()),
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("UI Toolkit", "Kullanıcı Arayüz Araç Seti"),
                    lang.tr_en(
                        "iced GUI library with tiny-skia (CPU) renderer",
                        "iced GUI kütüphanesi, tiny-skia (CPU) çizim motoru",
                    ),
                    text("iced · tiny-skia")
                        .size(Typography::BODY_SM)
                        .color(palette.text_primary.to_iced()),
                    palette,
                ),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let active_theme = format!(
            "{} · {}",
            if self.appearance.theme_mode == ThemeModeChoice::Dark {
                lang.tr_en("Dark Anthracite", "Koyu Antrasit")
            } else {
                lang.tr_en("Warm Cream", "Sıcak Krem")
            },
            PatinaVariant::from_code(&self.appearance.patina).name(),
        );

        let bento_design = Self::bento_card(
            Icon::PALETTE,
            lang.tr_en("Design Identity", "Tasarım Kimliği"),
            Some("Corten Identity"),
            column![Self::setting_item(
                lang.tr_en(
                    "Industrial Raw Steel & Metallic Patina",
                    "Endüstriyel Ham Çelik & Metalik Patina",
                ),
                lang.tr_en(
                    "Forged copper, verdigris green, and titanium accents over dark anthracite surfaces",
                    "Koyu antrasit zeminler üzerinde dövme bakır, korozyon yeşili ve titanyum vurgular",
                ),
                text(active_theme)
                    .size(Typography::BODY_SM)
                    .color(palette.primary.to_iced()),
                palette,
            ),]
            .spacing(Spacing::SM),
            palette,
        );

        column![
            heading,
            vertical_space().height(Spacing::SM),
            hero,
            vertical_space().height(Spacing::SM),
            bento_stack,
            vertical_space().height(Spacing::SM),
            bento_design,
        ]
        .spacing(Spacing::SM)
        .into()
    }

    fn view_footer(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let status = if let Some(msg) = &self.status_message {
            text(msg.clone())
                .size(Typography::BODY_SM)
                .color(palette.primary.to_iced())
        } else {
            text(lang.tr_en(
                "Changes are synced to disk immediately when saved",
                "Değişiklikler kaydedildiğinde diske hemen eşitlenir",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced())
        };

        let save_btn = button(
            row![
                text(Icon::SAVE).font(LUCIDE_FONT).size(15),
                text(lang.tr_en("Save Changes", "Değişiklikleri Kaydet")),
            ]
            .spacing(Spacing::XS)
            .align_y(Alignment::Center),
        )
        .padding([Spacing::SM + 2.0, Spacing::LG])
        .on_press(Message::SaveSettings)
        .style(move |_, status| {
            let bg = match status {
                button::Status::Hovered => palette.primary_hover.to_iced(),
                _ => palette.primary.to_iced(),
            };
            button::Style {
                background: Some(bg.into()),
                text_color: palette.on_primary().to_iced(),
                border: Border {
                    radius: border::Radius::from(Radius::SM),
                    ..Default::default()
                },
                shadow: Shadow::default(),
            }
        });

        container(
            row![status, horizontal_space(), save_btn]
                .align_y(Alignment::Center)
                .width(Length::Fill),
        )
        .padding([Spacing::SM, 0.0])
        .into()
    }

    fn view_ai(&self, palette: Palette) -> Element<'_, Message> {
        let lang = self.lang();
        let heading = column![
            text(lang.tr_en("Artificial Intelligence (Corten AI)", "Yapay Zeka (Corten AI)"))
                .size(Typography::TITLE)
                .font(NOTO_SANS_BOLD)
                .color(palette.text_primary.to_iced()),
            text(lang.tr_en(
                "Configure local AI server (UDS / TCP), dynamic model selection, and Game Mode GPU protection",
                "Yerel AI sunucusu (UDS / TCP), dinamik model seçimi ve Oyun Modu GPU korumasını yapılandırın",
            ))
            .size(Typography::CAPTION)
            .color(palette.text_muted.to_iced()),
        ]
        .spacing(Spacing::XXS);

        let ai_enabled_cb = Self::pill_switch(
            self.ai.enabled,
            Message::ToggleAiEnabled(!self.ai.enabled),
            palette,
        );

        let game_gpu_cb = Self::pill_switch(
            self.ai.auto_gpu_release_on_game,
            Message::ToggleAiGameGpuRelease(!self.ai.auto_gpu_release_on_game),
            palette,
        );

        let active_model_badge = if self.ai.selected_model.trim().is_empty() {
            lang.tr_en("Model: Auto", "Model: Otomatik").to_string()
        } else {
            format!("Model: {}", self.ai.selected_model.trim())
        };

        let hero = Self::hero_stage(
            column![
                row![
                    row![
                        text(Icon::CPU)
                            .font(LUCIDE_FONT)
                            .size(16)
                            .color(palette.primary.to_iced()),
                        text(lang.tr_en(
                            "LOCAL LANGUAGE MODEL ENGINE",
                            "YEREL DİL MODELİ MOTORU",
                        ))
                            .size(Typography::CAPTION)
                            .font(NOTO_SANS_BOLD)
                            .color(palette.primary.to_iced()),
                    ]
                    .spacing(Spacing::XS)
                    .align_y(Alignment::Center),
                    horizontal_space(),
                    container(
                        text(if self.ai.enabled {
                            lang.tr_en("Enabled", "Etkin")
                        } else {
                            lang.tr_en("Disabled", "Devre Dışı")
                        })
                        .size(Typography::CAPTION)
                        .color(if self.ai.enabled {
                            palette.primary.to_iced()
                        } else {
                            palette.text_muted.to_iced()
                        })
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(
                            palette.surface.r,
                            palette.surface.g,
                            palette.surface.b,
                            0.7,
                        ))),
                        border: Border {
                            color: palette.border.to_iced(),
                            width: 1.0,
                            radius: border::Radius::from(6.0),
                        },
                        ..Default::default()
                    }),
                    container(
                        text(active_model_badge)
                            .size(Typography::CAPTION)
                            .color(palette.primary.to_iced())
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(iced::Color::from_rgba(
                            palette.primary.r,
                            palette.primary.g,
                            palette.primary.b,
                            0.15,
                        ))),
                        border: Border {
                            color: palette.primary.to_iced(),
                            width: 1.0,
                            radius: border::Radius::from(6.0),
                        },
                        ..Default::default()
                    }),
                ]
                .align_y(Alignment::Center)
                .width(Length::Fill),
                vertical_space().height(Spacing::XS),
                text(lang.tr_en(
                    "Runs local models of any size (3B, 14B, 30B+) over AURA-CORE (UDS socket or TCP 11435), Ollama (11434), or llama-server (8080).",
                    "AURA-CORE (UDS soketi veya TCP 11435), Ollama (11434) ya da llama-server (8080) üzerinden her boyuttaki yerel modeli (3B, 14B, 30B+) çalıştırır.",
                ))
                    .size(Typography::BODY_SM)
                    .color(palette.text_muted.to_iced()),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let bento_agent = Self::bento_card(
            Icon::CPU,
            lang.tr_en(
                "System Assistant & Game Protection",
                "Sistem Asistanı & Oyun Koruması",
            ),
            Some("Wayland HUD"),
            column![
                Self::setting_item(
                    lang.tr_en("Corten AI System Assistant", "Corten AI Sistem Asistanı"),
                    lang.tr_en(
                        "Enable local AI access via the Wayland HUD (Super+Alt+Space)",
                        "Wayland HUD (Super+Alt+Space) yerel yapay zeka erişimini etkinleştir",
                    ),
                    ai_enabled_cb,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Game Mode GPU Protection", "Oyun Modu GPU Koruması"),
                    lang.tr_en(
                        "Releases AI VRAM when a fullscreen game starts for maximum FPS",
                        "Tam ekran oyun açıldığında AI VRAM kullanımını serbest bırakarak maksimum FPS sağlar",
                    ),
                    game_gpu_cb,
                    palette,
                ),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        let endpoint_input = text_input(
            lang.tr_en(
                "http://127.0.0.1:11435 or unix:///run/user/1000/corten/aura.sock",
                "http://127.0.0.1:11435 veya unix:///run/user/1000/corten/aura.sock",
            ),
            &self.ai.backend_url,
        )
        .on_input(Message::SetAiBackendUrl)
        .padding([6, 10])
        .width(Length::Fixed(280.0))
        .size(Typography::BODY_SM)
        .style(move |_, status| {
            corten_theme::iced_styles::corten_text_input_style(palette, status)
        });

        let model_input = text_input(
            lang.tr_en(
                "Auto (selected inside Corten AI)",
                "Otomatik (Corten AI içinden seçilir)",
            ),
            &self.ai.selected_model,
        )
        .on_input(Message::SetAiSelectedModel)
        .padding([6, 10])
        .width(Length::Fixed(280.0))
        .size(Typography::BODY_SM)
        .style(move |_, status| {
            corten_theme::iced_styles::corten_text_input_style(palette, status)
        });

        let (reach_label, reach_color) = match self.ai_endpoint_reachable {
            None => (
                lang.tr_en("Checking...", "Kontrol ediliyor..."),
                palette.text_muted,
            ),
            Some(true) => (lang.tr_en("Reachable", "Erişilebilir"), palette.success),
            Some(false) => (lang.tr_en("No response", "Yanıt yok"), palette.danger),
        };

        let test_conn_btn = button(
            text(lang.tr_en("Test Connection", "Bağlantıyı Test Et"))
                .size(Typography::CAPTION)
                .color(palette.text_primary.to_iced()),
        )
        .padding([5, 10])
        .style(move |_, status| {
            let bg = match status {
                button::Status::Hovered => palette.surface_hover.to_iced(),
                _ => palette.surface.to_iced(),
            };
            button::Style {
                background: Some(iced::Background::Color(bg)),
                border: Border {
                    color: palette.border.to_iced(),
                    width: 1.0,
                    radius: border::Radius::from(Radius::FULL),
                },
                ..Default::default()
            }
        })
        .on_press(Message::CheckAiEndpoint);

        let bento_model = Self::bento_card(
            Icon::GAUGE,
            lang.tr_en(
                "Connection & Dynamic Model Selection",
                "Bağlantı & Dinamik Model Seçimi",
            ),
            Some("UDS + TCP"),
            column![
                Self::setting_item(
                    lang.tr_en("Server Address (UDS / TCP)", "Sunucu Adresi (UDS / TCP)"),
                    lang.tr_en(
                        "Tries $XDG_RUNTIME_DIR/corten/aura.sock first; falls back to this address",
                        "Önce $XDG_RUNTIME_DIR/corten/aura.sock denenir; yoksa bu adres kullanılır",
                    ),
                    endpoint_input,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Default Model", "Varsayılan Model"),
                    lang.tr_en(
                        "Any model size (e.g. qwen2.5:30b, qwen2.5:3b); leave blank for auto-select",
                        "Herhangi bir boyut (ör. qwen2.5:30b, qwen2.5:3b); boş bırakılırsa otomatik seçilir",
                    ),
                    model_input,
                    palette,
                ),
                Self::setting_item(
                    lang.tr_en("Server Status", "Sunucu Durumu"),
                    lang.tr_en(
                        "Live reachability of the UDS socket or configured TCP endpoint",
                        "UDS soketi veya tanımlı TCP uç noktasının anlık erişilebilirlik durumu",
                    ),
                    row![
                        column![
                            text(reach_label)
                                .size(Typography::BODY_SM)
                                .color(reach_color.to_iced()),
                            text(endpoint_host_port(&self.ai.backend_url))
                                .size(Typography::CAPTION)
                                .color(palette.text_muted.to_iced()),
                        ]
                        .spacing(2)
                        .align_x(Alignment::End),
                        test_conn_btn,
                    ]
                    .spacing(Spacing::SM)
                    .align_y(Alignment::Center),
                    palette,
                ),
            ]
            .spacing(Spacing::SM),
            palette,
        );

        column![
            heading,
            vertical_space().height(Spacing::SM),
            hero,
            vertical_space().height(Spacing::SM),
            bento_agent,
            vertical_space().height(Spacing::SM),
            bento_model,
        ]
        .spacing(Spacing::SM)
        .into()
    }
}

/// Extracts `host:port` from an http(s) URL (defaults: 80 / 443) or returns a UDS label.
fn endpoint_host_port(url: &str) -> String {
    let trimmed = url.trim();
    if let Some(sock) = trimmed.strip_prefix("unix://") {
        return sock.to_string();
    }
    if trimmed.starts_with('/') {
        return trimmed.to_string();
    }
    let (rest, default_port) = if let Some(r) = trimmed.strip_prefix("https://") {
        (r, 443)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (r, 80)
    } else {
        (trimmed, 80)
    };
    let authority = rest.split('/').next().unwrap_or(rest);
    if authority.starts_with('[') {
        if authority.contains("]:") {
            authority.to_string()
        } else {
            format!("{}:{}", authority, default_port)
        }
    } else if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{}:{}", authority, default_port)
    }
}

/// Real reachability probe: checks explicit configured UDS/TCP endpoint, falling back to default AURA UDS socket only when blank.
async fn check_endpoint_reachable(url: String) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        let default_uds = corten_config::default_aura_socket_path();
        return default_uds.exists()
            && matches!(
                tokio::time::timeout(
                    std::time::Duration::from_millis(500),
                    tokio::net::UnixStream::connect(&default_uds),
                )
                .await,
                Ok(Ok(_))
            );
    }

    if let Some(sock) = trimmed.strip_prefix("unix://") {
        return matches!(
            tokio::time::timeout(
                std::time::Duration::from_millis(500),
                tokio::net::UnixStream::connect(sock),
            )
            .await,
            Ok(Ok(_))
        );
    }
    if trimmed.starts_with('/') {
        return matches!(
            tokio::time::timeout(
                std::time::Duration::from_millis(500),
                tokio::net::UnixStream::connect(trimmed),
            )
            .await,
            Ok(Ok(_))
        );
    }

    let addr = endpoint_host_port(trimmed);
    matches!(
        tokio::time::timeout(
            std::time::Duration::from_millis(800),
            tokio::net::TcpStream::connect(addr),
        )
        .await,
        Ok(Ok(_))
    )
}

fn next_category_index(current: usize, direction: i32, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    if direction > 0 {
        (current + 1) % count
    } else if current == 0 {
        count - 1
    } else {
        current - 1
    }
}

fn discover_icon_themes() -> Vec<String> {
    let mut list = vec!["auto".to_string()];
    let mut dirs_to_scan = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let hp = std::path::PathBuf::from(home);
        dirs_to_scan.push(hp.join(".local/share/icons"));
        dirs_to_scan.push(hp.join(".icons"));
    }
    dirs_to_scan.push(std::path::PathBuf::from("/usr/share/icons"));

    let mut seen = std::collections::HashSet::new();
    let mut found: Vec<String> = Vec::new();
    let icon_subdirs = [
        "scalable", "48x48", "32x32", "24x24", "apps", "places", "status", "actions",
    ];
    for base in dirs_to_scan {
        let Ok(entries) = std::fs::read_dir(base) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            let has_icons = icon_subdirs.iter().any(|sub| p.join(sub).is_dir());
            if p.is_dir()
                && p.join("index.theme").exists()
                && (has_icons || !p.join("cursors").exists())
                && name != "default"
                && name != "hicolor"
                && seen.insert(name.clone())
            {
                found.push(name);
            }
        }
    }
    found.sort();
    found.truncate(12);
    list.extend(found);
    list
}

fn resolve_preset_wallpaper(filename: &str) -> String {
    let sys_path = std::path::PathBuf::from("/usr/share/backgrounds/corten").join(filename);
    if sys_path.exists() {
        return sys_path.to_string_lossy().into_owned();
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        for rel in [
            exe_dir.join("../../assets/wallpapers").join(filename),
            exe_dir.join("../share/backgrounds/corten").join(filename),
        ] {
            if rel.exists() {
                let canon = std::fs::canonicalize(&rel).unwrap_or(rel);
                return canon.to_string_lossy().into_owned();
            }
        }
    }
    let cwd_rel = std::path::PathBuf::from("assets/wallpapers").join(filename);
    if cwd_rel.exists() {
        let canon = std::fs::canonicalize(&cwd_rel).unwrap_or(cwd_rel);
        return canon.to_string_lossy().into_owned();
    }
    sys_path.to_string_lossy().into_owned()
}

fn discover_cursor_themes() -> Vec<String> {
    let mut list = vec!["auto".to_string()];
    let mut dirs_to_scan = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let hp = std::path::PathBuf::from(home);
        dirs_to_scan.push(hp.join(".local/share/icons"));
        dirs_to_scan.push(hp.join(".icons"));
    }
    dirs_to_scan.push(std::path::PathBuf::from("/usr/share/icons"));

    let mut seen = std::collections::HashSet::new();
    let mut found: Vec<String> = Vec::new();
    for base in dirs_to_scan {
        let Ok(entries) = std::fs::read_dir(base) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() && p.join("cursors").is_dir() {
                let name = e.file_name().to_string_lossy().into_owned();
                if seen.insert(name.clone()) {
                    found.push(name);
                }
            }
        }
    }
    found.sort();
    found.truncate(8);
    list.extend(found);
    list
}

#[cfg(test)]
mod tests {
    use super::{CortenSettingsApp, next_category_index};

    #[test]
    fn endpoint_host_port_parsing() {
        use super::endpoint_host_port;
        assert_eq!(
            endpoint_host_port("http://127.0.0.1:8000"),
            "127.0.0.1:8000"
        );
        assert_eq!(endpoint_host_port("http://localhost/api"), "localhost:80");
        assert_eq!(
            endpoint_host_port("https://example.org/v1"),
            "example.org:443"
        );
    }

    #[test]
    fn keyboard_category_navigation_wraps() {
        assert_eq!(next_category_index(11, 1, 12), 0);
        assert_eq!(next_category_index(0, -1, 13), 12);
        assert_eq!(next_category_index(4, 1, 13), 5);
    }

    #[test]
    fn settings_exposes_all_categories() {
        assert_eq!(CortenSettingsApp::categories().len(), 15);
    }

    #[test]
    fn test_display_offset_and_arrangement_update() {
        use super::Message;
        let mut app = CortenSettingsApp::default();
        let _ = app.update(Message::SetDisplayArrangement("extend-left".into()));
        assert_eq!(app.displays.arrangement, "extend-left");

        let _ = app.update(Message::SetDisplayOffsetY(240));
        assert_eq!(app.displays.offset_y, 240);

        let _ = app.update(Message::SetDisplayOffsetY(-120));
        assert_eq!(app.displays.offset_y, -120);
    }

    #[test]
    fn search_switches_to_matching_category() {
        use super::{Message, SettingsCategory};
        let mut app = CortenSettingsApp::default();
        assert_eq!(app.category, SettingsCategory::Appearance);

        let _ = app.update(Message::SearchChanged("gece ışığı".into()));
        assert_eq!(app.category, SettingsCategory::Displays);

        let _ = app.update(Message::SearchChanged("mikrofon".into()));
        assert_eq!(app.category, SettingsCategory::Sound);

        let _ = app.update(Message::SearchChanged("orca".into()));
        assert_eq!(app.category, SettingsCategory::Accessibility);

        let _ = app.update(Message::SearchChanged("night light".into()));
        assert_eq!(app.category, SettingsCategory::Displays);

        let _ = app.update(Message::SearchChanged("microphone".into()));
        assert_eq!(app.category, SettingsCategory::Sound);

        let _ = app.update(Message::SearchChanged("shortcuts".into()));
        assert_eq!(app.category, SettingsCategory::Shortcuts);
    }

    #[test]
    fn test_profile_bundle_and_custom_shortcut_messages() {
        use super::{DesktopLayoutPreset, DesktopProfileBundle, Message};
        let mut app = CortenSettingsApp::default();

        let _ = app.update(Message::CustomShortcutNameChanged("Browser".into()));
        let _ = app.update(Message::CustomShortcutChordChanged("Super+Shift+B".into()));
        let _ = app.update(Message::CustomShortcutCommandChanged("firefox".into()));
        let _ = app.update(Message::AddCustomShortcut);
        assert_eq!(app.compositor.keybindings.custom.len(), 1);
        assert_eq!(app.compositor.keybindings.custom[0].command, "firefox");

        let _ = app.update(Message::SetTitlebarButtonsLayout("left".into()));
        assert_eq!(app.appearance.titlebar_buttons_layout, "left");
        let _ = app.update(Message::SetBlurRadius(12));
        assert_eq!(app.appearance.blur_radius, 12);

        app.apply_preset_in_memory(DesktopLayoutPreset::TilingPro);
        assert_eq!(app.panel.style, super::PanelStyleChoice::Flush);
        assert_eq!(app.panel.position, super::PanelPositionChoice::Top);
        assert_eq!(app.compositor.layout_mode, corten_config::LayoutMode::Bsp);

        let bundle = DesktopProfileBundle {
            appearance: app.appearance.clone(),
            panel: app.panel.clone(),
            launcher: app.launcher.clone(),
            compositor: app.compositor.clone(),
            widgets: app.widgets.clone(),
        };
        let encoded = toml::to_string(&bundle).unwrap();
        let decoded: DesktopProfileBundle = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded.compositor.keybindings.custom.len(), 1);
        assert_eq!(decoded.panel.style, super::PanelStyleChoice::Flush);
    }

    #[test]
    fn endpoint_host_port_supports_ipv6() {
        use super::endpoint_host_port;
        assert_eq!(endpoint_host_port("http://[::1]:8000"), "[::1]:8000");
        assert_eq!(endpoint_host_port("https://[::1]/v1"), "[::1]:443");
        assert_eq!(endpoint_host_port("http://[::1]"), "[::1]:80");
        assert_eq!(
            endpoint_host_port("unix:///run/user/1000/corten/aura.sock"),
            "/run/user/1000/corten/aura.sock"
        );
    }

    #[test]
    fn dirty_sections_tracks_only_modified_section() {
        use super::Message;
        let mut app = CortenSettingsApp::default();
        assert!(!app.has_unsaved_changes);

        let _ = app.update(Message::SetPanelHeight(52));
        assert!(app.has_unsaved_changes);
        assert!(app.dirty.panel);
        assert!(!app.dirty.input);
        assert!(!app.dirty.widgets);

        let _ = app.update(Message::SetPointerSpeed(25));
        assert!(app.dirty.input);
        assert!(!app.dirty.widgets);

        let _ = app.update(Message::ToggleWidgetPomodoro(true));
        assert!(app.dirty.widgets);
    }

    #[test]
    fn window_rule_validation_rejects_empty_and_invalid_workspace() {
        use super::Message;
        let mut app = CortenSettingsApp::default();
        let initial_len = app.compositor.window_rules.len();

        let _ = app.update(Message::RuleAppIdChanged("   ".into()));
        let _ = app.update(Message::AddWindowRule);
        assert_eq!(app.compositor.window_rules.len(), initial_len);
        assert!(app.status_message.is_some());

        let _ = app.update(Message::RuleAppIdChanged("mpv".into()));
        let _ = app.update(Message::RuleWorkspaceChanged("15".into()));
        let _ = app.update(Message::AddWindowRule);
        assert_eq!(app.compositor.window_rules.len(), initial_len);

        let _ = app.update(Message::RuleWorkspaceChanged("2".into()));
        let _ = app.update(Message::AddWindowRule);
        assert_eq!(app.compositor.window_rules.len(), initial_len + 1);
        assert_eq!(
            app.compositor.window_rules.last().and_then(|r| r.workspace),
            Some(2)
        );
    }

    #[test]
    fn custom_shortcut_rejects_duplicate_chord() {
        use super::Message;
        let mut app = CortenSettingsApp::default();
        let initial_custom = app.compositor.keybindings.custom.len();
        let conflict_chord = app.compositor.keybindings.terminal.clone();

        let _ = app.update(Message::CustomShortcutNameChanged("Dup".into()));
        let _ = app.update(Message::CustomShortcutChordChanged(conflict_chord));
        let _ = app.update(Message::CustomShortcutCommandChanged("alacritty".into()));
        let _ = app.update(Message::AddCustomShortcut);

        assert_eq!(app.compositor.keybindings.custom.len(), initial_custom);
        assert!(app.status_message.is_some());
    }

    #[test]
    fn panel_autohide_syncs_mode_and_sysinfo_decoupled_from_gpu() {
        use super::Message;
        let mut app = CortenSettingsApp::default();

        let _ = app.update(Message::TogglePanelAutohide(true));
        assert!(app.panel.autohide);
        assert_eq!(app.panel.autohide_mode, "dodge");

        let _ = app.update(Message::TogglePanelAutohide(false));
        assert!(!app.panel.autohide);
        assert_eq!(app.panel.autohide_mode, "none");

        app.widgets.gpu_enabled = true;
        let _ = app.update(Message::ToggleWidgetSysinfo(false));
        assert!(!app.widgets.sysinfo_enabled);
        assert!(app.widgets.gpu_enabled);
    }
}
