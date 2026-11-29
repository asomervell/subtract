use crate::cosmic_io::{
    AutoHideMode, ClockPosition, CornerStyle, DensityOption, FrostedStrength, PanelSize,
    SubtractState, SurfaceLook, WindowControlsStyle,
};
use cosmic::app::context_drawer;
use cosmic::iced::{Alignment, Background, Color, Length};
use cosmic::prelude::*;
use cosmic::widget::{self, about::About, button, icon, settings};
use std::process::Command;

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const APP_ICON: &[u8] =
    include_bytes!("../resources/icons/hicolor/scalable/apps/com.subtract.Settings.svg");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Appearance,
    Glass,
    PanelDock,
    WindowsPointer,
    System,
}

impl Page {
    const ALL: &'static [Self] = &[
        Self::Appearance,
        Self::Glass,
        Self::PanelDock,
        Self::WindowsPointer,
        Self::System,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Glass => "Glass & Surfaces",
            Self::PanelDock => "Panel & Dock",
            Self::WindowsPointer => "Windows & Pointer",
            Self::System => "System & Reset",
        }
    }

    fn icon_name(self) -> &'static str {
        match self {
            Self::Appearance => "preferences-desktop-appearance-symbolic",
            Self::Glass => "display-brightness-symbolic",
            Self::PanelDock => "preferences-desktop-display-symbolic",
            Self::WindowsPointer => "input-touchpad-symbolic",
            Self::System => "emblem-system-symbolic",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    // Navigation
    SelectPage(Page),

    // Appearance
    SetDarkMode(bool),
    SetAutoSwitch(bool),
    SetSyncWallpaper(bool),
    SelectIconTheme(usize),
    SelectCornerStyle(usize),

    // Glass & Surfaces
    SetSurfaceLook(SurfaceLook),
    SelectFrostedStrength(usize),
    SetFrostedWindows(bool),
    SetFrostedPanel(bool),
    SetFrostedApplets(bool),
    SetFrostedSystemUi(bool),
    SetFrostedMaximized(bool),
    SetWindowGlassOpacity(f32),
    SetPanelOpacity(f32),
    SetDockOpacity(f32),
    SetDockLightGlass(bool),

    // Panel & Dock
    SelectPanelSize(usize),
    SelectClockPosition(usize),
    SelectPanelAutohide(usize),
    SelectDockSize(usize),
    SetDockSpacing(u32),
    SetDockFloating(bool),
    SetDockMargin(u32),
    SetDockRadius(u32),
    SelectDockAutohide(usize),

    // Windows & Pointer
    SelectWindowControlsStyle(usize),
    WindowClose,
    WindowMinimize,
    WindowMaximize,
    SetAutotile(bool),
    SetActiveHint(bool),
    SetFocusFollowsCursor(bool),
    SelectHeaderSize(usize),
    SelectInterfaceDensity(usize),
    SetShowMinimize(bool),
    SetShowMaximize(bool),
    SetApplyThemeGlobal(bool),
    SetNaturalScroll(bool),
    SetTapToClick(bool),
    SetClickfinger(bool),

    // System actions
    RunApply,
    RunHidpi,
    ArmRevert,
    CancelRevert,
    ConfirmRevert,
    ActionFinished(Result<String, String>),
    OpenCosmicSettings(&'static str),
    ReloadFromDisk,
    ToggleAbout,
    LaunchUrl(String),
}

pub struct SubtractSettings {
    core: cosmic::Core,
    active_page: Page,
    about: About,
    state: SubtractState,
    icon_theme_labels: Vec<String>,
    frosted_labels: Vec<&'static str>,
    corner_labels: Vec<&'static str>,
    panel_size_labels: Vec<&'static str>,
    dock_size_labels: Vec<&'static str>,
    autohide_labels: Vec<&'static str>,
    clock_labels: Vec<&'static str>,
    density_labels: Vec<&'static str>,
    window_controls_labels: Vec<&'static str>,
    status_message: Option<(String, bool)>,
    busy: bool,
    confirm_revert: bool,
}

impl cosmic::Application for SubtractSettings {
    type Executor = cosmic::executor::Default;
    type Flags = ();
    type Message = Message;

    const APP_ID: &'static str = "com.subtract.Settings";

    fn core(&self) -> &cosmic::Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut cosmic::Core {
        &mut self.core
    }

    fn init(
        core: cosmic::Core,
        _flags: Self::Flags,
    ) -> (Self, Task<cosmic::Action<Self::Message>>) {
        let about = About::default()
            .name("Subtract Settings")
            .icon(icon::from_svg_bytes(APP_ICON))
            .version(env!("CARGO_PKG_VERSION"))
            .links([("Repository", REPOSITORY)])
            .license(env!("CARGO_PKG_LICENSE"));

        let state = SubtractState::load();
        let icon_theme_labels = state.available_icon_themes.clone();
        let mut core = core;
        let left_tl = state.window_controls_style.is_left_traffic_lights();
        core.window.show_close = !left_tl;
        core.window.show_maximize = !left_tl;
        core.window.show_minimize = !left_tl;

        let mut app = Self {
            core,
            active_page: Page::Appearance,
            about,
            state,
            icon_theme_labels,
            frosted_labels: FrostedStrength::ALL.iter().map(|s| s.label()).collect(),
            corner_labels: CornerStyle::ALL.iter().map(|s| s.label()).collect(),
            panel_size_labels: PanelSize::PANEL_SIZES.iter().map(|s| s.label()).collect(),
            dock_size_labels: PanelSize::ALL.iter().map(|s| s.label()).collect(),
            autohide_labels: AutoHideMode::ALL.iter().map(|m| m.label()).collect(),
            clock_labels: ClockPosition::ALL.iter().map(|s| s.label()).collect(),
            density_labels: DensityOption::ALL.iter().map(|s| s.label()).collect(),
            window_controls_labels: WindowControlsStyle::ALL
                .iter()
                .map(|s| s.label())
                .collect(),
            status_message: None,
            busy: false,
            confirm_revert: false,
        };

        let cmd = app.update_title();
        (app, cmd)
    }

    fn header_start(&self) -> Vec<Element<'_, Self::Message>> {
        if !self.state.window_controls_style.is_left_traffic_lights() {
            return Vec::new();
        }
        let mono_idle = self.state.window_controls_style == WindowControlsStyle::TrafficLightsMono;
        let close = traffic_dot(
            Color::from_rgb8(0xFF, 0x5F, 0x56),
            Color::from_rgb8(0xFF, 0x41, 0x36),
            Color::from_rgb8(0xE0, 0x44, 0x3E),
            mono_idle,
            Message::WindowClose,
        );
        let minimize = traffic_dot(
            Color::from_rgb8(0xFF, 0xBD, 0x2E),
            Color::from_rgb8(0xFF, 0xA7, 0x00),
            Color::from_rgb8(0xDE, 0xA1, 0x23),
            mono_idle,
            Message::WindowMinimize,
        );
        let maximize = traffic_dot(
            Color::from_rgb8(0x27, 0xC9, 0x3F),
            Color::from_rgb8(0x1D, 0xB9, 0x35),
            Color::from_rgb8(0x1A, 0xAB, 0x29),
            mono_idle,
            Message::WindowMaximize,
        );
        let group = widget::row::with_capacity(3)
            .spacing(8)
            .padding([0, 6, 0, 10])
            .align_y(Alignment::Center)
            .push(close)
            .push(minimize)
            .push(maximize);
        vec![group.into()]
    }

    fn header_end(&self) -> Vec<Element<'_, Self::Message>> {
        vec![
            widget::button::icon(icon::from_name("help-about-symbolic"))
                .tooltip("About Subtract Settings")
                .on_press(Message::ToggleAbout)
                .into(),
        ]
    }

    fn context_drawer(&self) -> Option<context_drawer::ContextDrawer<'_, Self::Message>> {
        if !self.core.window.show_context {
            return None;
        }
        Some(context_drawer::about(
            &self.about,
            |url| Message::LaunchUrl(url.to_string()),
            Message::ToggleAbout,
        ))
    }

    fn update(&mut self, message: Self::Message) -> Task<cosmic::Action<Self::Message>> {
        match message {
            Message::SelectPage(page) => {
                self.active_page = page;
                self.confirm_revert = false;
                return self.update_title();
            }

            // --- Appearance ---
            Message::SetDarkMode(v) => {
                self.state.is_dark = v;
                self.record_io(self.state.save_mode());
            }
            Message::SetAutoSwitch(v) => {
                self.state.auto_switch = v;
                self.record_io(self.state.save_mode());
            }
            Message::SetSyncWallpaper(v) => {
                self.state.sync_subtract_wallpaper = v;
                if v {
                    self.record_io(self.state.save_mode());
                }
            }
            Message::SelectIconTheme(idx) => {
                if let Some(theme) = self.icon_theme_labels.get(idx).cloned() {
                    self.state.icon_theme = theme;
                    self.record_io(self.state.save_icon_theme());
                }
            }
            Message::SelectCornerStyle(idx) => {
                if let Some(&style) = CornerStyle::ALL.get(idx) {
                    self.state.corner_style = style;
                    self.record_io(self.state.save_corner_style());
                }
            }

            // --- Glass & Surfaces ---
            Message::SetSurfaceLook(look) => {
                let res = self.state.apply_surface_look(look);
                self.record_io(res);
            }
            Message::SelectFrostedStrength(idx) => {
                if let Some(&strength) = FrostedStrength::ALL.get(idx) {
                    self.state.frosted_strength = strength;
                    self.record_io(self.state.save_frosted());
                }
            }
            Message::SetFrostedWindows(v) => {
                self.state.frosted_windows = v;
                self.record_io(self.state.save_frosted());
            }
            Message::SetFrostedPanel(v) => {
                self.state.frosted_panel = v;
                self.record_io(self.state.save_frosted());
            }
            Message::SetFrostedApplets(v) => {
                self.state.frosted_applets = v;
                self.record_io(self.state.save_frosted());
            }
            Message::SetFrostedSystemUi(v) => {
                self.state.frosted_system_interface = v;
                self.record_io(self.state.save_frosted());
            }
            Message::SetFrostedMaximized(v) => {
                self.state.frosted_maximized_apps = v;
                self.record_io(self.state.save_frosted());
            }
            Message::SetWindowGlassOpacity(v) => {
                self.state.window_glass_opacity = (v * 100.0).round() / 100.0;
                self.record_io(self.state.save_window_glass_opacity());
            }
            Message::SetPanelOpacity(v) => {
                self.state.panel_opacity = (v * 100.0).round() / 100.0;
                self.record_io(self.state.save_panel_basic());
            }
            Message::SetDockOpacity(v) => {
                self.state.dock_opacity = (v * 100.0).round() / 100.0;
                self.record_io(self.state.save_dock());
            }
            Message::SetDockLightGlass(v) => {
                self.state.dock_light_glass = v;
                self.record_io(self.state.save_dock());
            }

            // --- Panel & Dock ---
            Message::SelectPanelSize(idx) => {
                if let Some(&size) = PanelSize::PANEL_SIZES.get(idx) {
                    self.state.panel_size = size;
                    self.record_io(self.state.save_panel_basic());
                }
            }
            Message::SelectClockPosition(idx) => {
                if let Some(&pos) = ClockPosition::ALL.get(idx) {
                    self.state.clock_position = pos;
                    self.record_io(self.state.save_clock_position());
                }
            }
            Message::SelectPanelAutohide(idx) => {
                if let Some(&mode) = AutoHideMode::ALL.get(idx) {
                    self.state.panel_autohide = mode;
                    self.record_io(self.state.save_panel_basic());
                }
            }
            Message::SelectDockSize(idx) => {
                if let Some(&size) = PanelSize::ALL.get(idx) {
                    self.state.dock_size = size;
                    self.record_io(self.state.save_dock());
                }
            }
            Message::SetDockSpacing(v) => {
                self.state.dock_spacing = v;
                self.record_io(self.state.save_dock());
            }
            Message::SetDockFloating(v) => {
                self.state.dock_floating = v;
                self.record_io(self.state.save_dock());
            }
            Message::SetDockMargin(v) => {
                self.state.dock_margin = v;
                self.record_io(self.state.save_dock());
            }
            Message::SetDockRadius(v) => {
                self.state.dock_radius = v;
                self.record_io(self.state.save_dock());
            }
            Message::SelectDockAutohide(idx) => {
                if let Some(&mode) = AutoHideMode::ALL.get(idx) {
                    self.state.dock_autohide = mode;
                    self.record_io(self.state.save_dock());
                }
            }

            // --- Windows & Pointer ---
            Message::SelectWindowControlsStyle(idx) => {
                if let Some(&style) = WindowControlsStyle::ALL.get(idx) {
                    self.state.window_controls_style = style;
                    let left_tl = style.is_left_traffic_lights();
                    self.core.window.show_close = !left_tl;
                    self.core.window.show_maximize = !left_tl;
                    self.core.window.show_minimize = !left_tl;
                    self.record_io(self.state.save_window_controls_style());
                }
            }
            Message::WindowClose => {
                if let Some(id) = self.core.main_window_id() {
                    return cosmic::iced::window::close(id);
                }
            }
            Message::WindowMinimize => {
                return self.core.minimize(None);
            }
            Message::WindowMaximize => {
                return self.core.toggle_maximize(None);
            }
            Message::SetAutotile(v) => {
                self.state.autotile = v;
                self.record_io(self.state.save_windows_and_pointer());
            }
            Message::SetActiveHint(v) => {
                self.state.active_hint = v;
                self.record_io(self.state.save_windows_and_pointer());
            }
            Message::SetFocusFollowsCursor(v) => {
                self.state.focus_follows_cursor = v;
                self.record_io(self.state.save_windows_and_pointer());
            }
            Message::SelectHeaderSize(idx) => {
                if let Some(&d) = DensityOption::ALL.get(idx) {
                    self.state.header_size = d;
                    self.record_io(self.state.save_windows_and_pointer());
                }
            }
            Message::SelectInterfaceDensity(idx) => {
                if let Some(&d) = DensityOption::ALL.get(idx) {
                    self.state.interface_density = d;
                    self.record_io(self.state.save_windows_and_pointer());
                }
            }
            Message::SetShowMinimize(v) => {
                self.state.show_minimize = v;
                self.record_io(self.state.save_windows_and_pointer());
            }
            Message::SetShowMaximize(v) => {
                self.state.show_maximize = v;
                self.record_io(self.state.save_windows_and_pointer());
            }
            Message::SetApplyThemeGlobal(v) => {
                self.state.apply_theme_global = v;
                self.record_io(self.state.save_windows_and_pointer());
            }
            Message::SetNaturalScroll(v) => {
                self.state.natural_scroll = v;
                self.record_io(self.state.save_windows_and_pointer());
            }
            Message::SetTapToClick(v) => {
                self.state.tap_to_click = v;
                self.record_io(self.state.save_windows_and_pointer());
            }
            Message::SetClickfinger(v) => {
                self.state.clickfinger = v;
                self.record_io(self.state.save_windows_and_pointer());
            }

            // --- System actions ---
            Message::RunApply => {
                self.busy = true;
                self.confirm_revert = false;
                self.status_message = Some(("Applying Subtract defaults…".into(), false));
                return Task::perform(run_helper("subtract-apply"), |res| {
                    cosmic::Action::App(Message::ActionFinished(res))
                });
            }
            Message::RunHidpi => {
                self.busy = true;
                self.status_message = Some(("Checking Parallels Retina HiDPI…".into(), false));
                return Task::perform(run_helper("subtract-hidpi"), |res| {
                    cosmic::Action::App(Message::ActionFinished(res))
                });
            }
            Message::ArmRevert => {
                self.confirm_revert = true;
            }
            Message::CancelRevert => {
                self.confirm_revert = false;
            }
            Message::ConfirmRevert => {
                self.busy = true;
                self.confirm_revert = false;
                self.status_message = Some(("Reverting to pre-Subtract COSMIC config…".into(), false));
                return Task::perform(run_helper("subtract-revert"), |res| {
                    cosmic::Action::App(Message::ActionFinished(res))
                });
            }
            Message::ActionFinished(res) => {
                self.busy = false;
                self.reload_state();
                match res {
                    Ok(msg) => self.status_message = Some((msg, false)),
                    Err(err) => self.status_message = Some((err, true)),
                }
            }
            Message::OpenCosmicSettings(page) => {
                if let Err(err) = Command::new("cosmic-settings").arg(page).spawn() {
                    self.status_message = Some((
                        format!("Could not launch cosmic-settings {page}: {err}"),
                        true,
                    ));
                }
            }
            Message::ReloadFromDisk => {
                self.reload_state();
                self.status_message = Some(("Reloaded live COSMIC configuration.".into(), false));
            }
            Message::ToggleAbout => {
                self.core.window.show_context = !self.core.window.show_context;
            }
            Message::LaunchUrl(url) => {
                let _ = Command::new("xdg-open").arg(url).spawn();
            }
        }

        Task::none()
    }

    fn view(&self) -> Element<'_, Self::Message> {
        let spacing = cosmic::theme::spacing();
        let page = self.active_page;

        let page_content: Element<'_, Message> = match page {
            Page::Appearance => self.view_appearance(),
            Page::Glass => self.view_glass(),
            Page::PanelDock => self.view_panel_dock(),
            Page::WindowsPointer => self.view_windows_pointer(),
            Page::System => self.view_system(),
        };

        // Clean macOS/Linear left sidebar — no hamburger button, aligned with the settings panels
        let mut nav_col = widget::column::with_capacity(Page::ALL.len())
            .spacing(4)
            .width(Length::Fill);

        for &item in Page::ALL {
            let active = item == page;
            let row_content = widget::row::with_capacity(2)
                .spacing(10)
                .align_y(Alignment::Center)
                .push(icon::from_name(item.icon_name()).size(16))
                .push(widget::text::body(item.title()));

            let nav_btn = button::custom(row_content)
                .width(Length::Fill)
                .padding([10, 14])
                .on_press(Message::SelectPage(item))
                .class(cosmic::theme::Button::Custom {
                    active: Box::new(move |_focused, theme| {
                        let c = theme.cosmic();
                        let mut s = button::Style::new();
                        s.border_radius = c.corner_radii.radius_s.into();
                        let fg: Color = c.on_bg_color().into();
                        s.text_color = Some(fg);
                        s.icon_color = Some(fg);
                        if active {
                            s.background = Some(Background::Color(if c.is_dark {
                                Color::from_rgba(1.0, 1.0, 1.0, 0.11)
                            } else {
                                Color::from_rgba(0.0, 0.0, 0.0, 0.08)
                            }));
                        }
                        s
                    }),
                    disabled: Box::new(|_theme| button::Style::new()),
                    hovered: Box::new(move |_focused, theme| {
                        let c = theme.cosmic();
                        let mut s = button::Style::new();
                        s.border_radius = c.corner_radii.radius_s.into();
                        let fg: Color = c.on_bg_color().into();
                        s.text_color = Some(fg);
                        s.icon_color = Some(fg);
                        s.background = Some(Background::Color(if c.is_dark {
                            Color::from_rgba(1.0, 1.0, 1.0, if active { 0.13 } else { 0.06 })
                        } else {
                            Color::from_rgba(0.0, 0.0, 0.0, if active { 0.10 } else { 0.05 })
                        }));
                        s
                    }),
                    pressed: Box::new(|_focused, theme| {
                        let c = theme.cosmic();
                        let mut s = button::Style::new();
                        s.border_radius = c.corner_radii.radius_s.into();
                        let fg: Color = c.on_bg_color().into();
                        s.text_color = Some(fg);
                        s.icon_color = Some(fg);
                        s.background = Some(Background::Color(if c.is_dark {
                            Color::from_rgba(1.0, 1.0, 1.0, 0.16)
                        } else {
                            Color::from_rgba(0.0, 0.0, 0.0, 0.12)
                        }));
                        s
                    }),
                });
            nav_col = nav_col.push(nav_btn);
        }

        // Top padding aligns the sidebar items cleanly with the top of the settings panels
        let sidebar = widget::container(nav_col)
            .width(Length::Fixed(218.0))
            .height(Length::Fill)
            .padding([spacing.space_m, 12, spacing.space_m, 14]);

        let divider = widget::container(widget::space::vertical().width(Length::Fixed(1.0)))
            .width(Length::Fixed(1.0))
            .height(Length::Fill)
            .class(cosmic::theme::Container::custom(|theme| {
                let is_dark = theme.cosmic().is_dark;
                widget::container::Style {
                    background: Some(Background::Color(if is_dark {
                        Color::from_rgba(1.0, 1.0, 1.0, 0.07)
                    } else {
                        Color::from_rgba(0.0, 0.0, 0.0, 0.07)
                    })),
                    ..Default::default()
                }
            }));

        let mut col = widget::column::with_capacity(2).spacing(spacing.space_m);
        if let Some((msg, is_err)) = &self.status_message {
            let banner_text = if *is_err {
                widget::text::body(format!("Error: {msg}"))
            } else {
                widget::text::body(msg)
            };
            col = col.push(
                widget::container(banner_text)
                    .padding([spacing.space_xs, spacing.space_s])
                    .width(Length::Fill)
                    .class(cosmic::theme::Container::Card),
            );
        }
        col = col.push(page_content);

        let centered = widget::container(col)
            .max_width(720.0)
            .width(Length::Fill)
            .padding([spacing.space_m, spacing.space_l]);

        let content_pane = widget::scrollable(
            widget::container(centered)
                .width(Length::Fill)
                .center_x(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill);

        widget::row::with_capacity(3)
            .width(Length::Fill)
            .height(Length::Fill)
            .push(sidebar)
            .push(divider)
            .push(content_pane)
            .into()
    }
}

