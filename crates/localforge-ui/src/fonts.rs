//! Crisp native font loading and typographic scale for `LocalForge`.
//!
//! Loads platform UI fonts (`Segoe UI` Regular & Semibold + `Cascadia Mono` /
//! `Consolas` on Windows, `SF Pro` / `Menlo` on macOS, `Inter` / `DejaVu` on
//! Linux) into `egui`'s font registry so headings, body text, and monospace
//! URLs render with true desktop weight hierarchy and zero bundled bloat.

use std::path::Path;
use std::sync::Arc;

use egui::{Context, FontData, FontDefinitions, FontFamily, FontId, RichText};

/// Named font family for crisp semibold (`600`) headings, buttons, and KPIs.
pub const FAMILY_SEMIBOLD: &str = "localforge-semibold";

/// Semantic typographic roles enforcing a consistent hierarchy across screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRole {
    /// Hero banner title (`24 pt` semibold).
    Hero,
    /// Page title (`20 pt` semibold).
    Title,
    /// Card / section heading (`15 pt` semibold).
    Section,
    /// Emphasized label (`13.5 pt` semibold).
    LabelStrong,
    /// Primary body copy (`13.5 pt` regular).
    Body,
    /// Secondary descriptive text (`12.5 pt` regular).
    BodySmall,
    /// Uppercase micro-label / footnote (`11 pt` semibold).
    Caption,
    /// KPI headline figure (`26 pt` semibold).
    StatValue,
    /// Monospace URLs, paths, codes, and JSON (`12.5 pt` Monospace).
    Mono,
    /// Compact monospace metadata (`11.5 pt` Monospace).
    MonoSmall,
}

impl TextRole {
    /// Returns the concrete [`FontId`] for this role.
    pub fn font(self) -> FontId {
        match self {
            Self::Hero => FontId::new(24.0, FontFamily::Name(FAMILY_SEMIBOLD.into())),
            Self::StatValue => FontId::new(26.0, FontFamily::Name(FAMILY_SEMIBOLD.into())),
            Self::Title => FontId::new(20.0, FontFamily::Name(FAMILY_SEMIBOLD.into())),
            Self::Section => FontId::new(15.0, FontFamily::Name(FAMILY_SEMIBOLD.into())),
            Self::LabelStrong => FontId::new(13.5, FontFamily::Name(FAMILY_SEMIBOLD.into())),
            Self::Body => FontId::new(13.5, FontFamily::Proportional),
            Self::BodySmall => FontId::new(12.5, FontFamily::Proportional),
            Self::Caption => FontId::new(11.0, FontFamily::Name(FAMILY_SEMIBOLD.into())),
            Self::Mono => FontId::new(12.5, FontFamily::Monospace),
            Self::MonoSmall => FontId::new(11.5, FontFamily::Monospace),
        }
    }

    /// Creates a [`RichText`] pre-styled with this role's font.
    pub fn text(self, content: impl Into<String>) -> RichText {
        RichText::new(content).font(self.font())
    }
}

/// Installs native OS regular, semibold, and monospace fonts into `ctx`.
///
/// Falls back cleanly to `egui`'s embedded default fonts if none of the
/// platform candidates exist.
pub fn install_fonts(ctx: &Context) {
    let mut defs = FontDefinitions::default();

    let regular_candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\arial.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        ]
    } else {
        &[
            "/usr/share/fonts/truetype/inter/Inter-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ]
    };

    let semibold_candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\seguisb.ttf",
            r"C:\Windows\Fonts\segoeuib.ttf",
            r"C:\Windows\Fonts\arialbd.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        ]
    } else {
        &[
            "/usr/share/fonts/truetype/inter/Inter-SemiBold.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ]
    };

    let mono_candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\CascadiaMono.ttf",
            r"C:\Windows\Fonts\consola.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/SFNSMono.ttf",
            "/System/Library/Fonts/Supplemental/Courier New.ttf",
        ]
    } else {
        &[
            "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ]
    };

    if let Some(bytes) = load_first_existing(regular_candidates) {
        defs.font_data.insert(
            "lf-regular".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        if let Some(family) = defs.families.get_mut(&FontFamily::Proportional) {
            family.insert(0, "lf-regular".to_owned());
        }
    }

    let mut semibold_stack = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Some(bytes) = load_first_existing(semibold_candidates) {
        defs.font_data.insert(
            "lf-semibold".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        semibold_stack.insert(0, "lf-semibold".to_owned());
    }
    defs.families
        .insert(FontFamily::Name(FAMILY_SEMIBOLD.into()), semibold_stack);

    if let Some(bytes) = load_first_existing(mono_candidates) {
        defs.font_data
            .insert("lf-mono".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(family) = defs.families.get_mut(&FontFamily::Monospace) {
            family.insert(0, "lf-mono".to_owned());
        }
    }

    ctx.set_fonts(defs);
}

fn load_first_existing(paths: &[&str]) -> Option<Vec<u8>> {
    for candidate in paths {
        let path = Path::new(candidate);
        if path.is_file()
            && let Ok(bytes) = std::fs::read(path)
        {
            return Some(bytes);
        }
    }
    None
}
