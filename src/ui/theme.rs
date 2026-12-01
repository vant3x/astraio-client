use iced::widget::{
    button, container, pick_list, rule, scrollable, text, text_editor, text_input, toggler,
};
use iced::{Color, Theme};
use iced_aw::style::{tab_bar, Status as TabStatus};

// ── Modern Color Palette ─────────────────────────────────────────────

#[allow(dead_code)]
pub struct ThemeColors;

#[allow(dead_code)]
impl ThemeColors {
    // Background layers
    pub const BG_DARK: Color = Color::from_rgb(0.10, 0.10, 0.14);
    pub const BG_MEDIUM: Color = Color::from_rgb(0.13, 0.13, 0.17);
    pub const BG_LIGHT: Color = Color::from_rgb(0.16, 0.16, 0.20);
    pub const BG_HOVER: Color = Color::from_rgb(0.19, 0.19, 0.24);
    pub const BG_ACTIVE: Color = Color::from_rgb(0.22, 0.22, 0.28);

    // Text
    pub const TEXT_PRIMARY: Color = Color::from_rgb(0.92, 0.92, 0.94);
    pub const TEXT_SECONDARY: Color = Color::from_rgb(0.65, 0.65, 0.70);
    pub const TEXT_MUTED: Color = Color::from_rgb(0.45, 0.45, 0.50);
    pub const TEXT_DIM: Color = Color::from_rgb(0.35, 0.35, 0.40);

    // Borders
    pub const BORDER: Color = Color::from_rgb(0.22, 0.22, 0.28);
    pub const BORDER_LIGHT: Color = Color::from_rgb(0.28, 0.28, 0.34);
    pub const BORDER_FOCUS: Color = Color::from_rgb(0.55, 0.36, 0.85);

    // Accent (purple to match app branding)
    pub const ACCENT: Color = Color::from_rgb(0.55, 0.36, 0.85);
    pub const ACCENT_HOVER: Color = Color::from_rgb(0.63, 0.44, 0.90);
    pub const ACCENT_DIM: Color = Color::from_rgb(0.38, 0.25, 0.60);

    // Semantic
    pub const SUCCESS: Color = Color::from_rgb(0.20, 0.72, 0.40);
    pub const SUCCESS_DIM: Color = Color::from_rgb(0.15, 0.50, 0.30);
    pub const WARNING: Color = Color::from_rgb(0.95, 0.75, 0.15);
    pub const WARNING_DIM: Color = Color::from_rgb(0.70, 0.55, 0.10);
    pub const ERROR: Color = Color::from_rgb(0.90, 0.30, 0.30);
    pub const ERROR_DIM: Color = Color::from_rgb(0.65, 0.20, 0.20);
    pub const INFO: Color = Color::from_rgb(0.30, 0.60, 0.95);
    pub const INFO_DIM: Color = Color::from_rgb(0.20, 0.40, 0.70);

    // AI Chat
    pub const AI_BUBBLE_USER: Color = Color::from_rgb(0.22, 0.20, 0.38);
    pub const AI_BUBBLE_USER_HOVER: Color = Color::from_rgb(0.28, 0.25, 0.44);

    // Special
    pub const PURPLE: Color = Color::from_rgb(0.60, 0.40, 0.85);
    pub const PINK: Color = Color::from_rgb(0.85, 0.35, 0.60);
    pub const CYAN: Color = Color::from_rgb(0.20, 0.75, 0.85);
    pub const ORANGE: Color = Color::from_rgb(0.95, 0.55, 0.15);
}

// ── Theme-aware palette ──────────────────────────────────────────────

/// Semantic colors resolved for the active iced theme.
///
/// Views that cannot use `iced`'s default widget styles (panels, trees,
/// badges, custom text inputs) should call [`palette`] and use these
/// fields instead of the dark-only [`ThemeColors`] constants.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub dark: bool,

    pub bg_dark: Color,
    pub bg_medium: Color,
    pub bg_light: Color,
    pub bg_hover: Color,
    pub bg_active: Color,

    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub text_dim: Color,

    pub border: Color,
    pub border_light: Color,
    pub border_focus: Color,

    pub accent: Color,
    pub accent_hover: Color,
    pub accent_dim: Color,

    pub success: Color,
    pub success_dim: Color,
    pub warning: Color,
    pub warning_dim: Color,
    pub warning_bg: Color,
    pub error: Color,
    pub error_dim: Color,
    pub info: Color,
    pub info_dim: Color,

    pub ai_bubble_user: Color,
    pub ai_bubble_user_hover: Color,

    pub purple: Color,
    pub pink: Color,
    pub cyan: Color,
    pub cyan_dim: Color,
    pub orange: Color,
    pub orange_dim: Color,
}

