use std::sync::atomic::{AtomicU8, Ordering};

use windows::Win32::Globalization::GetUserDefaultUILanguage;

const LANG_KOREAN_PRIMARY: u16 = 0x12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Language {
    En = 0,
    Ko = 1,
}

impl Language {
    /// Detect language from a Windows LANGID (falls back to English for unsupported locales).
    pub const fn from_langid(lang_id: u16) -> Self {
        let primary = lang_id & 0x03FF;
        match primary {
            LANG_KOREAN_PRIMARY => Self::Ko,
            _ => Self::En,
        }
    }

    /// Query the current user's Windows UI locale, falling back to English if unsupported.
    pub fn detect_system() -> Self {
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        Self::from_langid(lang_id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageSetting {
    /// Follow Windows system default locale (fallback: English)
    Auto,
    /// Korean
    Ko,
    /// English
    En,
}

impl LanguageSetting {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Ko => "ko",
            Self::En => "en",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "ko" | "kr" | "korean" | "ko-kr" => Self::Ko,
            "en" | "english" | "en-us" => Self::En,
            _ => Self::Auto,
        }
    }

    pub fn resolve(self) -> Language {
        match self {
            Self::Auto => Language::detect_system(),
            Self::Ko => Language::Ko,
            Self::En => Language::En,
        }
    }
}

static ACTIVE_LANG: AtomicU8 = AtomicU8::new(Language::En as u8);

pub fn init_system_language() -> Language {
    let lang = Language::detect_system();
    set_active_language(lang);
    lang
}

pub fn set_active_language(lang: Language) {
    ACTIVE_LANG.store(lang as u8, Ordering::Release);
}

pub fn active_language() -> Language {
    match ACTIVE_LANG.load(Ordering::Acquire) {
        1 => Language::Ko,
        _ => Language::En,
    }
}

pub fn tr() -> &'static Strings {
    strings_for(active_language())
}

pub fn strings_for(lang: Language) -> &'static Strings {
    match lang {
        Language::Ko => &KO,
        Language::En => &EN,
    }
}

pub struct Strings {
    // Error / Panic dialogs
    pub err_title: &'static str,
    pub err_startup_title: &'static str,
    pub err_unexpected_prefix: &'static str,
    pub err_startup_prefix: &'static str,
    pub err_launch_shell_fmt: &'static str, // {cmd}, {err}
    pub err_restart_shell_fmt: &'static str,

    // Window / Tab labels
    pub terminal_default_name: &'static str,
    pub tab_name_prefix: &'static str,
    pub tab_exited_tag: &'static str,
    pub unknown_exit_code: &'static str,
    pub profile_cmd: &'static str,

    // Main Menu
    pub menu_file: &'static str,
    pub menu_new_tab: &'static str,
    pub menu_new_powershell: &'static str,
    pub menu_new_cmd: &'static str,
    pub menu_new_wsl: &'static str,
    pub menu_close_tab: &'static str,
    pub menu_exit: &'static str,

    pub menu_edit: &'static str,
    pub menu_copy: &'static str,
    pub menu_paste: &'static str,
    pub menu_select_all: &'static str,
    pub menu_clear_scrollback: &'static str,
    pub menu_reset_terminal: &'static str,

    pub menu_view: &'static str,
    pub menu_zoom_in: &'static str,
    pub menu_zoom_out: &'static str,
    pub menu_zoom_reset: &'static str,
    pub menu_settings: &'static str,

    pub menu_a11y: &'static str,
    pub menu_cycle_a11y: &'static str,

    pub menu_help: &'static str,
    pub menu_about: &'static str,

    // About Dialog
    pub about_title: &'static str,
    pub about_body: &'static str,

    // Settings Dialog
    pub dlg_title: &'static str,
    pub dlg_default_shell: &'static str,
    pub dlg_font_family: &'static str,
    pub dlg_font_size: &'static str,
    pub dlg_color_theme: &'static str,
    pub dlg_a11y_mode: &'static str,
    pub dlg_bell_mode: &'static str,
    pub dlg_close_on_exit: &'static str,
    pub dlg_language: &'static str,
    pub dlg_scrollback: &'static str,
    pub dlg_limit_screen_size: &'static str,
    pub dlg_screen_cols: &'static str,
    pub dlg_screen_rows: &'static str,
    pub dlg_center_on_screen: &'static str,
    pub dlg_right_click_paste: &'static str,
    pub dlg_copy_on_select: &'static str,
    pub dlg_ok: &'static str,
    pub dlg_cancel: &'static str,

