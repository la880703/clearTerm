use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GlobalFree, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, DeleteObject, EndPaint, GetMonitorInfoW, GetStockObject,
    InvalidateRect, MonitorFromWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_GUI_FONT, DEFAULT_PITCH, FF_DONTCARE, FW_NORMAL, HFONT, HGDIOBJ, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Accessibility::{
    IRawElementProviderSimple, UiaReturnRawElementProvider, UiaRootObjectId,
};
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_TAB_CLASSES, INITCOMMONCONTROLSEX, NMHDR, TCIF_TEXT, TCITEMW,
    TCM_DELETEITEM, TCM_GETCURSEL, TCM_INSERTITEMW, TCM_SETCURSEL, TCM_SETITEMW, TCN_SELCHANGE,
    TCS_FOCUSNEVER, TCS_TABS, WC_TABCONTROLW,
};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::Ime::{
    ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow, CFS_POINT, COMPOSITIONFORM,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, VK_ADD, VK_END, VK_HOME, VK_INSERT, VK_NEXT,
    VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PLUS, VK_PRIOR, VK_RETURN, VK_SUBTRACT, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, AppendMenuW, CreateCaret, CreateMenu, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyCaret, DestroyMenu, DestroyWindow, DispatchMessageW, DrawMenuBar,
    GetClientRect, GetMenu, GetMessageW, HideCaret, KillTimer, LoadCursorW, LoadImageW,
    MessageBoxW, MoveWindow, PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetCaretPos, SetMenu, SetTimer, SetWindowPos, SetWindowTextW, ShowCaret, ShowWindow,
    TranslateMessage, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, HICON, HMENU, IDC_IBEAM,
    IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, MB_ICONINFORMATION, MB_OK, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MINMAXINFO, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SW_SHOW, WA_INACTIVE,
    WM_ACTIVATE, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_DPICHANGED,
    WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_GETOBJECT, WM_IME_COMPOSITION, WM_IME_STARTCOMPOSITION,
    WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NOTIFY, WM_PAINT, WM_RBUTTONDOWN, WM_SETFOCUS, WM_SETFONT, WM_SIZE,
    WM_SYSCHAR, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_EX_APPWINDOW, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE,
};

use crate::config::{AccessibilityMode, AppConfig, BellMode};
use crate::i18n;
use crate::input::{encode_key, encode_mouse, encode_paste, Modifiers};
use crate::pty::{WM_APP_PTY_EXIT, WM_APP_PTY_UPDATE};
use crate::renderer::{CellSelection, GdiRenderer};
use crate::settings_dlg::show_settings_dialog;
use crate::tab::TabSession;
use crate::terminal::cell::Cell;
use crate::terminal::grid::MouseMode;
use crate::terminal::snapshot::{compute_change_summary, ViewportSnapshot};
use crate::uia::{
    disconnect_provider, raise_focus_changed, raise_name_changed, raise_selection_changed,
    raise_text_changed, TerminalUiaProvider, UiaSharedState,
};

// Menu command IDs
const IDM_NEW_TAB: usize = 1001;
const IDM_NEW_POWERSHELL: usize = 1002;
const IDM_NEW_CMD: usize = 1003;
const IDM_NEW_WSL: usize = 1004;
const IDM_CLOSE_TAB: usize = 1005;
const IDM_EXIT: usize = 1006;

const IDM_COPY: usize = 1101;
const IDM_PASTE: usize = 1102;
const IDM_SELECT_ALL: usize = 1103;
const IDM_CLEAR_SCROLLBACK: usize = 1104;
const IDM_RESET_TERM: usize = 1105;

const IDM_ZOOM_IN: usize = 1201;
const IDM_ZOOM_OUT: usize = 1202;
const IDM_ZOOM_RESET: usize = 1203;
const IDM_SETTINGS: usize = 1204;

const IDM_CYCLE_A11Y: usize = 1303;

const IDM_ABOUT: usize = 1401;

const TIMER_A11Y_SYNC: usize = 1;
const TIMER_VISUAL_BELL: usize = 2;
const BASE_TAB_BAR_HEIGHT: i32 = 28;
const IDC_TAB_BAR: isize = 5001;

const WM_APP_FOCUS_VIEWPORT: u32 = 0x8000 + 201;
const WM_APP_OPEN_SETTINGS: u32 = 0x8000 + 202;
const WM_APP_SHOW_ABOUT: u32 = 0x8000 + 203;

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

struct AppState {
    main_hwnd: HWND,
    tab_hwnd: HWND,
    viewport_hwnd: HWND,
    dpi: u32,
    tab_font: HFONT,
    config: AppConfig,
    renderer: GdiRenderer,
    tabs: Vec<TabSession>,
    active_tab: usize,
    next_tab_id: usize,
    uia_state: Arc<UiaSharedState>,
    uia_provider: IRawElementProviderSimple,
    viewport_focused: bool,
    caret_created: bool,
    visual_bell_active: bool,
    suppress_next_char: bool,
    high_surrogate: Option<u16>,
    last_window_title: String,
    last_a11y_flush: Instant,
    a11y_timer_active: bool,
    a11y_text_pending: bool,
    last_nav_input_at: Option<Instant>,
}

impl Drop for AppState {
    fn drop(&mut self) {
        if !self.tab_font.is_invalid() && self.tab_font.0 != std::ptr::null_mut() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.tab_font.0));
            }
            self.tab_font = HFONT::default();
        }
    }
}

const ENTER_NEWLINE_SUPPRESS_MS: u64 = 160;
const NAV_INPUT_WINDOW_MS: u64 = 350;

impl AppState {
    fn has_recent_nav_input(&self) -> bool {
        self.last_nav_input_at
            .map_or(false, |t| t.elapsed() <= Duration::from_millis(NAV_INPUT_WINDOW_MS))
    }
    fn active(&self) -> Option<&TabSession> {
        self.tabs.get(self.active_tab)
    }

    fn active_mut(&mut self) -> Option<&mut TabSession> {
        self.tabs.get_mut(self.active_tab)
    }

