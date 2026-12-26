#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod i18n;
mod input;
mod pty;
mod renderer;
mod settings_dlg;
mod tab;
mod terminal;
mod uia;

use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

fn parse_cli_command() -> Option<String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return None;
    }
    let slice = if args[0] == "--" {
        &args[1..]
    } else {
        &args[..]
    };
    if slice.is_empty() {
        return None;
    }
    Some(slice.join(" "))
}

fn show_fatal_error(title: &str, body: &str) {
    if let Ok(temp) = std::env::var("TEMP") {
        let log_path = std::path::PathBuf::from(temp).join("clearterm_crash.log");
        let _ = std::fs::write(&log_path, format!("{}\n\n{}\n", title, body));
    }
    let wt: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let wb: Vec<u16> = body.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            HWND::default(),
            PCWSTR(wb.as_ptr()),
            PCWSTR(wt.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn main() {
    // Ensure child shells and SSH clients know ClearTerm supports xterm-256color, TrueColor, and OSC titles
    if std::env::var_os("TERM").is_none() {
        std::env::set_var("TERM", "xterm-256color");
    }
    if std::env::var_os("COLORTERM").is_none() {
        std::env::set_var("COLORTERM", "truecolor");
    }

    i18n::init_system_language();

    std::panic::set_hook(Box::new(|info| {
        let s = i18n::tr();
        let msg = format!("{}\n\n{}", s.err_unexpected_prefix, info);
        show_fatal_error(s.err_title, &msg);
    }));

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let initial_cmd = parse_cli_command();
    if let Err(err) = app::run(initial_cmd) {
        let s = i18n::tr();
        let msg = format!("{}\n\n{}", s.err_startup_prefix, err);
        show_fatal_error(s.err_startup_title, &msg);
    }

    unsafe {
        CoUninitialize();
    }
}
