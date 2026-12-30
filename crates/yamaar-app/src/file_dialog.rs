//! Native file / folder dialogs run on their own thread so the window never blocks, through the program each desktop has:
//! Linux `zenity` / `kdialog`, macOS `osascript` (choose file / folder). Windows shows its own dialog
//! (`yamaar_window::win32_dialog`); `powershell` (System.Windows.Forms dialogs) stands in where that fails.
//! Used by the sidebar: Projects (Open, Save As), Render (destination Browse...) and Plugin management (add a folder).
//! VERIFICATION: the command lines for every platform are unit tested as text on Linux. The Windows dialog was opened, answered and
//! cancelled under Wine only. No dialog was opened on a real desktop, and macOS was not run at all.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

/// What the dialog asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Folder,
    /// An existing file with this extension (without the dot).
    OpenFile(&'static str),
    /// An existing audio file the engine can read (WAV, AIFF, FLAC).
    OpenAudio,
    /// A new file name with this extension; `String` is the suggested file name.
    SaveFile(&'static str, String),
}

/// Text inside a PowerShell single-quoted string.
fn ps_quote(t: &str) -> String {
    t.replace('\'', "''")
}

/// Text inside an AppleScript double-quoted string.
fn as_quote(t: &str) -> String {
    t.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Windows: a script that shows the standard dialog and prints the chosen path (nothing when cancelled).
pub fn powershell_script(kind: &Kind, title: &str) -> String {
    let t = ps_quote(title);
    let head = "[Console]::OutputEncoding=[Text.Encoding]::UTF8;Add-Type -AssemblyName System.Windows.Forms;";
    match kind {
        Kind::Folder => format!(
            "{head}$d=New-Object System.Windows.Forms.FolderBrowserDialog;$d.Description='{t}';\
             if($d.ShowDialog() -eq 'OK'){{[Console]::Out.Write($d.SelectedPath)}}"
        ),
        Kind::OpenFile(ext) => format!(
            "{head}$d=New-Object System.Windows.Forms.OpenFileDialog;$d.Title='{t}';$d.Filter='*.{e}|*.{e}';\
             if($d.ShowDialog() -eq 'OK'){{[Console]::Out.Write($d.FileName)}}",
            e = ps_quote(ext)
        ),
        Kind::OpenAudio => format!(
            "{head}$d=New-Object System.Windows.Forms.OpenFileDialog;$d.Title='{t}';\
             $d.Filter='Audio files|*.wav;*.aif;*.aiff;*.flac|All files|*.*';\
             if($d.ShowDialog() -eq 'OK'){{[Console]::Out.Write($d.FileName)}}"
        ),
        Kind::SaveFile(ext, name) => format!(
            "{head}$d=New-Object System.Windows.Forms.SaveFileDialog;$d.Title='{t}';$d.Filter='*.{e}|*.{e}';\
             $d.FileName='{n}.{e}';$d.OverwritePrompt=$true;\
             if($d.ShowDialog() -eq 'OK'){{[Console]::Out.Write($d.FileName)}}",
            e = ps_quote(ext),
            n = ps_quote(name)
        ),
    }
}

/// macOS: an AppleScript expression that gives the chosen POSIX path (the script fails with status 1 when cancelled).
pub fn applescript(kind: &Kind, title: &str) -> String {
    let t = as_quote(title);
    match kind {
        Kind::Folder => format!("POSIX path of (choose folder with prompt \"{t}\")"),
        Kind::OpenFile(ext) => format!(
            "POSIX path of (choose file with prompt \"{t}\" of type {{\"{}\"}})",
            as_quote(ext)
        ),
        Kind::OpenAudio => format!(
            "POSIX path of (choose file with prompt \"{t}\" of type {{\"wav\", \"aif\", \"aiff\", \"flac\"}})"
        ),
        Kind::SaveFile(ext, name) => format!(
            "POSIX path of (choose file name with prompt \"{t}\" default name \"{}.{}\")",
            as_quote(name),
            as_quote(ext)
        ),
    }
}

/// The program and arguments that make it print the chosen path, found on `path` (the `PATH` list), for this computer.
pub fn command(kind: &Kind, title: &str, path: &std::ffi::OsStr) -> Option<(PathBuf, Vec<String>)> {
    command_for(std::env::consts::OS, kind, title, path)
}

/// Same, for a named operating system ("linux", "windows", "macos"); anything else is treated like Linux.
pub fn command_for(
    os: &str,
    kind: &Kind,
    title: &str,
    path: &std::ffi::OsStr,
) -> Option<(PathBuf, Vec<String>)> {
    let find = |names: &[&str]| -> Option<PathBuf> {
        std::env::split_paths(path)
            .find_map(|dir| names.iter().map(|n| dir.join(n)).find(|exe| exe.is_file()))
    };
    match os {
        "windows" => {
            let exe = find(&["powershell.exe", "powershell", "pwsh.exe", "pwsh"])?;
            Some((
                exe,
                vec![
                    "-NoProfile".into(),
                    "-NonInteractive".into(),
                    "-STA".into(),
                    "-Command".into(),
                    powershell_script(kind, title),
                ],
            ))
        }
        "macos" => {
            let exe = find(&["osascript"])?;
            Some((exe, vec!["-e".into(), applescript(kind, title)]))
        }
        _ => linux_command(kind, title, path),
    }
}

fn linux_command(
    kind: &Kind,
    title: &str,
    path: &std::ffi::OsStr,
) -> Option<(PathBuf, Vec<String>)> {
    let zenity: Vec<String> = match kind {
        Kind::Folder => vec![
            "--file-selection".into(),
            "--directory".into(),
            format!("--title={title}"),
        ],
        Kind::OpenFile(ext) => vec![
            "--file-selection".into(),
            format!("--title={title}"),
            format!("--file-filter=*.{ext}"),
        ],
        Kind::OpenAudio => vec![
            "--file-selection".into(),
            format!("--title={title}"),
            "--file-filter=Audio files | *.wav *.aif *.aiff *.flac".into(),
        ],
        Kind::SaveFile(ext, name) => vec![
            "--file-selection".into(),
            "--save".into(),
            "--confirm-overwrite".into(),
            format!("--title={title}"),
            format!("--filename={name}.{ext}"),
        ],
    };
    let kdialog: Vec<String> = match kind {
        Kind::Folder => vec![
            "--getexistingdirectory".into(),
            ".".into(),
            "--title".into(),
            title.into(),
        ],
        Kind::OpenFile(ext) => vec![
            "--getopenfilename".into(),
            ".".into(),
            format!("*.{ext}"),
            "--title".into(),
            title.into(),
        ],
        Kind::OpenAudio => vec![
            "--getopenfilename".into(),
            ".".into(),
            "*.wav *.aif *.aiff *.flac".into(),
            "--title".into(),
            title.into(),
        ],
        Kind::SaveFile(ext, name) => vec![
            "--getsavefilename".into(),
            format!("{name}.{ext}"),
            format!("*.{ext}"),
            "--title".into(),
            title.into(),
        ],
    };
    for dir in std::env::split_paths(path) {
        for (name, args) in [("zenity", &zenity), ("kdialog", &kdialog)] {
            let exe = dir.join(name);
            if exe.is_file() {
                return Some((exe, args.clone()));
            }
        }
    }
    None
}

/// An open dialog. `poll` gives the answer once: `Ok(None)` = cancelled.
pub struct FileDialog {
    rx: Receiver<Result<Option<PathBuf>, String>>,
}

pub const NO_DIALOG: &str =
    "No file dialog program was found (looked for zenity and kdialog on Linux, powershell on Windows, osascript on macOS); use the typed path or a recent project instead.";

impl FileDialog {
    pub fn start(kind: &Kind, title: &str) -> Result<FileDialog, String> {
        #[cfg(windows)]
        return FileDialog::start_native(kind, title);
        #[cfg(not(windows))]
        FileDialog::start_program(kind, title)
    }

    /// The program of the desktop.
    fn start_program(kind: &Kind, title: &str) -> Result<FileDialog, String> {
        let (exe, args) = std::env::var_os("PATH")
            .and_then(|p| command(kind, title, &p))
            .ok_or(NO_DIALOG)?;
        FileDialog::start_with(exe, args)
    }

    /// Windows: the system's own dialog, in front of the window that asks. PowerShell only when that cannot be shown.
    #[cfg(windows)]
    fn start_native(kind: &Kind, title: &str) -> Result<FileDialog, String> {
        use yamaar_window::win32_dialog::{ask, Ask, Owner};
        let (tx, rx) = channel();
        let (kind, title, owner) = (kind.clone(), title.to_string(), Owner::active());
        std::thread::Builder::new()
            .name("file-dialog".into())
            .spawn(move || {
                let of = |ext: &str| (format!("{} files", ext.to_uppercase()), format!("*.{ext}"));
                let answer = match &kind {
                    Kind::Folder => ask(owner, &title, Ask::Folder),
                    Kind::OpenFile(ext) => {
                        let (name, patterns) = of(ext);
                        let (name, patterns) = (&name, &patterns);
                        ask(owner, &title, Ask::Open { name, patterns })
                    }
                    Kind::OpenAudio => {
                        let (name, patterns) = ("Audio files", "*.wav;*.aif;*.aiff;*.flac");
                        ask(owner, &title, Ask::Open { name, patterns })
                    }
                    Kind::SaveFile(extension, file_name) => {
                        let (name, _) = of(extension);
                        let what = Ask::Save {
                            name: &name,
                            extension,
                            file_name: &format!("{file_name}.{extension}"),
                        };
                        ask(owner, &title, what)
                    }
                };
                let _ = tx.send(answer.or_else(|why| {
                    let other = FileDialog::start_program(&kind, &title)
                        .map_err(|_| format!("The file dialog failed: {why}"))?;
                    other.rx.recv().unwrap_or(Ok(None))
                }));
            })
            .map_err(|e| format!("Could not start the file dialog: {e}"))?;
        Ok(FileDialog { rx })
    }

    /// A dialog that was answered already (tests).
    pub fn answered(answer: Result<Option<PathBuf>, String>) -> FileDialog {
        let (tx, rx) = channel();
        let _ = tx.send(answer);
        FileDialog { rx }
    }

    pub fn start_with(exe: PathBuf, args: Vec<String>) -> Result<FileDialog, String> {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("file-dialog".into())
            .spawn(move || {
                let out = yamaar_core::process::quiet(&exe)
                    .args(&args)
                    .stdin(std::process::Stdio::null())
                    .stderr(std::process::Stdio::piped())
                    .output();
                let _ = tx.send(match out {
                    Err(e) => Err(format!("Could not start the file dialog: {e}")),
                    // cancelled: the programs exit with 1 and print nothing (osascript: status 1 "User canceled")
                    Ok(o) if o.status.code() == Some(1) => Ok(None),
                    // any other failure (no display, broken program) is reported, not mistaken for a cancel
                    Ok(o) if !o.status.success() => {
                        let why = String::from_utf8_lossy(&o.stderr);
                        let why = why
                            .lines()
                            .find(|l| !l.trim().is_empty())
                            .unwrap_or("it ended without an answer");
                        Err(format!("The file dialog failed: {}", why.trim()))
                    }
                    Ok(o) => {
                        let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
                        Ok((!t.is_empty()).then(|| PathBuf::from(t)))
                    }
                });
            })
            .map_err(|e| format!("Could not start the file dialog: {e}"))?;
        Ok(FileDialog { rx })
    }

    /// `None`: still open.
    pub fn poll(&self) -> Option<Result<Option<PathBuf>, String>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Ok(None)),
        }
    }
}

