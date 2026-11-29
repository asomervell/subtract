use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const CLOCK_APPLET: &str = "com.system76.CosmicAppletTime";

const DEFAULT_LEFT_WING: &[&str] = &["com.system76.CosmicPanelWorkspacesButton"];
const DEFAULT_RIGHT_WING: &[&str] = &[
    "com.system76.CosmicAppletStatusArea",
    "com.system76.CosmicAppletAudio",
    "com.system76.CosmicAppletBluetooth",
    "com.system76.CosmicAppletNetwork",
    "com.system76.CosmicAppletBattery",
    "com.system76.CosmicAppletNotifications",
    "com.system76.CosmicAppletPower",
    "com.system76.CosmicAppletTime",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrostedStrength {
    ExtremelyLow,
    Low,
    Medium,
    High,
    High2,
    VeryHigh,
    ExtremelyHigh2,
}

impl FrostedStrength {
    pub const ALL: &'static [Self] = &[
        Self::ExtremelyLow,
        Self::Low,
        Self::Medium,
        Self::High,
        Self::High2,
        Self::VeryHigh,
        Self::ExtremelyHigh2,
    ];

    pub fn as_ron(self) -> &'static str {
        match self {
            Self::ExtremelyLow => "ExtremelyLow",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::High2 => "High2",
            Self::VeryHigh => "VeryHigh",
            Self::ExtremelyHigh2 => "ExtremelyHigh2",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ExtremelyLow => "Subtle",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::High2 => "High 2 (Subtract)",
            Self::VeryHigh => "Very High",
            Self::ExtremelyHigh2 => "Maximum",
        }
    }

    pub fn from_ron(s: &str) -> Self {
        match s.trim() {
            "ExtremelyLow" | "ExtremelyLow2" | "VeryLow" | "VeryLow2" => Self::ExtremelyLow,
            "Low" | "Low2" => Self::Low,
            "Medium" | "Medium2" => Self::Medium,
            "High" => Self::High,
            "High2" => Self::High2,
            "VeryHigh" | "VeryHigh2" => Self::VeryHigh,
            "ExtremelyHigh" | "ExtremelyHigh2" => Self::ExtremelyHigh2,
            _ => Self::High2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceLook {
    Flat,
    LiquidGlass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowControlsStyle {
    TrafficLights,
    TrafficLightsMono,
    CosmicRight,
}

impl WindowControlsStyle {
    pub const ALL: &'static [Self] = &[
        Self::TrafficLights,
        Self::TrafficLightsMono,
        Self::CosmicRight,
    ];

    pub fn as_ron(self) -> &'static str {
        match self {
            Self::TrafficLights => "TrafficLights",
            Self::TrafficLightsMono => "TrafficLightsMono",
            Self::CosmicRight => "CosmicRight",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TrafficLights => "Traffic Lights (Left — macOS)",
            Self::TrafficLightsMono => "Traffic Lights (Left — Mono → Color)",
            Self::CosmicRight => "COSMIC Default (Right)",
        }
    }

    pub fn from_ron(s: &str) -> Self {
        match s.trim() {
            "TrafficLightsMono" => Self::TrafficLightsMono,
            "CosmicRight" => Self::CosmicRight,
            _ => Self::TrafficLights,
        }
    }

    pub fn is_left_traffic_lights(self) -> bool {
        matches!(self, Self::TrafficLights | Self::TrafficLightsMono)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CornerStyle {
    Crisp,
    Subtract,
    Soft,
    TahoePill,
}

impl CornerStyle {
    pub const ALL: &'static [Self] = &[Self::Crisp, Self::Subtract, Self::Soft, Self::TahoePill];

    pub fn label(self) -> &'static str {
        match self {
            Self::Crisp => "Flat / Vercel (6px)",
            Self::Subtract => "Subtract (10.5px)",
            Self::Soft => "Soft (16px)",
            Self::TahoePill => "Tahoe Pills (Apple Rounded)",
        }
    }

    pub fn as_ron(self) -> &'static str {
        match self {
            Self::Crisp => {
                "(\n    radius_0: (0.0, 0.0, 0.0, 0.0),\n    radius_xs: (2.0, 2.0, 2.0, 2.0),\n    radius_s: (4.0, 4.0, 4.0, 4.0),\n    radius_m: (6.0, 6.0, 6.0, 6.0),\n    radius_l: (10.0, 10.0, 10.0, 10.0),\n    radius_xl: (8.0, 8.0, 8.0, 8.0),\n)"
            }
            Self::Subtract => {
                "(\n    radius_0: (0.0, 0.0, 0.0, 0.0),\n    radius_xs: (4.0, 4.0, 4.0, 4.0),\n    radius_s: (7.0, 7.0, 7.0, 7.0),\n    radius_m: (10.5, 10.5, 10.5, 10.5),\n    radius_l: (14.0, 14.0, 14.0, 14.0),\n    radius_xl: (12.0, 12.0, 12.0, 12.0),\n)"
            }
            Self::Soft => {
                "(\n    radius_0: (0.0, 0.0, 0.0, 0.0),\n    radius_xs: (6.0, 6.0, 6.0, 6.0),\n    radius_s: (10.0, 10.0, 10.0, 10.0),\n    radius_m: (16.0, 16.0, 16.0, 16.0),\n    radius_l: (20.0, 20.0, 20.0, 20.0),\n    radius_xl: (14.0, 14.0, 14.0, 14.0),\n)"
            }
            Self::TahoePill => {
                // Keep radius_xl at 14.0 so dock icon hover tiles stay crisp rounded squircles
                // (never bulbous ovals) while 32px standard buttons/inputs remain smoothly rounded.
                "(\n    radius_0: (0.0, 0.0, 0.0, 0.0),\n    radius_xs: (6.0, 6.0, 6.0, 6.0),\n    radius_s: (12.0, 12.0, 12.0, 12.0),\n    radius_m: (16.0, 16.0, 16.0, 16.0),\n    radius_l: (22.0, 22.0, 22.0, 22.0),\n    radius_xl: (14.0, 14.0, 14.0, 14.0),\n)"
            }
        }
    }

    pub fn from_ron(s: &str) -> Self {
        let parse_field = |field: &str| -> Option<f32> {
            let idx = s.find(field)?;
            let rest = &s[idx + field.len()..];
            let open = rest.find('(')?;
            let num_str: String = rest[open + 1..]
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            num_str.parse::<f32>().ok()
        };
        if let Some(l) = parse_field("radius_l:") {
            if l >= 21.0 {
                return Self::TahoePill;
            }
        }
        if let Some(xl) = parse_field("radius_xl:") {
            if xl >= 30.0 {
                return Self::TahoePill;
            }
        }
        if let Some(v) = parse_field("radius_m:") {
            if v < 8.0 {
                return Self::Crisp;
            } else if v > 13.0 {
                return Self::Soft;
            }
        }
        Self::Subtract
    }
}

pub const DOCK_LIGHT_GLASS_OPACITY: f32 = 0.18;
pub const DOCK_DARK_GLASS_OPACITY: f32 = 0.78;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockBackground {
    ThemeDefault,
    Dark,
    Light,
}

impl DockBackground {
    pub const ALL: &'static [Self] = &[Self::ThemeDefault, Self::Dark, Self::Light];

    pub fn as_ron(self) -> &'static str {
        match self {
            Self::ThemeDefault => "ThemeDefault",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ThemeDefault => "Match Theme (Paper / Stone)",
            Self::Dark => "Dark Smoked Glass",
            Self::Light => "Light Frosted Glass",
        }
    }

    pub fn from_ron(s: &str) -> Self {
        match s.trim() {
            "Dark" => Self::Dark,
            "Light" => Self::Light,
            _ => Self::ThemeDefault,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelSize {
    XS,
    S,
    M,
    L,
    XL,
    XXL,
    Jumbo,
}

impl PanelSize {
    pub const PANEL_SIZES: &'static [Self] = &[Self::XS, Self::S, Self::M, Self::L];
    pub const DOCK_SIZES: &'static [Self] = &[Self::M, Self::L, Self::XL, Self::XXL, Self::Jumbo];

    pub fn as_ron(self) -> &'static str {
        match self {
            Self::XS => "XS",
            Self::S => "S",
            Self::M => "M",
            Self::L => "L",
            Self::XL => "XL",
            // COSMIC PanelSize::Custom(s) sets icon_size = (s / 4 * 4) * 7 / 10:
            // Custom(92) => 64px icons; Custom(104) => 72px icons.
            Self::XXL => "Custom(92)",
            Self::Jumbo => "Custom(104)",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::XS => "Extra Small (XS)",
            Self::S => "Small (S)",
            Self::M => "Medium (M)",
            Self::L => "Large (L)",
            Self::XL => "Extra Large (XL)",
            Self::XXL => "XXL — Mac Dock (64px)",
            Self::Jumbo => "Jumbo (72px)",
        }
    }

    pub fn dock_label(self) -> &'static str {
        match self {
            Self::XS => "Extra Small (24px)",
            Self::S => "Small (32px)",
            Self::M => "Medium (40px)",
            Self::L => "Large (48px)",
            Self::XL => "Extra Large (56px)",
            Self::XXL => "XXL — Mac Dock (64px)",
            Self::Jumbo => "Jumbo (72px)",
        }
    }

    pub fn from_ron(s: &str) -> Self {
        let t = s.trim();
        match t {
            "XS" => Self::XS,
            "S" => Self::S,
            "M" => Self::M,
            "L" => Self::L,
            "XL" => Self::XL,
            _ => {
                if let Some(inner) = t.strip_prefix("Custom(").and_then(|r| r.strip_suffix(')')) {
                    if let Ok(px) = inner.trim().parse::<u32>() {
                        if px >= 98 {
                            return Self::Jumbo;
                        } else if px >= 86 {
                            return Self::XXL;
                        } else if px >= 76 {
                            return Self::XL;
                        } else if px >= 64 {
                            return Self::L;
                        } else {
                            return Self::M;
                        }
                    }
                }
                Self::XS
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoHideMode {
    Never,
    OnOverlap,
    Always,
}

impl AutoHideMode {
    pub const ALL: &'static [Self] = &[Self::Never, Self::OnOverlap, Self::Always];

    pub fn as_ron(self) -> &'static str {
        match self {
            Self::Never => "Never",
            Self::OnOverlap => "OnOverlap",
            Self::Always => "Always",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Never => "Always visible",
            Self::OnOverlap => "Smart hide on overlap",
            Self::Always => "Always auto-hide",
        }
    }

    pub fn from_ron(s: &str) -> Self {
        match s.trim() {
            "OnOverlap" => Self::OnOverlap,
            "Always" => Self::Always,
            _ => Self::Never,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockPosition {
    Center,
    Right,
}

impl ClockPosition {
    pub const ALL: &'static [Self] = &[Self::Center, Self::Right];

    pub fn label(self) -> &'static str {
        match self {
            Self::Center => "Center (COSMIC)",
            Self::Right => "Right (macOS)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DensityOption {
    Compact,
    Standard,
    Spacious,
}

impl DensityOption {
    pub const ALL: &'static [Self] = &[Self::Compact, Self::Standard, Self::Spacious];

    pub fn as_ron(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Standard => "Standard",
            Self::Spacious => "Spacious",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Standard => "Standard",
            Self::Spacious => "Spacious",
        }
    }

    pub fn from_ron(s: &str) -> Self {
        match s.trim() {
            "Compact" => Self::Compact,
            "Spacious" => Self::Spacious,
            _ => Self::Standard,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SubtractState {
    // Appearance
    pub is_dark: bool,
    pub auto_switch: bool,
    pub icon_theme: String,
    pub available_icon_themes: Vec<String>,
    pub corner_style: CornerStyle,
    pub sync_subtract_wallpaper: bool,

    // Glass & Surfaces
    pub frosted_strength: FrostedStrength,
    pub frosted_windows: bool,
    pub frosted_panel: bool,
    pub frosted_applets: bool,
    pub frosted_system_interface: bool,
    pub frosted_maximized_apps: bool,
    pub window_glass_opacity: f32,
    pub panel_opacity: f32,
    pub dock_opacity: f32,
    pub dock_background: DockBackground,

    // Panel & Dock
    pub panel_size: PanelSize,
    pub clock_position: ClockPosition,
    pub panel_autohide: AutoHideMode,
    pub dock_size: PanelSize,
    pub dock_spacing: u32,
    pub dock_floating: bool,
    pub dock_margin: u32,
    pub dock_radius: u32,
    pub dock_autohide: AutoHideMode,

    // Windows & Pointer
    pub window_controls_style: WindowControlsStyle,
    pub autotile: bool,
    pub active_hint: bool,
    pub focus_follows_cursor: bool,
    pub header_size: DensityOption,
    pub interface_density: DensityOption,
    pub show_minimize: bool,
    pub show_maximize: bool,
    pub apply_theme_global: bool,
    pub natural_scroll: bool,
    pub tap_to_click: bool,
    pub clickfinger: bool,

    // Environment info
    pub has_backup: bool,
    pub is_parallels: bool,
}

pub fn config_root() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("cosmic");
    }
    let home = env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home).join(".config").join("cosmic")
}

pub fn backup_root() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg)
            .join("subtract-backups")
            .join("initial");
    }
    let home = env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home)
        .join(".config")
        .join("subtract-backups")
        .join("initial")
}

pub fn detect_parallels() -> bool {
    for path in [
        "/sys/class/dmi/id/sys_vendor",
        "/sys/class/dmi/id/product_name",
    ] {
        if let Ok(text) = fs::read_to_string(path)
            && text.to_ascii_lowercase().contains("parallels")
        {
            return true;
        }
    }
    false
}

pub fn discover_icon_themes() -> Vec<String> {
    let preferred = [
        "Subtract-Glass-Light",
        "Subtract-Glass-Dark",
        "Subtract-Glass-Color",
        "Adwaita",
        "elementary",
        "Papirus",
        "Papirus-Dark",
        "Cosmic",
        "breeze",
        "breeze-dark",
        "Pop",
    ];
    let mut found = BTreeSet::new();
    let mut dirs = vec![PathBuf::from("/usr/share/icons")];
    if let Ok(home) = env::var("HOME") {
        dirs.push(PathBuf::from(&home).join(".local/share/icons"));
        dirs.push(PathBuf::from(home).join(".icons"));
    }

    for dir in dirs {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() && path.join("index.theme").is_file() {
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        if matches!(
                            name,
                            "default" | "hicolor" | "locolor" | "HighContrast" | "LoginIcons"
                        ) {
                            continue;
                        }
                        if let Ok(index) = fs::read_to_string(path.join("index.theme"))
                            && index.contains("Directories=")
                        {
                            found.insert(name.to_string());
                        }
                    }
                }
            }
        }
    }

    let mut ordered = Vec::new();
    for p in preferred {
        if found.remove(p) {
            ordered.push(p.to_string());
        }
    }
    ordered.extend(found);
    if ordered.is_empty() {
        ordered.push("Adwaita".to_string());
    }
    ordered
}

