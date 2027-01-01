use std::sync::Once;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, GetMonitorInfoW, GetStockObject, MonitorFromWindow,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_BTNFACE, DEFAULT_CHARSET, DEFAULT_GUI_FONT,
    DEFAULT_PITCH, FF_DONTCARE, FW_NORMAL, HBRUSH, HFONT, HGDIOBJ, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetDlgItem, GetMessageW,
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, IsDialogMessageW, PostQuitMessage,
    RegisterClassExW, SendMessageW, SetWindowLongPtrW, ShowWindow, TranslateMessage,
    BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CB_ADDSTRING,
    CB_GETCURSEL, CB_SETCURSEL, CBS_DROPDOWNLIST, CS_HREDRAW, CS_VREDRAW,
    ES_AUTOHSCROLL, ES_NUMBER, GWLP_USERDATA, HMENU, IDCANCEL, IDOK, MSG, SW_SHOW, WM_CLOSE,
    WM_COMMAND, WM_SETFONT, WNDCLASSEXW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_DLGMODALFRAME,
    WS_GROUP, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

use crate::config::{AccessibilityMode, AppConfig, BellMode, CloseOnExit, ColorThemeId};
use crate::i18n::{self, LanguageSetting};

const IDC_SHELL: i32 = 2001;
const IDC_FONT_FAMILY: i32 = 2002;
const IDC_FONT_SIZE: i32 = 2003;
const IDC_THEME: i32 = 2004;
const IDC_A11Y_MODE: i32 = 2005;
const IDC_BELL_MODE: i32 = 2006;
const IDC_CLOSE_ON_EXIT: i32 = 2011;
const IDC_LANGUAGE: i32 = 2012;
const IDC_SCROLLBACK: i32 = 2007;
const IDC_LIMIT_SCREEN_SIZE: i32 = 2013;
const IDC_SCREEN_COLS: i32 = 2014;
const IDC_SCREEN_ROWS: i32 = 2015;
const IDC_CENTER_ON_SCREEN: i32 = 2016;
const IDC_RIGHT_CLICK_PASTE: i32 = 2008;
const IDC_COPY_ON_SELECT: i32 = 2009;

const BST_CHECKED: usize = 1;

static REGISTER_ONCE: Once = Once::new();

