//! Shared colour themes and accents for the companion window, Dynamic Notch,
//! confirmation card and welcome artwork.
//!
//! The active palette lives in one process-wide lock so every renderer (Rune,
//! tiny-skia and Win32) paints from the same theme without threading palette
//! arguments through each call. Palette values extend DESIGN.md's "phosphor"
//! plate (cobalt ground, warm ink) with a daylight plate and two alternate dark
//! grounds.

use novadive_core::{UiAccent, UiTheme};
use parking_lot::RwLock;
use std::sync::LazyLock;

pub type Rgb = (u8, u8, u8);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub theme: UiTheme,
    pub accent_kind: UiAccent,
    pub ground: Rgb,
    pub screen: Rgb,
    pub panel: Rgb,
    pub elevated: Rgb,
    pub hover: Rgb,
    pub ink: Rgb,
    pub accent: Rgb,
    pub proof: Rgb,
    pub live: Rgb,
    pub is_light: bool,
}

impl Palette {
    /// Pre-blend `fg` over `bg` for flat tiny-skia draws that carry no alpha.
    pub fn over(bg: Rgb, fg: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let c = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        (c(bg.0, fg.0), c(bg.1, fg.1), c(bg.2, fg.2))
    }

    pub fn over_ground(&self, fg: Rgb, t: f32) -> Rgb {
        Self::over(self.ground, fg, t)
    }

    pub fn over_panel(&self, fg: Rgb, t: f32) -> Rgb {
        Self::over(self.panel, fg, t)
    }

    pub fn line(&self) -> Rgb {
        self.over_ground(self.ink, if self.is_light { 0.22 } else { 0.26 })
    }

    pub fn dim(&self) -> Rgb {
        self.over_ground(self.ink, if self.is_light { 0.62 } else { 0.54 })
    }

    pub fn muted(&self) -> Rgb {
        self.over_ground(self.ink, if self.is_light { 0.74 } else { 0.72 })
    }

    pub fn border_alpha(&self) -> f32 {
        if self.is_light { 0.22 } else { 0.26 }
    }

    pub fn border_strong_alpha(&self) -> f32 {
        if self.is_light { 0.40 } else { 0.42 }
    }
}

fn accent_rgb(accent: UiAccent, is_light: bool) -> Rgb {
    match (accent, is_light) {
        (UiAccent::Ember, false) => (247, 185, 138),
        (UiAccent::Ember, true) => (142, 58, 66),
        (UiAccent::Cyan, false) => (124, 224, 230),
        (UiAccent::Cyan, true) => (8, 96, 106),
        (UiAccent::Jade, false) => (143, 224, 168),
        (UiAccent::Jade, true) => (20, 98, 62),
        (UiAccent::Rose, false) => (246, 166, 184),
        (UiAccent::Rose, true) => (146, 44, 78),
        (UiAccent::Iris, false) => (189, 169, 255),
        (UiAccent::Iris, true) => (75, 52, 152),
        (UiAccent::Gold, false) => (240, 203, 106),
        (UiAccent::Gold, true) => (122, 78, 0),
    }
}

pub fn preset(theme: UiTheme, accent_kind: UiAccent) -> Palette {
    let (ground, screen, panel, elevated, hover, ink, proof, live, is_light) = match theme {
        UiTheme::Phosphor => (
            (3, 14, 62),
            (10, 18, 21),
            (19, 27, 93),
            (37, 42, 100),
            (47, 50, 104),
            (250, 217, 182),
            (185, 111, 110),
            (179, 167, 172),
            false,
        ),
        UiTheme::Daylight => (
            (250, 217, 182),
            (255, 247, 236),
            (255, 255, 255),
            (244, 232, 215),
            (235, 218, 197),
            (10, 18, 21),
            (158, 74, 82),
            (107, 91, 122),
            true,
        ),
        UiTheme::Grove => (
            (4, 23, 18),
            (6, 31, 24),
            (12, 43, 33),
            (18, 56, 44),
            (26, 71, 55),
            (230, 239, 224),
            (217, 122, 108),
            (143, 184, 164),
            false,
        ),
        UiTheme::Dusk => (
            (22, 9, 34),
            (14, 6, 22),
            (37, 19, 56),
            (48, 26, 70),
            (61, 34, 87),
            (242, 228, 238),
            (224, 122, 136),
            (183, 168, 188),
            false,
        ),
    };
    Palette {
        theme,
        accent_kind,
        ground,
        screen,
        panel,
        elevated,
        hover,
        ink,
        accent: accent_rgb(accent_kind, is_light),
        proof,
        live,
        is_light,
    }
}

pub fn blurb(theme: UiTheme) -> &'static str {
    match theme {
        UiTheme::Phosphor => "Deep cobalt ground, warm ink.",
        UiTheme::Daylight => "Warm paper ground, dark ink.",
        UiTheme::Grove => "Deep forest ground, pale ink.",
        UiTheme::Dusk => "Aubergine midnight, rose ink.",
    }
}

