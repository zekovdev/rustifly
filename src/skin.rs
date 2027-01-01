//! The looks to choose from. Each has its own colours for a dark and a light
//! window, its own material, and its own shapes; the views only ever ask the
//! [`Palette`] they are given.

use egui::Color32;

use crate::theme::Palette;

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum Skin {
    /// Quiet and dark, with a clear player.
    #[default]
    Rustifly,
    /// Every panel a clear sheet over the cover's colours.
    LiquidGlass,
    /// Black, white and nothing moving: the lightest on the machine.
    Onyx,
    /// Northern lights behind frosted glass.
    Aurora,
    /// Warm paper and amber.
    Vinyl,
    /// Ink with lit edges.
    Neon,
}

/// What a skin's window is made of. Veils say how much of the panel's colour
/// covers the liquid behind, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// No liquid at all: flat colours, and nothing for the GPU to keep.
    pub plain: bool,
    pub backdrop: f32,
    pub side: f32,
    /// The page's own sheet. Without one it lies on the window itself.
    pub page: Option<f32>,
    pub player: f32,
    pub card: f32,
    /// How much the panels bend the light at their edges. The player does
    /// so in full whenever `player_lens` says so.
    pub lens: f32,
    pub player_lens: f32,
    /// How clear the glass is and how bright its rim, from 0 to 1.
    pub shine: f32,
    /// How strongly the edges glow in the accent's colour.
    pub glow: f32,
    pub radius: f32,
    pub player_radius: f32,
    /// The corners of covers and of the tiles and controls around them.
    pub cover_radius: f32,
    /// How long a new song keeps the liquid moving, in seconds.
    pub settle: f64,
    /// The liquid keeps the skin's colours whatever plays; how far its hues
    /// lie from the accent, and to which side.
    pub hues: Option<f32>,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// The colours a skin sets itself; the rest follow from light or dark.
struct Inks {
    window: u32,
    panel: u32,
    overlay: u32,
    text: u32,
    secondary: u32,
    dim: u32,
    accent: u32,
    accent_hover: u32,
    on_accent: u32,
}

impl Skin {
    pub const ALL: [Self; 6] = [
        Self::Rustifly,
        Self::LiquidGlass,
        Self::Onyx,
        Self::Aurora,
        Self::Vinyl,
        Self::Neon,
    ];

