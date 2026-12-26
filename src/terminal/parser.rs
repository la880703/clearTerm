use vte::{Params, Parser, Perform};

use super::cell::CellFlags;
use super::color::{Color, Rgb};
use super::grid::{Charset, CursorShape, MouseMode, Terminal};

pub struct VtProcessor {
    parser: Parser,
    last_printed_char: Option<char>,
}

impl VtProcessor {
    pub fn new() -> Self {
        Self {
            parser: Parser::new(),
            last_printed_char: None,
        }
    }

    pub fn advance(&mut self, term: &mut Terminal, bytes: &[u8]) {
        let mut performer = TermPerformer {
            term,
            last_printed_char: &mut self.last_printed_char,
        };
        for &b in bytes {
            self.parser.advance(&mut performer, b);
        }
    }
}

struct TermPerformer<'a> {
    term: &'a mut Terminal,
    last_printed_char: &'a mut Option<char>,
}

impl<'a> TermPerformer<'a> {
    fn param_or(params: &Params, idx: usize, default: u16) -> u16 {
        params
            .iter()
            .nth(idx)
            .and_then(|sub| sub.first().copied())
            .filter(|&v| v != 0)
            .unwrap_or(default)
    }

    fn param_raw(params: &Params, idx: usize, default: u16) -> u16 {
        params
            .iter()
            .nth(idx)
            .and_then(|sub| sub.first().copied())
            .unwrap_or(default)
    }

    fn handle_sgr(&mut self, params: &Params) {
        if params.is_empty() {
            self.reset_sgr();
            return;
        }
        let mut iter = params.iter();
        while let Some(sub) = iter.next() {
            let code = sub.first().copied().unwrap_or(0);
            match code {
                0 => self.reset_sgr(),
                1 => self.term.flags.insert(CellFlags::BOLD),
                2 => self.term.flags.insert(CellFlags::DIM),
                3 => self.term.flags.insert(CellFlags::ITALIC),
                4 => self.term.flags.insert(CellFlags::UNDERLINE),
                5 | 6 => self.term.flags.insert(CellFlags::BLINK),
                7 => self.term.flags.insert(CellFlags::INVERSE),
                8 => self.term.flags.insert(CellFlags::HIDDEN),
                9 => self.term.flags.insert(CellFlags::STRIKETHROUGH),
                21 => self.term.flags.insert(CellFlags::UNDERLINE),
                22 => {
                    self.term.flags.remove(CellFlags::BOLD | CellFlags::DIM);
                }
                23 => self.term.flags.remove(CellFlags::ITALIC),
                24 => self.term.flags.remove(CellFlags::UNDERLINE),
                25 => self.term.flags.remove(CellFlags::BLINK),
                27 => self.term.flags.remove(CellFlags::INVERSE),
                28 => self.term.flags.remove(CellFlags::HIDDEN),
                29 => self.term.flags.remove(CellFlags::STRIKETHROUGH),
                30..=37 => self.term.fg = Color::Indexed((code - 30) as u8),
                38 => {
                    if let Some(c) = parse_extended_color(sub, &mut iter) {
                        self.term.fg = c;
                    }
                }
                39 => self.term.fg = Color::DefaultFg,
                40..=47 => self.term.bg = Color::Indexed((code - 40) as u8),
                48 => {
                    if let Some(c) = parse_extended_color(sub, &mut iter) {
                        self.term.bg = c;
                    }
                }
                49 => self.term.bg = Color::DefaultBg,
                90..=97 => self.term.fg = Color::Indexed((code - 90 + 8) as u8),
                100..=107 => self.term.bg = Color::Indexed((code - 100 + 8) as u8),
                _ => {}
            }
        }
    }

    fn reset_sgr(&mut self) {
        self.term.fg = Color::DefaultFg;
        self.term.bg = Color::DefaultBg;
        self.term.flags.clear_style();
    }

