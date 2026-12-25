//! Shared `egui` design system for `LocalForge`.
//!
//! Provides the **Smoked Gunmetal** dark palette and **Mist Pewter** light
//! palette, spacing and corner-radius tokens, theme installation, and reusable
//! high-contrast desktop UI components (hero gradient cards, stat tiles,
//! status chips, sidebar nav items, and action buttons).

#![forbid(unsafe_code)]

pub mod components;
pub mod tokens;

pub use components::{
    Tone, card, copy_well, danger_button, hero_card, nav_item, primary_button, secondary_button,
    section_header, stat_tile, status_chip,
};
pub use tokens::{
    ACCENT_CTA, BRAND_BLUE, BRAND_TEAL, ON_ACCENT_CTA, ON_GRADIENT, Palette, ThemeMode,
    apply_theme, radius, space,
};
