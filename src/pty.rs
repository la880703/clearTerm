use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE, HWND, LPARAM, WPARAM,
};
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::Console::{
    ClosePseudoConsole, CreatePseudoConsole, ResizePseudoConsole, COORD, HPCON,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Pipes::{CreatePipe, PeekNamedPipe};
use windows::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess, GetExitCodeProcess,
    InitializeProcThreadAttributeList, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject, EXTENDED_STARTUPINFO_PRESENT, INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    STARTUPINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::terminal::{Terminal, ViewportSnapshot, VtProcessor};

pub const WM_APP_PTY_UPDATE: u32 = 0x8000 + 101;
pub const WM_APP_PTY_EXIT: u32 = 0x8000 + 102;

/// Resolve the user's home directory (`USERPROFILE`, falling back to `HOMEDRIVE`+`HOMEPATH`, then `HOME`)
/// so new terminal sessions and tabs always start in the user's home folder instead of the program directory.
pub fn resolve_user_home_dir() -> Option<PathBuf> {
    if let Some(up) = std::env::var_os("USERPROFILE") {
        let p = PathBuf::from(up);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let (Some(drive), Some(path)) = (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH"))
    {
        let mut combined = drive;
        combined.push(path);
        let p = PathBuf::from(combined);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let p = PathBuf::from(home);
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

/// Sendable wrapper for Win32 HANDLE
struct SendHandle(HANDLE);
unsafe impl Send for SendHandle {}
unsafe impl Sync for SendHandle {}

impl SendHandle {
    fn close(&mut self) {
        if !self.0.is_invalid() && self.0 .0 != std::ptr::null_mut() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
            self.0 = HANDLE::default();
        }
    }
}

impl Drop for SendHandle {
    fn drop(&mut self) {
        self.close();
    }
}

struct SendHpcon(HPCON);
unsafe impl Send for SendHpcon {}
unsafe impl Sync for SendHpcon {}

impl Drop for SendHpcon {
    fn drop(&mut self) {
        if self.0 .0 != 0 {
            unsafe {
                ClosePseudoConsole(self.0);
            }
            self.0 = HPCON(0);
        }
    }
}

#[derive(Clone, Copy)]
struct SendHwnd(HWND);
unsafe impl Send for SendHwnd {}
unsafe impl Sync for SendHwnd {}

/// Create an anonymous Win32 Job Object configured with `KILL_ON_JOB_CLOSE` so closing a tab
/// or terminating ClearTerm reliably terminates the entire child process tree (no orphan grandchildren).
fn create_kill_on_close_job() -> Option<SendHandle> {
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .is_err()
        {
            let _ = CloseHandle(job);
            return None;
        }
        Some(SendHandle(job))
    }
}

pub struct PtySession {
    hpcon: Arc<Mutex<SendHpcon>>,
    write_pipe: Arc<Mutex<SendHandle>>,
    process_handle: Mutex<SendHandle>,
    job_handle: Mutex<Option<SendHandle>>,
    term: Arc<Mutex<Terminal>>,
    snapshot: Arc<RwLock<Arc<ViewportSnapshot>>>,
    scroll_offset: Arc<AtomicUsize>,
    exited: Arc<AtomicBool>,
    exit_code: Arc<Mutex<Option<u32>>>,
    bytes_received: Arc<AtomicU64>,
    notify_pending: Arc<AtomicBool>,
    reader_thread: Option<JoinHandle<()>>,
    waiter_thread: Option<JoinHandle<()>>,
}

impl PtySession {
    pub fn spawn(
        id: usize,
        command_line: &str,
        initial_title: &str,
        cols: u16,
        rows: u16,
        scrollback_lines: usize,
        notify_hwnd: HWND,
    ) -> windows::core::Result<Self> {
        let mut pty_in_read = HANDLE::default();
        let mut pty_in_write = HANDLE::default();
        let mut pty_out_read = HANDLE::default();
        let mut pty_out_write = HANDLE::default();

        unsafe {
            CreatePipe(&mut pty_in_read, &mut pty_in_write, None, 0)?;
            if let Err(e) = CreatePipe(&mut pty_out_read, &mut pty_out_write, None, 0) {
                let _ = CloseHandle(pty_in_read);
                let _ = CloseHandle(pty_in_write);
                return Err(e);
            }
        }

        let size = COORD {
            X: cols.max(2) as i16,
            Y: rows.max(1) as i16,
        };

        let hpcon = unsafe {
            match CreatePseudoConsole(size, pty_in_read, pty_out_write, 0) {
                Ok(h) => h,
                Err(e) => {
                    let _ = CloseHandle(pty_in_read);
                    let _ = CloseHandle(pty_in_write);
                    let _ = CloseHandle(pty_out_read);
                    let _ = CloseHandle(pty_out_write);
                    return Err(e);
                }
            }
        };

        // Prepare STARTUPINFOEXW with PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE
        let mut attr_size: usize = 0;
        unsafe {
            let _ = InitializeProcThreadAttributeList(
                LPPROC_THREAD_ATTRIBUTE_LIST::default(),
                1,
                0,
                &mut attr_size,
            );
        }
        let mut attr_buf = vec![0u8; attr_size.max(64)];
        let attr_list = LPPROC_THREAD_ATTRIBUTE_LIST(attr_buf.as_mut_ptr() as *mut c_void);

        let mut pi = PROCESS_INFORMATION::default();
        let spawn_res = unsafe {
            InitializeProcThreadAttributeList(attr_list, 1, 0, &mut attr_size)?;
            let upd = UpdateProcThreadAttribute(
                attr_list,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                Some(hpcon.0 as *const c_void),
                std::mem::size_of::<HPCON>(),
                None,
                None,
            );
            if let Err(e) = upd {
                DeleteProcThreadAttributeList(attr_list);
                Err(e)
            } else {
                let mut title_utf16: Vec<u16> = initial_title
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let lp_title = if initial_title.trim().is_empty() {
                    PWSTR::null()
                } else {
                    PWSTR(title_utf16.as_mut_ptr())
                };
                let si = STARTUPINFOEXW {
                    StartupInfo: STARTUPINFOW {
                        cb: std::mem::size_of::<STARTUPINFOEXW>() as u32,
                        dwFlags: STARTF_USESTDHANDLES,
                        lpTitle: lp_title,
                        ..Default::default()
                    },
                    lpAttributeList: attr_list,
                };
                let mut cmd_utf16: Vec<u16> = command_line
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let cwd_utf16: Option<Vec<u16>> = resolve_user_home_dir().map(|dir| {
                    dir.as_os_str()
                        .encode_wide()
                        .chain(std::iter::once(0))
                        .collect()
                });
                let lp_current_dir = match &cwd_utf16 {
                    Some(buf) => PCWSTR(buf.as_ptr()),
                    None => PCWSTR::null(),
                };

                let res = CreateProcessW(
                    PCWSTR::null(),
                    PWSTR(cmd_utf16.as_mut_ptr()),
                    None,
                    None,
                    false,
                    EXTENDED_STARTUPINFO_PRESENT,
                    None,
                    lp_current_dir,
                    &si.StartupInfo,
                    &mut pi,
                );
                DeleteProcThreadAttributeList(attr_list);
                res
            }
        };

        // Close child-side pipe ends in parent immediately so EOF works reliably
        unsafe {
            let _ = CloseHandle(pty_in_read);
            let _ = CloseHandle(pty_out_write);
        }

        if let Err(e) = spawn_res {
            unsafe {
                ClosePseudoConsole(hpcon);
                let _ = CloseHandle(pty_in_write);
                let _ = CloseHandle(pty_out_read);
            }
            return Err(e);
        }

        unsafe {
            let _ = CloseHandle(pi.hThread);
        }

        // Attach child process to a KILL_ON_JOB_CLOSE Job Object so the entire process tree
        // (e.g., ssh/cmd/node/python grandchildren) is cleanly terminated when the tab closes.
        let job_handle = create_kill_on_close_job().and_then(|job| {
            let assigned = unsafe { AssignProcessToJobObject(job.0, pi.hProcess).is_ok() };
            if assigned {
                Some(job)
            } else {
                None
            }
        });

        let term = Terminal::new(cols as usize, rows as usize, scrollback_lines);
        let initial_snap = Arc::new(ViewportSnapshot::from_terminal(&term, 0));

        let term_arc = Arc::new(Mutex::new(term));
        let snapshot_arc = Arc::new(RwLock::new(initial_snap));
        let hpcon_arc = Arc::new(Mutex::new(SendHpcon(hpcon)));
        let write_pipe = Arc::new(Mutex::new(SendHandle(pty_in_write)));
        let read_pipe = SendHandle(pty_out_read);
        let scroll_offset = Arc::new(AtomicUsize::new(0));
        let exited = Arc::new(AtomicBool::new(false));
        let exit_code = Arc::new(Mutex::new(None));
        let bytes_received = Arc::new(AtomicU64::new(0));
        let notify_pending = Arc::new(AtomicBool::new(false));

        // Duplicate process handle so the waiter thread can wait on exit independently
        let mut wait_proc_handle = HANDLE::default();
        let dup_ok = unsafe {
            let cur = GetCurrentProcess();
            DuplicateHandle(
                cur,
                pi.hProcess,
                cur,
                &mut wait_proc_handle,
                0,
                false,
                DUPLICATE_SAME_ACCESS,
            )
            .is_ok()
        };

        let waiter_thread = if dup_ok {
            let w_handle = SendHandle(wait_proc_handle);
            let w_hpcon = Arc::clone(&hpcon_arc);
            let w_exit_code = Arc::clone(&exit_code);
            let w_exited = Arc::clone(&exited);
            thread::Builder::new()
                .name(format!("pty-waiter-{}", id))
                .spawn(move || {
                    let w_handle = w_handle;
                    unsafe {
                        let _ = WaitForSingleObject(w_handle.0, INFINITE);
                        let mut code: u32 = 0;
                        if GetExitCodeProcess(w_handle.0, &mut code).is_ok() {
                            *w_exit_code.lock().unwrap_or_else(|e| e.into_inner()) = Some(code);
                        }
                    }
                    // Give ConPTY a brief moment to flush final output bytes before closing pseudoconsole
                    thread::sleep(Duration::from_millis(60));
                    if !w_exited.load(Ordering::Acquire) {
                        if let Ok(mut hp) = w_hpcon.lock() {
                            if hp.0 .0 != 0 {
                                unsafe {
                                    ClosePseudoConsole(hp.0);
                                }
                                hp.0 = HPCON(0);
                            }
                        }
                    }
                })
                .ok()
        } else {
            None
        };

        let t_term = Arc::clone(&term_arc);
        let t_snap = Arc::clone(&snapshot_arc);
        let t_write = Arc::clone(&write_pipe);
        let t_scroll = Arc::clone(&scroll_offset);
        let t_exited = Arc::clone(&exited);
        let t_bytes = Arc::clone(&bytes_received);
        let t_notify = Arc::clone(&notify_pending);
        let send_hwnd = SendHwnd(notify_hwnd);

        let reader_thread = thread::Builder::new()
            .name(format!("pty-reader-{}", id))
            .spawn(move || {
                pty_reader_loop(
                    id,
                    read_pipe,
                    t_write,
                    t_term,
                    t_snap,
                    t_scroll,
                    t_exited,
                    t_bytes,
                    t_notify,
                    send_hwnd,
                );
            })
            .ok();

        Ok(Self {
            hpcon: hpcon_arc,
            write_pipe,
            process_handle: Mutex::new(SendHandle(pi.hProcess)),
            job_handle: Mutex::new(job_handle),
            term: term_arc,
            snapshot: snapshot_arc,
            scroll_offset,
            exited,
            exit_code,
            bytes_received,
            notify_pending,
            reader_thread,
            waiter_thread,
        })
    }

    /// Non-blocking snapshot access for UI paint and UIA COM queries (nanoseconds!)
    pub fn snapshot(&self) -> Arc<ViewportSnapshot> {
        self.snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn clear_notify_flag(&self) {
        self.notify_pending.store(false, Ordering::Release);
    }

    pub fn bytes_received(&self) -> u64 {
        self.bytes_received.load(Ordering::Relaxed)
    }

    pub fn is_exited(&self) -> bool {
        self.exited.load(Ordering::Acquire)
    }

    pub fn exit_code(&self) -> Option<u32> {
        *self.exit_code.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Inject a local status message directly into the terminal screen (e.g. exit banner when kept open).
    pub fn append_local_message(&self, text: &str) {
        let mut t = self.term.lock().unwrap_or_else(|e| e.into_inner());
        let mut proc = VtProcessor::new();
        proc.advance(&mut t, text.as_bytes());
        self.scroll_offset.store(0, Ordering::Release);
        let snap = Arc::new(ViewportSnapshot::from_terminal(&t, 0));
        *self.snapshot.write().unwrap_or_else(|e| e.into_inner()) = snap;
    }

    /// Dynamically update maximum scrollback lines on a running tab and trim excess history.
    pub fn set_max_scrollback(&self, max_scrollback: usize) {
        let mut t = self.term.lock().unwrap_or_else(|e| e.into_inner());
        t.set_max_scrollback(max_scrollback);
        let cur_off = self.scroll_offset.load(Ordering::Acquire);
        let clamped_off = cur_off.min(t.scrollback_len());
        self.scroll_offset.store(clamped_off, Ordering::Release);
        let snap = Arc::new(ViewportSnapshot::from_terminal(&t, clamped_off));
        *self.snapshot.write().unwrap_or_else(|e| e.into_inner()) = snap;
    }

    /// Write raw bytes to ConPTY input pipe (never blocked by PTY output parsing!)
    pub fn write_input(&self, data: &[u8]) {
        if data.is_empty() || self.is_exited() {
            return;
        }
        // Auto-snap back to live bottom when typing
        if self.scroll_offset.swap(0, Ordering::AcqRel) != 0 {
            self.rebuild_snapshot_now();
        }
        if let Ok(guard) = self.write_pipe.lock() {
            if !guard.0.is_invalid() && guard.0 .0 != std::ptr::null_mut() {
                let mut written = 0u32;
                let mut offset = 0usize;
                while offset < data.len() {
                    let ok = unsafe {
                        WriteFile(
                            guard.0,
                            Some(&data[offset..]),
                            Some(&mut written),
                            None,
                        )
                    };
                    if ok.is_err() || written == 0 {
                        break;
                    }
                    offset += written as usize;
                }
            }
        }
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let cols = cols.max(2);
        let rows = rows.max(1);
        if let Ok(mut t) = self.term.lock() {
            if t.cols == cols as usize && t.rows == rows as usize {
                return;
            }
            t.resize(cols as usize, rows as usize);
            let off = self.scroll_offset.load(Ordering::Acquire);
            let snap = Arc::new(ViewportSnapshot::from_terminal(&t, off));
            *self.snapshot.write().unwrap() = snap;
        }
        if let Ok(hp) = self.hpcon.lock() {
            if hp.0 .0 != 0 {
                let coord = COORD {
                    X: cols as i16,
                    Y: rows as i16,
                };
                unsafe {
                    let _ = ResizePseudoConsole(hp.0, coord);
                }
            }
        }
    }

    pub fn scroll_by(&self, delta_lines: isize) {
        let snap = self.snapshot();
        if snap.is_alt_screen {
            return;
        }
        let max_sb = snap.scrollback_len;
        let cur = self.scroll_offset.load(Ordering::Acquire) as isize;
        let next = (cur + delta_lines).clamp(0, max_sb as isize) as usize;
        if next != cur as usize {
            self.scroll_offset.store(next, Ordering::Release);
            self.rebuild_snapshot_now();
        }
    }

    pub fn scroll_to_offset(&self, offset: usize) {
        let snap = self.snapshot();
        if snap.is_alt_screen {
            return;
        }
        let next = offset.min(snap.scrollback_len);
        if self.scroll_offset.swap(next, Ordering::AcqRel) != next {
            self.rebuild_snapshot_now();
        }
    }

    pub fn reset_terminal(&self) {
        if let Ok(mut t) = self.term.lock() {
            t.reset();
            self.scroll_offset.store(0, Ordering::Release);
            let snap = Arc::new(ViewportSnapshot::from_terminal(&t, 0));
            *self.snapshot.write().unwrap() = snap;
        }
    }

    pub fn clear_scrollback(&self) {
        if let Ok(mut t) = self.term.lock() {
            t.scrollback.clear();
            self.scroll_offset.store(0, Ordering::Release);
            let snap = Arc::new(ViewportSnapshot::from_terminal(&t, 0));
            *self.snapshot.write().unwrap() = snap;
        }
    }

    fn rebuild_snapshot_now(&self) {
        if let Ok(t) = self.term.lock() {
            let off = self.scroll_offset.load(Ordering::Acquire);
            let snap = Arc::new(ViewportSnapshot::from_terminal(&t, off));
            *self.snapshot.write().unwrap() = snap;
        }
    }

    pub fn shutdown(&mut self) {
        self.exited.store(true, Ordering::Release);
        // Closing the KILL_ON_JOB_CLOSE job object terminates the entire child process tree
        if let Ok(mut job) = self.job_handle.lock() {
            job.take();
        }
        if let Ok(proc_h) = self.process_handle.lock() {
            if !proc_h.0.is_invalid() && proc_h.0 .0 != std::ptr::null_mut() {
                unsafe {
                    let _ = TerminateProcess(proc_h.0, 0);
                }
            }
        }
        if let Ok(mut hp) = self.hpcon.lock() {
            if hp.0 .0 != 0 {
                unsafe {
                    ClosePseudoConsole(hp.0);
                }
                hp.0 = HPCON(0);
            }
        }
        if let Ok(mut wp) = self.write_pipe.lock() {
            wp.close();
        }
        if let Some(handle) = self.reader_thread.take() {
            // Detach or briefly wait so closing a tab never freezes UI
            let _ = handle;
        }
        if let Some(handle) = self.waiter_thread.take() {
            let _ = handle;
        }
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[allow(clippy::too_many_arguments)]
fn pty_reader_loop(
    tab_id: usize,
    read_pipe: SendHandle,
    write_pipe: Arc<Mutex<SendHandle>>,
    term: Arc<Mutex<Terminal>>,
    snapshot: Arc<RwLock<Arc<ViewportSnapshot>>>,
    scroll_offset: Arc<AtomicUsize>,
    exited: Arc<AtomicBool>,
    bytes_received: Arc<AtomicU64>,
    notify_pending: Arc<AtomicBool>,
    notify_hwnd: SendHwnd,
) {
    let mut buf = [0u8; 16384];
    let mut processor = VtProcessor::new();
    let mut last_publish = Instant::now() - Duration::from_millis(100);
    let mut sync_started: Option<Instant> = None;

    loop {
        let mut bytes_read: u32 = 0;
        let read_res = unsafe {
            ReadFile(
                read_pipe.0,
                Some(&mut buf),
                Some(&mut bytes_read),
                None,
            )
        };
        if read_res.is_err() || bytes_read == 0 {
            break;
        }

        let n = bytes_read as usize;
        bytes_received.fetch_add(n as u64, Ordering::Relaxed);

        // Parse chunk under short lock; collect any DSR/DA responses
        let (responses, in_sync_output) = {
            let mut t = term.lock().unwrap_or_else(|e| e.into_inner());
            let prev_scroll = t.total_scroll_count;
            processor.advance(&mut t, &buf[..n]);
            let scrolled = t.total_scroll_count.saturating_sub(prev_scroll) as usize;
            // Keep scrollback viewport pinned if user scrolled up
            let cur_off = scroll_offset.load(Ordering::Relaxed);
            if cur_off > 0 && scrolled > 0 {
                let new_off = (cur_off + scrolled).min(t.scrollback_len());
                scroll_offset.store(new_off, Ordering::Relaxed);
            }
            (t.take_responses(), t.modes.synchronized_output)
        };

        // Write VT query responses (e.g., cursor position report CSI 6 n) back to ConPTY
        if !responses.is_empty() {
            if let Ok(wp) = write_pipe.lock() {
                if !wp.0.is_invalid() && wp.0 .0 != std::ptr::null_mut() {
                    for resp in responses {
                        let mut written = 0u32;
                        let _ = unsafe { WriteFile(wp.0, Some(&resp), Some(&mut written), None) };
                    }
                }
            }
        }

        // Check if more data is already queued in the pipe (burst detection!)
        let mut avail: u32 = 0;
        let more_queued = unsafe {
            PeekNamedPipe(read_pipe.0, None, 0, None, Some(&mut avail), None).is_ok() && avail > 0
        };

        let now = Instant::now();
        let sync_hold = if in_sync_output {
            let start = *sync_started.get_or_insert(now);
            now.duration_since(start) < Duration::from_millis(100)
        } else {
            sync_started = None;
            false
        };

        // Publish immediately if pipe is drained (PuTTY <0.5ms interactive feel!),
        // or at most every 16ms during continuous high-throughput floods!
        let should_publish = !sync_hold
            && (!more_queued || now.duration_since(last_publish) >= Duration::from_millis(16));

        if should_publish {
            let new_snap = {
                let t = term.lock().unwrap_or_else(|e| e.into_inner());
                let off = scroll_offset.load(Ordering::Acquire);
                Arc::new(ViewportSnapshot::from_terminal(&t, off))
            };
            *snapshot.write().unwrap_or_else(|e| e.into_inner()) = new_snap;
            last_publish = now;

            // Coalesce WM_APP_PTY_UPDATE messages so we never flood the Win32 message queue!
            if !notify_pending.swap(true, Ordering::AcqRel) && notify_hwnd.0 .0 != std::ptr::null_mut()
            {
                unsafe {
                    let _ = PostMessageW(
                        notify_hwnd.0,
                        WM_APP_PTY_UPDATE,
                        WPARAM(tab_id),
                        LPARAM(0),
                    );
                }
            }
        }
    }

    // Final publish before signaling exit
    {
        let t = term.lock().unwrap_or_else(|e| e.into_inner());
        let off = scroll_offset.load(Ordering::Acquire);
        let new_snap = Arc::new(ViewportSnapshot::from_terminal(&t, off));
        *snapshot.write().unwrap_or_else(|e| e.into_inner()) = new_snap;
    }
    let already_shutdown = exited.swap(true, Ordering::AcqRel);
    if !already_shutdown && notify_hwnd.0 .0 != std::ptr::null_mut() {
        unsafe {
            let _ = PostMessageW(
                notify_hwnd.0,
                WM_APP_PTY_EXIT,
                WPARAM(tab_id),
                LPARAM(0),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_real_conpty_cmd_echo_roundtrip() {
        let mut pty = PtySession::spawn(
            1,
            "cmd.exe /c echo CLEARTERM_CONPTY_OK",
            "Command Prompt",
            80,
            24,
            100,
            HWND::default(),
        )
        .expect("ConPTY spawn failed");

        let start = Instant::now();
        let mut found = false;
        while start.elapsed() < Duration::from_secs(5) {
            let snap = pty.snapshot();
            if snap.row_strings.iter().any(|l| l.contains("CLEARTERM_CONPTY_OK")) {
                found = true;
                break;
            }
            if pty.is_exited() {
                let snap_final = pty.snapshot();
                if snap_final
                    .row_strings
                    .iter()
                    .any(|l| l.contains("CLEARTERM_CONPTY_OK"))
                {
                    found = true;
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        pty.shutdown();
        assert!(found, "Expected ConPTY output CLEARTERM_CONPTY_OK");
    }

    #[test]
    fn test_conpty_auto_detects_exit_and_exit_code() {
        let mut pty = PtySession::spawn(
            2,
            "cmd.exe /c exit 7",
            "Command Prompt",
            80,
            24,
            100,
            HWND::default(),
        )
        .expect("ConPTY spawn failed");

        let start = Instant::now();
        while !pty.is_exited() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(pty.is_exited(), "PtySession must auto-detect process exit");
        assert_eq!(pty.exit_code(), Some(7));
        pty.shutdown();

        use crate::config::CloseOnExit;
        assert!(CloseOnExit::Always.should_close(Some(0)));
        assert!(CloseOnExit::Always.should_close(Some(7)));
        assert!(CloseOnExit::OnlyOnCleanExit.should_close(Some(0)));
        assert!(!CloseOnExit::OnlyOnCleanExit.should_close(Some(7)));
        assert!(!CloseOnExit::Never.should_close(Some(0)));
    }

    #[test]
    fn test_conpty_starts_in_user_home_directory() {
        let home = resolve_user_home_dir().expect("User home directory must resolve on Windows");
        let expected = home.to_string_lossy().to_ascii_lowercase();

        let mut pty = PtySession::spawn(
            3,
            "cmd.exe /c cd",
            "Command Prompt",
            120,
            24,
            100,
            HWND::default(),
        )
        .expect("ConPTY spawn failed");

        let start = Instant::now();
        let mut matched = false;
        while start.elapsed() < Duration::from_secs(5) {
            let snap = pty.snapshot();
            if snap
                .row_strings
                .iter()
                .any(|l| l.trim().to_ascii_lowercase() == expected)
            {
                matched = true;
                break;
            }
            if pty.is_exited() {
                let snap_final = pty.snapshot();
                if snap_final
                    .row_strings
                    .iter()
                    .any(|l| l.trim().to_ascii_lowercase() == expected)
                {
                    matched = true;
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        pty.shutdown();
        assert!(
            matched,
            "Expected ConPTY initial working directory to be user home '{}'",
            home.display()
        );
    }
}