    fn set_private_mode(&mut self, mode: u16, enable: bool) {
        match mode {
            1 => self.term.modes.app_cursor_keys = enable,
            6 => {
                self.term.modes.origin_mode = enable;
                self.term.set_cursor_position(1, 1);
            }
            7 => self.term.modes.auto_wrap = enable,
            12 => {
                self.term.cursor.blinking = enable;
                self.term.mark_dirty();
            }
            25 => {
                self.term.cursor.visible = enable;
                self.term.mark_dirty();
            }
            47 | 1047 => {
                if enable {
                    self.term.enter_alt_screen(false, mode == 1047);
                } else {
                    self.term.exit_alt_screen(false);
                }
            }
            1048 => {
                if enable {
                    self.term.save_cursor();
                } else {
                    self.term.restore_cursor();
                }
            }
            1049 => {
                if enable {
                    self.term.enter_alt_screen(true, true);
                } else {
                    self.term.exit_alt_screen(true);
                }
            }
            1000 => {
                self.term.modes.mouse_mode = if enable { MouseMode::X10 } else { MouseMode::None };
            }
            1002 => {
                self.term.modes.mouse_mode = if enable {
                    MouseMode::ButtonEvent
                } else {
                    MouseMode::None
                };
            }
            1003 => {
                self.term.modes.mouse_mode = if enable {
                    MouseMode::AnyEvent
                } else {
                    MouseMode::None
                };
            }
            1004 => self.term.modes.focus_events = enable,
            1006 => self.term.modes.mouse_sgr = enable,
            2004 => self.term.modes.bracketed_paste = enable,
            2026 => self.term.modes.synchronized_output = enable,
            _ => {}
        }
    }

    fn set_ansi_mode(&mut self, mode: u16, enable: bool) {
        match mode {
            4 => self.term.modes.insert_mode = enable,
            20 => self.term.modes.linefeed_newline = enable,
            _ => {}
        }
    }
}

fn parse_extended_color<'a, I>(first_sub: &[u16], iter: &mut I) -> Option<Color>
where
    I: Iterator<Item = &'a [u16]>,
{
    // Colon-separated subparameters: 38:5:idx or 38:2:cs:r:g:b or 38:2:r:g:b
    if first_sub.len() >= 2 {
        match first_sub[1] {
            5 if first_sub.len() >= 3 => {
                return Some(Color::Indexed((first_sub[2] & 0xFF) as u8));
            }
            2 => {
                if first_sub.len() >= 6 {
                    return Some(Color::Rgb(Rgb::new(
                        (first_sub[3] & 0xFF) as u8,
                        (first_sub[4] & 0xFF) as u8,
                        (first_sub[5] & 0xFF) as u8,
                    )));
                } else if first_sub.len() >= 5 {
                    return Some(Color::Rgb(Rgb::new(
                        (first_sub[2] & 0xFF) as u8,
                        (first_sub[3] & 0xFF) as u8,
                        (first_sub[4] & 0xFF) as u8,
                    )));
                }
            }
            _ => return None,
        }
    }

    // Semicolon-separated parameters: 38;5;idx or 38;2;r;g;b
    let mode = iter.next()?.first().copied()?;
    match mode {
        5 => {
            let idx = iter.next()?.first().copied()?;
            Some(Color::Indexed((idx & 0xFF) as u8))
        }
        2 => {
            let r = iter.next()?.first().copied()?;
            let g = iter.next()?.first().copied()?;
            let b = iter.next()?.first().copied()?;
            Some(Color::Rgb(Rgb::new(
                (r & 0xFF) as u8,
                (g & 0xFF) as u8,
                (b & 0xFF) as u8,
            )))
        }
        _ => None,
    }
}

impl<'a> Perform for TermPerformer<'a> {
    fn print(&mut self, c: char) {
        self.term.put_char(c);
        *self.last_printed_char = Some(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            0x07 => {
                // BEL
                self.term.bell_count = self.term.bell_count.wrapping_add(1);
                self.term.mark_dirty();
            }
            0x08 => self.term.backspace(),
            0x09 => self.term.horizontal_tab(1),
            0x0A | 0x0B | 0x0C => self.term.linefeed(),
            0x0D => self.term.carriage_return(),
            0x0E => self.term.active_g1 = true,  // SO (Shift Out)
            0x0F => self.term.active_g1 = false, // SI (Shift In)
            _ => {}
        }
    }

