use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

use crate::i18n::{self, LanguageSetting};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessibilityMode {
    /// Bounded O(viewport) UIA ITextProvider2 + burst-protected TextChanged & TextSelectionChanged events
    /// (Respects screen reader's own dynamic-content auto-reading setting; never force-pushes speech)
    StandardUia,
    /// Bounded O(viewport) UIA ITextProvider2 + Caret/Selection navigation only (no automatic TextChanged events)
    ReviewOnly,
}

impl AccessibilityMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::StandardUia => "standard",
            Self::ReviewOnly => "review_only",
        }
    }

    pub fn display_name(&self) -> &'static str {
        let s = i18n::tr();
        match self {
            Self::StandardUia => s.a11y_standard,
            Self::ReviewOnly => s.a11y_review_only,
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "review_only" | "review" | "legacy" | "quiet" | "caret" => Self::ReviewOnly,
            _ => Self::StandardUia,
        }
    }

    pub fn next(&self) -> Self {
        match self {
            Self::StandardUia => Self::ReviewOnly,
            Self::ReviewOnly => Self::StandardUia,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorThemeId {
    ClassicDark,
    HighContrastBlack,
    HighContrastWhite,
    ClassicLight,
}

impl ColorThemeId {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ClassicDark => "classic_dark",
            Self::HighContrastBlack => "high_contrast_black",
            Self::HighContrastWhite => "high_contrast_white",
            Self::ClassicLight => "classic_light",
        }
    }

    pub fn display_name(&self) -> &'static str {
        let s = i18n::tr();
        match self {
            Self::ClassicDark => s.theme_classic_dark,
            Self::HighContrastBlack => s.theme_hc_black,
            Self::HighContrastWhite => s.theme_hc_white,
            Self::ClassicLight => s.theme_classic_light,
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "high_contrast_black" => Self::HighContrastBlack,
            "high_contrast_white" => Self::HighContrastWhite,
            "classic_light" => Self::ClassicLight,
            _ => Self::ClassicDark,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BellMode {
    Audible,
    Visual,
    Both,
    None,
}

impl BellMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Audible => "audible",
            Self::Visual => "visual",
            Self::Both => "both",
            Self::None => "none",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "visual" => Self::Visual,
            "both" => Self::Both,
            "none" => Self::None,
            _ => Self::Audible,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseOnExit {
    /// Always close tab when shell/command exits (exits ClearTerm when last tab closes)
    Always,
    /// Close automatically only on clean exit (exit code 0); keep open on errors
    OnlyOnCleanExit,
    /// Never close automatically; keep terminal output open until closed manually
    Never,
}

impl CloseOnExit {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::OnlyOnCleanExit => "clean",
            Self::Never => "never",
        }
    }

    pub fn display_name(&self) -> &'static str {
        let s = i18n::tr();
        match self {
            Self::Always => s.exit_always,
            Self::OnlyOnCleanExit => s.exit_clean_only,
            Self::Never => s.exit_never,
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "clean" | "only_on_clean_exit" | "clean_exit" => Self::OnlyOnCleanExit,
            "never" | "keep" | "keep_open" | "false" | "0" => Self::Never,
            _ => Self::Always,
        }
    }

    pub fn should_close(self, exit_code: Option<u32>) -> bool {
        match self {
            Self::Always => true,
            Self::OnlyOnCleanExit => exit_code == Some(0),
            Self::Never => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub default_shell: String,
    pub font_family: String,
    pub font_size: i32,
    pub scrollback_lines: usize,
    pub theme: ColorThemeId,
    pub accessibility_mode: AccessibilityMode,
    pub bell_mode: BellMode,
    pub close_on_exit: CloseOnExit,
    pub language: LanguageSetting,
    pub limit_screen_size: bool,
    pub center_on_screen: bool,
    pub copy_on_select: bool,
    pub right_click_paste: bool,
    pub initial_cols: u16,
    pub initial_rows: u16,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            default_shell: detect_default_shell(),
            font_family: "Consolas".to_string(),
            font_size: 11,
            scrollback_lines: 5000,
            theme: ColorThemeId::ClassicDark,
            accessibility_mode: AccessibilityMode::StandardUia,
            bell_mode: BellMode::Audible,
            close_on_exit: CloseOnExit::Always,
            language: LanguageSetting::Auto,
            limit_screen_size: true,
            center_on_screen: true,
            copy_on_select: false,
            right_click_paste: true,
            initial_cols: 80,
            initial_rows: 24,
        }
    }
}