impl SubtractSettings {
    fn update_title(&mut self) -> Task<cosmic::Action<Message>> {
        let title = format!("Subtract Settings — {}", self.active_page.title());
        if let Some(id) = self.core.main_window_id() {
            self.set_window_title(title, id)
        } else {
            Task::none()
        }
    }

    fn reload_state(&mut self) {
        self.state = SubtractState::load();
        self.icon_theme_labels = self.state.available_icon_themes.clone();
    }

    fn record_io(&mut self, res: std::io::Result<()>) {
        if let Err(err) = res {
            self.status_message = Some((format!("Failed to write COSMIC config: {err}"), true));
        } else {
            self.status_message = None;
        }
    }

    fn page_header<'a>(&self, title: &'a str, subtitle: &'a str) -> Element<'a, Message> {
        widget::column::with_capacity(2)
            .spacing(4)
            .push(widget::text::title2(title))
            .push(widget::text::caption(subtitle))
            .into()
    }

    fn view_appearance(&self) -> Element<'_, Message> {
        let icon_idx = self
            .icon_theme_labels
            .iter()
            .position(|t| t == &self.state.icon_theme);
        let corner_idx = CornerStyle::ALL
            .iter()
            .position(|c| *c == self.state.corner_style);

        let mode_row = widget::row::with_capacity(2)
            .spacing(8)
            .push(if !self.state.is_dark {
                widget::button::suggested("Subtract Paper")
                    .on_press(Message::SetDarkMode(false))
            } else {
                widget::button::standard("Subtract Paper")
                    .on_press(Message::SetDarkMode(false))
            })
            .push(if self.state.is_dark {
                widget::button::suggested("Subtract Stone")
                    .on_press(Message::SetDarkMode(true))
            } else {
                widget::button::standard("Subtract Stone")
                    .on_press(Message::SetDarkMode(true))
            });