    fn viewport_grid_size(&self) -> (u16, u16) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.viewport_hwnd, &mut rc);
        }
        let (fit_cols, fit_rows) = self
            .renderer
            .grid_size_for_client(rc.right - rc.left, rc.bottom - rc.top);
        clamp_grid_size(
            fit_cols,
            fit_rows,
            self.config.limit_screen_size,
            self.config.initial_cols,
            self.config.initial_rows,
        )
    }

    fn tab_bar_height(&self) -> i32 {
        scaled_px(BASE_TAB_BAR_HEIGHT, self.dpi)
    }

    fn arm_a11y_timer(&mut self) {
        if !self.a11y_timer_active {
            unsafe {
                SetTimer(self.main_hwnd, TIMER_A11Y_SYNC, 40, None);
            }
            self.a11y_timer_active = true;
        }
    }

    fn disarm_a11y_timer(&mut self) {
        if self.a11y_timer_active {
            unsafe {
                let _ = KillTimer(self.main_hwnd, TIMER_A11Y_SYNC);
            }
            self.a11y_timer_active = false;
        }
    }

    fn rebuild_tab_font(&mut self) {
        let new_font = create_ui_font(self.dpi);
        let apply_obj = if !new_font.is_invalid() && new_font.0 != std::ptr::null_mut() {
            HGDIOBJ(new_font.0)
        } else {
            unsafe { GetStockObject(DEFAULT_GUI_FONT) }
        };
        unsafe {
            SendMessageW(self.tab_hwnd, WM_SETFONT, WPARAM(apply_obj.0 as usize), LPARAM(1));
        }
        let old = std::mem::replace(&mut self.tab_font, new_font);
        if !old.is_invalid() && old.0 != std::ptr::null_mut() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(old.0));
            }
        }
    }

    fn outer_window_size_for_grid(&self, cols: u16, rows: u16) -> (i32, i32) {
        outer_size_for_cells(
            cols,
            rows,
            self.renderer.cell_w,
            self.renderer.cell_h,
            self.dpi,
        )
    }

    fn resize_and_position_main_window(&self, center: bool) {
        let (w, h) = self.outer_window_size_for_grid(self.config.initial_cols, self.config.initial_rows);
        unsafe {
            if center {
                let (x, y) = centered_window_origin(self.main_hwnd, w, h);
                let _ = SetWindowPos(
                    self.main_hwnd,
                    HWND::default(),
                    x,
                    y,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            } else {
                let _ = SetWindowPos(
                    self.main_hwnd,
                    HWND::default(),
                    0,
                    0,
                    w,
                    h,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    fn spawn_tab(&mut self, command: &str) -> Result<(), String> {
        let (cols, rows) = self.viewport_grid_size();
        let id = self.next_tab_id;
        self.next_tab_id += 1;

        match TabSession::spawn(
            id,
            command,
            cols,
            rows,
            self.config.scrollback_lines,
            self.main_hwnd,
        ) {
            Ok(tab) => {
                let idx = self.tabs.len();
                let title = format!("{}: {}", idx + 1, tab.display_title);
                self.tabs.push(tab);
                self.insert_tab_control_item(idx, &title);
                self.switch_tab(idx);
                Ok(())
            }
            Err(err) => Err(format!("{} '{}':\n{}", i18n::tr().err_launch_shell_fmt, command, err)),
        }
    }

    fn insert_tab_control_item(&self, idx: usize, title: &str) {
        let mut wtitle = to_wide(title);
        let item = TCITEMW {
            mask: TCIF_TEXT,
            pszText: windows::core::PWSTR(wtitle.as_mut_ptr()),
            ..Default::default()
        };
        unsafe {
            SendMessageW(
                self.tab_hwnd,
                TCM_INSERTITEMW,
                WPARAM(idx),
                LPARAM(&item as *const TCITEMW as isize),
            );
        }
    }

    fn refresh_single_tab_title(&mut self, idx: usize, snap: &ViewportSnapshot) {
        let Some(tab) = self.tabs.get_mut(idx) else {
            return;
        };
        let s = i18n::tr();
        let base = tab.title(snap);
        let label = if tab.pty.is_exited() {
            match tab.pty.exit_code() {
                Some(code) => format!("{}: [{} ({})] {}", idx + 1, s.tab_exited_tag, code, base),
                None => format!("{}: [{}] {}", idx + 1, s.tab_exited_tag, base),
            }
        } else {
            format!("{}: {}", idx + 1, base)
        };
        if tab.last_tab_label == label {
            return;
        }
        tab.last_tab_label = label.clone();
        let mut wtitle = to_wide(&label);
        let item = TCITEMW {
            mask: TCIF_TEXT,
            pszText: windows::core::PWSTR(wtitle.as_mut_ptr()),
            ..Default::default()
        };
        unsafe {
            SendMessageW(
                self.tab_hwnd,
                TCM_SETITEMW,
                WPARAM(idx),
                LPARAM(&item as *const TCITEMW as isize),
            );
        }
    }

    fn refresh_tab_titles(&mut self) {
        for i in 0..self.tabs.len() {
            let snap = self.tabs[i].snapshot();
            self.refresh_single_tab_title(i, &snap);
        }
    }

    fn update_window_title(&mut self) {
        let title = if let Some(tab) = self.active() {
            let snap = tab.snapshot();
            format_main_window_title(&tab.title(&snap))
        } else {
            "ClearTerm".to_string()
        };
        if self.last_window_title == title {
            return;
        }
        self.last_window_title = title.clone();
        let w = to_wide(&title);
        unsafe {
            let _ = SetWindowTextW(self.main_hwnd, PCWSTR(w.as_ptr()));
        }
    }

    fn format_uia_tab_name(&self, idx: usize, title: &str) -> String {
        let s = i18n::tr();
        format!("{} {} - {}", s.tab_name_prefix, idx + 1, title)
    }

    fn switch_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let switched_different_tab = self.tabs.len() > 1 && self.active_tab != idx;
        self.uia_state.clear_enter_newline_suppression();
        self.active_tab = idx;
        unsafe {
            SendMessageW(self.tab_hwnd, TCM_SETCURSEL, WPARAM(idx), LPARAM(0));
            // Defer SetFocus via PostMessageW to avoid synchronous WM_SETFOCUS RefCell re-entrancy
            let _ = PostMessageW(self.main_hwnd, WM_APP_FOCUS_VIEWPORT, WPARAM(0), LPARAM(0));
        }
        let (cols, rows) = self.viewport_grid_size();
        let switch_info = if let Some(tab) = self.tabs.get_mut(idx) {
            tab.pty.resize(cols, rows);
            let snap = tab.snapshot();
            tab.last_announced_snapshot = Arc::clone(&snap);
            let title = tab.title(&snap);
            let sel = tab.selection;
            Some((snap, title, sel))
        } else {
            None
        };
        if let Some((snap, title, sel)) = switch_info {
            let tab_name = self.format_uia_tab_name(idx, &title);
            self.uia_state.update_snapshot(Arc::clone(&snap), sel);
            let name_changed = self.uia_state.set_name(&tab_name);
            self.sync_caret(&snap);
            if switched_different_tab {
                if let Some((old_name, new_name)) = name_changed {
                    raise_name_changed(&self.uia_provider, &old_name, &new_name);
                }
            }
            if self.config.accessibility_mode == AccessibilityMode::StandardUia {
                raise_text_changed(&self.uia_provider);
            }
            raise_selection_changed(&self.uia_provider);
        }
        self.update_window_title();
        self.invalidate_viewport();
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let mut removed = self.tabs.remove(idx);
        removed.pty.shutdown();
        unsafe {
            SendMessageW(self.tab_hwnd, TCM_DELETEITEM, WPARAM(idx), LPARAM(0));
        }
        if self.tabs.is_empty() {
            unsafe {
                let _ = PostMessageW(self.main_hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            return;
        }
        let next = idx.min(self.tabs.len() - 1);
        self.refresh_tab_titles();
        self.switch_tab(next);
    }

    fn handle_pty_exit(&mut self, tab_id: usize) {
        let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id) else {
            return;
        };
        let exit_code = self.tabs[pos].pty.exit_code();
        if self.config.close_on_exit.should_close(exit_code) {
            self.close_tab(pos);
            return;
        }

        // Keep tab open per CloseOnExit setting: append clear accessible status line
        let s = i18n::tr();
        let code_str = exit_code
            .map(|c| c.to_string())
            .unwrap_or_else(|| s.unknown_exit_code.to_string());
        let banner = s.fmt_exit_banner(&code_str);
        self.tabs[pos].pty.append_local_message(&banner);
        self.refresh_tab_titles();

        if pos == self.active_tab {
            self.uia_state.clear_enter_newline_suppression();
            let snap = self.tabs[pos].snapshot();
            let title = self.tabs[pos].title(&snap);
            let sel = self.tabs[pos].selection;
            self.tabs[pos].last_announced_snapshot = Arc::clone(&snap);
            let tab_name = self.format_uia_tab_name(pos, &title);
            self.uia_state.update_snapshot(Arc::clone(&snap), sel);
            let _ = self.uia_state.set_name(&tab_name);
            self.sync_caret(&snap);
            self.update_window_title();
            self.invalidate_viewport();
            if self.config.accessibility_mode == AccessibilityMode::StandardUia {
                raise_text_changed(&self.uia_provider);
            }
            raise_selection_changed(&self.uia_provider);
        }
    }

    fn restart_tab(&mut self, idx: usize) -> Result<(), String> {
        let Some(old) = self.tabs.get(idx) else {
            return Ok(());
        };
        let command = old.command_line.clone();
        let (cols, rows) = self.viewport_grid_size();
        let new_id = self.next_tab_id;
        self.next_tab_id += 1;

        match TabSession::spawn(
            new_id,
            &command,
            cols,
            rows,
            self.config.scrollback_lines,
            self.main_hwnd,
        ) {
            Ok(new_tab) => {
                let mut prev = std::mem::replace(&mut self.tabs[idx], new_tab);
                prev.pty.shutdown();
                self.refresh_tab_titles();
                self.switch_tab(idx);
                Ok(())
            }
            Err(err) => Err(format!("{} '{}':\n{}", i18n::tr().err_restart_shell_fmt, command, err)),
        }
    }

    fn layout_children(&mut self) {
        let tab_h = self.tab_bar_height();
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.main_hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1);
            let h = (rc.bottom - rc.top).max(1);
            let _ = MoveWindow(self.tab_hwnd, 0, 0, w, tab_h, true);
            let vp_h = (h - tab_h).max(1);
            let _ = MoveWindow(self.viewport_hwnd, 0, tab_h, w, vp_h, true);
        }
        let (cols, rows) = self.viewport_grid_size();
        for tab in &self.tabs {
            tab.pty.resize(cols, rows);
        }
        if let Some(tab) = self.active() {
            let snap = tab.snapshot();
            self.uia_state.update_snapshot(Arc::clone(&snap), tab.selection);
            self.sync_caret(&snap);
        }
        self.invalidate_viewport();
    }

    fn invalidate_viewport(&self) {
        unsafe {
            let _ = InvalidateRect(self.viewport_hwnd, None, false);
        }
    }

    /// Synchronize native Win32 Caret and IME composition coordinates with the authoritative grid cursor.
    fn sync_caret(&mut self, snap: &crate::terminal::ViewportSnapshot) {
        if !self.viewport_focused {
            return;
        }
        unsafe {
            if !self.caret_created {
                let _ = CreateCaret(self.viewport_hwnd, None, 2, self.renderer.cell_h);
                self.caret_created = true;
            }
            if snap.cursor_in_viewport && snap.cursor.visible && snap.cursor.row < snap.rows {
                let x = (snap.cursor.col as i32) * self.renderer.cell_w;
                let y = (snap.cursor.row as i32) * self.renderer.cell_h;
                let _ = SetCaretPos(x, y);
                let _ = ShowCaret(self.viewport_hwnd);
                self.update_ime_position(x, y);
            } else {
                let _ = HideCaret(self.viewport_hwnd);
            }
        }
    }

    fn update_ime_position(&self, x: i32, y: i32) {
        unsafe {
            let himc = ImmGetContext(self.viewport_hwnd);
            if !himc.is_invalid() && himc.0 != std::ptr::null_mut() {
                let cf = COMPOSITIONFORM {
                    dwStyle: CFS_POINT,
                    ptCurrentPos: POINT { x, y },
                    rcArea: RECT::default(),
                };
                let _ = ImmSetCompositionWindow(himc, &cf);
                let _ = ImmReleaseContext(self.viewport_hwnd, himc);
            }
        }
    }

    /// Update snapshot, Win32 caret, tab bar, and main window / taskbar / Task Manager title on PTY data arrival.
    /// Returns `(provider, cursor_moved)` so UIA events are raised cleanly outside APP borrow.
    /// Note: Never fires UIA_NamePropertyId change events during PTY I/O — updates window/tab/UIA name
    /// silently so screen readers never make unsolicited title announcements while typing or reading.
    fn handle_pty_update(&mut self, tab_id: usize) -> Option<(IRawElementProviderSimple, bool)> {
        let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id) else {
            return None;
        };
        self.tabs[pos].pty.clear_notify_flag();
        let snap = self.tabs[pos].snapshot();

        // Keep the updated tab's title synced without scanning all other tabs
        self.refresh_single_tab_title(pos, &snap);

        if pos != self.active_tab {
            return None;
        }

        // Arm the on-demand 40ms accessibility sync timer only while active tab has PTY output
        self.arm_a11y_timer();

        // Bell handling
        if snap.bell_count != self.tabs[pos].last_bell_count {
            self.tabs[pos].last_bell_count = snap.bell_count;
            self.trigger_bell();
        }

        let tab_title = self.tabs[pos].title(&snap);
        let tab_name = self.format_uia_tab_name(pos, &tab_title);
        let _ = self.uia_state.set_name(&tab_name);
        self.update_window_title();
        self.invalidate_viewport();

        let prev_snap = self.uia_state.snapshot();
        let cursor_moved = prev_snap.cursor.row != snap.cursor.row
            || prev_snap.cursor.col != snap.cursor.col
            || prev_snap.caret_utf16 != snap.caret_utf16;

        self.uia_state
            .update_snapshot(Arc::clone(&snap), self.tabs[pos].selection);
        self.sync_caret(&snap);
        Some((
            self.uia_provider.clone(),
            cursor_moved && self.has_recent_nav_input(),
        ))
    }

    fn trigger_bell(&mut self) {
        match self.config.bell_mode {
            BellMode::Audible => unsafe {
                let _ = MessageBeep(windows::Win32::UI::WindowsAndMessaging::MB_OK);
            },
            BellMode::Visual => self.flash_visual_bell(),
            BellMode::Both => {
                unsafe {
                    let _ = MessageBeep(windows::Win32::UI::WindowsAndMessaging::MB_OK);
                }
                self.flash_visual_bell();
            }
            BellMode::None => {}
        }
    }

    fn flash_visual_bell(&mut self) {
        self.visual_bell_active = true;
        self.invalidate_viewport();
        unsafe {
            SetTimer(self.main_hwnd, TIMER_VISUAL_BELL, 120, None);
        }
    }

    /// On-demand 40ms accessibility sync tick (auto-disarms when idle -> 0 idle CPU wakeups/sec):
    /// Coalesces standard UIA TextChanged / TextSelectionChanged events and protects screen readers
    /// against massive output floods. Never force-pushes unsolicited speech notifications.
    fn collect_a11y_events(&mut self) -> Option<(IRawElementProviderSimple, bool, bool)> {
        let recent_nav = self.has_recent_nav_input();
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            self.disarm_a11y_timer();
            return None;
        };
        let snap = tab.snapshot();
        let prev = Arc::clone(&tab.last_announced_snapshot);
        let bytes = tab.pty.bytes_received();

        let delta = compute_change_summary(&prev, &snap);
        let is_burst = tab.burst.observe(bytes, delta.scrolled_lines);
        let burst_settled = tab.burst.take_burst_settled();
        let burst_active = tab.burst.is_active();

        if delta.text_changed || delta.cursor_moved {
            self.uia_state
                .update_snapshot(Arc::clone(&snap), tab.selection);
            tab.last_announced_snapshot = Arc::clone(&snap);
        }
        if delta.text_changed || burst_settled {
            self.a11y_text_pending = true;
        }

        let mut fire_text_changed = false;
        let mut fire_sel_changed = false;

        match self.config.accessibility_mode {
            AccessibilityMode::StandardUia => {
                if burst_settled {
                    fire_text_changed = true;
                    self.a11y_text_pending = false;
                    self.last_a11y_flush = Instant::now();
                } else if !is_burst {
                    if self.a11y_text_pending
                        && Instant::now().duration_since(self.last_a11y_flush)
                            >= Duration::from_millis(60)
                    {
                        fire_text_changed = true;
                        self.a11y_text_pending = false;
                        self.last_a11y_flush = Instant::now();
                    }
                    if delta.cursor_moved && recent_nav {
                        fire_sel_changed = true;
                    }
                }
            }
            AccessibilityMode::ReviewOnly => {
                self.a11y_text_pending = false;
                // Only caret/selection movement events for keyboard navigation; no automatic TextChanged events
                if !is_burst && delta.cursor_moved && recent_nav {
                    fire_sel_changed = true;
                }
            }
        }

        // Disarm timer once burst has settled and no pending UIA text change remains
        if !self.a11y_text_pending
            && !burst_active
            && !delta.text_changed
            && !delta.cursor_moved
            && !burst_settled
        {
            self.disarm_a11y_timer();
        }

        if fire_text_changed || fire_sel_changed {
            Some((self.uia_provider.clone(), fire_text_changed, fire_sel_changed))
        } else {
            None
        }
    }

    fn copy_selection(&self) {
        let Some(tab) = self.active() else {
            return;
        };
        let Some(sel) = tab.selection else {
            return;
        };
        let snap = tab.snapshot();
        let (a, b) = sel.ordered();
        let text = snap.extract_cell_selection(a, b);
        if !text.is_empty() {
            set_clipboard_text(self.main_hwnd, &text);
        }
    }

    fn paste_clipboard(&mut self) {
        let Some(text) = get_clipboard_text(self.main_hwnd) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        if let Some(tab) = self.active_mut() {
            tab.burst.on_user_input();
            let snap = tab.snapshot();
            let encoded = encode_paste(&text, snap.modes.bracketed_paste);
            tab.pty.write_input(&encoded);
        }
    }

    fn apply_font_change(&mut self) {
        self.dpi = unsafe { GetDpiForWindow(self.main_hwnd) }.max(96);
        self.renderer.set_font(
            self.viewport_hwnd,
            &self.config.font_family,
            self.config.font_size,
            self.dpi,
        );
        self.rebuild_tab_font();
        self.uia_state
            .update_metrics(self.renderer.cell_w, self.renderer.cell_h);
        if self.caret_created {
            unsafe {
                let _ = DestroyCaret();
            }
            self.caret_created = false;
        }
        if self.config.limit_screen_size {
            self.resize_and_position_main_window(self.config.center_on_screen);
        }
        self.layout_children();
    }

    fn apply_saved_settings(&mut self, new_cfg: AppConfig) {
        let font_changed = new_cfg.font_family != self.config.font_family
            || new_cfg.font_size != self.config.font_size;
        let scrollback_changed = new_cfg.scrollback_lines != self.config.scrollback_lines;
        let geom_changed = new_cfg.limit_screen_size != self.config.limit_screen_size
            || new_cfg.initial_cols != self.config.initial_cols
            || new_cfg.initial_rows != self.config.initial_rows
            || new_cfg.center_on_screen != self.config.center_on_screen;
        let old_lang = i18n::active_language();
        let new_lang = new_cfg.language.resolve();
        self.config = new_cfg;
        let _ = self.config.save();
        if scrollback_changed {
            let max_sb = self.config.scrollback_lines;
            for tab in &self.tabs {
                tab.pty.set_max_scrollback(max_sb);
            }
        }
        if new_lang != old_lang {
            i18n::set_active_language(new_lang);
            unsafe {
                let old_menu = GetMenu(self.main_hwnd);
                let new_menu = build_main_menu();
                let _ = SetMenu(self.main_hwnd, new_menu);
                let _ = DrawMenuBar(self.main_hwnd);
                if !old_menu.is_invalid() && old_menu.0 != std::ptr::null_mut() {
                    let _ = DestroyMenu(old_menu);
                }
            }
            self.refresh_tab_titles();
            self.update_window_title();
        }
        self.renderer.set_theme(self.config.theme);
        if font_changed {
            self.apply_font_change();
        } else if geom_changed {
            self.resize_and_position_main_window(self.config.center_on_screen);
            self.layout_children();
        } else {
            self.invalidate_viewport();
        }
    }

    fn handle_command(&mut self, cmd: usize) -> Option<String> {
        match cmd {
            IDM_NEW_TAB => {
                let sh = self.config.default_shell.clone();
                if let Err(e) = self.spawn_tab(&sh) {
                    return Some(e);
                }
            }
            IDM_NEW_POWERSHELL => {
                if let Err(e) = self.spawn_tab("powershell.exe") {
                    return Some(e);
                }
            }
            IDM_NEW_CMD => {
                if let Err(e) = self.spawn_tab("cmd.exe") {
                    return Some(e);
                }
            }
            IDM_NEW_WSL => {
                if let Err(e) = self.spawn_tab("wsl.exe") {
                    return Some(e);
                }
            }
            IDM_CLOSE_TAB => {
                let idx = self.active_tab;
                self.close_tab(idx);
            }
            IDM_EXIT => unsafe {
                let _ = PostMessageW(self.main_hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            IDM_COPY => self.copy_selection(),
            IDM_PASTE => self.paste_clipboard(),
            IDM_SELECT_ALL => {
                if let Some(tab) = self.active_mut() {
                    let snap = tab.snapshot();
                    if snap.rows > 0 && snap.cols > 0 {
                        tab.selection = Some(CellSelection {
                            anchor: (0, 0),
                            end: (snap.rows - 1, snap.cols - 1),
                        });
                        let text = snap.extract_cell_selection((0, 0), (snap.rows - 1, snap.cols - 1));
                        set_clipboard_text(self.main_hwnd, &text);
                    }
                }
                self.invalidate_viewport();
                raise_selection_changed(&self.uia_provider);
            }
            IDM_CLEAR_SCROLLBACK => {
                if let Some(tab) = self.active() {
                    tab.pty.clear_scrollback();
                }
                self.invalidate_viewport();
            }
            IDM_RESET_TERM => {
                if let Some(tab) = self.active_mut() {
                    tab.pty.reset_terminal();
                    tab.selection = None;
                }
                self.invalidate_viewport();
            }
            IDM_ZOOM_IN => {
                self.config.font_size = (self.config.font_size + 1).min(48);
                let _ = self.config.save();
                self.apply_font_change();
            }
            IDM_ZOOM_OUT => {
                self.config.font_size = (self.config.font_size - 1).max(7);
                let _ = self.config.save();
                self.apply_font_change();
            }
            IDM_ZOOM_RESET => {
                self.config.font_size = 11;
                let _ = self.config.save();
                self.apply_font_change();
            }
            IDM_SETTINGS => unsafe {
                let _ = PostMessageW(self.main_hwnd, WM_APP_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
            },
            IDM_CYCLE_A11Y => {
                self.config.accessibility_mode = self.config.accessibility_mode.next();
                let _ = self.config.save();
            }
            IDM_ABOUT => unsafe {
                let _ = PostMessageW(self.main_hwnd, WM_APP_SHOW_ABOUT, WPARAM(0), LPARAM(0));
            },
            _ => {}
        }
        None
    }
}

pub fn run(initial_command: Option<String>) -> windows::core::Result<()> {
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_TAB_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);

        let hinst: HINSTANCE = GetModuleHandleW(PCWSTR::null())?.into();
        let app_icon_big = LoadImageW(
            hinst,
            PCWSTR(1usize as *const u16),
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE | LR_SHARED,
        )
        .map(|h| HICON(h.0))
        .unwrap_or_default();
        let app_icon_small = LoadImageW(
            hinst,
            PCWSTR(1usize as *const u16),
            IMAGE_ICON,
            16,
            16,
            LR_SHARED,
        )
        .map(|h| HICON(h.0))
        .unwrap_or(app_icon_big);

        let wc_main = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(main_wnd_proc),
            hInstance: hinst,
            hIcon: app_icon_big,
            hIconSm: app_icon_small,
            hCursor: LoadCursorW(None, IDC_IBEAM).unwrap_or_default(),
            lpszClassName: w!("ClearTermMainWindow"),
            ..Default::default()
        };
        RegisterClassExW(&wc_main);

        let wc_vp = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(viewport_wnd_proc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_IBEAM).unwrap_or_default(),
            lpszClassName: w!("ClearTermViewport"),
            ..Default::default()
        };
        RegisterClassExW(&wc_vp);

        let config = AppConfig::load();
        i18n::set_active_language(config.language.resolve());
        let menu = build_main_menu();

        // Estimate initial window size cleanly (refined immediately after DPI & font metrics)
        let mut init_rc = RECT {
            left: 0,
            top: 0,
            right: (config.initial_cols as i32) * 9,
            bottom: (config.initial_rows as i32) * 18 + BASE_TAB_BAR_HEIGHT,
        };
        let _ = AdjustWindowRectEx(&mut init_rc, WS_OVERLAPPEDWINDOW, true, Default::default());

        let main_hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            w!("ClearTermMainWindow"),
            w!("ClearTerm"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            init_rc.right - init_rc.left,
            init_rc.bottom - init_rc.top,
            HWND::default(),
            menu,
            hinst,
            None,
        )?;
        let _ = SetMenu(main_hwnd, menu);

        let dpi = GetDpiForWindow(main_hwnd).max(96);
        let init_tab_h = scaled_px(BASE_TAB_BAR_HEIGHT, dpi);

        let tab_hwnd = CreateWindowExW(
            Default::default(),
            WC_TABCONTROLW,
            PCWSTR::null(),
            WS_CHILD
                | WS_VISIBLE
                | WS_CLIPSIBLINGS
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(TCS_TABS | TCS_FOCUSNEVER),
            0,
            0,
            100,
            init_tab_h,
            main_hwnd,
            HMENU(IDC_TAB_BAR as *mut _),
            hinst,
            None,
        )?;
        let tab_font = create_ui_font(dpi);
        let tab_font_obj = if !tab_font.is_invalid() && tab_font.0 != std::ptr::null_mut() {
            HGDIOBJ(tab_font.0)
        } else {
            GetStockObject(DEFAULT_GUI_FONT)
        };
        SendMessageW(tab_hwnd, WM_SETFONT, WPARAM(tab_font_obj.0 as usize), LPARAM(1));

        let vp_title = to_wide(i18n::tr().terminal_default_name);
        let viewport_hwnd = CreateWindowExW(
            Default::default(),
            w!("ClearTermViewport"),
            PCWSTR(vp_title.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS,
            0,
            init_tab_h,
            100,
            100,
            main_hwnd,
            HMENU::default(),
            hinst,
            None,
        )?;

        let renderer = GdiRenderer::new(
            viewport_hwnd,
            &config.font_family,
            config.font_size,
            dpi,
            config.theme,
        );
        let uia_state = UiaSharedState::new(viewport_hwnd, renderer.cell_w, renderer.cell_h);
        let uia_provider: IRawElementProviderSimple =
            TerminalUiaProvider::new(Arc::clone(&uia_state)).into();

        // Recalculate exact outer window dimensions from real DPI + font metrics & center if enabled
        let (win_w, win_h) = outer_size_for_cells(
            config.initial_cols,
            config.initial_rows,
            renderer.cell_w,
            renderer.cell_h,
            dpi,
        );
        if config.center_on_screen {
            let (win_x, win_y) = centered_window_origin(main_hwnd, win_w, win_h);
            let _ = MoveWindow(main_hwnd, win_x, win_y, win_w, win_h, false);
        } else {
            let _ = SetWindowPos(
                main_hwnd,
                HWND::default(),
                0,
                0,
                win_w,
                win_h,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }

        let start_cmd = initial_command.unwrap_or_else(|| config.default_shell.clone());

        APP.with(|cell| {
            *cell.borrow_mut() = Some(AppState {
                main_hwnd,
                tab_hwnd,
                viewport_hwnd,
                dpi,
                tab_font,
                config,
                renderer,
                tabs: Vec::new(),
                active_tab: 0,
                next_tab_id: 1,
                uia_state,
                uia_provider,
                viewport_focused: false,
                caret_created: false,
                visual_bell_active: false,
                suppress_next_char: false,
                high_surrogate: None,
                last_window_title: "ClearTerm".to_string(),
                last_a11y_flush: Instant::now(),
                a11y_timer_active: false,
                a11y_text_pending: false,
                last_nav_input_at: None,
            });
        });

        let spawn_err = APP.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(app) = guard.as_mut() {
                    app.layout_children();
                    return app.spawn_tab(&start_cmd).err();
                }
            }
            None
        });
        if let Some(err_text) = spawn_err {
            let msg = to_wide(&err_text);
            let title = to_wide(i18n::tr().err_title);
            MessageBoxW(
                main_hwnd,
                PCWSTR(msg.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OK | MB_ICONINFORMATION,
            );
        }

        let _ = ShowWindow(main_hwnd, SW_SHOW);
        let _ = SetFocus(viewport_hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Clean shutdown
        APP.with(|cell| {
            if let Some(mut app) = cell.borrow_mut().take() {
                for tab in &mut app.tabs {
                    tab.pty.shutdown();
                }
            }
        });
    }
    Ok(())
}

