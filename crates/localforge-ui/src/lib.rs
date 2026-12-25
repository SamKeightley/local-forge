//! Shared `egui` design system for `LocalForge`.
//!
//! Provides the **Smoked Gunmetal** dark palette and **Mist Pewter** light
//! palette, native OS typography (`fonts`), pure-vector icons (`icons`),
//! smooth animated switches, segmented controls, and high-contrast desktop UI
//! components.

#![forbid(unsafe_code)]

pub mod components;
pub mod fonts;
pub mod icons;
pub mod tokens;

pub use components::{
    Tone, card, copy_well, copy_well_with_actions, danger_button, divider, empty_state, hero_card,
    hero_ghost_button, nav_item, page_header, primary_button, secondary_button, section_header,
    segmented_control, setting_row, stat_tile, status_chip, status_dot, toggle_switch,
};
pub use fonts::{TextRole, install_fonts};
pub use icons::Icon;
pub use tokens::{
    ACCENT_CTA, BRAND_BLUE, BRAND_TEAL, ON_ACCENT_CTA, ON_GRADIENT, Palette, ThemeMode,
    apply_theme, radius, space,
};