        let theme_section = subtract_section()
            .title("Palette & Mode")
            .add(
                settings::item::builder("Active Theme")
                    .description("Paper (warm cotton light) or Architectural Stone (dark)")
                    .control(mode_row),
            )
            .add(
                settings::item::builder("Auto-switch by time of day")
                    .description("Let COSMIC alternate between Paper and Stone automatically")
                    .toggler(self.state.auto_switch, Message::SetAutoSwitch),
            )
            .add(
                settings::item::builder("Sync Subtract wallpaper with mode")
                    .description("Switch between cotton-paper and stone wallpapers automatically")
                    .toggler(self.state.sync_subtract_wallpaper, Message::SetSyncWallpaper),
            );

        let style_section = subtract_section()
            .title("Icons & Geometry")
            .add(
                settings::item::builder("Icon Theme")
                    .description("Applied to both Paper and Stone themes")
                    .control(widget::dropdown(
                        &self.icon_theme_labels,
                        icon_idx,
                        Message::SelectIconTheme,
                    )),
            )
            .add(
                settings::item::builder("Corner Radii")
                    .description("Controls window, card, and button roundness")
                    .control(widget::dropdown(
                        &self.corner_labels,
                        corner_idx,
                        Message::SelectCornerStyle,
                    )),
            )
            .add(
                settings::item::builder("Style GTK & Qt apps to match")
                    .description("Exports Subtract Paper/Stone palette to GTK3/GTK4/Qt6 apps")
                    .toggler(self.state.apply_theme_global, Message::SetApplyThemeGlobal),
            );

