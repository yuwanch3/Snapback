//! Colors and styles for the interactive menu.
//!
//! Main text and background always use the terminal defaults. The palette is
//! chosen from dark/light terminal detection (or forced in Settings), and is
//! downgraded for 256-color, 16-color and `NO_COLOR` terminals.

use ratatui::style::{Color, Modifier, Style};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Auto,
    Dark,
    Light,
}

impl ThemeMode {
    pub fn next(self) -> Self {
        match self {
            ThemeMode::Auto => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Auto,
        }
    }

    pub fn label(self, lang: crate::tui::i18n::Lang) -> &'static str {
        use crate::tui::i18n::tr;
        match self {
            ThemeMode::Auto => tr(lang, "Ikut terminal", "Match terminal"),
            ThemeMode::Dark => tr(lang, "Gelap", "Dark"),
            ThemeMode::Light => tr(lang, "Terang", "Light"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    TrueColor,
    Ansi256,
    Ansi16,
    NoColor,
}

/// Raw RGB palette from the design spec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RgbPalette {
    pub accent: (u8, u8, u8),
    pub secondary: (u8, u8, u8),
    pub success: (u8, u8, u8),
    pub warning: (u8, u8, u8),
    pub danger: (u8, u8, u8),
    /// Foreground used on accent backgrounds (selected rows, title cells).
    pub contrast: (u8, u8, u8),
}

pub const DARK: RgbPalette = RgbPalette {
    accent: (0xF0, 0x96, 0x4A),
    secondary: (0x8F, 0x8D, 0x88),
    success: (0x6C, 0xC5, 0x8B),
    warning: (0xE0, 0xB3, 0x4F),
    danger: (0xF0, 0x8A, 0x84),
    contrast: (0x14, 0x14, 0x13),
};

pub const LIGHT: RgbPalette = RgbPalette {
    accent: (0xB3, 0x4C, 0x08),
    secondary: (0x62, 0x60, 0x5A),
    success: (0x1D, 0x7A, 0x3E),
    warning: (0x8A, 0x61, 0x00),
    danger: (0xB3, 0x26, 0x1E),
    contrast: (0xFF, 0xFF, 0xFF),
};

/// Logo palette (fixed in both dark and light themes).
pub const LOGO_BG: (u8, u8, u8) = (0xC2, 0x54, 0x0A);
pub const LOGO_FG: (u8, u8, u8) = (0xF6, 0xB9, 0x8C);
pub const ARROW_BG: (u8, u8, u8) = (0xFF, 0xFF, 0xFF);
pub const ARROW_FG: (u8, u8, u8) = (0xC2, 0x54, 0x0A);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub mode: ThemeMode,
    pub dark: bool,
    pub color_mode: ColorMode,
    pub palette: RgbPalette,
}

