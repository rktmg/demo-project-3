//! O-5 / ADR-0006: a new project is v21 from its first save and never asks for an upgrade; a legacy project does.
use yamaar_project::migrate::{needs_upgrade_confirmation, TARGET_VERSION};

#[test]
fn a_new_project_is_v21_from_the_start() {
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    assert_eq!(p.version, TARGET_VERSION);
    assert!(!needs_upgrade_confirmation(&p));
    let text = yamaar_project::write_project_string(&p);
    assert!(
        text.contains("\"version\": 22"),
        "{}",
        &text[..120.min(text.len())]
    );
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(back.version, 22);
    assert_eq!(yamaar_project::write_project_string(&back), text);
}
