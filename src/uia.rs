use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use windows::core::{implement, interface, AsImpl, IUnknown, IUnknown_Vtbl, Interface, Result, BSTR, VARIANT};
use windows::Win32::Foundation::{BOOL, E_INVALIDARG, HWND, POINT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VT_R8, VT_UNKNOWN};
use windows::Win32::UI::Accessibility::{
    IRawElementProviderSimple, IRawElementProviderSimple_Impl, ITextProvider, ITextProvider2,
    ITextProvider2_Impl, ITextProvider_Impl, ITextRangeProvider, ITextRangeProvider_Impl,
    ProviderOptions, ProviderOptions_ServerSideProvider, SupportedTextSelection,
    SupportedTextSelection_Single, TextPatternRangeEndpoint, TextPatternRangeEndpoint_Start,
    TextUnit, TextUnit_Character, TextUnit_Document, TextUnit_Format, TextUnit_Line,
    TextUnit_Page, TextUnit_Paragraph, TextUnit_Word, UiaClientsAreListening,
    UiaDisconnectProvider, UiaHostProviderFromHwnd, UiaPoint, UiaRaiseAutomationEvent,
    UiaRaiseAutomationPropertyChangedEvent, UIA_AutomationFocusChangedEventId,
    UIA_AutomationIdPropertyId, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId,
    UIA_HasKeyboardFocusPropertyId, UIA_IsContentElementPropertyId, UIA_IsControlElementPropertyId,
    UIA_IsEnabledPropertyId, UIA_IsKeyboardFocusablePropertyId,
    UIA_IsTextPattern2AvailablePropertyId, UIA_IsTextPatternAvailablePropertyId,
    UIA_NamePropertyId, UIA_NativeWindowHandlePropertyId, UIA_PATTERN_ID, UIA_PROPERTY_ID,
    UIA_ProviderDescriptionPropertyId, UIA_TEXTATTRIBUTE_ID, UIA_TextPattern2Id, UIA_TextPatternId,
    UIA_Text_TextChangedEventId, UIA_Text_TextSelectionChangedEventId,
};

use crate::renderer::CellSelection;
use crate::terminal::{Terminal, ViewportSnapshot};

/// Shared lock-free UIA state read by COM methods.
/// Never blocks on PTY threads, always O(viewport) bounded.
pub struct UiaSharedState {
    pub hwnd: HWND,
    pub snapshot: RwLock<Arc<ViewportSnapshot>>,
    pub selection: RwLock<Option<CellSelection>>,
    pub cell_w: RwLock<i32>,
    pub cell_h: RwLock<i32>,
    pub tab_name: RwLock<String>,
    pub has_focus: AtomicBool,
    pub enter_suppress_until: RwLock<Option<Instant>>,
}

unsafe impl Send for UiaSharedState {}
unsafe impl Sync for UiaSharedState {}

impl UiaSharedState {
    pub fn new(hwnd: HWND, cell_w: i32, cell_h: i32) -> Arc<Self> {
        let empty = Terminal::new(80, 24, 100);
        let snap = Arc::new(ViewportSnapshot::from_terminal(&empty, 0));
        Arc::new(Self {
            hwnd,
            snapshot: RwLock::new(snap),
            selection: RwLock::new(None),
            cell_w: RwLock::new(cell_w.max(1)),
            cell_h: RwLock::new(cell_h.max(1)),
            tab_name: RwLock::new(crate::i18n::tr().terminal_default_name.to_string()),
            has_focus: AtomicBool::new(false),
            enter_suppress_until: RwLock::new(None),
        })
    }

    pub fn suppress_enter_newline_read(&self, duration: Duration) {
        *self.enter_suppress_until.write().unwrap() = Some(Instant::now() + duration);
    }

    pub fn clear_enter_newline_suppression(&self) {
        *self.enter_suppress_until.write().unwrap() = None;
    }

    pub fn is_enter_newline_suppressed(&self) -> bool {
        self.enter_suppress_until
            .read()
            .unwrap()
            .map_or(false, |until| Instant::now() < until)
    }

    pub fn set_focus(&self, focused: bool) {
        self.has_focus.store(focused, Ordering::Release);
    }

    pub fn has_focus(&self) -> bool {
        self.has_focus.load(Ordering::Acquire)
    }

    pub fn update_snapshot(&self, snap: Arc<ViewportSnapshot>, selection: Option<CellSelection>) {
        *self.snapshot.write().unwrap() = snap;
        *self.selection.write().unwrap() = selection;
    }

    pub fn set_name(&self, tab_name: &str) -> Option<(String, String)> {
        let mut name = self.tab_name.write().unwrap();
        if *name != tab_name {
            let old = std::mem::replace(&mut *name, tab_name.to_string());
            Some((old, tab_name.to_string()))
        } else {
            None
        }
    }

    pub fn update_metrics(&self, cell_w: i32, cell_h: i32) {
        *self.cell_w.write().unwrap() = cell_w.max(1);
        *self.cell_h.write().unwrap() = cell_h.max(1);
    }

    pub fn snapshot(&self) -> Arc<ViewportSnapshot> {
        self.snapshot.read().unwrap().clone()
    }
}

#[implement(IRawElementProviderSimple, ITextProvider, ITextProvider2)]
pub struct TerminalUiaProvider {
    state: Arc<UiaSharedState>,
}

impl TerminalUiaProvider {
    pub fn new(state: Arc<UiaSharedState>) -> Self {
        Self { state }
    }

    fn make_range(&self, snap: Arc<ViewportSnapshot>, start: usize, end: usize) -> ITextRangeProvider {
        self.make_range_with_enter_flag(snap, start, end, false)
    }

    fn make_range_with_enter_flag(
        &self,
        snap: Arc<ViewportSnapshot>,
        start: usize,
        end: usize,
        enter_suppressed: bool,
    ) -> ITextRangeProvider {
        let len = snap.doc_len();
        let s = start.min(len);
        let e = end.clamp(s, len);
        TerminalTextRange {
            state: Arc::clone(&self.state),
            snap: RwLock::new(snap),
            start: RwLock::new(s),
            end: RwLock::new(e),
            enter_suppressed: AtomicBool::new(enter_suppressed),
        }
        .into()
    }
}