    // Option Display Names
    pub a11y_standard: &'static str,
    pub a11y_review_only: &'static str,

    pub theme_classic_dark: &'static str,
    pub theme_hc_black: &'static str,
    pub theme_hc_white: &'static str,
    pub theme_classic_light: &'static str,

    pub bell_audible: &'static str,
    pub bell_visual: &'static str,
    pub bell_both: &'static str,
    pub bell_none: &'static str,

    pub exit_always: &'static str,
    pub exit_clean_only: &'static str,
    pub exit_never: &'static str,

    pub lang_auto: &'static str,
    pub lang_ko: &'static str,
    pub lang_en: &'static str,
}

impl Strings {
    pub fn fmt_exit_banner(&self, code_str: &str) -> String {
        match active_language() {
            Language::Ko => format!(
                "\r\n[프로세스가 종료 코드 {}로 종료되었습니다 - Enter로 재시작, Ctrl+Shift+W로 닫기]\r\n",
                code_str
            ),
            Language::En => format!(
                "\r\n[Process exited with code {} - Press Enter to restart, or Ctrl+Shift+W to close]\r\n",
                code_str
            ),
        }
    }
}

pub static EN: Strings = Strings {
    err_title: "ClearTerm Error",
    err_startup_title: "ClearTerm Startup Error",
    err_unexpected_prefix: "ClearTerm encountered an unexpected error:",
    err_startup_prefix: "Failed to start ClearTerm:",
    err_launch_shell_fmt: "Failed to launch shell",
    err_restart_shell_fmt: "Failed to restart",

    terminal_default_name: "ClearTerm Terminal",
    tab_name_prefix: "Terminal Tab",
    tab_exited_tag: "Exited",
    unknown_exit_code: "unknown",
    profile_cmd: "Command Prompt",

    menu_file: "&File",
    menu_new_tab: "&New Tab\tCtrl+Shift+T",
    menu_new_powershell: "New &PowerShell Tab",
    menu_new_cmd: "New &Command Prompt Tab",
    menu_new_wsl: "New &WSL Tab",
    menu_close_tab: "&Close Tab\tCtrl+Shift+W",
    menu_exit: "E&xit\tAlt+F4",

    menu_edit: "&Edit",
    menu_copy: "&Copy\tCtrl+Shift+C",
    menu_paste: "&Paste\tCtrl+Shift+V",
    menu_select_all: "Select &All Visible",
    menu_clear_scrollback: "Clear &Scrollback",
    menu_reset_terminal: "&Reset Terminal",

    menu_view: "&View",
    menu_zoom_in: "Zoom &In\tCtrl++",
    menu_zoom_out: "Zoom &Out\tCtrl+-",
    menu_zoom_reset: "Reset &Zoom\tCtrl+0",
    menu_settings: "&Settings...\tCtrl+,",

    menu_a11y: "&Accessibility",
    menu_cycle_a11y: "Toggle &UIA Dynamic Change Events\tCtrl+Shift+A",

    menu_help: "&Help",
    menu_about: "&About ClearTerm...",

    about_title: "About ClearTerm",
    about_body: concat!(
        "ClearTerm ",
        env!("CARGO_PKG_VERSION"),
        "\nLicense: GNU GPLv3 (GPL-3.0-or-later)\n\nNative Win32 + ConPTY Terminal Emulator\nBuilt for PuTTY-grade responsiveness, accurate VT emulation, and stall-free screen reader accessibility (NVDA, JAWS, Narrator, Sense Reader).\n\nShortcuts:\nCtrl+Shift+T: New Tab\nCtrl+Shift+W: Close Tab\nCtrl+Tab / Alt+1..9: Switch Tab\nCtrl+Shift+C / V: Copy / Paste\nShift+PgUp / PgDn / Home / End: Scrollback\nCtrl+Shift+A: Toggle UIA Dynamic Change Events\nCtrl+,: Settings"
    ),

    dlg_title: "ClearTerm Settings",
    dlg_default_shell: "&Default Shell:",
    dlg_font_family: "&Font Family:",
    dlg_font_size: "Font Si&ze (pt):",
    dlg_color_theme: "Color &Theme:",
    dlg_a11y_mode: "&Accessibility Mode:",
    dlg_bell_mode: "&Bell Notification:",
    dlg_close_on_exit: "On Shell E&xit:",
    dlg_language: "Lan&guage:",
    dlg_scrollback: "Sc&rollback Lines:",
    dlg_limit_screen_size: "Limit scr&een size (cap window & terminal grid)",
    dlg_screen_cols: "Colu&mns (C):",
    dlg_screen_rows: "&Lines (L):",
    dlg_center_on_screen: "Center &window on screen",
    dlg_right_click_paste: "Right-click &pastes clipboard (PuTTY style)",
    dlg_copy_on_select: "A&utomatically copy selected text to clipboard",
    dlg_ok: "&OK",
    dlg_cancel: "&Cancel",

    a11y_standard: "Standard Bounded UIA (Auto Change Events + Navigation)",
    a11y_review_only: "Review-Only UIA (Keyboard/Mouse Navigation Only)",

    theme_classic_dark: "Classic Dark (PuTTY Style)",
    theme_hc_black: "High Contrast Black",
    theme_hc_white: "High Contrast White",
    theme_classic_light: "Classic Light",

    bell_audible: "Audible Beep",
    bell_visual: "Visual Flash",
    bell_both: "Audible + Visual",
    bell_none: "Disabled",

    exit_always: "Always close / exit program (Default)",
    exit_clean_only: "Close only on clean exit (exit code 0)",
    exit_never: "Never close (keep output open)",

    lang_auto: "System Default (Auto)",
    lang_ko: "한국어 (Korean)",
    lang_en: "English",
};