unsafe fn append_menu_str(menu: HMENU, flags: windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS, id: usize, text: &str) {
    let w = to_wide(text);
    let _ = AppendMenuW(menu, flags, id, PCWSTR(w.as_ptr()));
}

unsafe fn build_main_menu() -> HMENU {
    let s = i18n::tr();
    let menu = CreateMenu().unwrap_or_default();

    let file = CreatePopupMenu().unwrap_or_default();
    append_menu_str(file, MF_STRING, IDM_NEW_TAB, s.menu_new_tab);
    append_menu_str(file, MF_STRING, IDM_NEW_POWERSHELL, s.menu_new_powershell);
    append_menu_str(file, MF_STRING, IDM_NEW_CMD, s.menu_new_cmd);
    append_menu_str(file, MF_STRING, IDM_NEW_WSL, s.menu_new_wsl);
    let _ = AppendMenuW(file, MF_SEPARATOR, 0, PCWSTR::null());
    append_menu_str(file, MF_STRING, IDM_CLOSE_TAB, s.menu_close_tab);
    let _ = AppendMenuW(file, MF_SEPARATOR, 0, PCWSTR::null());
    append_menu_str(file, MF_STRING, IDM_EXIT, s.menu_exit);
    append_menu_str(menu, MF_POPUP, file.0 as usize, s.menu_file);

    let edit = CreatePopupMenu().unwrap_or_default();
    append_menu_str(edit, MF_STRING, IDM_COPY, s.menu_copy);
    append_menu_str(edit, MF_STRING, IDM_PASTE, s.menu_paste);
    append_menu_str(edit, MF_STRING, IDM_SELECT_ALL, s.menu_select_all);
    let _ = AppendMenuW(edit, MF_SEPARATOR, 0, PCWSTR::null());
    append_menu_str(edit, MF_STRING, IDM_CLEAR_SCROLLBACK, s.menu_clear_scrollback);
    append_menu_str(edit, MF_STRING, IDM_RESET_TERM, s.menu_reset_terminal);
    append_menu_str(menu, MF_POPUP, edit.0 as usize, s.menu_edit);

    let view = CreatePopupMenu().unwrap_or_default();
    append_menu_str(view, MF_STRING, IDM_ZOOM_IN, s.menu_zoom_in);
    append_menu_str(view, MF_STRING, IDM_ZOOM_OUT, s.menu_zoom_out);
    append_menu_str(view, MF_STRING, IDM_ZOOM_RESET, s.menu_zoom_reset);
    let _ = AppendMenuW(view, MF_SEPARATOR, 0, PCWSTR::null());
    append_menu_str(view, MF_STRING, IDM_SETTINGS, s.menu_settings);
    append_menu_str(menu, MF_POPUP, view.0 as usize, s.menu_view);

    let a11y = CreatePopupMenu().unwrap_or_default();
    append_menu_str(a11y, MF_STRING, IDM_CYCLE_A11Y, s.menu_cycle_a11y);
    append_menu_str(menu, MF_POPUP, a11y.0 as usize, s.menu_a11y);

    let help = CreatePopupMenu().unwrap_or_default();
    append_menu_str(help, MF_STRING, IDM_ABOUT, s.menu_about);
    append_menu_str(menu, MF_POPUP, help.0 as usize, s.menu_help);

    menu
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_GETMINMAXINFO => {
            if lparam.0 != 0 {
                let cap = APP.with(|cell| {
                    cell.try_borrow().ok().and_then(|g| {
                        g.as_ref().and_then(|app| {
                            if app.config.limit_screen_size {
                                Some(app.outer_window_size_for_grid(
                                    app.config.initial_cols,
                                    app.config.initial_rows,
                                ))
                            } else {
                                None
                            }
                        })
                    })
                });
                if let Some((max_w, max_h)) = cap {
                    let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
                    mmi.ptMaxTrackSize.x = max_w;
                    mmi.ptMaxTrackSize.y = max_h;
                    mmi.ptMaxSize.x = max_w;
                    mmi.ptMaxSize.y = max_h;
                    return LRESULT(0);
                }
            }
        }
        WM_SIZE => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.layout_children();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_ACTIVATE => {
            // Whenever the main window is activated (Alt+Tab back, taskbar click, closing dialog),
            // immediately transfer focus to the terminal viewport so screen readers re-bind to ITextProvider2.
            let state = (wparam.0 & 0xFFFF) as u32;
            if state != WA_INACTIVE {
                let vp = APP.with(|cell| {
                    cell.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|app| app.viewport_hwnd))
                });
                if let Some(vp_hwnd) = vp {
                    let _ = SetFocus(vp_hwnd);
                }
            }
            return LRESULT(0);
        }
        WM_SETFOCUS => {
            let vp = APP.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|app| app.viewport_hwnd))
            });
            if let Some(vp_hwnd) = vp {
                let _ = SetFocus(vp_hwnd);
            }
            return LRESULT(0);
        }
        WM_APP_FOCUS_VIEWPORT => {
            let vp = APP.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|app| app.viewport_hwnd))
            });
            if let Some(vp_hwnd) = vp {
                let _ = SetFocus(vp_hwnd);
            }
            return LRESULT(0);
        }
        WM_APP_OPEN_SETTINGS => {
            let dlg_args = APP.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|app| (app.main_hwnd, app.config.clone())))
            });
            if let Some((parent, cfg)) = dlg_args {
                if let Some(new_cfg) = show_settings_dialog(parent, &cfg) {
                    APP.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(app) = guard.as_mut() {
                                app.apply_saved_settings(new_cfg);
                            }
                        }
                    });
                }
            }
            return LRESULT(0);
        }
        WM_APP_SHOW_ABOUT => {
            let s = i18n::tr();
            let body = to_wide(s.about_body);
            let title = to_wide(s.about_title);
            MessageBoxW(
                hwnd,
                PCWSTR(body.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OK | MB_ICONINFORMATION,
            );
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam.0 & 0xFFFF) as u32).max(96);
            let suggested = if lparam.0 != 0 {
                Some(*(lparam.0 as *const RECT))
            } else {
                None
            };
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.dpi = new_dpi;
                        app.apply_font_change();
                        if !app.config.limit_screen_size {
                            if let Some(rc) = suggested {
                                let _ = SetWindowPos(
                                    app.main_hwnd,
                                    HWND::default(),
                                    rc.left,
                                    rc.top,
                                    rc.right - rc.left,
                                    rc.bottom - rc.top,
                                    SWP_NOZORDER | SWP_NOACTIVATE,
                                );
                            }
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            let err_opt = APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        return app.handle_command(cmd);
                    }
                }
                None
            });
            if let Some(err_text) = err_opt {
                let msg = to_wide(&err_text);
                let title = to_wide(i18n::tr().err_title);
                MessageBoxW(
                    hwnd,
                    PCWSTR(msg.as_ptr()),
                    PCWSTR(title.as_ptr()),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            return LRESULT(0);
        }
        WM_NOTIFY => {
            let nmhdr = &*(lparam.0 as *const NMHDR);
            if nmhdr.code == TCN_SELCHANGE {
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let sel = SendMessageW(app.tab_hwnd, TCM_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                            if sel >= 0 {
                                app.switch_tab(sel as usize);
                            }
                        }
                    }
                });
            }
            return LRESULT(0);
        }
        WM_APP_PTY_UPDATE => {
            let tab_id = wparam.0;
            let upd = APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        return app.handle_pty_update(tab_id);
                    }
                }
                None
            });
            if let Some((provider, cursor_moved)) = upd {
                if cursor_moved {
                    raise_selection_changed(&provider);
                }
            }
            return LRESULT(0);
        }
        WM_APP_PTY_EXIT => {
            let tab_id = wparam.0;
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.handle_pty_exit(tab_id);
                    }
                }
            });
            return LRESULT(0);
        }
        WM_TIMER => {
            if wparam.0 == TIMER_A11Y_SYNC {
                let events = APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            return app.collect_a11y_events();
                        }
                    }
                    None
                });
                if let Some((provider, text_changed, sel_changed)) = events {
                    if text_changed {
                        raise_text_changed(&provider);
                    }
                    if sel_changed {
                        raise_selection_changed(&provider);
                    }
                }
            } else if wparam.0 == TIMER_VISUAL_BELL {
                let _ = KillTimer(hwnd, TIMER_VISUAL_BELL);
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.visual_bell_active = false;
                            app.invalidate_viewport();
                        }
                    }
                });
            }
            return LRESULT(0);
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_A11Y_SYNC);
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn viewport_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => {
            // Never erase background before paint: guarantees zero flicker with ETO_OPAQUE ExtTextOutW
            return LRESULT(1);
        }
        WM_GETOBJECT => {
            if lparam.0 as i32 == UiaRootObjectId {
                let provider_opt = APP.with(|cell| {
                    cell.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|app| app.uia_provider.clone()))
                });
                if let Some(provider) = provider_opt {
                    return UiaReturnRawElementProvider(hwnd, wparam, lparam, &provider);
                }
            }
        }
        WM_SETFOCUS => {
            let provider_opt = APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.uia_state.clear_enter_newline_suppression();
                        app.viewport_focused = true;
                        app.uia_state.set_focus(true);
                        if let Some(tab) = app.active() {
                            let snap = tab.snapshot();
                            if snap.modes.focus_events {
                                tab.pty.write_input(b"\x1b[I");
                            }
                            app.uia_state
                                .update_snapshot(Arc::clone(&snap), tab.selection);
                            app.sync_caret(&snap);
                        }
                        app.invalidate_viewport();
                        return Some(app.uia_provider.clone());
                    }
                }
                None
            });
            // Raise UIA AutomationFocusChanged + TextSelectionChanged OUTSIDE APP borrow so NVDA/JAWS
            // reliably re-binds keyboard navigation, mouse review, and NVDA+L after every focus regain!
            if let Some(provider) = provider_opt {
                raise_focus_changed(&provider);
                raise_selection_changed(&provider);
            }
            return LRESULT(0);
        }
        WM_KILLFOCUS => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.viewport_focused = false;
                        app.uia_state.set_focus(false);
                        if app.caret_created {
                            let _ = DestroyCaret();
                            app.caret_created = false;
                        }
                        if let Some(tab) = app.active() {
                            let snap = tab.snapshot();
                            if snap.modes.focus_events {
                                tab.pty.write_input(b"\x1b[O");
                            }
                        }
                        app.invalidate_viewport();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_DESTROY => {
            let provider_opt = APP.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|app| app.uia_provider.clone()))
            });
            if let Some(provider) = provider_opt {
                disconnect_provider(&provider);
            }
            return LRESULT(0);
        }
        WM_IME_STARTCOMPOSITION | WM_IME_COMPOSITION => {
            APP.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(app) = guard.as_ref() {
                        if let Some(tab) = app.active() {
                            let snap = tab.snapshot();
                            let x = (snap.cursor.col as i32) * app.renderer.cell_w;
                            let y = (snap.cursor.row as i32) * app.renderer.cell_h;
                            app.update_ime_position(x, y);
                        }
                    }
                }
            });
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut client = RECT::default();
            let _ = GetClientRect(hwnd, &mut client);
            APP.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(app) = guard.as_ref() {
                        if let Some(tab) = app.active() {
                            let snap = tab.snapshot();
                            app.renderer.paint(
                                hdc,
                                client,
                                ps.rcPaint,
                                &snap,
                                tab.selection,
                                app.viewport_focused,
                                app.visual_bell_active,
                            );
                        }
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = (wparam.0 & 0xFFFF) as u16;
            let mods = Modifiers::current();

            // App-level keyboard shortcuts
            let mut handled = false;
            let mut cmd_err: Option<(HWND, String)> = None;
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                    // Reset char suppression at the start of every keydown
                    app.suppress_next_char = false;

                    // Tab switching: Ctrl+Tab / Ctrl+Shift+Tab
                    if mods.ctrl && !mods.alt && vk == VK_TAB.0 {
                        if !app.tabs.is_empty() {
                            let n = app.tabs.len();
                            let next = if mods.shift {
                                (app.active_tab + n - 1) % n
                            } else {
                                (app.active_tab + 1) % n
                            };
                            app.switch_tab(next);
                        }
                        handled = true;
                        return;
                    }
                    // Alt+1..9 -> direct tab jump
                    if mods.alt && !mods.ctrl && !mods.shift && (b'1' as u16..=b'9' as u16).contains(&vk) {
                        let idx = (vk - b'1' as u16) as usize;
                        if idx < app.tabs.len() {
                            app.switch_tab(idx);
                            handled = true;
                            return;
                        }
                    }
                    // Ctrl+Shift shortcuts
                    if mods.ctrl && mods.shift && !mods.alt {
                        let cmd = match vk {
                            x if x == b'T' as u16 => Some(IDM_NEW_TAB),
                            x if x == b'W' as u16 => Some(IDM_CLOSE_TAB),
                            x if x == b'C' as u16 => Some(IDM_COPY),
                            x if x == b'V' as u16 => Some(IDM_PASTE),
                            x if x == b'A' as u16 => Some(IDM_CYCLE_A11Y),
                            _ => None,
                        };
                        if let Some(c) = cmd {
                            if let Some(err) = app.handle_command(c) {
                                cmd_err = Some((app.main_hwnd, err));
                            }
                            handled = true;
                            return;
                        }
                    }
                    // Ctrl+Insert Copy / Shift+Insert Paste
                    if mods.ctrl && !mods.shift && !mods.alt && vk == VK_INSERT.0 {
                        let _ = app.handle_command(IDM_COPY);
                        handled = true;
                        return;
                    }
                    if mods.shift && !mods.ctrl && !mods.alt && vk == VK_INSERT.0 {
                        let _ = app.handle_command(IDM_PASTE);
                        handled = true;
                        return;
                    }
                    // Zoom & Settings (keep Ctrl+Shift+- free for Ctrl+_ terminal undo!)
                    if mods.ctrl && !mods.alt && !mods.shift {
                        if vk == VK_OEM_PLUS.0 || vk == VK_ADD.0 {
                            let _ = app.handle_command(IDM_ZOOM_IN);
                            handled = true;
                            return;
                        }
                        if vk == VK_OEM_MINUS.0 || vk == VK_SUBTRACT.0 {
                            let _ = app.handle_command(IDM_ZOOM_OUT);
                            handled = true;
                            return;
                        }
                        if vk == b'0' as u16 {
                            let _ = app.handle_command(IDM_ZOOM_RESET);
                            handled = true;
                            return;
                        }
                        if vk == VK_OEM_COMMA.0 {
                            let _ = app.handle_command(IDM_SETTINGS);
                            handled = true;
                            return;
                        }
                    }
                    // Shift+PageUp / Shift+PageDown / Shift+Home / Shift+End scrollback
                    if mods.shift && !mods.ctrl && !mods.alt {
                        if vk == VK_PRIOR.0 || vk == VK_NEXT.0 || vk == VK_HOME.0 || vk == VK_END.0 {
                            app.uia_state.clear_enter_newline_suppression();
                            if let Some(tab) = app.active() {
                                let snap_before = tab.snapshot();
                                let rows = snap_before.rows as isize;
                                if vk == VK_PRIOR.0 {
                                    tab.pty.scroll_by((rows / 2).max(1));
                                } else if vk == VK_NEXT.0 {
                                    tab.pty.scroll_by(-(rows / 2).max(1));
                                } else if vk == VK_HOME.0 {
                                    tab.pty.scroll_to_offset(snap_before.scrollback_len);
                                } else {
                                    tab.pty.scroll_to_offset(0);
                                }
                                let snap = tab.snapshot();
                                app.uia_state.update_snapshot(Arc::clone(&snap), tab.selection);
                                app.sync_caret(&snap);
                            }
                            app.invalidate_viewport();
                            handled = true;
                            return;
                        }
                    }

                    // Let Alt+F4 / Alt+Menu keys pass through to Windows DefWindowProcW
                    if msg == WM_SYSKEYDOWN && mods.alt && !mods.ctrl && (vk == 0x73 || vk == 0x20) {
                        return;
                    }

                    // If active tab has exited and was kept open, Enter restarts it cleanly
                    if vk == VK_RETURN.0 && !mods.ctrl && !mods.alt && !mods.shift {
                        let is_exited = app.active().map_or(false, |t| t.pty.is_exited());
                        if is_exited {
                            let idx = app.active_tab;
                            if let Err(err) = app.restart_tab(idx) {
                                cmd_err = Some((app.main_hwnd, err));
                            }
                            handled = true;
                            return;
                        }
                    }

                    // Encode terminal VT key
                    let encoded_bytes = app.active().and_then(|tab| {
                        let snap = tab.snapshot();
                        encode_key(vk, mods, &snap.modes)
                    });
                    if let Some(bytes) = encoded_bytes {
                        if vk == VK_RETURN.0 && !mods.ctrl && !mods.alt {
                            // Suppress NVDA EditableTextBase.script_caret_newLine prompt reading
                            // immediately after Enter (keeps DocumentRange, arrow keys & review intact)
                            app.uia_state.suppress_enter_newline_read(Duration::from_millis(
                                ENTER_NEWLINE_SUPPRESS_MS,
                            ));
                            app.last_nav_input_at = None;
                        } else {
                            app.uia_state.clear_enter_newline_suppression();
                            app.last_nav_input_at = Some(Instant::now());
                        }
                        if let Some(tab) = app.active_mut() {
                            tab.burst.on_user_input();
                            tab.selection = None;
                            tab.pty.write_input(&bytes);
                        }
                        handled = true;
                    }
                    }
                }
            });
            if let Some((parent, err_text)) = cmd_err {
                let msg = to_wide(&err_text);
                let title = to_wide(i18n::tr().err_title);
                MessageBoxW(
                    parent,
                    PCWSTR(msg.as_ptr()),
                    PCWSTR(title.as_ptr()),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            if handled {
                // Suppress paired WM_CHAR / WM_SYSCHAR generated by TranslateMessage
                // (crucial for Ctrl+Space which otherwise emits a spurious 0x20 space right after 0x00!)
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.suppress_next_char = true;
                        }
                    }
                });
                return LRESULT(0);
            }
        }
        WM_SYSCHAR => {
            // Consume WM_SYSCHAR if WM_SYSKEYDOWN already handled the Alt+key (prevents Windows error beep)
            let suppressed = APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if app.suppress_next_char {
                            app.suppress_next_char = false;
                            return true;
                        }
                    }
                }
                false
            });
            if suppressed {
                return LRESULT(0);
            }
        }
        WM_CHAR => {
            let code_unit = (wparam.0 & 0xFFFF) as u16;
            // Control chars (0x00..0x1F) and DEL (0x7F) are handled cleanly in WM_KEYDOWN
            if code_unit < 0x20 || code_unit == 0x7F {
                return LRESULT(0);
            }
            let mods = Modifiers::current();
            // Never emit printable WM_CHAR for pure Ctrl+key (e.g. Ctrl+Space -> 0x20); preserves AltGr (Ctrl+Alt)
            if mods.ctrl && !mods.alt {
                return LRESULT(0);
            }
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if app.suppress_next_char {
                            app.suppress_next_char = false;
                            return;
                        }
                        let ch_opt = if (0xD800..=0xDBFF).contains(&code_unit) {
                            app.high_surrogate = Some(code_unit);
                            None
                        } else if (0xDC00..=0xDFFF).contains(&code_unit) {
                            if let Some(hi) = app.high_surrogate.take() {
                                let units = [hi, code_unit];
                                char::decode_utf16(units).next().and_then(|r| r.ok())
                            } else {
                                None
                            }
                        } else {
                            app.high_surrogate = None;
                            char::from_u32(code_unit as u32)
                        };

                        if let Some(ch) = ch_opt {
                            app.uia_state.clear_enter_newline_suppression();
                            app.last_nav_input_at = Some(Instant::now());
                            let mut buf = [0u8; 4];
                            let utf8 = ch.encode_utf8(&mut buf);
                            if let Some(tab) = app.active_mut() {
                                tab.burst.on_user_input();
                                tab.selection = None;
                                tab.pty.write_input(utf8.as_bytes());
                            }
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let _ = SetFocus(hwnd);
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mods = Modifiers::current();
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.uia_state.clear_enter_newline_suppression();
                        let renderer_cell = if let Some(tab) = app.active() {
                            let snap = tab.snapshot();
                            let pos = app.renderer.pixel_to_cell(x, y, snap.cols, snap.rows);
                            Some((pos, snap.modes))
                        } else {
                            None
                        };
                        if let Some(((row, col), modes)) = renderer_cell {
                            if modes.mouse_mode != MouseMode::None && !mods.shift {
                                if let Some(tab) = app.active() {
                                    let seq = encode_mouse(0, col, row, true, modes.mouse_sgr);
                                    tab.pty.write_input(&seq);
                                }
                                return;
                            }
                            if let Some(tab) = app.active_mut() {
                                tab.selection = Some(CellSelection {
                                    anchor: (row, col),
                                    end: (row, col),
                                });
                                tab.selecting = true;
                            }
                            SetCapture(hwnd);
                            app.invalidate_viewport();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDBLCLK => {
            // Double-click selects word cleanly (handles wide CJK/Hangul characters and spacers)
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        let copy_on_select = app.config.copy_on_select;
                        let main_hwnd = app.main_hwnd;
                        let idx = app.active_tab;
                        if let Some(tab) = app.tabs.get_mut(idx) {
                            let snap = tab.snapshot();
                            let (row, col) = app.renderer.pixel_to_cell(x, y, snap.cols, snap.rows);
                            if row < snap.rows {
                                let cells = &snap.screen_rows[row].cells;
                                let (c0, c1) = word_selection_at_col(cells, col);
                                tab.selection = Some(CellSelection {
                                    anchor: (row, c0),
                                    end: (row, c1),
                                });
                                if copy_on_select {
                                    let txt = snap.extract_cell_selection((row, c0), (row, c1));
                                    set_clipboard_text(main_hwnd, &txt);
                                }
                            }
                        }
                        app.invalidate_viewport();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => {
            // Always clear drag-selection state if mouse capture is lost (Alt+Tab, popup, etc.)
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        for tab in &mut app.tabs {
                            tab.selecting = false;
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        let mut changed = false;
                        let idx = app.active_tab;
                        if let Some(tab) = app.tabs.get_mut(idx) {
                            if tab.selecting {
                                let snap = tab.snapshot();
                                let (row, col) = app.renderer.pixel_to_cell(x, y, snap.cols, snap.rows);
                                if let Some(sel) = &mut tab.selection {
                                    if sel.end != (row, col) {
                                        sel.end = (row, col);
                                        changed = true;
                                    }
                                }
                            }
                        }
                        if changed {
                            app.invalidate_viewport();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mods = Modifiers::current();
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        let mut should_copy = false;
                        let copy_on_select = app.config.copy_on_select;
                        let idx = app.active_tab;
                        if let Some(tab) = app.tabs.get_mut(idx) {
                            let snap = tab.snapshot();
                            if tab.selecting {
                                tab.selecting = false;
                                let _ = ReleaseCapture();
                                if let Some(sel) = tab.selection {
                                    if sel.anchor == sel.end {
                                        tab.selection = None;
                                    } else if copy_on_select {
                                        should_copy = true;
                                    }
                                }
                            } else if snap.modes.mouse_mode != MouseMode::None && !mods.shift {
                                let (row, col) = app.renderer.pixel_to_cell(x, y, snap.cols, snap.rows);
                                let seq = encode_mouse(0, col, row, false, snap.modes.mouse_sgr);
                                tab.pty.write_input(&seq);
                            }
                        }
                        if should_copy {
                            app.copy_selection();
                        }
                        app.invalidate_viewport();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_RBUTTONDOWN => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if app.config.right_click_paste {
                            app.paste_clipboard();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let lines = (delta as isize / 120) * 3;
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.uia_state.clear_enter_newline_suppression();
                        if let Some(tab) = app.active() {
                            let snap = tab.snapshot();
                            if snap.modes.mouse_mode != MouseMode::None {
                                let btn = if delta > 0 { 64 } else { 65 };
                                let seq = encode_mouse(btn, snap.cursor.col, snap.cursor.row, true, snap.modes.mouse_sgr);
                                tab.pty.write_input(&seq);
                            } else {
                                tab.pty.scroll_by(lines);
                                let updated = tab.snapshot();
                                app.uia_state.update_snapshot(Arc::clone(&updated), tab.selection);
                                app.sync_caret(&updated);
                            }
                        }
                        app.invalidate_viewport();
                    }
                }
            });
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn scaled_px(px: i32, dpi: u32) -> i32 {
    (px * dpi.max(96) as i32 + 48) / 96
}

fn create_ui_font(dpi: u32) -> HFONT {
    let height = -((9 * dpi.max(96) as i32 + 36) / 72);
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            w!("Segoe UI"),
        )
    }
}

fn is_dblclick_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\\')
}

/// Select the word span `(c0, c1)` (inclusive column indices) on a row, handling
/// wide Hangul/CJK characters and `WIDE_CHAR_SPACER` continuation cells accurately.
fn word_selection_at_col(cells: &[Cell], col: usize) -> (usize, usize) {
    if cells.is_empty() {
        return (0, 0);
    }
    let cols = cells.len();
    let mut lead = col.min(cols - 1);
    if cells[lead].is_wide_spacer() && lead > 0 {
        lead -= 1;
    }

    if !is_dblclick_word_char(cells[lead].c) {
        let end = if cells[lead].is_wide() && lead + 1 < cols {
            lead + 1
        } else {
            lead
        };
        return (lead, end);
    }

    let mut c0 = lead;
    while c0 > 0 {
        let prev = if cells[c0 - 1].is_wide_spacer() && c0 >= 2 {
            c0 - 2
        } else {
            c0 - 1
        };
        if is_dblclick_word_char(cells[prev].c) {
            c0 = prev;
        } else {
            break;
        }
    }

    let mut c1 = if cells[lead].is_wide() && lead + 1 < cols {
        lead + 1
    } else {
        lead
    };
    while c1 + 1 < cols {
        let next = c1 + 1;
        if cells[next].is_wide_spacer() {
            c1 = next;
            continue;
        }
        if is_dblclick_word_char(cells[next].c) {
            c1 = if cells[next].is_wide() && next + 1 < cols {
                next + 1
            } else {
                next
            };
        } else {
            break;
        }
    }

    (c0, c1)
}

fn clamp_grid_size(
    fit_cols: u16,
    fit_rows: u16,
    limit_enabled: bool,
    max_cols: u16,
    max_rows: u16,
) -> (u16, u16) {
    if limit_enabled {
        (
            fit_cols.min(max_cols.max(2)).max(2),
            fit_rows.min(max_rows.max(1)).max(1),
        )
    } else {
        (fit_cols.max(2), fit_rows.max(1))
    }
}

fn outer_size_for_cells(cols: u16, rows: u16, cell_w: i32, cell_h: i32, dpi: u32) -> (i32, i32) {
    let dpi = dpi.max(96);
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: (cols as i32) * cell_w.max(1),
        bottom: (rows as i32) * cell_h.max(1) + scaled_px(BASE_TAB_BAR_HEIGHT, dpi),
    };
    unsafe {
        if AdjustWindowRectExForDpi(&mut rc, WS_OVERLAPPEDWINDOW, true, Default::default(), dpi)
            .is_err()
        {
            let _ = AdjustWindowRectEx(&mut rc, WS_OVERLAPPEDWINDOW, true, Default::default());
        }
    }
    (rc.right - rc.left, rc.bottom - rc.top)
}