        let cosmic_link = subtract_section()
            .title("COSMIC Appearance")
            .add(
                settings::item::builder("Theme Bundles, Fonts & Accent Colors")
                    .description("Open built-in COSMIC Settings for fine-grained palette editing")
                    .control(
                        widget::button::standard("Open Appearance")
                            .on_press(Message::OpenCosmicSettings("appearance")),
                    ),
            );

        settings::view_column(vec![
            self.page_header(
                "Appearance",
                "Monochrome paper & architectural stone surfaces with live COSMIC sync.",
            ),
            theme_section.into(),
            style_section.into(),
            cosmic_link.into(),
        ])
        .into()
    }

    fn view_glass(&self) -> Element<'_, Message> {
        let strength_idx = FrostedStrength::ALL
            .iter()
            .position(|s| *s == self.state.frosted_strength);

        let look = self.state.surface_look();
        let look_row = widget::row::with_capacity(2)
            .spacing(8)
            .push(if look == SurfaceLook::Flat {
                widget::button::suggested("Flat (Linear / Vercel)")
                    .on_press(Message::SetSurfaceLook(SurfaceLook::Flat))
            } else {
                widget::button::standard("Flat (Linear / Vercel)")
                    .on_press(Message::SetSurfaceLook(SurfaceLook::Flat))
            })
            .push(if look == SurfaceLook::LiquidGlass {
                widget::button::suggested("Liquid Glass (Tahoe)")
                    .on_press(Message::SetSurfaceLook(SurfaceLook::LiquidGlass))
            } else {
                widget::button::standard("Liquid Glass (Tahoe)")
                    .on_press(Message::SetSurfaceLook(SurfaceLook::LiquidGlass))
            });

        let win_pct = format!("{}%", (self.state.window_glass_opacity * 100.0).round() as i32);
        let panel_pct = format!("{}%", (self.state.panel_opacity * 100.0).round() as i32);
        let dock_pct = format!("{}%", (self.state.dock_opacity * 100.0).round() as i32);

        let look_section = subtract_section()
            .title("Surface Aesthetic")
            .add(
                settings::item::builder("Surface Style")
                    .description("Switch instantly between crisp Linear/Vercel flat surfaces and translucent Liquid Glass")
                    .control(look_row),
            )
            .add(
                settings::item::builder("Window Glass Opacity")
                    .description("Lower values let more wallpaper blur through COSMIC windows & popovers")
                    .control(
                        widget::row::with_capacity(2)
                            .spacing(12)
                            .align_y(Alignment::Center)
                            .push(
                                widget::slider(
                                    0.20..=0.95,
                                    self.state.window_glass_opacity,
                                    Message::SetWindowGlassOpacity,
                                )
                                .step(0.02_f32)
                                .width(180),
                            )
                            .push(widget::text::body(win_pct).width(44)),
                    ),
            );

        let frosted_section = subtract_section()
            .title("Frosted Blur")
            .add(
                settings::item::builder("Blur Strength")
                    .description("COSMIC Theme v2 frosted backdrop intensity")
                    .control(widget::dropdown(
                        &self.frosted_labels,
                        strength_idx,
                        Message::SelectFrostedStrength,
                    )),
            )
            .add(
                settings::item::builder("Frosted Windows")
                    .description("Translucent glass backgrounds on native COSMIC windows")
                    .toggler(self.state.frosted_windows, Message::SetFrostedWindows),
            )
            .add(
                settings::item::builder("Frosted Top Bar & Dock")
                    .description("Blur desktop and windows behind panels")
                    .toggler(self.state.frosted_panel, Message::SetFrostedPanel),
            )
            .add(
                settings::item::builder("Frosted Applet Popups")
                    .description("Blur menus for Audio, Network, Calendar, and Power")
                    .toggler(self.state.frosted_applets, Message::SetFrostedApplets),
            )
            .add(
                settings::item::builder("Frosted System UI")
                    .description("Launcher, App Library, OSD, and notifications")
                    .toggler(
                        self.state.frosted_system_interface,
                        Message::SetFrostedSystemUi,
                    ),
            )
            .add(
                settings::item::builder("Frost Maximized Windows")
                    .description("Off by default for distraction-free reading in maximized apps")
                    .toggler(
                        self.state.frosted_maximized_apps,
                        Message::SetFrostedMaximized,
                    ),
            );

        let opacity_section = subtract_section()
            .title("Panel & Dock Translucency")
            .add(
                settings::item::builder("Top Menu Bar Opacity")
                    .description("0% for floating transparent Tahoe bar; 96% for flat")
                    .control(
                        widget::row::with_capacity(2)
                            .spacing(12)
                            .align_y(Alignment::Center)
                            .push(
                                widget::slider(
                                    0.00..=1.00,
                                    self.state.panel_opacity,
                                    Message::SetPanelOpacity,
                                )
                                .step(0.02_f32)
                                .width(180),
                            )
                            .push(widget::text::body(panel_pct).width(44)),
                    ),
            )
            .add(
                settings::item::builder("Floating Dock Opacity")
                    .description("14% for sheer Liquid Glass shelf; 92% for flat")
                    .control(
                        widget::row::with_capacity(2)
                            .spacing(12)
                            .align_y(Alignment::Center)
                            .push(
                                widget::slider(
                                    0.00..=1.00,
                                    self.state.dock_opacity,
                                    Message::SetDockOpacity,
                                )
                                .step(0.02_f32)
                                .width(180),
                            )
                            .push(widget::text::body(dock_pct).width(44)),
                    ),
            )
            .add(
                settings::item::builder("Frosted Light Dock Tint")
                    .description("Use airy translucent white glass behind dock icons (MacTahoe style)")
                    .toggler(self.state.dock_light_glass, Message::SetDockLightGlass),
            );

        settings::view_column(vec![
            self.page_header(
                "Glass & Surfaces",
                "Toggle between Flat (Linear / Vercel) and translucent Liquid Glass.",
            ),
            look_section.into(),
            opacity_section.into(),
            frosted_section.into(),
        ])
        .into()
    }

    fn view_panel_dock(&self) -> Element<'_, Message> {
        let panel_size_idx = PanelSize::PANEL_SIZES
            .iter()
            .position(|s| *s == self.state.panel_size);
        let panel_autohide_idx = AutoHideMode::ALL
            .iter()
            .position(|m| *m == self.state.panel_autohide);
        let clock_idx = ClockPosition::ALL
            .iter()
            .position(|p| *p == self.state.clock_position);
        let dock_size_idx = PanelSize::ALL
            .iter()
            .position(|s| *s == self.state.dock_size);
        let dock_autohide_idx = AutoHideMode::ALL
            .iter()
            .position(|m| *m == self.state.dock_autohide);

        let panel_section = subtract_section()
            .title("Top Menu Bar")
            .add(
                settings::item::builder("Bar Height")
                    .description("Subtract default: Extra Small (XS)")
                    .control(widget::dropdown(
                        &self.panel_size_labels,
                        panel_size_idx,
                        Message::SelectPanelSize,
                    )),
            )
            .add(
                settings::item::builder("Clock Position")
                    .description("Preserves your custom top-bar applets")
                    .control(widget::dropdown(
                        &self.clock_labels,
                        clock_idx,
                        Message::SelectClockPosition,
                    )),
            )
            .add(
                settings::item::builder("Visibility")
                    .description("Always visible, smart hide on overlap, or auto-hide")
                    .control(widget::dropdown(
                        &self.autohide_labels,
                        panel_autohide_idx,
                        Message::SelectPanelAutohide,
                    )),
            );

        let mut dock_section = subtract_section()
            .title("Dock")
            .add(
                settings::item::builder("Dock Size")
                    .description("Includes Extra Large (XL), XXL (68px Mac Dock), and Jumbo (84px)")
                    .control(widget::dropdown(
                        &self.dock_size_labels,
                        dock_size_idx,
                        Message::SelectDockSize,
                    )),
            )
            .add(
                settings::item::builder("Icon Spacing")
                    .description("0px pulls dock icons tight together (macOS-style); higher adds breathing room")
                    .control(
                        widget::row::with_capacity(2)
                            .spacing(12)
                            .align_y(Alignment::Center)
                            .push(
                                widget::slider(
                                    0..=12,
                                    self.state.dock_spacing,
                                    Message::SetDockSpacing,
                                )
                                .width(160),
                            )
                            .push(
                                widget::text::body(format!("{}px", self.state.dock_spacing))
                                    .width(40),
                            ),
                    ),
            )
            .add(
                settings::item::builder("Floating Glass Dock")
                    .description("Detached rounded pill instead of full-width edge bar")
                    .toggler(self.state.dock_floating, Message::SetDockFloating),
            );

        if self.state.dock_floating {
            dock_section = dock_section
                .add(
                    settings::item::builder("Floating Margin")
                        .description("Gap between dock and bottom screen edge (default: 6px)")
                        .control(
                            widget::row::with_capacity(2)
                                .spacing(12)
                                .align_y(Alignment::Center)
                                .push(
                                    widget::slider(
                                        0..=16,
                                        self.state.dock_margin,
                                        Message::SetDockMargin,
                                    )
                                    .width(160),
                                )
                                .push(
                                    widget::text::body(format!("{}px", self.state.dock_margin))
                                        .width(40),
                                ),
                        ),
                )
                .add(
                    settings::item::builder("Dock Corner Radius")
                        .description("Pill roundness override (default: 14px)")
                        .control(
                            widget::row::with_capacity(2)
                                .spacing(12)
                                .align_y(Alignment::Center)
                                .push(
                                    widget::slider(
                                        0..=24,
                                        self.state.dock_radius,
                                        Message::SetDockRadius,
                                    )
                                    .width(160),
                                )
                                .push(
                                    widget::text::body(format!("{}px", self.state.dock_radius))
                                        .width(40),
                                ),
                        ),
                );
        }

        dock_section = dock_section.add(
            settings::item::builder("Visibility")
                .description("Smart hide on overlap reclaims space when windows approach")
                .control(widget::dropdown(
                    &self.autohide_labels,
                    dock_autohide_idx,
                    Message::SelectDockAutohide,
                )),
        );

        let advanced_links = subtract_section()
            .title("Applet Management")
            .add(
                settings::item::builder("Customize Panel & Dock Applets")
                    .description("Reorder individual applets in COSMIC Settings")
                    .control(
                        widget::row::with_capacity(2)
                            .spacing(8)
                            .push(
                                widget::button::standard("Panel")
                                    .on_press(Message::OpenCosmicSettings("panel")),
                            )
                            .push(
                                widget::button::standard("Dock")
                                    .on_press(Message::OpenCosmicSettings("dock")),
                            ),
                    ),
            );

        settings::view_column(vec![
            self.page_header(
                "Panel & Dock",
                "Deduplicated top menu bar and compact floating glass dock.",
            ),
            panel_section.into(),
            dock_section.into(),
            advanced_links.into(),
        ])
        .into()
    }

    fn view_windows_pointer(&self) -> Element<'_, Message> {
        let header_idx = DensityOption::ALL
            .iter()
            .position(|d| *d == self.state.header_size);
        let density_idx = DensityOption::ALL
            .iter()
            .position(|d| *d == self.state.interface_density);

        let wm_section = subtract_section()
            .title("Window Behavior")
            .add(
                settings::item::builder("Auto-tiling")
                    .description("Off for pointer-first floating windows (Subtract default)")
                    .toggler(self.state.autotile, Message::SetAutotile),
            )
            .add(
                settings::item::builder("Active Window Border Hint")
                    .description("Off (0px) for clean frameless glass surfaces")
                    .toggler(self.state.active_hint, Message::SetActiveHint),
            )
            .add(
                settings::item::builder("Focus Follows Cursor")
                    .description("Off for click-to-focus macOS-style window activation")
                    .toggler(
                        self.state.focus_follows_cursor,
                        Message::SetFocusFollowsCursor,
                    ),
            );

        let chrome_section = subtract_section()
            .title("Titlebars & Density")
            .add(
                settings::item::builder("Window Controls Style")
                    .description("Left macOS traffic lights (for Subtract apps + GTK/Chrome/Firefox) or stock COSMIC right controls")
                    .control(widget::dropdown(
                        &self.window_controls_labels,
                        WindowControlsStyle::ALL
                            .iter()
                            .position(|s| *s == self.state.window_controls_style),
                        Message::SelectWindowControlsStyle,
                    )),
            )
            .add(
                settings::item::builder("Titlebar Size")
                    .description("Compact keeps window chrome slim and uncluttered")
                    .control(widget::dropdown(
                        &self.density_labels,
                        header_idx,
                        Message::SelectHeaderSize,
                    )),
            )
            .add(
                settings::item::builder("Interface Density")
                    .description("Overall widget spacing across native COSMIC apps")
                    .control(widget::dropdown(
                        &self.density_labels,
                        density_idx,
                        Message::SelectInterfaceDensity,
                    )),
            )
            .add(
                settings::item::builder("Show Minimize Button")
                    .description("Keep minimize accessible in every window titlebar")
                    .toggler(self.state.show_minimize, Message::SetShowMinimize),
            )
            .add(
                settings::item::builder("Show Maximize Button")
                    .description("Keep maximize accessible in every window titlebar")
                    .toggler(self.state.show_maximize, Message::SetShowMaximize),
            );

        let touchpad_section = subtract_section()
            .title("Touchpad (Pointer-First)")
            .add(
                settings::item::builder("Natural Scrolling")
                    .description("Content tracks finger direction (two-finger scroll)")
                    .toggler(self.state.natural_scroll, Message::SetNaturalScroll),
            )
            .add(
                settings::item::builder("Tap to Click")
                    .description("Single-finger tap clicks without pressing down")
                    .toggler(self.state.tap_to_click, Message::SetTapToClick),
            )
            .add(
                settings::item::builder("Clickfinger Right-Click")
                    .description("Two-finger click anywhere on trackpad for secondary click")
                    .toggler(self.state.clickfinger, Message::SetClickfinger),
            );

        settings::view_column(vec![
            self.page_header(
                "Windows & Pointer",
                "Floating windows, compact titlebars, and natural trackpad ergonomics.",
            ),
            wm_section.into(),
            chrome_section.into(),
            touchpad_section.into(),
        ])
        .into()
    }

    fn view_system(&self) -> Element<'_, Message> {
        let mode_label = if self.state.is_dark {
            "Subtract Stone (Dark)"
        } else {
            "Subtract Paper (Light)"
        };
        let backup_label = if self.state.has_backup {
            "Saved (~/.config/subtract-backups/initial)"
        } else {
            "No initial backup recorded yet"
        };

        let status_section = subtract_section()
            .title("Environment")
            .add(settings::item::builder("Active Palette").control(widget::text::body(mode_label)))
            .add(
                settings::item::builder("Pre-Subtract Backup")
                    .control(widget::text::body(backup_label)),
            )
            .add(
                settings::item::builder("Sync with Disk")
                    .description("Re-read ~/.config/cosmic if edited externally")
                    .control(
                        widget::button::standard("Reload").on_press(Message::ReloadFromDisk),
                    ),
            );

        let mut helpers = subtract_section().title("Subtract Helpers").add(
            settings::item::builder("Re-apply Subtract Defaults")
                .description("Runs subtract-apply to restore curated theme, glass, and layout defaults")
                .control(if self.busy {
                    widget::button::suggested("Applying…")
                } else {
                    widget::button::suggested("Apply Defaults").on_press(Message::RunApply)
                }),
        );

        if self.state.is_parallels {
            helpers = helpers.add(
                settings::item::builder("Parallels 2x Retina HiDPI")
                    .description("Runs subtract-hidpi to lock 1:1 Retina scaling on Virtual-1")
                    .control(if self.busy {
                        widget::button::standard("Running…")
                    } else {
                        widget::button::standard("Apply 2x Retina").on_press(Message::RunHidpi)
                    }),
            );
        }

        let revert_control: Element<'_, Message> = if self.confirm_revert {
            widget::row::with_capacity(2)
                .spacing(8)
                .push(widget::button::standard("Cancel").on_press(Message::CancelRevert))
                .push(widget::button::destructive("Confirm Revert").on_press(Message::ConfirmRevert))
                .into()
        } else if self.state.has_backup && !self.busy {
            widget::button::destructive("Revert to Stock COSMIC")
                .on_press(Message::ArmRevert)
                .into()
        } else {
            widget::button::destructive("Revert to Stock COSMIC").into()
        };

        let recovery_section = subtract_section().title("Recovery").add(
            settings::item::builder("Restore Pre-Subtract COSMIC Config")
                .description(
                    "Runs subtract-revert using your initial backup. Log out and back in for full refresh.",
                )
                .control(revert_control),
        );

        settings::view_column(vec![
            self.page_header(
                "System & Reset",
                "Manage Subtract defaults, Parallels HiDPI, and safe rollback.",
            ),
            status_section.into(),
            helpers.into(),
            recovery_section.into(),
        ])
        .into()
    }
}

