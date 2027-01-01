use super::grid::{CursorState, Row, Terminal, TerminalModes};

/// Immutable, strictly viewport-bounded snapshot shared lock-free between:
/// 1) GDI renderer (pixel-exact row painting)
/// 2) UI Automation ITextProvider2 (O(viewport) bounded text + exact UTF-16 caret/word/line mapping)
/// 3) Live Speech Delta Extractor (accurate diff without scanning scrollback)
#[derive(Debug, Clone)]
pub struct ViewportSnapshot {
    pub rows: usize,
    pub cols: usize,
    pub generation: u64,
    pub total_scroll_count: u64,
    pub scroll_offset: usize,
    pub scrollback_len: usize,
    pub is_alt_screen: bool,
    pub modes: TerminalModes,
    pub title: String,
    pub bell_count: u64,

    /// Visible screen rows (always exact length `rows`, starting at row 0 = top line)
    pub screen_rows: Vec<Row>,

    /// Authoritative cursor state (in viewport coordinates when `cursor_in_viewport` is true)
    pub cursor: CursorState,
    pub cursor_in_viewport: bool,

    /// Flat UTF-16 text representing rows `0..rows`, separated by `\r\n`.
    /// Strictly bounded to visible viewport so UIA never freezes regardless of scrollback size.
    pub utf16_text: Vec<u16>,
    /// Start UTF-16 offset of each row `0..rows` (line_starts[0] is ALWAYS 0)
    pub line_starts: Vec<usize>,
    /// End UTF-16 offset of visible content on each row (before `\r\n`)
    pub line_text_ends: Vec<usize>,
    /// End UTF-16 offset of each row including `\r\n` (for last row equals utf16_text.len())
    pub line_ends: Vec<usize>,
    /// Mapping `col_to_utf16[row][col]` for `col in 0..=cols`
    pub col_to_utf16: Vec<Vec<usize>>,
    /// Inverse mapping `utf16_to_cell[offset] = (row, col)` for `offset in 0..=utf16_text.len()`
    pub utf16_to_cell: Vec<(usize, usize)>,
    /// Exact UTF-16 offset of the caret
    pub caret_utf16: usize,

    /// Trimmed plain UTF-8 text per row (for O(viewport) semantic diffing & speech)
    pub row_strings: Vec<String>,
}