fn compute_centered_origin(win_w: i32, win_h: i32, work: RECT) -> (i32, i32) {
    let work_w = (work.right - work.left).max(1);
    let work_h = (work.bottom - work.top).max(1);
    let x = work.left + ((work_w - win_w) / 2).max(0);
    let y = work.top + ((work_h - win_h) / 2).max(0);
    (x, y)
}

fn centered_window_origin(hwnd: HWND, win_w: i32, win_h: i32) -> (i32, i32) {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return compute_centered_origin(win_w, win_h, mi.rcWork);
        }
    }
    (120, 90)
}

fn format_main_window_title(tab_title: &str) -> String {
    let trimmed = tab_title.trim();
    if trimmed.is_empty() {
        "ClearTerm".to_string()
    } else if trimmed.ends_with(" - ClearTerm") {
        trimmed.to_string()
    } else {
        format!("{} - ClearTerm", trimmed)
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn set_clipboard_text(hwnd: HWND, text: &str) {
    let wide = to_wide(text);
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) {
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                let _ = GlobalUnlock(hmem);
                if SetClipboardData(
                    CF_UNICODETEXT.0 as u32,
                    windows::Win32::Foundation::HANDLE(hmem.0),
                )
                .is_err()
                {
                    let _ = GlobalFree(hmem);
                }
            } else {
                let _ = GlobalFree(hmem);
            }
        }
        let _ = CloseClipboard();
    }
}