fn read_ron_key(root: &Path, component: &str, version: &str, key: &str) -> Option<String> {
    let path = root.join(component).join(version).join(key);
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

pub fn write_ron_key(
    root: &Path,
    component: &str,
    version: &str,
    key: &str,
    value: &str,
) -> io::Result<()> {
    let dir = root.join(component).join(version);
    fs::create_dir_all(&dir)?;
    let target = dir.join(key);
    let tmp = dir.join(format!(".{key}.subtract.tmp"));
    let content = if value.ends_with('\n') {
        value.to_string()
    } else {
        format!("{value}\n")
    };
    fs::write(&tmp, content)?;
    fs::rename(tmp, target)
}

fn parse_bool(s: Option<String>, default: bool) -> bool {
    match s.as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => default,
    }
}

fn parse_f32(s: Option<String>, default: f32) -> f32 {
    s.and_then(|v| v.parse::<f32>().ok()).unwrap_or(default)
}

fn parse_u32(s: Option<String>, default: u32) -> u32 {
    s.and_then(|v| v.parse::<u32>().ok()).unwrap_or(default)
}

fn parse_opt_u32(s: Option<String>, default: u32) -> u32 {
    match s.as_deref() {
        Some(v) if v.starts_with("Some(") && v.ends_with(')') => v[5..v.len() - 1]
            .trim()
            .parse::<u32>()
            .unwrap_or(default),
        Some("None") => 0,
        _ => default,
    }
}