impl ViewportSnapshot {
    pub fn from_terminal(term: &Terminal, scroll_offset: usize) -> Self {
        let clamped_scroll = if term.in_alt_screen {
            0
        } else {
            scroll_offset.min(term.scrollback.len())
        };
        let screen_rows = term.visible_rows(clamped_scroll);
        let rows = term.rows;
        let cols = term.cols;

        // Compute viewport cursor row when scrolled
        let (cursor_in_viewport, cursor) = if clamped_scroll == 0 {
            (true, term.cursor)
        } else {
            let shifted_row = term.cursor.row + clamped_scroll;
            if shifted_row < rows {
                let mut c = term.cursor;
                c.row = shifted_row;
                (true, c)
            } else {
                (false, term.cursor)
            }
        };

        let mut utf16_text = Vec::with_capacity(rows * (cols + 2));
        let mut line_starts = Vec::with_capacity(rows);
        let mut line_text_ends = Vec::with_capacity(rows);
        let mut line_ends = Vec::with_capacity(rows);
        let mut col_to_utf16 = Vec::with_capacity(rows);
        let mut utf16_to_cell = Vec::with_capacity(rows * (cols + 2) + 1);
        let mut row_strings = Vec::with_capacity(rows);

        for r in 0..rows {
            let row = &screen_rows[r];
            let line_start = utf16_text.len();
            line_starts.push(line_start);

            // Determine last meaningful column on this row.
            // Preserve trailing spaces up to cursor.col on the cursor row so GetCaretRange
            // maps 1:1 to exact cursor column even after cursor movement into blank space!
            let mut last_non_blank_end = 0usize;
            for c in (0..cols).rev() {
                if !row.cells[c].is_default_blank() {
                    last_non_blank_end = c + 1;
                    break;
                }
            }
            let emit_cols = if cursor_in_viewport && r == cursor.row {
                last_non_blank_end.max(cursor.col).min(cols)
            } else {
                last_non_blank_end
            };

            let mut row_col_map = vec![line_start; cols + 1];
            let mut row_str = String::with_capacity(last_non_blank_end);

            let mut c = 0;
            while c < emit_cols {
                let cell = &row.cells[c];
                let offset = utf16_text.len();
                row_col_map[c] = offset;

                if cell.is_wide_spacer() {
                    // Wide continuation cell maps to its lead cell's UTF-16 offset
                    if c > 0 {
                        row_col_map[c] = row_col_map[c - 1];
                    }
                    c += 1;
                    continue;
                }

                let mut buf = [0u16; 2];
                let encoded = cell.c.encode_utf16(&mut buf);
                for &u in encoded.iter() {
                    utf16_text.push(u);
                    utf16_to_cell.push((r, c));
                }
                if c < last_non_blank_end {
                    row_str.push(cell.c);
                }

                if let Some(comb) = &cell.combining {
                    for &comb_ch in comb.iter() {
                        let enc_c = comb_ch.encode_utf16(&mut buf);
                        for &u in enc_c.iter() {
                            utf16_text.push(u);
                            utf16_to_cell.push((r, c));
                        }
                        if c < last_non_blank_end {
                            row_str.push(comb_ch);
                        }
                    }
                }

                if cell.is_wide() && c + 1 < cols {
                    row_col_map[c + 1] = offset;
                    c += 2;
                } else {
                    c += 1;
                }
            }

            let text_end = utf16_text.len();
            line_text_ends.push(text_end);

            // Fill remaining column mappings past emit_cols with text_end
            for col_idx in emit_cols..=cols {
                row_col_map[col_idx] = text_end;
            }
            col_to_utf16.push(row_col_map);
            row_strings.push(row_str.trim_end().to_string());

            // Add CRLF separator between lines (not after the final row)
            if r + 1 < rows {
                utf16_text.push(b'\r' as u16);
                utf16_to_cell.push((r, emit_cols.min(cols.saturating_sub(1))));
                utf16_text.push(b'\n' as u16);
                utf16_to_cell.push((r, emit_cols.min(cols.saturating_sub(1))));
            }
            line_ends.push(utf16_text.len());
        }

        // Sentinel entry for end-of-document offset
        utf16_to_cell.push((rows.saturating_sub(1), cols.saturating_sub(1)));

        let caret_utf16 = if cursor_in_viewport && cursor.row < rows {
            let col = cursor.col.min(cols);
            col_to_utf16[cursor.row][col]
        } else {
            utf16_text.len()
        };

        Self {
            rows,
            cols,
            generation: term.generation,
            total_scroll_count: term.total_scroll_count,
            scroll_offset: clamped_scroll,
            scrollback_len: term.scrollback_len(),
            is_alt_screen: term.in_alt_screen,
            modes: term.modes,
            title: term.effective_title().to_string(),
            bell_count: term.bell_count,
            screen_rows,
            cursor,
            cursor_in_viewport,
            utf16_text,
            line_starts,
            line_text_ends,
            line_ends,
            col_to_utf16,
            utf16_to_cell,
            caret_utf16,
            row_strings,
        }
    }

    pub fn doc_len(&self) -> usize {
        self.utf16_text.len()
    }

    /// Return the 0-based row index owning UTF-16 `offset`.
    pub fn row_of_offset(&self, offset: usize) -> usize {
        if self.rows == 0 {
            return 0;
        }
        let clamped = offset.min(self.doc_len());
        // Binary search over line_starts
        match self.line_starts.binary_search(&clamped) {
            Ok(idx) => idx,
            Err(ins) => ins.saturating_sub(1).min(self.rows - 1),
        }
    }

    pub fn get_text_slice(&self, start: usize, end: usize) -> Vec<u16> {
        let len = self.doc_len();
        let s = start.min(len);
        let e = end.clamp(s, len);
        self.utf16_text[s..e].to_vec()
    }