#[cfg(all(test, unix))] // the tests use Unix file permissions (CR-2: not built on Windows)
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("yamaar-fd-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn script(dir: &std::path::Path, body: &str) -> PathBuf {
        let p = dir.join("dlg.sh");
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }
    fn wait(d: &FileDialog) -> Result<Option<PathBuf>, String> {
        for _ in 0..400 {
            if let Some(r) = d.poll() {
                return r;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the dialog never answered");
    }

    #[test]
    fn the_program_and_its_arguments_follow_the_kind_and_nothing_is_invented_when_absent() {
        let bin = temp("bin");
        assert!(command(&Kind::Folder, "t", bin.as_os_str()).is_none());
        let z = bin.join("zenity");
        std::fs::write(&z, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&z, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (exe, a) = command(&Kind::Folder, "Pick", bin.as_os_str()).unwrap();
        assert_eq!(exe, z);
        assert!(a.contains(&"--directory".to_string()) && a.contains(&"--title=Pick".to_string()));
        let (_, a) = command(&Kind::OpenFile("yamaarproject"), "t", bin.as_os_str()).unwrap();
        assert!(a.contains(&"--file-filter=*.yamaarproject".to_string()));
        let (_, a) = command(
            &Kind::SaveFile("yamaarproject", "Song".into()),
            "t",
            bin.as_os_str(),
        )
        .unwrap();
        assert!(
            a.contains(&"--save".to_string())
                && a.contains(&"--filename=Song.yamaarproject".to_string())
        );
        let _ = std::fs::remove_dir_all(&bin);
    }

    #[test]
    fn windows_and_macos_command_lines_are_built_and_quoted_without_running_anything() {
        let bin = temp("os");
        // nothing found: nothing invented
        assert!(command_for("windows", &Kind::Folder, "t", bin.as_os_str()).is_none());
        assert!(command_for("macos", &Kind::Folder, "t", bin.as_os_str()).is_none());
        for n in ["powershell.exe", "osascript"] {
            std::fs::write(bin.join(n), "").unwrap();
        }
        let (exe, a) = command_for(
            "windows",
            &Kind::SaveFile("yamaarproject", "Bob's Song".into()),
            "It's",
            bin.as_os_str(),
        )
        .unwrap();
        assert!(exe.ends_with("powershell.exe") && a.contains(&"-STA".to_string()));
        let script = a.last().unwrap();
        assert!(
            script.contains("SaveFileDialog") && script.contains("$d.Title='It''s'"),
            "{script}"
        );
        assert!(script.contains("Bob''s Song.yamaarproject"), "{script}");
        assert!(powershell_script(&Kind::Folder, "x").contains("FolderBrowserDialog"));
        assert!(powershell_script(&Kind::OpenFile("wav"), "x").contains("OpenFileDialog"));
        let (exe, a) =
            command_for("macos", &Kind::Folder, "Pick \"one\"", bin.as_os_str()).unwrap();
        assert!(exe.ends_with("osascript") && a[0] == "-e");
        assert_eq!(
            a[1],
            "POSIX path of (choose folder with prompt \"Pick \\\"one\\\"\")"
        );
        assert!(applescript(&Kind::OpenFile("yamaarproject"), "t")
            .contains("of type {\"yamaarproject\"}"));
        assert!(applescript(&Kind::SaveFile("wav", "Mix".into()), "t")
            .contains("default name \"Mix.wav\""));
        // this machine's own choice follows the OS it runs on
        assert_eq!(
            command(&Kind::Folder, "t", bin.as_os_str()).is_some(),
            std::env::consts::OS != "linux"
        );
        let _ = std::fs::remove_dir_all(&bin);
    }

    #[test]
    fn a_chosen_path_comes_back_and_a_cancel_or_a_missing_program_is_reported() {
        let dir = temp("run");
        let ok = script(&dir, "echo /tmp/chosen.yamaarproject");
        assert_eq!(
            wait(&FileDialog::start_with(ok, vec![]).unwrap()).unwrap(),
            Some(PathBuf::from("/tmp/chosen.yamaarproject"))
        );
        let cancel = script(&dir, "exit 1");
        assert_eq!(
            wait(&FileDialog::start_with(cancel, vec![]).unwrap()).unwrap(),
            None
        );
        let broken = script(&dir, "echo 'cannot open display' >&2; exit 255");
        let e = wait(&FileDialog::start_with(broken, vec![]).unwrap()).unwrap_err();
        assert!(e.contains("cannot open display"), "{e}");
        let d = FileDialog::start_with(dir.join("missing"), vec![]).unwrap();
        assert!(wait(&d).unwrap_err().contains("Could not start"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
