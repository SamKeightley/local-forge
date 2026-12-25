//! Color palettes, spacing scale, corner radii, and `egui` theme setup.

use egui::epaint::Shadow;
use egui::{Color32, Context, CornerRadius, Stroke, Visuals};

/// Primary brand gradient start (`#1888b8`).
pub const BRAND_TEAL: Color32 = Color32::from_rgb(0x18, 0x88, 0xb8);

/// Primary brand gradient end (`#094d8e`).
pub const BRAND_BLUE: Color32 = Color32::from_rgb(0x09, 0x4d, 0x8e);

/// Call-to-action button fill rendered on top of a brand gradient.
pub const ACCENT_CTA: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);

/// Call-to-action label color rendered on top of [`ACCENT_CTA`].
pub const ON_ACCENT_CTA: Color32 = Color32::from_rgb(0x0b, 0x5e, 0xaa);

/// Text and icon color drawn on top of the brand gradient.
pub const ON_GRADIENT: Color32 = Color32::WHITE;

const fn hex(rgb: u32) -> Color32 {
    #[allow(clippy::cast_possible_truncation)]
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Spacing scale in logical points.
pub mod space {
    /// Extra-small spacing (`4 pt`).
    pub const XS: f32 = 4.0;
    /// Small spacing (`8 pt`).
    pub const SM: f32 = 8.0;
    /// Medium spacing (`12 pt`).
    pub const MD: f32 = 12.0;
    /// Large spacing (`16 pt`).
    pub const LG: f32 = 16.0;
    /// Extra-large spacing (`24 pt`).
    pub const XL: f32 = 24.0;
}

/// Corner radii in logical points.
pub mod radius {
    /// Buttons and text inputs.
    pub const CONTROL: u8 = 8;
    /// Status chips and small tags.
    pub const CHIP: u8 = 8;
    /// Cards and stat tiles.
    pub const CARD: u8 = 14;
    /// Hero banners and sheets.
    pub const SHEET: u8 = 20;
    /// Full pill rounding (clamped by `egui` to half height).
    pub const PILL: u8 = u8::MAX;
}

/// User-selectable color theme.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ThemeMode {
    /// Smoked Gunmetal architectural dark palette.
    #[default]
    Dark,
    /// Mist Pewter low-glare daylight palette.
    Light,
}

impl ThemeMode {
    /// Resolves this mode into its concrete [`Palette`].
    pub const fn palette(self) -> Palette {
        match self {
            Self::Dark => Palette::dark(),
            Self::Light => Palette::light(),
        }
    }

    /// Toggles between dark and light mode.
    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

/// Complete light/dark design-token palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// Whether this is a dark theme.
    pub is_dark: bool,
    /// Primary brand accent for filled buttons, focus rings, and selected tabs.
    pub primary: Color32,
    /// Hover/pressed variant of [`Self::primary`].
    pub primary_hover: Color32,
    /// Soft tinted fill for badges and selected rows.
    pub primary_soft: Color32,
    /// High-contrast foreground rendered on top of [`Self::primary`].
    pub on_primary: Color32,
    /// Outer application canvas background.
    pub bg: Color32,
    /// Elevated card surface.
    pub surface: Color32,
    /// Raised interactive surface (popovers, hovered controls).
    pub surface_raised: Color32,
    /// Sunken well surface (text inputs, monospace copy fields).
    pub surface_sunken: Color32,
    /// Subtle structural hairline border.
    pub border: Color32,
    /// High-contrast control outline.
    pub border_strong: Color32,
    /// Primary body text.
    pub text: Color32,
    /// Secondary descriptive text.
    pub text_muted: Color32,
    /// Captions and footnotes.
    pub text_faint: Color32,
    /// Positive / connected / approved semantic color.
    pub success: Color32,
    /// Soft background tint for success chips.
    pub success_soft: Color32,
    /// Warning / pending approval semantic color.
    pub warning: Color32,
    /// Soft background tint for warning chips.
    pub warning_soft: Color32,
    /// Destructive / error / denied semantic color.
    pub danger: Color32,
    /// Soft background tint for danger chips.
    pub danger_soft: Color32,
}