fn unquote(s: Option<String>, default: &str) -> String {
    match s {
        Some(v) => v.trim().trim_matches('"').to_string(),
        None => default.to_string(),
    }
}

fn extract_quoted_strings(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            let mut item = String::new();
            while let Some(ch) = chars.next() {
                if ch == '\\' {
                    if let Some(esc) = chars.next() {
                        item.push(esc);
                    }
                } else if ch == '"' {
                    break;
                } else {
                    item.push(ch);
                }
            }
            out.push(item);
        }
    }
    out
}

fn parse_plugin_list(ron: Option<&str>) -> Vec<String> {
    match ron.map(str::trim) {
        Some(s) if !s.is_empty() && s != "None" => extract_quoted_strings(s),
        _ => Vec::new(),
    }
}

fn parse_plugin_wings(ron: Option<&str>) -> (Vec<String>, Vec<String>) {
    if let Some(raw) = ron.map(str::trim)
        && !raw.is_empty()
        && raw != "None"
    {
        // Expects `Some(([...], [...]))` — split on the first `]`
        if let Some(first_open) = raw.find('[')
            && let Some(first_close_rel) = raw[first_open..].find(']')
        {
            let first_close = first_open + first_close_rel;
            let left_slice = &raw[first_open..=first_close];
            let right_slice = &raw[first_close + 1..];
            return (
                extract_quoted_strings(left_slice),
                extract_quoted_strings(right_slice),
            );
        }
    }
    (
        DEFAULT_LEFT_WING.iter().map(|s| (*s).to_string()).collect(),
        DEFAULT_RIGHT_WING
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
    )
}

fn format_ron_str_list(items: &[String]) -> String {
    let joined = items
        .iter()
        .map(|s| format!("\"{s}\""))
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{joined}]")
}

/// Move `com.system76.CosmicAppletTime` between center and right wing while preserving
/// every other custom applet the user may have added in COSMIC Settings.
pub fn reposition_clock_plugins(
    existing_center: Option<&str>,
    existing_wings: Option<&str>,
    target: ClockPosition,
) -> (String, String) {
    let mut center = parse_plugin_list(existing_center);
    let (mut left, mut right) = parse_plugin_wings(existing_wings);

    center.retain(|p| p != CLOCK_APPLET);
    left.retain(|p| p != CLOCK_APPLET);
    right.retain(|p| p != CLOCK_APPLET);

    match target {
        ClockPosition::Center => {
            center.insert(0, CLOCK_APPLET.to_string());
        }
        ClockPosition::Right => {
            // Place at the far right of the menu bar (macOS style)
            right.push(CLOCK_APPLET.to_string());
        }
    }

    let center_ron = if center.is_empty() {
        "None".to_string()
    } else {
        format!("Some({})", format_ron_str_list(&center))
    };

    let wings_ron = format!(
        "Some(({}, {}))",
        format_ron_str_list(&left),
        format_ron_str_list(&right)
    );

    (center_ron, wings_ron)
}

pub fn parse_touchpad_flags(ron: &str) -> (bool, bool, bool) {
    let natural_scroll = !(ron.contains("natural_scroll:Some(false)")
        || ron.contains("natural_scroll: Some(false)"));
    let clickfinger = !ron.contains("ButtonAreas");
    let tap_to_click = if let Some(idx) = ron.find("tap_config:") {
        let rest = &ron[idx..];
        !(rest.contains("enabled:false") || rest.contains("enabled: false"))
    } else {
        true
    };
    (natural_scroll, tap_to_click, clickfinger)
}

pub fn format_touchpad_ron(natural_scroll: bool, tap_to_click: bool, clickfinger: bool) -> String {
    let click_m = if clickfinger {
        "Some(Clickfinger)"
    } else {
        "Some(ButtonAreas)"
    };
    let nat_s = if natural_scroll {
        "Some(true)"
    } else {
        "Some(false)"
    };
    let tap_e = if tap_to_click { "true" } else { "false" };
    format!(
        "(state:Enabled,click_method:{click_m},scroll_config:Some((method:Some(TwoFinger),natural_scroll:{nat_s},scroll_button:None,scroll_factor:None)),tap_config:Some((enabled:{tap_e},button_map:Some(LeftRightMiddle),drag:true,drag_lock:false)))"
    )
}