    pub fn extract_cell_selection(&self, start: (usize, usize), end: (usize, usize)) -> String {
        let ((r0, c0), (r1, c1)) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        if self.rows == 0 || r0 >= self.rows {
            return String::new();
        }
        let r1 = r1.min(self.rows - 1);
        let mut out = String::new();
        for r in r0..=r1 {
            let row = &self.screen_rows[r];
            let col_start = if r == r0 { c0.min(self.cols) } else { 0 };
            let col_end = if r == r1 {
                (c1 + 1).min(self.cols)
            } else {
                self.cols
            };
            let mut line = String::new();
            for c in col_start..col_end {
                let cell = &row.cells[c];
                if cell.is_wide_spacer() {
                    continue;
                }
                line.push(cell.c);
                if let Some(comb) = &cell.combining {
                    for &ch in comb.iter() {
                        line.push(ch);
                    }
                }
            }
            if r < r1 {
                if row.wrapped {
                    out.push_str(&line);
                } else {
                    out.push_str(line.trim_end());
                    out.push_str("\r\n");
                }
            } else {
                out.push_str(line.trim_end());
            }
        }
        out
    }

    #[cfg(test)]
    pub fn current_line_text(&self) -> String {
        if self.cursor.row < self.row_strings.len() {
            self.row_strings[self.cursor.row].clone()
        } else {
            String::new()
        }
    }

    /// Extract the last `max_lines` non-empty lines (useful after a burst finishes).
    #[cfg(test)]
    pub fn tail_non_empty_lines(&self, max_lines: usize) -> String {
        let mut picked = Vec::new();
        for line in self.row_strings.iter().rev() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                picked.push(trimmed);
                if picked.len() >= max_lines {
                    break;
                }
            }
        }
        picked.reverse();
        picked.join("\n")
    }
}

/// Zero-allocation O(viewport) change summary used by UIA event coalescing and burst detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeSummary {
    pub cursor_moved: bool,
    pub text_changed: bool,
    pub scrolled_lines: u64,
}

