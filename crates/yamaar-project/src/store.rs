//! File-system side of saving and loading: atomic replace, one-generation backup, quarantine of unreadable files.
//! Only the standard library is used. Behaviour mirrors the documented original: the previous file is copied to
//! `<file>.bak` only if it still parses; an unreadable file is moved to `<file>.damaged-<stamp>` and `.bak` is tried.
//! Platform note: directory fsync is done on Unix only; Windows/macOS behaviour is NOT verified.

use crate::{read_project_bytes, write_project_string};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use yamaar_core::{YamAarError, YamAarResult};
use yamaar_model::Project;

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

/// Write `bytes` to a temporary file next to `target`, flush it to disk, then rename it over `target`.
pub fn write_atomic(target: &Path, bytes: &[u8]) -> YamAarResult<()> {
    let tmp = with_suffix(target, ".tmp");
    let result = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.flush()?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, target)?;
        #[cfg(unix)]
        if let Some(dir) = target.parent() {
            let dir = if dir.as_os_str().is_empty() {
                Path::new(".")
            } else {
                dir
            };
            if let Ok(d) = fs::File::open(dir) {
                let _ = d.sync_all();
            }
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(YamAarError::from)
}

/// Save a project. If `path` already holds a readable project it is first copied to `<path>.bak`.
pub fn save_project(path: &Path, project: &Project) -> YamAarResult<()> {
    if let Ok(old) = fs::read(path) {
        if read_project_bytes(&old).is_ok() {
            write_atomic(&with_suffix(path, ".bak"), &old)?;
        }
    }
    write_atomic(path, write_project_string(project).as_bytes())
}

#[derive(Debug, PartialEq)]
pub enum LoadNote {
    /// The main file was unreadable; it was moved here, and the project came from `.bak`.
    RecoveredFromBackup { damaged_copy: PathBuf },
}

pub struct Loaded {
    pub project: Project,
    pub note: Option<LoadNote>,
}

/// `stamp` names the quarantine file (`<path>.damaged-<stamp>`); the caller supplies it (e.g. a local time string).
pub fn load_project(path: &Path, stamp: &str) -> YamAarResult<Loaded> {
    let main = fs::read(path)?;
    let err = match read_project_bytes(&main) {
        Ok(project) => {
            return Ok(Loaded {
                project,
                note: None,
            })
        }
        Err(e) => e,
    };
    let damaged = with_suffix(path, &format!(".damaged-{stamp}"));
    fs::rename(path, &damaged)?;
    let bak = with_suffix(path, ".bak");
    match fs::read(&bak)
        .ok()
        .and_then(|b| read_project_bytes(&b).ok().map(|p| (b, p)))
    {
        Some((bytes, project)) => {
            write_atomic(path, &bytes)?;
            Ok(Loaded {
                project,
                note: Some(LoadNote::RecoveredFromBackup {
                    damaged_copy: damaged,
                }),
            })
        }
        None => Err(YamAarError::Invalid(format!(
            "project is damaged and no usable backup exists ({err}); kept as {}",
            damaged.display()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("yamaar-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn save_load_and_backup_generation() {
        let d = tmpdir("a");
        let f = d.join("p.yamaarproject");
        let mut p = Project::new("p", "One");
        save_project(&f, &p).unwrap();
        assert!(!with_suffix(&f, ".bak").exists(), "no backup on first save");
        p.name = "Two".into();
        save_project(&f, &p).unwrap();
        let bak = read_project_bytes(&fs::read(with_suffix(&f, ".bak")).unwrap()).unwrap();
        assert_eq!(bak.name, "One");
        assert_eq!(load_project(&f, "t").unwrap().project.name, "Two");
        assert!(!with_suffix(&f, ".tmp").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn damaged_file_is_quarantined_and_backup_restored() {
        let d = tmpdir("b");
        let f = d.join("p.yamaarproject");
        let mut p = Project::new("p", "Good");
        save_project(&f, &p).unwrap();
        p.name = "Newer".into();
        save_project(&f, &p).unwrap();
        fs::write(&f, b"{ garbage").unwrap();
        let l = load_project(&f, "20260101-000000").unwrap();
        assert_eq!(l.project.name, "Good");
        match l.note {
            Some(LoadNote::RecoveredFromBackup { damaged_copy }) => {
                assert_eq!(fs::read(damaged_copy).unwrap(), b"{ garbage");
            }
            None => panic!("expected recovery note"),
        }
        assert_eq!(
            read_project_bytes(&fs::read(&f).unwrap()).unwrap().name,
            "Good"
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn damaged_without_backup_is_an_error_and_file_is_kept() {
        let d = tmpdir("c");
        let f = d.join("p.yamaarproject");
        fs::write(&f, b"nope").unwrap();
        assert!(load_project(&f, "x").is_err());
        assert_eq!(fs::read(with_suffix(&f, ".damaged-x")).unwrap(), b"nope");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn unreadable_previous_file_is_not_copied_to_backup() {
        let d = tmpdir("d");
        let f = d.join("p.yamaarproject");
        fs::write(&f, b"not json").unwrap();
        save_project(&f, &Project::new("p", "N")).unwrap();
        assert!(!with_suffix(&f, ".bak").exists());
        let _ = fs::remove_dir_all(&d);
    }
}