pub fn format_wallpaper_ron(path: &str) -> String {
    format!(
        "(\n    output: \"all\",\n    source: Path(\"{path}\"),\n    filter_by_theme: false,\n    rotation_frequency: 3600,\n    transition_duration: 500,\n    filter_method: Lanczos,\n    scaling_mode: Zoom,\n    sampling_method: Alphanumeric,\n)"
    )
}

fn resolve_subtract_wallpaper(primary: &str, fallback: &str) -> Option<String> {
    let sys_primary = format!("/usr/share/backgrounds/subtract/{primary}");
    if Path::new(&sys_primary).is_file() {
        return Some(sys_primary);
    }
    if let Ok(xdg) = env::var("XDG_DATA_HOME") {
        let user_primary = PathBuf::from(xdg).join("backgrounds/subtract").join(primary);
        if user_primary.is_file() {
            return Some(user_primary.to_string_lossy().into_owned());
        }
    } else if let Ok(home) = env::var("HOME") {
        let user_primary = PathBuf::from(home)
            .join(".local/share/backgrounds/subtract")
            .join(primary);
        if user_primary.is_file() {
            return Some(user_primary.to_string_lossy().into_owned());
        }
    }
    let sys_fallback = format!("/usr/share/backgrounds/subtract/{fallback}");
    if Path::new(&sys_fallback).is_file() {
        return Some(sys_fallback);
    }
    None
}

fn write_adaptive_gtk4_css(root: &Path, dst_dir: &Path) {
    let light_css_path = root.join("MacTahoe-Light/gtk-4.0/gtk.css");
    let dark_css_path = root.join("MacTahoe-Dark/gtk-4.0/gtk.css");
    let dst_css = dst_dir.join("gtk.css");

    // Generate live Light/Dark adaptive @media CSS once (or upgrade legacy single-mode symlink)
    let needs_write = match fs::symlink_metadata(&dst_css) {
        Ok(meta) if meta.file_type().is_symlink() => true,
        Ok(_) => fs::read_to_string(&dst_css)
            .map(|s| !s.starts_with("/* subtract-adaptive-gtk4 */"))
            .unwrap_or(true),
        Err(_) => true,
    };

    if needs_write
        && let (Ok(light_css), Ok(dark_css)) = (
            fs::read_to_string(&light_css_path),
            fs::read_to_string(&dark_css_path),
        )
    {
        let _ = fs::remove_file(&dst_css);
        let combined = format!(
            "/* subtract-adaptive-gtk4 */\n@media (prefers-color-scheme: light) {{\n{light_css}\n}}\n@media (prefers-color-scheme: dark) {{\n{dark_css}\n}}\n"
        );
        let _ = fs::write(&dst_css, combined);
    }

    // Ensure gtk-dark.css, assets, and windows-assets symlinks exist
    let src_dark_dir = root.join("MacTahoe-Dark/gtk-4.0");
    for item in ["gtk-dark.css", "assets", "windows-assets"] {
        let src = src_dark_dir.join(item);
        let dst = dst_dir.join(item);
        if src.exists() && !dst.exists() {
            let _ = fs::remove_file(&dst).or_else(|_| fs::remove_dir_all(&dst));
            #[cfg(unix)]
            let _ = std::os::unix::fs::symlink(&src, &dst);
        }
    }
}

fn sync_gtk_theme_mode(is_dark: bool) {
    let gtk_theme = if is_dark {
        "MacTahoe-Dark"
    } else {
        "MacTahoe-Light"
    };
    let color_scheme = if is_dark {
        "prefer-dark"
    } else {
        "prefer-light"
    };
    let config_home = env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var("HOME").unwrap_or_else(|_| "/tmp".to_string())).join(".config")
        });
    let data_home = env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var("HOME").unwrap_or_else(|_| "/tmp".to_string()))
                .join(".local/share")
        });
    let home_themes =
        PathBuf::from(env::var("HOME").unwrap_or_else(|_| "/tmp".to_string())).join(".themes");

    let theme_root = [
        PathBuf::from("/usr/share/themes"),
        data_home.join("themes"),
        home_themes,
    ]
    .into_iter()
    .find(|r| r.join(gtk_theme).is_dir());

    if let Some(root) = theme_root {
        // GTK3 swaps per-mode symlinks; GTK4 uses a single live @media (prefers-color-scheme)
        // gtk.css so already-running GTK4/libadwaita apps (Ghostty, etc.) flip both ways live.
        let dst_gtk3 = config_home.join("gtk-3.0");
        let src_gtk3 = root.join(gtk_theme).join("gtk-3.0");
        if dst_gtk3.join(".subtract-mactahoe").is_file() && src_gtk3.is_dir() {
            for item in ["gtk.css", "gtk-dark.css", "assets", "windows-assets"] {
                let src = src_gtk3.join(item);
                let dst = dst_gtk3.join(item);
                if src.exists() {
                    let _ = fs::remove_file(&dst).or_else(|_| fs::remove_dir_all(&dst));
                    #[cfg(unix)]
                    let _ = std::os::unix::fs::symlink(&src, &dst);
                }
            }
        }

        let dst_gtk4 = config_home.join("gtk-4.0");
        if dst_gtk4.join(".subtract-mactahoe").is_file() {
            write_adaptive_gtk4_css(&root, &dst_gtk4);
        }
    }

    let _ = std::process::Command::new("gsettings")
        .args(["set", "org.gnome.desktop.interface", "gtk-theme", gtk_theme])
        .status();
    let _ = std::process::Command::new("gsettings")
        .args([
            "set",
            "org.gnome.desktop.interface",
            "color-scheme",
            color_scheme,
        ])
        .status();

    // Sync paired Light/Dark GTK icon theme so symbolic headerbar icons match the active theme
    if let Ok(out) = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
    {
        let cur = String::from_utf8_lossy(&out.stdout)
            .trim()
            .trim_matches('\'')
            .to_string();
        let next_icon = match cur.as_str() {
            "MacTahoe-Glass-Light" | "MacTahoe-Glass-Dark" => Some(if is_dark {
                "MacTahoe-Glass-Dark"
            } else {
                "MacTahoe-Glass-Light"
            }),
            "Subtract-Glass-Light" | "Subtract-Glass-Dark" => Some(if is_dark {
                "Subtract-Glass-Dark"
            } else {
                "Subtract-Glass-Light"
            }),
            _ => None,
        };
        if let Some(icon_name) = next_icon
            && icon_name != cur
        {
            let _ = std::process::Command::new("gsettings")
                .args(["set", "org.gnome.desktop.interface", "icon-theme", icon_name])
                .status();
        }
    }

    let _ = std::process::Command::new("flatpak")
        .args([
            "override",
            "--user",
            &format!("--env=GTK_THEME={gtk_theme}"),
        ])
        .status();
}

