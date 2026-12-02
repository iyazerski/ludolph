//! A GUI app's stderr goes nowhere, so without a file a crash leaves only an
//! OS crash report, with no panic message.

use std::backtrace::Backtrace;
use std::fs::{self, File, OpenOptions};
use std::io::IsTerminal;
use std::path::Path;

use chrono::{SecondsFormat, Utc};

const ROTATE_AT: u64 = 1 << 20;

/// Log panics with a backtrace, and send stderr to `app.log` unless it's a terminal.
pub fn start(state_dir: &Path) {
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        eprintln!(
            "{} thread '{}' {info}\n{}",
            now(),
            thread.name().unwrap_or("<unnamed>"),
            Backtrace::force_capture()
        );
    }));
    if std::io::stderr().is_terminal() {
        return;
    }
    let path = state_dir.join("app.log");
    if fs::metadata(&path).is_ok_and(|m| m.len() > ROTATE_AT) {
        let _ = fs::rename(&path, state_dir.join("app.old.log"));
    }
    // If it can't be opened, there's nowhere to report that.
    if let Ok(file) = OpenOptions::new().create(true).append(true).open(&path) {
        redirect(file);
    }
    eprintln!("{} Piron {} started", now(), crate::VERSION);
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[cfg(unix)]
fn redirect(file: File) {
    use std::os::fd::AsRawFd;
    // SAFETY: both descriptors are open, and dup2 swaps stderr atomically.
    unsafe { libc::dup2(file.as_raw_fd(), libc::STDERR_FILENO) };
}

#[cfg(windows)]
fn redirect(file: File) {
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, SetStdHandle};
    // Rust's stderr keeps the handle from its first write, so this must come before any.
    // SAFETY: the handle is open and stays open for the process's life, as stderr.
    unsafe { SetStdHandle(STD_ERROR_HANDLE, file.into_raw_handle()) };
}