struct DialogState {
    config: AppConfig,
    accepted: bool,
    closed: bool,
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn get_edit_text(dlg: HWND, id: i32) -> String {
    unsafe {
        let Ok(ctrl) = GetDlgItem(dlg, id) else {
            return String::new();
        };
        let len = GetWindowTextLengthW(ctrl);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let got = GetWindowTextW(ctrl, &mut buf);
        String::from_utf16_lossy(&buf[..got as usize])
    }
}

fn get_combo_sel(dlg: HWND, id: i32) -> isize {
    unsafe {
        let Ok(ctrl) = GetDlgItem(dlg, id) else {
            return 0;
        };
        SendMessageW(ctrl, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0
    }
}

fn get_checked(dlg: HWND, id: i32) -> bool {
    unsafe {
        let Ok(ctrl) = GetDlgItem(dlg, id) else {
            return false;
        };
        SendMessageW(ctrl, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 as usize == BST_CHECKED
    }
}

/// Show a 100% native, screen-reader-accessible Win32 Settings dialog.
/// Returns `Some(updated_config)` if user confirmed with OK.
pub fn show_settings_dialog(parent: HWND, current: &AppConfig) -> Option<AppConfig> {
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(PCWSTR::null()).unwrap_or_default().into();

        REGISTER_ONCE.call_once(|| {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(dlg_wnd_proc),
                hInstance: hinst,
                hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as *mut _),
                lpszClassName: w!("ClearTermSettingsDlg"),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        });

        let mut state = Box::new(DialogState {
            config: current.clone(),
            accepted: false,
            closed: false,
        });

        let s = i18n::tr();
        let dpi = GetDpiForWindow(parent).max(96);
        let sc = |px: i32| -> i32 { (px * dpi as i32 + 48) / 96 };

        let dlg_title = to_wide(s.dlg_title);
        let dlg_w = sc(510);
        let dlg_h = sc(560);
        let mut dlg_x = sc(200);
        let mut dlg_y = sc(100);
        let hmon = MonitorFromWindow(parent, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let work: RECT = mi.rcWork;
            dlg_x = work.left + ((work.right - work.left - dlg_w) / 2).max(0);
            dlg_y = work.top + ((work.bottom - work.top - dlg_h) / 2).max(0);
        }
        let dlg = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            w!("ClearTermSettingsDlg"),
            PCWSTR(dlg_title.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            dlg_x,
            dlg_y,
            dlg_w,
            dlg_h,
            parent,
            HMENU::default(),
            hinst,
            None,
        )
        .ok()?;

        let state_ptr = &mut *state as *mut DialogState;
        SetWindowLongPtrW(dlg, GWLP_USERDATA, state_ptr as isize);

        // Create a crisp DPI-scaled Segoe UI font for the settings dialog (freed on close)
        let font_height = -((9 * dpi as i32 + 36) / 72);
        let created_font: HFONT = CreateFontW(
            font_height,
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
        );
        let gui_font = if !created_font.is_invalid() && created_font.0 != std::ptr::null_mut() {
            HGDIOBJ(created_font.0)
        } else {
            GetStockObject(DEFAULT_GUI_FONT)
        };
        let apply_font = |ctrl: HWND| {
            SendMessageW(ctrl, WM_SETFONT, WPARAM(gui_font.0 as usize), LPARAM(1));
        };

        let mut y = sc(16);
        let label_x = sc(16);
        let label_w = sc(155);
        let ctrl_x = sc(180);
        let ctrl_w = sc(290);
        let row_h = sc(30);

        let add_label = |text: &str, y_pos: i32| {
            let wtext = to_wide(text);
            if let Ok(h) = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                PCWSTR(wtext.as_ptr()),
                WS_CHILD | WS_VISIBLE,
                label_x,
                y_pos + sc(3),
                label_w,
                sc(20),
                dlg,
                HMENU::default(),
                hinst,
                None,
            ) {
                apply_font(h);
            }
        };

        let add_edit = |id: i32, text: &str, y_pos: i32, numeric: bool| -> HWND {
            let wtext = to_wide(text);
            let mut style = WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32);
            if numeric {
                style |= windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_NUMBER as u32);
            }
            let h = CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                PCWSTR(wtext.as_ptr()),
                style,
                ctrl_x,
                y_pos,
                ctrl_w,
                sc(24),
                dlg,
                HMENU(id as isize as *mut _),
                hinst,
                None,
            )
            .unwrap_or_default();
            apply_font(h);
            h
        };

        let add_combo = |id: i32, items: &[&str], selected: usize, y_pos: i32| {
            let h = CreateWindowExW(
                Default::default(),
                w!("COMBOBOX"),
                PCWSTR::null(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
                ctrl_x,
                y_pos,
                ctrl_w,
                sc(160),
                dlg,
                HMENU(id as isize as *mut _),
                hinst,
                None,
            )
            .unwrap_or_default();
            apply_font(h);
            for item in items {
                let wi = to_wide(item);
                SendMessageW(h, CB_ADDSTRING, WPARAM(0), LPARAM(wi.as_ptr() as isize));
            }
            SendMessageW(h, CB_SETCURSEL, WPARAM(selected), LPARAM(0));
        };

        let add_checkbox = |id: i32, text: &str, checked: bool, y_pos: i32| {
            let wt = to_wide(text);
            let h = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                PCWSTR(wt.as_ptr()),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
                label_x,
                y_pos,
                sc(450),
                sc(22),
                dlg,
                HMENU(id as isize as *mut _),
                hinst,
                None,
            )
            .unwrap_or_default();
            apply_font(h);
            if checked {
                SendMessageW(h, BM_SETCHECK, WPARAM(BST_CHECKED), LPARAM(0));
            }
        };

        // 1. Default shell
        add_label(s.dlg_default_shell, y);
        let first_focus = add_edit(IDC_SHELL, &current.default_shell, y, false);
        y += row_h;

        // 2. Font family
        add_label(s.dlg_font_family, y);
        add_edit(IDC_FONT_FAMILY, &current.font_family, y, false);
        y += row_h;

        // 3. Font size
        add_label(s.dlg_font_size, y);
        add_edit(IDC_FONT_SIZE, &current.font_size.to_string(), y, true);
        y += row_h;

        // 4. Color theme
        add_label(s.dlg_color_theme, y);
        let theme_idx = match current.theme {
            ColorThemeId::ClassicDark => 0,
            ColorThemeId::HighContrastBlack => 1,
            ColorThemeId::HighContrastWhite => 2,
            ColorThemeId::ClassicLight => 3,
        };
        add_combo(
            IDC_THEME,
            &[
                ColorThemeId::ClassicDark.display_name(),
                ColorThemeId::HighContrastBlack.display_name(),
                ColorThemeId::HighContrastWhite.display_name(),
                ColorThemeId::ClassicLight.display_name(),
            ],
            theme_idx,
            y,
        );
        y += row_h + sc(4);

        // 5. Accessibility mode
        add_label(s.dlg_a11y_mode, y);
        let a11y_idx = match current.accessibility_mode {
            AccessibilityMode::StandardUia => 0,
            AccessibilityMode::ReviewOnly => 1,
        };
        add_combo(
            IDC_A11Y_MODE,
            &[
                AccessibilityMode::StandardUia.display_name(),
                AccessibilityMode::ReviewOnly.display_name(),
            ],
            a11y_idx,
            y,
        );
        y += row_h + sc(4);

        // 6. Bell mode
        add_label(s.dlg_bell_mode, y);
        let bell_idx = match current.bell_mode {
            BellMode::Audible => 0,
            BellMode::Visual => 1,
            BellMode::Both => 2,
            BellMode::None => 3,
        };
        add_combo(
            IDC_BELL_MODE,
            &[s.bell_audible, s.bell_visual, s.bell_both, s.bell_none],
            bell_idx,
            y,
        );
        y += row_h + sc(4);

        // 7. On shell exit behavior
        add_label(s.dlg_close_on_exit, y);
        let exit_idx = match current.close_on_exit {
            CloseOnExit::Always => 0,
            CloseOnExit::OnlyOnCleanExit => 1,
            CloseOnExit::Never => 2,
        };
        add_combo(
            IDC_CLOSE_ON_EXIT,
            &[
                CloseOnExit::Always.display_name(),
                CloseOnExit::OnlyOnCleanExit.display_name(),
                CloseOnExit::Never.display_name(),
            ],
            exit_idx,
            y,
        );
        y += row_h + sc(4);

        // 8. Language
        add_label(s.dlg_language, y);
        let lang_idx = match current.language {
            LanguageSetting::Auto => 0,
            LanguageSetting::Ko => 1,
            LanguageSetting::En => 2,
        };
        add_combo(
            IDC_LANGUAGE,
            &[s.lang_auto, s.lang_ko, s.lang_en],
            lang_idx,
            y,
        );
        y += row_h + sc(4);

        // 9. Scrollback
        add_label(s.dlg_scrollback, y);
        add_edit(IDC_SCROLLBACK, &current.scrollback_lines.to_string(), y, true);
        y += row_h + sc(4);

        // 10. Screen size limit & Columns (C) / Lines (L)
        add_checkbox(
            IDC_LIMIT_SCREEN_SIZE,
            s.dlg_limit_screen_size,
            current.limit_screen_size,
            y,
        );
        y += sc(26);

        // Inline Columns (C) & Lines (L) inputs with accessible labels
        let cols_lbl = to_wide(s.dlg_screen_cols);
        if let Ok(h) = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            PCWSTR(cols_lbl.as_ptr()),
            WS_CHILD | WS_VISIBLE,
            label_x + sc(12),
            y + sc(3),
            sc(105),
            sc(20),
            dlg,
            HMENU::default(),
            hinst,
            None,
        ) {
            apply_font(h);
        }
        let cols_val = to_wide(&current.initial_cols.to_string());
        if let Ok(h) = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            PCWSTR(cols_val.as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WS_BORDER
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE((ES_AUTOHSCROLL | ES_NUMBER) as u32),
            label_x + sc(122),
            y,
            sc(75),
            sc(24),
            dlg,
            HMENU(IDC_SCREEN_COLS as isize as *mut _),
            hinst,
            None,
        ) {
            apply_font(h);
        }

        let rows_lbl = to_wide(s.dlg_screen_rows);
        if let Ok(h) = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            PCWSTR(rows_lbl.as_ptr()),
            WS_CHILD | WS_VISIBLE,
            label_x + sc(225),
            y + sc(3),
            sc(105),
            sc(20),
            dlg,
            HMENU::default(),
            hinst,
            None,
        ) {
            apply_font(h);
        }
        let rows_val = to_wide(&current.initial_rows.to_string());
        if let Ok(h) = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            PCWSTR(rows_val.as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WS_BORDER
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE((ES_AUTOHSCROLL | ES_NUMBER) as u32),
            label_x + sc(335),
            y,
            sc(75),
            sc(24),
            dlg,
            HMENU(IDC_SCREEN_ROWS as isize as *mut _),
            hinst,
            None,
        ) {
            apply_font(h);
        }
        y += row_h + sc(2);

        // 11. Center window on screen & remaining checkboxes
        add_checkbox(
            IDC_CENTER_ON_SCREEN,
            s.dlg_center_on_screen,
            current.center_on_screen,
            y,
        );
        y += sc(26);
        add_checkbox(
            IDC_RIGHT_CLICK_PASTE,
            s.dlg_right_click_paste,
            current.right_click_paste,
            y,
        );
        y += sc(26);
        add_checkbox(
            IDC_COPY_ON_SELECT,
            s.dlg_copy_on_select,
            current.copy_on_select,
            y,
        );
        y += sc(38);

        // OK / Cancel buttons
        let ok_w = to_wide(s.dlg_ok);
        let ok_btn = CreateWindowExW(
            Default::default(),
            w!("BUTTON"),
            PCWSTR(ok_w.as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | WS_GROUP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
            sc(275),
            y,
            sc(95),
            sc(28),
            dlg,
            HMENU(IDOK.0 as isize as *mut _),
            hinst,
            None,
        )
        .unwrap_or_default();
        apply_font(ok_btn);

        let cancel_w = to_wide(s.dlg_cancel);
        let cancel_btn = CreateWindowExW(
            Default::default(),
            w!("BUTTON"),
            PCWSTR(cancel_w.as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
            sc(380),
            y,
            sc(95),
            sc(28),
            dlg,
            HMENU(IDCANCEL.0 as isize as *mut _),
            hinst,
            None,
        )
        .unwrap_or_default();
        apply_font(cancel_btn);

        let _ = EnableWindow(parent, false);
        let _ = ShowWindow(dlg, SW_SHOW);
        let _ = SetFocus(first_focus);

        // Modal dialog loop with IsDialogMessageW for full keyboard & screen-reader accessibility
        let mut msg = MSG::default();
        while !state.closed && GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            if !IsDialogMessageW(dlg, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let _ = EnableWindow(parent, true);
        let _ = DestroyWindow(dlg);
        if !created_font.is_invalid() && created_font.0 != std::ptr::null_mut() {
            let _ = DeleteObject(HGDIOBJ(created_font.0));
        }
        let _ = SetFocus(parent);

        if state.accepted {
            Some(state.config)
        } else {
            None
        }
    }
}

unsafe extern "system" fn dlg_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DialogState;
    match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            if id == IDOK.0 && !ptr.is_null() {
                let st = &mut *ptr;
                let shell = get_edit_text(hwnd, IDC_SHELL);
                if !shell.trim().is_empty() {
                    st.config.default_shell = shell.trim().to_string();
                }
                let font = get_edit_text(hwnd, IDC_FONT_FAMILY);
                if !font.trim().is_empty() {
                    st.config.font_family = font.trim().to_string();
                }
                if let Ok(sz) = get_edit_text(hwnd, IDC_FONT_SIZE).trim().parse::<i32>() {
                    st.config.font_size = sz.clamp(7, 48);
                }
                if let Ok(sb) = get_edit_text(hwnd, IDC_SCROLLBACK).trim().parse::<usize>() {
                    st.config.scrollback_lines = sb.clamp(100, 100_000);
                }
                st.config.limit_screen_size = get_checked(hwnd, IDC_LIMIT_SCREEN_SIZE);
                if let Ok(c) = get_edit_text(hwnd, IDC_SCREEN_COLS).trim().parse::<u16>() {
                    st.config.initial_cols = c.clamp(20, 400);
                }
                if let Ok(r) = get_edit_text(hwnd, IDC_SCREEN_ROWS).trim().parse::<u16>() {
                    st.config.initial_rows = r.clamp(5, 200);
                }
                st.config.center_on_screen = get_checked(hwnd, IDC_CENTER_ON_SCREEN);
                st.config.theme = match get_combo_sel(hwnd, IDC_THEME) {
                    1 => ColorThemeId::HighContrastBlack,
                    2 => ColorThemeId::HighContrastWhite,
                    3 => ColorThemeId::ClassicLight,
                    _ => ColorThemeId::ClassicDark,
                };
                st.config.accessibility_mode = match get_combo_sel(hwnd, IDC_A11Y_MODE) {
                    1 => AccessibilityMode::ReviewOnly,
                    _ => AccessibilityMode::StandardUia,
                };
                st.config.bell_mode = match get_combo_sel(hwnd, IDC_BELL_MODE) {
                    1 => BellMode::Visual,
                    2 => BellMode::Both,
                    3 => BellMode::None,
                    _ => BellMode::Audible,
                };
                st.config.close_on_exit = match get_combo_sel(hwnd, IDC_CLOSE_ON_EXIT) {
                    1 => CloseOnExit::OnlyOnCleanExit,
                    2 => CloseOnExit::Never,
                    _ => CloseOnExit::Always,
                };
                st.config.language = match get_combo_sel(hwnd, IDC_LANGUAGE) {
                    1 => LanguageSetting::Ko,
                    2 => LanguageSetting::En,
                    _ => LanguageSetting::Auto,
                };
                st.config.right_click_paste = get_checked(hwnd, IDC_RIGHT_CLICK_PASTE);
                st.config.copy_on_select = get_checked(hwnd, IDC_COPY_ON_SELECT);

                st.accepted = true;
                st.closed = true;
                return LRESULT(0);
            } else if id == IDCANCEL.0 && !ptr.is_null() {
                (*ptr).closed = true;
                return LRESULT(0);
            }
        }
        WM_CLOSE => {
            if !ptr.is_null() {
                (*ptr).closed = true;
            } else {
                PostQuitMessage(0);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