impl SubtractState {
    pub fn load() -> Self {
        Self::load_from(&config_root())
    }

    pub fn load_from(root: &Path) -> Self {
        let is_dark = parse_bool(
            read_ron_key(root, "com.system76.CosmicTheme.Mode", "v1", "is_dark"),
            false,
        );
        let auto_switch = parse_bool(
            read_ron_key(root, "com.system76.CosmicTheme.Mode", "v1", "auto_switch"),
            false,
        );

        let theme_comp = if is_dark {
            "com.system76.CosmicTheme.Dark"
        } else {
            "com.system76.CosmicTheme.Light"
        };

        let mut available_icon_themes = discover_icon_themes();
        let icon_theme = unquote(
            read_ron_key(root, theme_comp, "v2", "icon_theme"),
            "Adwaita",
        );
        if !available_icon_themes.contains(&icon_theme) {
            available_icon_themes.insert(0, icon_theme.clone());
        }

        let corner_style = read_ron_key(root, theme_comp, "v2", "corner_radii")
            .map(|s| CornerStyle::from_ron(&s))
            .unwrap_or(CornerStyle::Subtract);

        let bg_ron = read_ron_key(root, "com.system76.CosmicBackground", "v1", "all")
            .unwrap_or_default();
        let sync_subtract_wallpaper = bg_ron.is_empty() || bg_ron.contains("/backgrounds/subtract/");

        let frosted_strength = read_ron_key(root, theme_comp, "v2", "frosted")
            .map(|s| FrostedStrength::from_ron(&s))
            .unwrap_or(FrostedStrength::High2);
        let frosted_windows = parse_bool(
            read_ron_key(root, theme_comp, "v2", "frosted_windows"),
            true,
        );
        let frosted_panel = parse_bool(
            read_ron_key(root, theme_comp, "v2", "frosted_panel"),
            true,
        );
        let frosted_applets = parse_bool(
            read_ron_key(root, theme_comp, "v2", "frosted_applets"),
            true,
        );
        let frosted_system_interface = parse_bool(
            read_ron_key(root, theme_comp, "v2", "frosted_system_interface"),
            true,
        );
        let frosted_maximized_apps = parse_bool(
            read_ron_key(root, theme_comp, "v2", "frosted_maximized_apps"),
            false,
        );

        let window_glass_opacity = read_ron_key(root, theme_comp, "v2", "transparent_background")
            .and_then(|s| parse_container_base_alpha(&s))
            .unwrap_or(0.52)
            .clamp(0.20, 0.95);

        let panel_opacity = parse_f32(
            read_ron_key(root, "com.system76.CosmicPanel.Panel", "v1", "opacity"),
            0.0,
        )
        .clamp(0.0, 1.0);
        let default_dock_opacity = if is_dark {
            DOCK_DARK_GLASS_OPACITY
        } else {
            DOCK_LIGHT_GLASS_OPACITY
        };
        let dock_opacity = parse_f32(
            read_ron_key(root, "com.system76.CosmicPanel.Dock", "v1", "opacity"),
            default_dock_opacity,
        )
        .clamp(0.0, 1.0);
        let dock_background =
            read_ron_key(root, "com.system76.CosmicPanel.Dock", "v1", "background")
                .map(|s| DockBackground::from_ron(&s))
                .unwrap_or(DockBackground::ThemeDefault);

        let panel_size = read_ron_key(root, "com.system76.CosmicPanel.Panel", "v1", "size")
            .map(|s| PanelSize::from_ron(&s))
            .unwrap_or(PanelSize::XS);
        let plugins_center =
            read_ron_key(root, "com.system76.CosmicPanel.Panel", "v1", "plugins_center")
                .unwrap_or_default();
        let clock_position = if plugins_center.contains(CLOCK_APPLET) {
            ClockPosition::Center
        } else {
            ClockPosition::Right
        };
        let panel_autohide = read_ron_key(
            root,
            "com.system76.CosmicPanel.Panel",
            "v1",
            "autohide",
        )
        .map(|s| AutoHideMode::from_ron(&s))
        .unwrap_or(AutoHideMode::Never);

        let dock_size = read_ron_key(root, "com.system76.CosmicPanel.Dock", "v1", "size")
            .map(|s| PanelSize::from_ron(&s))
            .unwrap_or(PanelSize::XXL);
        let dock_floating = parse_bool(
            read_ron_key(root, "com.system76.CosmicPanel.Dock", "v1", "anchor_gap"),
            true,
        );
        let raw_margin = parse_u32(
            read_ron_key(root, "com.system76.CosmicPanel.Dock", "v1", "margin"),
            8,
        )
        .min(20);
        let raw_radius = parse_opt_u32(
            read_ron_key(
                root,
                "com.system76.CosmicPanel.Dock",
                "v1",
                "border_radius_override",
            ),
            16,
        )
        .min(32);
        // Keep Subtract's floating defaults ready if currently docked edge-to-edge
        let dock_margin = if !dock_floating && raw_margin == 0 {
            8
        } else {
            raw_margin
        };
        let dock_radius = if !dock_floating && raw_radius == 0 {
            16
        } else {
            raw_radius
        };
        let dock_spacing = parse_u32(
            read_ron_key(root, "com.system76.CosmicPanel.Dock", "v1", "spacing"),
            0,
        )
        .min(12);
        let dock_autohide =
            read_ron_key(root, "com.system76.CosmicPanel.Dock", "v1", "autohide")
                .map(|s| AutoHideMode::from_ron(&s))
                .unwrap_or(AutoHideMode::Never);

        let window_controls_style =
            read_ron_key(root, "com.subtract.Settings", "v1", "window_controls_style")
                .map(|s| WindowControlsStyle::from_ron(&s))
                .unwrap_or(WindowControlsStyle::TrafficLights);
        let autotile = parse_bool(
            read_ron_key(root, "com.system76.CosmicComp", "v1", "autotile"),
            false,
        );
        let active_hint = parse_bool(
            read_ron_key(root, "com.system76.CosmicComp", "v1", "active_hint"),
            false,
        );
        let focus_follows_cursor = parse_bool(
            read_ron_key(root, "com.system76.CosmicComp", "v1", "focus_follows_cursor"),
            false,
        );
        let (natural_scroll, tap_to_click, clickfinger) =
            read_ron_key(root, "com.system76.CosmicComp", "v1", "input_touchpad")
                .map(|s| parse_touchpad_flags(&s))
                .unwrap_or((true, true, true));

        let header_size = read_ron_key(root, "com.system76.CosmicTk", "v1", "header_size")
            .map(|s| DensityOption::from_ron(&s))
            .unwrap_or(DensityOption::Compact);
        let interface_density =
            read_ron_key(root, "com.system76.CosmicTk", "v1", "interface_density")
                .map(|s| DensityOption::from_ron(&s))
                .unwrap_or(DensityOption::Standard);
        let show_minimize = parse_bool(
            read_ron_key(root, "com.system76.CosmicTk", "v1", "show_minimize"),
            true,
        );
        let show_maximize = parse_bool(
            read_ron_key(root, "com.system76.CosmicTk", "v1", "show_maximize"),
            true,
        );
        let apply_theme_global = parse_bool(
            read_ron_key(root, "com.system76.CosmicTk", "v1", "apply_theme_global"),
            true,
        );

        Self {
            is_dark,
            auto_switch,
            icon_theme,
            available_icon_themes,
            corner_style,
            sync_subtract_wallpaper,
            frosted_strength,
            frosted_windows,
            frosted_panel,
            frosted_applets,
            frosted_system_interface,
            frosted_maximized_apps,
            window_glass_opacity,
            panel_opacity,
            dock_opacity,
            dock_background,
            panel_size,
            clock_position,
            panel_autohide,
            dock_size,
            dock_spacing,
            dock_floating,
            dock_margin,
            dock_radius,
            dock_autohide,
            window_controls_style,
            autotile,
            active_hint,
            focus_follows_cursor,
            header_size,
            interface_density,
            show_minimize,
            show_maximize,
            apply_theme_global,
            natural_scroll,
            tap_to_click,
            clickfinger,
            has_backup: backup_root().is_dir(),
            is_parallels: detect_parallels(),
        }
    }

