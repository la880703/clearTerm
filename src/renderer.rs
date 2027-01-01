use std::cell::RefCell;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, ExtTextOutW, GetDC, GetTextExtentPoint32W, GetTextMetricsW,
    ReleaseDC, SelectObject, SetBkColor, SetBkMode, SetTextColor, CLIP_DEFAULT_PRECIS,
    CLEARTYPE_QUALITY, DEFAULT_CHARSET, ETO_CLIPPED, ETO_OPAQUE, FIXED_PITCH, FF_MODERN, FW_BOLD,
    FW_NORMAL, HDC, HFONT, HGDIOBJ, OPAQUE, OUT_DEFAULT_PRECIS, TEXTMETRICW,
};

use crate::config::ColorThemeId;
use crate::terminal::{CellFlags, Color, CursorShape, Rgb, ThemePalette, ViewportSnapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellSelection {
    pub anchor: (usize, usize),
    pub end: (usize, usize),
}

impl CellSelection {
    pub fn ordered(self) -> ((usize, usize), (usize, usize)) {
        if self.anchor <= self.end {
            (self.anchor, self.end)
        } else {
            (self.end, self.anchor)
        }
    }

    pub fn contains(&self, row: usize, col: usize) -> bool {
        let ((r0, c0), (r1, c1)) = self.ordered();
        if row < r0 || row > r1 {
            return false;
        }
        if r0 == r1 {
            col >= c0 && col <= c1
        } else if row == r0 {
            col >= c0
        } else if row == r1 {
            col <= c1
        } else {
            true
        }
    }
}

pub struct GdiRenderer {
    font_normal: HFONT,
    font_bold: HFONT,
    font_italic: HFONT,
    font_bold_italic: HFONT,
    pub cell_w: i32,
    pub cell_h: i32,
    pub ascent: i32,
    pub palette: ThemePalette,
    pub font_family: String,
    pub font_size: i32,
    pub dpi: u32,
    utf16_run: RefCell<Vec<u16>>,
    dx_run: RefCell<Vec<i32>>,
}

/// Zero-handle solid rectangle fill via `ExtTextOutW(ETO_OPAQUE)` with 0 glyphs.
/// Avoids creating/destroying GDI `HBRUSH` objects on every row/frame.
#[inline]
unsafe fn fill_solid_rect(hdc: HDC, rect: &RECT, rgb: Rgb) {
    if rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    SetBkColor(hdc, COLORREF(rgb.to_colorref()));
    let _ = ExtTextOutW(
        hdc,
        0,
        0,
        ETO_OPAQUE,
        Some(rect),
        PCWSTR::null(),
        0,
        None,
    );
}

impl GdiRenderer {
    pub fn new(hwnd: HWND, font_family: &str, font_size: i32, dpi: u32, theme: ColorThemeId) -> Self {
        let mut r = Self {
            font_normal: HFONT::default(),
            font_bold: HFONT::default(),
            font_italic: HFONT::default(),
            font_bold_italic: HFONT::default(),
            cell_w: 8,
            cell_h: 16,
            ascent: 13,
            palette: ThemePalette::for_theme(theme),
            font_family: font_family.to_string(),
            font_size,
            dpi: dpi.max(96),
            utf16_run: RefCell::new(Vec::with_capacity(256)),
            dx_run: RefCell::new(Vec::with_capacity(256)),
        };
        r.rebuild_fonts(hwnd);
        r
    }

    pub fn set_theme(&mut self, theme: ColorThemeId) {
        self.palette = ThemePalette::for_theme(theme);
    }

    pub fn set_font(&mut self, hwnd: HWND, font_family: &str, font_size: i32, dpi: u32) {
        self.font_family = font_family.to_string();
        self.font_size = font_size.clamp(7, 48);
        self.dpi = dpi.max(96);
        self.rebuild_fonts(hwnd);
    }

    fn delete_fonts(&mut self) {
        unsafe {
            for f in [
                &mut self.font_normal,
                &mut self.font_bold,
                &mut self.font_italic,
                &mut self.font_bold_italic,
            ] {
                if !f.is_invalid() && f.0 != std::ptr::null_mut() {
                    let _ = DeleteObject(HGDIOBJ(f.0));
                    *f = HFONT::default();
                }
            }
        }
    }

    pub fn rebuild_fonts(&mut self, hwnd: HWND) {
        self.delete_fonts();
        let height = -((self.font_size * self.dpi as i32 + 36) / 72);
        let face_w: Vec<u16> = self
            .font_family
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let mk = |weight: i32, italic: u32| -> HFONT {
                CreateFontW(
                    height,
                    0,
                    0,
                    0,
                    weight,
                    italic,
                    0,
                    0,
                    DEFAULT_CHARSET.0 as u32,
                    OUT_DEFAULT_PRECIS.0 as u32,
                    CLIP_DEFAULT_PRECIS.0 as u32,
                    CLEARTYPE_QUALITY.0 as u32,
                    (FIXED_PITCH.0 | FF_MODERN.0) as u32,
                    PCWSTR(face_w.as_ptr()),
                )
            };

            self.font_normal = mk(FW_NORMAL.0 as i32, 0);
            self.font_bold = mk(FW_BOLD.0 as i32, 0);
            self.font_italic = mk(FW_NORMAL.0 as i32, 1);
            self.font_bold_italic = mk(FW_BOLD.0 as i32, 1);

            let hdc = GetDC(hwnd);
            if !hdc.is_invalid() {
                let old = SelectObject(hdc, HGDIOBJ(self.font_normal.0));
                let mut tm = TEXTMETRICW::default();
                if GetTextMetricsW(hdc, &mut tm).as_bool() {
                    self.cell_h = (tm.tmHeight + tm.tmExternalLeading).max(8);
                    self.ascent = tm.tmAscent;
                    let mut sz = windows::Win32::Foundation::SIZE::default();
                    let sample = [b'W' as u16];
                    if GetTextExtentPoint32W(hdc, &sample, &mut sz).as_bool() && sz.cx > 0 {
                        self.cell_w = sz.cx;
                    } else {
                        self.cell_w = tm.tmAveCharWidth.max(6);
                    }
                }
                SelectObject(hdc, old);
                ReleaseDC(hwnd, hdc);
            }
        }
    }

    pub fn grid_size_for_client(&self, width: i32, height: i32) -> (u16, u16) {
        let cols = (width / self.cell_w.max(1)).max(2) as u16;
        let rows = (height / self.cell_h.max(1)).max(1) as u16;
        (cols, rows)
    }

    pub fn pixel_to_cell(&self, x: i32, y: i32, cols: usize, rows: usize) -> (usize, usize) {
        let col = (x.max(0) / self.cell_w.max(1)) as usize;
        let row = (y.max(0) / self.cell_h.max(1)) as usize;
        (
            row.min(rows.saturating_sub(1)),
            col.min(cols.saturating_sub(1)),
        )
    }

    /// PuTTY-style flicker-free direct opaque GDI paint.
    /// Paints every intersected row from row 0..rows atomically with `ExtTextOutW(ETO_OPAQUE | ETO_CLIPPED)`
    /// and explicit `lpDx` cell widths. Never uses `ScrollWindowEx`, guaranteeing row 0 integrity and
    /// exact alignment for both UIA and legacy display-model screen readers.
    pub fn paint(
        &self,
        hdc: HDC,
        client_rect: RECT,
        paint_rect: RECT,
        snap: &ViewportSnapshot,
        selection: Option<CellSelection>,
        has_focus: bool,
        visual_bell: bool,
    ) {
        let cell_w = self.cell_w;
        let cell_h = self.cell_h;
        let default_bg = if visual_bell {
            self.palette.default_fg
        } else {
            self.palette.default_bg
        };

        unsafe {
            SetBkMode(hdc, OPAQUE);
            let old_font = SelectObject(hdc, HGDIOBJ(self.font_normal.0));

            let first_row = (paint_rect.top.max(0) / cell_h) as usize;
            let last_row = ((paint_rect.bottom.max(0) + cell_h - 1) / cell_h) as usize;
            let end_row = last_row.min(snap.rows);

            let mut utf16_run = self.utf16_run.borrow_mut();
            let mut dx_run = self.dx_run.borrow_mut();

            for r in first_row..end_row {
                let row = &snap.screen_rows[r];
                let y = (r as i32) * cell_h;
                let mut c = 0usize;

                while c < snap.cols {
                    let cell = &row.cells[c];
                    if cell.is_wide_spacer() {
                        c += 1;
                        continue;
                    }

                    let is_cursor_cell = snap.cursor_in_viewport
                        && snap.cursor.visible
                        && r == snap.cursor.row
                        && c == snap.cursor.col;
                    let is_selected = selection.map_or(false, |s| s.contains(r, c));

                    let (fg_rgb, bg_rgb) =
                        self.resolve_cell_colors(cell.fg, cell.bg, cell.flags, is_selected, is_cursor_cell && has_focus && snap.cursor.shape == CursorShape::Block, visual_bell);

                    let bold = cell.flags.contains(CellFlags::BOLD);
                    let italic = cell.flags.contains(CellFlags::ITALIC);
                    let underline = cell.flags.contains(CellFlags::UNDERLINE);
                    let strike = cell.flags.contains(CellFlags::STRIKETHROUGH);
                    let hidden = cell.flags.contains(CellFlags::HIDDEN);

                    // Coalesce contiguous cells with identical visual attributes into one ExtTextOutW call
                    let run_start_col = c;
                    utf16_run.clear();
                    dx_run.clear();

                    while c < snap.cols {
                        let cur = &row.cells[c];
                        if cur.is_wide_spacer() {
                            c += 1;
                            continue;
                        }
                        let cur_cursor = snap.cursor_in_viewport
                            && snap.cursor.visible
                            && r == snap.cursor.row
                            && c == snap.cursor.col;
                        let cur_selected = selection.map_or(false, |s| s.contains(r, c));
                        let (cfg, cbg) = self.resolve_cell_colors(
                            cur.fg,
                            cur.bg,
                            cur.flags,
                            cur_selected,
                            cur_cursor && has_focus && snap.cursor.shape == CursorShape::Block,
                            visual_bell,
                        );
                        if cfg != fg_rgb
                            || cbg != bg_rgb
                            || cur.flags.contains(CellFlags::BOLD) != bold
                            || cur.flags.contains(CellFlags::ITALIC) != italic
                            || cur.flags.contains(CellFlags::UNDERLINE) != underline
                            || cur.flags.contains(CellFlags::STRIKETHROUGH) != strike
                            || cur.flags.contains(CellFlags::HIDDEN) != hidden
                        {
                            break;
                        }

                        let span_cols = if cur.is_wide() && c + 1 < snap.cols { 2 } else { 1 };
                        let ch = if hidden { ' ' } else { cur.c };
                        let mut buf = [0u16; 2];
                        let enc = ch.encode_utf16(&mut buf);
                        if enc.len() == 1 {
                            utf16_run.push(enc[0]);
                            dx_run.push(span_cols * cell_w);
                        } else {
                            // Surrogate pair: full advance on first code unit, 0 on second
                            utf16_run.push(enc[0]);
                            dx_run.push(span_cols * cell_w);
                            utf16_run.push(enc[1]);
                            dx_run.push(0);
                        }

                        if !hidden {
                            if let Some(comb) = &cur.combining {
                                for &comb_ch in comb.iter() {
                                    let enc_c = comb_ch.encode_utf16(&mut buf);
                                    for &u in enc_c.iter() {
                                        utf16_run.push(u);
                                        dx_run.push(0);
                                    }
                                }
                            }
                        }

                        c += span_cols as usize;
                    }

                    let run_rect = RECT {
                        left: (run_start_col as i32) * cell_w,
                        top: y,
                        right: (c as i32) * cell_w,
                        bottom: y + cell_h,
                    };

                    let font = match (bold, italic) {
                        (false, false) => self.font_normal,
                        (true, false) => self.font_bold,
                        (false, true) => self.font_italic,
                        (true, true) => self.font_bold_italic,
                    };
                    SelectObject(hdc, HGDIOBJ(font.0));
                    SetTextColor(hdc, COLORREF(fg_rgb.to_colorref()));
                    SetBkColor(hdc, COLORREF(bg_rgb.to_colorref()));

                    let _ = ExtTextOutW(
                        hdc,
                        run_rect.left,
                        run_rect.top,
                        ETO_OPAQUE | ETO_CLIPPED,
                        Some(&run_rect),
                        PCWSTR(utf16_run.as_ptr()),
                        utf16_run.len() as u32,
                        Some(dx_run.as_ptr()),
                    );

                    // Draw underline / strikethrough lines cleanly (zero GDI brush allocations)
                    if underline {
                        let u_y = (y + self.ascent + 1).min(y + cell_h - 1);
                        let u_rect = RECT {
                            left: run_rect.left,
                            top: u_y,
                            right: run_rect.right,
                            bottom: u_y + 1,
                        };
                        fill_solid_rect(hdc, &u_rect, fg_rgb);
                    }
                    if strike {
                        let s_y = y + cell_h / 2;
                        let s_rect = RECT {
                            left: run_rect.left,
                            top: s_y,
                            right: run_rect.right,
                            bottom: s_y + 1,
                        };
                        fill_solid_rect(hdc, &s_rect, fg_rgb);
                    }
                }

                // Fill right margin past last column on this row
                let row_right = (snap.cols as i32) * cell_w;
                if row_right < client_rect.right {
                    let margin = RECT {
                        left: row_right,
                        top: y,
                        right: client_rect.right,
                        bottom: y + cell_h,
                    };
                    fill_solid_rect(hdc, &margin, default_bg);
                }
            }

            // Fill bottom margin below last row
            let grid_bottom = (snap.rows as i32) * cell_h;
            if grid_bottom < client_rect.bottom {
                let bottom_rect = RECT {
                    left: client_rect.left,
                    top: grid_bottom,
                    right: client_rect.right,
                    bottom: client_rect.bottom,
                };
                fill_solid_rect(hdc, &bottom_rect, default_bg);
            }

            // Draw non-block cursor overlays (Underline / Bar / unfocused outline) without GDI brush churn
            if snap.cursor_in_viewport && snap.cursor.visible && snap.cursor.row < snap.rows {
                let cx = (snap.cursor.col as i32) * cell_w;
                let cy = (snap.cursor.row as i32) * cell_h;
                let c_width = if snap.cursor.col < snap.cols
                    && snap.screen_rows[snap.cursor.row].cells[snap.cursor.col].is_wide()
                {
                    cell_w * 2
                } else {
                    cell_w
                };
                let cursor_rgb = self.palette.cursor_bg;
                if !has_focus {
                    // 1px hollow rectangle outline
                    fill_solid_rect(hdc, &RECT { left: cx, top: cy, right: cx + c_width, bottom: cy + 1 }, cursor_rgb);
                    fill_solid_rect(hdc, &RECT { left: cx, top: cy + cell_h - 1, right: cx + c_width, bottom: cy + cell_h }, cursor_rgb);
                    fill_solid_rect(hdc, &RECT { left: cx, top: cy, right: cx + 1, bottom: cy + cell_h }, cursor_rgb);
                    fill_solid_rect(hdc, &RECT { left: cx + c_width - 1, top: cy, right: cx + c_width, bottom: cy + cell_h }, cursor_rgb);
                } else {
                    match snap.cursor.shape {
                        CursorShape::Block => {} // Already inverted in cell paint
                        CursorShape::Underline => {
                            let rc = RECT {
                                left: cx,
                                top: cy + cell_h - 2,
                                right: cx + c_width,
                                bottom: cy + cell_h,
                            };
                            fill_solid_rect(hdc, &rc, cursor_rgb);
                        }
                        CursorShape::Bar => {
                            let rc = RECT {
                                left: cx,
                                top: cy,
                                right: cx + 2,
                                bottom: cy + cell_h,
                            };
                            fill_solid_rect(hdc, &rc, cursor_rgb);
                        }
                    }
                }
            }

            SelectObject(hdc, old_font);
        }
    }

    fn resolve_cell_colors(
        &self,
        fg: Color,
        bg: Color,
        flags: CellFlags,
        is_selected: bool,
        is_block_cursor: bool,
        visual_bell: bool,
    ) -> (Rgb, Rgb) {
        if is_block_cursor {
            return (self.palette.cursor_fg, self.palette.cursor_bg);
        }
        if is_selected {
            return (self.palette.selection_fg, self.palette.selection_bg);
        }

        // Bold brightens standard ANSI 0..7 colors (PuTTY / classic terminal style)
        let eff_fg = match fg {
            Color::Indexed(idx) if idx < 8 && flags.contains(CellFlags::BOLD) => {
                Color::Indexed(idx + 8)
            }
            other => other,
        };

        let mut fg_rgb = self.palette.resolve_fg(eff_fg);
        let mut bg_rgb = self.palette.resolve(bg);

        if flags.contains(CellFlags::DIM) {
            fg_rgb = fg_rgb.dim();
        }
        if flags.contains(CellFlags::INVERSE) ^ visual_bell {
            std::mem::swap(&mut fg_rgb, &mut bg_rgb);
        }
        (fg_rgb, bg_rgb)
    }
}

impl Drop for GdiRenderer {
    fn drop(&mut self) {
        self.delete_fonts();
    }
}