impl ThemePalette {
    fn dark() -> Self {
        Self {
            dark: true,
            bg_dark: ThemeColors::BG_DARK,
            bg_medium: ThemeColors::BG_MEDIUM,
            bg_light: ThemeColors::BG_LIGHT,
            bg_hover: ThemeColors::BG_HOVER,
            bg_active: ThemeColors::BG_ACTIVE,
            text_primary: ThemeColors::TEXT_PRIMARY,
            text_secondary: ThemeColors::TEXT_SECONDARY,
            text_muted: Color::from_rgb(0.62, 0.62, 0.68),
            text_dim: Color::from_rgb(0.54, 0.54, 0.61),
            border: ThemeColors::BORDER,
            border_light: ThemeColors::BORDER_LIGHT,
            border_focus: ThemeColors::BORDER_FOCUS,
            accent: ThemeColors::ACCENT,
            accent_hover: ThemeColors::ACCENT_HOVER,
            accent_dim: ThemeColors::ACCENT_DIM,
            success: ThemeColors::SUCCESS,
            success_dim: ThemeColors::SUCCESS_DIM,
            warning: ThemeColors::WARNING,
            warning_dim: ThemeColors::WARNING_DIM,
            warning_bg: Color::from_rgb(0.20, 0.16, 0.06),
            error: ThemeColors::ERROR,
            error_dim: ThemeColors::ERROR_DIM,
            info: ThemeColors::INFO,
            info_dim: ThemeColors::INFO_DIM,
            ai_bubble_user: ThemeColors::AI_BUBBLE_USER,
            ai_bubble_user_hover: ThemeColors::AI_BUBBLE_USER_HOVER,
            purple: ThemeColors::PURPLE,
            pink: ThemeColors::PINK,
            cyan: ThemeColors::CYAN,
            cyan_dim: Color::from_rgb(0.10, 0.20, 0.25),
            orange: ThemeColors::ORANGE,
            orange_dim: Color::from_rgb(0.25, 0.18, 0.08),
        }
    }

    fn light() -> Self {
        Self {
            dark: false,
            bg_dark: Color::from_rgb(0.957, 0.957, 0.969),
            bg_medium: Color::from_rgb(1.0, 1.0, 1.0),
            bg_light: Color::from_rgb(0.925, 0.925, 0.945),
            bg_hover: Color::from_rgb(0.894, 0.894, 0.922),
            bg_active: Color::from_rgb(0.863, 0.863, 0.898),
            text_primary: Color::from_rgb(0.110, 0.110, 0.133),
            text_secondary: Color::from_rgb(0.306, 0.306, 0.349),
            text_muted: Color::from_rgb(0.431, 0.431, 0.478),
            text_dim: Color::from_rgb(0.592, 0.592, 0.639),
            border: Color::from_rgb(0.839, 0.839, 0.871),
            border_light: Color::from_rgb(0.769, 0.769, 0.808),
            border_focus: Color::from_rgb(0.427, 0.231, 0.820),
            accent: Color::from_rgb(0.427, 0.231, 0.820),
            accent_hover: Color::from_rgb(0.486, 0.290, 0.871),
            accent_dim: Color::from_rgb(0.863, 0.824, 0.961),
            success: Color::from_rgb(0.090, 0.522, 0.239),
            success_dim: Color::from_rgb(0.863, 0.953, 0.894),
            warning: Color::from_rgb(0.698, 0.416, 0.0),
            warning_dim: Color::from_rgb(0.988, 0.937, 0.839),
            warning_bg: Color::from_rgb(0.992, 0.953, 0.878),
            error: Color::from_rgb(0.773, 0.188, 0.188),
            error_dim: Color::from_rgb(0.984, 0.878, 0.878),
            info: Color::from_rgb(0.145, 0.388, 0.922),
            info_dim: Color::from_rgb(0.859, 0.906, 0.992),
            ai_bubble_user: Color::from_rgb(0.914, 0.886, 0.984),
            ai_bubble_user_hover: Color::from_rgb(0.882, 0.843, 0.976),
            purple: Color::from_rgb(0.486, 0.227, 0.929),
            pink: Color::from_rgb(0.753, 0.149, 0.447),
            cyan: Color::from_rgb(0.055, 0.455, 0.565),
            cyan_dim: Color::from_rgb(0.863, 0.949, 0.965),
            orange: Color::from_rgb(0.761, 0.341, 0.047),
            orange_dim: Color::from_rgb(0.992, 0.922, 0.847),
        }
    }