impl IRawElementProviderSimple_Impl for TerminalUiaProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        // Thread-safe server-side provider: UIA queries read lock-free Arc<ViewportSnapshot> & AtomicBool
        // without blocking or stalling on the Win32 UI thread.
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, patternid: UIA_PATTERN_ID) -> Result<IUnknown> {
        if patternid == UIA_TextPatternId {
            let iface: ITextProvider = unsafe { self.cast()? };
            Ok(iface.cast()?)
        } else if patternid == UIA_TextPattern2Id {
            let iface: ITextProvider2 = unsafe { self.cast()? };
            Ok(iface.cast()?)
        } else {
            Err(windows::core::Error::empty())
        }
    }

    fn GetPropertyValue(&self, propertyid: UIA_PROPERTY_ID) -> Result<VARIANT> {
        if propertyid == UIA_ControlTypePropertyId {
            Ok(VARIANT::from(UIA_DocumentControlTypeId.0 as i32))
        } else if propertyid == UIA_NamePropertyId {
            let name = self.state.tab_name.read().unwrap().clone();
            Ok(VARIANT::from(BSTR::from(name)))
        } else if propertyid == UIA_AutomationIdPropertyId {
            Ok(VARIANT::from(BSTR::from("ClearTermViewport")))
        } else if propertyid == UIA_ProviderDescriptionPropertyId {
            Ok(VARIANT::from(BSTR::from("ClearTerm Bounded UIA Terminal Provider")))
        } else if propertyid == UIA_NativeWindowHandlePropertyId {
            Ok(VARIANT::from(self.state.hwnd.0 as isize as i32))
        } else if propertyid == UIA_HasKeyboardFocusPropertyId {
            Ok(VARIANT::from(self.state.has_focus()))
        } else if propertyid == UIA_IsEnabledPropertyId
            || propertyid == UIA_IsControlElementPropertyId
            || propertyid == UIA_IsContentElementPropertyId
            || propertyid == UIA_IsKeyboardFocusablePropertyId
            || propertyid == UIA_IsTextPatternAvailablePropertyId
            || propertyid == UIA_IsTextPattern2AvailablePropertyId
        {
            Ok(VARIANT::from(true))
        } else {
            Ok(VARIANT::default())
        }
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(self.state.hwnd) }
    }
}

impl ITextProvider_Impl for TerminalUiaProvider_Impl {
    fn GetSelection(&self) -> Result<*mut windows::Win32::System::Com::SAFEARRAY> {
        let snap = self.state.snapshot();
        let sel = *self.state.selection.read().unwrap();
        let (start, end, enter_suppressed) = if let Some(s) = sel {
            let ((r0, c0), (r1, c1)) = s.ordered();
            let u0 = if r0 < snap.rows {
                snap.col_to_utf16[r0][c0.min(snap.cols)]
            } else {
                0
            };
            let u1 = if r1 < snap.rows {
                snap.col_to_utf16[r1][(c1 + 1).min(snap.cols)]
            } else {
                snap.doc_len()
            };
            (u0, u1, false)
        } else {
            (
                snap.caret_utf16,
                snap.caret_utf16,
                self.state.is_enter_newline_suppressed(),
            )
        };
        let range = self.make_range_with_enter_flag(snap, start, end, enter_suppressed);
        single_range_safearray(range)
    }

    fn GetVisibleRanges(&self) -> Result<*mut windows::Win32::System::Com::SAFEARRAY> {
        let snap = self.state.snapshot();
        let end = snap.doc_len();
        let range = self.make_range(snap, 0, end);
        single_range_safearray(range)
    }

    fn RangeFromChild(
        &self,
        _childelement: Option<&IRawElementProviderSimple>,
    ) -> Result<ITextRangeProvider> {
        let snap = self.state.snapshot();
        let end = snap.doc_len();
        Ok(self.make_range(snap, 0, end))
    }

    fn RangeFromPoint(&self, point: &UiaPoint) -> Result<ITextRangeProvider> {
        let snap = self.state.snapshot();
        let mut origin = POINT { x: 0, y: 0 };
        unsafe {
            let _ = ClientToScreen(self.state.hwnd, &mut origin);
        }
        let cell_w = *self.state.cell_w.read().unwrap();
        let cell_h = *self.state.cell_h.read().unwrap();
        let rel_x = (point.x as i32 - origin.x).max(0);
        let rel_y = (point.y as i32 - origin.y).max(0);
        let col = ((rel_x / cell_w) as usize).min(snap.cols);
        let row = ((rel_y / cell_h) as usize).min(snap.rows.saturating_sub(1));
        let off = if row < snap.rows {
            snap.col_to_utf16[row][col]
        } else {
            snap.doc_len()
        };
        Ok(self.make_range(snap, off, off))
    }

    fn DocumentRange(&self) -> Result<ITextRangeProvider> {
        let snap = self.state.snapshot();
        let end = snap.doc_len();
        Ok(self.make_range(snap, 0, end))
    }

    fn SupportedTextSelection(&self) -> Result<SupportedTextSelection> {
        Ok(SupportedTextSelection_Single)
    }
}

impl ITextProvider2_Impl for TerminalUiaProvider_Impl {
    fn RangeFromAnnotation(
        &self,
        _annotationelement: Option<&IRawElementProviderSimple>,
    ) -> Result<ITextRangeProvider> {
        let snap = self.state.snapshot();
        Ok(self.make_range(snap, 0, 0))
    }