pub fn compute_change_summary(prev: &ViewportSnapshot, curr: &ViewportSnapshot) -> ChangeSummary {
    if prev.generation == curr.generation {
        return ChangeSummary {
            cursor_moved: false,
            text_changed: false,
            scrolled_lines: 0,
        };
    }

    let cursor_moved = prev.cursor.row != curr.cursor.row
        || prev.cursor.col != curr.cursor.col
        || prev.caret_utf16 != curr.caret_utf16;

    let text_changed = prev.row_strings != curr.row_strings
        || prev.total_scroll_count != curr.total_scroll_count
        || prev.is_alt_screen != curr.is_alt_screen;

    let scrolled_lines = if prev.is_alt_screen == curr.is_alt_screen {
        curr.total_scroll_count
            .saturating_sub(prev.total_scroll_count)
    } else {
        0
    };

    ChangeSummary {
        cursor_moved,
        text_changed,
        scrolled_lines,
    }
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechDelta {
    /// Text to speak (empty if nothing worth announcing)
    pub text: String,
    /// True if cursor moved (even when text didn't change)
    pub cursor_moved: bool,
    /// True if screen text changed at all
    pub text_changed: bool,
    /// Number of lines scrolled since previous snapshot
    pub scrolled_lines: u64,
}

/// Compute a fast, O(viewport) semantic delta between two snapshots for screen reader speech.
#[cfg(test)]
pub fn compute_speech_delta(
    prev: &ViewportSnapshot,
    curr: &ViewportSnapshot,
    recent_typed_char: Option<char>,
) -> SpeechDelta {
    let cursor_moved = prev.cursor.row != curr.cursor.row
        || prev.cursor.col != curr.cursor.col
        || prev.caret_utf16 != curr.caret_utf16;

    if prev.generation == curr.generation {
        return SpeechDelta {
            text: String::new(),
            cursor_moved: false,
            text_changed: false,
            scrolled_lines: 0,
        };
    }

    let text_changed = prev.row_strings != curr.row_strings
        || prev.total_scroll_count != curr.total_scroll_count
        || prev.is_alt_screen != curr.is_alt_screen;

    if !text_changed {
        return SpeechDelta {
            text: String::new(),
            cursor_moved,
            text_changed: false,
            scrolled_lines: 0,
        };
    }

    // Alt-screen transition (e.g., entering/exiting vim, less, htop)
    if prev.is_alt_screen != curr.is_alt_screen {
        let mut lines = Vec::new();
        if curr.is_alt_screen {
            let cur = curr.current_line_text();
            if !cur.trim().is_empty() {
                lines.push(cur);
            }
        } else {
            let tail = curr.tail_non_empty_lines(2);
            if !tail.is_empty() {
                lines.push(tail);
            }
        }
        return SpeechDelta {
            text: truncate_speech(lines.join("\n"), 500),
            cursor_moved,
            text_changed: true,
            scrolled_lines: 0,
        };
    }

    let scrolled_lines = curr
        .total_scroll_count
        .saturating_sub(prev.total_scroll_count);

    // If dimensions changed, don't announce noise
    if prev.rows != curr.rows {
        return SpeechDelta {
            text: String::new(),
            cursor_moved,
            text_changed: true,
            scrolled_lines,
        };
    }

    let mut spoken_parts: Vec<String> = Vec::new();

    if scrolled_lines > 0 {
        let shift = (scrolled_lines as usize).min(curr.rows);
        // Check if the previously-bottom line gained appended text before scrolling up
        if shift < curr.rows {
            let old_bottom_new_idx = curr.rows - 1 - shift;
            let prev_bottom = &prev.row_strings[prev.rows - 1];
            let now_same = &curr.row_strings[old_bottom_new_idx];
            if let Some(suffix) = now_same.strip_prefix(prev_bottom.as_str()) {
                let s = suffix.trim();
                if !s.is_empty() {
                    spoken_parts.push(s.to_string());
                }
            }
        }
        // Announce newly scrolled-in bottom rows
        for r in (curr.rows - shift)..curr.rows {
            let line = curr.row_strings[r].trim();
            if !line.is_empty() {
                spoken_parts.push(line.to_string());
            }
        }
    } else {
        // No scroll: compare line by line
        let mut changed_rows = Vec::new();
        for r in 0..curr.rows {
            if prev.row_strings[r] != curr.row_strings[r] {
                changed_rows.push(r);
            }
        }

        if changed_rows.len() == 1 {
            let r = changed_rows[0];
            let old_line = &prev.row_strings[r];
            let new_line = &curr.row_strings[r];

            // Pure suffix append on the active cursor row (typical typing echo or inline output)
            if r == curr.cursor.row {
                if let Some(suffix) = new_line.strip_prefix(old_line.as_str()) {
                    // Suppress redundant echo when user literally just typed this single char
                    if let Some(typed) = recent_typed_char {
                        let mut chars = suffix.chars();
                        if chars.next() == Some(typed) && chars.next().is_none() {
                            return SpeechDelta {
                                text: String::new(),
                                cursor_moved,
                                text_changed: true,
                                scrolled_lines: 0,
                            };
                        }
                    }
                    if !suffix.is_empty() {
                        spoken_parts.push(suffix.to_string());
                    }
                } else if old_line.strip_prefix(new_line.as_str()).is_some() {
                    // Backspace deletion: announce deleted suffix cleanly if short, or skip echo
                    if let Some(deleted) = old_line.strip_prefix(new_line.as_str()) {
                        if deleted.chars().count() == 1 {
                            spoken_parts.push(deleted.to_string());
                        } else if !new_line.trim().is_empty() {
                            spoken_parts.push(new_line.trim().to_string());
                        }
                    }
                } else if !new_line.trim().is_empty() {
                    // Line replaced (e.g., Up-Arrow shell history or progress line)
                    spoken_parts.push(new_line.trim().to_string());
                }
            } else if !new_line.trim().is_empty() {
                spoken_parts.push(new_line.trim().to_string());
            }
        } else {
            for r in changed_rows {
                let line = curr.row_strings[r].trim();
                if !line.is_empty() {
                    spoken_parts.push(line.to_string());
                }
            }
        }
    }

    SpeechDelta {
        text: truncate_speech(spoken_parts.join("\n"), 600),
        cursor_moved,
        text_changed: true,
        scrolled_lines,
    }
}

#[cfg(test)]
fn truncate_speech(s: String, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s;
    }
    let mut out: String = s.chars().take(max_chars).collect();
    out.push_str("...");
    out
}
