use iced::{Color, Theme};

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
            text_muted: ThemeColors::TEXT_MUTED,
            text_dim: ThemeColors::TEXT_DIM,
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
            return method_color(method);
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
            method_color_dim(method)
        } else {
            mix(self.method_color(method), Color::WHITE, 0.86)
        }
    }

    pub fn status_color(&self, status: u16) -> Color {
        if self.dark {
            return status_color(status);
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
            status_color_dim(status)
        } else {
            mix(self.status_color(status), Color::WHITE, 0.86)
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