    fn GetCaretRange(&self, isactive: *mut BOOL) -> Result<ITextRangeProvider> {
        if !isactive.is_null() {
            // Use thread-safe AtomicBool maintained by WM_SETFOCUS/WM_KILLFOCUS
            // (Win32 GetFocus() is thread-local and returns 0 when queried from UIA RPC threads!)
            unsafe {
                *isactive = BOOL::from(self.state.has_focus());
            }
        }
        let snap = self.state.snapshot();
        let caret = snap.caret_utf16;
        let suppressed = self.state.is_enter_newline_suppressed();
        Ok(self.make_range_with_enter_flag(snap, caret, caret, suppressed))
    }
}

/// Private COM marker interface implemented only by in-process `TerminalTextRange`.
/// Used to validate `ITextRangeProvider` arguments before `as_impl()` so foreign or
/// marshaled proxy ranges never trigger undefined behavior.
#[interface("a8f5c7e2-4b91-4d3e-9a21-6c8b7f1d2e04")]
unsafe trait IClearTermTextRangeMarker: IUnknown {}

fn downcast_own_range(other: &ITextRangeProvider) -> Option<&TerminalTextRange> {
    if other.cast::<IClearTermTextRangeMarker>().is_ok() {
        Some(unsafe { other.as_impl() })
    } else {
        None
    }
}

#[implement(ITextRangeProvider, IClearTermTextRangeMarker)]
pub struct TerminalTextRange {
    state: Arc<UiaSharedState>,
    snap: RwLock<Arc<ViewportSnapshot>>,
    start: RwLock<usize>,
    end: RwLock<usize>,
    enter_suppressed: AtomicBool,
}

impl IClearTermTextRangeMarker_Impl for TerminalTextRange_Impl {}

impl TerminalTextRange {
    fn endpoints(&self) -> (Arc<ViewportSnapshot>, usize, usize) {
        let snap = self.snap.read().unwrap().clone();
        let len = snap.doc_len();
        let s = (*self.start.read().unwrap()).min(len);
        let e = (*self.end.read().unwrap()).clamp(s, len);
        (snap, s, e)
    }

    fn set_endpoints(&self, s: usize, e: usize) {
        let len = self.snap.read().unwrap().doc_len();
        let s = s.min(len);
        let e = e.clamp(s, len);
        *self.start.write().unwrap() = s;
        *self.end.write().unwrap() = e;
    }
}

/// Pure testable range arithmetic used by `ITextRangeProvider`
pub mod range_math {
    use super::*;

    pub fn is_word_char(u: u16) -> bool {
        if let Some(c) = char::from_u32(u as u32) {
            c.is_alphanumeric() || c == '_'
        } else {
            // Surrogate code unit -> treat as word char
            true
        }
    }

    pub fn is_newline_unit(u: u16) -> bool {
        u == b'\r' as u16 || u == b'\n' as u16
    }

    pub fn next_char_boundary(snap: &ViewportSnapshot, pos: usize) -> usize {
        let len = snap.doc_len();
        if pos >= len {
            return len;
        }
        let u = snap.utf16_text[pos];
        // Treat CRLF as one logical character unit
        if u == b'\r' as u16 && pos + 1 < len && snap.utf16_text[pos + 1] == b'\n' as u16 {
            return pos + 2;
        }
        // High surrogate + low surrogate
        if (0xD800..=0xDBFF).contains(&u) && pos + 1 < len {
            let u2 = snap.utf16_text[pos + 1];
            if (0xDC00..=0xDFFF).contains(&u2) {
                return pos + 2;
            }
        }
        pos + 1
    }

    pub fn prev_char_boundary(snap: &ViewportSnapshot, pos: usize) -> usize {
        if pos == 0 {
            return 0;
        }
        let p = pos.min(snap.doc_len()) - 1;
        let u = snap.utf16_text[p];
        if u == b'\n' as u16 && p > 0 && snap.utf16_text[p - 1] == b'\r' as u16 {
            return p - 1;
        }
        if (0xDC00..=0xDFFF).contains(&u) && p > 0 {
            let u0 = snap.utf16_text[p - 1];
            if (0xD800..=0xDBFF).contains(&u0) {
                return p - 1;
            }
        }
        p
    }

    pub fn word_span_at(snap: &ViewportSnapshot, pos: usize) -> (usize, usize) {
        let len = snap.doc_len();
        if len == 0 {
            return (0, 0);
        }
        let p = pos.min(len);
        if p == len {
            return (len, len);
        }
        let row = snap.row_of_offset(p);
        let row_start = snap.line_starts[row];
        let row_text_end = snap.line_text_ends[row];
        let row_end = snap.line_ends[row];

        if p >= row_text_end {
            return (row_text_end, row_end);
        }

        let ch_class = classify_word(snap.utf16_text[p]);
        let mut s = p;
        while s > row_start && classify_word(snap.utf16_text[s - 1]) == ch_class {
            s -= 1;
        }
        let mut e = p + 1;
        while e < row_text_end && classify_word(snap.utf16_text[e]) == ch_class {
            e += 1;
        }
        // Include trailing horizontal whitespace in word span (standard Windows UIA convention)
        if ch_class != 0 {
            while e < row_text_end && snap.utf16_text[e] == b' ' as u16 {
                e += 1;
            }
        }
        (s, e)
    }

    fn classify_word(u: u16) -> u8 {
        if u == b' ' as u16 || u == b'\t' as u16 {
            0
        } else if is_word_char(u) {
            1
        } else if is_newline_unit(u) {
            3
        } else {
            2
        }
    }

    pub fn expand_to_unit(snap: &ViewportSnapshot, start: usize, unit: TextUnit) -> (usize, usize) {
        let len = snap.doc_len();
        if len == 0 || snap.rows == 0 {
            return (0, 0);
        }
        let s = start.min(len);
        if unit == TextUnit_Character {
            if s < len {
                (s, next_char_boundary(snap, s))
            } else {
                (len, len)
            }
        } else if unit == TextUnit_Word {
            word_span_at(snap, s)
        } else if unit == TextUnit_Line || unit == TextUnit_Paragraph || unit == TextUnit_Format {
            let r = snap.row_of_offset(s);
            (snap.line_starts[r], snap.line_ends[r])
        } else if unit == TextUnit_Page || unit == TextUnit_Document {
            (0, len)
        } else {
            (s, s)
        }
    }

