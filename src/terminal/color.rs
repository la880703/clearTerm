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
}

impl ThemePalette {
    pub fn for_theme(id: ColorThemeId) -> Self {
        match id {
            ColorThemeId::ClassicDark => Self {
                default_fg: Rgb::new(220, 220, 220),
                default_bg: Rgb::new(0, 0, 0),
                cursor_bg: Rgb::new(0, 255, 0),
                cursor_fg: Rgb::new(0, 0, 0),
                selection_bg: Rgb::new(38, 79, 120),
                selection_fg: Rgb::new(255, 255, 255),
                ansi: [
                    Rgb::new(0, 0, 0),       // 0 Black
                    Rgb::new(187, 0, 0),     // 1 Red
                    Rgb::new(0, 187, 0),     // 2 Green
                    Rgb::new(187, 187, 0),   // 3 Yellow
                    Rgb::new(59, 120, 255),  // 4 Blue (readable on black)
                    Rgb::new(187, 0, 187),   // 5 Magenta
                    Rgb::new(0, 187, 187),   // 6 Cyan
                    Rgb::new(187, 187, 187), // 7 White
                    Rgb::new(85, 85, 85),    // 8 Bright Black
                    Rgb::new(255, 85, 85),   // 9 Bright Red
                    Rgb::new(85, 255, 85),   // 10 Bright Green
                    Rgb::new(255, 255, 85),  // 11 Bright Yellow
                    Rgb::new(114, 159, 255), // 12 Bright Blue
                    Rgb::new(255, 85, 255),  // 13 Bright Magenta
                    Rgb::new(85, 255, 255),  // 14 Bright Cyan
                    Rgb::new(255, 255, 255), // 15 Bright White
                ],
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
            },
        }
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
