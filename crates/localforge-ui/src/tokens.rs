//! OKLCH-calibrated color palettes, spacing scale, concentric corner radii,
//! and `egui` theme configuration for `LocalForge`.

use egui::epaint::Shadow;
use egui::{Color32, Context, CornerRadius, Stroke, Visuals};

/// Primary brand gradient start (`#157aa8`).
pub const BRAND_TEAL: Color32 = Color32::from_rgb(0x15, 0x7a, 0xa8);

/// Primary brand gradient end (`#09417a`).
pub const BRAND_BLUE: Color32 = Color32::from_rgb(0x09, 0x41, 0x7a);

/// High-contrast call-to-action button fill rendered on top of a brand gradient.
pub const ACCENT_CTA: Color32 = Color32::from_rgb(0xf8, 0xfa, 0xfc);

/// Call-to-action label color rendered on top of [`ACCENT_CTA`].
pub const ON_ACCENT_CTA: Color32 = Color32::from_rgb(0x09, 0x4d, 0x8e);

/// Text and icon color drawn on top of the brand gradient.
pub const ON_GRADIENT: Color32 = Color32::from_rgb(0xf4, 0xf7, 0xfb);

const fn hex(rgb: u32) -> Color32 {
    #[allow(clippy::cast_possible_truncation)]
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Tokenized 4 pt / 8 pt spacing scale in logical points.
pub mod space {
    /// Extra-small spacing (`4 pt`).
    pub const XS: f32 = 4.0;
    /// Small spacing (`8 pt`).
    pub const SM: f32 = 8.0;
    /// Medium spacing (`12 pt`).
    pub const MD: f32 = 12.0;
    /// Large spacing (`16 pt`).
    pub const LG: f32 = 16.0;
    /// Card-to-card vertical rhythm (`20 pt`).
    pub const CARD_GAP: f32 = 20.0;
    /// Extra-large spacing (`24 pt`).
    pub const XL: f32 = 24.0;
    /// Major layout separation (`32 pt`).
    pub const XXL: f32 = 32.0;
}

/// Concentric corner radii in logical points (`R_inner = max(4, R_outer - padding)`).
pub mod radius {
    /// Active segment pill inside a segmented track.
    pub const SEGMENT: u8 = 6;
    /// Buttons, text inputs, and nav rows.
    pub const CONTROL: u8 = 8;
    /// Status chips, keycaps, and small tags.
    pub const CHIP: u8 = 8;
    /// Sunken monospace wells nested inside cards or hero banners.
    pub const WELL: u8 = 10;
    /// Standard elevated cards and KPI stat tiles.
    pub const CARD: u8 = 14;
    /// Hero banners and floating modal/command sheets.
    pub const SHEET: u8 = 18;
    /// Full capsule rounding (clamped by `egui` to half height).
    pub const PILL: u8 = u8::MAX;
}

/// User-selectable color theme.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ThemeMode {
    /// **Obsidian Slate** architectural dark palette (halation-safe).
    #[default]
    Dark,
    /// **Alabaster Mist** low-glare daylight palette.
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

/// Complete light/dark perceptual design-token palette.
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
    /// Outer application canvas background (`OKLCH L=15%` dark / `94%` light).
    pub bg: Color32,
    /// Elevated primary card & sidebar surface (`OKLCH L=18.5%` dark / `98%` light).
    pub surface: Color32,
    /// Raised interactive surface (hover states, active segments, popovers).
    pub surface_raised: Color32,
    /// Floating modal / command palette surface.
    pub surface_overlay: Color32,
    /// Sunken well surface (text inputs, monospace copy fields, segmented tracks).
    pub surface_sunken: Color32,
    /// Subtle structural hairline border.
    pub border: Color32,
    /// High-contrast control outline and focus ring.
    pub border_strong: Color32,
    /// Subtle `1px` top-edge specular rim highlight on elevated surfaces.
    pub specular_top: Color32,
    /// Translucent backdrop scrim behind floating modals and command palettes.
    pub scrim: Color32,
    /// Primary body text (halation-safe off-white in dark mode).
    pub text: Color32,
    /// Secondary descriptive text.
    pub text_muted: Color32,
    /// Micro-captions, section kickers, and timestamps.
    pub text_faint: Color32,
    /// Positive / connected / verified semantic color.
    pub success: Color32,
    /// Soft background tint for success chips and banners.
    pub success_soft: Color32,
    /// Warning / pending approval semantic color.
    pub warning: Color32,
    /// Soft background tint for warning chips and banners.
    pub warning_soft: Color32,
    /// Destructive / error / denied semantic color.
    pub danger: Color32,
    /// Soft background tint for danger chips and buttons.
    pub danger_soft: Color32,
}

impl Palette {
    /// **Obsidian Slate** dark theme calibrated to OKLCH elevation steps and APCA contrast.
    pub const fn dark() -> Self {
        Self {
            is_dark: true,
            primary: hex(0x4c_ae_e3),
            primary_hover: hex(0x74_c1_ec),
            primary_soft: hex(0x13_29_3d),
            on_primary: hex(0x06_11_1c),
            bg: hex(0x0d_10_15),
            surface: hex(0x14_18_1f),
            surface_raised: hex(0x1c_22_2c),
            surface_overlay: hex(0x21_28_34),
            surface_sunken: hex(0x09_0b_0e),
            border: hex(0x24_2a_35),
            border_strong: hex(0x3d_46_57),
            specular_top: Color32::from_rgba_premultiplied(16, 16, 16, 16),
            scrim: Color32::from_rgba_premultiplied(3, 4, 7, 170),
            text: hex(0xee_f1_f6),
            text_muted: hex(0x9a_a4_b4),
            text_faint: hex(0x75_80_94),
            success: hex(0x34_d3_99),
            success_soft: hex(0x0d_2b_22),
            warning: hex(0xfb_bf_24),
            warning_soft: hex(0x2e_23_0b),
            danger: hex(0xf8_71_71),
            danger_soft: hex(0x36_16_18),
        }
    }

    /// **Alabaster Mist** light theme: matte low-glare canvas with crisp elevated cards.
    pub const fn light() -> Self {
        Self {
            is_dark: false,
            primary: hex(0x0b_60_ad),
            primary_hover: hex(0x09_4d_8e),
            primary_soft: hex(0xdc_ea_f7),
            on_primary: hex(0xff_ff_ff),
            bg: hex(0xe9_ec_f1),
            surface: hex(0xf8_f9_fb),
            surface_raised: hex(0xff_ff_ff),
            surface_overlay: hex(0xff_ff_ff),
            surface_sunken: hex(0xdf_e3_ea),
            border: hex(0xd3_d9_e2),
            border_strong: hex(0x8d_97_a8),
            specular_top: Color32::from_rgba_premultiplied(220, 220, 220, 220),
            scrim: Color32::from_rgba_premultiplied(6, 7, 11, 95),
            text: hex(0x15_1a_22),
            text_muted: hex(0x4d_57_68),
            text_faint: hex(0x68_73_85),
            success: hex(0x0b_74_49),
            success_soft: hex(0xd8_ef_e5),
            warning: hex(0xa1_52_00),
            warning_soft: hex(0xf6_e6_d0),
            danger: hex(0xc2_27_1d),
            danger_soft: hex(0xf6_dd_dd),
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