fn detect_default_shell() -> String {
    // Prefer PowerShell 7 (pwsh) if installed, else Windows PowerShell, else cmd.exe
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let pwsh = dir.join("pwsh.exe");
            if pwsh.is_file() {
                return "pwsh.exe".to_string();
            }
        }
    }
    if let Ok(sys_root) = std::env::var("SystemRoot") {
        let ps = PathBuf::from(&sys_root)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        if ps.is_file() {
            return "powershell.exe".to_string();
        }
    }
    "cmd.exe".to_string()
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|appdata| {
            PathBuf::from(appdata).join("ClearTerm").join("config.ini")
        })
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Self {
        let mut cfg = Self::default();
        let Ok(content) = fs::read_to_string(path) else {
            return cfg;
        };
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') || line.starts_with('[') {
                continue;
            }
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let val = val.trim();
            match key {
                "default_shell" if !val.is_empty() => cfg.default_shell = val.to_string(),
                "font_family" if !val.is_empty() => cfg.font_family = val.to_string(),
                "font_size" => {
                    if let Ok(n) = val.parse::<i32>() {
                        cfg.font_size = n.clamp(7, 48);
                    }
                }
                "scrollback_lines" => {
                    if let Ok(n) = val.parse::<usize>() {
                        cfg.scrollback_lines = n.clamp(100, 100_000);
                    }
                }
                "theme" => cfg.theme = ColorThemeId::from_str(val),
                "accessibility_mode" => cfg.accessibility_mode = AccessibilityMode::from_str(val),
                "bell_mode" => cfg.bell_mode = BellMode::from_str(val),
                "close_on_exit" => cfg.close_on_exit = CloseOnExit::from_str(val),
                "language" => cfg.language = LanguageSetting::from_str(val),
                "limit_screen_size" => cfg.limit_screen_size = val.eq_ignore_ascii_case("true") || val == "1",
                "center_on_screen" => cfg.center_on_screen = val.eq_ignore_ascii_case("true") || val == "1",
                "copy_on_select" => cfg.copy_on_select = val.eq_ignore_ascii_case("true") || val == "1",
                "right_click_paste" => cfg.right_click_paste = val.eq_ignore_ascii_case("true") || val == "1",
                "initial_cols" => {
                    if let Ok(n) = val.parse::<u16>() {
                        cfg.initial_cols = n.clamp(20, 400);
                    }
                }
                "initial_rows" => {
                    if let Ok(n) = val.parse::<u16>() {
                        cfg.initial_rows = n.clamp(5, 200);
                    }
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = Self::config_path() else {
            return Ok(());
        };
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let body = format!(
            "# ClearTerm Configuration\n\
             default_shell={}\n\
             font_family={}\n\
             font_size={}\n\
             scrollback_lines={}\n\
             theme={}\n\
             accessibility_mode={}\n\
             bell_mode={}\n\
             close_on_exit={}\n\
             language={}\n\
             limit_screen_size={}\n\
             center_on_screen={}\n\
             copy_on_select={}\n\
             right_click_paste={}\n\
             initial_cols={}\n\
             initial_rows={}\n",
            self.default_shell,
            self.font_family,
            self.font_size,
            self.scrollback_lines,
            self.theme.as_str(),
            self.accessibility_mode.as_str(),
            self.bell_mode.as_str(),
            self.close_on_exit.as_str(),
            self.language.as_str(),
            self.limit_screen_size,
            self.center_on_screen,
            self.copy_on_select,
            self.right_click_paste,
            self.initial_cols,
            self.initial_rows,
        );
        atomic_write_text(path, &body)
    }
}

fn atomic_write_text(path: &Path, body: &str) -> std::io::Result<()> {
    let mut tmp_name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| std::ffi::OsString::from("config.ini"));
    tmp_name.push(format!(".tmp.{}", std::process::id()));
    let tmp_path = path.with_file_name(tmp_name);

    fs::write(&tmp_path, body)?;

    let src_w: Vec<u16> = tmp_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let dst_w: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let moved = unsafe {
        MoveFileExW(
            PCWSTR(src_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if let Err(err) = moved {
        let _ = fs::remove_file(&tmp_path);
        return Err(std::io::Error::from_raw_os_error(err.code().0));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_atomic_save_and_reload() {
        let dir = std::env::temp_dir().join(format!("clearterm_cfg_test_{}", std::process::id()));
        let path = dir.join("config.ini");
        let mut cfg = AppConfig::default();
        cfg.font_size = 15;
        cfg.scrollback_lines = 12345;
        cfg.initial_cols = 100;
        cfg.initial_rows = 30;
        cfg.limit_screen_size = false;
        cfg.save_to(&path).expect("initial atomic save");

        // Overwrite atomically with updated values
        cfg.font_size = 18;
        cfg.scrollback_lines = 4321;
        cfg.save_to(&path).expect("overwrite atomic save");

        let loaded = AppConfig::load_from(&path);
        assert_eq!(loaded.font_size, 18);
        assert_eq!(loaded.scrollback_lines, 4321);
        assert_eq!(loaded.initial_cols, 100);
        assert_eq!(loaded.initial_rows, 30);
        assert!(!loaded.limit_screen_size);

        let _ = fs::remove_dir_all(&dir);
    }
}