fn env_lookup(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

impl Theme {
    /// Resolve the active theme from the stored preference and environment.
    pub fn resolve(mode: ThemeMode, env: &dyn Fn(&str) -> Option<String>) -> Self {
        let color_mode = resolve_color_mode(
            env("NO_COLOR").as_deref(),
            env("COLORTERM").as_deref(),
            env("TERM").as_deref(),
            env("WT_SESSION").as_deref(),
        );
        let dark = match mode {
            ThemeMode::Auto => resolve_dark(env("COLORFGBG").as_deref()),
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
        };
        Self::from_parts(mode, dark, color_mode)
    }

    pub fn from_env(mode: ThemeMode) -> Self {
        Self::resolve(mode, &env_lookup)
    }

    pub fn from_parts(mode: ThemeMode, dark: bool, color_mode: ColorMode) -> Self {
        Self {
            mode,
            dark,
            color_mode,
            palette: if dark { DARK } else { LIGHT },
        }
    }

    fn rgb(&self, rgb: (u8, u8, u8), idx256: u8, idx16: Color) -> Option<Color> {
        match self.color_mode {
            ColorMode::NoColor => None,
            ColorMode::TrueColor => Some(Color::Rgb(rgb.0, rgb.1, rgb.2)),
            ColorMode::Ansi256 => Some(Color::Indexed(idx256)),
            ColorMode::Ansi16 => Some(idx16),
        }
    }

    fn role_color(&self, role: Role) -> Option<Color> {
        let p = self.palette;
        let light = !self.dark;
        match role {
            Role::Accent => self.rgb(
                p.accent,
                if light { 166 } else { 209 },
                if light { Color::Indexed(130) } else { Color::Indexed(208) },
            ),
            Role::Secondary => self.rgb(
                p.secondary,
                if light { 241 } else { 245 },
                Color::DarkGray,
            ),
            Role::Success => self.rgb(
                p.success,
                if light { 28 } else { 78 },
                if light { Color::Green } else { Color::LightGreen },
            ),
            Role::Warning => self.rgb(
                p.warning,
                if light { 94 } else { 179 },
                Color::Yellow,
            ),
            Role::Danger => self.rgb(
                p.danger,
                if light { 124 } else { 210 },
                Color::Red,
            ),
            Role::Contrast => self.rgb(p.contrast, if light { 231 } else { 232 }, if light { Color::White } else { Color::Black }),
        }
    }

    pub fn accent(&self) -> Style {
        match self.role_color(Role::Accent) {
            Some(c) => Style::default().fg(c),
            None => Style::default(),
        }
    }

    pub fn accent_bold(&self) -> Style {
        self.accent().add_modifier(Modifier::BOLD)
    }

    pub fn secondary(&self) -> Style {
        match self.role_color(Role::Secondary) {
            Some(c) => Style::default().fg(c),
            None => Style::default(),
        }
    }

    pub fn dim(&self) -> Style {
        match self.color_mode {
            ColorMode::NoColor => Style::default(),
            _ => Style::default().add_modifier(Modifier::DIM),
        }
    }

    pub fn success(&self) -> Style {
        match self.role_color(Role::Success) {
            Some(c) => Style::default().fg(c),
            None => Style::default(),
        }
    }

    pub fn warning(&self) -> Style {
        match self.role_color(Role::Warning) {
            Some(c) => Style::default().fg(c),
            None => Style::default(),
        }
    }

    pub fn danger(&self) -> Style {
        match self.role_color(Role::Danger) {
            Some(c) => Style::default().fg(c),
            None => Style::default(),
        }
    }

    /// Selected menu/list row: accent background, contrast foreground, bold.
    pub fn selected(&self) -> Style {
        match self.color_mode {
            ColorMode::NoColor => Style::default()
                .add_modifier(Modifier::REVERSED | Modifier::BOLD),
            _ => Style::default()
                .bg(self.role_color(Role::Accent).unwrap_or(Color::Reset))
                .fg(self.role_color(Role::Contrast).unwrap_or(Color::Reset))
                .add_modifier(Modifier::BOLD),
        }
    }

    /// Logo background cells.
    pub fn logo_box(&self) -> Style {
        match self.color_mode {
            ColorMode::NoColor => Style::default().add_modifier(Modifier::REVERSED),
            ColorMode::TrueColor => Style::default()
                .bg(Color::Rgb(LOGO_BG.0, LOGO_BG.1, LOGO_BG.2))
                .fg(Color::Rgb(LOGO_FG.0, LOGO_FG.1, LOGO_FG.2)),
            ColorMode::Ansi256 => Style::default()
                .bg(Color::Indexed(166))
                .fg(Color::Indexed(216)),
            ColorMode::Ansi16 => Style::default().bg(Color::Yellow).fg(Color::Black),
        }
    }

    /// Logo arrow cells.
    pub fn logo_arrow(&self) -> Style {
        match self.color_mode {
            ColorMode::NoColor => Style::default()
                .add_modifier(Modifier::REVERSED | Modifier::BOLD),
            ColorMode::TrueColor => Style::default()
                .bg(Color::Rgb(ARROW_BG.0, ARROW_BG.1, ARROW_BG.2))
                .fg(Color::Rgb(ARROW_FG.0, ARROW_FG.1, ARROW_FG.2))
                .add_modifier(Modifier::BOLD),
            ColorMode::Ansi256 => Style::default()
                .bg(Color::Indexed(231))
                .fg(Color::Indexed(166))
                .add_modifier(Modifier::BOLD),
            ColorMode::Ansi16 => Style::default()
                .bg(Color::White)
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        }
    }

    /// Filled cells of the binary title.
    pub fn title_cell(&self) -> Style {
        match self.color_mode {
            ColorMode::NoColor => Style::default()
                .add_modifier(Modifier::REVERSED | Modifier::BOLD),
            _ => Style::default()
                .bg(self.role_color(Role::Accent).unwrap_or(Color::Reset))
                .fg(self.role_color(Role::Contrast).unwrap_or(Color::Reset))
                .add_modifier(Modifier::BOLD),
        }
    }
}

#[derive(Clone, Copy)]
enum Role {
    Accent,
    Secondary,
    Success,
    Warning,
    Danger,
    Contrast,
}

/// `NO_COLOR` (non-empty) disables color entirely. Otherwise truecolor,
/// 256-color and 16-color terminals are detected from the usual env vars.
pub fn resolve_color_mode(
    no_color: Option<&str>,
    colorterm: Option<&str>,
    term: Option<&str>,
    wt_session: Option<&str>,
) -> ColorMode {
    if let Some(value) = no_color {
        if !value.is_empty() {
            return ColorMode::NoColor;
        }
    }
    let has_256 = |value: Option<&str>| {
        value
            .map(|v| {
                let v = v.to_ascii_lowercase();
                v.contains("256color") || v.contains("xterm") || v.contains("kitty") || v.contains("direct")
            })
            .unwrap_or(false)
    };
    if let Some(ct) = colorterm {
        let lower = ct.to_ascii_lowercase();
        if lower.contains("truecolor") || lower.contains("24bit") {
            return ColorMode::TrueColor;
        }
        if lower.contains("256") {
            return ColorMode::Ansi256;
        }
    }
    if has_256(term) || wt_session.is_some() {
        return ColorMode::Ansi256;
    }
    ColorMode::Ansi16
}

/// `COLORFGBG` is `fg;bg` (sometimes more segments); light backgrounds are
/// 7 (white) or the bright whites 9..=15. Unknown values default to dark.
pub fn resolve_dark(colorfgbg: Option<&str>) -> bool {
    let Some(value) = colorfgbg else {
        return true;
    };
    let last = value
        .rsplit(';')
        .next()
        .and_then(|part| part.trim().parse::<u8>().ok());
    match last {
        Some(bg) if bg == 7 || (9..=15).contains(&bg) => false,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_mode_detection_honours_no_color_and_truecolor() {
        assert_eq!(
            resolve_color_mode(Some("1"), Some("truecolor"), Some("xterm-256color"), None),
            ColorMode::NoColor
        );
        assert_eq!(
            resolve_color_mode(None, Some("truecolor"), Some("xterm-256color"), None),
            ColorMode::TrueColor
        );
        assert_eq!(
            resolve_color_mode(None, Some("24bit"), None, None),
            ColorMode::TrueColor
        );
        assert_eq!(
            resolve_color_mode(None, None, Some("xterm-256color"), None),
            ColorMode::Ansi256
        );
        assert_eq!(
            resolve_color_mode(None, None, Some("xterm"), None),
            ColorMode::Ansi256
        );
        assert_eq!(
            resolve_color_mode(None, None, None, Some("1")),
            ColorMode::Ansi256
        );
        assert_eq!(
            resolve_color_mode(None, None, Some("linux"), None),
            ColorMode::Ansi16
        );
    }

    #[test]
    fn theme_auto_uses_colorfgbg_and_defaults_dark() {
        let env = |name: &str| -> Option<String> {
            match name {
                "COLORTERM" => Some("truecolor".into()),
                "TERM" => Some("xterm-256color".into()),
                "COLORFGBG" => Some("0;15".into()),
                _ => None,
            }
        };
        let theme = Theme::resolve(ThemeMode::Auto, &env);
        assert!(!theme.dark);
        assert_eq!(theme.palette, LIGHT);
        assert_eq!(theme.color_mode, ColorMode::TrueColor);

        let dark_env = |name: &str| -> Option<String> {
            match name {
                "COLORTERM" => Some("truecolor".into()),
                "COLORFGBG" => Some("15;0".into()),
                _ => None,
            }
        };
        let theme = Theme::resolve(ThemeMode::Auto, &dark_env);
        assert!(theme.dark);
        assert_eq!(theme.palette, DARK);

        let empty = |_name: &str| -> Option<String> { None };
        let theme = Theme::resolve(ThemeMode::Auto, &empty);
        assert!(theme.dark);
        assert_eq!(theme.color_mode, ColorMode::Ansi16);

        // Forcing overrides COLORFGBG.
        let forced_light = Theme::resolve(ThemeMode::Light, &dark_env);
        assert!(!forced_light.dark);
        let forced_dark = Theme::resolve(ThemeMode::Dark, &env);
        assert!(forced_dark.dark);
    }

    #[test]
    fn no_color_uses_reverse_video_for_selection_and_logo() {
        let theme = Theme::from_parts(ThemeMode::Dark, true, ColorMode::NoColor);
        assert_eq!(
            theme.selected(),
            Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
        );
        assert_eq!(
            theme.logo_box(),
            Style::default().add_modifier(Modifier::REVERSED)
        );
        assert_eq!(
            theme.logo_arrow(),
            Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
        );
        assert_eq!(theme.accent(), Style::default());
    }

    #[test]
    fn ansi256_accent_uses_209_dark_and_166_light() {
        let dark = Theme::from_parts(ThemeMode::Dark, true, ColorMode::Ansi256);
        assert_eq!(dark.accent(), Style::default().fg(Color::Indexed(209)));
        let light = Theme::from_parts(ThemeMode::Light, false, ColorMode::Ansi256);
        assert_eq!(light.accent(), Style::default().fg(Color::Indexed(166)));
    }
}