    fn write_both_themes(&self, key: &str, val: &str) -> io::Result<()> {
        // Write directly to CosmicTheme.{Light,Dark} rather than *.Builder so
        // cosmic-settings-daemon does not trigger ThemeBuilder::build() and
        // overwrite Subtract's transparent window dividers & dark glass borders.
        let root = config_root();
        for comp in [
            "com.system76.CosmicTheme.Light",
            "com.system76.CosmicTheme.Dark",
        ] {
            write_ron_key(&root, comp, "v2", key, val)?;
        }
        Ok(())
    }

    pub fn save_mode(&mut self) -> io::Result<()> {
        let root = config_root();
        write_ron_key(
            &root,
            "com.system76.CosmicTheme.Mode",
            "v1",
            "is_dark",
            if self.is_dark { "true" } else { "false" },
        )?;
        write_ron_key(
            &root,
            "com.system76.CosmicTheme.Mode",
            "v1",
            "auto_switch",
            if self.auto_switch { "true" } else { "false" },
        )?;

        // Keep GTK3/GTK4/libadwaita MacTahoe symlinks & gsettings synced with Paper/Stone
        sync_gtk_theme_mode(self.is_dark);

        // Keep dock glass translucency deep in Dark mode and airy in Light mode when matching theme
        if self.dock_background == DockBackground::ThemeDefault {
            if self.is_dark && self.dock_opacity < 0.45 {
                self.dock_opacity = DOCK_DARK_GLASS_OPACITY;
                write_ron_key(
                    &root,
                    "com.system76.CosmicPanel.Dock",
                    "v1",
                    "opacity",
                    &format!("{:.2}", self.dock_opacity),
                )?;
            } else if !self.is_dark
                && (0.65..=0.85).contains(&self.dock_opacity)
            {
                self.dock_opacity = DOCK_LIGHT_GLASS_OPACITY;
                write_ron_key(
                    &root,
                    "com.system76.CosmicPanel.Dock",
                    "v1",
                    "opacity",
                    &format!("{:.2}", self.dock_opacity),
                )?;
            }
        }

        if self.sync_subtract_wallpaper {
            let light_wp = resolve_subtract_wallpaper("foggy-light.jpg", "subtract-paper.png");
            let dark_wp = resolve_subtract_wallpaper("foggy-dark.jpg", "subtract-stone.png");
            if let Some(ref wp) = light_wp {
                write_ron_key(
                    &root,
                    "com.system76.CosmicBackground.Light",
                    "v1",
                    "all",
                    &format_wallpaper_ron(wp),
                )?;
                write_ron_key(
                    &root,
                    "com.system76.CosmicBackground.Light",
                    "v1",
                    "same-on-all",
                    "true",
                )?;
                write_ron_key(
                    &root,
                    "com.system76.CosmicBackground.Light",
                    "v1",
                    "backgrounds",
                    "[]",
                )?;
            }
            if let Some(ref wp) = dark_wp {
                write_ron_key(
                    &root,
                    "com.system76.CosmicBackground.Dark",
                    "v1",
                    "all",
                    &format_wallpaper_ron(wp),
                )?;
                write_ron_key(
                    &root,
                    "com.system76.CosmicBackground.Dark",
                    "v1",
                    "same-on-all",
                    "true",
                )?;
                write_ron_key(
                    &root,
                    "com.system76.CosmicBackground.Dark",
                    "v1",
                    "backgrounds",
                    "[]",
                )?;
            }
            let active_wp = if self.is_dark { &dark_wp } else { &light_wp };
            if let Some(wp) = active_wp {
                write_ron_key(
                    &root,
                    "com.system76.CosmicBackground",
                    "v1",
                    "all",
                    &format_wallpaper_ron(wp),
                )?;
                write_ron_key(
                    &root,
                    "com.system76.CosmicBackground",
                    "v1",
                    "same-on-all",
                    "true",
                )?;
                write_ron_key(
                    &root,
                    "com.system76.CosmicBackground",
                    "v1",
                    "backgrounds",
                    "[]",
                )?;
            }
        }
        Ok(())
    }

    pub fn surface_look(&self) -> SurfaceLook {
        if self.frosted_windows || self.frosted_panel || self.frosted_applets {
            SurfaceLook::LiquidGlass
        } else {
            SurfaceLook::Flat
        }
    }

    pub fn apply_surface_look(&mut self, look: SurfaceLook) -> io::Result<()> {
        match look {
            SurfaceLook::Flat => {
                self.frosted_windows = false;
                self.frosted_panel = false;
                self.frosted_applets = false;
                self.frosted_system_interface = false;
                self.frosted_maximized_apps = false;
                self.panel_opacity = 0.96;
                self.dock_opacity = 0.92;
                self.dock_background = DockBackground::ThemeDefault;
            }
            SurfaceLook::LiquidGlass => {
                self.frosted_strength = FrostedStrength::High2;
                self.frosted_windows = true;
                self.frosted_panel = true;
                self.frosted_applets = true;
                self.frosted_system_interface = true;
                self.window_glass_opacity = 0.52;
                self.panel_opacity = 0.24;
                self.dock_opacity = if self.is_dark {
                    DOCK_DARK_GLASS_OPACITY
                } else {
                    DOCK_LIGHT_GLASS_OPACITY
                };
                self.dock_background = DockBackground::ThemeDefault;
            }
        }
        self.save_frosted()?;
        self.save_window_glass_opacity()?;
        self.save_panel_basic()?;
        self.save_dock()
    }

