//! P2 / ADR-0006 through the real shell: a legacy project is never rewritten as the current version silently. The first Save explains and writes
//! nothing; the second Save (the confirmation) keeps the original as `<file>.v<N>.bak` and writes the current version (v22); later saves are ordinary.
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;

fn legacy_text() -> String {
    r#"{"format":"YamAarStudioProject","version":16,"id":"leg","name":"Legacy","futureKey":{"k":1},
"tracks":[{"id":1,"name":"A","type":"audio"},{"id":4,"name":"Master","type":"master"}],
"clips":[{"id":10,"trackId":1,"type":"audio","assetId":"","start":0,"length":4}]}"#
        .to_string()
}

fn save(sh: &mut StudioShell) {
    sh.app.save_requested = true;
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn the_first_save_of_a_legacy_project_only_asks_and_the_second_upgrades_with_a_backup() {
    let dir = std::env::temp_dir().join(format!("yamaar-p2-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("song.yamaarproject");
    let original = legacy_text();
    std::fs::write(&path, &original).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    assert_eq!(sh.project().unwrap().version, 16);

    // first Save: explained, nothing written
    save(&mut sh);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        original,
        "the file is untouched"
    );
    let msg = sh.app.studio.status_message.clone();
    assert!(
        msg.contains("version 16") && msg.contains("Save again"),
        "{msg}"
    );
    assert!(!dir.join("song.yamaarproject.v16.bak").exists());
    assert_eq!(sh.project().unwrap().version, 16);

    // second Save: confirmed
    save(&mut sh);
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        yamaar_project::read_project_str(&saved).unwrap().version,
        yamaar_project::migrate::TARGET_VERSION
    );
    assert!(
        saved.contains("futureKey"),
        "unknown keys survive the upgrade"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("song.yamaarproject.v16.bak")).unwrap(),
        original,
        "the backup is the original, byte for byte"
    );
    assert_eq!(
        sh.project().unwrap().version,
        yamaar_project::migrate::TARGET_VERSION
    );

    // later Saves are ordinary: no second explanation, no new .v16 backup
    save(&mut sh);
    assert!(!sh.app.studio.status_message.contains("Save again"));
    assert_eq!(
        yamaar_project::read_project_str(&std::fs::read_to_string(&path).unwrap())
            .unwrap()
            .version,
        yamaar_project::migrate::TARGET_VERSION
    );
}