    /// HTTP method color that keeps enough contrast on the active theme.
    pub fn method_color(&self, method: &str) -> Color {
        if self.dark {
            return mix(method_color(method), Color::WHITE, 0.24);
        }
        match method {
            "GET" => Color::from_rgb(0.082, 0.502, 0.239),
            "POST" => Color::from_rgb(0.114, 0.306, 0.847),
            "PUT" => Color::from_rgb(0.761, 0.341, 0.047),
            "PATCH" => Color::from_rgb(0.631, 0.384, 0.027),
            "DELETE" => Color::from_rgb(0.773, 0.188, 0.188),
            "HEAD" => Color::from_rgb(0.353, 0.353, 0.400),
            "OPTIONS" => Color::from_rgb(0.294, 0.361, 0.420),
            _ => Color::from_rgb(0.353, 0.353, 0.400),
        }
    }

    /// Dim background used behind a method badge.
    pub fn method_badge_bg(&self, method: &str) -> Color {
        if self.dark {
            mix(self.bg_dark, self.method_color(method), 0.15)
        } else {
            mix(self.method_color(method), Color::WHITE, 0.90)
        }
    }

    pub fn status_color(&self, status: u16) -> Color {
        if self.dark {
            return mix(status_color(status), Color::WHITE, 0.23);
        }
        match status {
            200..=299 => self.success,
            300..=399 => self.info,
            400..=499 => self.warning,
            500..=599 => self.error,
            _ => self.text_muted,
        }
    }

    /// Dim background used behind a status badge.
    pub fn status_badge_bg(&self, status: u16) -> Color {
        if self.dark {
            mix(self.bg_dark, self.status_color(status), 0.15)
        } else {
            mix(self.status_color(status), Color::WHITE, 0.90)
        }
    }
}

/// Resolves the semantic palette for any iced theme (custom themes included).
pub fn palette(theme: &Theme) -> ThemePalette {
    let bg = theme.palette().background;
    let luminance = 0.2126 * bg.r + 0.7152 * bg.g + 0.0722 * bg.b;
    if luminance < 0.5 {
        ThemePalette::dark()
    } else {
        ThemePalette::light()
    }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

// ── HTTP Method Colors (vibrant, distinguishable) ────────────────────

pub fn method_color(method: &str) -> Color {
    match method {
        "GET" => Color::from_rgb(0.20, 0.72, 0.40),
        "POST" => Color::from_rgb(0.30, 0.55, 0.90),
        "PUT" => Color::from_rgb(0.95, 0.55, 0.15),
        "PATCH" => Color::from_rgb(0.85, 0.65, 0.15),
        "DELETE" => Color::from_rgb(0.90, 0.30, 0.30),
        "HEAD" => Color::from_rgb(0.55, 0.55, 0.60),
        "OPTIONS" => Color::from_rgb(0.45, 0.55, 0.65),
        _ => Color::from_rgb(0.55, 0.55, 0.60),
    }
}

/// Dimmer version of method color for badges/backgrounds
pub fn method_color_dim(method: &str) -> Color {
    match method {
        "GET" => Color::from_rgb(0.12, 0.42, 0.24),
        "POST" => Color::from_rgb(0.15, 0.30, 0.55),
        "PUT" => Color::from_rgb(0.55, 0.32, 0.08),
        "PATCH" => Color::from_rgb(0.50, 0.38, 0.08),
        "DELETE" => Color::from_rgb(0.55, 0.18, 0.18),
        "HEAD" => Color::from_rgb(0.32, 0.32, 0.35),
        "OPTIONS" => Color::from_rgb(0.28, 0.34, 0.40),
        _ => Color::from_rgb(0.32, 0.32, 0.35),
    }
}

// ── HTTP Status Colors ───────────────────────────────────────────────

pub fn status_color(status: u16) -> Color {
    match status {
        200..=299 => Color::from_rgb(0.20, 0.72, 0.40),
        300..=399 => Color::from_rgb(0.30, 0.60, 0.95),
        400..=499 => Color::from_rgb(0.95, 0.75, 0.15),
        500..=599 => Color::from_rgb(0.90, 0.30, 0.30),
        _ => Color::from_rgb(0.55, 0.55, 0.60),
    }
}

pub fn status_color_dim(status: u16) -> Color {
    match status {
        200..=299 => Color::from_rgb(0.12, 0.42, 0.24),
        300..=399 => Color::from_rgb(0.15, 0.35, 0.55),
        400..=499 => Color::from_rgb(0.55, 0.42, 0.08),
        500..=599 => Color::from_rgb(0.55, 0.18, 0.18),
        _ => Color::from_rgb(0.32, 0.32, 0.35),
    }
}

/// Human-readable status label
pub fn status_label(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        422 => "Unprocessable Entity",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "",
    }
}