    pub fn move_endpoint_by_unit(
        snap: &ViewportSnapshot,
        pos: usize,
        unit: TextUnit,
        count: i32,
    ) -> (usize, i32) {
        if count == 0 || snap.rows == 0 {
            return (pos.min(snap.doc_len()), 0);
        }
        let len = snap.doc_len();
        let mut cur = pos.min(len);
        let mut moved = 0i32;

        if unit == TextUnit_Character {
            if count > 0 {
                for _ in 0..count {
                    let next = next_char_boundary(snap, cur);
                    if next == cur {
                        break;
                    }
                    cur = next;
                    moved += 1;
                }
            } else {
                for _ in 0..(-count) {
                    let prev = prev_char_boundary(snap, cur);
                    if prev == cur {
                        break;
                    }
                    cur = prev;
                    moved -= 1;
                }
            }
        } else if unit == TextUnit_Word {
            if count > 0 {
                for _ in 0..count {
                    if cur >= len {
                        break;
                    }
                    let (_, e) = word_span_at(snap, cur);
                    let next = if e > cur { e } else { next_char_boundary(snap, cur) };
                    if next == cur {
                        break;
                    }
                    cur = next;
                    moved += 1;
                }
            } else {
                for _ in 0..(-count) {
                    if cur == 0 {
                        break;
                    }
                    let prev = prev_char_boundary(snap, cur);
                    let (s, _) = word_span_at(snap, prev);
                    cur = s;
                    moved -= 1;
                }
            }
        } else if unit == TextUnit_Line || unit == TextUnit_Paragraph || unit == TextUnit_Format {
            let cur_row = snap.row_of_offset(cur);
            if count > 0 {
                let mut target_row = cur_row;
                for _ in 0..count {
                    if target_row + 1 < snap.rows {
                        target_row += 1;
                        cur = snap.line_starts[target_row];
                        moved += 1;
                    } else if cur < len {
                        cur = len;
                        moved += 1;
                        break;
                    } else {
                        break;
                    }
                }
            } else {
                let mut target_row = cur_row;
                for _ in 0..(-count) {
                    if cur > snap.line_starts[target_row] {
                        cur = snap.line_starts[target_row];
                        moved -= 1;
                    } else if target_row > 0 {
                        target_row -= 1;
                        cur = snap.line_starts[target_row];
                        moved -= 1;
                    } else {
                        break;
                    }
                }
            }
        } else if unit == TextUnit_Page || unit == TextUnit_Document {
            if count > 0 && cur < len {
                cur = len;
                moved = 1;
            } else if count < 0 && cur > 0 {
                cur = 0;
                moved = -1;
            }
        }

        (cur, moved)
    }
}

impl ITextRangeProvider_Impl for TerminalTextRange_Impl {
    fn Clone(&self) -> Result<ITextRangeProvider> {
        let (snap, s, e) = self.endpoints();
        Ok(TerminalTextRange {
            state: Arc::clone(&self.state),
            snap: RwLock::new(snap),
            start: RwLock::new(s),
            end: RwLock::new(e),
            enter_suppressed: AtomicBool::new(self.enter_suppressed.load(Ordering::Acquire)),
        }
        .into())
    }

    fn Compare(&self, range: Option<&ITextRangeProvider>) -> Result<BOOL> {
        let Some(other_impl) = range.and_then(downcast_own_range) else {
            return Ok(BOOL(0));
        };
        let (_, s1, e1) = self.endpoints();
        let (_, s2, e2) = other_impl.endpoints();
        Ok(BOOL::from(s1 == s2 && e1 == e2))
    }

    fn CompareEndpoints(
        &self,
        endpoint: TextPatternRangeEndpoint,
        targetrange: Option<&ITextRangeProvider>,
        targetendpoint: TextPatternRangeEndpoint,
    ) -> Result<i32> {
        let Some(other_impl) = targetrange.and_then(downcast_own_range) else {
            return Err(E_INVALIDARG.into());
        };
        let (_, s1, e1) = self.endpoints();
        let (_, s2, e2) = other_impl.endpoints();
        let p1 = if endpoint == TextPatternRangeEndpoint_Start {
            s1
        } else {
            e1
        };
        let p2 = if targetendpoint == TextPatternRangeEndpoint_Start {
            s2
        } else {
            e2
        };
        Ok(p1.cmp(&p2) as i32)
    }

    fn ExpandToEnclosingUnit(&self, unit: TextUnit) -> Result<()> {
        let (snap, s, _) = self.endpoints();
        if self.enter_suppressed.load(Ordering::Acquire)
            && self.state.is_enter_newline_suppressed()
            && (unit == TextUnit_Line || unit == TextUnit_Paragraph || unit == TextUnit_Format)
        {
            // Behave like a blank new line for NVDA EditableTextBase.script_caret_newLine
            // so pressing Enter never reads the shell prompt (`PS >`, `%`, `$`, `user@host$`).
            self.set_endpoints(s, s);
            return Ok(());
        }
        let (ns, ne) = range_math::expand_to_unit(&snap, s, unit);
        self.set_endpoints(ns, ne);
        Ok(())
    }

    fn FindAttribute(
        &self,
        _attributeid: UIA_TEXTATTRIBUTE_ID,
        _val: &VARIANT,
        _backward: BOOL,
    ) -> Result<ITextRangeProvider> {
        Err(windows::core::Error::empty())
    }