async fn run_helper(bin_name: &str) -> Result<String, String> {
    // Prefer installed /usr/bin/<bin>, fall back to repo bin/ next to the binary
    let candidate = if std::path::Path::new(&format!("/usr/bin/{bin_name}")).is_file() {
        format!("/usr/bin/{bin_name}")
    } else if let Ok(exe) = std::env::current_exe()
        && let Some(repo_bin) = exe
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .map(|root| root.join("bin").join(bin_name))
        && repo_bin.is_file()
    {
        repo_bin.to_string_lossy().into_owned()
    } else {
        bin_name.to_string()
    };

    let output = tokio::process::Command::new(&candidate)
        .output()
        .await
        .map_err(|e| format!("Failed to run {candidate}: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if output.status.success() {
        let last_line = stdout
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("Completed successfully.")
            .to_string();
        Ok(last_line)
    } else {
        let err = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("{bin_name} exited with status {}", output.status)
        };
        Err(err)
    }
}

fn subtract_section<'a>() -> settings::Section<'a, Message> {
    // Symmetric generous vertical & horizontal padding inside every settings group card
    settings::section::with_column(
        widget::list_column()
            .list_item_padding([18, 22])
            .divider_padding(22),
    )
}

fn traffic_dot(
    base: Color,
    hover: Color,
    pressed: Color,
    mono_idle: bool,
    msg: Message,
) -> Element<'static, Message> {
    let dot_style = move |bg: Color, border_alpha: f32, is_dark: bool| -> button::Style {
        let mut s = button::Style::new();
        s.background = Some(Background::Color(bg));
        s.border_radius = 999.0.into();
        s.border_width = 0.75;
        s.border_color = if is_dark {
            Color::from_rgba(1.0, 1.0, 1.0, border_alpha * 0.45)
        } else {
            Color::from_rgba(0.0, 0.0, 0.0, border_alpha)
        };
        s
    };

    button::custom(
        widget::space::horizontal()
            .width(Length::Fixed(13.0))
            .height(Length::Fixed(13.0)),
    )
    .padding(0)
    .width(Length::Fixed(13.0))
    .height(Length::Fixed(13.0))
    .on_press(msg)
    .class(cosmic::theme::Button::Custom {
        active: Box::new(move |_focused, theme| {
            let is_dark = theme.cosmic().is_dark;
            let fill = if mono_idle {
                if is_dark {
                    Color::from_rgba(0.96, 0.96, 0.94, 0.26)
                } else {
                    Color::from_rgba(0.09, 0.09, 0.09, 0.18)
                }
            } else {
                base
            };
            dot_style(fill, if mono_idle { 0.14 } else { 0.22 }, is_dark)
        }),
        disabled: Box::new(move |theme| {
            let is_dark = theme.cosmic().is_dark;
            let fill = if is_dark {
                Color::from_rgba(0.96, 0.96, 0.94, 0.16)
            } else {
                Color::from_rgba(0.09, 0.09, 0.09, 0.12)
            };
            dot_style(fill, 0.10, is_dark)
        }),
        hovered: Box::new(move |_focused, theme| dot_style(hover, 0.28, theme.cosmic().is_dark)),
        pressed: Box::new(move |_focused, theme| dot_style(pressed, 0.34, theme.cosmic().is_dark)),
    })
    .into()
}