    fn hook(&mut self, _params: &Params, _intermediates: &[u8], _ignore: bool, _action: char) {}
    fn put(&mut self, _byte: u8) {}
    fn unhook(&mut self) {}

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        if params.is_empty() {
            return;
        }
        match params[0] {
            b"0" | b"1" | b"2" | b"30" => {
                let title = if params.len() > 1 {
                    let joined: Vec<String> = params[1..]
                        .iter()
                        .map(|p| String::from_utf8_lossy(p).into_owned())
                        .collect();
                    sanitize_window_title(&joined.join(";"))
                } else {
                    String::new()
                };
                match params[0] {
                    b"0" => {
                        if self.term.title != title || self.term.icon_title != title {
                            self.term.title = title.clone();
                            self.term.icon_title = title;
                            self.term.mark_dirty();
                        }
                    }
                    b"2" | b"30" => {
                        if self.term.title != title {
                            self.term.title = title;
                            self.term.mark_dirty();
                        }
                    }
                    b"1" => {
                        if self.term.icon_title != title {
                            self.term.icon_title = title;
                            self.term.mark_dirty();
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        if ignore {
            return;
        }
        let is_private = intermediates.first() == Some(&b'?');
        let is_gt = intermediates.first() == Some(&b'>');
        let is_space = intermediates.first() == Some(&b' ');

        if is_private {
            match action {
                'h' => {
                    for sub in params.iter() {
                        if let Some(&m) = sub.first() {
                            self.set_private_mode(m, true);
                        }
                    }
                }
                'l' => {
                    for sub in params.iter() {
                        if let Some(&m) = sub.first() {
                            self.set_private_mode(m, false);
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        if is_space && action == 'q' {
            // DECSCUSR cursor shape
            let ps = Self::param_raw(params, 0, 0);
            let (shape, blink) = match ps {
                0 | 1 => (CursorShape::Block, true),
                2 => (CursorShape::Block, false),
                3 => (CursorShape::Underline, true),
                4 => (CursorShape::Underline, false),
                5 => (CursorShape::Bar, true),
                6 => (CursorShape::Bar, false),
                _ => (CursorShape::Block, true),
            };
            self.term.cursor.shape = shape;
            self.term.cursor.blinking = blink;
            self.term.mark_dirty();
            return;
        }

        if is_gt && action == 'c' {
            // Secondary DA (xterm-compatible)
            self.term
                .pending_responses
                .push(b"\x1b[>0;100;0c".to_vec());
            return;
        }

        if !intermediates.is_empty() && intermediates != [b'!'] {
            return;
        }

        if intermediates == [b'!'] && action == 'p' {
            // DECSTR soft reset
            self.term.reset();
            return;
        }

        match action {
            '@' => {
                // ICH: Insert blank characters
                let n = Self::param_or(params, 0, 1) as usize;
                self.term.insert_blank_chars(n);
            }
            'A' => {
                // CUU: Cursor Up
                let n = Self::param_or(params, 0, 1) as usize;
                let top = if self.term.cursor.row >= self.term.scroll_top {
                    self.term.scroll_top
                } else {
                    0
                };
                self.term.cursor.row = self.term.cursor.row.saturating_sub(n).max(top);
                self.term.cursor.pending_wrap = false;
                self.term.mark_dirty();
            }
            'B' | 'e' => {
                // CUD / VPR: Cursor Down
                let n = Self::param_or(params, 0, 1) as usize;
                let bottom = if self.term.cursor.row <= self.term.scroll_bottom {
                    self.term.scroll_bottom
                } else {
                    self.term.rows.saturating_sub(1)
                };
                self.term.cursor.row = (self.term.cursor.row + n).min(bottom);
                self.term.cursor.pending_wrap = false;
                self.term.mark_dirty();
            }
            'C' | 'a' => {
                // CUF / HPR: Cursor Forward
                let n = Self::param_or(params, 0, 1) as usize;
                self.term.cursor.col = (self.term.cursor.col + n).min(self.term.cols - 1);
                self.term.cursor.pending_wrap = false;
                self.term.mark_dirty();
            }
            'D' => {
                // CUB: Cursor Backward
                let n = Self::param_or(params, 0, 1) as usize;
                self.term.cursor.col = self.term.cursor.col.saturating_sub(n);
                self.term.cursor.pending_wrap = false;
                self.term.mark_dirty();
            }
            'E' => {
                // CNL: Cursor Next Line
                let n = Self::param_or(params, 0, 1) as usize;
                let bottom = self.term.scroll_bottom;
                self.term.cursor.row = (self.term.cursor.row + n).min(bottom);
                self.term.cursor.col = 0;
                self.term.cursor.pending_wrap = false;
                self.term.mark_dirty();
            }
            'F' => {
                // CPL: Cursor Preceding Line
                let n = Self::param_or(params, 0, 1) as usize;
                let top = self.term.scroll_top;
                self.term.cursor.row = self.term.cursor.row.saturating_sub(n).max(top);
                self.term.cursor.col = 0;
                self.term.cursor.pending_wrap = false;
                self.term.mark_dirty();
            }
            'G' | '`' => {
                // CHA / HPA: Cursor Horizontal Absolute (1-based)
                let col = Self::param_or(params, 0, 1) as usize;
                self.term.cursor.col = col.saturating_sub(1).min(self.term.cols - 1);
                self.term.cursor.pending_wrap = false;
                self.term.mark_dirty();
            }
            'H' | 'f' => {
                // CUP / HVP: Cursor Position (1-based row;col)
                let row = Self::param_or(params, 0, 1) as usize;
                let col = Self::param_or(params, 1, 1) as usize;
                self.term.set_cursor_position(row, col);
            }
            'I' => {
                // CHT: Forward tab
                let n = Self::param_or(params, 0, 1) as usize;
                self.term.horizontal_tab(n);
            }
            'J' => {
                // ED: Erase in Display
                let mode = Self::param_raw(params, 0, 0);
                self.term.erase_in_display(mode);
            }
            'K' => {
                // EL: Erase in Line
                let mode = Self::param_raw(params, 0, 0);
                self.term.erase_in_line(mode);
            }
            'L' => {
                // IL: Insert Lines
                let n = Self::param_or(params, 0, 1) as usize;
                self.term.insert_lines(n);
            }
            'M' => {
                // DL: Delete Lines
                let n = Self::param_or(params, 0, 1) as usize;
                self.term.delete_lines(n);
            }
            'P' => {
                // DCH: Delete Characters
                let n = Self::param_or(params, 0, 1) as usize;
                self.term.delete_chars(n);
            }
            'S' => {
                // SU: Scroll Up
                let n = Self::param_or(params, 0, 1) as usize;
                self.term
                    .scroll_up_region(self.term.scroll_top, self.term.scroll_bottom, n);
            }
            'T' => {
                // SD: Scroll Down
                let n = Self::param_or(params, 0, 1) as usize;
                self.term
                    .scroll_down_region(self.term.scroll_top, self.term.scroll_bottom, n);
            }
            'X' => {
                // ECH: Erase Characters
                let n = Self::param_or(params, 0, 1) as usize;
                self.term.erase_chars(n);
            }
            'Z' => {
                // CBT: Backward Tab
                let n = Self::param_or(params, 0, 1) as usize;
                self.term.backward_tab(n);
            }
            'b' => {
                // REP: Repeat preceding graphic character
                if let Some(ch) = *self.last_printed_char {
                    let n = (Self::param_or(params, 0, 1) as usize).min(self.term.cols * self.term.rows);
                    for _ in 0..n {
                        self.term.put_char(ch);
                    }
                }
            }
            'c' => {
                // Primary DA: VT220 with ANSI color
                if Self::param_raw(params, 0, 0) == 0 {
                    self.term
                        .pending_responses
                        .push(b"\x1b[?62;22c".to_vec());
                }
            }
            'd' => {
                // VPA: Vertical Position Absolute (1-based)
                let row = Self::param_or(params, 0, 1) as usize;
                let min_row = if self.term.modes.origin_mode {
                    self.term.scroll_top
                } else {
                    0
                };
                let max_row = if self.term.modes.origin_mode {
                    self.term.scroll_bottom
                } else {
                    self.term.rows.saturating_sub(1)
                };
                self.term.cursor.row = (min_row + row.saturating_sub(1)).clamp(min_row, max_row);
                self.term.cursor.pending_wrap = false;
                self.term.mark_dirty();
            }
            'g' => {
                // TBC: Tab Clear
                match Self::param_raw(params, 0, 0) {
                    0 => {
                        let c = self.term.cursor.col;
                        if c < self.term.tab_stops.len() {
                            self.term.tab_stops[c] = false;
                        }
                    }
                    3 => {
                        for stop in &mut self.term.tab_stops {
                            *stop = false;
                        }
                    }
                    _ => {}
                }
            }
            'h' => {
                for sub in params.iter() {
                    if let Some(&m) = sub.first() {
                        self.set_ansi_mode(m, true);
                    }
                }
            }
            'l' => {
                for sub in params.iter() {
                    if let Some(&m) = sub.first() {
                        self.set_ansi_mode(m, false);
                    }
                }
            }
            'm' => self.handle_sgr(params),
            'n' => {
                // DSR: Device Status Report
                match Self::param_raw(params, 0, 0) {
                    5 => {
                        self.term.pending_responses.push(b"\x1b[0n".to_vec());
                    }
                    6 => {
                        let row_1 = if self.term.modes.origin_mode {
                            self.term.cursor.row.saturating_sub(self.term.scroll_top) + 1
                        } else {
                            self.term.cursor.row + 1
                        };
                        let col_1 = self.term.cursor.col + 1;
                        let reply = format!("\x1b[{};{}R", row_1, col_1);
                        self.term.pending_responses.push(reply.into_bytes());
                    }
                    _ => {}
                }
            }
            'r' => {
                // DECSTBM: Set Top and Bottom Margins
                let top = Self::param_or(params, 0, 1) as usize;
                let bottom = Self::param_or(params, 1, self.term.rows as u16) as usize;
                self.term
                    .set_scroll_region(top.saturating_sub(1), bottom.saturating_sub(1));
            }
            's' => self.term.save_cursor(),
            't' => {
                // XTWINOPS title stack push/pop (used by Vim, tmux, bash/zsh over SSH)
                let ps1 = Self::param_raw(params, 0, 0);
                let ps2 = Self::param_raw(params, 1, 0);
                match ps1 {
                    22 if matches!(ps2, 0 | 2) => self.term.push_title(),
                    23 if matches!(ps2, 0 | 2) => self.term.pop_title(),
                    _ => {}
                }
            }
            'u' => self.term.restore_cursor(),
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        if ignore {
            return;
        }
        match (intermediates, byte) {
            ([], b'7') => self.term.save_cursor(),
            ([], b'8') => self.term.restore_cursor(),
            ([], b'D') => self.term.linefeed(), // IND
            ([], b'E') => {
                // NEL
                self.term.carriage_return();
                self.term.linefeed();
            }
            ([], b'H') => {
                // HTS
                let c = self.term.cursor.col;
                if c < self.term.tab_stops.len() {
                    self.term.tab_stops[c] = true;
                }
            }
            ([], b'M') => self.term.reverse_index(), // RI
            ([], b'c') => self.term.reset(),         // RIS
            ([], b'=') => self.term.modes.app_keypad = true,
            ([], b'>') => self.term.modes.app_keypad = false,
            ([b'('], b'0') => self.term.g0 = Charset::DecSpecialGraphics,
            ([b'('], b'B') | ([b'('], b'A') => self.term.g0 = Charset::Ascii,
            ([b')'], b'0') => self.term.g1 = Charset::DecSpecialGraphics,
            ([b')'], b'B') | ([b')'], b'A') => self.term.g1 = Charset::Ascii,
            _ => {}
        }
    }
}

fn sanitize_window_title(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(200));
    let mut count = 0usize;
    for ch in raw.chars() {
        if ch == '\0' {
            break;
        }
        if ch.is_control() {
            if matches!(ch, '\t' | '\r' | '\n') {
                cleaned.push(' ');
                count += 1;
            }
        } else {
            cleaned.push(ch);
            count += 1;
        }
        if count >= 200 {
            break;
        }
    }
    cleaned.trim().to_string()
}