fn get_clipboard_text(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return None;
        }
        let res = (|| {
            let h = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
            let hglobal = windows::Win32::Foundation::HGLOBAL(h.0);
            let max_u16 = GlobalSize(hglobal) / std::mem::size_of::<u16>();
            if max_u16 == 0 {
                return None;
            }
            let ptr = GlobalLock(hglobal) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while len < max_u16 && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let s = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(hglobal);
            Some(s)
        })();
        let _ = CloseClipboard();
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_screen_size_limit_and_defaults() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.initial_cols, 80);
        assert_eq!(cfg.initial_rows, 24);
        assert!(cfg.limit_screen_size);
        assert!(cfg.center_on_screen);

        // With limit enabled (80x24): larger viewport is capped, smaller viewport fits naturally
        assert_eq!(clamp_grid_size(140, 50, true, 80, 24), (80, 24));
        assert_eq!(clamp_grid_size(60, 20, true, 80, 24), (60, 20));
        // With limit disabled: viewport expands freely
        assert_eq!(clamp_grid_size(140, 50, false, 80, 24), (140, 50));
    }

    #[test]
    fn test_window_centering_math() {
        let primary = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert_eq!(compute_centered_origin(800, 500, primary), (560, 270));

        // Secondary monitor offset to the right
        let secondary = RECT {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1040,
        };
        assert_eq!(compute_centered_origin(800, 500, secondary), (2480, 270));

        // Window larger than work area clamps safely to work.left / work.top
        assert_eq!(compute_centered_origin(2200, 1200, primary), (0, 0));
    }

    #[test]
    fn test_double_click_word_selection_handles_wide_hangul_and_spacers() {
        use crate::terminal::{Terminal, VtProcessor};

        let mut term = Terminal::new(30, 2, 100);
        let mut proc = VtProcessor::new();
        // "안녕 hello_세계!" ->
        // col 0..=1 '안', col 2..=3 '녕', col 4 ' ', col 5..=10 "hello_", col 11..=12 '세', col 13..=14 '계', col 15 '!'
        proc.advance(&mut term, "안녕 hello_세계!".as_bytes());
        let snap = ViewportSnapshot::from_terminal(&term, 0);
        let cells = &snap.screen_rows[0].cells;

        // Clicking on spacer col 1 (right half of '안') selects entire "안녕" (cols 0..=3)
        let (a0, a1) = word_selection_at_col(cells, 1);
        assert_eq!((a0, a1), (0, 3));
        assert_eq!(snap.extract_cell_selection((0, a0), (0, a1)), "안녕");

        // Clicking on spacer col 14 (right half of '계') selects entire "hello_세계" (cols 5..=14)
        let (b0, b1) = word_selection_at_col(cells, 14);
        assert_eq!((b0, b1), (5, 14));
        assert_eq!(snap.extract_cell_selection((0, b0), (0, b1)), "hello_세계");

        // Scaled px DPI math
        assert_eq!(scaled_px(28, 96), 28);
        assert_eq!(scaled_px(28, 144), 42);
        assert_eq!(scaled_px(28, 192), 56);
    }
}