    pub fn save_window_glass_opacity(&self) -> io::Result<()> {
        let root = config_root();
        let bg_alpha = (self.window_glass_opacity.clamp(0.20, 0.95) * 255.0).round() as u8;
        let comp_alpha =
            ((self.window_glass_opacity + 0.10).clamp(0.25, 0.98) * 255.0).round() as u8;
        for theme in ["com.system76.CosmicTheme.Light", "com.system76.CosmicTheme.Dark"] {
            for key in [
                "transparent_background",
                "transparent_primary",
                "transparent_secondary",
            ] {
                if let Some(existing) = read_ron_key(&root, theme, "v2", key) {
                    let updated = rewrite_container_alpha(&existing, bg_alpha, comp_alpha);
                    write_ron_key(&root, theme, "v2", key, &updated)?;
                }
            }
        }
        Ok(())
    }

    pub fn save_icon_theme(&self) -> io::Result<()> {
        let root = config_root();
        let val = format!("\"{}\"", self.icon_theme);
        if self.icon_theme == "MacTahoe-Glass-Light" || self.icon_theme == "MacTahoe-Glass-Dark" {
            // Pair MacTahoe Glass Light & Dark automatically across Light/Dark themes
            write_ron_key(
                &root,
                "com.system76.CosmicTheme.Light",
                "v2",
                "icon_theme",
                "\"MacTahoe-Glass-Light\"",
            )?;
            write_ron_key(
                &root,
                "com.system76.CosmicTheme.Dark",
                "v2",
                "icon_theme",
                "\"MacTahoe-Glass-Dark\"",
            )
        } else if self.icon_theme == "Subtract-Glass-Light" || self.icon_theme == "Subtract-Glass-Dark" {
            let t = if self.is_dark {
                "com.system76.CosmicTheme.Dark"
            } else {
                "com.system76.CosmicTheme.Light"
            };
            write_ron_key(&root, t, "v2", "icon_theme", &val)
        } else {
            self.write_both_themes("icon_theme", &val)
        }
    }

    pub fn save_corner_style(&self) -> io::Result<()> {
        self.write_both_themes("corner_radii", self.corner_style.as_ron())
    }

    pub fn save_frosted(&self) -> io::Result<()> {
        self.write_both_themes("frosted", self.frosted_strength.as_ron())?;
        self.write_both_themes(
            "frosted_windows",
            if self.frosted_windows { "true" } else { "false" },
        )?;
        self.write_both_themes(
            "frosted_panel",
            if self.frosted_panel { "true" } else { "false" },
        )?;
        self.write_both_themes(
            "frosted_applets",
            if self.frosted_applets { "true" } else { "false" },
        )?;
        self.write_both_themes(
            "frosted_system_interface",
            if self.frosted_system_interface {
                "true"
            } else {
                "false"
            },
        )?;
        self.write_both_themes(
            "frosted_maximized_apps",
            if self.frosted_maximized_apps {
                "true"
            } else {
                "false"
            },
        )
    }

    pub fn save_panel_basic(&self) -> io::Result<()> {
        let root = config_root();
        let c = "com.system76.CosmicPanel.Panel";
        write_ron_key(&root, c, "v1", "size", self.panel_size.as_ron())?;
        write_ron_key(&root, c, "v1", "opacity", &format!("{:.2}", self.panel_opacity))?;
        write_ron_key(&root, c, "v1", "autohide", self.panel_autohide.as_ron())
    }

    pub fn save_clock_position(&self) -> io::Result<()> {
        let root = config_root();
        let c = "com.system76.CosmicPanel.Panel";
        let existing_center = read_ron_key(&root, c, "v1", "plugins_center");
        let existing_wings = read_ron_key(&root, c, "v1", "plugins_wings");
        let (center_ron, wings_ron) = reposition_clock_plugins(
            existing_center.as_deref(),
            existing_wings.as_deref(),
            self.clock_position,
        );
        write_ron_key(&root, c, "v1", "plugins_center", &center_ron)?;
        write_ron_key(&root, c, "v1", "plugins_wings", &wings_ron)
    }

    pub fn save_dock(&self) -> io::Result<()> {
        let root = config_root();
        let c = "com.system76.CosmicPanel.Dock";
        write_ron_key(&root, c, "v1", "size", self.dock_size.as_ron())?;
        write_ron_key(&root, c, "v1", "spacing", &self.dock_spacing.to_string())?;
        write_ron_key(&root, c, "v1", "padding", "4")?;
        write_ron_key(&root, c, "v1", "padding_override", "Some(4)")?;
        write_ron_key(&root, c, "v1", "padding_overlap", "0.0")?;
        write_ron_key(&root, c, "v1", "background", self.dock_background.as_ron())?;
        write_ron_key(&root, c, "v1", "opacity", &format!("{:.2}", self.dock_opacity))?;
        write_ron_key(&root, c, "v1", "border_width", "0.0")?;
        write_ron_key(
            &root,
            c,
            "v1",
            "anchor_gap",
            if self.dock_floating { "true" } else { "false" },
        )?;
        write_ron_key(
            &root,
            c,
            "v1",
            "expand_to_edges",
            if self.dock_floating { "false" } else { "true" },
        )?;
        let margin = if self.dock_floating { self.dock_margin } else { 0 };
        write_ron_key(&root, c, "v1", "margin", &margin.to_string())?;
        let radius = if self.dock_floating && self.dock_radius > 0 {
            format!("Some({})", self.dock_radius)
        } else {
            "None".to_string()
        };
        let radius_num = if self.dock_floating { self.dock_radius } else { 0 };
        write_ron_key(&root, c, "v1", "border_radius", &radius_num.to_string())?;
        write_ron_key(&root, c, "v1", "border_radius_override", &radius)?;
        write_ron_key(&root, c, "v1", "autohide", self.dock_autohide.as_ron())
    }

    pub fn save_window_controls_style(&self) -> io::Result<()> {
        let root = config_root();
        write_ron_key(
            &root,
            "com.subtract.Settings",
            "v1",
            "window_controls_style",
            self.window_controls_style.as_ron(),
        )?;
        let layout = if self.window_controls_style.is_left_traffic_lights() {
            "close,minimize,maximize:"
        } else {
            ":minimize,maximize,close"
        };
        let _ = std::process::Command::new("gsettings")
            .args([
                "set",
                "org.gnome.desktop.wm.preferences",
                "button-layout",
                layout,
            ])
            .status();
        Ok(())
    }

