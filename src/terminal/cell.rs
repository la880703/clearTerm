use super::color::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellFlags(u16);

impl CellFlags {
    pub const BOLD: u16 = 1 << 0;
    pub const DIM: u16 = 1 << 1;
    pub const ITALIC: u16 = 1 << 2;
    pub const UNDERLINE: u16 = 1 << 3;
    pub const BLINK: u16 = 1 << 4;
    pub const INVERSE: u16 = 1 << 5;
    pub const HIDDEN: u16 = 1 << 6;
    pub const STRIKETHROUGH: u16 = 1 << 7;
    /// Leading cell of a double-width character (e.g., Hangul/CJK)
    pub const WIDE_CHAR: u16 = 1 << 8;
    /// Trailing spacer cell of a double-width character
    pub const WIDE_CHAR_SPACER: u16 = 1 << 9;

    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn contains(self, bits: u16) -> bool {
        (self.0 & bits) == bits
    }

    pub fn insert(&mut self, bits: u16) {
        self.0 |= bits;
    }

    pub fn remove(&mut self, bits: u16) {
        self.0 &= !bits;
    }

    pub fn clear_style(&mut self) {
        self.0 &= Self::WIDE_CHAR | Self::WIDE_CHAR_SPACER;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub c: char,
    pub fg: Color,
    pub bg: Color,
    pub flags: CellFlags,
    /// Optional combining marks (NFD accents, Hangul Jamo combining, ZWJ sequences)
    pub combining: Option<Box<Vec<char>>>,
}

impl Default for Cell {
    fn default() -> Self {
        Self::blank(Color::DefaultFg, Color::DefaultBg)
    }
}

impl Cell {
    pub fn blank(fg: Color, bg: Color) -> Self {
        Self {
            c: ' ',
            fg,
            bg,
            flags: CellFlags::empty(),
            combining: None,
        }
    }

    pub fn is_wide(&self) -> bool {
        self.flags.contains(CellFlags::WIDE_CHAR)
    }

    pub fn is_wide_spacer(&self) -> bool {
        self.flags.contains(CellFlags::WIDE_CHAR_SPACER)
    }

    pub fn is_default_blank(&self) -> bool {
        self.c == ' '
            && self.combining.is_none()
            && !self.is_wide()
            && !self.is_wide_spacer()
    }

    pub fn push_combining(&mut self, ch: char) {
        match &mut self.combining {
            Some(v) => {
                if v.len() < 8 {
                    v.push(ch);
                }
            }
            None => {
                self.combining = Some(Box::new(vec![ch]));
            }
        }
    }
}
