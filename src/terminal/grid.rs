use std::collections::VecDeque;
use unicode_width::UnicodeWidthChar;

use super::cell::{Cell, CellFlags};
use super::color::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Bar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorState {
    pub row: usize,
    pub col: usize,
    pub visible: bool,
    pub blinking: bool,
    pub shape: CursorShape,
    /// VT100/xterm pending-wrap (xenl) flag when printing into last column
    pub pending_wrap: bool,
}

impl Default for CursorState {
    fn default() -> Self {
        Self {
            row: 0,
            col: 0,
            visible: true,
            blinking: true,
            shape: CursorShape::Block,
            pending_wrap: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charset {
    Ascii,
    DecSpecialGraphics,
}

#[derive(Debug, Clone, Copy)]
pub struct SavedCursor {
    pub row: usize,
    pub col: usize,
    pub pending_wrap: bool,
    pub fg: Color,
    pub bg: Color,
    pub flags: CellFlags,
    pub origin_mode: bool,
    pub auto_wrap: bool,
    pub g0: Charset,
    pub g1: Charset,
    pub active_g1: bool,
}

impl Default for SavedCursor {
    fn default() -> Self {
        Self {
            row: 0,
            col: 0,
            pending_wrap: false,
            fg: Color::DefaultFg,
            bg: Color::DefaultBg,
            flags: CellFlags::empty(),
            origin_mode: false,
            auto_wrap: true,
            g0: Charset::Ascii,
            g1: Charset::Ascii,
            active_g1: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseMode {
    None,
    X10,        // ?1000
    ButtonEvent,// ?1002
    AnyEvent,   // ?1003
}

#[derive(Debug, Clone, Copy)]
pub struct TerminalModes {
    pub app_cursor_keys: bool,  // ?1 DECCKM
    pub origin_mode: bool,      // ?6 DECOM
    pub auto_wrap: bool,        // ?7 DECAWM
    pub insert_mode: bool,      // CSI 4 h (IRM)
    pub linefeed_newline: bool, // CSI 20 h (LNM)
    pub bracketed_paste: bool,  // ?2004
    pub synchronized_output: bool, // ?2026
    pub app_keypad: bool,       // DECKPAM / DECKPNM
    pub mouse_mode: MouseMode,
    pub mouse_sgr: bool,        // ?1006
    pub focus_events: bool,     // ?1004
}

impl Default for TerminalModes {
    fn default() -> Self {
        Self {
            app_cursor_keys: false,
            origin_mode: false,
            auto_wrap: true,
            insert_mode: false,
            linefeed_newline: false,
            bracketed_paste: false,
            synchronized_output: false,
            app_keypad: false,
            mouse_mode: MouseMode::None,
            mouse_sgr: false,
            focus_events: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// True if this row soft-wrapped onto the next row
    pub wrapped: bool,
}

impl Row {
    pub fn blank(cols: usize, fg: Color, bg: Color) -> Self {
        Self {
            cells: vec![Cell::blank(fg, bg); cols],
            wrapped: false,
        }
    }

    pub fn resize(&mut self, new_cols: usize) {
        if self.cells.len() < new_cols {
            self.cells.resize(new_cols, Cell::default());
        } else if self.cells.len() > new_cols {
            self.cells.truncate(new_cols);
            // If truncation cut a wide char in half at the right edge, clean it up
            if let Some(last) = self.cells.last_mut() {
                if last.is_wide() {
                    *last = Cell::default();
                }
            }
        }
    }
}

pub const MAX_PENDING_RESPONSES: usize = 64;

pub struct Terminal {
    pub rows: usize,
    pub cols: usize,
    pub screen: Vec<Row>,
    pub alt_screen: Vec<Row>,
    pub in_alt_screen: bool,
    pub scrollback: VecDeque<Row>,
    pub max_scrollback: usize,
    pub cursor: CursorState,
    pub saved_primary_cursor: SavedCursor,
    pub saved_alt_cursor: SavedCursor,
    pub alt_entry_cursor: SavedCursor,
    pub fg: Color,
    pub bg: Color,
    pub flags: CellFlags,
    pub scroll_top: usize,
    pub scroll_bottom: usize,
    pub tab_stops: Vec<bool>,
    pub modes: TerminalModes,
    pub g0: Charset,
    pub g1: Charset,
    pub active_g1: bool,
    pub title: String,
    pub icon_title: String,
    pub title_stack: Vec<String>,
    pub generation: u64,
    pub total_scroll_count: u64,
    pub bell_count: u64,
    pub pending_responses: Vec<Vec<u8>>,
    pub dirty: bool,
}

impl Terminal {
    pub fn new(cols: usize, rows: usize, max_scrollback: usize) -> Self {
        let cols = cols.max(2);
        let rows = rows.max(1);
        let screen = (0..rows)
            .map(|_| Row::blank(cols, Color::DefaultFg, Color::DefaultBg))
            .collect();
        let alt_screen = (0..rows)
            .map(|_| Row::blank(cols, Color::DefaultFg, Color::DefaultBg))
            .collect();
        let tab_stops = default_tab_stops(cols);

        Self {
            rows,
            cols,
            screen,
            alt_screen,
            in_alt_screen: false,
            scrollback: VecDeque::with_capacity(max_scrollback.min(1024)),
            max_scrollback,
            cursor: CursorState::default(),
            saved_primary_cursor: SavedCursor::default(),
            saved_alt_cursor: SavedCursor::default(),
            alt_entry_cursor: SavedCursor::default(),
            fg: Color::DefaultFg,
            bg: Color::DefaultBg,
            flags: CellFlags::empty(),
            scroll_top: 0,
            scroll_bottom: rows - 1,
            tab_stops,
            modes: TerminalModes::default(),
            g0: Charset::Ascii,
            g1: Charset::Ascii,
            active_g1: false,
            title: String::new(),
            icon_title: String::new(),
            title_stack: Vec::new(),
            generation: 1,
            total_scroll_count: 0,
            bell_count: 0,
            pending_responses: Vec::new(),
            dirty: true,
        }
    }

    pub fn effective_title(&self) -> &str {
        if !self.title.is_empty() {
            &self.title
        } else {
            &self.icon_title
        }
    }

    pub fn push_title(&mut self) {
        if self.title_stack.len() >= 32 {
            self.title_stack.remove(0);
        }
        self.title_stack.push(self.title.clone());
    }

    pub fn pop_title(&mut self) {
        if let Some(prev) = self.title_stack.pop() {
            if self.title != prev {
                self.title = prev;
                self.mark_dirty();
            }
        }
    }

    pub fn active_screen(&self) -> &[Row] {
        if self.in_alt_screen {
            &self.alt_screen
        } else {
            &self.screen
        }
    }

    fn active_screen_mut(&mut self) -> &mut Vec<Row> {
        if self.in_alt_screen {
            &mut self.alt_screen
        } else {
            &mut self.screen
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn blank_cell(&self) -> Cell {
        Cell::blank(self.fg, self.bg)
    }

    pub fn reset(&mut self) {
        self.in_alt_screen = false;
        self.fg = Color::DefaultFg;
        self.bg = Color::DefaultBg;
        self.flags = CellFlags::empty();
        self.modes = TerminalModes::default();
        self.cursor = CursorState::default();
        self.saved_primary_cursor = SavedCursor::default();
        self.saved_alt_cursor = SavedCursor::default();
        self.scroll_top = 0;
        self.scroll_bottom = self.rows.saturating_sub(1);
        self.tab_stops = default_tab_stops(self.cols);
        self.g0 = Charset::Ascii;
        self.g1 = Charset::Ascii;
        self.active_g1 = false;
        for row in &mut self.screen {
            *row = Row::blank(self.cols, Color::DefaultFg, Color::DefaultBg);
        }
        for row in &mut self.alt_screen {
            *row = Row::blank(self.cols, Color::DefaultFg, Color::DefaultBg);
        }
        self.mark_dirty();
    }

    pub fn resize(&mut self, new_cols: usize, new_rows: usize) {
        let new_cols = new_cols.max(2);
        let new_rows = new_rows.max(1);
        if new_cols == self.cols && new_rows == self.rows {
            return;
        }

        // Resize primary screen rows
        for row in &mut self.screen {
            row.resize(new_cols);
        }
        if new_rows > self.rows {
            let extra = new_rows - self.rows;
            // Pull back from scrollback if available and not in alt screen
            let mut pulled = 0;
            if !self.in_alt_screen {
                while pulled < extra {
                    if let Some(mut old_row) = self.scrollback.pop_back() {
                        old_row.resize(new_cols);
                        self.screen.insert(0, old_row);
                        pulled += 1;
                    } else {
                        break;
                    }
                }
                self.cursor.row = (self.cursor.row + pulled).min(new_rows - 1);
            }
            while self.screen.len() < new_rows {
                self.screen
                    .push(Row::blank(new_cols, Color::DefaultFg, Color::DefaultBg));
            }
        } else if new_rows < self.rows {
            let remove = self.rows - new_rows;
            // Push top lines above cursor to scrollback when shrinking primary screen
            let can_push = if !self.in_alt_screen {
                remove.min(self.cursor.row)
            } else {
                0
            };
            for _ in 0..can_push {
                let top = self.screen.remove(0);
                self.push_scrollback(top);
            }
            if !self.in_alt_screen {
                self.cursor.row = self.cursor.row.saturating_sub(can_push);
            }
            self.screen.truncate(new_rows);
        }

        // Resize alternate screen
        for row in &mut self.alt_screen {
            row.resize(new_cols);
        }
        if self.alt_screen.len() < new_rows {
            while self.alt_screen.len() < new_rows {
                self.alt_screen
                    .push(Row::blank(new_cols, Color::DefaultFg, Color::DefaultBg));
            }
        } else {
            self.alt_screen.truncate(new_rows);
        }

        self.cols = new_cols;
        self.rows = new_rows;
        self.scroll_top = 0;
        self.scroll_bottom = new_rows - 1;
        self.cursor.row = self.cursor.row.min(new_rows - 1);
        self.cursor.col = self.cursor.col.min(new_cols - 1);
        self.cursor.pending_wrap = false;
        self.tab_stops = default_tab_stops(new_cols);
        self.mark_dirty();
    }

    fn push_scrollback(&mut self, row: Row) {
        if self.max_scrollback == 0 {
            return;
        }
        if self.scrollback.len() >= self.max_scrollback {
            self.scrollback.pop_front();
        }
        self.scrollback.push_back(row);
    }

    pub fn set_scroll_region(&mut self, top: usize, bottom: usize) {
        let top = top.min(self.rows.saturating_sub(1));
        let bottom = bottom.min(self.rows.saturating_sub(1));
        if top < bottom {
            self.scroll_top = top;
            self.scroll_bottom = bottom;
        } else {
            self.scroll_top = 0;
            self.scroll_bottom = self.rows.saturating_sub(1);
        }
        self.cursor.row = if self.modes.origin_mode {
            self.scroll_top
        } else {
            0
        };
        self.cursor.col = 0;
        self.cursor.pending_wrap = false;
        self.mark_dirty();
    }

    pub fn scroll_up_region(&mut self, top: usize, bottom: usize, count: usize) {
        if top > bottom || bottom >= self.rows || count == 0 {
            return;
        }
        let region_len = bottom - top + 1;
        let n = count.min(region_len);
        let is_full_primary = !self.in_alt_screen && top == 0 && bottom == self.rows - 1;
        let cols = self.cols;
        let bg = self.bg;
        let fg = self.fg;

        for _ in 0..n {
            let removed = self.active_screen_mut().remove(top);
            if is_full_primary {
                self.push_scrollback(removed);
                self.total_scroll_count = self.total_scroll_count.wrapping_add(1);
            }
            self.active_screen_mut()
                .insert(bottom, Row::blank(cols, fg, bg));
        }
        self.mark_dirty();
    }

    pub fn scroll_down_region(&mut self, top: usize, bottom: usize, count: usize) {
        if top > bottom || bottom >= self.rows || count == 0 {
            return;
        }
        let region_len = bottom - top + 1;
        let n = count.min(region_len);
        let cols = self.cols;
        let bg = self.bg;
        let fg = self.fg;

        for _ in 0..n {
            self.active_screen_mut().remove(bottom);
            self.active_screen_mut()
                .insert(top, Row::blank(cols, fg, bg));
        }
        self.mark_dirty();
    }

    pub fn linefeed(&mut self) {
        self.cursor.pending_wrap = false;
        if self.cursor.row == self.scroll_bottom {
            self.scroll_up_region(self.scroll_top, self.scroll_bottom, 1);
        } else if self.cursor.row + 1 < self.rows {
            self.cursor.row += 1;
            self.mark_dirty();
        }
        if self.modes.linefeed_newline {
            self.cursor.col = 0;
        }
    }

    pub fn reverse_index(&mut self) {
        self.cursor.pending_wrap = false;
        if self.cursor.row == self.scroll_top {
            self.scroll_down_region(self.scroll_top, self.scroll_bottom, 1);
        } else if self.cursor.row > 0 {
            self.cursor.row -= 1;
            self.mark_dirty();
        }
    }

    pub fn carriage_return(&mut self) {
        self.cursor.col = 0;
        self.cursor.pending_wrap = false;
        self.mark_dirty();
    }

    pub fn backspace(&mut self) {
        self.cursor.pending_wrap = false;
        if self.cursor.col > 0 {
            self.cursor.col -= 1;
            self.mark_dirty();
        }
    }

    pub fn horizontal_tab(&mut self, count: usize) {
        self.cursor.pending_wrap = false;
        for _ in 0..count.max(1) {
            let mut next = self.cursor.col + 1;
            while next < self.cols && !self.tab_stops.get(next).copied().unwrap_or(false) {
                next += 1;
            }
            self.cursor.col = next.min(self.cols - 1);
        }
        self.mark_dirty();
    }

    pub fn backward_tab(&mut self, count: usize) {
        self.cursor.pending_wrap = false;
        for _ in 0..count.max(1) {
            if self.cursor.col == 0 {
                break;
            }
            let mut prev = self.cursor.col - 1;
            while prev > 0 && !self.tab_stops.get(prev).copied().unwrap_or(false) {
                prev -= 1;
            }
            self.cursor.col = prev;
        }
        self.mark_dirty();
    }

    fn clean_wide_at(&mut self, row: usize, col: usize) {
        let cols = self.cols;
        let blank = Cell::blank(self.fg, self.bg);
        let screen = self.active_screen_mut();
        if row >= screen.len() || col >= cols {
            return;
        }
        let cell_flags = screen[row].cells[col].flags;
        if cell_flags.contains(CellFlags::WIDE_CHAR) {
            screen[row].cells[col] = blank.clone();
            if col + 1 < cols && screen[row].cells[col + 1].is_wide_spacer() {
                screen[row].cells[col + 1] = blank;
            }
        } else if cell_flags.contains(CellFlags::WIDE_CHAR_SPACER) {
            screen[row].cells[col] = blank.clone();
            if col > 0 && screen[row].cells[col - 1].is_wide() {
                screen[row].cells[col - 1] = blank;
            }
        }
    }

    pub fn put_char(&mut self, raw_ch: char) {
        let charset = if self.active_g1 { self.g1 } else { self.g0 };
        let ch = if charset == Charset::DecSpecialGraphics {
            map_dec_special_graphics(raw_ch)
        } else {
            raw_ch
        };

        let width = UnicodeWidthChar::width(ch).unwrap_or(0);

        // Zero-width combining mark: attach to preceding cell
        if width == 0 {
            if ch.is_control() {
                return;
            }
            let target_col = if self.cursor.pending_wrap {
                self.cursor.col
            } else if self.cursor.col > 0 {
                self.cursor.col - 1
            } else {
                return;
            };
            let row = self.cursor.row;
            let screen = self.active_screen_mut();
            let mut attach_col = target_col;
            if screen[row].cells[attach_col].is_wide_spacer() && attach_col > 0 {
                attach_col -= 1;
            }
            screen[row].cells[attach_col].push_combining(ch);
            self.mark_dirty();
            return;
        }

        // Handle pending wrap (DECAWM)
        if self.cursor.pending_wrap {
            if self.modes.auto_wrap {
                let r = self.cursor.row;
                self.active_screen_mut()[r].wrapped = true;
                self.cursor.col = 0;
                self.cursor.pending_wrap = false;
                if self.cursor.row == self.scroll_bottom {
                    self.scroll_up_region(self.scroll_top, self.scroll_bottom, 1);
                } else if self.cursor.row + 1 < self.rows {
                    self.cursor.row += 1;
                }
            } else {
                self.cursor.pending_wrap = false;
                self.cursor.col = self.cols - 1;
            }
        }

        // If wide character doesn't fit in the last column
        if width == 2 && self.cursor.col + 1 >= self.cols {
            if self.modes.auto_wrap {
                let r = self.cursor.row;
                let c = self.cursor.col;
                self.clean_wide_at(r, c);
                let blank = self.blank_cell();
                self.active_screen_mut()[r].cells[c] = blank;
                self.active_screen_mut()[r].wrapped = true;
                self.cursor.col = 0;
                if self.cursor.row == self.scroll_bottom {
                    self.scroll_up_region(self.scroll_top, self.scroll_bottom, 1);
                } else if self.cursor.row + 1 < self.rows {
                    self.cursor.row += 1;
                }
            } else {
                // Cannot place wide char at right edge without wrap
                return;
            }
        }

        // Insert Mode (IRM): shift right before writing
        if self.modes.insert_mode {
            self.insert_blank_chars(width);
        }

        let row = self.cursor.row;
        let col = self.cursor.col;

        // Clean any overlapped wide characters
        self.clean_wide_at(row, col);
        if width == 2 && col + 1 < self.cols {
            self.clean_wide_at(row, col + 1);
        }

        let mut flags = self.flags;
        flags.remove(CellFlags::WIDE_CHAR | CellFlags::WIDE_CHAR_SPACER);
        if width == 2 {
            flags.insert(CellFlags::WIDE_CHAR);
        }

        let fg = self.fg;
        let bg = self.bg;
        let cols = self.cols;
        let base_flags = self.flags;
        let screen = self.active_screen_mut();
        screen[row].cells[col] = Cell {
            c: ch,
            fg,
            bg,
            flags,
            combining: None,
        };

        if width == 2 && col + 1 < cols {
            let mut spacer_flags = base_flags;
            spacer_flags.remove(CellFlags::WIDE_CHAR);
            spacer_flags.insert(CellFlags::WIDE_CHAR_SPACER);
            screen[row].cells[col + 1] = Cell {
                c: ' ',
                fg,
                bg,
                flags: spacer_flags,
                combining: None,
            };
        }

        if col + width >= self.cols {
            self.cursor.col = self.cols - 1;
            self.cursor.pending_wrap = true;
        } else {
            self.cursor.col = col + width;
            self.cursor.pending_wrap = false;
        }

        self.mark_dirty();
    }

    pub fn erase_in_display(&mut self, mode: u16) {
        let blank = self.blank_cell();
        let fg = self.fg;
        let bg = self.bg;
        let row = self.cursor.row;
        let col = self.cursor.col;
        let cols = self.cols;
        let rows = self.rows;

        match mode {
            0 => {
                // Cursor to end of display
                self.clean_wide_at(row, col);
                let screen = self.active_screen_mut();
                for c in col..cols {
                    screen[row].cells[c] = blank.clone();
                }
                screen[row].wrapped = false;
                for r in (row + 1)..rows {
                    screen[r] = Row::blank(cols, fg, bg);
                }
            }
            1 => {
                // Start of display to cursor (inclusive)
                self.clean_wide_at(row, col);
                let screen = self.active_screen_mut();
                for r in 0..row {
                    screen[r] = Row::blank(cols, fg, bg);
                }
                for c in 0..=col.min(cols - 1) {
                    screen[row].cells[c] = blank.clone();
                }
            }
            2 => {
                // Entire display
                let screen = self.active_screen_mut();
                for r in 0..rows {
                    screen[r] = Row::blank(cols, fg, bg);
                }
            }
            3 => {
                // Erase scrollback
                self.scrollback.clear();
            }
            _ => {}
        }
        self.mark_dirty();
    }

    pub fn erase_in_line(&mut self, mode: u16) {
        let blank = self.blank_cell();
        let row = self.cursor.row;
        let col = self.cursor.col;
        let cols = self.cols;

        match mode {
            0 => {
                self.clean_wide_at(row, col);
                let screen = self.active_screen_mut();
                for c in col..cols {
                    screen[row].cells[c] = blank.clone();
                }
                screen[row].wrapped = false;
            }
            1 => {
                self.clean_wide_at(row, col);
                let screen = self.active_screen_mut();
                for c in 0..=col.min(cols - 1) {
                    screen[row].cells[c] = blank.clone();
                }
            }
            2 => {
                let fg = self.fg;
                let bg = self.bg;
                self.active_screen_mut()[row] = Row::blank(cols, fg, bg);
            }
            _ => {}
        }
        self.mark_dirty();
    }

    pub fn erase_chars(&mut self, count: usize) {
        let count = count.max(1);
        let row = self.cursor.row;
        let start = self.cursor.col;
        let end = (start + count).min(self.cols);
        self.clean_wide_at(row, start);
        if end < self.cols {
            self.clean_wide_at(row, end);
        }
        let blank = self.blank_cell();
        let screen = self.active_screen_mut();
        for c in start..end {
            screen[row].cells[c] = blank.clone();
        }
        self.mark_dirty();
    }

    pub fn insert_blank_chars(&mut self, count: usize) {
        let row = self.cursor.row;
        let col = self.cursor.col;
        let cols = self.cols;
        let n = count.max(1).min(cols - col);
        self.clean_wide_at(row, col);
        let blank = self.blank_cell();
        let screen = self.active_screen_mut();
        let cells = &mut screen[row].cells;
        for c in (col + n..cols).rev() {
            cells[c] = cells[c - n].clone();
        }
        for c in col..col + n {
            cells[c] = blank.clone();
        }
        if let Some(last) = cells.last_mut() {
            if last.is_wide() {
                *last = blank;
            }
        }
        screen[row].wrapped = false;
        self.mark_dirty();
    }

    pub fn delete_chars(&mut self, count: usize) {
        let row = self.cursor.row;
        let col = self.cursor.col;
        let cols = self.cols;
        let n = count.max(1).min(cols - col);
        self.clean_wide_at(row, col);
        if col + n < cols {
            self.clean_wide_at(row, col + n);
        }
        let blank = self.blank_cell();
        let screen = self.active_screen_mut();
        let cells = &mut screen[row].cells;
        for c in col..(cols - n) {
            cells[c] = cells[c + n].clone();
        }
        for c in (cols - n)..cols {
            cells[c] = blank.clone();
        }
        screen[row].wrapped = false;
        self.mark_dirty();
    }

    pub fn insert_lines(&mut self, count: usize) {
        if self.cursor.row < self.scroll_top || self.cursor.row > self.scroll_bottom {
            return;
        }
        self.scroll_down_region(self.cursor.row, self.scroll_bottom, count.max(1));
        self.cursor.col = 0;
        self.cursor.pending_wrap = false;
    }

    pub fn delete_lines(&mut self, count: usize) {
        if self.cursor.row < self.scroll_top || self.cursor.row > self.scroll_bottom {
            return;
        }
        self.scroll_up_region(self.cursor.row, self.scroll_bottom, count.max(1));
        self.cursor.col = 0;
        self.cursor.pending_wrap = false;
    }

    pub fn save_cursor(&mut self) {
        let saved = SavedCursor {
            row: self.cursor.row,
            col: self.cursor.col,
            pending_wrap: self.cursor.pending_wrap,
            fg: self.fg,
            bg: self.bg,
            flags: self.flags,
            origin_mode: self.modes.origin_mode,
            auto_wrap: self.modes.auto_wrap,
            g0: self.g0,
            g1: self.g1,
            active_g1: self.active_g1,
        };
        if self.in_alt_screen {
            self.saved_alt_cursor = saved;
        } else {
            self.saved_primary_cursor = saved;
        }
    }

    pub fn restore_cursor(&mut self) {
        let saved = if self.in_alt_screen {
            self.saved_alt_cursor
        } else {
            self.saved_primary_cursor
        };
        self.apply_saved_cursor(saved);
    }

    fn apply_saved_cursor(&mut self, saved: SavedCursor) {
        self.cursor.row = saved.row.min(self.rows.saturating_sub(1));
        self.cursor.col = saved.col.min(self.cols.saturating_sub(1));
        self.cursor.pending_wrap = saved.pending_wrap;
        self.fg = saved.fg;
        self.bg = saved.bg;
        self.flags = saved.flags;
        self.modes.origin_mode = saved.origin_mode;
        self.modes.auto_wrap = saved.auto_wrap;
        self.g0 = saved.g0;
        self.g1 = saved.g1;
        self.active_g1 = saved.active_g1;
        self.mark_dirty();
    }

    pub fn enter_alt_screen(&mut self, save_cursor: bool, clear: bool) {
        if save_cursor {
            self.alt_entry_cursor = SavedCursor {
                row: self.cursor.row,
                col: self.cursor.col,
                pending_wrap: self.cursor.pending_wrap,
                fg: self.fg,
                bg: self.bg,
                flags: self.flags,
                origin_mode: self.modes.origin_mode,
                auto_wrap: self.modes.auto_wrap,
                g0: self.g0,
                g1: self.g1,
                active_g1: self.active_g1,
            };
        }
        if !self.in_alt_screen {
            self.in_alt_screen = true;
            self.scroll_top = 0;
            self.scroll_bottom = self.rows.saturating_sub(1);
        }
        if clear {
            for r in 0..self.rows {
                self.alt_screen[r] = Row::blank(self.cols, Color::DefaultFg, Color::DefaultBg);
            }
            self.cursor.row = 0;
            self.cursor.col = 0;
            self.cursor.pending_wrap = false;
        }
        self.mark_dirty();
    }

    pub fn exit_alt_screen(&mut self, restore_cursor: bool) {
        if self.in_alt_screen {
            self.in_alt_screen = false;
            self.scroll_top = 0;
            self.scroll_bottom = self.rows.saturating_sub(1);
        }
        if restore_cursor {
            let saved = self.alt_entry_cursor;
            self.apply_saved_cursor(saved);
        } else {
            self.mark_dirty();
        }
    }

    pub fn set_cursor_position(&mut self, row_1based: usize, col_1based: usize) {
        let min_row = if self.modes.origin_mode {
            self.scroll_top
        } else {
            0
        };
        let max_row = if self.modes.origin_mode {
            self.scroll_bottom
        } else {
            self.rows.saturating_sub(1)
        };
        let target_row = min_row + row_1based.saturating_sub(1);
        self.cursor.row = target_row.clamp(min_row, max_row);
        self.cursor.col = col_1based.saturating_sub(1).min(self.cols.saturating_sub(1));
        self.cursor.pending_wrap = false;
        self.mark_dirty();
    }

    pub fn push_response(&mut self, data: Vec<u8>) {
        if self.pending_responses.len() < MAX_PENDING_RESPONSES {
            self.pending_responses.push(data);
        }
    }

    pub fn take_responses(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.pending_responses)
    }

    pub fn set_max_scrollback(&mut self, max_scrollback: usize) {
        self.max_scrollback = max_scrollback;
        while self.scrollback.len() > self.max_scrollback {
            self.scrollback.pop_front();
        }
        self.mark_dirty();
    }

    /// Return visible rows for a given scrollback offset (0 = live bottom).
    pub fn visible_rows(&self, scroll_offset: usize) -> Vec<Row> {
        if self.in_alt_screen || scroll_offset == 0 {
            return self.active_screen().to_vec();
        }
        let sb_len = self.scrollback.len();
        let clamped_offset = scroll_offset.min(sb_len);
        let mut out = Vec::with_capacity(self.rows);
        let sb_start = sb_len - clamped_offset;
        for i in 0..self.rows {
            if sb_start + i < sb_len {
                let mut r = self.scrollback[sb_start + i].clone();
                r.resize(self.cols);
                out.push(r);
            } else {
                let screen_idx = sb_start + i - sb_len;
                if screen_idx < self.screen.len() {
                    out.push(self.screen[screen_idx].clone());
                } else {
                    out.push(Row::blank(self.cols, Color::DefaultFg, Color::DefaultBg));
                }
            }
        }
        out
    }

    pub fn scrollback_len(&self) -> usize {
        if self.in_alt_screen {
            0
        } else {
            self.scrollback.len()
        }
    }
}

fn default_tab_stops(cols: usize) -> Vec<bool> {
    (0..cols).map(|c| c > 0 && c % 8 == 0).collect()
}

fn map_dec_special_graphics(ch: char) -> char {
    match ch {
        '`' => '◆',
        'a' => '▒',
        'b' => '␉',
        'c' => '␌',
        'd' => '␍',
        'e' => '␊',
        'f' => '°',
        'g' => '±',
        'h' => '␤',
        'i' => '␋',
        'j' => '┘',
        'k' => '┐',
        'l' => '┌',
        'm' => '└',
        'n' => '┼',
        'o' => '⎺',
        'p' => '⎻',
        'q' => '─',
        'r' => '⎼',
        's' => '⎽',
        't' => '├',
        'u' => '┤',
        'v' => '┴',
        'w' => '┬',
        'x' => '│',
        'y' => '≤',
        'z' => '≥',
        '{' => 'π',
        '|' => '≠',
        '}' => '£',
        '~' => '·',
        _ => ch,
    }
}
