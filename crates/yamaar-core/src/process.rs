//! Starting helper programs (the encoder, a dialog of the desktop, the file manager).

use std::ffi::OsStr;
use std::process::Command;

/// A command that shows no window of its own. On Windows a console program started by a program without a console gets a new, black
/// console window otherwise, for as long as it runs; everywhere else this is `Command::new`.
pub fn quiet(program: impl AsRef<OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_output_of_a_quiet_program_is_still_read() {
        let mut c = if cfg!(windows) {
            let mut c = super::quiet("cmd");
            c.args(["/C", "echo hello"]);
            c
        } else {
            let mut c = super::quiet("echo");
            c.arg("hello");
            c
        };
        let out = c.output().expect("every system has it");
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hello");
    }
}
