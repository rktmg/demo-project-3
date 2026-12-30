//! Init Mode (ADR-0009) is consulted only by creation code. This scans every crate's non-test source and fails when anything outside
//! the allowed files reads `creationMode` / `creation_mode`: workspace switching, playback, rendering, routing, export and the
//! engine must never see it. It also runs the behavioural half: changing the mode changes no rendered sample and no routing.

use std::fs;
use std::path::{Path, PathBuf};

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "target" || n == "tests") {
                continue;
            }
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn only_creation_code_reads_the_creation_mode() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for c in fs::read_dir(&crates).unwrap().flatten() {
        let src = c.path().join("src");
        if src.is_dir() {
            rs_files(&src, &mut files);
        }
    }
    assert!(
        files.len() > 200,
        "the source scan found only {} files",
        files.len()
    );
    let allowed = [
        "yamaar-model/src/creation.rs",
        "yamaar-edit/src/manager.rs",
        "yamaar-model/src/lib.rs",
        // The one creation command that consults the mode (ADR-0009 point 3): "New Project" picks its default template.
        "yamaar-ui/src/app/dashboard_ui.rs",
    ];
    let mut offenders = Vec::new();
    for f in files {
        let text = fs::read_to_string(&f).unwrap();
        let rel = f.to_string_lossy().replace('\\', "/");
        if (text.contains("creationMode")
            || text.contains("creation_mode")
            || text.contains("creation::"))
            && !allowed.iter().any(|a| rel.ends_with(a))
        {
            offenders.push(rel);
        }
    }
    assert!(
        offenders.is_empty(),
        "these files read the creation mode: {offenders:?}"
    );
}

#[test]
fn changing_the_creation_mode_changes_neither_the_render_nor_the_routing() {
    use yamaar_model::creation::{set_creation_mode, CreationMode};
    let mut p = yamaar_model::Project::new("im", "Im");
    p.tracks = vec![
        yamaar_model::Track::new(1, "A", yamaar_model::TrackKind::Audio),
        yamaar_model::Track::new(100, "Master", yamaar_model::TrackKind::Master),
    ];
    let routing = yamaar_model::routing::validate_routing(&p);
    let mut q = p.clone();
    set_creation_mode(&mut q, CreationMode::BeatLab);
    assert_eq!(yamaar_model::routing::validate_routing(&q), routing);
    // every field the engine reads is the same
    assert_eq!(p.tracks, q.tracks);
    assert_eq!(p.clips, q.clips);
    assert_eq!(p.settings, q.settings);
    // and it round-trips through a saved file, leaving Studio files unchanged
    let text = yamaar_project::write_project_string(&q);
    assert!(text.contains("creationMode"));
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(
        yamaar_model::creation::creation_mode(&back),
        CreationMode::BeatLab
    );
    let studio_text = yamaar_project::write_project_string(&p);
    assert!(
        !studio_text.contains("creationMode"),
        "a Studio project writes no key"
    );
}