// ── UI Helper Functions ──────────────────────────────────────────────

/// Method badge background color (dim version for backgrounds)
#[allow(dead_code)]
pub fn method_badge_bg(method: &str) -> Color {
    method_color_dim(method)
}

/// Status badge background color
#[allow(dead_code)]
pub fn status_badge_bg(status: u16) -> Color {
    status_color_dim(status)
}

pub fn surface(theme: &Theme) -> container::Style {
    container::Style::default().background(palette(theme).bg_medium)
}

pub fn chrome(theme: &Theme) -> container::Style {
    container::Style::default().background(palette(theme).bg_dark)
}

pub fn card(theme: &Theme) -> container::Style {
    surface(theme).border(
        iced::Border::default()
            .rounded(8)
            .width(1)
            .color(palette(theme).border),
    )
}

pub fn divider(theme: &Theme) -> rule::Style {
    rule::Style {
        color: palette(theme).border,
        ..rule::default(theme)
    }
}

pub fn muted_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(palette(theme).text_secondary),
    }
}

pub fn notice<'a, Message: 'a>(message: &'a str) -> iced::Element<'a, Message> {
    use iced::widget::{row, text};
    container(
        row![
            iced_fonts::lucide::triangle_alert().size(14),
            text(message).size(12).wrapping(text::Wrapping::WordOrGlyph),
        ]
        .spacing(7)
        .align_y(iced::Alignment::Center),
    )
    .padding([6, 8])
    .style(|theme| {
        let c = palette(theme);
        container::Style::default()
            .background(c.warning_bg)
            .color(c.status_color(400))
            .border(iced::Border::default().rounded(6))
    })
    .into()
}

pub fn empty_state<'a, Message: 'a>(
    icon: impl Into<iced::Element<'a, Message>>,
    title: &'a str,
    detail: &'a str,
) -> iced::Element<'a, Message> {
    use iced::widget::{column, text};
    container(
        column![
            icon.into(),
            text(title).size(14).font(heading_font()),
            text(detail).size(12).align_x(iced::Alignment::Center),
        ]
        .spacing(6)
        .align_x(iced::Alignment::Center),
    )
    .center(iced::Length::Fill)
    .padding(8)
    .style(|theme| container::Style::default().color(palette(theme).text_secondary))
    .into()
}

pub fn panel_scrollbar() -> scrollable::Direction {
    scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(5)
            .scroller_width(5)
            .spacing(5),
    )
}

