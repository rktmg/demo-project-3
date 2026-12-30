//! Protects project files that were written by a newer version of YamAarStudio.
//!
//! This build reads every version up to `yamaar_model::project::MAX_KNOWN_VERSION`. A file written by a newer version can
//! hold data this build does not understand, so writing it back would drop that data without any sign. The rule is:
//!
//! * a project whose version is newer than this build is **never written** by this build (Save, the Save that follows a
//!   notes edit, Save As, and any other save path): the write is refused and nothing on disk changes;
//! * a write never replaces an existing file that is itself a newer-version project, whatever project is being saved.
//!
//! Editing such a project in memory is still allowed (it is not a read-only document); only the writes are refused.
//! Autosave writes recovery copies in the settings folder, never the project file, so it is not a project write.

use std::path::Path;

use yamaar_model::project::MAX_KNOWN_VERSION;

/// The text shown when a write of a newer-version project is refused.
pub fn newer_version_refusal(version: i64) -> String {
    format!(
        "This project was saved by a newer version of YamAarStudio (version {version}; this version understands up to {MAX_KNOWN_VERSION}). It is not saved here, so nothing is overwritten. Save it with the newer version, or Save As is also unavailable for it."
    )
}

/// Refuses a write of `text` to `target` when the text is a newer-version project, or when `target` already holds one.
/// `Ok(())` means the write may go ahead. A text or target that does not parse is not refused here: the writer's own
/// checks and the backup rules handle those, as before.
pub fn check_write(text: &str, target: &Path) -> Result<(), String> {
    if let Ok(p) = yamaar_project::read_project_str(text) {
        if p.is_newer_than_known() {
            return Err(newer_version_refusal(p.version));
        }
    }
    if let Ok(bytes) = std::fs::read(target) {
        if let Ok(existing) = yamaar_project::read_project_bytes(&bytes) {
            if existing.is_newer_than_known() {
                return Err(format!(
                    "\"{}\" already holds a project saved by a newer version of YamAarStudio (version {}). It was not overwritten.",
                    target.display(),
                    existing.version
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use yamaar_model::project::Project;

    fn temp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("yamaar-guard-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn text_at(version: i64) -> String {
        let mut p = Project::new("guard", "Guard");
        p.version = version;
        yamaar_project::write_project_string(&p)
    }

    #[test]
    fn a_newer_project_text_is_refused_and_a_supported_one_is_allowed() {
        let d = temp("text");
        let target = d.join("song.yamaarproject");
        let newer = text_at(MAX_KNOWN_VERSION + 1);
        let err = check_write(&newer, &target).unwrap_err();
        assert!(err.contains("newer version"), "{err}");
        assert!(
            err.contains(&format!("version {}", MAX_KNOWN_VERSION + 1)),
            "{err}"
        );
        assert!(check_write(&text_at(MAX_KNOWN_VERSION), &target).is_ok());
        assert!(!target.exists(), "a refused write creates nothing");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_existing_newer_file_is_never_overwritten_even_by_a_supported_project() {
        let d = temp("existing");
        let target = d.join("other.yamaarproject");
        let newer_bytes = text_at(MAX_KNOWN_VERSION + 3).into_bytes();
        std::fs::write(&target, &newer_bytes).unwrap();
        let err = check_write(&text_at(MAX_KNOWN_VERSION), &target).unwrap_err();
        assert!(
            err.contains("already holds a project saved by a newer version"),
            "{err}"
        );
        assert_eq!(
            std::fs::read(&target).unwrap(),
            newer_bytes,
            "the file is unchanged"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_damaged_or_missing_target_does_not_block_a_supported_save() {
        let d = temp("damaged");
        let target = d.join("broken.yamaarproject");
        std::fs::write(&target, b"{ not a project").unwrap();
        assert!(check_write(&text_at(MAX_KNOWN_VERSION), &target).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }
}