impl Palette {
    /// **Smoked Gunmetal** dark theme: ultra-low-chroma architectural steel-slate.
    pub const fn dark() -> Self {
        Self {
            is_dark: true,
            primary: hex(0x4a_a8_de),
            primary_hover: hex(0x73_bc_e6),
            primary_soft: hex(0x13_27_38),
            on_primary: hex(0x06_11_1c),
            bg: hex(0x0c_0e_11),
            surface: hex(0x13_16_1b),
            surface_raised: hex(0x1b_1f_26),
            surface_sunken: hex(0x09_0b_0e),
            border: hex(0x26_2b_33),
            border_strong: hex(0x67_70_7e),
            text: hex(0xed_f0_f5),
            text_muted: hex(0x9d_a5_b4),
            text_faint: hex(0x84_8d_9d),
            success: hex(0x34_d3_99),
            success_soft: hex(0x0e_2a_21),
            warning: hex(0xfb_bf_24),
            warning_soft: hex(0x2e_24_0c),
            danger: hex(0xf8_71_71),
            danger_soft: hex(0x36_17_17),
        }
    }

    /// **Mist Pewter** light theme: matte low-glare daylight counterpart.
    pub const fn light() -> Self {
        Self {
            is_dark: false,
            primary: hex(0x0b_5e_aa),
            primary_hover: hex(0x09_4d_8e),
            primary_soft: hex(0xdc_e8_f5),
            on_primary: hex(0xff_ff_ff),
            bg: hex(0xe6_e9_ef),
            surface: hex(0xf1_f3_f6),
            surface_raised: hex(0xf7_f8_fa),
            surface_sunken: hex(0xdc_e0_e8),
            border: hex(0xcf_d5_df),
            border_strong: hex(0x64_6f_80),
            text: hex(0x18_1d_26),
            text_muted: hex(0x4a_53_63),
            text_faint: hex(0x58_62_74),
            success: hex(0x0c_70_46),
            success_soft: hex(0xd9_ec_e3),
            warning: hex(0x99_4c_00),
            warning_soft: hex(0xf2_e4_d4),
            danger: hex(0xbd_23_19),
            danger_soft: hex(0xf3_dc_dc),
        }
    }
}

/// Applies `palette` to the given `egui` [`Context`].
pub fn apply_theme(ctx: &Context, palette: Palette) {
    let mut visuals = if palette.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = palette.bg;
    visuals.window_fill = palette.surface;
    visuals.extreme_bg_color = palette.surface_sunken;
    visuals.faint_bg_color = palette.surface_raised;
    visuals.override_text_color = Some(palette.text);
    visuals.hyperlink_color = palette.primary;
    visuals.selection.bg_fill = palette.primary_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, palette.primary);

    visuals.widgets.noninteractive.bg_fill = palette.surface;
    visuals.widgets.noninteractive.weak_bg_fill = palette.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(radius::CONTROL);

    visuals.widgets.inactive.bg_fill = palette.surface_raised;
    visuals.widgets.inactive.weak_bg_fill = palette.surface_raised;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(radius::CONTROL);

    visuals.widgets.hovered.bg_fill = palette.surface_raised;
    visuals.widgets.hovered.weak_bg_fill = palette.primary_soft;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, palette.primary);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(radius::CONTROL);

    visuals.widgets.active.bg_fill = palette.primary_soft;
    visuals.widgets.active.weak_bg_fill = palette.primary_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, palette.primary);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.active.corner_radius = CornerRadius::same(radius::CONTROL);

    visuals.window_corner_radius = CornerRadius::same(radius::CARD);
    visuals.window_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.window_shadow = Shadow::NONE;
    visuals.popup_shadow = Shadow::NONE;

    ctx.set_visuals(visuals);

    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(space::SM, space::SM);
        style.spacing.button_padding = egui::vec2(space::MD, 7.0);
        style.spacing.interact_size.y = 32.0;
    });
}
