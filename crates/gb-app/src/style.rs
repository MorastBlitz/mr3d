//! Look and feel, following the operating system: its font, its light or dark
//! setting and its accent colour.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
    Theme,
};

/// Used when the system states no accent colour.
const FALLBACK_ACCENT: Color32 = Color32::from_rgb(0x1f, 0x8f, 0x80);

/// Selection frame on top of the viewport.
pub const ACCENT: Color32 = Color32::from_rgb(0xf2, 0x9e, 0x2e);

/// The colours of one theme.
pub struct Palette {
    /// Bars and side panel.
    pub surface: Color32,
    pub control_hover: Color32,
    pub control_active: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    /// Viewport colours in linear light, as the renderer wants them.
    pub viewport: [f32; 3],
    pub grid: [f32; 4],
    /// Lighter or darker than the background, so a shadow shows on it.
    pub floor: [f32; 3],
}

pub const DARK: Palette = Palette {
    surface: Color32::from_rgb(0x25, 0x27, 0x2a),
    control_hover: Color32::from_rgb(0x35, 0x38, 0x3c),
    control_active: Color32::from_rgb(0x42, 0x46, 0x4b),
    border: Color32::from_rgb(0x3a, 0x3d, 0x41),
    text: Color32::from_rgb(0xee, 0xef, 0xf0),
    text_weak: Color32::from_rgb(0xa3, 0xa8, 0xad),
    viewport: [0.016, 0.018, 0.021],
    grid: [0.11, 0.118, 0.133, 1.0],
    floor: [0.052, 0.058, 0.068],
};

pub const LIGHT: Palette = Palette {
    surface: Color32::from_rgb(0xf7, 0xf7, 0xf8),
    control_hover: Color32::from_rgb(0xe9, 0xea, 0xec),
    control_active: Color32::from_rgb(0xdc, 0xde, 0xe1),
    border: Color32::from_rgb(0xd5, 0xd7, 0xda),
    text: Color32::from_rgb(0x1c, 0x1e, 0x21),
    text_weak: Color32::from_rgb(0x66, 0x6b, 0x72),
    viewport: [0.72, 0.74, 0.77],
    grid: [0.55, 0.57, 0.61, 1.0],
    floor: [0.76, 0.78, 0.81],
};

pub fn palette(theme: Theme) -> &'static Palette {
    match theme {
        Theme::Dark => &DARK,
        Theme::Light => &LIGHT,
    }
}

/// Installs font, metrics and both palettes. Which palette is shown follows the
/// system setting, which egui tracks by itself.
pub fn apply(context: &egui::Context) {
    if let Some(fonts) = system_font() {
        context.set_fonts(fonts);
    }
    let accent = system_accent().unwrap_or(FALLBACK_ACCENT);
    for theme in [Theme::Dark, Theme::Light] {
        let mut style = (*context.style_of(theme)).clone();
        style.visuals = visuals(theme, accent);
        style.spacing.item_spacing = egui::vec2(6.0, 6.0);
        style.spacing.button_padding = egui::vec2(9.0, 4.0);
        style.spacing.interact_size.y = 26.0;
        for (text_style, size) in [
            (TextStyle::Body, 14.0),
            (TextStyle::Button, 13.5),
            (TextStyle::Heading, 16.0),
            (TextStyle::Small, 12.0),
        ] {
            style
                .text_styles
                .insert(text_style, FontId::proportional(size));
        }
        context.set_style_of(theme, style);
    }
}

fn visuals(theme: Theme, accent: Color32) -> egui::Visuals {
    let colors = palette(theme);
    let mut visuals = match theme {
        Theme::Dark => egui::Visuals::dark(),
        Theme::Light => egui::Visuals::light(),
    };
    // macOS rounds more than Windows does.
    let radius = CornerRadius::same(if cfg!(target_os = "macos") { 7 } else { 4 });

    visuals.panel_fill = colors.surface;
    visuals.window_fill = colors.surface;
    visuals.override_text_color = Some(colors.text);
    visuals.weak_text_color = Some(colors.text_weak);
    visuals.hyperlink_color = accent;
    visuals.selection.bg_fill = accent.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0, colors.text);

    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, colors.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, colors.text_weak);
    for (widget, fill) in [
        (&mut visuals.widgets.inactive, colors.control_hover),
        (&mut visuals.widgets.hovered, colors.control_active),
        (&mut visuals.widgets.active, colors.control_active),
        (&mut visuals.widgets.open, colors.control_active),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.fg_stroke = Stroke::new(1.0, colors.text);
        widget.corner_radius = radius;
    }
    visuals.window_corner_radius = radius;
    visuals.menu_corner_radius = radius;
    visuals
}

/// The system's interface font, with egui's fonts kept behind it for any glyph
/// it lacks.
fn system_font() -> Option<FontDefinitions> {
    let path = if cfg!(target_os = "windows") {
        let windows = std::env::var_os("WINDIR")?;
        std::path::Path::new(&windows).join("Fonts\\segoeui.ttf")
    } else if cfg!(target_os = "macos") {
        std::path::PathBuf::from("/System/Library/Fonts/SFNS.ttf")
    } else {
        return None;
    };
    let bytes = std::fs::read(path).ok()?;

    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("system".to_owned(), Arc::new(FontData::from_owned(bytes)));
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "system".to_owned());
    Some(fonts)
}

/// Windows stores the accent colour as `0xAABBGGRR`.
#[cfg(any(windows, test))]
fn accent_from_abgr(value: u32) -> Color32 {
    let [red, green, blue, _] = value.to_le_bytes();
    Color32::from_rgb(red, green, blue)
}

#[cfg(windows)]
fn system_accent() -> Option<Color32> {
    windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\DWM")
        .and_then(|key| key.get_u32("AccentColor"))
        .ok()
        .map(accent_from_abgr)
}

#[cfg(target_os = "macos")]
fn system_accent() -> Option<Color32> {
    // The global preference holds a number; no entry means the default blue.
    let output = std::process::Command::new("defaults")
        .args(["read", "-g", "AppleAccentColor"])
        .output()
        .ok()?;
    let (red, green, blue) = match String::from_utf8_lossy(&output.stdout).trim() {
        "-1" => (0x8c, 0x8c, 0x8c),
        "0" => (0xe0, 0x44, 0x3e),
        "1" => (0xf0, 0x87, 0x2c),
        "2" => (0xe8, 0xb4, 0x10),
        "3" => (0x5a, 0xb0, 0x46),
        "5" => (0x95, 0x4a, 0xc8),
        "6" => (0xe8, 0x55, 0x9a),
        _ => (0x0a, 0x7a, 0xff),
    };
    Some(Color32::from_rgb(red, green, blue))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system_accent() -> Option<Color32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_theme_gets_its_own_palette() {
        let context = egui::Context::default();
        apply(&context);

        assert_eq!(
            context.style_of(Theme::Dark).visuals.panel_fill,
            DARK.surface
        );
        assert_eq!(
            context.style_of(Theme::Light).visuals.panel_fill,
            LIGHT.surface
        );
    }

    #[test]
    fn the_windows_accent_value_is_read_in_the_right_byte_order() {
        assert_eq!(
            accent_from_abgr(0xff81_0068),
            Color32::from_rgb(0x68, 0x00, 0x81)
        );
    }
}
