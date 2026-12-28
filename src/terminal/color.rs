use crate::config::ColorThemeId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Win32 COLORREF (0x00BBGGRR)
    pub const fn to_colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
    }

    pub const fn dim(self) -> Self {
        Self {
            r: (self.r as u16 * 2 / 3) as u8,
            g: (self.g as u16 * 2 / 3) as u8,
            b: (self.b as u16 * 2 / 3) as u8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    DefaultFg,
    DefaultBg,
    Indexed(u8),
    Rgb(Rgb),
}

#[derive(Debug, Clone)]
pub struct ThemePalette {
    pub default_fg: Rgb,
    pub default_bg: Rgb,
    pub cursor_bg: Rgb,
    pub cursor_fg: Rgb,
    pub selection_bg: Rgb,
    pub selection_fg: Rgb,
    pub ansi: [Rgb; 16],
    /// Optional foreground-only overrides for standard ANSI 0..7 colors so non-bold foregrounds
    /// remain vivid and high-contrast on dark backgrounds while keeping darker ANSI backgrounds intact.
    pub ansi_fg_override: Option<[Rgb; 8]>,
}

impl ThemePalette {
    pub fn for_theme(id: ColorThemeId) -> Self {
        match id {
            ColorThemeId::ClassicDark => Self {
                default_fg: Rgb::new(224, 224, 224), // #E0E0E0
                default_bg: Rgb::new(0, 0, 0),
                cursor_bg: Rgb::new(128, 255, 128),  // #80FF80
                cursor_fg: Rgb::new(0, 0, 0),
                selection_bg: Rgb::new(38, 79, 120),
                selection_fg: Rgb::new(255, 255, 255),
                ansi: [
                    // 0..7: Background-safe classic tones (used for 40m..47m BG)
                    Rgb::new(0, 0, 0),       // 0 Black
                    Rgb::new(187, 0, 0),     // 1 Red (BG)
                    Rgb::new(0, 187, 0),     // 2 Green (BG)
                    Rgb::new(187, 187, 0),   // 3 Yellow (BG)
                    Rgb::new(32, 80, 184),   // 4 Blue (BG)
                    Rgb::new(187, 0, 187),   // 5 Magenta (BG)
                    Rgb::new(0, 187, 187),   // 6 Cyan (BG)
                    Rgb::new(187, 187, 187), // 7 White (BG)
                    // 8..15: Bright / Bold (1m) pastel tones, clearly brighter & distinct from 0..7 FG
                    Rgb::new(144, 144, 144), // 8 Bright Black (#909090)
                    Rgb::new(255, 128, 128), // 9 Bright Red (#FF8080)
                    Rgb::new(128, 255, 128), // 10 Bright Green (#80FF80)
                    Rgb::new(255, 255, 128), // 11 Bright Yellow (#FFFF80)
                    Rgb::new(140, 180, 255), // 12 Bright Blue (#8CB4FF)
                    Rgb::new(255, 128, 255), // 13 Bright Magenta (#FF80FF)
                    Rgb::new(128, 255, 255), // 14 Bright Cyan (#80FFFF)
                    Rgb::new(255, 255, 255), // 15 Bright White (#FFFFFF)
                ],
                // 0..7 FG (non-bold 0m): Vivid primary colors with crisp contrast on pure black
                ansi_fg_override: Some([
                    Rgb::new(0, 0, 0),       // 0 Black (#000000)
                    Rgb::new(224, 64, 64),   // 1 Red (#E04040)
                    Rgb::new(64, 224, 64),   // 2 Green (#40E040)
                    Rgb::new(224, 224, 0),   // 3 Yellow (#E0E000)
                    Rgb::new(74, 116, 255),  // 4 Blue (#4A74FF)
                    Rgb::new(224, 64, 224),  // 5 Magenta (#E040E0)
                    Rgb::new(64, 224, 224),  // 6 Cyan (#40E0E0)
                    Rgb::new(224, 224, 224), // 7 White (#E0E0E0)
                ]),
            },
            ColorThemeId::HighContrastBlack => Self {
                default_fg: Rgb::new(255, 255, 255),
                default_bg: Rgb::new(0, 0, 0),
                cursor_bg: Rgb::new(255, 255, 0),
                cursor_fg: Rgb::new(0, 0, 0),
                selection_bg: Rgb::new(255, 255, 0),
                selection_fg: Rgb::new(0, 0, 0),
                ansi: [
                    Rgb::new(0, 0, 0),
                    Rgb::new(255, 80, 80),
                    Rgb::new(0, 255, 0),
                    Rgb::new(255, 255, 0),
                    Rgb::new(100, 180, 255),
                    Rgb::new(255, 100, 255),
                    Rgb::new(0, 255, 255),
                    Rgb::new(255, 255, 255),
                    Rgb::new(160, 160, 160),
                    Rgb::new(255, 120, 120),
                    Rgb::new(120, 255, 120),
                    Rgb::new(255, 255, 120),
                    Rgb::new(150, 210, 255),
                    Rgb::new(255, 150, 255),
                    Rgb::new(150, 255, 255),
                    Rgb::new(255, 255, 255),
                ],
                ansi_fg_override: None,
            },
            ColorThemeId::HighContrastWhite => Self {
                default_fg: Rgb::new(0, 0, 0),
                default_bg: Rgb::new(255, 255, 255),
                cursor_bg: Rgb::new(0, 0, 0),
                cursor_fg: Rgb::new(255, 255, 255),
                selection_bg: Rgb::new(0, 0, 128),
                selection_fg: Rgb::new(255, 255, 255),
                ansi: [
                    Rgb::new(0, 0, 0),
                    Rgb::new(160, 0, 0),
                    Rgb::new(0, 120, 0),
                    Rgb::new(128, 96, 0),
                    Rgb::new(0, 0, 180),
                    Rgb::new(140, 0, 140),
                    Rgb::new(0, 110, 120),
                    Rgb::new(90, 90, 90),
                    Rgb::new(64, 64, 64),
                    Rgb::new(200, 0, 0),
                    Rgb::new(0, 150, 0),
                    Rgb::new(150, 110, 0),
                    Rgb::new(0, 0, 220),
                    Rgb::new(170, 0, 170),
                    Rgb::new(0, 140, 150),
                    Rgb::new(0, 0, 0),
                ],
                ansi_fg_override: None,
            },
            ColorThemeId::ClassicLight => Self {
                default_fg: Rgb::new(30, 30, 30),
                default_bg: Rgb::new(248, 248, 248),
                cursor_bg: Rgb::new(30, 30, 30),
                cursor_fg: Rgb::new(248, 248, 248),
                selection_bg: Rgb::new(173, 214, 255),
                selection_fg: Rgb::new(0, 0, 0),
                ansi: [
                    Rgb::new(0, 0, 0),
                    Rgb::new(197, 15, 31),
                    Rgb::new(19, 161, 14),
                    Rgb::new(193, 156, 0),
                    Rgb::new(0, 55, 218),
                    Rgb::new(136, 23, 152),
                    Rgb::new(58, 150, 221),
                    Rgb::new(118, 118, 118),
                    Rgb::new(85, 85, 85),
                    Rgb::new(231, 72, 86),
                    Rgb::new(22, 198, 12),
                    Rgb::new(180, 150, 0),
                    Rgb::new(59, 120, 255),
                    Rgb::new(180, 0, 158),
                    Rgb::new(0, 150, 170),
                    Rgb::new(30, 30, 30),
                ],
                ansi_fg_override: None,
            },
        }
    }

    pub fn resolve_fg(&self, color: Color) -> Rgb {
        if let Color::Indexed(idx) = color {
            if idx < 8 {
                if let Some(ref fg_table) = self.ansi_fg_override {
                    return fg_table[idx as usize];
                }
            }
        }
        self.resolve(color)
    }

    pub fn resolve(&self, color: Color) -> Rgb {
        match color {
            Color::DefaultFg => self.default_fg,
            Color::DefaultBg => self.default_bg,
            Color::Rgb(rgb) => rgb,
            Color::Indexed(idx) => self.resolve_indexed(idx),
        }
    }

    pub fn resolve_indexed(&self, idx: u8) -> Rgb {
        if idx < 16 {
            return self.ansi[idx as usize];
        }
        if idx < 232 {
            let n = idx - 16;
            let r = n / 36;
            let g = (n % 36) / 6;
            let b = n % 6;
            const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
            return Rgb::new(LEVELS[r as usize], LEVELS[g as usize], LEVELS[b as usize]);
        }
        let gray = 8 + (idx - 232) * 10;
        Rgb::new(gray, gray, gray)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classic_dark_vivid_fg_pastel_bold_and_classic_bg() {
        let pal = ThemePalette::for_theme(ColorThemeId::ClassicDark);
        // Non-bold FG (0m) uses vivid high-contrast primaries
        assert_eq!(pal.resolve_fg(Color::Indexed(1)), Rgb::new(224, 64, 64));
        assert_eq!(pal.resolve_fg(Color::Indexed(2)), Rgb::new(64, 224, 64));
        assert_eq!(pal.resolve_fg(Color::Indexed(3)), Rgb::new(224, 224, 0));
        assert_eq!(pal.resolve_fg(Color::Indexed(4)), Rgb::new(74, 116, 255));
        assert_eq!(pal.resolve_fg(Color::Indexed(5)), Rgb::new(224, 64, 224));
        assert_eq!(pal.resolve_fg(Color::Indexed(6)), Rgb::new(64, 224, 224));
        // BG preserves deeper tones so light text remains readable
        assert_eq!(pal.resolve(Color::Indexed(1)), Rgb::new(187, 0, 0));
        assert_eq!(pal.resolve(Color::Indexed(4)), Rgb::new(32, 80, 184));
        // Bold/bright (1m) uses brighter pastel tones clearly distinct from 0..7 FG
        assert_eq!(pal.resolve_fg(Color::Indexed(9)), Rgb::new(255, 128, 128));
        assert_eq!(pal.resolve_fg(Color::Indexed(10)), Rgb::new(128, 255, 128));
        assert_eq!(pal.resolve_fg(Color::Indexed(11)), Rgb::new(255, 255, 128));
        assert_eq!(pal.resolve_fg(Color::Indexed(12)), Rgb::new(140, 180, 255));
        assert_eq!(pal.resolve_fg(Color::Indexed(13)), Rgb::new(255, 128, 255));
        assert_eq!(pal.resolve_fg(Color::Indexed(14)), Rgb::new(128, 255, 255));
    }
}