    fn FindText(
        &self,
        text: &BSTR,
        backward: BOOL,
        ignorecase: BOOL,
    ) -> Result<ITextRangeProvider> {
        let (snap, s, e) = self.endpoints();
        let needle: Vec<u16> = text.as_wide().to_vec();
        if needle.is_empty() || s >= e {
            return Err(windows::core::Error::empty());
        }
        let hay = &snap.utf16_text[s..e];
        if needle.len() > hay.len() {
            return Err(windows::core::Error::empty());
        }
        let eq = |a: u16, b: u16| -> bool {
            if ignorecase.as_bool() {
                (a as u32)
                    .try_into()
                    .ok()
                    .and_then(|ca: char| char::from_u32(b as u32).map(|cb| ca.eq_ignore_ascii_case(&cb)))
                    .unwrap_or(a == b)
            } else {
                a == b
            }
        };

        let found = if backward.as_bool() {
            (0..=hay.len() - needle.len())
                .rev()
                .find(|&i| (0..needle.len()).all(|j| eq(hay[i + j], needle[j])))
        } else {
            (0..=hay.len() - needle.len())
                .find(|&i| (0..needle.len()).all(|j| eq(hay[i + j], needle[j])))
        };

        match found {
            Some(pos) => Ok(TerminalTextRange {
                state: Arc::clone(&self.state),
                snap: RwLock::new(snap),
                start: RwLock::new(s + pos),
                end: RwLock::new(s + pos + needle.len()),
                enter_suppressed: AtomicBool::new(false),
            }
            .into()),
            None => Err(windows::core::Error::empty()),
        }
    }

    fn GetAttributeValue(&self, _attributeid: UIA_TEXTATTRIBUTE_ID) -> Result<VARIANT> {
        Ok(VARIANT::default())
    }

    fn GetBoundingRectangles(&self) -> Result<*mut windows::Win32::System::Com::SAFEARRAY> {
        let (snap, s, e) = self.endpoints();
        let mut origin = POINT { x: 0, y: 0 };
        unsafe {
            let _ = ClientToScreen(self.state.hwnd, &mut origin);
        }
        let cell_w = *self.state.cell_w.read().unwrap() as f64;
        let cell_h = *self.state.cell_h.read().unwrap() as f64;

        let mut rects: Vec<f64> = Vec::new();
        if snap.rows > 0 {
            if s == e {
                // Degenerate caret rect
                let (row, col) = snap.utf16_to_cell[s.min(snap.utf16_to_cell.len() - 1)];
                let x = origin.x as f64 + (col as f64) * cell_w;
                let y = origin.y as f64 + (row as f64) * cell_h;
                rects.extend_from_slice(&[x, y, cell_w, cell_h]);
            } else {
                let start_row = snap.row_of_offset(s);
                let end_row = snap.row_of_offset(e.saturating_sub(1));
                for r in start_row..=end_row {
                    let seg_s = s.max(snap.line_starts[r]);
                    let seg_e = e.min(snap.line_text_ends[r]);
                    let (_, col_start) = snap.utf16_to_cell[seg_s.min(snap.utf16_to_cell.len() - 1)];
                    let col_end = if seg_e > seg_s {
                        let (_, last_c) =
                            snap.utf16_to_cell[(seg_e - 1).min(snap.utf16_to_cell.len() - 1)];
                        let extra = if r < snap.rows
                            && last_c < snap.cols
                            && snap.screen_rows[r].cells[last_c].is_wide()
                        {
                            2
                        } else {
                            1
                        };
                        (last_c + extra).min(snap.cols)
                    } else {
                        (col_start + 1).min(snap.cols)
                    };
                    let x = origin.x as f64 + (col_start as f64) * cell_w;
                    let y = origin.y as f64 + (r as f64) * cell_h;
                    let w = ((col_end.saturating_sub(col_start)).max(1) as f64) * cell_w;
                    rects.extend_from_slice(&[x, y, w, cell_h]);
                }
            }
        }

        unsafe {
            let sa = SafeArrayCreateVector(VT_R8, 0, rects.len() as u32);
            if sa.is_null() {
                return Err(windows::core::Error::from_win32());
            }
            for (idx, val) in rects.iter().enumerate() {
                let i = idx as i32;
                let _ = SafeArrayPutElement(sa, &i, val as *const f64 as *const c_void);
            }
            Ok(sa)
        }
    }

    fn GetEnclosingElement(&self) -> Result<IRawElementProviderSimple> {
        let provider: IRawElementProviderSimple = TerminalUiaProvider::new(Arc::clone(&self.state)).into();
        Ok(provider)
    }

    fn GetText(&self, maxlength: i32) -> Result<BSTR> {
        if self.enter_suppressed.load(Ordering::Acquire) && self.state.is_enter_newline_suppressed()
        {
            return Ok(BSTR::new());
        }
        let (snap, s, e) = self.endpoints();
        let slice = snap.get_text_slice(s, e);
        if maxlength >= 0 && (maxlength as usize) < slice.len() {
            Ok(BSTR::from_wide(&slice[..maxlength as usize])?)
        } else {
            Ok(BSTR::from_wide(&slice)?)
        }
    }

    fn Move(&self, unit: TextUnit, count: i32) -> Result<i32> {
        // Explicit review-cursor Move immediately opts out of post-Enter newline suppression
        self.enter_suppressed.store(false, Ordering::Release);
        let (snap, s, e) = self.endpoints();
        if count == 0 || snap.rows == 0 {
            return Ok(0);
        }
        let is_degenerate = s == e;
        if unit == TextUnit_Line || unit == TextUnit_Paragraph || unit == TextUnit_Format {
            // Line move works identically and cleanly for both degenerate (NVDA review cursor)
            // and non-degenerate ranges (NVDA Say All), never getting stuck mid-line or looping on last row.
            let cur_row = snap.row_of_offset(s) as isize;
            let max_row = snap.rows.saturating_sub(1) as isize;
            let target_row = (cur_row + count as isize).clamp(0, max_row);
            let moved = (target_row - cur_row) as i32;
            if moved != 0 {
                let r = target_row as usize;
                if is_degenerate {
                    let pos = snap.line_starts[r];
                    self.set_endpoints(pos, pos);
                } else {
                    self.set_endpoints(snap.line_starts[r], snap.line_ends[r]);
                }
            }
            return Ok(moved);
        }

        if is_degenerate {
            let (ns, moved) = range_math::move_endpoint_by_unit(&snap, s, unit, count);
            self.set_endpoints(ns, ns);
            Ok(moved)
        } else {
            let (ns, moved) = range_math::move_endpoint_by_unit(&snap, s, unit, count);
            if moved != 0 {
                let (es, ee) = range_math::expand_to_unit(&snap, ns, unit);
                self.set_endpoints(es, ee);
            }
            Ok(moved)
        }
    }

