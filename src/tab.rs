use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;

use crate::pty::PtySession;
use crate::renderer::CellSelection;
use crate::terminal::ViewportSnapshot;

/// Burst-protected accessibility speech state per tab.
/// Prevents Windows Terminal-style long freezes during massive stdout dumps while
/// maintaining PuTTY-grade instant interactive feedback.
pub struct BurstController {
    window_start: Instant,
    bytes_in_window: u64,
    lines_in_window: u64,
    in_burst: bool,
    last_activity: Instant,
    pending_burst_settle: bool,
    last_bytes_seen: u64,
}

impl BurstController {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            window_start: now,
            bytes_in_window: 0,
            lines_in_window: 0,
            in_burst: false,
            last_activity: now,
            pending_burst_settle: false,
            last_bytes_seen: 0,
        }
    }

    /// Record new output activity and return `true` if we are currently in a high-rate burst
    /// (during which per-chunk speech notifications should be suppressed to prevent screen reader freeze).
    pub fn observe(&mut self, total_bytes: u64, scrolled_lines: u64) -> bool {
        let now = Instant::now();
        let delta_bytes = total_bytes.saturating_sub(self.last_bytes_seen);
        self.last_bytes_seen = total_bytes;

        if delta_bytes > 0 || scrolled_lines > 0 {
            self.last_activity = now;
        }

        if now.duration_since(self.window_start) >= Duration::from_millis(250) {
            self.window_start = now;
            self.bytes_in_window = delta_bytes;
            self.lines_in_window = scrolled_lines;
        } else {
            self.bytes_in_window = self.bytes_in_window.saturating_add(delta_bytes);
            self.lines_in_window = self.lines_in_window.saturating_add(scrolled_lines);
        }

        // Enter burst protection if > 16 KB or > 18 scrolled lines in 250ms
        if self.bytes_in_window > 16 * 1024 || self.lines_in_window > 18 {
            self.in_burst = true;
            self.pending_burst_settle = true;
        } else if self.in_burst && now.duration_since(self.last_activity) >= Duration::from_millis(180) {
            self.in_burst = false;
        }

        self.in_burst
    }

    /// Returns true once when a burst has quieted down for >= 180ms so we can emit
    /// one crisp summary of the settled output.
    pub fn take_burst_settled(&mut self) -> bool {
        if self.pending_burst_settle
            && Instant::now().duration_since(self.last_activity) >= Duration::from_millis(180)
        {
            self.in_burst = false;
            self.pending_burst_settle = false;
            return true;
        }
        false
    }

    /// Returns true while burst suppression or settle-wait is still in progress.
    pub fn is_active(&self) -> bool {
        self.in_burst || self.pending_burst_settle
    }

    /// Called on user keypress (e.g. Ctrl+C, typing) to immediately cancel stale burst state.
    pub fn on_user_input(&mut self) {
        self.in_burst = false;
        self.pending_burst_settle = false;
        self.bytes_in_window = 0;
        self.lines_in_window = 0;
        self.window_start = Instant::now();
    }
}

pub struct TabSession {
    pub id: usize,
    pub command_line: String,
    pub pty: PtySession,
    pub display_title: String,
    pub last_tab_label: String,
    pub selection: Option<CellSelection>,
    pub selecting: bool,
    pub last_announced_snapshot: Arc<ViewportSnapshot>,
    pub last_bell_count: u64,
    pub burst: BurstController,
}

/// Derive a clean profile/fallback title from a shell or command line.
/// Passed to `STARTUPINFOW.lpTitle` so Windows ConPTY initializes the console title
/// with a friendly profile name instead of a raw `C:\Windows\System32\...\*.exe` path,
/// while still allowing child shells/programs (PowerShell, ssh, bash, tmux, etc.) to
/// override the title dynamically via `SetConsoleTitleW` or `OSC 0/2`.
pub fn profile_title_for_command(command_line: &str) -> String {
    let trimmed = command_line.trim();
    let exe_token = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else {
        trimmed.split_whitespace().next().unwrap_or("")
    };
    let stem = std::path::Path::new(exe_token)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Shell");

    match stem.to_ascii_lowercase().as_str() {
        "powershell" => "Windows PowerShell".to_string(),
        "pwsh" => "PowerShell".to_string(),
        "cmd" => crate::i18n::tr().profile_cmd.to_string(),
        "wsl" => "WSL".to_string(),
        "ssh" => "SSH".to_string(),
        "" => "Shell".to_string(),
        _ => stem.to_string(),
    }
}

impl TabSession {
    pub fn spawn(
        id: usize,
        command_line: &str,
        cols: u16,
        rows: u16,
        scrollback_lines: usize,
        notify_hwnd: HWND,
    ) -> windows::core::Result<Self> {
        let profile_title = profile_title_for_command(command_line);
        let pty = PtySession::spawn(
            id,
            command_line,
            &profile_title,
            cols,
            rows,
            scrollback_lines,
            notify_hwnd,
        )?;
        let snap = pty.snapshot();

        Ok(Self {
            id,
            command_line: command_line.to_string(),
            pty,
            display_title: profile_title,
            last_tab_label: String::new(),
            selection: None,
            selecting: false,
            last_announced_snapshot: snap,
            last_bell_count: 0,
            burst: BurstController::new(),
        })
    }

    pub fn snapshot(&self) -> Arc<ViewportSnapshot> {
        self.pty.snapshot()
    }

    pub fn title(&self, snap: &ViewportSnapshot) -> String {
        if !snap.title.trim().is_empty() {
            snap.title.clone()
        } else {
            self.display_title.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Language};

    #[test]
    fn test_profile_title_for_command() {
        i18n::set_active_language(Language::En);
        assert_eq!(profile_title_for_command("powershell.exe"), "Windows PowerShell");
        assert_eq!(
            profile_title_for_command(r#""C:\Program Files\PowerShell\7\pwsh.exe" -NoLogo"#),
            "PowerShell"
        );
        assert_eq!(profile_title_for_command("cmd.exe /k dir"), "Command Prompt");
        assert_eq!(profile_title_for_command("wsl.exe"), "WSL");
        assert_eq!(profile_title_for_command("ssh.exe user@host"), "SSH");
        assert_eq!(profile_title_for_command("python.exe script.py"), "python");

        i18n::set_active_language(Language::Ko);
        assert_eq!(profile_title_for_command("cmd.exe"), "명령 프롬프트");
    }
}