    /// A proper name, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Self::Rustifly => "Rustifly",
            Self::LiquidGlass => "Liquid Glass",
            Self::Onyx => "Onyx",
            Self::Aurora => "Aurora",
            Self::Vinyl => "Vinyl",
            Self::Neon => "Neon",
        }
    }

    pub fn palette(self, dark: bool) -> Palette {
        let base = if dark {
            Palette::dark()
        } else {
            Palette::light()
        };
        let Some(inks) = self.inks(dark) else {
            return base;
        };
        let mut palette = Palette {
            skin: self,
            window: hex(inks.window),
            panel: hex(inks.panel),
            overlay: hex(inks.overlay),
            text: hex(inks.text),
            secondary: hex(inks.secondary),
            dim: hex(inks.dim),
            accent: hex(inks.accent),
            accent_hover: hex(inks.accent_hover),
            on_accent: hex(inks.on_accent),
            ..base
        };
        // Clear glass needs firmer surfaces to stand out from it.
        if self == Self::LiquidGlass && dark {
            palette.surface = Color32::from_white_alpha(20);
            palette.surface_hover = Color32::from_white_alpha(34);
            palette.surface_active = Color32::from_white_alpha(50);
            palette.outline = Color32::from_white_alpha(30);
        }
        palette
    }

    fn inks(self, dark: bool) -> Option<Inks> {
        let [
            window,
            panel,
            overlay,
            text,
            secondary,
            dim,
            accent,
            accent_hover,
            on_accent,
        ] = match (self, dark) {
            (Self::Rustifly, _) => return None,
            (Self::LiquidGlass, true) => [
                0x0b0a0e, 0x110f15, 0x1f1c25, 0xfaf8fb, 0xd2cdd9, 0xaaa4b3, 0xff9466, 0xffab86,
                0x220b02,
            ],
            (Self::LiquidGlass, false) => [
                0xfaf8f9, 0xffffff, 0xffffff, 0x17131a, 0x4f4855, 0x6a6271, 0xb53f14, 0x97330f,
                0xffffff,
            ],
            (Self::Onyx, true) => [
                0x000000, 0x000000, 0x161616, 0xffffff, 0xb8b8b8, 0x8f8f8f, 0xffffff, 0xd9d9d9,
                0x000000,
            ],
            (Self::Onyx, false) => [
                0xffffff, 0xffffff, 0xffffff, 0x0a0a0a, 0x4a4a4a, 0x6b6b6b, 0x0a0a0a, 0x303030,
                0xffffff,
            ],
            (Self::Aurora, true) => [
                0x07101a, 0x0a1622, 0x13232f, 0xeef7f7, 0xafc4cb, 0x86a0aa, 0x4fe3c1, 0x7cefd5,
                0x02201a,
            ],
            (Self::Aurora, false) => [
                0xf0f6f8, 0xffffff, 0xffffff, 0x0e1d24, 0x41565f, 0x5b7079, 0x0a7361, 0x075c4e,
                0xffffff,
            ],
            (Self::Vinyl, true) => [
                0x14100c, 0x1b1510, 0x2a2118, 0xf6ecdc, 0xccbca4, 0xa3937c, 0xf0a03c, 0xf7b763,
                0x241302,
            ],
            (Self::Vinyl, false) => [
                0xf6efe2, 0xfdf8ee, 0xfffbf3, 0x2a1f14, 0x5f4f3c, 0x74634c, 0x964a0e, 0x783a0a,
                0xffffff,
            ],
            (Self::Neon, true) => [
                0x08070d, 0x0d0b15, 0x1b1728, 0xf7f4ff, 0xc3bcd9, 0x978fb2, 0xff4fa3, 0xff7dba,
                0x2a0015,
            ],
            (Self::Neon, false) => [
                0xf9f7fd, 0xffffff, 0xffffff, 0x1a1426, 0x524a66, 0x6b6380, 0xbb1469, 0x980e54,
                0xffffff,
            ],
        };
        Some(Inks {
            window,
            panel,
            overlay,
            text,
            secondary,
            dim,
            accent,
            accent_hover,
            on_accent,
        })
    }

    pub fn material(self, dark: bool) -> Material {
        let calm = Material {
            plain: false,
            backdrop: if dark { 0.76 } else { 0.84 },
            side: if dark { 0.81 } else { 0.88 },
            page: None,
            player: if dark { 0.54 } else { 0.68 },
            card: 0.72,
            lens: 0.0,
            player_lens: 1.0,
            shine: 0.12,
            glow: 0.0,
            radius: 12.0,
            player_radius: 18.0,
            cover_radius: 8.0,
            settle: 7.0,
            hues: None,
        };
        match self {
            Self::Rustifly => calm,
            Self::LiquidGlass => Material {
                backdrop: 0.0,
                side: if dark { 0.50 } else { 0.62 },
                page: Some(if dark { 0.66 } else { 0.76 }),
                player: if dark { 0.10 } else { 0.40 },
                card: if dark { 0.55 } else { 0.72 },
                lens: 1.0,
                shine: 1.0,
                radius: 20.0,
                player_radius: 28.0,
                cover_radius: 12.0,
                settle: 20.0,
                ..calm
            },
            Self::Onyx => Material {
                plain: true,
                radius: 10.0,
                player_radius: 16.0,
                cover_radius: 6.0,
                ..calm
            },
            Self::Aurora => Material {
                backdrop: if dark { 0.58 } else { 0.80 },
                side: 0.62,
                player: if dark { 0.24 } else { 0.40 },
                card: 0.60,
                shine: 0.35,
                radius: 16.0,
                player_radius: 22.0,
                cover_radius: 10.0,
                settle: 14.0,
                hues: Some(-1.0),
                ..calm
            },
            Self::Vinyl => Material {
                backdrop: 0.88,
                side: 0.92,
                player: 0.62,
                player_lens: 0.0,
                radius: 6.0,
                player_radius: 10.0,
                cover_radius: 3.0,
                hues: Some(0.3),
                ..calm
            },
            Self::Neon => Material {
                backdrop: if dark { 0.82 } else { 0.90 },
                side: 0.84,
                player: if dark { 0.42 } else { 0.50 },
                shine: 0.25,
                glow: if dark { 0.55 } else { 0.25 },
                radius: 8.0,
                player_radius: 14.0,
                cover_radius: 5.0,
                settle: 10.0,
                hues: Some(1.0),
                ..calm
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color32) -> f32 {
        let linear = egui::Rgba::from(color);
        0.2126 * linear.r() + 0.7152 * linear.g() + 0.0722 * linear.b()
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
        a.max(b) / a.min(b)
    }

    #[test]
    fn every_skin_keeps_its_words_readable() {
        for skin in Skin::ALL {
            for dark in [true, false] {
                let palette = skin.palette(dark);
                assert_eq!((palette.skin, palette.dark), (skin, dark));
                for ground in [palette.window, palette.panel, palette.overlay] {
                    for ink in [palette.text, palette.secondary, palette.dim, palette.accent] {
                        let got = contrast(ink, ground);
                        assert!(
                            got >= 4.5,
                            "{skin:?} dark={dark}: {ink:?} on {ground:?} {got}"
                        );
                    }
                }
                assert!(
                    contrast(palette.on_accent, palette.accent) >= 4.5,
                    "{skin:?}"
                );
            }
        }
    }

    #[test]
    fn every_skin_is_its_own() {
        for (index, one) in Skin::ALL.iter().enumerate() {
            for other in &Skin::ALL[index + 1..] {
                assert_ne!(one.palette(true).accent, other.palette(true).accent);
                assert_ne!(one.material(true), other.material(true));
            }
        }
    }

    #[test]
    fn the_player_is_the_clearest_sheet() {
        for skin in Skin::ALL {
            for dark in [true, false] {
                let material = skin.material(dark);
                assert!(material.player < material.side, "{skin:?}");
                assert!(material.player < material.card, "{skin:?}");
            }
        }
    }
}