    fn MoveEndpointByUnit(
        &self,
        endpoint: TextPatternRangeEndpoint,
        unit: TextUnit,
        count: i32,
    ) -> Result<i32> {
        let (snap, mut s, mut e) = self.endpoints();
        if endpoint == TextPatternRangeEndpoint_Start {
            let (ns, moved) = range_math::move_endpoint_by_unit(&snap, s, unit, count);
            s = ns;
            if s > e {
                e = s;
            }
            self.set_endpoints(s, e);
            Ok(moved)
        } else {
            let (ne, moved) = range_math::move_endpoint_by_unit(&snap, e, unit, count);
            e = ne;
            if e < s {
                s = e;
            }
            self.set_endpoints(s, e);
            Ok(moved)
        }
    }

    fn MoveEndpointByRange(
        &self,
        endpoint: TextPatternRangeEndpoint,
        targetrange: Option<&ITextRangeProvider>,
        targetendpoint: TextPatternRangeEndpoint,
    ) -> Result<()> {
        let Some(other_impl) = targetrange.and_then(downcast_own_range) else {
            return Err(E_INVALIDARG.into());
        };
        let (_, mut s, mut e) = self.endpoints();
        let (_, ts, te) = other_impl.endpoints();
        let target_pos = if targetendpoint == TextPatternRangeEndpoint_Start {
            ts
        } else {
            te
        };
        if endpoint == TextPatternRangeEndpoint_Start {
            s = target_pos;
            if s > e {
                e = s;
            }
        } else {
            e = target_pos;
            if e < s {
                s = e;
            }
        }
        self.set_endpoints(s, e);
        Ok(())
    }

    fn Select(&self) -> Result<()> {
        let (snap, s, e) = self.endpoints();
        if s == e {
            *self.state.selection.write().unwrap() = None;
        } else {
            let a = snap.utf16_to_cell[s.min(snap.utf16_to_cell.len() - 1)];
            let b = snap.utf16_to_cell[e.saturating_sub(1).min(snap.utf16_to_cell.len() - 1)];
            *self.state.selection.write().unwrap() = Some(CellSelection { anchor: a, end: b });
        }
        Ok(())
    }

    fn AddToSelection(&self) -> Result<()> {
        self.Select()
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        *self.state.selection.write().unwrap() = None;
        Ok(())
    }

    fn ScrollIntoView(&self, _aligntotop: BOOL) -> Result<()> {
        Ok(())
    }

    fn GetChildren(&self) -> Result<*mut windows::Win32::System::Com::SAFEARRAY> {
        unsafe {
            let sa = SafeArrayCreateVector(VT_UNKNOWN, 0, 0);
            if sa.is_null() {
                return Err(windows::core::Error::from_win32());
            }
            Ok(sa)
        }
    }
}

fn single_range_safearray(
    range: ITextRangeProvider,
) -> Result<*mut windows::Win32::System::Com::SAFEARRAY> {
    unsafe {
        let sa = SafeArrayCreateVector(VT_UNKNOWN, 0, 1);
        if sa.is_null() {
            return Err(windows::core::Error::from_win32());
        }
        let idx: i32 = 0;
        let unk: IUnknown = range.cast()?;
        // For VT_UNKNOWN, SafeArrayPutElement expects the raw IUnknown* directly and AddRefs it
        SafeArrayPutElement(sa, &idx, unk.as_raw())?;
        Ok(sa)
    }
}

pub fn clients_are_listening() -> bool {
    unsafe { UiaClientsAreListening().as_bool() }
}

pub fn raise_focus_changed(provider: &IRawElementProviderSimple) {
    if !clients_are_listening() {
        return;
    }
    unsafe {
        let _ = UiaRaiseAutomationEvent(provider, UIA_AutomationFocusChangedEventId);
    }
}

pub fn raise_selection_changed(provider: &IRawElementProviderSimple) {
    if !clients_are_listening() {
        return;
    }
    unsafe {
        let _ = UiaRaiseAutomationEvent(provider, UIA_Text_TextSelectionChangedEventId);
    }
}

pub fn raise_text_changed(provider: &IRawElementProviderSimple) {
    if !clients_are_listening() {
        return;
    }
    unsafe {
        let _ = UiaRaiseAutomationEvent(provider, UIA_Text_TextChangedEventId);
    }
}

pub fn raise_name_changed(provider: &IRawElementProviderSimple, old_name: &str, new_name: &str) {
    if old_name == new_name || !clients_are_listening() {
        return;
    }
    unsafe {
        let _ = UiaRaiseAutomationPropertyChangedEvent(
            provider,
            UIA_NamePropertyId,
            &VARIANT::from(BSTR::from(old_name)),
            &VARIANT::from(BSTR::from(new_name)),
        );
    }
}

pub fn disconnect_provider(provider: &IRawElementProviderSimple) {
    unsafe {
        let _ = UiaDisconnectProvider(provider);
    }
}

#[cfg(test)]
mod tests {
    use super::range_math::*;
    use super::*;
    use crate::tab::BurstController;
    use crate::terminal::{Terminal, ViewportSnapshot, VtProcessor};