    pub fn save_windows_and_pointer(&self) -> io::Result<()> {
        let root = config_root();
        write_ron_key(
            &root,
            "com.system76.CosmicComp",
            "v1",
            "autotile",
            if self.autotile { "true" } else { "false" },
        )?;
        write_ron_key(
            &root,
            "com.system76.CosmicComp",
            "v1",
            "active_hint",
            if self.active_hint { "true" } else { "false" },
        )?;
        self.write_both_themes("active_hint", if self.active_hint { "2" } else { "0" })?;
        write_ron_key(
            &root,
            "com.system76.CosmicComp",
            "v1",
            "focus_follows_cursor",
            if self.focus_follows_cursor { "true" } else { "false" },
        )?;
        write_ron_key(
            &root,
            "com.system76.CosmicComp",
            "v1",
            "input_touchpad",
            &format_touchpad_ron(self.natural_scroll, self.tap_to_click, self.clickfinger),
        )?;

        write_ron_key(
            &root,
            "com.system76.CosmicTk",
            "v1",
            "header_size",
            self.header_size.as_ron(),
        )?;
        write_ron_key(
            &root,
            "com.system76.CosmicTk",
            "v1",
            "interface_density",
            self.interface_density.as_ron(),
        )?;
        write_ron_key(
            &root,
            "com.system76.CosmicTk",
            "v1",
            "show_minimize",
            if self.show_minimize { "true" } else { "false" },
        )?;
        write_ron_key(
            &root,
            "com.system76.CosmicTk",
            "v1",
            "show_maximize",
            if self.show_maximize { "true" } else { "false" },
        )?;
        write_ron_key(
            &root,
            "com.system76.CosmicTk",
            "v1",
            "apply_theme_global",
            if self.apply_theme_global { "true" } else { "false" },
        )
    }
}

fn parse_container_base_alpha(ron: &str) -> Option<f32> {
    let idx = ron.find("base: \"#")?;
    let hex = &ron[idx + "base: \"#".len()..];
    if hex.len() >= 8 {
        let alpha_str = &hex[6..8];
        if let Ok(byte) = u8::from_str_radix(alpha_str, 16) {
            return Some(byte as f32 / 255.0);
        }
    }
    None
}

fn rewrite_container_alpha(ron: &str, bg_alpha: u8, comp_alpha: u8) -> String {
    let bg_hex = format!("{bg_alpha:02X}");
    let comp_hex = format!("{comp_alpha:02X}");
    let mut out = String::with_capacity(ron.len());
    let mut in_component = false;
    let mut replaced_outer_base = false;
    let mut replaced_comp_base = false;

    for line in ron.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("component:") {
            in_component = true;
        }
        if trimmed.starts_with("base: \"#") {
            let target_hex = if !in_component && !replaced_outer_base {
                replaced_outer_base = true;
                Some(&bg_hex)
            } else if in_component && !replaced_comp_base {
                replaced_comp_base = true;
                Some(&comp_hex)
            } else {
                None
            };
            if let Some(hex) = target_hex {
                if let Some(pos) = line.find("base: \"#") {
                    let start = pos + "base: \"#".len();
                    if line.len() >= start + 8 {
                        out.push_str(&line[..start + 6]);
                        out.push_str(hex);
                        out.push_str(&line[start + 8..]);
                        continue;
                    }
                }
            }
        }
        out.push_str(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn container_alpha_roundtrip() {
        let sample = "(\n    base: \"#141413B3\",\n    component: (\n        base: \"#292826C2\",\n    ),\n)\n";
        let updated = rewrite_container_alpha(sample, 0x85, 0x9E);
        assert!(updated.contains("base: \"#14141385\""));
        assert!(updated.contains("base: \"#2928269E\""));
        let parsed = parse_container_base_alpha(&updated).unwrap();
        assert!((parsed - (0x85 as f32 / 255.0)).abs() < 0.01);
    }

    #[test]
    fn touchpad_roundtrip() {
        let ron = format_touchpad_ron(true, true, true);
        assert_eq!(parse_touchpad_flags(&ron), (true, true, true));

        let ron2 = format_touchpad_ron(false, false, false);
        assert_eq!(parse_touchpad_flags(&ron2), (false, false, false));

        let ron3 = format_touchpad_ron(true, false, true);
        assert_eq!(parse_touchpad_flags(&ron3), (true, false, true));
    }

    #[test]
    fn corner_style_roundtrip() {
        for style in CornerStyle::ALL {
            assert_eq!(CornerStyle::from_ron(style.as_ron()), *style);
        }
    }

    #[test]
    fn frosted_roundtrip() {
        for strength in FrostedStrength::ALL {
            assert_eq!(FrostedStrength::from_ron(strength.as_ron()), *strength);
        }
    }

    #[test]
    fn autohide_roundtrip() {
        for mode in AutoHideMode::ALL {
            assert_eq!(AutoHideMode::from_ron(mode.as_ron()), *mode);
        }
    }

    #[test]
    fn window_controls_style_roundtrip() {
        for style in WindowControlsStyle::ALL {
            assert_eq!(WindowControlsStyle::from_ron(style.as_ron()), *style);
        }
    }

    #[test]
    fn dock_sizes_and_background_roundtrip() {
        for size in PanelSize::PANEL_SIZES {
            assert_eq!(PanelSize::from_ron(size.as_ron()), *size);
        }
        for size in PanelSize::DOCK_SIZES {
            assert_eq!(PanelSize::from_ron(size.as_ron()), *size);
        }
        for bg in DockBackground::ALL {
            assert_eq!(DockBackground::from_ron(bg.as_ron()), *bg);
        }
    }

    #[test]
    fn clock_reposition_preserves_custom_applets() {
        let center = r#"Some(["com.system76.CosmicAppletTime", "com.example.CustomCenter"])"#;
        let wings = r#"Some((["com.system76.CosmicPanelWorkspacesButton", "com.example.LeftWidget"], ["com.system76.CosmicAppletAudio", "com.example.RightWidget", "com.system76.CosmicAppletNotifications", "com.system76.CosmicAppletPower"]))"#;

        let (c_right, w_right) =
            reposition_clock_plugins(Some(center), Some(wings), ClockPosition::Right);
        assert!(c_right.contains("com.example.CustomCenter"));
        assert!(!c_right.contains(CLOCK_APPLET));
        assert!(w_right.contains("com.example.LeftWidget"));
        assert!(w_right.contains("com.example.RightWidget"));
        assert!(w_right.contains(CLOCK_APPLET));

        // Moving back to center preserves all custom applets and removes clock from wings
        let (c_back, w_back) =
            reposition_clock_plugins(Some(&c_right), Some(&w_right), ClockPosition::Center);
        assert!(c_back.contains(CLOCK_APPLET));
        assert!(c_back.contains("com.example.CustomCenter"));
        assert!(!w_back.contains(CLOCK_APPLET));
        assert!(w_back.contains("com.example.LeftWidget"));
        assert!(w_back.contains("com.example.RightWidget"));
    }
}