pub static KO: Strings = Strings {
    err_title: "ClearTerm 오류",
    err_startup_title: "ClearTerm 시작 오류",
    err_unexpected_prefix: "ClearTerm 실행 중 예기치 않은 오류가 발생했습니다:",
    err_startup_prefix: "ClearTerm을 시작하지 못했습니다:",
    err_launch_shell_fmt: "셸을 실행하지 못했습니다",
    err_restart_shell_fmt: "세션을 재시작하지 못했습니다",

    terminal_default_name: "ClearTerm 터미널",
    tab_name_prefix: "터미널 탭",
    tab_exited_tag: "종료됨",
    unknown_exit_code: "알 수 없음",
    profile_cmd: "명령 프롬프트",

    menu_file: "파일(&F)",
    menu_new_tab: "새 탭(&N)\tCtrl+Shift+T",
    menu_new_powershell: "새 PowerShell 탭(&P)",
    menu_new_cmd: "새 명령 프롬프트 탭(&C)",
    menu_new_wsl: "새 WSL 탭(&W)",
    menu_close_tab: "탭 닫기(&L)\tCtrl+Shift+W",
    menu_exit: "끝내기(&X)\tAlt+F4",

    menu_edit: "편집(&E)",
    menu_copy: "복사(&C)\tCtrl+Shift+C",
    menu_paste: "붙여넣기(&P)\tCtrl+Shift+V",
    menu_select_all: "현재 화면 전체 선택(&A)",
    menu_clear_scrollback: "스크롤백 지우기(&S)",
    menu_reset_terminal: "터미널 초기화(&R)",

    menu_view: "보기(&V)",
    menu_zoom_in: "글꼴 확대(&I)\tCtrl++",
    menu_zoom_out: "글꼴 축소(&O)\tCtrl+-",
    menu_zoom_reset: "글꼴 기본 크기(&Z)\tCtrl+0",
    menu_settings: "설정(&S)...\tCtrl+,",

    menu_a11y: "접근성(&A)",
    menu_cycle_a11y: "UIA 동적 변경 이벤트 켜기/끄기(&M)\tCtrl+Shift+A",

    menu_help: "도움말(&H)",
    menu_about: "ClearTerm 정보(&A)...",

    about_title: "ClearTerm 정보",
    about_body: concat!(
        "ClearTerm ",
        env!("CARGO_PKG_VERSION"),
        "\n라이선스: GNU GPLv3 (GPL-3.0-or-later)\n\n네이티브 Win32 + ConPTY 터미널 에뮬레이터\nPuTTY 수준의 빠른 반응성, 정확한 VT 에뮬레이션, 멈춤 없는 스크린 리더 접근성(NVDA, JAWS, 내레이터, 센스리더)을 제공합니다.\n\n주요 단축키:\nCtrl+Shift+T: 새 탭\nCtrl+Shift+W: 현재 탭 닫기\nCtrl+Tab / Alt+1..9: 탭 전환\nCtrl+Shift+C / V: 복사 / 붙여넣기\nShift+PgUp / PgDn / Home / End: 스크롤백 탐색\nCtrl+Shift+A: UIA 동적 변경 이벤트 전환\nCtrl+,: 설정 열기"
    ),

    dlg_title: "ClearTerm 설정",
    dlg_default_shell: "기본 셸(&D):",
    dlg_font_family: "글꼴(&F):",
    dlg_font_size: "글꼴 크기(&Z):",
    dlg_color_theme: "색상 테마(&T):",
    dlg_a11y_mode: "접근성 모드(&A):",
    dlg_bell_mode: "벨 알림(&B):",
    dlg_close_on_exit: "셸 종료 시 동작(&X):",
    dlg_language: "언어(&G):",
    dlg_scrollback: "스크롤백 줄 수(&R):",
    dlg_limit_screen_size: "화면 크기 제한 사용 (최대 열/줄 고정)(&E)",
    dlg_screen_cols: "열 수(C)(&M):",
    dlg_screen_rows: "줄 수(L)(&L):",
    dlg_center_on_screen: "창을 화면 가운데에 위치(&W)",
    dlg_right_click_paste: "마우스 오른쪽 클릭으로 붙여넣기 (PuTTY 방식)(&P)",
    dlg_copy_on_select: "텍스트 선택 시 자동으로 클립보드에 복사(&U)",
    dlg_ok: "확인(&O)",
    dlg_cancel: "취소(&C)",

    a11y_standard: "표준 UIA (화면 제한 변경 이벤트 + 키보드/마우스 탐색)",
    a11y_review_only: "탐색 전용 UIA (키보드/마우스 탐색만, 자동 변경 이벤트 끔)",

    theme_classic_dark: "클래식 다크 (PuTTY 스타일)",
    theme_hc_black: "고대비 검정",
    theme_hc_white: "고대비 흰색",
    theme_classic_light: "클래식 라이트",

    bell_audible: "소리 알림 (비프)",
    bell_visual: "화면 깜빡임",
    bell_both: "소리 + 화면 깜빡임",
    bell_none: "사용 안 함",

    exit_always: "항상 탭 닫기 / 프로그램 종료 (기본값)",
    exit_clean_only: "정상 종료(코드 0)일 때만 자동 닫기",
    exit_never: "닫지 않고 출력 화면 유지",

    lang_auto: "시스템 기본값 (자동)",
    lang_ko: "한국어 (Korean)",
    lang_en: "English",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_locale_detection_and_english_fallback() {
        // Korean (ko-KR = 0x0412)
        assert_eq!(Language::from_langid(0x0412), Language::Ko);
        // English (en-US = 0x0409, en-GB = 0x0809)
        assert_eq!(Language::from_langid(0x0409), Language::En);
        assert_eq!(Language::from_langid(0x0809), Language::En);
        // Unsupported locales fall back to English (ja-JP = 0x0411, de-DE = 0x0407, fr-FR = 0x040C, zh-CN = 0x0804)
        assert_eq!(Language::from_langid(0x0411), Language::En);
        assert_eq!(Language::from_langid(0x0407), Language::En);
        assert_eq!(Language::from_langid(0x040C), Language::En);
        assert_eq!(Language::from_langid(0x0804), Language::En);
        assert_eq!(Language::from_langid(0x0000), Language::En);
    }

    #[test]
    fn test_language_setting_override_and_tables() {
        assert_eq!(LanguageSetting::from_str("auto"), LanguageSetting::Auto);
        assert_eq!(LanguageSetting::from_str("ko"), LanguageSetting::Ko);
        assert_eq!(LanguageSetting::from_str("en"), LanguageSetting::En);
        assert_eq!(LanguageSetting::from_str("fr"), LanguageSetting::Auto);

        assert_eq!(LanguageSetting::Ko.resolve(), Language::Ko);
        assert_eq!(LanguageSetting::En.resolve(), Language::En);

        assert_eq!(strings_for(Language::Ko).dlg_title, "ClearTerm 설정");
        assert_eq!(strings_for(Language::En).dlg_title, "ClearTerm Settings");
    }
}
