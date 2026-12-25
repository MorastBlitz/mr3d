//! Look and feel.
//!
//! One place for the palette and the widget metrics, so the bar, the rail and
//! the inspector cannot drift apart. The set is deliberately small: a dark
//! blue-grey surface stack, one saturated accent for selection and active
//! handles, and generous rounding on the cards that group controls.

use eframe::egui::{self, Color32, CornerRadius, FontId, Stroke, TextStyle};

/// The one saturated colour in the interface: selection, handles, focus.
pub const ACCENT: Color32 = Color32::from_rgb(0x5b, 0x8d, 0xff);

/// Accent with reduced weight, for frames that should not shout.
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0x3a, 0x5d, 0xa8);

/// Background of the window itself.
const CANVAS: Color32 = Color32::from_rgb(0x15, 0x18, 0x1d);
/// Background of grouped bars and the inspector.
pub const SURFACE: Color32 = Color32::from_rgb(0x1e, 0x22, 0x28);
/// Background of a control at rest.
const CONTROL: Color32 = Color32::from_rgb(0x2a, 0x30, 0x38);
const CONTROL_HOVER: Color32 = Color32::from_rgb(0x35, 0x3d, 0x47);
const CONTROL_ACTIVE: Color32 = Color32::from_rgb(0x40, 0x4a, 0x56);
const TEXT: Color32 = Color32::from_rgb(0xe8, 0xeb, 0xef);
const TEXT_WEAK: Color32 = Color32::from_rgb(0x9a, 0xa3, 0xad);

/// Installs the palette and the metrics on the egui context.
pub fn apply(context: &egui::Context) {
    // egui keeps a style per theme. This application is dark only, so both
    // slots get the same palette and the operating system's preference cannot
    // produce a half-styled window.
    let mut style = (*context.style_of(egui::Theme::Dark)).clone();

    style.visuals = visuals();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 4.0);
    style.spacing.interact_size.y = 24.0;

    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(14.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(13.5));
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(17.0));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(11.5));

    context.set_style_of(egui::Theme::Dark, style.clone());
    context.set_style_of(egui::Theme::Light, style);
}

fn visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();

    visuals.panel_fill = CANVAS;
    visuals.window_fill = SURFACE;
    visuals.faint_bg_color = Color32::from_rgb(0x24, 0x29, 0x30);
    visuals.extreme_bg_color = Color32::from_rgb(0x11, 0x14, 0x18);
    visuals.override_text_color = Some(TEXT);
    visuals.hyperlink_color = ACCENT;
    visuals.selection.bg_fill = ACCENT.linear_multiply(0.45);
    visuals.selection.stroke = Stroke::new(1.0, TEXT);

    let radius = CornerRadius::same(8);

    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_WEAK);
    visuals.widgets.noninteractive.corner_radius = radius;

    visuals.widgets.inactive.bg_fill = CONTROL;
    visuals.widgets.inactive.weak_bg_fill = CONTROL;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.corner_radius = radius;

    visuals.widgets.hovered.bg_fill = CONTROL_HOVER;
    visuals.widgets.hovered.weak_bg_fill = CONTROL_HOVER;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = radius;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT.linear_multiply(0.6));

    visuals.widgets.active.bg_fill = ACCENT.linear_multiply(0.55);
    visuals.widgets.active.weak_bg_fill = CONTROL_ACTIVE;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.corner_radius = radius;

    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    visuals.popup_shadow = visuals.window_shadow;

    visuals
}

/// Rounded card used for the action bar and the status strip.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(12, 8))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window chrome cannot be screenshotted in this environment, so this
    /// at least proves the palette really lands in the context instead of being
    /// computed and dropped.
    #[test]
    fn applying_the_style_installs_the_palette() {
        let context = egui::Context::default();
        apply(&context);

        let dark = context.style_of(egui::Theme::Dark);
        assert_eq!(dark.visuals.panel_fill, CANVAS);
        assert_eq!(dark.visuals.widgets.inactive.bg_fill, CONTROL);
        assert_eq!(
            dark.visuals.widgets.inactive.corner_radius,
            CornerRadius::same(8)
        );
        assert_eq!(dark.visuals.window_corner_radius, CornerRadius::same(12));
    }

    /// The operating system may report a light theme; the window must stay dark
    /// instead of ending up half styled.
    #[test]
    fn both_themes_share_the_palette() {
        let context = egui::Context::default();
        apply(&context);

        assert_eq!(
            context.style_of(egui::Theme::Light).visuals.panel_fill,
            context.style_of(egui::Theme::Dark).visuals.panel_fill
        );
    }
}