pub fn parse_theme(raw: &str) -> Option<UiTheme> {
    let raw = raw.trim();
    UiTheme::ALL.into_iter().find(|t| t.id().eq_ignore_ascii_case(raw) || t.label().eq_ignore_ascii_case(raw))
}

pub fn parse_accent(raw: &str) -> Option<UiAccent> {
    let raw = raw.trim();
    UiAccent::ALL
        .into_iter()
        .find(|a| a.id().eq_ignore_ascii_case(raw) || a.label().eq_ignore_ascii_case(raw))
}

static ACTIVE: LazyLock<RwLock<Palette>> =
    LazyLock::new(|| RwLock::new(preset(UiTheme::default(), UiAccent::default())));

pub fn palette() -> Palette {
    *ACTIVE.read()
}

pub fn sync(theme: UiTheme, accent: UiAccent) -> Palette {
    let next = preset(theme, accent);
    let mut active = ACTIVE.write();
    if *active != next {
        *active = next;
    }
    next
}

pub fn accent_swatch(accent: UiAccent, is_light: bool) -> Rgb {
    accent_rgb(accent, is_light)
}

/// Stable small key for caching palette-dependent artwork.
pub fn key(p: &Palette) -> u32 {
    let theme = UiTheme::ALL.iter().position(|t| *t == p.theme).unwrap_or(0) as u32;
    let accent = UiAccent::ALL.iter().position(|a| *a == p.accent_kind).unwrap_or(0) as u32;
    (theme << 4) | accent
}

fn hex(rgb: Rgb) -> u32 {
    ((rgb.0 as u32) << 16) | ((rgb.1 as u32) << 8) | rgb.2 as u32
}

pub fn rune(rgb: Rgb) -> rune::Color {
    rune::Color::srgb(hex(rgb))
}

pub fn rune_alpha(rgb: Rgb, alpha: f32) -> rune::Color {
    rune(rgb).alpha(alpha)
}

#[cfg(test)]
mod tests {
    use super::*;
    use novadive_core::AppConfig;

    fn luminance(rgb: Rgb) -> f32 {
        let channel = |v: u8| {
            let x = v as f32 / 255.0;
            if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(rgb.0) + 0.7152 * channel(rgb.1) + 0.0722 * channel(rgb.2)
    }

    fn contrast(a: Rgb, b: Rgb) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn default_theme_is_the_phosphor_ember_plate() {
        let p = preset(UiTheme::Phosphor, UiAccent::Ember);
        assert_eq!(p.ground, (3, 14, 62));
        assert_eq!(p.panel, (19, 27, 93));
        assert_eq!(p.ink, (250, 217, 182));
        assert_eq!(p.accent, (247, 185, 138));
        assert!(!p.is_light);
    }

    #[test]
    fn every_theme_and_accent_keeps_text_and_accent_legible() {
        for theme in UiTheme::ALL {
            for accent in UiAccent::ALL {
                let p = preset(theme, accent);
                assert!(contrast(p.ink, p.ground) >= 10.0, "{:?}/{:?} ink/ground", theme, accent);
                assert!(contrast(p.ink, p.panel) >= 10.0, "{:?}/{:?} ink/panel", theme, accent);
                assert!(contrast(p.accent, p.ground) >= 4.5, "{:?}/{:?} accent/ground", theme, accent);
                assert!(contrast(p.accent, p.panel) >= 4.5, "{:?}/{:?} accent/panel", theme, accent);
                assert!(contrast(p.proof, p.panel) >= 4.0, "{:?} proof/panel", theme);
            }
        }
    }

    #[test]
    fn themes_and_accents_are_distinct() {
        let grounds: std::collections::HashSet<_> =
            UiTheme::ALL.into_iter().map(|t| preset(t, UiAccent::Ember).ground).collect();
        assert_eq!(grounds.len(), UiTheme::ALL.len());
        for theme in UiTheme::ALL {
            let accents: std::collections::HashSet<_> =
                UiAccent::ALL.into_iter().map(|a| preset(theme, a).accent).collect();
            assert_eq!(accents.len(), UiAccent::ALL.len());
        }
    }

    #[test]
    fn parse_accepts_ids_and_labels() {
        assert_eq!(parse_theme("daylight"), Some(UiTheme::Daylight));
        assert_eq!(parse_theme("Dusk"), Some(UiTheme::Dusk));
        assert_eq!(parse_theme("nope"), None);
        assert_eq!(parse_accent("cyan"), Some(UiAccent::Cyan));
        assert_eq!(parse_accent("Gold"), Some(UiAccent::Gold));
        assert_eq!(parse_accent("nope"), None);
    }

    #[test]
    fn legacy_config_without_theme_fields_loads_defaults() {
        let mut value = serde_json::to_value(AppConfig::default()).unwrap();
        let obj = value.as_object_mut().unwrap();
        obj.remove("theme");
        obj.remove("accent");
        let cfg: AppConfig = serde_json::from_value(value).unwrap();
        assert_eq!(cfg.theme, UiTheme::Phosphor);
        assert_eq!(cfg.accent, UiAccent::Ember);
    }
}