    #[test]
    fn test_uia_line_navigation_preserves_row_zero_and_cjk_caret() {
        let mut term = Terminal::new(30, 4, 100);
        let mut proc = VtProcessor::new();
        proc.advance(&mut term, "첫줄 alpha beta\r\n둘째줄 gamma\r\n셋째줄".as_bytes());
        let snap = ViewportSnapshot::from_terminal(&term, 0);

        // Expand line 0 from offset 0 -> MUST contain exact top line "첫줄 alpha beta"
        let (s0, e0) = expand_to_unit(&snap, 0, TextUnit_Line);
        assert_eq!(s0, 0);
        let line0 = String::from_utf16(&snap.get_text_slice(s0, e0)).unwrap();
        assert_eq!(line0, "첫줄 alpha beta\r\n");

        // Move line forward from row 0 -> row 1 -> row 2
        let (p1, m1) = move_endpoint_by_unit(&snap, 0, TextUnit_Line, 1);
        assert_eq!(m1, 1);
        let (s1, e1) = expand_to_unit(&snap, p1, TextUnit_Line);
        assert_eq!(
            String::from_utf16(&snap.get_text_slice(s1, e1)).unwrap(),
            "둘째줄 gamma\r\n"
        );

        // Move back up to row 0
        let (p0, mb) = move_endpoint_by_unit(&snap, p1, TextUnit_Line, -1);
        assert_eq!(mb, -1);
        assert_eq!(p0, 0);

        // Word expansion on Korean word "첫줄"
        let (ws, we) = expand_to_unit(&snap, 0, TextUnit_Word);
        assert_eq!(
            String::from_utf16(&snap.get_text_slice(ws, we)).unwrap(),
            "첫줄 "
        );

        // Move cursor left by 2 columns onto '줄' (col 4..6) in "셋째줄"
        proc.advance(&mut term, b"\x1b[2D");
        let snap2 = ViewportSnapshot::from_terminal(&term, 0);
        let (cs, ce) = expand_to_unit(&snap2, snap2.caret_utf16, TextUnit_Character);
        assert_eq!(
            String::from_utf16(&snap2.get_text_slice(cs, ce)).unwrap(),
            "줄"
        );
    }

    #[test]
    fn test_burst_controller_protects_against_floods() {
        let mut bc = BurstController::new();
        // Normal interactive output (100 bytes, 1 line) -> NOT burst
        assert!(!bc.observe(100, 1));
        // Sudden flood (64 KB, 200 lines) -> enters burst protection immediately
        assert!(bc.observe(65_536, 200));
        // User presses Ctrl+C -> immediately exits burst mode for instant responsiveness
        bc.on_user_input();
        assert!(!bc.observe(65_600, 1));
    }

    #[test]
    fn test_focus_regain_and_review_cursor_line_navigation() {
        let state = UiaSharedState::new(HWND::default(), 10, 20);
        let mut term = Terminal::new(30, 4, 100);
        let mut proc = VtProcessor::new();
        proc.advance(&mut term, "LineZero\r\nLineOne middle\r\nLineTwo".as_bytes());
        let snap = Arc::new(ViewportSnapshot::from_terminal(&term, 0));
        state.update_snapshot(Arc::clone(&snap), None);
        assert!(state.set_name("Tab 1 - Shell").is_some());
        // Updating snapshot repeatedly must NEVER alter or re-trigger tab_name changes
        state.update_snapshot(Arc::clone(&snap), None);
        assert!(state.set_name("Tab 1 - Shell").is_none());

        // Simulate focus loss and regain (thread-safe AtomicBool, independent of Win32 GetFocus())
        let provider: ITextProvider2 = TerminalUiaProvider::new(Arc::clone(&state)).into();
        let mut active = BOOL(0);
        state.set_focus(true);
        let caret_range = unsafe { provider.GetCaretRange(&mut active).unwrap() };
        assert!(active.as_bool(), "isActive must be TRUE when focused");

        state.set_focus(false);
        let _ = unsafe { provider.GetCaretRange(&mut active).unwrap() };
        assert!(!active.as_bool(), "isActive must be FALSE when unfocused");

        state.set_focus(true);
        let caret_after = unsafe { provider.GetCaretRange(&mut active).unwrap() };
        assert!(active.as_bool(), "isActive must return TRUE after focus regain");

        // NVDA+L on current line (LineTwo)
        unsafe {
            caret_after.ExpandToEnclosingUnit(TextUnit_Line).unwrap();
            let text = caret_after.GetText(-1).unwrap().to_string();
            assert_eq!(text, "LineTwo\r\n");

            // NVDA review cursor Move(Line, -1) from degenerate range in middle of LineOne -> LineZero
            let moved = caret_range.Move(TextUnit_Line, -1).unwrap();
            assert_eq!(moved, -1);
            caret_range.ExpandToEnclosingUnit(TextUnit_Line).unwrap();
            assert_eq!(caret_range.GetText(-1).unwrap().to_string(), "LineOne middle\r\n");

            let moved2 = caret_range.Move(TextUnit_Line, -1).unwrap();
            assert_eq!(moved2, -1);
            assert_eq!(caret_range.GetText(-1).unwrap().to_string(), "LineZero\r\n");

            // Moving past row 0 must return 0 (no wrap/loop)
            assert_eq!(caret_range.Move(TextUnit_Line, -1).unwrap(), 0);
        }
    }

