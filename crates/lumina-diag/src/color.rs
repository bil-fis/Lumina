//! ANSI color support for diagnostic rendering.

/// Whether ANSI escape codes should be emitted for diagnostics.
///
/// Honors `NO_COLOR`, `CLICOLOR=0` and `CLICOLOR_FORCE=1`, then falls back to
/// checking whether the output stream is a terminal.
pub fn should_colorize() -> bool {
    if std::env::var_os("NO_COLOR").is_some() {
        return false;
    }
    if std::env::var("CLICOLOR").as_deref() == Ok("0") {
        return false;
    }
    if std::env::var("CLICOLOR_FORCE").as_deref() == Ok("1") {
        return true;
    }
    is_tty()
}

/// Returns true when stdout is attached to a terminal.
pub fn is_tty() -> bool {
    #[cfg(unix)]
    {
        extern "C" {
            fn isatty(fd: i32) -> i32;
        }
        unsafe { isatty(1) == 1 }
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::GetConsoleMode;
        use windows_sys::Win32::System::Console::{GetStdHandle, STD_OUTPUT_HANDLE};
        let handle = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
        let mut mode = 0u32;
        !handle.is_null() && unsafe { GetConsoleMode(handle, &mut mode) } != 0
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

/// Enables Virtual Terminal Processing on Windows consoles so ANSI escape
/// codes render correctly. Safe to call repeatedly; no-op on other platforms.
pub fn enable_vt_mode() {
    #[cfg(windows)]
    {
        use std::sync::OnceLock;
        use windows_sys::Win32::System::Console::{
            GetConsoleMode, SetConsoleMode, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        };
        use windows_sys::Win32::System::Console::{GetStdHandle, STD_OUTPUT_HANDLE};
        static DONE: OnceLock<()> = OnceLock::new();
        DONE.get_or_init(|| {
            let handle = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
            if handle.is_null() {
                return;
            }
            let mut mode = 0u32;
            if unsafe { GetConsoleMode(handle, &mut mode) } != 0 {
                unsafe {
                    SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
                }
            }
        });
    }
    #[cfg(not(windows))]
    {}
}

/// Bold red for `error`.
pub fn error() -> &'static str {
    "\x1b[1;31m"
}

/// Bold yellow for `warning`.
pub fn warning() -> &'static str {
    "\x1b[1;33m"
}

/// Blue for notes.
pub fn note() -> &'static str {
    "\x1b[34m"
}

/// Green for hints and suggestions.
pub fn hint() -> &'static str {
    "\x1b[32m"
}

/// Gray for gutters, arrows and carets.
pub fn muted() -> &'static str {
    "\x1b[90m"
}

/// Reset all attributes.
pub fn reset() -> &'static str {
    "\x1b[0m"
}
