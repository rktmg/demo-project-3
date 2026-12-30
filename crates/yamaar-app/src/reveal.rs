//! Shows a folder in the system's file manager (the original's `File::revealToUser` for a folder): `xdg-open` on Linux,
//! `open` on macOS, `explorer` on Windows. No crates; the file manager is started and not waited for.
//!
//! STATUS: only the Linux command line is written against a system that has been tried here (and even there no file
//! manager exists in the test machine, so only the "program not found" error path ran). macOS and Windows: WRITTEN, never run.

use std::path::Path;
use std::process::{Command, Stdio};

/// How the application shows a folder (replaced by tests).
pub type FolderOpener = fn(&Path) -> Result<(), String>;

/// The program that shows a folder on this system.
pub fn opener_program() -> &'static str {
    if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    }
}

pub fn open_folder(folder: &Path) -> Result<(), String> {
    Command::new(opener_program())
        .arg(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_child| ())
        .map_err(|e| format!("{} could not be started ({e})", opener_program()))
}