    #[test]
    fn test_enter_newline_suppression_silences_caret_prompt_but_preserves_doc_and_review() {
        let state = UiaSharedState::new(HWND::default(), 10, 20);
        let mut term = Terminal::new(40, 4, 100);
        let mut proc = VtProcessor::new();
        proc.advance(&mut term, "prev output\r\nPS C:\\Users\\Test> ".as_bytes());
        let snap = Arc::new(ViewportSnapshot::from_terminal(&term, 0));
        state.update_snapshot(Arc::clone(&snap), None);
        state.set_focus(true);

        let prov_simple: IRawElementProviderSimple =
            TerminalUiaProvider::new(Arc::clone(&state)).into();
        let prov1: ITextProvider = prov_simple.cast().unwrap();
        let prov2: ITextProvider2 = prov_simple.cast().unwrap();

        // Simulate Enter key -> brief post-Enter suppression active
        state.suppress_enter_newline_read(Duration::from_secs(2));
        let mut active = BOOL(0);
        unsafe {
            let r = prov2.GetCaretRange(&mut active).unwrap();
            r.ExpandToEnclosingUnit(TextUnit_Line).unwrap();
            assert_eq!(
                r.GetText(-1).unwrap().to_string(),
                "",
                "Post-Enter caret line expansion must stay blank so NVDA script_caret_newLine does not speak prompt"
            );

            // DocumentRange must still expose full text for dynamic reading (NVDA+5)
            let doc = prov1.DocumentRange().unwrap();
            assert!(doc.GetText(-1).unwrap().to_string().contains("PS C:\\Users\\Test>"));

            // Explicit review-cursor Move must still read real text immediately
            let moved = r.Move(TextUnit_Line, -1).unwrap();
            assert_eq!(moved, -1);
            r.ExpandToEnclosingUnit(TextUnit_Line).unwrap();
            assert_eq!(r.GetText(-1).unwrap().to_string(), "prev output\r\n");

            // Once cleared (next arrow key / timeout), GetCaretRange reads prompt normally again
            state.clear_enter_newline_suppression();
            let r2 = prov2.GetCaretRange(&mut active).unwrap();
            r2.ExpandToEnclosingUnit(TextUnit_Line).unwrap();
            assert_eq!(r2.GetText(-1).unwrap().to_string(), "PS C:\\Users\\Test> \r\n");
        }
    }

    #[implement(ITextRangeProvider)]
    struct ForeignTextRange;

    impl ITextRangeProvider_Impl for ForeignTextRange_Impl {
        fn Clone(&self) -> Result<ITextRangeProvider> {
            Err(windows::core::Error::empty())
        }
        fn Compare(&self, _: Option<&ITextRangeProvider>) -> Result<BOOL> {
            Ok(BOOL(0))
        }
        fn CompareEndpoints(
            &self,
            _: TextPatternRangeEndpoint,
            _: Option<&ITextRangeProvider>,
            _: TextPatternRangeEndpoint,
        ) -> Result<i32> {
            Err(E_INVALIDARG.into())
        }
        fn ExpandToEnclosingUnit(&self, _: TextUnit) -> Result<()> {
            Ok(())
        }
        fn FindAttribute(&self, _: UIA_TEXTATTRIBUTE_ID, _: &VARIANT, _: BOOL) -> Result<ITextRangeProvider> {
            Err(windows::core::Error::empty())
        }
        fn FindText(&self, _: &BSTR, _: BOOL, _: BOOL) -> Result<ITextRangeProvider> {
            Err(windows::core::Error::empty())
        }
        fn GetAttributeValue(&self, _: UIA_TEXTATTRIBUTE_ID) -> Result<VARIANT> {
            Ok(VARIANT::default())
        }
        fn GetBoundingRectangles(&self) -> Result<*mut windows::Win32::System::Com::SAFEARRAY> {
            Err(windows::core::Error::empty())
        }
        fn GetEnclosingElement(&self) -> Result<IRawElementProviderSimple> {
            Err(windows::core::Error::empty())
        }
        fn GetText(&self, _: i32) -> Result<BSTR> {
            Ok(BSTR::new())
        }
        fn Move(&self, _: TextUnit, _: i32) -> Result<i32> {
            Ok(0)
        }
        fn MoveEndpointByUnit(&self, _: TextPatternRangeEndpoint, _: TextUnit, _: i32) -> Result<i32> {
            Ok(0)
        }
        fn MoveEndpointByRange(
            &self,
            _: TextPatternRangeEndpoint,
            _: Option<&ITextRangeProvider>,
            _: TextPatternRangeEndpoint,
        ) -> Result<()> {
            Err(E_INVALIDARG.into())
        }
        fn Select(&self) -> Result<()> {
            Ok(())
        }
        fn AddToSelection(&self) -> Result<()> {
            Ok(())
        }
        fn RemoveFromSelection(&self) -> Result<()> {
            Ok(())
        }
        fn ScrollIntoView(&self, _: BOOL) -> Result<()> {
            Ok(())
        }
        fn GetChildren(&self) -> Result<*mut windows::Win32::System::Com::SAFEARRAY> {
            Err(windows::core::Error::empty())
        }
    }

    #[test]
    fn test_uia_range_rejects_foreign_com_range_safely() {
        let state = UiaSharedState::new(HWND::default(), 10, 20);
        let mut term = Terminal::new(20, 3, 100);
        let mut proc = VtProcessor::new();
        proc.advance(&mut term, b"Hello World");
        state.update_snapshot(Arc::new(ViewportSnapshot::from_terminal(&term, 0)), None);

        let prov: ITextProvider = TerminalUiaProvider::new(Arc::clone(&state)).into();
        let own_range = unsafe { prov.DocumentRange().unwrap() };
        let own_clone = unsafe { own_range.Clone().unwrap() };
        let foreign: ITextRangeProvider = ForeignTextRange.into();

        unsafe {
            assert!(own_range.Compare(&own_clone).unwrap().as_bool());
            assert_eq!(
                own_range
                    .CompareEndpoints(
                        TextPatternRangeEndpoint_Start,
                        &own_clone,
                        TextPatternRangeEndpoint_Start
                    )
                    .unwrap(),
                0
            );
            // Foreign range must return FALSE on Compare and E_INVALIDARG on endpoint ops (no UB)
            assert!(!own_range.Compare(&foreign).unwrap().as_bool());
            let cmp_err = own_range
                .CompareEndpoints(
                    TextPatternRangeEndpoint_Start,
                    &foreign,
                    TextPatternRangeEndpoint_Start,
                )
                .unwrap_err();
            assert_eq!(cmp_err.code(), E_INVALIDARG);
            let mv_err = own_range
                .MoveEndpointByRange(
                    TextPatternRangeEndpoint_Start,
                    &foreign,
                    TextPatternRangeEndpoint_Start,
                )
                .unwrap_err();
            assert_eq!(mv_err.code(), E_INVALIDARG);
        }
    }
}