pub fn toggle(theme: &Theme, status: toggler::Status) -> toggler::Style {
    let c = palette(theme);
    let mut style = toggler::default(theme, status);
    let (background, foreground) = match status {
        toggler::Status::Hovered { is_toggled: true } => (c.accent_hover, Color::WHITE),
        toggler::Status::Active { is_toggled: true } => (c.accent, Color::WHITE),
        toggler::Status::Hovered { is_toggled: false } => (c.bg_active, c.text_primary),
        toggler::Status::Active { is_toggled: false } => (c.bg_light, c.text_secondary),
        toggler::Status::Disabled { .. } => return style,
    };
    style.background = background.into();
    style.foreground = foreground.into();
    style.background_border_width = 1.0;
    style.background_border_color = c.border_light;
    style
}

pub fn heading_font() -> iced::Font {
    iced::Font {
        weight: iced::font::Weight::Semibold,
        ..iced::Font::DEFAULT
    }
}

pub fn secondary_button(theme: &Theme, status: button::Status) -> button::Style {
    let c = palette(theme);
    let (background, text_color) = match status {
        button::Status::Active => (c.bg_medium, c.text_primary),
        button::Status::Hovered => (c.bg_hover, c.text_primary),
        button::Status::Pressed => (c.bg_active, c.text_primary),
        button::Status::Disabled => (c.bg_dark, c.text_dim),
    };
    button::Style {
        background: Some(background.into()),
        text_color,
        border: iced::Border::default().rounded(6).width(1).color(c.border),
        ..Default::default()
    }
}

pub fn action_button(theme: &Theme, status: button::Status) -> button::Style {
    if status == button::Status::Disabled {
        return secondary_button(theme, status);
    }
    let background = match status {
        button::Status::Hovered => Color::from_rgb(0.45, 0.33, 0.84),
        button::Status::Pressed => Color::from_rgb(0.30, 0.21, 0.67),
        _ => Color::from_rgb(0.37, 0.27, 0.76),
    };
    button::Style {
        background: Some(background.into()),
        text_color: Color::WHITE,
        border: iced::Border::default().rounded(6),
        ..Default::default()
    }
}

pub fn selectable_button(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let c = palette(theme);
        let mut style = secondary_button(theme, status);
        if selected {
            style.text_color = if c.dark {
                Color::from_rgb(0.85, 0.78, 1.0)
            } else {
                c.accent
            };
            style.background = Some(mix(c.bg_medium, c.accent, 0.16).into());
            style.border.color = mix(c.border, c.accent, 0.5);
        } else if status == button::Status::Active {
            style.background = None;
            style.border.width = 0.0;
        }
        style
    }
}

pub fn tabs(theme: &Theme, status: TabStatus) -> tab_bar::Style {
    let c = palette(theme);
    let (background, foreground) = match status {
        TabStatus::Active => (
            mix(c.bg_medium, c.accent, 0.16),
            if c.dark {
                Color::from_rgb(0.85, 0.78, 1.0)
            } else {
                c.accent
            },
        ),
        TabStatus::Hovered => (c.bg_hover, c.text_primary),
        _ => (Color::TRANSPARENT, c.text_secondary),
    };
    tab_bar::Style {
        tab_label_background: background.into(),
        tab_label_border_width: 0.0,
        tab_border_radius: 6.0.into(),
        text_color: foreground,
        icon_color: foreground,
        ..Default::default()
    }
}

pub fn field(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let c = palette(theme);
    let mut style = text_input::default(theme, status);
    style.background = c.bg_medium.into();
    style.placeholder = c.text_muted;
    style.value = c.text_primary;
    style.border.radius = 6.0.into();
    style.border.color = match status {
        text_input::Status::Focused { .. } => c.border_focus,
        text_input::Status::Hovered => c.border_light,
        _ => c.border,
    };
    style
}

pub fn picker(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let c = palette(theme);
    pick_list::Style {
        text_color: c.text_primary,
        placeholder_color: c.text_muted,
        handle_color: c.text_secondary,
        background: c.bg_medium.into(),
        border: iced::Border::default()
            .rounded(6)
            .width(1)
            .color(match status {
                pick_list::Status::Active => c.border,
                pick_list::Status::Hovered => c.border_light,
                pick_list::Status::Opened { .. } => c.border_focus,
            }),
    }
}

pub fn editor(theme: &Theme, status: text_editor::Status) -> text_editor::Style {
    let c = palette(theme);
    let mut style = text_editor::default(theme, status);
    style.background = c.bg_dark.into();
    style.value = c.text_primary;
    style.placeholder = c.text_muted;
    style.border.radius = 6.0.into();
    style.border.color = match status {
        text_editor::Status::Focused { .. } => c.border_focus,
        text_editor::Status::Hovered => c.border_light,
        _ => c.border,
    };
    style
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CodeTheme {
    #[default]
    Automatic,
    Custom(iced::highlighter::Theme),
}

impl CodeTheme {
    pub const ALL: &'static [Self] = &[
        Self::Automatic,
        Self::Custom(iced::highlighter::Theme::SolarizedDark),
        Self::Custom(iced::highlighter::Theme::Base16Mocha),
        Self::Custom(iced::highlighter::Theme::Base16Ocean),
        Self::Custom(iced::highlighter::Theme::Base16Eighties),
        Self::Custom(iced::highlighter::Theme::InspiredGitHub),
    ];

    pub fn resolve(self, dark: bool) -> iced::highlighter::Theme {
        match self {
            Self::Automatic if dark => iced::highlighter::Theme::SolarizedDark,
            Self::Automatic => iced::highlighter::Theme::InspiredGitHub,
            Self::Custom(theme) => theme,
        }
    }
}

impl std::fmt::Display for CodeTheme {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Automatic => f.write_str("Match appearance"),
            Self::Custom(theme) => theme.fmt(f),
        }
    }
}

pub fn code_editor(
    highlight: iced::highlighter::Theme,
) -> impl Fn(&Theme, text_editor::Status) -> text_editor::Style {
    move |_, status| {
        editor(
            if highlight.is_dark() {
                &Theme::Dark
            } else {
                &Theme::Light
            },
            status,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_colors_are_correct() {
        assert_eq!(method_color("GET"), Color::from_rgb(0.20, 0.72, 0.40));
        assert_eq!(method_color("POST"), Color::from_rgb(0.30, 0.55, 0.90));
        assert_eq!(method_color("PUT"), Color::from_rgb(0.95, 0.55, 0.15));
        assert_eq!(method_color("PATCH"), Color::from_rgb(0.85, 0.65, 0.15));
        assert_eq!(method_color("DELETE"), Color::from_rgb(0.90, 0.30, 0.30));
    }

    #[test]
    fn status_colors_are_correct() {
        assert_eq!(status_color(200), Color::from_rgb(0.20, 0.72, 0.40));
        assert_eq!(status_color(301), Color::from_rgb(0.30, 0.60, 0.95));
        assert_eq!(status_color(404), Color::from_rgb(0.95, 0.75, 0.15));
        assert_eq!(status_color(500), Color::from_rgb(0.90, 0.30, 0.30));
    }

    #[test]
    fn status_labels() {
        assert_eq!(status_label(200), "OK");
        assert_eq!(status_label(404), "Not Found");
        assert_eq!(status_label(500), "Internal Server Error");
        assert_eq!(status_label(999), "");
    }

    #[test]
    fn dim_colors_are_darker() {
        let c = method_color("GET");
        let d = method_color_dim("GET");
        assert!(d.r < c.r || d.g < c.g || d.b < c.b);
    }

    fn luminance(c: Color) -> f32 {
        0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
    }

    #[test]
    fn palette_follows_theme_background() {
        let dark = palette(&Theme::Dark);
        let light = palette(&Theme::Light);
        assert!(dark.dark);
        assert!(!light.dark);
        assert!(luminance(light.bg_dark) > luminance(dark.bg_dark));
        assert!(luminance(light.bg_medium) > luminance(dark.bg_medium));
        assert!(luminance(light.text_primary) < luminance(light.bg_medium));
        assert!(luminance(dark.text_primary) > luminance(dark.bg_medium));
    }

    #[test]
    fn light_badges_use_light_backgrounds() {
        let light = palette(&Theme::Light);
        for method in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
            let fg = light.method_color(method);
            let bg = light.method_badge_bg(method);
            assert!(luminance(bg) > luminance(fg));
            assert!(luminance(bg) > 0.7);
        }
        for status in [200, 301, 404, 500] {
            let fg = light.status_color(status);
            let bg = light.status_badge_bg(status);
            assert!(luminance(bg) > luminance(fg));
            assert!(luminance(bg) > 0.7);
        }
    }
}
